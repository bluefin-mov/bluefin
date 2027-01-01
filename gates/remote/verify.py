"""Prove desktop Remote and browser gateway permission decisions and reject injected defects."""
import argparse
import json
import os
from pathlib import Path
import re
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
APP = ROOT / "apps/bluefin-universal/src"
PLAYBACK = HERE.parent / "playback"
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent))
from playback import verify as forge

require = forge.require
require(forge.HERE == PLAYBACK, "Unexpected proof driver")
GATEWAY = ROOT / "apps/bluefin-gpui/src/settings/remote/gateway.rs"
REVIEW = HERE / "gateway.in"
POLICY = APP / "remote/permissions.rs"
HARNESS = HERE / "permissions.in"
LIFETIME = HERE / "lifetime.in"
TRANSITIONS = HERE / "transitions.in"
FILES = (
    HERE / "verify.py", HARNESS, LIFETIME, TRANSITIONS, PLAYBACK / "verify.py", PLAYBACK / "tools.sha256",
    GATEWAY, REVIEW, APP / "remote.rs", POLICY, APP / "remote/mux.rs", APP / "mpv.rs",
)
COVERS = dict(**{"permissions::induction::permission_state_inductive":4,"permissions::induction::retained_action_inductive":6,"permissions::induction::queue_from_inductive_state":4}, fresh_renderer_flag=3, gateway_failed_review=3, gateway_one_shot=3,
              gateway_replacement=4, picture_requires_live_video=4, supported_gestures_only=5,
              terminal_revocation_and_isolation=2, write_bound_to_original_frame=4)
COVERS = dict(sorted(COVERS.items()))
# Each change must fail its specific assertion. A compiler error cannot pass.
FAULTS = (
    ("permissions::induction::permission_state_inductive", "permissions.rs", "self.video = Some(now);", "self.video = Some(0);",
     "video cannot mutate display or session"),
    ("permissions::induction::queue_from_inductive_state", "permissions.rs", "session: self.session,", "session: 0,",
     "admitted action retains its session and issue time"),
    ("permissions::induction::queue_from_inductive_state", "permissions.rs", "frame.until.min(now.checked_add(INPUT_NS)?)", "now.checked_add(INPUT_NS)?",
     "admitted action witnesses its original display deadline"),
    ("permissions::induction::retained_action_inductive", "permissions.rs", "self.open && queued.session", "true && queued.session",
     "retained action uses its original owner and deadlines"),
    ("permissions::induction::retained_action_inductive", "permissions.rs", "queued.at <= now", "true",
     "retained action uses its original owner and deadlines"),
    ("gateway_one_shot", "lib.rs", "desktop.link.origin().ascii_serialization() == approved", "true",
     "origin and ticket must both match"),
    ("gateway_one_shot", "lib.rs", "self.pending.take()?",
     "Desktop { link: self.pending.as_ref()?.link.clone() }", "every attempt consumes the grant"),
    ("gateway_replacement", "lib.rs", "ticket == self.ticket && ", "",
     "stale review cannot launch a replacement"),
    ("gateway_failed_review", "lib.rs", "self.pending = None;", "",
     "failed review must clear prior consent"),
    ("gateway_failed_review", "lib.rs", "self.ticket.checked_add(1)?", "self.ticket.wrapping_add(1)",
     "exhausted tickets must not wrap"),
    ("fresh_renderer_flag", "lib.rs", " | REDRAW | REPEAT", " | REDRAW",
     "a repeat or redraw cannot authorize input"),
    ("picture_requires_live_video", "permissions.rs", "bytes !=", "bytes <",
     "picture needs a fresh source and exact surface"),
    ("supported_gestures_only", "permissions.rs", "modifiers <= 7", "modifiers <= 8",
     "unsupported or stale key"),
    ("supported_gestures_only", "permissions.rs", "x < 1280", "x <= 1280",
     "out of bounds or stale click"),
    ("write_bound_to_original_frame", "permissions.rs", "frame.until.min(now.checked_add(INPUT_NS)?)",
     "now.checked_add(INPUT_NS)?", "delivery must respect both original deadlines"),
    ("terminal_revocation_and_isolation", "permissions.rs", "queued.session == self.session", "true",
     "gesture cannot cross sessions"),
    ("terminal_revocation_and_isolation", "permissions.rs", "self.open = false", "self.open = true",
     "revocation is terminal"),
    ("terminal_revocation_and_isolation", "permissions.rs", "now < queued.until", "now <= queued.until",
     "resumed write expired"),
)


def read_inputs():
    data = {}
    for path in FILES:
        require(path.resolve(strict=True) == path and path.is_file(), f"Invalid proof input {path.name}")
        data[path] = path.read_bytes()
    return data


def check_tools():
    tools = forge.check_tools()
    require(tools.keys() == {"forge", "verus", "z3", "tla2tools.jar", "java", "kani-driver",
                             "kani-compiler", "cbmc"}, "Incomplete or changed tool manifest")
    return tools


