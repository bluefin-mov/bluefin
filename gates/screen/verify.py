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
SETTINGS = UI.parents[1] / "settings.rs"
VAULT = ROOT / "apps/bluefin-gpui/site/vault.js"
MEDIA = ROOT / "apps/bluefin-gpui/remote.js"
PROTOCOL = ROOT / "apps/bluefin-gpui/desktop/host/src/protocol.rs"
CONTROL = HERE / "control.in"
HELD = HERE / "held.in"
HOST = PROTOCOL.with_name("main.rs")
EXTENSION = PROTOCOL.parents[1] / "extension/host.js"
MANIFEST = EXTENSION.with_name("manifest.json")
PLATFORM = (PROTOCOL.with_name("platform.rs"), *(PROTOCOL.parent / "platform" / name for name in ("linux.rs", "macos.rs", "windows.rs")))
DISPLAY = HERE / "display.in"
APP = PROTOCOL.parents[2] / "app"
WAYLAND = APP.parent / "wayland"
SHELL = (APP / "main.cjs", APP / "policy.cjs", APP / "preload.cjs", APP / "package.json",
         WAYLAND / "src/main.rs", WAYLAND / "src/output.rs", WAYLAND / "Cargo.lock", WAYLAND / "Cargo.toml",
         PROTOCOL.parents[1] / "Cargo.lock", PROTOCOL.parents[1] / "Cargo.toml")
GRANTS = ROOMS.with_name("resource_grant.rs")
NATIVE = ROOMS.with_name("native_avc.rs")
NATIVE_HARNESS = HERE / "native.in"
APPLE = ROOT / "apps/bluefin-apple"
BROWSER = APPLE / "native-remote"
APPROVAL = BROWSER / "src/approval.rs"
CALLBACK = BROWSER / "src/browser.rs"
REFERENCES = HERE / "references.in"
BROWSER_INPUTS = (REFERENCES, APPLE / "tools/mac-capture/src/lib.rs", APPROVAL, CALLBACK, HERE / "approval.in", BROWSER / "src/lib.rs",
                  BROWSER / "src/bridge.rs", APPLE / "Sources/NativeRemoteSession.swift",
                  BROWSER / "approval/grant.mjs", BROWSER / "approval/page.mjs")
