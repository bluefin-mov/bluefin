#!/usr/bin/env python3
"""A per-user Mac agent for one explicitly enrolled development iPhone.

Signing is independent of delivery. No network listener or phone account
credentials. Only a local release job can submit a new build.
"""
import argparse
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import uuid

# Isolated Python omits the script's directory. Only import local tools
# from the protected directory containing this worker.
import sys
if sys.flags.isolated:
    sys.path.insert(0, str(Path(__file__).resolve().parent))

from device_profiles import fresh, installed_profiles, key, read_profile, resign, select, suitable

HOME = Path.home() / "Library/Application Support/Bluefin/PhoneUpdates"
PROFILES = Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles"
RENEW = timedelta(hours=72)
RETRY = timedelta(hours=3)
LABEL = "local.bluefin.phone.renew"
CONTROL = ["/usr/bin/xcrun", "devicectl"]


def now():
    return datetime.now(timezone.utc).replace(tzinfo=None, microsecond=0)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def atomic(path, value):
    data = json.dumps(value, sort_keys=True).encode()
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as out:
        out.write(data)
        out.flush()
        os.fsync(out.fileno())
    os.replace(out.name, path)


def run(cmd, timeout=60, cwd=None):
    return subprocess.check_output(cmd, timeout=timeout, stderr=subprocess.DEVNULL, cwd=cwd)


def ctl(args, timeout=25):
    with tempfile.TemporaryDirectory(dir=HOME) as tmp:
        out = Path(tmp) / "result.json"
        run([*CONTROL, *args, "--timeout", str(timeout), "--json-output", out], timeout + 30)
        return json.loads(out.read_bytes())["result"]


def paired_device(identifier):
    devices = ctl(["list", "devices"])["devices"]
    matches = [d for d in devices if d["identifier"].lower() == identifier.lower()
               and d["hardwareProperties"].get("reality") == "physical"
               and d["hardwareProperties"].get("platform", "").lower() == "ios"
               and d["connectionProperties"].get("pairingState") == "paired"]
    require(len(matches) == 1, "Paired iPhone unavailable")
    return matches[0]


def paired(identifier):
    return paired_device(identifier)["hardwareProperties"]["udid"]


def delivery_status(state):
    """Read Apple's device list without requesting a connection or queuing a release."""
    at = now()
    result = dict(checked_utc=at.isoformat(), last_confirmed_build=state["installed"],
                  last_confirmed_utc=state.get("confirmed"), pending=state["pending"],
                  prepared_build=state["build"], prepared_expires_utc=state["expires"],
                  last_installed_expires_utc=state.get("installed_expires"),
                  renewal_due=action(state, at) in ("sign", "retry_signing"))
    config = state["config"]
    try:
        device = paired_device(config["id"])
    except (KeyError, ValueError, OSError, subprocess.SubprocessError):
        return dict(result, apple_connection="unavailable")
    if device["hardwareProperties"].get("udid") != config["udid"]:
        return dict(result, apple_connection="pairing_changed")
    properties = device["connectionProperties"]
    tunnel = properties.get("tunnelState")
    # A remembered localNetwork transport can remain in the list for an
    # offline phone. It cannot identify a current network or prove delivery.
    if tunnel not in ("connected", "connecting", "disconnected", "unavailable"):
        tunnel = "unknown"
    return dict(result, apple_connection=tunnel)


def inventory(config):
    require(paired(config["id"]) == config["udid"], "Pairing changed")
    apps = ctl(["device", "info", "apps", "--device", config["id"],
                "--bundle-id", config["bundle"]])["apps"]
    require(len(apps) == 1 and apps[0].get("builtByDeveloper") is True
            and apps[0]["bundleIdentifier"] == config["bundle"], "Development app not present")
    return int(apps[0]["bundleVersion"])


