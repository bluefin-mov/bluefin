"""Exercise the installer with a paired Wi-Fi phone and no device info service."""
from contextlib import nullcontext
from pathlib import Path
from unittest.mock import patch
import json
import plistlib
import runpy
import subprocess
import sys
import tempfile
import unittest
import uuid


class WirelessInstallTests(unittest.TestCase):
    def test_renewal_worker_only_handles_its_enrolled_device(self):
        script = Path(__file__).with_name("install-device.py")
        install = runpy.run_path(str(script))["enrolled_install"]
        with tempfile.TemporaryDirectory() as tmp, patch.object(Path, "home", return_value=Path(tmp)), \
             patch("subprocess.run") as run:
            target = uuid.uuid4()
            app = Path(tmp) / "Release.app"
            info = {"CFBundleSupportedPlatforms": ["iPhoneOS"]}
            self.assertFalse(install(target, app, info))
            folder = Path(tmp) / "Library/Application Support/Bluefin/PhoneUpdates"
            folder.mkdir(parents=True, mode=0o700)
            (folder / "state.json").touch()
            self.assertFalse(install(target, app, {"CFBundleSupportedPlatforms": ["AppleTVOS"]}))
            run.assert_not_called()
            run.return_value.returncode = 64
            self.assertFalse(install(target, app, info))
            run.return_value.returncode = 75
            with self.assertRaisesRegex(SystemExit, "pending"):
                install(target, app, info)
            run.return_value.returncode = 1
            with self.assertRaisesRegex(SystemExit, "could not confirm"):
                install(target, app, info)
            run.return_value.returncode = 0
            self.assertTrue(install(target, app, info))
            self.assertEqual(run.call_args.args[0][-3:], ["dispatch", str(target), app])

    def install(self, pairing="paired", platform="iOS", error=None, watch=None, development=True):
        target = str(uuid.uuid4())
        device = dict(identifier=target,
                      hardwareProperties=dict(reality="physical", platform=platform),
                      connectionProperties=dict(pairingState=pairing, transportType="localNetwork",
                                                tunnelState="disconnected"))
        with tempfile.TemporaryDirectory() as tmp:
            app = Path(tmp).resolve()
            (app / "Info.plist").write_bytes(plistlib.dumps(dict(
                CFBundleSupportedPlatforms=["iPhoneOS"], CFBundleIdentifier="fixture", CFBundleVersion="1")))
            if watch is not None:
                bundle = app / "Watch" / "Fixture.app"
                bundle.mkdir(parents=True)
                (bundle / "Info.plist").write_bytes(plistlib.dumps(watch))
            tool = app / "devicectl"
            tool.touch()
            self.installs = []

            def invoke(argv, **kwargs):
                self.assertTrue(kwargs["check"])
                if argv[0] == "/usr/bin/codesign":
                    return
                if argv[1:3] == ["list", "devices"]:
                    argv[-1].write_text(json.dumps({"result": {"devices": [device]}}))
                    return
                self.assertEqual(argv[1:6], ["device", "install", "app", "--device", target])
                self.assertEqual(argv[-1], app)
                self.installs.append(target)
                if error:
                    raise error

            script = Path(__file__).with_name("install-device.py")
            with patch.object(Path, "home", return_value=app), patch.object(sys, "argv", [str(script), target, str(app), "--local-development"]), \
                 patch("subprocess.check_output", return_value=str(tool)), \
                 patch("subprocess.run", side_effect=invoke), \
                 patch("device_profiles.read_profile", return_value={"Entitlements": {"get-task-allow": development}}), \
                 patch("device_profiles.renewed", return_value=nullcontext(app)):
                runpy.run_path(str(script), run_name="__main__")

    def test_distribution_requires_release_verification(self):
        with self.assertRaises(SystemExit):
            self.install(development=False)
        self.assertFalse(self.installs)

    def test_installs_without_a_lock_state_query(self):
        self.install()
        self.assertEqual(len(self.installs), 1)

    def test_watch_must_point_to_this_phone_app_before_transfer(self):
        self.install(watch={"WKCompanionAppBundleIdentifier": "fixture"})
        self.assertEqual(len(self.installs), 1)
        for watch in [{}, {"WKCompanionAppBundleIdentifier": "other"}]:
            with self.subTest(watch=watch), self.assertRaisesRegex(SystemExit, "WKCompanionAppBundleIdentifier"):
                self.install(watch=watch)
            self.assertFalse(self.installs)

    def test_rejected_transfer_is_reported_once(self):
        with self.assertRaises(subprocess.CalledProcessError):
            self.install(error=subprocess.CalledProcessError(1, "install"))
        self.assertEqual(len(self.installs), 1)

    def test_wrong_platform_and_unpaired_phones_are_rejected(self):
        for options in [dict(platform="tvOS"), dict(pairing="unpaired")]:
            with self.subTest(options=options), self.assertRaises(SystemExit):
                self.install(**options)
            self.assertFalse(self.installs)
