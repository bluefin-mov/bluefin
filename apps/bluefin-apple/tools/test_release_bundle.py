"""Exercise Apple handoff with the production verifier and disposable keys."""
import os
from pathlib import Path
import plistlib
import subprocess
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from datetime import datetime, timedelta
import phone_renewal as worker
from release_bundle import inventory, verified_bundle


class BundleTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.app = root / "Fixture.app"
        self.app.mkdir()
        self.meta = self.app / "Info.plist"
        self.meta.write_bytes(plistlib.dumps({"CFBundleVersion": "12"}))
        self.watch = self.app / "Watch" / "watch.app" / "binary"
        self.watch.parent.mkdir(parents=True)
        self.watch.write_bytes(b"fixture")
        self.args = SimpleNamespace(
            verifier=Path(os.environ.get("BLUEFIN_TEST_VERIFIER", "target/debug/bluefin-connect-update")).resolve(),
            signature=root / "signature", publisher_pin=root / "pin", state=root / "floor", installed=11)
        self.package = root / "inventory.json"
        self.key = os.urandom(32)

    def test_inventory_binds_mode_names_and_nested_content(self):
        original = inventory(self.app)
        self.watch.chmod(0o700)
        self.assertNotEqual(original, inventory(self.app))
        self.watch.unlink()
        self.watch.symlink_to(self.meta)
        with self.assertRaises(ValueError):
            inventory(self.app)

    def tool(self, *args, **kwargs):
        return subprocess.check_output([self.args.verifier, *args], stderr=subprocess.PIPE, **kwargs)

    def sign(self, platform, build):
        self.package.write_bytes(inventory(self.app))
        self.args.signature.write_bytes(self.tool("sign", platform, str(build), str(int(time.time()) + 300),
                                                  self.package, input=self.key))

    def test_enrolled_signed_release_is_rechecked_and_recorded_only_after_readback(self):
        if not self.args.verifier.exists() and "BLUEFIN_TEST_VERIFIER" not in os.environ:
            self.skipTest("Build bluefin-connect-update first")
        self.args.publisher_pin.write_bytes(self.tool("publisher-pin", input=self.key))
        self.tool("initialize", "ios", "11", self.args.publisher_pin, self.args.state)
        self.meta.write_bytes(plistlib.dumps({"CFBundleVersion": "12", "CFBundleIdentifier": "demo"}))
        self.sign("ios", 12)
        config = dict(id="fixture", udid="fixture", bundle="demo", targets={})
        now = datetime.now().replace(microsecond=0)
        expires = now + timedelta(days=5)
        profiles = {"app": {"CreationDate": now, "ExpirationDate": expires}}
        state = dict(config=config, installed=11, build=11, pending=False, expires=expires.isoformat())
        state["slot"] = "signed-" + "f" * 32 + ".app"
        previous = self.app.parent / state["slot"]
        previous.mkdir()
        invoke = subprocess.run
        def codesign(argv, **kwargs):
            if argv[0] != "/usr/bin/codesign":
                return invoke(argv, **kwargs)
        with patch("subprocess.run", side_effect=codesign), patch.object(worker, "now", return_value=now), \
                patch.object(worker, "HOME", self.app.parent), patch.object(worker, "inspect", return_value=({}, profiles, 12)), \
                patch.object(worker, "inventory", side_effect=[OSError(), 11, 11, 11, 11, 12, 12]), \
                patch.object(worker, "ctl") as install:
            self.assertEqual(worker.dispatch(state, "fixture", self.app, self.args), "queued")
            self.assertTrue(state["pending"])
            install.assert_not_called()
            self.args.signature.unlink()
            self.app.rename(self.app.with_name("retired.app"))
            self.assertTrue(previous.is_dir())
            original_pin = self.args.publisher_pin.read_bytes()
            self.args.publisher_pin.write_bytes(b"replaced")
            with self.assertRaisesRegex(ValueError, "trust inputs changed"):
                worker.process(state)
            self.args.publisher_pin.write_bytes(original_pin)
            queued = self.app.parent / state["slot"] / "Watch/watch.app/binary"
            queued.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "Signed bundle changed"):
                worker.process(state)
            install.assert_not_called()
            queued.write_bytes(b"fixture")
            with self.assertRaisesRegex(ValueError, "Post-install readback"):
                worker.process(state)
            self.assertEqual(state["installed"], 11)
            # If the previous install succeeded after an ambiguous response,
            # independently confirm it instead of installing the same app twice.
            self.assertEqual(worker.process(state), "confirmed")
            self.assertEqual(state["installed"], 12)
            self.assertNotIn("release", state)
            self.assertFalse(state["pending"])
            install.assert_called_once()
            self.assertFalse(previous.exists())
            self.sign_from_verified_state_for_test()

    def sign_from_verified_state_for_test(self):
        self.args.signature.write_bytes(self.tool("sign", "ios", "13", str(int(time.time()) + 300),
                                                  self.package, input=self.key))
        self.tool("check", "ios", "12", self.args.publisher_pin, self.args.signature,
                  self.package, self.args.state)

    def test_protected_handoff(self):
        if not self.args.verifier.exists() and "BLUEFIN_TEST_VERIFIER" not in os.environ:
            self.skipTest("Build bluefin-connect-update first")
        for platform in ("ios", "tvos"):
            with self.subTest(platform=platform):
                self.args.state = self.package.parent / platform
                self.args.publisher_pin.write_bytes(self.tool("publisher-pin", input=self.key))
                self.tool("initialize", platform, "11", self.args.publisher_pin, self.args.state)
                self.sign(platform, 13)
                with self.assertRaises(ValueError), verified_bundle(self.app, platform, self.args):
                    self.fail("wrong build")
                self.sign(platform, 12)
                self.watch.write_bytes(b"changed")
                with self.assertRaises(subprocess.CalledProcessError), verified_bundle(self.app, platform, self.args):
                    self.fail("altered embedded target")
                self.watch.write_bytes(b"fixture")
                invoke = subprocess.run
                def codesign(argv, **kwargs):
                    if argv[0] != "/usr/bin/codesign":
                        return invoke(argv, **kwargs)
                    self.assertTrue(kwargs["check"])
                    self.assertNotEqual(argv[-1], self.app)
                with patch("subprocess.run", side_effect=codesign), verified_bundle(self.app, platform, self.args) as staged:
                    self.assertEqual(inventory(staged), self.package.read_bytes())
                    self.assertNotEqual(staged, self.app)
                    with self.assertRaises(BlockingIOError), verified_bundle(self.app, platform, self.args):
                        self.fail("concurrent deployment")
                self.assertFalse(staged.exists())
                with self.assertRaises(ValueError), verified_bundle(self.app, platform, self.args):
                    self.fail("second handoff before readback")
                self.tool("record", platform, "11", self.args.publisher_pin, self.args.signature,
                          self.package, self.args.state)
                self.args.installed = 12
                with self.assertRaises(subprocess.CalledProcessError), verified_bundle(self.app, platform, self.args):
                    self.fail("replay")
                self.args.installed = 11


if __name__ == "__main__":
    unittest.main()
