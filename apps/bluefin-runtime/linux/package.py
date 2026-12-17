#!/usr/bin/env python3
"""Package a reviewed pair of Linux binaries without copying its build directory."""

import argparse
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile

from notices import HERE, ROOT, write_legal


ARCHIVE = "Bluefin-linux-x86_64.tar.xz"
LOADER = "/lib64/ld-linux-x86-64.so.2"
# These checks supplement manual review of compiler inputs and release contents.
SENSITIVE = (
    r"/mnt/[[:alnum:]_.-]+/|(^|[^[:alnum:]])/home/[[:alnum:]_.-]+/|/run/user/[0-9]+/|/tmp/bluefin-|/root/\.cargo/"
    r"|github_pat_[[:alnum:]_]{25,}|gh[pousr]_[[:alnum:]]{30,}|AKIA[A-Z0-9]{16}"
    r"|(^|[^[:alnum:]])sk-(proj-)?[[:alnum:]_-]{32,}|xox[baprs]-[[:alnum:]-]{24,}"
    r"|https?://[[:alnum:]_.-]+:[^[:space:]/@]{3,}@"
    r"|https?://(10\.|192\.168\.|172\.(1[6-9]|2[0-9]|3[01])\.|169\.254\.)"
    r"|^-----BEGIN ([A-Z]+ )?PRIVATE KEY-----[[:space:]]*$"
)


def audit(path):
    check = subprocess.run(["grep", "-aEq", "--", SENSITIVE, path],
                           env={**os.environ, "LC_ALL": "C"})
    if check.returncode != 1:
        raise SystemExit(f"Sensitive content or failed scan in {path.name}. Review before packaging.")


def prepare(binary, output, tmp, prefixes, old_owner):
    info = subprocess.check_output(["readelf", "-Whld", binary], text=True,
                                   env={**os.environ, "LC_ALL": "C"})
    if ("Advanced Micro Devices X86-64" not in info or "ELF64" not in info
            or not re.search(r"interpreter: /(?:usr/lib|lib64)/ld-linux-x86-64\.so\.2\]", info)
            or "(RPATH)" in info or "(RUNPATH)" in info):
        raise SystemExit(f"Unexpected Linux ELF architecture, interpreter or search path in {binary.name}")

    # Rust panic locations can outlive debug info. Only change exact build
    # prefixes in read-only data, preserving every static string length.
    interp, rodata = tmp / "interp", tmp / "rodata"
    interp.write_bytes(LOADER.encode() + b"\0")
    subprocess.run(["objcopy", "--strip-all", "--remove-section=.note.gnu.build-id",
                    "--update-section", f".interp={interp}", "--dump-section", f".rodata={rodata}",
                    binary, output], check=True)
    data = rodata.read_bytes()
    for prefix in prefixes:
        data = data.replace(prefix, b"/src".ljust(len(prefix), b"/"))
    if old_owner:
        old = f"https://github.com/{old_owner}/bluefin".encode()
        new = b"https://github.com/bluefin-mov/bluefin"
        if len(old) != len(new):
            raise SystemExit("Repository URL must have the same byte length. Rebuild from source.")
        data = data.replace(old, new)
    rodata.write_bytes(data)
    subprocess.run(["objcopy", "--update-section", f".rodata={rodata}", output], check=True)
    output.chmod(0o755)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="directory for the archive and SHA-256")
    parser.add_argument("--notices", type=Path, required=True, help="directory prepared by notices.py")
    parser.add_argument("--runtime", type=Path, required=True)
    parser.add_argument("--gpui", type=Path, required=True)
    parser.add_argument("--source-info", type=Path, required=True, help="reviewed source URLs and build instructions")
    parser.add_argument("--build-root", action="append", type=Path, default=[],
                        help="additional absolute build directory to redact from diagnostics")
    parser.add_argument("--previous-owner", help="old GitHub organization for a reviewed repository rename")
    args = parser.parse_args()
    args.destination.mkdir(parents=True, exist_ok=True)
    archive = args.destination.resolve() / ARCHIVE
    checksum = archive.with_name(ARCHIVE + ".sha256")
    if archive.exists() or checksum.exists():
        parser.error("choose a destination without an existing archive or checksum")
    roots = [ROOT, Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")), *args.build_root]
    if any(not root.is_absolute() or len(root.resolve().parts) < 3 for root in roots):
        parser.error("use specific absolute build roots")
    prefixes = sorted({os.fsencode(root.resolve()) + b"/" for root in roots}, key=len, reverse=True)
    with tempfile.TemporaryDirectory(dir=archive.parent) as temp:
        tmp = Path(temp)
        app = tmp / "Bluefin"
        (app / "libexec").mkdir(parents=True)
        for name, source in (("bluefin", args.runtime), ("bluefin-gpui", args.gpui)):
            prepare(source.resolve(), app / "libexec" / name, tmp, prefixes, args.previous_owner)
        for name, source in (("LICENSE", ROOT / "LICENSE"), ("README.md", HERE / "README.md"),
                             ("SOURCE.txt", args.source_info), ("bluefin", HERE / "bluefin")):
            (app / name).write_bytes(source.read_bytes())
        (app / "bluefin").chmod(0o755)
        write_legal(app / "legal", args.notices)
        for path in app.rglob("*"):
            if path.is_file():
                audit(path)
        subprocess.run(["tar", "--sort=name", "--format=gnu", "--owner=0", "--group=0",
                        "--numeric-owner", "--mtime=@0", "--mode=u+rwX,go+rX,go-w",
                        "-I", "xz -T4 -4", "-cf", ARCHIVE, "Bluefin"], cwd=tmp, check=True)
        with (tmp / ARCHIVE).open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        (tmp / checksum.name).write_text(f"{digest}  {ARCHIVE}\n")
        os.link(tmp / ARCHIVE, archive)
        os.link(tmp / checksum.name, checksum)
        print(archive, digest)


if __name__ == "__main__":
    main()
