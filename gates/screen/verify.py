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
LINKED_BRIDGE = ROOT / "apps/bluefin-universal/src/web_device_links/remote.rs"
HARNESS = HERE / "admission.in"
LINKED = ROOT / "apps/bluefin-universal/src/linked_screen.rs"
LINKED_HARNESS = HERE / "linked_screen.in"
PASSKEY = HERE / "passkey.in"
OWNER = ROOT / "apps/bluefin-universal/src/web_device_links.rs"
UI = ROOT / "apps/bluefin-gpui/src/settings/remote.rs"
VAULT = ROOT / "apps/bluefin-gpui/site/vault.js"
MEDIA = ROOT / "apps/bluefin-gpui/remote.js"
FILES = (ROOMS, BRIDGE, LINKED_BRIDGE, OWNER, UI, VAULT, MEDIA, HARNESS, LINKED, LINKED_HARNESS, PASSKEY, HERE / "verify.py", PLAYBACK / "verify.py", PLAYBACK / "tools.sha256")
COVERS = dict(linked_callbacks_observe_retirement=4, linked_passkey_gate_inductive=8, linked_personal_passkeys_both_required=5, linked_grant_stays_exact_and_revoked=7, linked_selection_is_exact=7, one_description_per_direction=4, other_rooms_stay_reusable=2, screen_attempt_is_terminal=3)
COVERS = dict(sorted(COVERS.items()))
LINKED_FAULTS = (
    ("linked_selection_is_exact", "id == [0; 32] || certificate == [0; 32]", "false",
     "a linked selection needs nonzero identity and certificate"),
    ("linked_selection_is_exact", "self.id != id", "false",
     "admission needs the reviewed identity certificate and active relationship"),
    ("linked_selection_is_exact", "self.certificate != certificate", "false",
     "admission needs the reviewed identity certificate and active relationship"),
    ("linked_selection_is_exact", "if !active ||", "if false ||",
     "admission needs the reviewed identity certificate and active relationship"),
    ("linked_selection_is_exact", "role: self.role, open: true", "role: Role::Share, open: true",
     "admission preserves the reviewed role"),
    ("linked_grant_stays_exact_and_revoked", "self.open = false", "self.open = true",
     "authority always checks exact live identity certificate and revocation"),
    ("linked_grant_stays_exact_and_revoked", "self.open && active", "self.open && true",
     "authority always checks exact live identity certificate and revocation"),
    ("linked_grant_stays_exact_and_revoked", "self.id == id", "true",
     "authority always checks exact live identity certificate and revocation"),
    ("linked_grant_stays_exact_and_revoked", "self.certificate == certificate", "true",
     "authority always checks exact live identity certificate and revocation"),
)
FAULTS = (
    ("linked_callbacks_observe_retirement", "!state.load(std::sync::atomic::Ordering::Acquire)", "true",
     "linked callbacks require an unretired channel"),
    ("linked_personal_passkeys_both_required", "self.phase == LinkedProofPhase::Ready", "self.phase != LinkedProofPhase::Closed",
     "a linked transport alone grants no screen callbacks"),
    ("linked_passkey_gate_inductive", "(true, ScreenRole::View, LinkedProofPhase::Remote)", "(true, ScreenRole::View, LinkedProofPhase::Fresh)",
     "a wrong missing or reordered proof terminates admission"),
    ("linked_passkey_gate_inductive", "(true, ScreenRole::Share, LinkedProofPhase::Local)", "(true, ScreenRole::Share, LinkedProofPhase::Fresh)",
     "a wrong missing or reordered proof terminates admission"),
    ("linked_passkey_gate_inductive", "fn revoke(&mut self) { self.phase = LinkedProofPhase::Closed; }", "fn revoke(&mut self) { self.phase = LinkedProofPhase::Ready; }",
     "revoked stale or locked admission cannot return"),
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
    require("pub async fn screen_link" not in bridge, "Legacy screen pairing must not be exposed")
    legacy_watch, = re.findall(r"^pub mod watch \{.*?^\}", bridge, re.M | re.S)
    require("Screen" not in legacy_watch, "Watch invitations must not export screen authority")
    require("pub use crate::web_device_links::remote::{RemoteTarget, ScreenRoute};" in bridge
            and "rooms::Channel<rooms::Game>" in bridge and "rooms::Meeting<rooms::Game>" in bridge,
            "Missing typed linked device handoff")
    # Bind the platform boundaries in the receipt. These are source
    # integration checks. Browser behavior has its own integration tests.
    owner, ui, vault, media = (inputs[p].decode() for p in (OWNER, UI, VAULT, MEDIA))
    require("owner.publish_remote();" in owner and "self.publish_remote();" in owner
            and "self.revoke_remote();" in owner and "owner.revoke_remote();" in owner,
            "Missing journal retirement boundary")
    require("link.channel(prove).await" in ui and "route.revoked()" in ui
            and ui.index("link.channel(prove).await") < ui.index('&"ready".into()'),
            "The browser must not receive ready before mutual authentication")
    require("bluefin/remote/1" in vault and "remoteAuthority(stable, header.id, credential.response)" in vault
            and "(auth[32] & 5) !== 5" in vault and "close() { key = undefined }" in vault,
            "Missing user-verified, revocable Remote authority")
    require("!personalRemoteAvailable()" in media and "type === 'ready'" in media
            and "type === 'invite'" not in media and "createDataChannel(" not in media,
            "Screen media must remain linked and view-only")
    target = inputs[LINKED_BRIDGE].decode()
    for fragment in (
        "pub struct RemoteTarget", "pub struct ScreenRoute", "Selection::new(self.peer.endpoint_id, self.peer.certificate_sha256, role)",
        "selection.admit(current.endpoint_id, current.certificate_sha256, true)",
        "self.grant.current(", "ensure_current().is_ok() && self.epoch.has_changed().is_ok()",
        "LinkedScreen::open(&self.identity, relays, self.route.clone(), role)",
        "self.remote_epoch = watch::channel(()).0;", "self.remote_directory = None;",
        "self.directory.upgrade()?", "r.peer == *current && dialable(r)",
    ):
        require(fragment in target, f"Missing linked device lifetime boundary {fragment}")
    roles, = re.findall(r"^#\[derive\(Clone, Copy, Debug, PartialEq, Eq\)\]\npub enum ScreenRole \{.*?^\}", text, re.M | re.S)
    authority, = re.findall(r"^#\[derive\(Clone, Copy, PartialEq, Eq\)\]\nenum LinkedProofPhase \{.*?^impl LinkedAuthorization \{.*?^\}", text, re.M | re.S)
    linked, = re.findall(r"^impl LinkedScreen \{.*?^\}", text, re.M | re.S)
    for fragment in (
        "let binding = connection.binding();", "LinkedAuthorization::new(self.role)",
        "authorization.local(proof.is_some())", "expected.as_slice().ct_eq(received.as_slice())",
        "authorization.remote(bool::from(", "if !authorization.ready()", "authorization.revoke();",
        "prove(self.proof_context(binding, ScreenRole::Share))", "prove(self.proof_context(binding, ScreenRole::View))",
        "self.closed.load(std::sync::atomic::Ordering::Acquire)",
    ):
        require(fragment in linked, f"Missing personal passkey screen boundary {fragment}")
    require(linked.index("if !authorization.ready()") < linked.index("Ok(Channel("),
            "Screen channel must follow passkey admission")
    predicate, = re.findall(r"^        let active = \|\| (.*);$", text, re.M)
    require("if frames > rate || !active() || !receive(&buf[..n])" in text
            and "while active() {\n                let Some((bytes, delay)) = send()" in text,
            "Screen callbacks must check retirement before dispatch")
    require("Some(self.closed.clone())" in linked
            and "self.closed.store(true, std::sync::atomic::Ordering::Release)" in linked,
            "Linked channels must retain terminal retirement ownership")
    passkey = inputs[PASSKEY].decode()
    require(passkey.count("// PRODUCTION_LINKED_CALLBACK_PREDICATE") == 1, "Missing callback proof boundary")
    passkey = passkey.replace("// PRODUCTION_LINKED_CALLBACK_PREDICATE", predicate)
    require(passkey.count("// PRODUCTION_LINKED_AUTHORIZATION") == 1, "Missing linked passkey proof input")
    passkey = passkey.replace("// PRODUCTION_LINKED_AUTHORIZATION", roles + "\n" + authority)
    template = inputs[HARNESS].decode()
    require(template.count("// PRODUCTION_STATE") == template.count("// PRODUCTION_CHANNELS") == 1,
            "Missing production proof inputs")
    return template.replace("// PRODUCTION_STATE", state).replace("// PRODUCTION_CHANNELS", "\n".join(methods)) + "\n" + passkey


def run(out, archive):
    require(ROOT not in out.parents and not out.exists(), "Expected a new external receipt file")
    inputs = read_inputs()
    source = production(inputs) + "\n" + inputs[LINKED_HARNESS].decode()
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
        (k / "linked_screen.rs").write_bytes(inputs[LINKED])
        kani = [tools["kani-driver"], "lib.rs", "--solver", "cadical", "-Z", "async-lib"]
        proof = forge.prove(k, tools["forge"], kani, ["lib.rs", "linked_screen.rs"], dict(kind="kani", harnesses=COVERS),
                            forge.fingerprint(sources), name="bluefin-screen")
        report["proofs"].append(proof)
        for name, before, after, reason in FAULTS:
            forge.reject(k, kani + ["--harness", name], "lib.rs", before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(dict(harness=name, removed=before, replacement=after))

        for name, before, after, reason in LINKED_FAULTS:
            forge.reject(k, kani + ["--harness", name], "linked_screen.rs", before, after,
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
