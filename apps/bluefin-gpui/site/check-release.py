"""Check a locally built static release and its source and license inventory."""
import argparse
import base64
import gzip
import hashlib
import json
from pathlib import Path
import re
import runpy
import struct
import subprocess
import sys
import tempfile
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
        "site/music-auth.html", "site/music-auth.js", "music-panel.js",
        "site/apple-music.js", "site/apple-music.d.ts", "site/apple-music-token.mjs",
        "desktop/launcher.rs", "desktop/package.py", "GAMES.md",
    ))
    required.add("apps/bluefin-universal/apple-music.js")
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


def verify_notice_inputs():
    subprocess.run([sys.executable, str(APP / "site/rust-notices.py"), "--check"], check=True)


def verify(site):
    actual = inventory()
    require(actual == (APP / "site/web-licenses.txt").read_text(),
            "Dependencies or notices changed. Review --inventory output.")
    credits = (site / "font-notices.txt").read_bytes()
    standard = (APP / "site/wasm-stdlib.txt").read_bytes()
    require(standard and standard in credits, "Missing Wasm standard library notices")
    require(actual.encode() in credits, "Missing web dependency inventory in credits")
    notices = (APP / "site/rust-notices.txt").read_bytes()
    require(notices and credits.endswith(b"\n" + notices), "Missing Rust notices in credits")
    verify_notice_inputs()
    verify_package(site, tuple(CLIENT + "/site/" + name for name in (
        "check-release.py", "wasm-stdlib.txt", "web-licenses.txt", "rust-notices.py", "rust-notices.txt")))


def sri(data):
    return "sha256-" + base64.b64encode(hashlib.sha256(data).digest()).decode()


def verify_blocks(assets, name, data, parts):
    block = 384 * 1024
    hashes = []
    for offset in range(0, len(data), block):
        path = assets / f"{name}.{len(hashes)}.bin"
        piece = data[offset:offset + block]
        require(path.is_file() and path.read_bytes() == piece, f"Damaged recovery block {path.name}")
        hashes.append(sri(piece))
    require(parts == dict(file=name, blockSize=block, hashes=hashes), "Recovery manifest mismatch")


def verify_id(assets, launchers):
    # package.mjs commits to the supplemental representations through boot.js.
    # Hash all the other inputs, including generated wasm-bindgen glue and snippets.
    digest = hashlib.sha256()
    for name in sorted(p.relative_to(assets).as_posix() for p in assets.rglob("*") if p.is_file()):
        if name in ("desktop.bin", "bluefin.wasm.br.bin") or re.fullmatch(
            r"(?:player\.\d+|update(?:-\d+)?\.\d+|update-\d+)\.bin", name
        ):
            continue
        digest.update(name.encode() + b"\0")
        digest.update(hashlib.sha256((assets / name).read_bytes()).digest())
    for name, binary in launchers:
        digest.update(name.encode())
        digest.update(hashlib.sha256(binary).digest())
    require(digest.hexdigest()[:24] == assets.name, "Build ID mismatch")


def verify_portable(player, site, source):
    # Parse the actual response table so a correct body with unusable HTTP
    # headers cannot pass by merely appearing somewhere in the archive.
    expected = {"/" + p.relative_to(site).as_posix(): p for p in site.rglob("*") if p.is_file()
                and p.name not in ("_headers", "source.tar.gz", "desktop.bin", "bluefin.wasm.br.bin")
                and not re.fullmatch(r"(?:player\.\d+|update(?:-\d+)?(?:\.\d+)?)\.bin", p.name)}
    offset = 0
    while offset < len(player):
        require(len(player) - offset >= 6, "Truncated portable record")
        size, length = struct.unpack_from("<HI", player, offset)
        offset += 6
        path = player[offset:offset + size].decode()
        offset += size
        response = player[offset:offset + length]
        offset += length
        require(len(response) == length and path in expected, "Unexpected portable record")
        head, sep, body = response.partition(b"\r\n\r\n")
        fields = head.lower().split(b"\r\n")
        require(sep and fields[0] == b"http/1.1 200 ok"
                and not any(f.startswith((b"content-encoding:", b"transfer-encoding:")) for f in fields)
                and f"content-length: {len(body)}".encode() in fields
                and any(f.startswith(b"content-security-policy:") for f in fields),
                f"Invalid portable headers for {path}")
        original = expected.pop(path).read_bytes()
        if path == "/index.html":
            original = original.replace(b"<head>", b'<head><meta name="bluefin-player" content="portable">')
            original = original.replace(source.encode(), ("https://bluefin.mov" + source).encode())
        require(body == original, f"Portable content mismatch for {path}")
    require(not expected, "Incomplete portable player")


