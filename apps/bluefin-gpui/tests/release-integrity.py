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
    # The immutable Cargo inputs have already been checked on the original.
    with patch.dict(verify.__globals__, inventory=lambda: inventory, verify_notice_inputs=lambda: None):
        for path, error in [
            (site / "LICENSE", "Wrong root license"),
            (site / "privacy.html", "Stale privacy"),
            (site / "index.html", "Missing public link"),
            (assets / "mediabunny.LICENSE", "Unexpected vendor"),
            (assets / "boot.js", "Player hash mismatch"),
        ]:
            data = path.read_bytes()
            path.write_bytes(b"altered")
            reject(error)
            path.write_bytes(data)

        path = assets / "boot.js"
        data = path.read_bytes()
        path.write_bytes(data.replace(b'const manifest = {"size":', b'const manifest = {"size":9', 1))
        reject("Player hash mismatch")
        path.write_bytes(data)
        for path, error in [
            (assets / "bluefin.wasm.br.bin", "Brotli availability mismatch"),
            (assets / "desktop.bin", "Portable download availability mismatch"),
            (assets / "player.0.bin", "Damaged recovery block"),
            (assets / "update.bin", "Missing advertised patch"),
        ]:
            if path.is_file():
                data = path.read_bytes()
                path.unlink()
                reject(error)
                path.write_bytes(data)

        # Reconstructing the build ID must catch binding changes even when
        # the media bytes and their advertised hashes still agree.
        path = assets / "bluefin_gpui.js"
        data = path.read_bytes()
        path.write_bytes(b"")
        reject("Portable content mismatch" if (assets / "desktop.bin").exists() else "Build ID mismatch")
        path.write_bytes(data)

        if (assets / "desktop.bin").exists():
            import zipfile
            path = assets / "desktop.bin"
            data = path.read_bytes()
            with zipfile.ZipFile(path) as archive:
                files = [(i, archive.read(i)) for i in archive.infolist()]
            with zipfile.ZipFile(path, "w") as archive:
                for info, payload in files:
                    if info.filename == "Bluefin/Bluefin.player":
                        payload = payload.replace(b"Connection: close\r\n", b"Content-Encoding: br\r\n", 1)
                    archive.writestr(info, payload)
            reject("Invalid portable headers")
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
        # Remove each notice independently. Erasing the entire file only
        # exercises the first validation, leaving the later ones untested.
        for notice, error in [
            ("wasm-stdlib.txt", "Missing Wasm standard library notices"),
            ("web-licenses.txt", "Missing web dependency inventory"),
        ]:
            content = (app / "site" / notice).read_bytes()
            path.write_bytes(data.replace(content, b"", 1))
            reject(error)
        path.write_bytes(data[:-1])
        reject("Missing Rust notices")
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
