"""Append Harbor Lights to an unpublished static site. No network access."""

import argparse
import json
import subprocess
import sys
from hashlib import sha256
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory
from urllib.parse import unquote
from zipfile import ZipFile, ZipInfo

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
GENERATOR = ROOT / "apps/bluefin-gpui/tools/game-source.py"
ORIGIN = "https://bluefin.mov"
# Keep CORS limited to public, checksum-pinned game data for other clients.
RULES = """/games.json
  Access-Control-Allow-Origin: *
  Cache-Control: public, no-cache
/games/*
  Access-Control-Allow-Origin: *
  Cache-Control: public, no-cache
"""


def package(folder):
    workshop = folder / "Workshop"
    workshop.mkdir()
    for src in [HERE / "mazes.py", HERE / "cartridges.py", GENERATOR]:
        copyfile(src, workshop / src.name)
    copyfile(ROOT / "LICENSE", folder / "LICENSE")
    copyfile(HERE / "README.md", folder / "README.md")
    for script, *args in [
        ("mazes.py",),
        ("cartridges.py",),
        ("game-source.py", "Games"),
    ]:
        subprocess.run(
            [sys.executable, "-I", workshop / script, *args], cwd=folder, check=True
        )
    games = folder / "Games"
    manifest = json.loads((games / "games.bluefin-games").read_bytes())
    assets = {}
    for entry in manifest["games"]:
        path = games / unquote(entry["url"])
        if (
            path.parent != games
            or path.is_symlink()
            or path.suffix not in {".bluefin-level", ".ch8"}
        ):
            raise ValueError("Invalid game path")
        data = path.read_bytes()
        digest = sha256(data).hexdigest()
        if digest != entry["sha256"]:
            raise ValueError("Game differs from the generated manifest")
        key = f"games/{digest}{path.suffix}"
        assets[key] = data
        entry["url"] = f"{ORIGIN}/{key}"
    if len(assets) != 8:
        raise ValueError("Expected eight different games")
    assets["games.json"] = (json.dumps(manifest, indent=2) + "\n").encode()

    archive = folder.parent / "Harbor-Lights.zip"
    with ZipFile(archive, "x") as z:
        for file in sorted(folder.rglob("*")):
            if file.is_symlink():
                raise ValueError("Unexpected link")
            if file.is_file():
                info = ZipInfo("Harbor Lights/" + file.relative_to(folder).as_posix())
                info.create_system = 3
                info.external_attr = 0o100644 << 16
                z.writestr(info, file.read_bytes())
    assets[archive.name] = archive.read_bytes()
    return assets


def stage(site):
    headers = site / "_headers"
    if headers.is_symlink() or not headers.is_file():
        raise ValueError("Choose a staged static site with a regular _headers file")
    original = headers.read_text(encoding="utf8")
    if "/games.json" in original or "/games/*" in original:
        raise ValueError("The site already has game rules")
    for name in ["games", "games.json", "Harbor-Lights.zip"]:
        if (site / name).is_symlink() or (site / name).exists():
            raise FileExistsError(name)
    with TemporaryDirectory() as tmp:
        folder = Path(tmp) / "collection"
        folder.mkdir()
        assets = package(folder)
    (site / "games").mkdir()
    for key, data in assets.items():
        with (site / key).open("xb") as output:
            output.write(data)
    # Leave the version-specific Brotli rule last for the Worker deploy step.
    prefix, marker, tail = original.rpartition("\n/assets/")
    if not marker or "bluefin.wasm.br.bin\n" not in tail:
        prefix, marker, tail = original, "", ""
    headers.write_text(prefix.rstrip() + "\n" + RULES + marker + tail, encoding="utf8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("site", type=Path)
    stage(parser.parse_args().site)
