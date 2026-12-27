"""Check single-use screen admission and per-direction signaling limits."""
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
ROOMS = ROOT / "crates/mesh-connect/src/watch.rs"
BRIDGE = ROOT / "apps/bluefin-universal/src/connect.rs"
HARNESS = HERE / "admission.in"
FILES = (ROOMS, BRIDGE, HARNESS, HERE / "verify.py", PLAYBACK / "verify.py", PLAYBACK / "tools.sha256")
COVERS = dict(one_description_per_direction=4, other_rooms_stay_reusable=2, screen_attempt_is_terminal=3)
FAULTS = (
    ("screen_attempt_is_terminal", "self.0.swap(true,", "self.0.swap(false,", "claim precedes polling"),
    ("screen_attempt_is_terminal", "if !claimed", "if false",
     "a competing screen admission must not reach transport"),
    ("one_description_per_direction", "self.described || ", "", "only one bounded description"),
    ("one_description_per_direction", "if frame == [0]", "if false",
     "heartbeats cannot consume or renew descriptions"),
)


def read_inputs():
    data = {}
    for path in FILES:
        require(path.resolve(strict=True) == path and path.is_file(), f"Invalid proof input {path.name}")
        data[path] = path.read_bytes()
    return data


def production(inputs):
    # Only establish() is replaced by an immediate transport result. Kani
    # checks sequential atomic transitions. The native tests exercise races.
    text = inputs[ROOMS].decode().split("#[cfg(all(test,")[0]
    state, = re.findall(r"^const MAX: usize = .*?^impl Direction \{.*?^\}", text, re.M | re.S)
    methods = []
    for purpose, runner in (("Screen", "run_screen"), ("Watch", "run"), ("Game", "run_game")):
        body, = re.findall(r"^impl Meeting<" + purpose + r"> \{(.*?)^\}", text, re.M | re.S)
        channel, = re.findall(r"^    pub (?:async )?fn channel\(&self\).*?^    \}", body, re.M | re.S)
        methods.append("impl Meeting<" + purpose + "> {\n" + channel + "\n}")
        public, = re.findall(r"^impl Channel<" + purpose + r"> \{(.*?)^\}", text, re.M | re.S)
        require(re.findall(r"pub async fn (\w+)\(", public) == [runner], "Review channel runner")
    require("outbound.accept(frame)" in text and "inbound.accept(frame) && receive(frame)" in text,
            "Missing screen direction check")
    bridge = inputs[BRIDGE].decode()
    require("watch::Meeting<watch::Screen>" in bridge and "rooms::Channel<rooms::Game>" in bridge
            and "rooms::Meeting<rooms::Game>" in bridge, "Missing typed Connect handoff")
    template = inputs[HARNESS].decode()
    require(template.count("// PRODUCTION_STATE") == template.count("// PRODUCTION_CHANNELS") == 1,
            "Missing production proof inputs")
    return template.replace("// PRODUCTION_STATE", state).replace("// PRODUCTION_CHANNELS", "\n".join(methods))


def run(out, archive):
    require(ROOT not in out.parents and not out.exists(), "Expected a new external receipt file")
    inputs = read_inputs()
    source = production(inputs)
    sources = {str(p.relative_to(ROOT)): forge.digest(inputs[p]) for p in sorted(inputs)}
    report = dict(sources=sources, proofs=[], counterexamples=[])
    tools = forge.check_tools()
    require(tools.keys() == {"forge", "verus", "z3", "tla2tools.jar", "java", "kani-driver",
                             "kani-compiler", "cbmc"}, "Incomplete or changed tool manifest")
    if archive:
        report["source_archive_sha256"] = forge.digest(archive.read_bytes())
        forge.verify_archive(archive, sources)

    with TemporaryDirectory(dir=out.parent) as temp:
        os.environ["TMPDIR"] = temp
        os.environ["RUSTFLAGS"] = "--edition=2024"
        k = Path(temp) / "kani"
        k.mkdir()
        (k / "lib.rs").write_text(source)
        kani = [tools["kani-driver"], "lib.rs", "--solver", "cadical", "-Z", "async-lib"]
        proof = forge.prove(k, tools["forge"], kani, ["lib.rs"], dict(kind="kani", harnesses=COVERS),
                            forge.fingerprint(sources), name="bluefin-screen")
        report["proofs"].append(proof)
        for name, before, after, reason in FAULTS:
            forge.reject(k, kani + ["--harness", name], "lib.rs", before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(dict(harness=name, removed=before, replacement=after))

    if archive:
        require(report["source_archive_sha256"] == forge.digest(archive.read_bytes()),
                "Source archive changed during verification")
    require(read_inputs() == inputs and forge.check_tools() == tools, "Inputs changed while proving")
    with out.open("x") as file:
        json.dump(report, file, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New JSON receipt outside the checkout")
    parser.add_argument("--source-archive", type=Path, help="Check covered inputs in source.tar.gz")
    args = parser.parse_args()
    os.umask(0o077)
    run(args.out.resolve(), args.source_archive)