def verify_package(site, extra=()):
    web = json.loads((site / "manifest.webmanifest").read_text())["bluefin"]
    build = web["id"]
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
    for name, file in {"apple-music.js": APP / "site/apple-music.js",
                       "apple-music-controller.js": APP.parent / "bluefin-universal/apple-music.js"}.items():
        require((assets / name).read_bytes() == file.read_bytes(), f"Stale Apple Music adapter {name}")
    for name in POLICIES:
        require((site / name).read_bytes() == (APP / "site/legal" / name).read_bytes(), f"Stale {name}")
    for name in ("music-auth.html", "music-auth.js"):
        require((site / name).read_bytes() == (APP / "site" / name).read_bytes(), f"Stale OAuth callback {name}")
    callback_headers = (site / "_headers").read_text()
    for route in ("/music-auth", "/music-auth.html", "/music-auth.js"):
        require(route + "\n  ! Cache-Control\n  Cache-Control: no-store" in callback_headers, f"Cacheable OAuth callback {route}")
    count = verify_source(site / source.lstrip("/"), extra)
    wasm = (assets / "bluefin.wasm.bin").read_bytes()
    page = (APP / "remote.html").read_bytes()
    require((site / "remote.html").read_bytes() == page and b"<script" not in page.lower()
            and b'<a href="/">Open Bluefin</a>' in page and not (assets / "remote-entry.js").exists(),
            "Old Remote URL must only direct users back to Bluefin")
    module = gzip.decompress(wasm)
    require(module.startswith(b"\0asm\x01\0\0\0"), "Missing Wasm module")
    boot = (assets / "boot.js").read_text()
    line = re.search(r"^const manifest = (\{.*\})$", boot, re.M)
    require(line, "Player hash mismatch or missing manifest")
    manifest = json.loads(line[1])
    require(manifest["size"] == len(wasm) and manifest["unpacked"] == len(module)
            and manifest["digest"] == sri(wasm) and manifest["raw"] == sri(module), "Player hash mismatch")
    resources = web["resources"]
    require(resources and "installRelease(" + json.dumps(resources, separators=(",", ":")) + "," in boot,
            "Room manifest mismatch")
    for name, digest in resources.items():
        require(Path(name).name == name and sri((assets / name).read_bytes()) == digest, "Room asset mismatch")
    verify_blocks(assets, "player", wasm, manifest["parts"])
    for i, patch in enumerate(manifest["patches"]):
        name = "update" if i == 0 else f"update-{i}"
        path = assets / (name + ".bin")
        require(path.is_file(), "Missing advertised patch")
        data = path.read_bytes()
        require(len(data) == patch["size"] and sri(data) == patch["digest"]
                and len(gzip.decompress(data)) == patch["unpacked"], "Patch manifest mismatch")
        verify_blocks(assets, name, data, patch["parts"])
    encoded = assets / "bluefin.wasm.br.bin"
    require(encoded.is_file() == (manifest["encoded"] is not None), "Brotli availability mismatch")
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
        require(manifest["encoded"] == dict(file=encoded.name, size=encoded.stat().st_size,
                                            digest=sri(encoded.read_bytes()), transport="static"), "Brotli player hash mismatch")
        require(len(encoded.read_bytes()) < len(wasm), "Brotli player is not smaller")
        require(f"/assets/{build}/bluefin.wasm.br.bin\n  Content-Type: application/octet-stream\n"
                in callback_headers and "content-encoding:" not in callback_headers.lower(),
                "Brotli player must be a static binary")
    desktop = assets / "desktop.bin"
    require(desktop.is_file() == (f'href="/assets/{build}/desktop.bin"' in index),
            "Portable download availability mismatch")
    launchers = []
    if desktop.exists():
        with zipfile.ZipFile(desktop) as archive:
            require(archive.read("Bluefin/SOURCE.txt").decode().strip() == "https://bluefin.mov" + source,
                    "Wrong portable source link")
            require(archive.read("Bluefin/LICENSE.txt") == (site / "LICENSE").read_bytes(),
                    "Wrong portable license")
            require(len(set(archive.namelist())) == len(archive.namelist()), "Duplicate portable archive entry")
            for name in ("Bluefin.exe", "Bluefin-linux", "Bluefin-macOS"):
                launchers.append((name, archive.read("Bluefin/" + name)))
            host = APP / "desktop/host"
            expected = {p.relative_to(host).as_posix() for p in (host / "src").rglob("*.rs")}
            expected.update({"README.md", "Cargo.toml", "Cargo.lock", "install.py",
                             "extension/manifest.json", "extension/host.js"})
            prefix = "Bluefin/Remote/"
            require({f[len(prefix):] for f in archive.namelist() if f.startswith(prefix)} == expected,
                    "Remote host source inventory mismatch")
            for name in expected:
                require(archive.read(prefix + name) == (host / name).read_bytes(),
                        "Remote host source differs from release")
            verify_portable(archive.read("Bluefin/Bluefin.player"), site, source)
    verify_id(assets, launchers)
    print(f"Verified {build}, {count} source files, {len(module)} decoded bytes and release notices")