FILES = (*BROWSER_INPUTS, ROOMS.with_name("framing.rs"), NATIVE, NATIVE_HARNESS, GRANTS, DISPLAY, *SHELL, *PLATFORM, HOST, EXTENSION, MANIFEST, PROTOCOL, CONTROL, HELD, ROOMS, BRIDGE, LINKED_BRIDGE, OWNER, UI, SETTINGS, VAULT, MEDIA, HARNESS, LINKED, LINKED_HARNESS, PASSKEY, HERE / "verify.py", PLAYBACK / "verify.py", PLAYBACK / "tools.sha256")
COVERS = dict(device_introduction_is_bounded=4, app_command_scope=5, linked_media_authority=9, control_frame_is_exact_and_bounded=10, **{"native::restart_requires_clean_end": 4, "native::pending_services_recheck_rights": 5, "native::exact_native_rights": 5, "native::bounded_capture_credits": 4, "native::bounded_view_only": 6, "display::exact_display": 5, "protocol::proof::control_held_transition_is_exact": 7, "protocol::proof::control_release_and_non_edges": 3}, linked_callbacks_observe_retirement=4, linked_passkey_gate_inductive=8, linked_personal_passkeys_both_required=5, linked_grant_stays_exact_and_revoked=7, linked_selection_is_exact=7, one_description_per_direction=4, other_rooms_stay_reusable=2, screen_attempt_is_terminal=3)
COVERS["approval::single_browser_grant"] = 5
COVERS["references::no_delta_after_lost_reference"] = 4
COVERS = dict(sorted(COVERS.items()))
PROTOCOL_FAULTS = (
    ("control_frame_is_exact_and_bounded", "[0] => Action::Pulse", "[0, ..] => Action::Pulse", "native input needs exact width kind and bounded payload"),
    ("control_frame_is_exact_and_bounded", "4..=69 | 73..=82", "4..=70 | 73..=82", "native input needs exact width kind and bounded payload"),
    ("control_frame_is_exact_and_bounded", "button @ 0..=2", "button @ 0..=3", "native input needs exact width kind and bounded payload"),
    ("control_frame_is_exact_and_bounded", "(1..=7 | 9..=15)", "(1..=15)", "native input needs exact width kind and bounded payload"),
    ("protocol::proof::control_held_transition_is_exact", "if self.key(usage) == down", "if false", "only changed owned key or button edges are admitted"),
    ("protocol::proof::control_held_transition_is_exact", "self.keys[usize::from(usage / 64)] ^=", "self.keys[0] ^=", "held transition preserves every unrelated key"),
    ("protocol::proof::control_release_and_non_edges", "Action::Release => *self = Self::default(),", "Action::Release => (),", "release retires every owned input"),
)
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
    ("references::no_delta_after_lost_reference", "if oversized || (!idr", "if false || (!idr",
     "every sent frame fits and has a usable reference"),
    ("references::no_delta_after_lost_reference", "!idr && self.need_idr.load", "false && self.need_idr.load",
     "every sent frame fits and has a usable reference"),
    ("approval::single_browser_grant", "presented && live && verified", "presented && verified",
     "only live verified answers to a presented fresh request"),
    ("approval::single_browser_grant", "verified && elapsed_ms < WINDOW_MS", "verified && elapsed_ms <= WINDOW_MS",
     "only live verified answers to a presented fresh request"),
    ("approval::single_browser_grant", "presented && live && verified", "presented && live",
     "only live verified answers to a presented fresh request"),
    ("approval::single_browser_grant", "*self = Self::Spent;\n        presented", "*self = Self::Presented;\n        presented",
     "any first answer consumes the attempt"),
    ("native::restart_requires_clean_end", "!same_link ||", "false ||",
     "fresh attempts require the same live link and a clean prior picture session"),
    ("native::restart_requires_clean_end", "!clean_exit || cancelled", "!clean_exit || false",
     "fresh attempts require the same live link and a clean prior picture session"),
    ("native::pending_services_recheck_rights", "grant.input() && age_ms < 100", "age_ms < 100",
     "only live authorized input and audio may drain"),
    ("native::pending_services_recheck_rights", "age_ms < 40", "age_ms <= 40",
     "only live authorized input and audio may drain"),
    ("native::exact_native_rights", "Self(self.0 & peer.0)", "Self(self.0 | peer.0)",
     "neither peer can add authority"),
    ("native::exact_native_rights", "self.seen && self.allowed.input()", "self.allowed.input()",
     "input requires viewer and first picture receipt"),
    ("native::exact_native_rights", "|| !self.allowed.audio()", "|| false",
     "audio requires host grant and increasing time"),
    ("native::bounded_capture_credits", "sent < limit - pending", "sent < limit",
     "compression and transport must share all picture credits"),
    ("native::bounded_capture_credits", "sent < limit - pending", "sent <= limit - pending",
     "compression and transport must share all picture credits"),
    ("native::bounded_view_only", "if self.approved", "if true",
     "only fresh approved pictures and earned viewer receipts cross"),
    ("native::bounded_view_only", "self.last.map_or(key, |last| pts > last)", "self.last.map_or(true, |last| pts >= last)",
     "only fresh approved pictures and earned viewer receipts cross"),
    ("native::bounded_view_only", "(View, Event::Rendered) if", "(_, Event::Rendered) if",
     "only fresh approved pictures and earned viewer receipts cross"),
    ("device_introduction_is_bounded", "0 => Self::Identify", "0 => Self::Preview",
     "discovery cannot request live media"),
    ("linked_media_authority", "self.picture = false;", "self.picture = true;",
     "desktop control must wait for its own picture"),
    ("linked_media_authority", "self.allows::<grant::AppPreview>()", "true",
     "preview cannot cross the desktop boundary"),
    ("app_command_scope", "self.allows::<grant::AppControl>() && AppCommand::decode", "true && AppCommand::decode",
     "app actions need exact direction and no desktop grant"),
    ("app_command_scope", "5 => Self::Playback", "6 => Self::Playback",
     "only the five Bluefin actions can cross the app boundary"),
    ("display::exact_display", "!monitors.contains(&target)", "false",
     "admit exactly one unambiguous selected display"),
    ("display::exact_display", "a.overlaps(*b)", "false",
     "admit exactly one unambiguous selected display"),
    ("linked_media_authority", "self.picture && self.flags.is_some_and(|flags| flags & 1 != 0)", "self.picture",
     "only a picture and explicit control grant admit viewer input"),
    ("linked_media_authority", "self.flags.is_some_and(|flags| flags & 2 != 0)", "true",
     "audio requires an explicit grant"),
    ("linked_callbacks_observe_retirement", "!revoked.load(std::sync::atomic::Ordering::Acquire)", "true",
     "linked callbacks require an unretired channel"),
    ("linked_personal_passkeys_both_required", "self.phase == LinkedProofPhase::Ready", "self.phase != LinkedProofPhase::Closed",
     "a linked transport alone grants no screen callbacks"),
    ("linked_passkey_gate_inductive", "(true, ScreenRole::Share, LinkedProofPhase::Remote)", "(true, ScreenRole::Share, LinkedProofPhase::Fresh)",
     "a wrong missing or reordered proof terminates admission"),
    ("linked_passkey_gate_inductive", "(true, ScreenRole::View, LinkedProofPhase::Local)", "(true, ScreenRole::View, LinkedProofPhase::Fresh)",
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


def control_boundary(inputs, media, ui):
    # These bind the implementation around the proved protocol. Browser and OS
    # behavior require separate runtime checks and are not modeled by Kani.
    for fragment in (
        "let approved = false", "control.disabled = true", "control.type = 'checkbox'",
        "void share(audio.checked, !control.disabled && control.checked)",
        "if (!wholeMonitor(screen)) return finish(",
        "if (!await allowDesktop(screen) || done || !wholeMonitor(screen) || !personalRemoteAvailable()) return controlEnded()",
        "enqueue(Uint8Array.of(1, +approved | (soundTrack ? 2 : 0)))",
        "if (sending) return applyInput(frame)", "if (!sending || !approved || !native || !screen || !wholeMonitor(screen)",
        "runtime.connect(hostExtension, {name:inputLabel})", "value !== 'approved' || approved || done || !wholeMonitor(screen)",
        "queue.length >= 32", "backlog + frame.byteLength > 3145728",
        "native?.disconnect()", "permit = undefined", "queue.length = backlog = 0",
        "screen.getSettings().displaySurface === 'monitor'", "permit(frame) === true",
        "if (done || !linked || !personalRemoteAvailable() || !permit) return false",
    ):
        require(fragment in media, f"Missing explicit desktop control boundary {fragment}")
    require(all(word not in media for word in ("RTCPeerConnection", "WebSocket", "RTCDataChannel", "WebTransport", "createDataChannel(")),
            "Linked media cannot open a separate transport")
    require("!controlOffered || !authorized(bytes)" in media and "data[0] !== 4 || !authorized(data.subarray(1))" in media,
            "Both input directions require a current Rust permit")
    share = media[media.index("async function share(audio, control)"):]
    require(share.index("if (!wholeMonitor(screen))") < share.index("await allowDesktop(screen)")
            < share.index("enqueue(Uint8Array.of(1,") < share.index("void encodeVideo(screen)"),
            "Monitor approval and a unique control grant must precede controlled media")
    for fragment in ("std::rc::Rc::downgrade(&route)", "weak.upgrade().is_some_and(|route| route.current())",
                     "protocol::decode(&bytes).is_some_and(|action| held.apply(&action))"):
        require(fragment in ui, f"Missing route-owned input permit {fragment}")
    native, extension = (inputs[p].decode() for p in (HOST, EXTENSION))
    manifest = json.loads(inputs[MANIFEST])
    require(manifest["permissions"] == ["nativeMessaging"]
            and manifest["externally_connectable"]["matches"] == ["https://bluefin.mov/*"],
            "The extension exposes only the first-party native-messaging bridge")
    for fragment in (
        "sender.frameId === 0 && !sender.id", "sender.origin === 'https://bluefin.mov'",
        "new URL(sender.url).pathname === '/'", "typeof sender.url === 'string'",
        "sender.url.startsWith('https://bluefin.mov/')", "if (busy || page.name !== 'bluefin-desktop/1' || !trusted(page.sender))",
        "chrome.runtime.connectNative('mov.bluefin.remote')", "!confirmed || pending >= 64",
        "frame.length < 1 || frame.length > 5", "frame[0] > 5", "Number.isInteger(n) && n >= 0 && n <= 255",
    ):
        require(fragment in extension, f"Missing native-messaging ownership boundary {fragment}")
    for fragment in (
        "launch(std::env::args_os().skip(1))", "Some(EXTENSION) => Ok(None)", 'Some("bluefin-desktop/1")',
        "Desktop::open(requested)", "Bounds::parse(raw.to_str().ok_or(())?).map(Some)",
        "const MAX_JSON: usize = 21", "mpsc::sync_channel(32)", "sent.elapsed() > Duration::from_millis(500)",
        "io::stdin().lock()", "io::stdout().lock()", "Drop for Session<D>", "let _ = self.release();",
        "installation.try_lock().is_err()", "tx.try_send((Instant::now(), message)).is_err()",
        "closed.store(true, Ordering::Release)", "retired.load(Ordering::Acquire)",
    ):
        require(fragment in native, f"Missing bounded attended host lifetime {fragment}")
    shell = inputs[APP / "main.cjs"].decode()
    for fragment in (
        "app.enableSandbox()", "contextIsolation: true", "nodeIntegration: false", "webSecurity: true",
        "frame === web.mainFrame", "e.sender === web && trusted(e.senderFrame)",
        "!firstParty(securityOrigin) || !userGesture", "cancelId:0, defaultId:0",
        "grant.ticket !== ticket || grant.frame !== frame", "performance.now() >= grant.until",
        "spawn(helper, [protocol, grant.rect]", "run.frame !== e.senderFrame || run.ticket !== ticket",
        "run.replies.send(data)", "web.on('render-process-gone', stop)",
    ):
        require(fragment in shell, f"Missing attended desktop boundary {fragment}")
    require("TcpListener" not in native and "UdpSocket" not in native,
            "Input must not expose an additional network listener")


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
    require("pub use crate::web_device_links::remote::{IncomingScreen, RemoteTarget, ScreenRoute};" in bridge
            and "rooms::Channel<rooms::Game>" in bridge and "rooms::Meeting<rooms::Game>" in bridge,
            "Missing typed linked device handoff")
    # Bind the platform boundaries in the receipt. These are source
    # integration checks. Browser behavior has its own integration tests.
    owner, ui, vault, media = (inputs[p].decode() for p in (OWNER, UI, VAULT, MEDIA))
    require("remote::listen(cx);" in inputs[SETTINGS].decode()
            and "device_links_restore().await" in ui and "RemoteTarget::listen(accepting, prove" in ui,
            "Startup must restore the signed-in owner's journal before listening")
    require("owner.publish_remote();" in owner and "self.publish_remote();" in owner
            and "self.revoke_remote();" in owner and "owner.revoke_remote();" in owner,
            "Missing journal retirement boundary")
    target = inputs[LINKED_BRIDGE].decode()
    for fragment in ("ScreenInbox::listen(", "inbox.next(&owner.peers)", "target.select(Role::Share)",
                     "link.channel(&prove)", "if route.current() && available()", "select(retired, serve)"):
        require(fragment in target, f"Missing protected incoming request boundary {fragment}")
    require(target.index("link.channel(&prove)") < target.index("offer(IncomingScreen"),
            "Do not show requests before personal authentication")
    require("route: std::rc::Rc::downgrade(&route)" in ui and "action.route.upgrade()" in ui
            and "if !route.current() || !can_apply()" in ui and "AppCommand::decode(*code)" in ui,
            "The GPUI owner must recheck the live command before dispatch")
    require("link.channel(prove).await" in ui and "route.revoked()" in ui
            and ui.index("link.channel(prove).await") < ui.index('&"ready".into()'),
            "The browser must not receive ready before mutual authentication")
    personal = vault.split("async function personalAuthorities(", 1)[-1].split("function updateAuthority(", 1)[0]
    require("personalAuthorities(stable, header.id, credential.response)" in vault
            and "bluefin/remote/1" in personal and "Bluefin Remote session proof v1" in personal
            and "(auth[32] & 5) !== 5" in personal and "close() { key = undefined }" in personal
            and "const updates = updateAuthority(material, id)" in personal
            and "bluefin/update/1" in vault and "close() { material = undefined }" in vault,
            "Missing user-verified, revocable Remote authority")
    require("!personalRemoteAvailable()" in media and "type === 'ready'" in media
            and "type === 'invite'" not in media,
            "Screen media must remain linked and personally authenticated")
    require("ScreenIntent::Identify => None" in text and "if reply != intent { return None; }" in text
            and "let (peer, None) = channel.introduce(platform(), Some(ScreenIntent::Identify))" in ui
            and "if let Some((intent, channel)) = request" in target,
            "Discovery must never deliver a session to the UI")
    require("document.querySelector('body > canvas')" in media
            and "const stream = canvas.captureStream()" in media
            and "flightPreview + encoding >= 3" in media
            and "backlog > 131072" in media
            and "if (data === 'preview') {" in media
            and "if (!e.isTrusted || done || preview.disabled || !canApplyRemoteCommand()) return" in media
            and "enqueue(Uint8Array.of(10, 2))\n            startPreview(saveData.checked)" in media
            and "if (!e.isTrusted || done || controls.disabled || !canApplyRemoteCommand()) return" in media
            and "enqueue(Uint8Array.of(10, 1))" in media
            and "if (surface && (!surface.isConnected || !canApplyRemoteCommand()))" in media,
            "Preview must stay on the foreground GPUI surface")
    for fragment in ("HostWindow::snapshot()", "window.revoked()", "stop_host(includes.as_ref())",
                     "check.includes(&key)", "begin_host(includes.as_ref())"):
        require(fragment in ui, f"Missing desktop journal gate {fragment}")
    for fragment in ("!event.isTrusted || start.disabled || document.hidden || !live()",
                     "value !== 'approved' || armed || !live() || !wholeMonitor(display)",
                     "if (!live() || !armed || borrowed", "!validKey(key) || !includes(key)",
                     "endCall === end && includes(key)", "helper.postMessage([1])",
                     "if (loan && !loan.valid()) return false", "const live = () => !closed && personalRemoteAvailable()",
                     "display.onended = display.onmute = stop", "port.onDisconnect.addListener(failed)",
                     "revoke.onclick = stop", "for (const name of stops) window.addEventListener(name, stop)",
                     "if (!sending || !hostSession || !authorized(Uint8Array.of(0))) return false"):
        require(fragment in media, f"Missing local display lifetime check {fragment}")
    control_boundary(inputs, media, ui)
    target = inputs[LINKED_BRIDGE].decode()
    for fragment in (
        "&& !super::restricted_browser()",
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
        "prove(self.proof_context(binding, ScreenRole::View))", "prove(self.proof_context(binding, ScreenRole::Share))",
        "self.closed.load(std::sync::atomic::Ordering::Acquire)",
    ):
        require(fragment in linked, f"Missing personal passkey screen boundary {fragment}")
    require(linked.index("if !authorization.ready()") < linked.index("Ok(ProtectedScreen("),
            "Screen channel must follow passkey admission")
    protected = text.split("impl ProtectedScreen {",1)[1].split("enum Schedule {",1)[0]
    grant = text[text.index("/// A device description has no authority."):text.index("#[derive(Default)]\nstruct MediaBudget")]
    predicate, = re.findall(r"^        let active = \|\| (.*);$", protected, re.M)
    for fragment in ("active() && grant.lock()", "self.3.open(&buf)",
                     "!accept(peer, frame) || !receive(frame)", "!accept(local, &bytes) || self.3.seal(&mut bytes).is_err()", "while active()", "self.0.stream.io()", "if !budget.admit(peer, len)"):
        require(fragment in protected, f"Missing protected channel boundary {fragment}")
    require("bluefin/screen-linked/5" in linked and "Bluefin linked screen personal passkey v5" in linked
            and "Bluefin linked screen personal passkey v5" in vault, "Media must use the new service and personal proof")
    require(protected.index("!budget.admit(peer, len)") < protected.index("buf.resize(len, 0)"),
            "Validate a remote length before allocation")
    require("if frames > rate || !active() || !receive(&buf[..n])" in text
            and "while active() {\n                let Some((bytes, delay)) = send()" in text,
            "Screen callbacks must check retirement before dispatch")
    require("Ok(ProtectedScreen(connection, self.role, self.closed.clone(), permission))" in linked
            and "self.closed.store(true, std::sync::atomic::Ordering::Release)" in linked,
            "Linked channels must retain terminal retirement ownership")
    passkey = inputs[PASSKEY].decode()
    passkey = "mod grant {\n" + inputs[GRANTS].decode() + "\n}\nuse grant::{Operation,Scope};\n" + passkey
    require(passkey.count("// PRODUCTION_LINKED_CALLBACK_PREDICATE") == 1, "Missing callback proof boundary")
    passkey = passkey.replace("// PRODUCTION_LINKED_CALLBACK_PREDICATE", predicate)
    require(passkey.count("// PRODUCTION_LINKED_AUTHORIZATION") == 1, "Missing linked passkey proof input")
    passkey = passkey.replace("// PRODUCTION_LINKED_AUTHORIZATION", roles + "\n" + authority + "\n" + grant)
    template = inputs[HARNESS].decode()
    require(template.count("// PRODUCTION_STATE") == template.count("// PRODUCTION_CHANNELS") == 1,
            "Missing production proof inputs")
    return template.replace("// PRODUCTION_STATE", state).replace("// PRODUCTION_CHANNELS", "\n".join(methods)) + "\n" + passkey


def run(out, archive):
    require(ROOT not in out.parents and not out.exists(), "Expected a new external receipt file")
    inputs = read_inputs()
    source = production(inputs) + "\n" + inputs[LINKED_HARNESS].decode() + "\n" + inputs[CONTROL].decode()
    browser = inputs[CALLBACK].decode()
    for fragment in ("approval.present(elapsed(*opened), !self.ended())",
                     "approval.finish(elapsed(opened), !self.ended(), verified)",
                     "signature::UnparsedPublicKey::new(&signature::ED25519, &request[6..38])",
                     "digest::digest(&digest::SHA256, &request)", "reply.send(proofs)"):
        require(fragment in browser, "Missing live browser approval binding")
    source += "\n" + inputs[HERE / "approval.in"].decode().replace("// PRODUCTION_APPROVAL", inputs[APPROVAL].decode())
    bridge = inputs[BROWSER / "src/bridge.rs"].decode()
    for fragment in ("!chain.send(unit.oversized(), unit.keyframe)", "force || enc.references.need_idr.load",
                     "if !c.reserve_encoding()", "c.cancel_encoding()", "if output.discard_encoding()",
                     "unit.into_native_packet()", "output.complete_encoding(packet)"):
        require(fragment in bridge, "Missing ordered reference recovery binding")
    admission = inputs[BROWSER / "src/lib.rs"].decode()
    for fragment in ("q.encoding.push_back(Instant::now())", "q.encoding.pop_back()",
                     "q.encoding.pop_front().is_some()", "let Some(admitted) = q.encoding.pop_front()",
                     "q.submitted.push_back(admitted)"):
        require(fragment in admission, "Missing ordered hardware credit transfer")
    atom, = re.findall(r"(?sm)^#\[derive\(Default\)\]\nstruct References \{.*?^\}", bridge)
    send, = re.findall(r"(?sm)^impl References \{.*?^\}", bridge)
    source += "\n" + inputs[REFERENCES].decode().replace("// PRODUCTION_REFERENCES", atom + "\n" + send)
    avc = inputs[NATIVE].decode()
    bound, = re.findall(r"^pub const MAX_IN_FLIGHT: u8 = .*?;$", avc, re.M)
    credit, = re.findall(r"^pub fn has_frame_credit\(.*?^\}", avc, re.M | re.S)
    grant, = re.findall(r"^#\[derive\(Default, Debug, PartialEq, Eq, Clone, Copy\)\]\nstruct Grant .*?^impl Grant \{.*?^\}", avc, re.M | re.S)
    perms, = re.findall(r"^#\[derive\(Default, Debug, PartialEq, Eq, Clone, Copy\)\]\npub struct Permissions.*?^impl Permissions \{.*?^\}", avc, re.M | re.S)
    services, = re.findall(r"^struct Session \{.*?^impl Session \{.*?^\}", avc, re.M | re.S)
    pending = avc[avc.index("pub fn retry_delay_ms("):avc.index("pub struct NativeView(")]
    for fragment in ("state.accept(role, frame)", "Session::new(self.1)", "if ok && bytes == RENDERED",
                     "self.permits_input(role == ScreenRole::View)", "self.admit_audio(role == ScreenRole::Share",
                     "bytes == self.allowed.display()", "self.admit(role, event)", "Sample::parse(bytes)",
                     "Event::Picture(s.pts_us, s.parameters.is_some())"):
        require(fragment in avc, "Missing native screen grant binding")
    source += "\n" + inputs[NATIVE_HARNESS].decode().replace("// PRODUCTION_NATIVE_GRANT", bound + "\n" + credit + "\n" + grant + "\n" + perms + "\n" + services + "\n" + pending)
    # Extract the actual constructor, rectangle and selection logic without
    # linking the platform FFI or making assumptions about monitor ordering.
    platform = inputs[PLATFORM[0]].decode()
    bounds, = re.findall(r"(?s)(#\[derive\(Debug, Clone, Copy, PartialEq, Eq\)\]\npub struct Bounds .*?\nfn select\(.*?\n\})", platform)
    display = inputs[DISPLAY].decode()
    require(display.count("// PRODUCTION_DISPLAY") == 1, "Missing monitor selection proof boundary")
    source += "\n" + display.replace("// PRODUCTION_DISPLAY", bounds)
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
        (k / "protocol.rs").write_bytes(inputs[PROTOCOL] + b"\n" + inputs[HELD])
        kani = [tools["kani-driver"], "lib.rs", "--solver", "cadical", "-Z", "async-lib"]
        proof = forge.prove(k, tools["forge"], kani, ["lib.rs", "linked_screen.rs", "protocol.rs"], dict(kind="kani", harnesses=COVERS),
                            forge.fingerprint(sources), name="bluefin-screen", timeout_seconds=1200)
        report["proofs"].append(proof)
        for name, before, after, reason in FAULTS:
            forge.reject(k, kani + ["--harness", name], "lib.rs", before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(dict(harness=name, removed=before, replacement=after))

        for name, before, after, reason in LINKED_FAULTS:
            forge.reject(k, kani + ["--harness", name], "linked_screen.rs", before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(dict(harness=name, removed=before, replacement=after))

        for name, before, after, reason in PROTOCOL_FAULTS:
            forge.reject(k, kani + ["--harness", name], "protocol.rs", before, after,
                         f'Failed Checks: "{reason}"', 1)
            report["counterexamples"].append(dict(harness=name, removed=before, replacement=after))

    if archive:
        require(report["source_archive_sha256"] == forge.digest(archive.read_bytes()),
                "Source archive changed during verification")
    require(read_inputs() == inputs and forge.check_tools() == tools, "Inputs changed while proving")
    with out.open("x") as file:
        json.dump(report, file, indent=2)
    print("Bluefin CI SHA-256 screen", forge.digest(out.read_bytes()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True, help="New JSON receipt outside the checkout")
    parser.add_argument("--source-archive", type=Path, help="Check covered inputs in source.tar.gz")
    args = parser.parse_args()
    os.umask(0o077)
    run(args.out.resolve(), args.source_archive)