def inspect(app, udid, pinned=None):
    run(["/usr/bin/codesign", "--verify", "--deep", "--strict", "-R=anchor apple generic", app])
    info = plistlib.loads((app / "Info.plist").read_bytes())
    require(info.get("CFBundleSupportedPlatforms") == ["iPhoneOS"]
            and not list(app.rglob("*.xctest")), "Expected iPhone application")
    build = int(info["CFBundleVersion"])
    require(build > 0, "Invalid build")
    parts = [app, *app.rglob("*.appex"), *app.rglob("*.app")]
    require(len(parts) == 3 and sum(p.suffix == ".appex" for p in parts) == 1
            and len(list(app.rglob("embedded.mobileprovision"))) == len(parts),
            "Expected the phone, watch and widget")
    identity, profiles = {}, {}
    for part in parts:
        meta = plistlib.loads((part / "Info.plist").read_bytes())
        profile = read_profile(part / "embedded.mobileprovision")
        # Validate the original signer before allowing the Mac's own identity
        # to re-sign anything. A matching entitlement string alone is insufficient.
        with tempfile.TemporaryDirectory(dir=HOME) as scratch:
            prefix = str(Path(scratch) / "cert")
            run(["/usr/bin/codesign", "-d", "--extract-certificates=" + prefix, part])
            require(Path(prefix + "0").read_bytes() in profile["DeveloperCertificates"],
                    "Signer missing from profile")
        ent = plistlib.loads(run(["/usr/bin/codesign", "-d", "--entitlements", "-", "--xml", part]))
        team = ent["com.apple.developer.team-identifier"]
        require(meta["CFBundleVersion"] == str(build) and suitable(profile, profile, udid)
                and team in profile["TeamIdentifier"] and ent.get("get-task-allow") is True
                and ent["application-identifier"] == profile["Entitlements"]["application-identifier"]
                and ent["application-identifier"] in {
                    prefix + "." + meta["CFBundleIdentifier"] for prefix in profile["ApplicationIdentifierPrefix"]
                }, "Profile or application mismatch")
        if part != app and part.suffix == ".app":
            require(meta.get("WKCompanionAppBundleIdentifier") == info["CFBundleIdentifier"],
                    "Wrong watch companion")
        relative = str(part.relative_to(app))
        identity[relative] = [team, meta["CFBundleIdentifier"],
                              hashlib.sha256(plistlib.dumps(ent, sort_keys=True)).hexdigest()]
        profiles[relative] = profile
    require(len({v[0] for v in identity.values()}) == 1 and len({key(p) for p in profiles.values()}) == 3,
            "Inconsistent target identities")
    require(pinned is None or pinned == identity, "Application team or entitlements changed")
    return identity, profiles, build


def expiry(profiles):
    return min(p["ExpirationDate"] for p in profiles.values())


def destination(state, current):
    # An out-of-band update wins. Never downgrade or revive a removed app.
    require(current in (state["installed"], state["build"]) and current <= state["build"],
            "Unexpected installed build")
    return current


def action(state, at):
    if state.get("release"):
        return "deliver"
    until = datetime.fromisoformat(state["expires"])
    if state.get("refresh_requested") or until <= at + RENEW:
        if state.get("last_issue") and at < datetime.fromisoformat(state["last_issue"]) + RETRY:
            return "retry_signing"
        return "sign"
    return "deliver" if state["pending"] else "current"


@contextmanager
def parked_profiles(folder, required, udid):
    # Recover only files parked by an interrupted run of this agent.
    backup = folder / ".bluefin-phone-restore"
    backup.mkdir(mode=0o700, exist_ok=True)

    def restore():
        for old in backup.glob("*.mobileprovision"):
            dest = folder / old.name
            if dest.exists() and dest.read_bytes() != old.read_bytes():
                dest = folder / (hashlib.sha256(old.read_bytes()).hexdigest() + ".mobileprovision")
            old.replace(dest)

    restore()
    try:
        for path, profile in installed_profiles(folder):
            if key(profile) in required and suitable(profile, profile, udid):
                path.rename(backup / path.name)
        yield
    finally:
        restore()


