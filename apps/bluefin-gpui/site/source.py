"""Ship the local sources for the static client without publishing Git metadata."""
import io
import gzip
from pathlib import Path
import re
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parents[3]
CLIENT = "apps/bluefin-gpui"
CRATES = ["crates/" + name for name in
          ("bluefin-catalog", "bluefin-contract", "bluefin-sync-play", "mesh-connect")]
INPUTS = [
    "LICENSE", "Cargo.toml", *CRATES, CLIENT, "tools/connect-update-host.mjs",
    "vendor/iroh-server-1.7.0", "vendor/rustls-provider-rustcrypto-pq",
    # The linked-screen proofs cover native capture and browser approval.
    # Include their production inputs explicitly, keeping local build and
    # signing directories outside the public source archive.
    "apps/bluefin-apple/Sources/NativeRemoteSession.swift",
    "apps/bluefin-apple/tools/mac-capture/src/lib.rs",
    "apps/bluefin-apple/native-remote/approval/grant.mjs",
    "apps/bluefin-apple/native-remote/approval/page.mjs",
    "apps/bluefin-apple/native-remote/src/approval.rs",
    "apps/bluefin-apple/native-remote/src/bridge.rs",
    "apps/bluefin-apple/native-remote/src/browser.rs",
    "apps/bluefin-apple/native-remote/src/lib.rs",
    "apps/bluefin-apple/iroh-modern/Cargo.toml", "apps/bluefin-apple/iroh-modern/src",
    "apps/bluefin-apple/iroh-modern/vendor", "apps/bluefin-universal/src",
    "apps/bluefin-universal/Cargo.toml", "apps/bluefin-universal/assets",
    "apps/bluefin-universal/mesh-policy.json", "apps/bluefin-universal/media-worker.js",
    "apps/bluefin-universal/vendor", "apps/bluefin-universal/README.md", "apps/bluefin-universal/mesh-platform.js",
    "apps/bluefin-universal/web-player.js", "apps/bluefin-universal/device-links-platform.js",
    "apps/bluefin-universal/device-peer-media-platform.js",
    "apps/bluefin-universal/apple-music.js",
]
SKIP = (
    CLIENT + "/tvos/",
    CLIENT + "/assets/episodes.json",
    CLIENT + "/assets/heart-of-darkness.jpg",
    CLIENT + "/assets/hitch-hiker-poster.webp",
    CLIENT + "/assets/pride-audiobook.jpg",
    CLIENT + "/assets/pride-audiobook-solo.jpg",
    *(CLIENT + f"/assets/series/{i}.jpg" for i in range(10)),
    "crates/bluefin-contract/third-party/README.md",
)
LIST = "bluefin-source-files.txt"


def inputs():
    if (ROOT / ".git").exists():
        data = subprocess.check_output(["git", "ls-files", "-z", "--", *INPUTS], cwd=ROOT)
        names = sorted(p for p in data.decode().split("\0") if p and not p.startswith(SKIP))
        if any("target" in Path(p).parts for p in names):
            raise ValueError("Build products in the source list")
        others = subprocess.check_output(
            ["git", "ls-files", "--others", "--exclude-standard", "-z", "--", *INPUTS], cwd=ROOT
        )
        # An untracked module can compile successfully without entering the
        # corresponding source. Refuse the release rather than adding it silently.
        for p in others.decode().split("\0"):
            if p and not p.startswith(SKIP) and "target" not in Path(p).parts:
                if Path(p).suffix in {".rs", ".toml", ".js", ".mjs", ".sh", ".py", ".wgsl", ".lock"}:
                    raise ValueError("Untracked build input. Review the release checkout before packaging.")
        return names
    # A downloaded source release has no checkout or local author identity.
    return [p for p in (ROOT / LIST).read_text().splitlines() if not p.startswith(SKIP)]


def contents(name):
    path = ROOT / name
    if name.startswith("/") or ".." in Path(name).parts or path.is_symlink() or not path.is_file():
        raise ValueError("Invalid source path")
    if name == "crates/mesh-connect/release/connect-directory.json":
        # The public static build deliberately has no shared directory identity.
        return b""
    data = path.read_bytes()
    if name == "Cargo.toml":
        # Only the library crates used by this target belong to this workspace.
        members = ", ".join('"' + c + '"' for c in CRATES)
        data = re.sub(rb"(?s)members = \[.*?\]", ("members = [" + members + "]").encode(), data, count=1)
        data = data.split(b"[patch.crates-io]")[0]
    if name == "Cargo.toml" or name.startswith("crates/bluefin-catalog/src/") and name.endswith(".rs"):
        # Native-only User-Agent strings and workspace metadata can name a repository owner.
        data = re.sub(rb"https://github\.com/[\w.-]+/bluefin\b", b"https://bluefin.mov", data)
    if name.endswith(("BLUEFIN-PATCHES.md", "BLUEFIN-SECURITY-UPDATE.txt")):
        data = re.sub(rb"standalone [\w-]+ Forge", b"standalone build environment", data)
    return data


def pack(dest):
    names = inputs()
    with open(dest, "wb") as f, gzip.GzipFile(filename="", fileobj=f, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w|") as tar:
            for name in names + [LIST]:
                data = ("\n".join(names) + "\n").encode() if name == LIST else contents(name)
                member = tarfile.TarInfo("bluefin/" + name)
                member.mode = 0o755 if name.endswith(".sh") else 0o644
                member.size = len(data)
                tar.addfile(member, io.BytesIO(data))


if __name__ == "__main__":
    pack(sys.argv[1])
