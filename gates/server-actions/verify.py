"""Prove transcode teardown decisions and require counterexamples for injected faults."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
PLAYBACK = HERE.parent / "playback"
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent))
from playback import verify as forge

require = forge.require
require(forge.HERE == PLAYBACK, "Unexpected proof driver")
TRAITS = ROOT / "crates/ferrofin-traits/src/media_encoding.rs"
MANAGER = ROOT / "crates/ferrofin-mediaencoding/src/transcoding/manager.rs"
STOP = MANAGER.with_suffix("") / "stop.rs"
HARNESS = HERE / "stop.in"
FILES = (HERE / "verify.py", HARNESS, PLAYBACK / "verify.py", PLAYBACK / "tools.sha256",
         TRAITS, MANAGER, STOP)
COVERS = dict(delayed_cleanup_requires_owner=3, idle_sweep_rechecks_activity=4,
              retry_preserves_cleanup=4, startup_preserves_ownership=6,
              stop_requires_current_registration=3, stop_commitment_is_inductive=7,
              replacement_isolates_stop_and_deletion=3)
COVERS = dict(sorted(COVERS.items()))
FAULTS = (
    ("stop_commitment_is_inductive", "registered != selected", "false",
     "induction admits only a current eligible stop"),
    ("stop_commitment_is_inductive", "Some(original)", "Some(Cleanup { delete_files: true, close_live_stream: true })",
     "induction preserves the first cleanup commitment"),
    ("stop_commitment_is_inductive", "=> StartupDisposition::FinishStop,", "=> StartupDisposition::Restore,",
     "induction keeps committed cleanup after an unpublished handoff"),
    ("replacement_isolates_stop_and_deletion", "pending == Some(owner)", "pending.is_some()",
     "replacement rejects the former deletion owner"),
    ("replacement_isolates_stop_and_deletion", "registered != selected", "false",
     "replacement rejects the former stop owner"),
    ("startup_preserves_ownership", "=> StartupDisposition::Restore,", "=> StartupDisposition::Remove,",
     "restore only an unclaimed prior owner"),
    ("startup_preserves_ownership", "=> StartupDisposition::FinishStop,", "=> StartupDisposition::Keep,",
     "a claimed stop keeps cleanup"),
    ("delayed_cleanup_requires_owner", "pending == Some(owner)", "pending.is_some()",
     "only the current deletion may run or retire"),
    ("stop_requires_current_registration", "registered != selected", "false",
     "stop requires exact registration"),
    ("idle_sweep_rechecks_activity", "readers == 0 && ", "",
     "reaper needs zero readers and expired timeout"),
    ("idle_sweep_rechecks_activity", "elapsed_ms > timeout_ms", "elapsed_ms >= timeout_ms",
     "reaper needs zero readers and expired timeout"),
    ("retry_preserves_cleanup", "Some(original)", "Some(Cleanup { delete_files: true, close_live_stream: true })",
     "retry must keep the original registration and effects"),
)


def inputs():
    require(all(p.resolve(strict=True) == p and p.is_file() for p in FILES), "Invalid proof input")
    return {p: p.read_bytes() for p in FILES}


def tools():
    found = forge.check_tools()
    require(found.keys() == {"forge", "verus", "z3", "tla2tools.jar", "java", "kani-driver",
                             "kani-compiler", "cbmc"}, "Incomplete proof tool manifest")
    return found


def run(out):
    require(ROOT not in out.parents and not out.exists(), "Expected a new external receipt file")
    snapshot = inputs()
    sources = {str(p.relative_to(ROOT)): forge.digest(snapshot[p]) for p in sorted(snapshot)}
    pinned = tools()
    # Copy the entire decision module. Extract only the process-local identity
    # from the traits crate to avoid pulling async services into the proof.
    registration, = re.findall(
        r"^#\[derive\(Clone, Debug, Default\)\]\npub struct TranscodeRegistration\(.*?"
        r"^impl Eq for TranscodeRegistration \{\}", snapshot[TRAITS].decode(), re.M | re.S)
    manager = " ".join(snapshot[MANAGER].decode().split())
    require(manager.count("stop::owns_deletion(") == 2, "Check deletion before both scan and retirement")
    for call in (".after_start(job.running.is_some(), job.previous.is_some(), self.failed)",
                 "reservation = PartialDeletions::clean_now(reservation, cleaner, output_dir, stem)",
                 "tokio::task::spawn_blocking(move || { cleaner.delete_partial_stream_files(&output_dir, &stem); reservation })",
                 "mod stop;", "registration: TranscodeRegistration::default(),",
                 "handle.registration = TranscodeRegistration::default();",
                 "self.phase.cleanup_for( &self.handle.registration, &selected.registration, request,",
                 "let cleanup = job.cleanup_for(selected, request)?;",
                 "job.phase = JobPhase::Stopping(cleanup); ( std::sync::Arc::clone(&job.lifecycle),",
                 "self.stop_job(&handle, StopRequest::Reap).await"):
        require(call in manager, f"Review transcode wiring for {call}")

    with TemporaryDirectory(dir=out.parent) as temp:
        os.environ["TMPDIR"] = temp
        os.environ["RUSTFLAGS"] = "--edition=2024"
        folder = Path(temp) / "kani"
        folder.mkdir()
        (folder / "lib.rs").write_text(registration + "\n" + snapshot[HARNESS].decode())
        (folder / "stop.rs").write_bytes(snapshot[STOP])
        kani = [pinned["kani-driver"], "lib.rs", "--solver", "cadical"]
        proof = forge.prove(folder, pinned["forge"], kani, ["lib.rs", "stop.rs"],
                            dict(kind="kani", harnesses=COVERS), forge.fingerprint(sources),
                            name="bluefin-server-actions")
        rejected = []
        for harness, before, after, reason in FAULTS:
            forge.reject(folder, kani + ["--harness", harness], "stop.rs", before, after,
                         f'Failed Checks: "{reason}"', 1)
            rejected.append(dict(harness=harness, before=before, after=after, reason=reason))

    require(inputs() == snapshot and tools() == pinned, "Inputs changed during verification")
    with out.open("x") as file:
        json.dump(dict(sources=sources, proofs=[proof], counterexamples=rejected), file, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New JSON receipt outside the checkout")
    os.umask(0o077)
    run(parser.parse_args().out.resolve())
