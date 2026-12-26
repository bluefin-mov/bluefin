"""Refresh development profiles for a signed build without touching the original bundle."""
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone
import fcntl
import hashlib
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile


def read_profile(path):
    return plistlib.loads(subprocess.check_output(
        ["/usr/bin/security", "cms", "-D", "-i", path], stderr=subprocess.DEVNULL))


def key(profile):
    return (profile["Entitlements"]["application-identifier"],
            tuple(sorted(profile["TeamIdentifier"])), tuple(sorted(profile["Platform"])))


def fresh(profile, now):
    return (profile["CreationDate"] >= now - timedelta(minutes=10)
            and profile["ExpirationDate"] > now)


def suitable(candidate, original, udid):
    return (key(candidate) == key(original)
            and candidate["Entitlements"].get("get-task-allow") is True
            and candidate["ExpirationDate"] >= original["ExpirationDate"]
            and udid in candidate.get("ProvisionedDevices", []))


def installed_profiles(folder):
    for path in folder.glob("*.mobileprovision"):
        try:
            yield path, read_profile(path)
        except (subprocess.CalledProcessError, plistlib.InvalidFileException):
            continue


def select(profiles, required, udid, now):
    chosen = {}
    for path, profile in profiles:
        k = key(profile)
        if k not in required or not suitable(profile, required[k], udid) or not fresh(profile, now):
            continue
        if k not in chosen or profile["ExpirationDate"] > chosen[k][1]["ExpirationDate"]:
            chosen[k] = path, profile
    return chosen


def issue(project, scheme, udid, folder, required, tmp):
    # Xcode may reuse a still-valid profile. Hide only this team's matching
    # development profiles for the signing pass, then restore every prior file.
    parked = Path(tempfile.mkdtemp(prefix=".bluefin-sign-", dir=folder))
    try:
        for path, profile in installed_profiles(folder):
            if (key(profile) in required and profile["Entitlements"].get("get-task-allow")
                    and udid in profile.get("ProvisionedDevices", [])):
                path.rename(parked / path.name)
        subprocess.run(["/usr/bin/xcodebuild", "-project", project, "-scheme", scheme,
                        "-configuration", "Debug", "-destination", "id=" + udid,
                        "-derivedDataPath", tmp / "Signing", "-allowProvisioningUpdates", "build"],
                       check=True, timeout=900, stdout=subprocess.DEVNULL)
    finally:
        for old in parked.iterdir():
            destination = folder / old.name
            if destination.exists():
                if old.read_bytes() == destination.read_bytes():
                    old.unlink()
                    continue
                destination = folder / (hashlib.sha256(old.read_bytes()).hexdigest() + ".mobileprovision")
            old.replace(destination)
        parked.rmdir()


def resign(bundle, replacement):
    path, profile = replacement
    ids = subprocess.check_output(["/usr/bin/security", "find-identity", "-v", "-p", "codesigning"],
                                  text=True).upper()
    fingerprints = (hashlib.sha1(cert).hexdigest().upper() for cert in profile["DeveloperCertificates"])
    identity = next((fp for fp in fingerprints if fp in ids), None)
    if not identity:
        raise SystemExit("No local development identity for the new profile.")
    def entitlements():
        return plistlib.loads(subprocess.check_output(
            ["/usr/bin/codesign", "-d", "--entitlements", ":-", bundle], stderr=subprocess.DEVNULL))
    before = entitlements()
    shutil.copyfile(path, bundle / "embedded.mobileprovision")
    subprocess.run(["/usr/bin/codesign", "--force", "--sign", identity, "--timestamp=none",
                    "--preserve-metadata=identifier,entitlements,requirements,flags,runtime",
                    "--generate-entitlement-der", bundle], check=True)
    if entitlements() != before:
        raise SystemExit("Unexpected entitlement change while refreshing development profiles.")


@contextmanager
def renewed(app, device, project=None, scheme=None):
    bundles = {p.parent.relative_to(app): (p, read_profile(p))
               for p in app.rglob("embedded.mobileprovision")}
    if not bundles or not any(v["Entitlements"].get("get-task-allow") for _, v in bundles.values()):
        yield app  # Distribution builds follow their own signing policy.
        return
    udid = device["hardwareProperties"]["udid"]
    required = {key(v): v for _, v in bundles.values()}
    if Path(".") not in bundles or not all(suitable(v, v, udid) for v in required.values()):
        raise SystemExit("Check the development team and device for every embedded target.")
    folder = Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles"
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="bluefin-sign-") as scratch, (folder / ".bluefin.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        tmp = Path(scratch)
        def candidates():
            return select([*bundles.values(), *installed_profiles(folder)], required, udid,
                          datetime.now(timezone.utc).replace(tzinfo=None))
        chosen = candidates()
        if chosen.keys() != required.keys():
            if not project:
                projects = list(Path(__file__).resolve().parents[1].glob("Bluefin*.xcodeproj"))
                if len(projects) != 1:
                    raise SystemExit("Specify --signing-project for this build so Xcode can renew its profiles.")
                project = projects[0]
            issue(project, scheme or app.stem, udid, folder, required, tmp)
            chosen = candidates()
        if chosen.keys() != required.keys():
            raise SystemExit("Xcode did not issue current profiles for every target. Existing install preserved.")
        if any(chosen[key(v)][0] != p for p, v in bundles.values()):
            staged = tmp / app.name
            subprocess.run(["/usr/bin/ditto", app, staged], check=True)
            for relative in sorted(bundles, key=lambda p: len(p.parts), reverse=True):
                resign(staged / relative, chosen[key(bundles[relative][1])])
            subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", staged], check=True)
            app = staged
        print("Earliest signed profile expiration", min(v["ExpirationDate"] for _, v in chosen.values()), "UTC")
        yield app
