"""Exercise the release checker and real native verifier with disposable inputs."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import time

app = Path(__file__).resolve().parents[1]
script = app / "site/check-release.py"
checks = runpy.run_path(str(script))
verifier = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    site = root / "site"
    site.mkdir()
    (site / "assets").mkdir()
    entry, module = site / "index.html", site / "assets/client.wasm"
    entry.write_bytes(b"app")
    module.write_bytes(os.urandom(1024))
    inventory = root / "inventory"
    inventory.write_bytes(checks["signed_inventory"](site))
    pin, signature = root / "pin", root / "signature"
    seed = os.urandom(32)
    pin.write_bytes(subprocess.check_output([verifier, "publisher-pin"], input=seed))
    signature.write_bytes(subprocess.check_output(
        [verifier, "sign", "web", "101", str(int(time.time()) + 120), inventory], input=seed))

    checkpoint = root / "local.db"
    initialize = [verifier, "initialize", "web", "100", pin, checkpoint]
    subprocess.run(initialize, check=True)
    if subprocess.run(initialize, capture_output=True).returncode == 0:
        raise AssertionError("Re-provisioned existing release state")

    def verify(accepted, installed=100, record=False):
        try:
            checks["verify_signed"](site, verifier, installed, pin, signature, checkpoint, record=record)
        except (ValueError, subprocess.CalledProcessError):
            if accepted:
                raise
        else:
            if not accepted:
                raise AssertionError("Expected signed release rejection")

    verify(True)
    verify(False, 99)
    verify(False, 101)
    entry.write_bytes(b"bad")
    verify(False)
    entry.write_bytes(b"app")
    extra = site / "other"
    extra.write_bytes(b"extra")
    verify(False)
    extra.unlink()
    module.rename(extra)
    verify(False)
    extra.rename(module)
    if os.name == "posix":
        extra.symlink_to(module)
        verify(False)
        extra.unlink()
    original = module.read_bytes()
    module.unlink()
    verify(False)
    module.write_bytes(original)
    verify(True, record=True)
    verify(False)
    verify(False, 101)
    signature.write_bytes(subprocess.check_output(
        [verifier, "sign", "web", "102", str(int(time.time()) + 120), inventory], input=seed))
    verify(False, 100)
    verify(True, 101)
    checkpoint.unlink()
    try:
        verify(True, 101)
    except FileNotFoundError:
        pass
    else:
        raise AssertionError("Missing checkpoint was silently re-created")
    assert subprocess.run([sys.executable, script, site], capture_output=True).returncode == 2
