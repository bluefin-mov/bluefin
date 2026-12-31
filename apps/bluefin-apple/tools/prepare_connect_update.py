"""Prepare one private, signed Bluefin package for an approved Connect transfer.

This helper only runs on a trusted signing Mac. Nothing is installed or served.
The digest and release attributes are for independent local approval at both ends.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile
import zipfile

from device_profiles import read_profile


def inspect_bundle(app, bundle_id, build, now, device=None):
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
    info = plistlib.loads((app / "Info.plist").read_bytes())
    platforms = info.get("CFBundleSupportedPlatforms")
    platform = {("iPhoneOS",): "ios", ("AppleTVOS",): "tvos"}.get(tuple(platforms or []))
    if (platform is None or info.get("CFBundleIdentifier") != bundle_id
            or build <= 0 or info.get("CFBundleVersion") != str(build)):
        raise ValueError("Wrong signing target, platform or build")
    root = read_profile(app / "embedded.mobileprovision")
    team = root["TeamIdentifier"]
    if not team:
        raise ValueError("Missing signing team")
    for bundle in [app, *app.rglob("*.appex"), *app.rglob("*.app")]:
        metadata = plistlib.loads((bundle / "Info.plist").read_bytes())
        profile = root if bundle == app else read_profile(bundle / "embedded.mobileprovision")
        if device is not None and (not device or device not in profile.get("ProvisionedDevices", [])):
            raise ValueError("The target is missing from a provisioning profile")
        if bundle.parent == app / "Watch" and metadata.get("WKCompanionAppBundleIdentifier") != bundle_id:
            raise ValueError("Watch companion does not match this phone app")
        if (profile["TeamIdentifier"] != team or profile["ExpirationDate"] <= now
                or profile["CreationDate"] > now
                or profile["Entitlements"]["application-identifier"]
                not in {prefix + "." + metadata["CFBundleIdentifier"]
                        for prefix in profile["ApplicationIdentifierPrefix"]}):
            raise ValueError("Expired or mismatched embedded provisioning profile")
    return platform


def verify_package(package, bundle_id, build, device=None):
    """Verify the freshly created private archive, never untrusted incoming files."""
    size = package.stat().st_size
    if not 0 < size <= 512 * 1024 * 1024:
        raise ValueError("Package exceeds the Connect update limit")
    with zipfile.ZipFile(package) as z:
        if "Payload/Bluefin.app/Info.plist" not in z.namelist() or z.testzip() is not None:
            raise ValueError("Invalid archive")
    with tempfile.TemporaryDirectory(dir=package.parent) as work:
        subprocess.run(["/usr/bin/ditto", "-x", "-k", package, work], check=True)
        platform = inspect_bundle(Path(work) / "Payload/Bluefin.app", bundle_id, build,
                                  datetime.now(timezone.utc).replace(tzinfo=None), device)
    digest = hashlib.sha256()
    with package.open("rb") as stream:
        for block in iter(lambda: stream.read(65536), b""):
            digest.update(block)
    return dict(platform=platform, build=build, bytes=size, sha256=list(digest.digest()))


def prepare(app, bundle_id, build, destination, device=None):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError("Refusing to replace an existing release")
    with tempfile.TemporaryDirectory(dir=destination.parent) as work:
        payload = Path(work) / "Payload"
        payload.mkdir(mode=0o700)
        package = Path(work) / "signed.ipa"
        staged = payload / "Bluefin.app"
        subprocess.run(["/usr/bin/ditto", "--norsrc", app, staged], check=True)
        inspect_bundle(staged, bundle_id, build, datetime.now(timezone.utc).replace(tzinfo=None), device)
        subprocess.run(["/usr/bin/ditto", "-c", "-k", "--keepParent", "--norsrc", payload, package], check=True)
        package.chmod(0o600)
        release = verify_package(package, bundle_id, build, device)
        os.link(package, destination)
    return release


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--bundle-id", required=True)
    parser.add_argument("--build", type=int, required=True)
    parser.add_argument("--device-file", type=Path, help="Private local file with the target UDID")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[3]
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    subprocess.run([sys.executable, "-I", "-B", root / "gates/connect/release.py", commit, "apple"],
                   cwd=root, check=True, stdout=sys.stderr)
    device = args.device_file.read_text().strip() if args.device_file is not None else None
    print(json.dumps(prepare(args.app, args.bundle_id, args.build, args.destination, device)))
