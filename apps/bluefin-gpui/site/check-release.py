"""Check a locally built static release and its source and license inventory."""
import argparse
import base64
import gzip
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess
import tarfile
import tomllib
import zipfile

APP = Path(__file__).resolve().parents[1]
ROOT = APP.parents[1]
CLIENT = "apps/bluefin-gpui"
POLICIES = ("privacy.html", "terms.html", "copyright.html", "legal.css")
VENDOR = {
    "hls.min.js": APP / "vendor/hls/hls.min.js",
    "hls.LICENSE": APP.parent / "bluefin-universal/vendor/hls.LICENSE",
    "mediabunny.min.js": APP.parent / "bluefin-universal/vendor/mediabunny.min.mjs",
    "mediabunny.LICENSE": APP.parent / "bluefin-universal/vendor/mediabunny.LICENSE",
}
CREDITS = (
    APP / "assets/inter/OFL.txt", APP / "assets/inter/Web-OFL.txt",
    APP / "assets/lora/OFL.txt", APP / "assets/wada/LICENSE.txt",
    APP.parent / "bluefin-universal/assets/legal/font-notices.txt",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def game_inputs():
    directory = APP / "src/games/collection"
    provenance = directory / "PROVENANCE.json"
    data = json.loads(provenance.read_text())
    require(data["license"] == "CC0-1.0" and data["roms"], "Unreviewed game license")
    roms = directory / "roms.rs"
    arrays = re.findall(r"pub const ROM(\d+): &\[u8\] = &\[([^]]+)\];", roms.read_text())
    require(len(arrays) == len(data["roms"]), "Missing game provenance")
    files = [provenance, directory / "ARCHIVE-LICENSE.md", roms]
    for number, (game, (index, text)) in enumerate(zip(data["roms"], arrays)):
        payload = bytes(int(b.strip(), 16) for b in text.split(",") if b.strip())
        require(int(index) == number and len(payload) == game["rom_bytes"]
                and hashlib.sha256(payload).hexdigest() == game["sha256"],
                f"Game bytes differ from provenance for {game['id']}")
        require(game["source"] and game["authors"], f"Missing game credit for {game['id']}")
        for item in game["source"]:
            file = (directory / item["path"]).resolve()
            require(file.is_relative_to(directory / "source")
                    and hashlib.sha256(file.read_bytes()).hexdigest() == item["sha256"],
                    f"Game source differs from provenance for {game['id']}")
            files.append(file)
    return files


def room_credits():
    # These notices precede the bundled font notices in the static player.
    instructions = (APP / "build-web.sh").read_bytes()
    start = instructions.index(b"<<'CREDITS'\n") + len(b"<<'CREDITS'\n")
    return instructions[start:instructions.index(b"\nCREDITS\n", start)]


def inventory():
    """Track the actual static target. Exclude host-only proc macros and dev tools."""
    tree = subprocess.check_output([
        "cargo", "+nightly", "tree", "--locked", "--target", "wasm32-unknown-unknown",
        "--features", "static-site", "--edges", "normal,no-proc-macro",
        "--prefix", "none", "--format", "{p}|{l}|{r}",
    ], cwd=APP, text=True)
    locks = tomllib.loads((APP / "Cargo.lock").read_text())["package"]
    pins = {}
    for package in locks:
        key = (package["name"], package["version"])
        pins.setdefault(key, set()).add(package.get("checksum", "local"))
    rows = set()
    for line in tree.splitlines():
        package, license_id, _ = line.split("|", 2)
        name, version, *origin = package.split()
        key = name, version.removeprefix("v")
        require(license_id and len(pins[key]) == 1, f"Review license or ambiguous source for {name}")
        pin = next(iter(pins[key]))
        if pin == "local":
            location = Path(" ".join(origin)[1:-1]).resolve().relative_to(ROOT)
            pin = location.as_posix()
        rows.add(f"{name} {version} | {license_id} | {pin}")
    require(rows, "Empty static dependency graph")
    lines = ["Bluefin static player (GPL-3.0-only)",
             "Modified by Bluefin contributors. This fork builds on work by Ferrofin and Jellyfin contributors.",
             "No affiliation or endorsement is implied. See LICENSE and the corresponding source for details.", "",
             "Rust runtime candidates | declared license | Cargo checksum or local source",
             *sorted(rows), "", "Site inputs and notices | SHA-256"]
    lines.append(f"Room attribution | {hashlib.sha256(room_credits()).hexdigest()}")
    for file in sorted([*VENDOR.values(), *CREDITS, *game_inputs(), ROOT / "LICENSE"]):
        lines.append(f"{file.relative_to(ROOT)} | {hashlib.sha256(file.read_bytes()).hexdigest()}")
    return "\n".join(lines) + "\n"


def verify_source(archive, expected):
    # Use the packager's publication transformations, including the restricted
    # workspace and excluded test fixtures. Never extract untrusted paths.
    pack = runpy.run_path(str(APP / "site/source.py"))
    names = pack["inputs"]()
    require(names == sorted(set(names)), "Duplicate or unsorted source list")
    required = {"LICENSE", "Cargo.toml", *(str(p.relative_to(ROOT)) for p in (*CREDITS, *VENDOR.values()))}
    required.update(CLIENT + "/" + s for s in (
        "Cargo.lock", "Cargo.toml", "build-web.sh", "src/lib.rs", "site/source.py",
        "site/package.mjs", "site/index.html", "site/availability.mjs",
        "desktop/launcher.rs", "desktop/package.py", "GAMES.md",
    ))
    required.update(CLIENT + "/site/legal/" + s for s in POLICIES)
    required.update(str(p.relative_to(ROOT)) for p in game_inputs())
    required.update(expected)
    missing = required.difference(names)
    require(not missing, "Missing source inputs: " + ", ".join(sorted(missing)))
    with tarfile.open(archive, "r:gz") as tar:
        for name in [*names, pack["LIST"]]:
            member = tar.next()
            require(member and member.isfile() and member.name == "bluefin/" + name,
                    f"Wrong source entry at {name}")
            data = ("\n".join(names) + "\n").encode() if name == pack["LIST"] else pack["contents"](name)
            require(member.size == len(data) and tar.extractfile(member).read() == data,
                    f"Source differs from release inputs at {name}")
        require(tar.next() is None, "Unexpected source entries")
    return len(names)


def verify(site):
    actual = inventory()
    require(actual == (APP / "site/web-licenses.txt").read_text(),
            "Dependencies or notices changed. Review --inventory output.")
    require(actual.encode() in (site / "font-notices.txt").read_bytes(),
            "Missing web dependency inventory in credits")
    verify_package(site, (CLIENT + "/site/check-release.py", CLIENT + "/site/web-licenses.txt"))


def verify_package(site, extra=()):
    build = json.loads((site / "manifest.webmanifest").read_text())["bluefin"]["id"]
    require(re.fullmatch("[0-9a-f]{24}", build), "Invalid asset directory")
    assets = site / "assets" / build
    index = (site / "index.html").read_text()
    source = f"/assets/{build}/source.tar.gz"
    for link in (source, "/LICENSE", "/font-notices.txt", *["/" + x for x in POLICIES[:-1]]):
        require(f'href="{link}"' in index, f"Missing public link {link}")
    require((site / "LICENSE").read_bytes() == (ROOT / "LICENSE").read_bytes(), "Wrong root license")
    credits = (site / "font-notices.txt").read_bytes()
    require(credits.startswith(room_credits()), "Missing room attribution")
    for file in CREDITS:
        require(file.read_bytes() in credits, f"Missing credits for {file.name}")
    for name, file in VENDOR.items():
        require((assets / name).read_bytes() == file.read_bytes(), f"Unexpected vendor file {name}")
    for name in POLICIES:
        require((site / name).read_bytes() == (APP / "site/legal" / name).read_bytes(), f"Stale {name}")
    count = verify_source(site / source.lstrip("/"), extra)
    wasm = (assets / "bluefin.wasm.bin").read_bytes()
    module = gzip.decompress(wasm)
    require(module.startswith(b"\0asm\x01\0\0\0"), "Missing Wasm module")
    for data in (wasm, module):
        digest = base64.b64encode(hashlib.sha256(data).digest()).decode()
        require("sha256-" + digest in (assets / "boot.js").read_text(), "Player hash mismatch")
    encoded = assets / "bluefin.wasm.br.bin"
    if encoded.exists():
        try:
            decoded = subprocess.check_output([
                "node", "--input-type=module", "-e",
                "import {readFileSync} from 'node:fs'; import {brotliDecompressSync} from 'node:zlib'; "
                "process.stdout.write(brotliDecompressSync(readFileSync(process.argv[1]),{maxOutputLength:Number(process.argv[2])}))", str(encoded), str(len(module))
            ], stderr=subprocess.PIPE)
        except subprocess.CalledProcessError as exc:
            raise ValueError("Brotli player mismatch") from exc
        require(decoded == module, "Brotli player mismatch")
        encoded_hash = base64.b64encode(hashlib.sha256(encoded.read_bytes()).digest()).decode()
        require("sha256-" + encoded_hash in (assets / "boot.js").read_text(), "Brotli player hash mismatch")
        require(len(encoded.read_bytes()) < len(wasm), "Brotli player is not smaller")
        require(f"/assets/{build}/bluefin.wasm.br.bin\n  Content-Encoding: br\n"
                in (site / "_headers").read_text(), "Missing Brotli decoding header")
    desktop = assets / "desktop.bin"
    if desktop.exists():
        with zipfile.ZipFile(desktop) as archive:
            require(archive.read("Bluefin/SOURCE.txt").decode().strip() == "https://bluefin.mov" + source,
                    "Wrong portable source link")
            require(archive.read("Bluefin/LICENSE.txt") == (site / "LICENSE").read_bytes(),
                    "Wrong portable license")
            player = archive.read("Bluefin/Bluefin.player")
            for data in [wasm, credits, *((site / p).read_bytes() for p in POLICIES)]:
                require(data in player, "Portable player differs from static release")
    print(f"Verified {build}, {count} source files, {len(module)} decoded bytes and release notices")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", action="store_true", help="print inventory for review")
    parser.add_argument("site", type=Path, nargs="?")
    args = parser.parse_args()
    if args.inventory:
        print(inventory(), end="")
    elif args.site:
        verify(args.site)
    else:
        parser.error("supply a static build directory or --inventory")
