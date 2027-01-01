"""Compare retained Linux CI outputs to signed step logs. Never sign or authorize publication."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SUITES = ("connect", "remote", "screen")
PREFIX = "Bluefin CI SHA-256 "


def site_digest(site):
    packager = runpy.run_path(str(ROOT / "apps/bluefin-gpui/site/check-release.py"))
    return hashlib.sha256(packager["signed_inventory"](site)).hexdigest()


def file_digest(path):
    if not path.is_file() or path.is_symlink() or not path.stat().st_size:
        raise ValueError("Expected a regular nonempty CI output")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def compare(logs, folder):
    # Same inventory before and after both browser engines. Compare only
    # stdout from the step that exercised or produced each artifact.
    site = folder / "site"
    expected = {"packaged-browser": [PREFIX + "site " + site_digest(site) + "\n"] * 2}
    for name in SUITES:
        digest = file_digest(folder / (name + ".json"))
        expected[name + "-proof"] = [PREFIX + name + " " + digest + "\n"]
    for step, rows in expected.items():
        found = [line for line in logs.get(step, "").splitlines(keepends=True) if line.startswith(PREFIX)]
        if found != rows:
            raise ValueError("Missing or mismatched CI output for " + step)

    # process.sh already logs sha256sum before the six tests and checks
    # the same executable afterwards. Never open a path read from a log.
    binary = folder / "candidate/server"
    if binary.parent.is_symlink():
        raise ValueError("Linked server directory")
    server = file_digest(binary)
    process = logs.get("server-process", "")
    entries = re.findall(r"^([0-9a-f]{64})  (.+/candidate/server)$", process, re.M)
    if (len(entries) != 1 or entries[0][0] != server
            or process.splitlines()[-1] != entries[0][1] + ": OK"):
        raise ValueError("Missing or mismatched CI server")


def review(commit):
    # Use the protected verifier for all producer, workflow and revision
    # checks. A hash supplied by the archive itself is never a trust pin.
    release = runpy.run_path(str(HERE / "release.py"))
    statements, _ = release["check"](commit)
    folder = Path(os.environ["BLUEFIN_FORGE_RECEIPTS"]).resolve(strict=True) / commit
    logs = release["signed_logs"](folder / "run.prov", statements[0])
    compare(logs, folder)
    print("CI output bytes matched the Linux statement", statements[0])
    print("Source evidence only. Release qualification and publisher verification are separate.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    actions.add_parser("site").add_argument("directory", type=Path)
    actions.add_parser("review").add_argument("commit")
    args = parser.parse_args()
    try:
        if args.action == "site":
            print(PREFIX + "site " + site_digest(args.directory))
        else:
            review(args.commit)
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as exc:
        sys.exit("CI output review failed. " + (str(exc) if type(exc) is ValueError else type(exc).__name__))