def gateway(inputs):
    # Preserve the production state, method bodies, comparison and ownership.
    # Only substitute the URL boundary types in the signatures.
    source = inputs[GATEWAY].decode().split("#[cfg(test)]")[0]
    structs, = re.findall(r"^#\[derive\(Default\)\]\s+pub\(super\) struct Review \{.*?^\}"
                          r"\s*struct Desktop \{.*?^\}", source, re.M | re.S)
    methods, = re.findall(r"^impl Review \{.*?^\}", source, re.M | re.S)
    for signature, abstract in (
        ("begin(&mut self, value: &str, local: &str) -> Option<(u32, String)>",
         "begin(&mut self, value: Input, local: ()) -> Option<(u32, Origin)>"),
        ("connect(&mut self, ticket: u32, approved: &str) -> Option<String>",
         "connect(&mut self, ticket: u32, approved: Origin) -> Option<Url>"),
    ):
        require(methods.count(signature) == 1, "Review the gateway proof boundary")
        methods = methods.replace(signature, abstract)
    template = inputs[REVIEW].decode()
    require(template.count("// PRODUCTION_REVIEW") == 1, "Missing gateway proof implementation")
    return template.replace("// PRODUCTION_REVIEW", structs + "\n" + methods)


def production(inputs):
    # These are disconnection checks. The proofs cover the actual decisions,
    # not all async schedules, FFI, GPU or network behavior.
    remote = inputs[APP / "remote.rs"].decode().split("#[cfg(test)]")[0]
    mpv = inputs[APP / "mpv.rs"].decode()
    for fragment in (
        "mod permissions;", "id.checked_add(1)", "Permissions::new(session)",
        "if focused {", "state.present(now, frame.size, frame.rgba.len())",
        "if next.is_err() { self.access.revoke();", "state.queue(gesture, now)",
        "if let Some(packet) = mux.packet(&data)? { if data[0] == 1 {",
        "state.video(now).then_some(())", "input.access.send(&mut ws, keys).await?;",
        "state.write(queued, now)", "match *permit.gesture()",
        ".may_flush(&permit, now) .then(|| sending.as_mut().poll(cx))",
        "tokio::time::timeout_at(deadline, guarded)",
        "impl Drop for Session { fn drop(&mut self) { self.access.revoke();",
        "impl Drop for Input { fn drop(&mut self) { self.access.revoke();",
    ):
        require(fragment in " ".join(remote.split()), f"Missing desktop permission path {fragment}")
    require("&& info.fresh()" in mpv and ">= 0 && fresh" in mpv, "Missing decoder freshness check")
    renderer, = re.findall(r"^struct RenderFrameInfo \{.*?^\}\s*impl RenderFrameInfo \{.*?^\}",
                           mpv, re.M | re.S)
    body, = re.findall(r"^fn fresh_until\(start: u64, now: u64, limit: u64\) -> Option<u64> \{\n(.*?)^\}",
                       inputs[POLICY].decode(), re.M | re.S)
    spec = inputs[LIFETIME].decode()
    require(spec.count("// PRODUCTION_BODY") == 1, "Missing production lifetime expression")
    harness = "\n".join((renderer, inputs[HARNESS].decode(), gateway(inputs)))
    return harness, spec.replace("// PRODUCTION_BODY", body)


def run(out, archive=None):
    require(ROOT not in out.parents and not out.exists(), "Expected a new external receipt file")
    inputs = read_inputs()
    harness, lifetime = production(inputs)
    sources = {str(p.relative_to(ROOT)): forge.digest(inputs[p]) for p in sorted(inputs)}
    source = forge.fingerprint(sources)
    report = dict(sources=sources, proofs=[], counterexamples=[])
    tools = check_tools()
    if archive:
        report["source_archive_sha256"] = forge.digest(archive.read_bytes())
        forge.verify_archive(archive, sources)

    with TemporaryDirectory(dir=out.parent) as temp:
        root = Path(temp)
        os.environ["TMPDIR"] = temp
        os.environ["RUSTFLAGS"] = "--edition=2024"

        def prove(folder, command, obligation):
            files = [p.name for p in folder.iterdir()]
            proof = forge.prove(folder, tools["forge"], command, files, obligation, source,
                                name="bluefin-remote")
            report["proofs"].append(proof)

        k = root / "kani"
        k.mkdir()
        (k / "permissions.rs").write_bytes(inputs[POLICY] + b"\n" + inputs[TRANSITIONS])
        (k / "lib.rs").write_text(harness)
        kani = [tools["kani-driver"], "lib.rs", "--solver", "cadical"]
        prove(k, kani, dict(kind="kani", harnesses=COVERS))
        for name, file, before, after, reason in FAULTS:
            forge.reject(k, kani + ["--harness", name], file, before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(dict(harness=name, removed=before, replacement=after))

        v = root / "verus"
        v.mkdir()
        (v / "lifetime.rs").write_text(lifetime)
        verus = [tools["verus"], "--crate-type", "lib", "lifetime.rs"]
        prove(v, verus, dict(kind="verus", verified=1))
        forge.reject(v, verus, "lifetime.rs", "now >= start + limit", "now > start + limit",
                     "postcondition not satisfied")
        report["counterexamples"].append(dict(harness="lifetime", removed=">=", replacement=">"))

    if archive:
        require(report["source_archive_sha256"] == forge.digest(archive.read_bytes()),
                "Source archive changed during verification")
    require(read_inputs() == inputs and check_tools() == tools, "Inputs changed while proving")
    with out.open("x") as file:
        json.dump(report, file, indent=2)
    print("Bluefin CI SHA-256 remote", forge.digest(out.read_bytes()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New JSON receipt outside the checkout")
    parser.add_argument("--source-archive", type=Path, help="Check covered inputs in source.tar.gz")
    args = parser.parse_args()
    os.umask(0o077)
    run(args.out.resolve(), args.source_archive)
