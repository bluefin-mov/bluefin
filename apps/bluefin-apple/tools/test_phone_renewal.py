from datetime import datetime, timedelta
from pathlib import Path
import json
import plistlib
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import phone_renewal as worker


class RenewalTests(unittest.TestCase):
    def setUp(self):
        self.at = datetime(2026, 5, 1)
        self.state = dict(build=2, installed=2, slot="signed.test", pending=False,
                          config={"id": "test", "targets": {}, "udid": "fixture"},
                          expires=(self.at + timedelta(days=7)).isoformat())
        self.temporary = TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        home = patch.object(worker, "HOME", self.root)
        home.start()
        self.addCleanup(home.stop)
        clock = patch.object(worker, "now", return_value=self.at)
        clock.start()
        self.addCleanup(clock.stop)

    def test_due_three_days_before_earliest_target(self):
        near = self.at + timedelta(days=4)
        self.assertEqual(worker.action(self.state, near - timedelta(seconds=1)), "current")
        self.assertEqual(worker.action(self.state, near), "sign")
        self.assertEqual(worker.action(self.state, near + timedelta(days=10)), "sign")
        self.state["last_issue"] = near.isoformat()
        self.assertEqual(worker.action(self.state, near + timedelta(hours=1)), "retry_signing")
        self.assertEqual(worker.action(self.state, near + timedelta(hours=3)), "sign")
        self.assertEqual(worker.agent_spec()["StartInterval"], 1800)
        self.assertTrue(worker.agent_spec()["RunAtLoad"])

    def test_prepared_update_does_not_imply_phone_connection_or_delivery(self):
        self.state.update(installed=1, pending=True)
        metadata = {"transportType": "localNetwork", "pairingState": "paired",
                    "tunnelState": "disconnected", "lastConnectionDate": "old"}
        device = {"identifier": "test", "hardwareProperties": {
            "udid": "fixture", "reality": "physical", "platform": "iOS"},
            "connectionProperties": metadata}
        with patch.object(worker, "ctl", return_value={"devices": [device]}) as ctl:
            report = worker.delivery_status(self.state)
            ctl.assert_called_once_with(["list", "devices"])
            self.assertEqual(report["apple_connection"], "disconnected")
            self.assertEqual(report["last_confirmed_build"], 1)
            self.assertEqual(report["prepared_build"], 2)
            self.assertNotIn("fixture", json.dumps(report))
            self.assertNotIn("localNetwork", json.dumps(report))
            metadata["tunnelState"] = "connected"
            report = worker.delivery_status(self.state)
            self.assertEqual(report["apple_connection"], "connected")
            self.assertTrue(report["pending"])
            self.assertEqual(report["last_confirmed_build"], 1)
            device["hardwareProperties"]["udid"] = "other"
            self.assertEqual(worker.delivery_status(self.state)["apple_connection"], "pairing_changed")
            metadata["pairingState"] = "unpaired"
            self.assertEqual(worker.delivery_status(self.state)["apple_connection"], "unavailable")

    def test_offline_status_does_not_schedule_an_install(self):
        with patch.object(worker, "ctl", side_effect=OSError("private")), \
             patch.object(worker, "deliver") as deliver:
            report = worker.delivery_status(self.state)
            self.assertEqual(report["apple_connection"], "unavailable")
            self.assertFalse(report["pending"])
            self.assertNotIn("private", json.dumps(report))
            deliver.assert_not_called()

    def test_idle_does_not_require_a_phone(self):
        with patch.object(worker, "inventory") as inventory, patch.object(worker, "sign") as sign:
            self.assertEqual(worker.process(self.state), "current")
            inventory.assert_not_called()
            sign.assert_not_called()

    def test_prepare_without_reachable_phone(self):
        with patch.object(worker, "sign") as sign, patch.object(worker, "inventory") as inventory:
            self.assertEqual(worker.process(self.state, force=True, only_sign=True), "prepared")
            sign.assert_called_once()
            inventory.assert_not_called()

    def test_install_is_bound_to_observed_version_and_confirmed_afterwards(self):
        profiles = {"app": {"ExpirationDate": datetime.fromisoformat(self.state["expires"])}}
        self.state.update(pending=True, installed=1)
        with patch.object(worker, "inspect", return_value=({}, profiles, 2)), \
             patch.object(worker, "inventory", side_effect=[OSError(), 3, 1, 1, 1, 2]), \
             patch.object(worker, "ctl") as ctl:
            with self.assertRaises(OSError):
                worker.process(self.state)
            with self.assertRaisesRegex(ValueError, "Unexpected installed"):
                worker.process(self.state)
            ctl.assert_not_called()
            with self.assertRaisesRegex(ValueError, "Post-install"):
                worker.process(self.state)
            self.assertTrue(self.state["pending"])
            self.assertEqual(self.state["installed"], 1)
            self.assertEqual(worker.process(self.state), "confirmed")
            self.assertEqual(ctl.call_count, 2)
            self.assertEqual(self.state["installed"], 2)
            self.assertFalse(self.state["pending"])
            self.assertEqual(worker.process(self.state), "current")

    def test_recover_previous_snapshot_only_with_device_confirmation(self):
        candidate = "signed-" + "a" * 32 + ".app"
        (self.root / candidate).mkdir()
        self.state.update(pending=True, build=3, installed_expires=self.state["expires"],
                          release=dict(previous_slot=self.state["slot"], installed=2), slot=candidate)
        profiles = {"app": {"ExpirationDate": datetime.fromisoformat(self.state["expires"])}}
        with patch.object(worker, "inspect", return_value=({}, profiles, 2)), \
                patch.object(worker, "inventory", side_effect=[OSError(), 3, 2]), \
                patch.object(worker, "ctl") as installer:
            with self.assertRaises(OSError):
                worker.cancel_release(self.state)
            with self.assertRaisesRegex(ValueError, "not confirmed"):
                worker.cancel_release(self.state)
            self.assertTrue((self.root / candidate).is_dir())
            worker.cancel_release(self.state)
            self.assertFalse((self.root / candidate).exists())
            self.assertEqual(self.state["build"], 2)
            self.assertEqual(self.state["slot"], "signed.test")
            self.assertEqual(worker.action(self.state, self.at + timedelta(days=5)), "sign")
            installer.assert_not_called()

    def test_no_new_build_or_rollback_without_local_release(self):
        self.state["build"] = 4
        self.assertEqual(worker.destination(self.state, 2), 2)
        self.assertEqual(worker.destination(self.state, 4), 4)
        for n in [1, 3, 5]:
            with self.assertRaises(ValueError):
                worker.destination(self.state, n)

    def test_explicit_release_survives_offline_then_installs_once(self):
        self.state["config"]["bundle"] = "app"
        app = self.root / "Release.app"
        app.mkdir()
        (app / "Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": "app"}))
        profiles = {"app": {"CreationDate": self.at, "ExpirationDate": self.at + timedelta(days=7)}}
        with patch.object(worker, "duplicate", side_effect=lambda src, dst: dst.mkdir()) as copy, \
             patch.object(worker, "inspect", return_value=({}, profiles, 3)), \
             patch.object(worker, "inventory", side_effect=[OSError(), 2, 3]), \
             patch.object(worker, "ctl") as install:
            self.assertIsNone(worker.dispatch(self.state, "other", app))
            self.state["config"]["bundle"] = "other"
            self.assertIsNone(worker.dispatch(self.state, "test", app))
            copy.assert_not_called()
            self.state["config"]["bundle"] = "app"
            self.assertEqual(worker.dispatch(self.state, "test", app), "queued")
            install.assert_not_called()
            saved = json.loads((self.root / "state.json").read_bytes())
            self.assertEqual((saved["installed"], saved["build"], saved["pending"]), (2, 3, True))
            with self.assertRaisesRegex(ValueError, "not newer"):
                worker.dispatch(saved, "test", app)
            self.assertEqual(worker.process(saved), "confirmed")
            self.assertEqual(worker.process(saved), "current")
            install.assert_called_once()

    def test_stale_newer_build_needs_renewal_before_delivery(self):
        app = self.root / "Release.app"
        app.mkdir()
        profiles = {"app": {"CreationDate": self.at - timedelta(days=2),
                            "ExpirationDate": self.at + timedelta(days=5)}}
        with patch.object(worker, "duplicate", side_effect=lambda src, dst: dst.mkdir()), \
             patch.object(worker, "inspect", return_value=({}, profiles, 3)):
            worker.submit(self.state, app)
        self.assertEqual(worker.action(self.state, self.at), "sign")
        self.state["last_issue"] = self.at.isoformat()
        self.assertEqual(worker.action(self.state, self.at), "retry_signing")
        self.assertEqual(worker.action(self.state, self.at + worker.RETRY), "sign")

    def test_renewal_failure_restores_only_matching_profiles(self):
        p = self.root / "original.mobileprovision"
        other = self.root / "other.mobileprovision"
        p.write_bytes(b"keep")
        other.write_bytes(b"other")
        def profile(name):
            return {"Entitlements": {"application-identifier": name, "get-task-allow": True},
                    "ExpirationDate": self.at, "ProvisionedDevices": ["fixture"],
                    "TeamIdentifier": ["test"], "Platform": ["iOS"]}
        local = profile("test.app")
        with patch.object(worker, "installed_profiles", return_value=[(p, local), (other, profile("other"))]):
            with self.assertRaises(OSError):
                with worker.parked_profiles(self.root, {worker.key(local): local}, "fixture"):
                    self.assertFalse(p.exists())
                    self.assertTrue(other.exists())
                    raise OSError("issuance stopped")
        self.assertEqual(p.read_bytes(), b"keep")
        self.assertEqual(other.read_bytes(), b"other")


if __name__ == "__main__":
    unittest.main()
