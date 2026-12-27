"""Run after build-web.sh --static-site. Mutate only private copies."""
import json
from pathlib import Path
import runpy
import shutil
import sys
import tempfile
from unittest.mock import patch

app = Path(__file__).resolve().parents[1]
check = runpy.run_path(str(app / "site/check-release.py"))
original = Path(sys.argv[1]).resolve()
verify = check["verify"]
verify(original)

with tempfile.TemporaryDirectory() as temp:
    site = Path(temp) / "release"
    shutil.copytree(original, site)
    manifest = json.loads((site / "manifest.webmanifest").read_text())
    assets = site / "assets" / manifest["bluefin"]["id"]
    inventory = (app / "site/web-licenses.txt").read_text()

    def reject(error):
        try:
            verify(site)
        except ValueError as exc:
            if error in str(exc):
                print("Rejected", error)
                return
            raise
        raise AssertionError(f"Accepted altered release with {error}")

    with patch.dict(verify.__globals__, inventory=lambda: inventory + "new dependency"):
        reject("Dependencies or notices changed")
    with patch.dict(verify.__globals__, inventory=lambda: inventory):
        for path, error in [
            (site / "LICENSE", "Wrong root license"),
            (site / "font-notices.txt", "Missing web dependency inventory"),
            (site / "privacy.html", "Stale privacy"),
            (site / "index.html", "Missing public link"),
            (assets / "mediabunny.LICENSE", "Unexpected vendor"),
            (assets / "boot.js", "Player hash mismatch"),
        ]:
            data = path.read_bytes()
            path.write_bytes(b"altered")
            reject(error)
            path.write_bytes(data)

        if (assets / "bluefin.wasm.br.bin").exists():
            path = assets / "bluefin.wasm.br.bin"
            data = path.read_bytes()
            path.write_bytes(b"altered")
            reject("Brotli player mismatch")
            path.write_bytes(data)
            path = site / "_headers"
            data = path.read_bytes()
            path.write_bytes(data.replace(b"Content-Encoding: br", b"Content-Encoding: gzip"))
            reject("Missing Brotli decoding header")
            path.write_bytes(data)

        path = site / "font-notices.txt"
        data = path.read_bytes()
        path.write_bytes(data.replace(b"Glowbox", b"Removed", 1))
        reject("Missing room attribution")
        path.write_bytes(data)

        pack = runpy.run_path(str(app / "site/source.py"))
        contents = pack["contents"]
        def change(name):
            if name == "apps/bluefin-gpui/src/lib.rs":
                return b"wrong source"
            return contents(name)

        with patch.dict(pack["pack"].__globals__, contents=change):
            pack["pack"](assets / "source.tar.gz")
        reject("Source differs")
