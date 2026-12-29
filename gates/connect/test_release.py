"""Exercise the release verifier with disposable local Forge signatures."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

import release


class MutationEvidence(unittest.TestCase):
    def test_signed_proof_inventory_is_separated_by_suite_and_source(self):
        def rows(name, n):
            return ("Rejected fault in " + name + " first line\n continuation\n") * n

        logs = {
            "connect-proof": rows("resource_grant.rs", 14) + rows("trust.rs", 5)
                             + rows("Connect.tla", 4) + rows("Membership.tla", 4),
            "remote-proof": rows("lib.rs", 6) + rows("permissions.rs", 12) + rows("lifetime.rs", 1),
            "screen-proof": rows("lib.rs", 36) + rows("linked_screen.rs", 9) + rows("protocol.rs", 7),
        }
        self.assertEqual(release.mutation_counts(logs), dict(connect=27, remote=19, screen=52))
        screen = logs["screen-proof"]
        for changed in [
            {k: v for k, v in logs.items() if k != "screen-proof"},
            {**logs, "screen-proof": screen.removeprefix(rows("lib.rs", 18))},
            {**logs, "screen-proof": screen + rows("protocol.rs", 1)},
            {**logs, "screen-proof": screen.replace("protocol.rs", "lib.rs", 1)},
            {**logs, "screen-proof": screen.removeprefix(rows("lib.rs", 1)),
             "remote-proof": logs["remote-proof"] + rows("lib.rs", 1)},
        ]:
            with self.assertRaisesRegex(ValueError, "Proof mutation inventory"):
                release.mutation_counts(changed)


class ReleaseEvidence(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        base = Path(tmp.name)
        cls.receipt = base / "fixture.prov"
        forge = ["forge", "--state", str(base / "state")]
        release.command(*forge, "init")
        cls.key = json.loads(release.command(*forge, "provenance", "key"))["public_key"]
        path = base / "workflow.json"
        cls.name = "bluefin-evidence-fixture"
        path.write_text(json.dumps({
            "schema": "omnidia-forge-local-ci/v1", "name": cls.name, "workdir": ".",
            "steps": [
                {"id": "revision", "argv": ["git", "rev-parse", "HEAD", "HEAD^{tree}"]},
                {"id": "fixture", "argv": ["git", "rev-parse", "--is-inside-work-tree"]},
            ],
        }))
        cls.workflow = json.loads(release.command(*forge, "ci", "check", path))["definition_sha256"]
        release.command(*forge, "ci", "run", path, "--id", "fixture")
        release.command(*forge, "provenance", "export", "ci", "fixture", cls.receipt)
        cls.commit = release.command("git", "rev-parse", "HEAD")

    def check(self, **override):
        args = dict(forge="forge", receipt=self.receipt, commit=self.commit, key=self.key,
                    workflow=self.workflow, github=release.ROOT, name=self.name)
        return release.verify(**{**args, **override})

    def test_signed_revision(self):
        self.assertRegex(self.check(), r"^[0-9a-f]{64}$")

    def test_requires_all_pins_and_expected_context(self):
        for field, value in [
            ("key", "0" * 64), ("workflow", "1" * 64),
            ("commit", "0" * 40), ("name", "bluefin-connect"),
        ]:
            with self.subTest(field=field), self.assertRaises((ValueError, subprocess.CalledProcessError)):
                self.check(**{field: value})

    def test_incomplete_receipt(self):
        partial = self.receipt.with_name("partial.prov")
        partial.write_bytes(self.receipt.read_bytes()[:-30])
        with self.assertRaises(subprocess.CalledProcessError):
            self.check(receipt=partial)

    def test_changed_statement_or_test_inventory(self):
        with self.assertRaisesRegex(ValueError, "statement changed"):
            release.inventory(self.receipt, "0" * 64)
        with self.assertRaisesRegex(ValueError, "Rust test exclusion"):
            release.summarize({"connect": "test unreviewed ... ignored, new fixture\n"
                               "test result: ok. 2 passed; 0 failed; 1 ignored;\n"})

    def test_source_evidence_cannot_clear_unfinished_qualification(self):
        section = "## Consolidation and release acceptance\n"
        complete = section + "- [x] Acceptance run\n"
        release.require_qualification(complete, 0)
        for document, blockers in [
            ("", 0), (section, 0), (complete + section, 0), (complete, 1),
            (complete + "- [ ] Physical custody\n", 0), (complete + "- Unknown\n", 0)
        ]:
            with self.subTest(document=document, blockers=blockers), self.assertRaises(ValueError):
                release.require_qualification(document, blockers)

    def test_missing_evidence(self):
        with self.assertRaises(subprocess.CalledProcessError):
            self.check(receipt=self.receipt.with_name("absent.prov"))


if __name__ == "__main__":
    unittest.main()
