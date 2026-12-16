#!/usr/bin/env python3
"""Exercise GPUI Sing with the Linux desktop launcher and a disposable library."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import wave


def sample(path, lead, backing, seconds=30):
    with wave.open(str(path), "wb") as track:
        track.setparams((2, 2, 16000, 0, "NONE", ""))
        frame = bytearray()
        for i in range(16000):
            phase = i * math.tau / 16000
            center = int(5000 * math.sin(440 * phase)) if lead else 0
            side = int(5000 * math.sin(220 * phase)) if backing else 0
            frame.extend(struct.pack("<hh", center + side, center - side))
        track.writeframes(frame * seconds)
    return {"sha256": hashlib.sha256(path.read_bytes()).hexdigest(), "bytes": path.stat().st_size}


def music(root):
    directory = root / "music"
    package = root / "package"
    directory.mkdir()
    package.mkdir()
    sample(directory / "River.wav", True, False, 2)
    sample(directory / "Lagoon.wav", False, True, 3)
    sample(directory / "Christmas.wav", True, True, 4)
    source = sample(directory / "Offshore.wav", True, True)
    (directory / "Offshore.lrc").write_text("[00:01.00]Out on the water\n[00:05.00]Under the moon\n")
    lines = []
    for i, (voice, start, words) in enumerate([
        ("lead", 1, "Out on the water"), ("partner", 4, "Under the moon"),
        ("together", 9, "We set our course"), ("lead", 13, "And we sail"),
        ("backing", 14, "Sail on"), ("partner", 18, "Over the waves"),
        ("together", 24, "To the morning light"),
    ]):
        tokens = [{"text": part + " ", "start": start + j * 1.1, "end": start + (j + 1) * 1.1}
                  for j, part in enumerate(words.split())]
        lines.append({"id": str(i), "voice": voice, "tokens": tokens})
    manifest = {
        "itemId": "ITEM_ID",
        "sourceSha256": source["sha256"],
        "durationSeconds": 30,
        "rightsReference": "Generated tones and original fixture lyrics for this test.",
        "accompaniment": sample(package / "accompaniment.wav", False, True),
        "leadVocal": sample(package / "lead-vocal.wav", True, False),
        "timeline": {"offsetSeconds": 0, "lines": lines},
    }
    (package / "manifest.json").write_text(json.dumps(manifest))


def relay():
    """Only the per-process device identifier goes to the launcher pipe."""
    command = [os.environ["QA_SING_TEST"], "--exact", "--ignored",
               "sing::acceptance::local_round_trip", "--nocapture"]
    with subprocess.Popen(command, env={**os.environ, "BLUEFIN_TEST_NULL_AUDIO": "1"},
                          stdout=subprocess.PIPE, text=True) as child:
        for line in child.stdout:
            if "BLUEFIN-DEVICE " in line:
                print("BLUEFIN-DEVICE " + line.split("BLUEFIN-DEVICE ")[-1].strip(), flush=True)
            else:
                print(line, end="", file=sys.stderr)
        sys.exit(child.wait())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runtime", type=Path)
    parser.add_argument("test", type=Path, help="GPUI libtest executable built with --features render-tests")
    parser.add_argument("--capture", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="bluefin-sing-") as tmp:
        root = Path(tmp)
        music(root)
        shutil.copy2(args.runtime, root / "bluefin")
        shutil.copy2(__file__, root / "bluefin-gpui")
        (root / "bluefin-gpui").chmod(0o700)
        for tool in ("ffmpeg", "ffprobe"):
            (root / tool).symlink_to(shutil.which(tool))
        env = dict(os.environ, HOME=str(root), XDG_DATA_HOME=str(root / "data"),
                   XDG_RUNTIME_DIR=str(root), XDG_CACHE_HOME=str(root / "cache"), XDG_CONFIG_HOME=str(root / "config"),
                   QA_SING_TEST=str(args.test.resolve()), QA_SING_ROOT=tmp)
        with (root / "launcher.log").open("wb") as log:
            subprocess.run([root / "bluefin"], env=env, cwd=root, stdout=log, timeout=150, check=True)
        if args.capture:
            shutil.copyfile(root / "sing.png", args.capture)


if __name__ == "__main__":
    if Path(__file__).name == "bluefin-gpui":
        relay()
    else:
        main()