def signed_inventory(site):
    """Canonical file inventory for the independently pinned native verifier."""
    require(site.is_dir() and not site.is_symlink(), "Expected a release directory")
    files = []
    for path in sorted(site.rglob("*")):
        require(not path.is_symlink(), "Refusing a linked release entry")
        if path.is_dir():
            continue
        require(path.is_file(), "Expected ordinary release files")
        relative = path.relative_to(site).as_posix()
        require("\\" not in relative and len(relative.encode()) <= 4096, "Invalid release name")
        with path.open("rb") as handle:
            size = path.stat().st_size
            digest = hashlib.file_digest(handle, "sha256").hexdigest()
        files.append([relative, size, digest])
    require(files and len(files) <= 100000, "Expected a bounded release")
    return json.dumps(["bluefin/static-site/1", files], ensure_ascii=True,
                      separators=(",", ":")).encode("ascii")


def verify_signed(site, verifier, installed, pin, signature, state, record=False, *, reviewed=None):
    require(not site.is_symlink(), "Refusing a linked release directory")
    site = site.resolve(strict=True)
    require(not state.is_symlink(), "Refusing a linked checkpoint")
    trusted = [p.resolve(strict=True) for p in (verifier, pin, signature, state)]
    require(all(site not in p.parents and p.is_file() for p in trusted),
            "Keep the native verifier, trusted pin, manifest and checkpoint outside the site")
    with tempfile.TemporaryDirectory() as directory:
        inventory = Path(directory) / "inventory.json"
        current = signed_inventory(site)
        require(reviewed is None or current == reviewed, "Site differs from the reviewed player")
        inventory.write_bytes(current)
        arguments = ["web", str(installed), str(trusted[1]), str(trusted[2]), str(inventory), str(trusted[3])]
        subprocess.run([str(trusted[0]), "check", *arguments], check=True)
        require(inventory.read_bytes() == signed_inventory(site), "Site changed during verification")
        if record:
            subprocess.run([str(trusted[0]), "record", *arguments], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inventory", action="store_true", help="print inventory for review")
    parser.add_argument("site", type=Path, nargs="?")
    parser.add_argument("--preflight", action="store_true", help="local packaging checks only")
    parser.add_argument("--signing-input", type=Path, help="write the checked inventory for offline signing")
    parser.add_argument("--verifier", type=Path, help="trusted local bluefin-connect-update executable")
    parser.add_argument("--publisher-pin", type=Path)
    parser.add_argument("--signature", type=Path)
    parser.add_argument("--installed", type=int, help="current release from the deployment record")
    parser.add_argument("--state", type=Path, help="pre-provisioned local release checkpoint")
    parser.add_argument("--record", action="store_true", help="advance only after verifying the deployed bytes")
    args = parser.parse_args()
    if args.site and not args.preflight and (args.signing_input or args.signature):
        root = ROOT
        commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
        subprocess.run([sys.executable, "-I", "-B", root / "gates/connect/release.py", commit, "web"],
                       cwd=root, check=True, stdout=sys.stderr)
    trust = (args.verifier, args.installed, args.publisher_pin, args.signature, args.state)
    if args.inventory and not (args.site or args.preflight or args.signing_input or args.record or any(v is not None for v in trust)):
        print(inventory(), end="")
    elif not args.site or args.inventory:
        parser.error("supply a static build directory or --inventory alone")
    elif args.preflight or args.signing_input:
        if args.record or any(value is not None for value in trust) or (args.preflight and args.signing_input):
            parser.error("separate preflight, signing and publication")
        verify(args.site)
        if args.signing_input:
            require(args.site.resolve() not in args.signing_input.resolve().parents,
                    "Write signing inputs outside the site")
            with args.signing_input.open("xb") as output:
                output.write(signed_inventory(args.site))
        print("Local packaging checks only. Publication still requires a signed inventory.")
    elif all(value is not None for value in trust):
        verify(args.site)
        verify_signed(args.site, *trust, record=args.record)
    else:
        parser.error("publication requires --verifier --installed --publisher-pin --signature --state")
