#!/usr/bin/env python3
"""Build and stage the desktop runtime and native GPUI in a fresh directory."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
EXE = ".exe" if os.name == "nt" else ""


def build(name, debug):
    source = HERE.parent / name
    command = [
        "cargo", "build", "--locked", "--bin", name,
        "--message-format=json-render-diagnostics",
    ]
    if not debug:
        command.append("--release")
    env = os.environ.copy()
    if name == "bluefin-gpui":
        policy = HERE.parent / "bluefin-universal" / "mesh-policy.json"
        env.setdefault("BLUEFIN_MESH_POLICY_JSON", policy.read_text(encoding="utf-8"))
    output = subprocess.check_output(command, cwd=source, env=env, text=True)
    for line in output.splitlines():
        event = json.loads(line)
        if event.get("executable") and event["target"]["name"] == name:
            return Path(event["executable"])
    raise SystemExit(f"Cargo did not produce {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="new package directory")
    parser.add_argument("--debug", action="store_true", help="build debug binaries")
    parser.add_argument("--runtime", type=Path, help="use a prebuilt bluefin-runtime")
    parser.add_argument("--gpui", type=Path, help="use a prebuilt bluefin-gpui")
    parser.add_argument("--encoder-dir", type=Path, help="also stage ffmpeg and ffprobe")
    args = parser.parse_args()
    destination = args.destination.absolute()
    if destination.exists():
        parser.error("choose a new destination, existing packages are left intact")
    files = {
        "bluefin" + EXE: args.runtime or build("bluefin-runtime", args.debug),
        "bluefin-gpui" + EXE: args.gpui or build("bluefin-gpui", args.debug),
        "LICENSE": HERE.parents[1] / "LICENSE",
        "README.md": HERE / "README.md",
    }
    if args.encoder_dir:
        for tool in ("ffmpeg", "ffprobe"):
            files[tool + EXE] = args.encoder_dir / (tool + EXE)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        stage = Path(temp) / "Bluefin"
        stage.mkdir()
        for name, source in files.items():
            if not source.is_file():
                parser.error(f"missing package input {source}")
            shutil.copy2(source, stage / name)
        stage.rename(destination)
    print(destination / ("bluefin" + EXE))


if __name__ == "__main__":
    main()