def renew_profiles(config, profiles):
    required = {key(p): p for p in profiles.values()}
    udid = config["udid"]
    project = Path(config["project"])
    require(project.is_dir() and project.suffix == ".xcodeproj", "Missing signing project")

    def fresh_set():
        chosen = select(installed_profiles(PROFILES), required, udid, now())
        if chosen.keys() == required.keys() and all(
            chosen[k][1]["ExpirationDate"] > max(required[k]["ExpirationDate"], now() + RENEW)
            for k in required
        ):
            return {rel: chosen[key(p)] for rel, p in profiles.items()}

    with (PROFILES / ".bluefin.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        issued = fresh_set()
        if issued:
            return issued
        with parked_profiles(PROFILES, required, udid):
            with tempfile.TemporaryDirectory(dir=HOME) as temp:
                # Generic destination can issue profiles even with no phone on the LAN.
                try:
                    run(["/usr/bin/xcodebuild", "-project", project, "-scheme", "Mobile",
                         "-configuration", "Debug", "-allowProvisioningUpdates",
                         "-destination", "generic/platform=iOS", "-derivedDataPath", temp, "build"],
                        timeout=240, cwd=project.parent)
                except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
                    pass
            issued = fresh_set()
            if not issued:
                # A GUI login can have a working Apple team even when xcodebuild
                # has no current account. Build only the dedicated signing project.
                run(["/usr/bin/osascript", HOME / "issue_phone.applescript", project], timeout=270)
                issued = fresh_set()
            require(issued, "No fresh matching profiles")
            return issued


def store(state):
    atomic(HOME / "state.json", state)


def replace_candidate(state, app, build, expires, *, refresh=False, initial=False):
    # The only files pruned here are snapshots made by this agent.
    old = state.get("slot")
    slot = "signed-" + uuid.uuid4().hex + ".app"
    app.rename(HOME / slot)
    state.update(slot=slot, build=build, expires=expires.isoformat(), pending=not initial,
                 refresh_requested=refresh)
    if initial:
        state["installed_expires"] = state["expires"]
    state.pop("last_issue", None)
    store(state)
    if not state.get("release"):
        prune(old)


def prune(slot):
    if slot and slot.startswith("signed-") and len(slot) == 43 and Path(slot).name == slot:
        shutil.rmtree(HOME / slot, ignore_errors=True)


def cancel_release(state):
    """Recover the last confirmed local copy without lowering any release floor."""
    release = state.get("release")
    require(release and state["pending"] and release["installed"] == state["installed"],
            "No pending signed release")
    config = state["config"]
    require(inventory(config) == state["installed"], "Previous installation not confirmed")
    previous = release["previous_slot"]
    _, profiles, build = inspect(HOME / previous, config["udid"], config["targets"])
    require(build == state["installed"] and expiry(profiles).isoformat() == state["installed_expires"],
            "Previous snapshot changed")
    candidate = state["slot"]
    state.update(slot=previous, build=build, expires=state["installed_expires"], pending=False)
    del state["release"]
    store(state)
    prune(candidate)


def duplicate(source, app):
    # Re-sign on an APFS clone. The executable and artwork can stay shared.
    if source.stat().st_dev == app.parent.stat().st_dev:
        run(["/bin/cp", "-cR", source, app], timeout=180)
    else:
        run(["/usr/bin/ditto", "--norsrc", source, app], timeout=180)


def submit(state, source, initial=False, release=None):
    require(not state.get("release"), "Reconcile the previous verified update first")
    with tempfile.TemporaryDirectory(dir=HOME) as tmp:
        app = Path(tmp) / "Bluefin.app"
        if release:
            # Preserve the submitted inventory. Never re-sign or change a
            # queued distribution build before its first confirmed handoff.
            shutil.copytree(source, app, symlinks=True)
        else:
            duplicate(source.resolve(strict=True), app)
        config = state["config"]
        identity, profiles, build = inspect(app, config["udid"], config.get("targets"))
        at = now()
        require(expiry(profiles) > at and all(p["CreationDate"] <= at for p in profiles.values()),
                "Release outside validity period")
        refresh = False
        if initial:
            require(identity["."][1] == config["bundle"] and inventory(config) == build,
                    "Enrollment must match installed application")
            config["targets"] = identity
            state["installed"] = build
        else:
            require(build > state["build"], "Release is not newer")
            if not state["pending"]:
                state["installed_expires"] = state["expires"]
            refresh = (not all(fresh(p, at) for p in profiles.values()) or
                       expiry(profiles).isoformat() < state.get("installed_expires", ""))
        if release:
            check_release(release, app, build)
            release["previous_slot"] = state["slot"]
            state["release"] = release
            refresh = False
        replace_candidate(state, app, build, expiry(profiles), refresh=refresh, initial=initial)


def sign(state, source):
    require(not state.get("release"), "Cannot modify a pending signed release")
    config = state["config"]
    _, profiles, build = inspect(source, config["udid"], config["targets"])
    require(build == state["build"], "Snapshot changed")
    state["last_issue"] = now().isoformat()
    store(state)
    replacements = renew_profiles(config, profiles)
    with tempfile.TemporaryDirectory(dir=HOME) as temp:
        app = Path(temp) / "Bluefin.app"
        duplicate(source, app)
        try:
            for relative in sorted(profiles, key=lambda part: len(Path(part).parts), reverse=True):
                resign(app / relative, replacements[relative])
        except SystemExit as exc:
            raise ValueError("Signing identity or entitlements unavailable") from exc
        _, updated, new_build = inspect(app, config["udid"], config["targets"])
        require(build == new_build and expiry(updated) > now() + RENEW
                and all(updated[k]["ExpirationDate"] > p["ExpirationDate"] for k, p in profiles.items()),
                "Renewal did not extend every target")
        replace_candidate(state, app, build, expiry(updated))


def tool_digest(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as tool:
        for block in iter(lambda: tool.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def check_release(release, source, build, record=False):
    """Read the locally provisioned verifier and pin again on every retry."""
    from release_bundle import inventory as bundle_inventory
    require(tool_digest(release["verifier"]) == release["verifier_digest"] and
            tool_digest(release["pin"]) == release["pin_digest"], "Update trust inputs changed")
    with tempfile.TemporaryDirectory(dir=HOME) as tmp:
        package = Path(tmp) / "inventory"
        package.write_bytes(bundle_inventory(source, name=release["name"]))
        require(hashlib.sha256(package.read_bytes()).hexdigest() == release["digest"],
                "Signed bundle changed")
        signature = Path(tmp) / "signature"
        signature.write_bytes(release["manifest"].encode("utf-8"))
        command = [release["verifier"], "record" if record else "check", "ios",
                   str(release["installed"]), release["pin"], signature, package, release["checkpoint"]]
        verified = json.loads(run(command))
        require(verified["platform"] == "ios" and verified["build"] == build,
                "Unexpected signed build")


def deliver(state):
    config = state["config"]
    source = HOME / state["slot"]
    _, profiles, build = inspect(source, config["udid"], config["targets"])
    require(build == state["build"] and expiry(profiles) == datetime.fromisoformat(state["expires"])
            and expiry(profiles) > now(), "Release changed or expired")
    current = destination(state, inventory(config))
    release = state.get("release")
    if release:
        require(release["installed"] == state["installed"], "Installed build changed")
        check_release(release, source, build)
    if not release or current != build:
        ctl(["device", "install", "app", "--device", config["id"], str(source)], timeout=240)
    require(inventory(config) == build, "Post-install readback failed")
    if release:
        check_release(release, source, build, record=True)
        del state["release"]
    state.update(installed=build, installed_expires=state["expires"], pending=False,
                 confirmed=now().isoformat())
    store(state)
    if release:
        prune(release["previous_slot"])


def process(state, force=False, only_sign=False):
    work = "sign" if force else action(state, now())
    if work == "sign":
        sign(state, HOME / state["slot"])
        work = "deliver"
    if work == "deliver" and not only_sign:
        deliver(state)
        return "confirmed"
    return "prepared" if work == "deliver" else work


def dispatch(state, device, app, signed=None):
    """Handle only an explicit install of this enrolled phone and product."""
    config = state["config"]
    if str(device).lower() != config["id"].lower():
        return None
    info = plistlib.loads((app / "Info.plist").read_bytes())
    if info["CFBundleIdentifier"] != config["bundle"]:
        return None
    # Retain the release before the first CoreDevice operation. If discovery
    # or delivery fails, launchd will retry from the verified local snapshot.
    if signed is None:
        submit(state, app)
    else:
        from release_bundle import inventory as bundle_inventory, verified_bundle
        require(not state["pending"] and not state.get("release") and signed.installed == state["installed"],
                "Verify the enrolled build and reconcile outstanding updates first")
        require(int(info["CFBundleVersion"]) > state["build"], "Release is not newer")
        require(signed.signature.stat().st_size <= 65536, "Oversize signature")
        with verified_bundle(app, "ios", signed) as staged:
            release = dict(name=app.name, installed=signed.installed,
                           manifest=signed.signature.read_text(encoding="utf-8"),
                           digest=hashlib.sha256(bundle_inventory(staged)).hexdigest(),
                           pin=str(signed.publisher_pin.resolve(strict=True)),
                           pin_digest=tool_digest(signed.publisher_pin),
                           verifier_digest=tool_digest(signed.verifier),
                           verifier=str(signed.verifier.resolve(strict=True)),
                           checkpoint=str(signed.state.resolve(strict=True)))
            submit(state, staged, release=release)
    try:
        return process(state)
    except (OSError, ValueError, KeyError, subprocess.SubprocessError):
        return "queued"


def agent_spec():
    return {
        "Label": LABEL,
        "ProgramArguments": ["/usr/bin/python3", "-I", "-B", str(HOME / "phone_renewal.py"), "check"],
        "WorkingDirectory": str(HOME),
        "ProcessType": "Background",
        "RunAtLoad": True,
        "LimitLoadToSessionType": "Aqua",
        "StartInterval": 1800,
        "Umask": 0o077,
        "ThrottleInterval": 60,
    }


def enable():
    require((HOME / "state.json").is_file(), "Enroll before enabling renewal")
    require(Path(__file__).resolve().parent == HOME, "Install the local worker first")
    folder = Path.home() / "Library/LaunchAgents"
    folder.mkdir(parents=True, exist_ok=True)
    plist = folder / (LABEL + ".plist")
    spec = agent_spec()
    if plist.exists():
        require(plistlib.loads(plist.read_bytes()) == spec, "Existing job differs")
    else:
        with plist.open("xb") as f:
            plistlib.dump(spec, f)
    domain = "gui/" + str(os.getuid())
    job = domain + "/" + LABEL
    if subprocess.run(["/bin/launchctl", "print", job], stdout=subprocess.DEVNULL,
                      stderr=subprocess.DEVNULL).returncode:
        run(["/bin/launchctl", "bootstrap", domain, plist])
    else:
        run(["/bin/launchctl", "kickstart", job])


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="cmd", required=True)
    enroll = commands.add_parser("enroll")
    enroll.add_argument("device", type=uuid.UUID)
    enroll.add_argument("bundle")
    enroll.add_argument("project", type=Path)
    enroll.add_argument("app", type=Path)
    commands.add_parser("queue").add_argument("app", type=Path)
    install = commands.add_parser("dispatch")
    install.add_argument("device", type=uuid.UUID)
    install.add_argument("app", type=Path)
    signed = commands.add_parser("dispatch-release")
    signed.add_argument("device", type=uuid.UUID)
    for field in ("app", "verifier", "publisher_pin", "signature", "state"):
        signed.add_argument(field, type=Path)
    signed.add_argument("installed", type=int)
    commands.add_parser("enable")
    commands.add_parser("cancel-release", help="Recover the last verified installation after device readback")
    commands.add_parser("check")
    commands.add_parser("status", help="Show signing and Apple tunnel state without installing")
    commands.add_parser("prepare")
    args = parser.parse_args()
    HOME.mkdir(mode=0o700, parents=True, exist_ok=True)
    require(HOME.stat().st_uid == os.getuid() and not HOME.stat().st_mode & 0o077,
            "Worker directory must be private")
    if args.cmd == "enable":
        enable()
        return
    with (HOME / "job.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        path = HOME / "state.json"
        if args.cmd == "enroll":
            require(not path.exists(), "Phone already enrolled")
            state = dict(config=dict(id=str(args.device), bundle=args.bundle,
                                     udid=paired(str(args.device)), project=str(args.project.resolve(strict=True))))
            submit(state, args.app, initial=True)
            result = "enrolled"
        else:
            state = json.loads(path.read_bytes())
            if args.cmd == "status":
                print(json.dumps(delivery_status(state)))
                return 0
            if args.cmd == "queue":
                submit(state, args.app)
                result = "queued"
            elif args.cmd == "cancel-release":
                cancel_release(state)
                result = "cancelled"
            elif args.cmd in ("dispatch", "dispatch-release"):
                result = dispatch(state, args.device, args.app, args if args.cmd == "dispatch-release" else None)
                if result is None:
                    return 64  # Unenrolled target. Use the normal platform installer.
            else:
                result = process(state, force=args.cmd == "prepare", only_sign=args.cmd == "prepare")
        summary = dict(status=result, build=state["build"], expires_utc=state["expires"],
                       pending=state["pending"], checked_utc=now().isoformat())
        atomic(HOME / "status.json", summary)
        print(json.dumps(summary))
    if args.cmd == "queue":
        enable()
    if args.cmd in ("dispatch", "dispatch-release") and result != "confirmed":
        return 75  # Delivery pending, not a successful install.


if __name__ == "__main__":
    try:
        exit_code = main()
    except BlockingIOError:
        raise SystemExit("Another renewal is running")
    except Exception as exc:
        # The output can be logged by launchd. Never echo account or device fields.
        summary = dict(status="retry", error=type(exc).__name__, checked_utc=now().isoformat())
        if HOME.exists():
            atomic(HOME / "status.json", summary)
        raise SystemExit(json.dumps(summary))
    sys.exit(exit_code)
