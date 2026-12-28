from datetime import datetime, timedelta
from pathlib import Path
import plistlib
import tempfile
import unittest
from unittest.mock import patch

import prepare_connect_update as updater


class PrepareTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.app = Path(tmp.name)
        self.now = datetime(2026, 1, 2)
        self.metadata = dict(CFBundleIdentifier="test.bluefin", CFBundleVersion="2",
                             CFBundleSupportedPlatforms=["iPhoneOS"])
        (self.app / "Info.plist").write_bytes(plistlib.dumps(self.metadata))
        self.profile = dict(TeamIdentifier=["TEST"], ApplicationIdentifierPrefix=["TEST"],
                            ExpirationDate=self.now + timedelta(days=1), CreationDate=self.now,
                            Entitlements={"application-identifier": "TEST.test.bluefin"})

    def test_check_target_and_signature(self):
        with patch.object(updater.subprocess, "run") as verify, \
             patch.object(updater, "read_profile", return_value=self.profile):
            self.assertEqual(updater.inspect_bundle(self.app, "test.bluefin", 2, self.now), "ios")
            verify.assert_called_once_with(["/usr/bin/codesign", "--verify", "--deep", "--strict", self.app], check=True)
            for bundle, build in [("test.other", 2), ("test.bluefin", 1)]:
                with self.assertRaises(ValueError):
                    updater.inspect_bundle(self.app, bundle, build, self.now)

    def test_bad_profile_in_extension_blocks_entire_release(self):
        extension = self.app / "Widget.appex"
        extension.mkdir()
        (extension / "Info.plist").write_bytes(plistlib.dumps(dict(CFBundleIdentifier="test.widget")))
        for overrides in [dict(ExpirationDate=self.now), dict(TeamIdentifier=["OTHER"]),
                          dict(Entitlements={"application-identifier": "TEST.test.other"})]:
            extra = dict(self.profile, Entitlements={"application-identifier": "TEST.test.widget"})
            extra.update(overrides)
            with patch.object(updater.subprocess, "run"), patch.object(updater, "read_profile",
                    side_effect=[self.profile, extra]), self.assertRaises(ValueError):
                updater.inspect_bundle(self.app, "test.bluefin", 2, self.now)

    def test_paired_phone_must_be_covered_by_every_profile(self):
        phone = dict(self.profile, ProvisionedDevices=["test-device"])
        with patch.object(updater.subprocess, "run"), patch.object(updater, "read_profile", return_value=phone):
            self.assertEqual(updater.inspect_bundle(self.app, "test.bluefin", 2, self.now, "test-device"), "ios")
            for unsupported in ["", "other-device"]:
                with self.assertRaises(ValueError):
                    updater.inspect_bundle(self.app, "test.bluefin", 2, self.now, unsupported)
        extension = self.app / "Widget.appex"
        extension.mkdir()
        (extension / "Info.plist").write_bytes(plistlib.dumps(dict(CFBundleIdentifier="test.widget")))
        widget = dict(self.profile, Entitlements={"application-identifier": "TEST.test.widget"})
        with patch.object(updater.subprocess, "run"), patch.object(updater, "read_profile", side_effect=[phone, widget]):
            with self.assertRaisesRegex(ValueError, "target is missing"):
                updater.inspect_bundle(self.app, "test.bluefin", 2, self.now, "test-device")

    def test_existing_package_preserved(self):
        file = self.app / "exists.ipa"
        file.write_bytes(b"original")
        with self.assertRaises(FileExistsError):
            updater.prepare(self.app, "test.bluefin", 2, file)
        self.assertEqual(file.read_bytes(), b"original")
