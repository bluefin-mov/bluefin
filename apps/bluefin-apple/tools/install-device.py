#!/usr/bin/env python3
"""Install a signed Bluefin build on a paired Apple device by CoreDevice UUID."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import signal
import subprocess
import tempfile
import time
import uuid

SERVICE = "com.apple.CoreDevice.remotepairingd"


def enrolled_install(identifier, app, info, release=None):
    if info.get("CFBundleSupportedPlatforms") != ["iPhoneOS"]:
        return False
    folder = Path.home() / "Library/Application Support/Bluefin/PhoneUpdates"
    if not (folder / "state.json").is_file():
        return False
    if folder.is_symlink() or folder.stat().st_uid != os.getuid() or folder.stat().st_mode & 0o077:
        raise SystemExit("The enrolled phone worker directory must be private.")
    cmd = ["/usr/bin/python3", "-I", "-B", folder / "phone_renewal.py"]
    if release is None:
        cmd.extend(["dispatch", str(identifier), app])
    else:
        cmd.extend(["dispatch-release", str(identifier), app, release.verifier.absolute(),
                    release.publisher_pin.absolute(), release.signature.absolute(),
                    release.state.absolute(), str(release.installed)])
    result = subprocess.run(cmd, timeout=1200)
    if result.returncode == 64:
        return False
    if result.returncode == 75:
        raise SystemExit("Bluefin update queued on this Mac. Installation is still pending.")
    if result.returncode:
        raise SystemExit("The enrolled phone worker could not confirm installation.")
    return True


def find_device(devices, identifier):
    # iPhones can have the same name and their Bonjour names change.
    for device in devices:
        if device["identifier"].lower() == str(identifier) and device["hardwareProperties"].get("reality") == "physical":
            return device
    raise SystemExit("The specified physical device is missing from Xcode.")


def paired_device(tool, identifier):
    with tempfile.TemporaryDirectory(prefix="bluefin-devices-") as tmp:
        output = Path(tmp) / "devices.json"
        subprocess.run([*tool, "list", "devices", "--timeout", "30", "--json-output", output],
                       check=True, stdout=subprocess.DEVNULL, timeout=50)
        device = find_device(json.loads(output.read_bytes())["result"]["devices"], identifier)
    p = device["connectionProperties"]
    if p.get("pairingState") != "paired":
        raise SystemExit("Use Xcode to trust this device first.")
    return device


def stale(device):
    p = device["connectionProperties"]
    return (p.get("tunnelState") == "unavailable" and p.get("pairingState") == "paired"
            and p.get("authenticationType") == "manualPairing"
            and device["deviceProperties"].get("developerModeStatus") == "enabled"
            and not p.get("transportType"))


def refresh_discovery():
    # Only the current login's launchd service. Never remove a trust record,
    # change network settings, or terminate a system-wide daemon.
    if os.geteuid() == 0:
        raise SystemExit("Run from the Mac user's graphical login without sudo.")
    jobs = subprocess.check_output(["/bin/launchctl", "list"], text=True)
    for row in jobs.splitlines():
        parts = row.split()
        if len(parts) != 3 or parts[-1] != SERVICE or not parts[0].isdigit():
            continue
        pid = int(parts[0])
        process = subprocess.check_output(["/bin/ps", "-p", str(pid), "-o", "comm="], text=True)
        if pid > 1 and Path(process.strip()).name == "remotepairingd":
            os.kill(pid, signal.SIGTERM)
            return
    raise SystemExit("The user's pairing service could not be identified safely.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device", type=uuid.UUID, help="CoreDevice identifier from devicectl list devices")
    parser.add_argument("app", type=Path)
    parser.add_argument("--recover-wireless", action="store_true",
                        help="Allow one refresh of this login's Apple pairing service if discovery is stale")
    parser.add_argument("--signing-project", type=Path, help="Xcode project for development profile renewal")
    parser.add_argument("--signing-scheme", help="Development signing scheme, if different from the app name")
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--local-development", action="store_true",
                       help="install a locally built Xcode development app only")
    modes.add_argument("--signature", type=Path, help="detached Bluefin release manifest")
    parser.add_argument("--publisher-pin", type=Path)
    parser.add_argument("--state", type=Path, help="trusted per-device release checkpoint")
    parser.add_argument("--verifier", type=Path, help="independently installed Bluefin verifier")
    parser.add_argument("--installed", type=int, help="independently confirmed current build")
    args = parser.parse_args()
    trust = (args.publisher_pin, args.state, args.verifier, args.installed)
    if args.local_development and any(v is not None for v in trust):
        parser.error("Local development cannot override a release policy.")
    if args.signature and (not all(trust) or args.signing_project or args.signing_scheme):
        parser.error("Use complete release inputs and a final signed bundle without profile changes.")
    if args.app.is_symlink():
        parser.error("Use the original application directory.")
    app = args.app.resolve(strict=True)
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
    info = plistlib.loads((app / "Info.plist").read_bytes())
    # A valid signature on each target does not guarantee that the Watch app
    # refers to this installation's iPhone bundle after private provisioning.
    for watch in (app / "Watch").glob("*.app"):
        companion = plistlib.loads((watch / "Info.plist").read_bytes()).get("WKCompanionAppBundleIdentifier")
        if companion != info["CFBundleIdentifier"]:
            raise SystemExit("Rebuild the Watch app with WKCompanionAppBundleIdentifier set to the iPhone app's bundle ID.")
    if args.local_development:
        from device_profiles import read_profile, renewed
        profile = read_profile(app / "embedded.mobileprovision")
        if profile["Entitlements"].get("get-task-allow") is not True:
            parser.error("Only explicit development builds may use local signing.")
    if enrolled_install(args.device, app, info, args if args.signature else None):
        return
    tool = subprocess.check_output(["/usr/bin/xcrun", "--find", "devicectl"], text=True).strip()
    # Some Xcode releases install a zsh shim that can hang while loading the
    # login's shell customizations, before devicectl's own timeout starts.
    with open(tool, "rb") as stream:
        wrapper = stream.readline(32).strip() == b"#!/bin/zsh"
    tool = ["/bin/zsh", "-f", tool] if wrapper else [tool]
    device = paired_device(tool, args.device)
    platform = device["hardwareProperties"]["platform"]
    if platform.lower() not in {"ios", "tvos"} or info.get("CFBundleSupportedPlatforms") != [
        "iPhoneOS" if platform.lower() == "ios" else "AppleTVOS"
    ]:
        raise SystemExit("Build and device platforms do not match.")
    if args.recover_wireless and stale(device):
        print("Refreshing wireless discovery once. Existing pairings are preserved.", flush=True)
        refresh_discovery()
        for _ in range(6):
            time.sleep(2)
            device = paired_device(tool, args.device)
            if device["connectionProperties"].get("tunnelState") in {"connected", "disconnected"}:
                break
    # A paired device may accept a Wi-Fi install even when a separate
    # lock-state or app-inventory query is unavailable. Let CoreDevice
    # authorize the transfer and report any failure from the install itself.
    if args.local_development:
        candidate = renewed(app, device, args.signing_project, args.signing_scheme)
    else:
        from release_bundle import verified_bundle
        candidate = verified_bundle(app, platform.lower(), args)
    with candidate as signed:
        if plistlib.loads((signed / "Info.plist").read_bytes()) != info:
            raise SystemExit("Application metadata changed before handoff.")
        print(f"Installing {info['CFBundleIdentifier']} build {info['CFBundleVersion']} on {platform}", flush=True)
        subprocess.run([*tool, "device", "install", "app", "--device", str(args.device),
                        "--timeout", "210", signed], check=True)
        if args.signature:
            print("Verify the installed build on the device before recording the release checkpoint.")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        raise SystemExit(str(error)) from None
