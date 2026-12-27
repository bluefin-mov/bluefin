"""Run python3 -B -m unittest discover -s scripts/bluefin-edge/harbor-lights."""

import hashlib
import json
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit
from zipfile import ZipFile

from build import stage

RULE = "/assets/00112233445566778899aabb/bluefin.wasm.br.bin\n  Content-Encoding: br\n"


class Release(unittest.TestCase):
    def test_publish_and_rebuild(self):
        with TemporaryDirectory() as scratch:
            site = Path(scratch)
            headers = site / "_headers"
            headers.write_text("/*\n  X-Frame-Options: DENY\n\n" + RULE)
            stage(site)
            self.assertTrue(headers.read_text().endswith("\n\n" + RULE))
            self.assertEqual(
                headers.read_text().count("Access-Control-Allow-Origin:"), 2
            )
            entries = json.loads((site / "games.json").read_bytes())["games"]
            self.assertEqual(len(entries), 8)
            with ZipFile(site / "Harbor-Lights.zip") as archive:
                self.assertIsNone(archive.testzip())
                archive.extractall(site)
            root = site / "Harbor Lights"
            games = root / "Games"
            expected = {p.name: p.read_bytes() for p in games.iterdir()}
            self.assertEqual(len(expected), 9)
            for entry in entries:
                url = urlsplit(entry["url"])
                self.assertEqual((url.scheme, url.netloc), ("https", "bluefin.mov"))
                self.assertTrue(url.path.startswith("/games/"))
                local = expected[entry["title"] + Path(url.path).suffix]
                self.assertEqual((site / url.path[1:]).read_bytes(), local)
                self.assertEqual(hashlib.sha256(local).hexdigest(), entry["sha256"])
            for p in games.iterdir():
                p.unlink()
            for tool in [["mazes.py"], ["cartridges.py"], ["game-source.py", "Games"]]:
                subprocess.run(
                    [sys.executable, "-I", "Workshop/" + tool[0], *tool[1:]],
                    cwd=root,
                    check=True,
                )
            self.assertEqual(
                expected, {p.name: p.read_bytes() for p in games.iterdir()}
            )
            with self.assertRaises(ValueError):
                stage(site)

    def test_existing_library_is_never_overwritten(self):
        with TemporaryDirectory() as scratch:
            site = Path(scratch)
            (site / "_headers").write_text("/*\n")
            (site / "games.json").write_bytes(b"mine")
            with self.assertRaises(FileExistsError):
                stage(site)
            self.assertEqual((site / "games.json").read_bytes(), b"mine")
            self.assertFalse((site / "games").exists())
