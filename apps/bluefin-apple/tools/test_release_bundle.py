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
