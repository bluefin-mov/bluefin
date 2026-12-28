"""Produce or verify the exact final iOS or tvOS application inventory."""
import argparse
from contextlib import contextmanager
import fcntl
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import stat
import subprocess
import tempfile


def inventory(app, *, name=None):
    if app.is_symlink() or not app.is_dir():
        raise ValueError("Use an ordinary app directory.")
    entries = []
    # Propagate traversal errors. Never silently omit unreadable subtrees.
    def visit(folder):
        for item in sorted(folder.iterdir()):
            mode = item.lstat().st_mode
            entry = [item.relative_to(app).as_posix(), mode]
            entries.append(entry)
            if len(entries) > 100000 or len(os.fsencode(entry[0])) > 4096:
                raise ValueError("Oversize application inventory.")
            if stat.S_ISDIR(mode):
                visit(item)
            elif stat.S_ISREG(mode):
                with item.open("rb") as source:
                    digest = hashlib.sha256()
                    for block in iter(lambda: source.read(1024 * 1024), b""):
                        digest.update(block)
                    entry.extend([source.tell(), digest.hexdigest()])
            else:
                raise ValueError("Linked or special files are not allowed in a device release.")
    visit(app)
    if not (app / "Info.plist").is_file():
        raise ValueError("Missing application metadata.")
    return json.dumps(["bluefin/apple-bundle/1", name or app.name, app.stat().st_mode, entries],
                      ensure_ascii=True, separators=(",", ":")).encode("ascii")


@contextmanager
def verified_bundle(app, platform, args):
    """Hold a per-channel deployment lock through the CoreDevice handoff."""
    paths = [args.verifier, args.publisher_pin, args.signature, args.state]
    if not all(paths) or not args.installed or args.installed < 1:
        raise ValueError("Supply verifier, publisher pin, signature, installed build and state.")
    if any(p.is_symlink() or not p.is_file() or app in p.resolve().parents for p in paths):
        raise ValueError("Trust inputs must be independent regular files outside the bundle.")
    with tempfile.TemporaryDirectory(prefix="bluefin-release-") as tmp, args.state.open("rb") as checkpoint:
        # redb also locks its DB. Serialize deployments using a separate lock file.
        lock_path = args.state.with_name(args.state.name + ".deployment")
        with os.fdopen(os.open(lock_path, os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600), "r+b") as lease:
            fcntl.flock(lease, fcntl.LOCK_EX | fcntl.LOCK_NB)
            previous = lease.read(32)
            if previous and previous != str(args.installed).encode("ascii"):
                raise ValueError("Confirm the previous handoff and checkpoint before installing another release.")
            staged = Path(tmp) / app.name
            shutil.copytree(app, staged, symlinks=True)
            package = Path(tmp) / "inventory.json"
            package.write_bytes(inventory(staged))
            command = [str(args.verifier.resolve()), "check", platform, str(args.installed),
                       str(args.publisher_pin), str(args.signature), str(package), str(args.state)]
            release = json.loads(subprocess.check_output(command, timeout=60))
            info = plistlib.loads((staged / "Info.plist").read_bytes())
            if (release["platform"] != platform or str(release["build"]) != info["CFBundleVersion"]
                    or release["build"] <= args.installed
                    or not os.path.samestat(os.fstat(checkpoint.fileno()), args.state.stat())):
                raise ValueError("The verified release does not match this device update.")
            subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", staged], check=True)
            if package.read_bytes() != inventory(staged):
                raise ValueError("The staged app changed during verification.")
            # A timeout may occur after installation. Reserve the new floor
            # before handoff and require reconciliation even after a crash.
            lease.seek(0)
            lease.write(str(release["build"]).encode("ascii"))
            lease.truncate()
            lease.flush()
            os.fsync(lease.fileno())
            parent = os.open(lock_path.parent, os.O_RDONLY | os.O_DIRECTORY)
            try:
                os.fsync(parent)
            finally:
                os.close(parent)
            yield staged


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("output", type=Path)
    options = parser.parse_args()
    if options.app.resolve() in options.output.resolve().parents:
        parser.error("Keep the inventory outside the app.")
    data = inventory(options.app)
    with options.output.open("xb") as out:
        out.write(data)
