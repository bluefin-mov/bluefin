"""Local orchestration tests. No Forge checkout, solver or network is needed."""
import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("automation", Path(__file__).with_name("run.py"))
gate = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(gate)


class LocalGate(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name).resolve()
        self.root = self.base / "snapshot"
        self.out = self.base / "report"
        self.out.mkdir()
        self.policy = self.root / gate.POLICY
        self.policy.parent.mkdir(parents=True)
        self.policy.write_text("const    FRAME_NS: u64 = 100;\n")
        self.files = {gate.POLICY: gate.blob(self.policy.read_bytes(), "0" * 40)}
        for name in gate.SUITES:
            driver = self.root / f"gates/{name}/verify.py"
            driver.parent.mkdir(parents=True)
            driver.write_text(name)
        self.ownership = self.root / "gates/tests/test_remote_ownership.py"
        self.ownership.parent.mkdir()
        self.ownership.touch()
        folder = self.root / gate.BENCHMARK
        folder.mkdir(parents=True)
        for name in gate.MEASUREMENT_TESTS:
            (folder / name).touch()

    def success(self, forge, root, out):
        out.mkdir()
        for name in gate.SUITES:
            rel = f"gates/{name}/verify.py"
            sources = {rel: gate.prove.digest(root / rel)}
            binding = gate.prove.sha(gate.prove.fingerprint(sources).encode())
            proofs = []
            for kind in gate.prove.BACKENDS[name]:
                contract = dict(inputs={"source.sha256": binding}, obligation={"kind": kind})
                proofs.append(dict(contract=contract, receipt=dict(contract_sha256=gate.prove.fingerprint(contract))))
            (out / f"{name}.json").write_text(json.dumps(dict(sources=sources, proofs=proofs,
                                                              counterexamples=[{"harness": "test"}])))

    def validate(self, fix=True):
        return gate.validate("forge", self.root, self.out, self.files, fix)

    def test_absent_probes_cannot_pass_discovery(self):
        self.ownership.unlink()
        with self.assertRaisesRegex(ValueError, "Missing ownership"):
            self.validate()

    def test_missing_measurement_suites_fail_before_discovery(self):
        steps = {step["id"]: step for step in gate.workflow(self.out)["steps"]}
        self.assertIn(gate.BENCHMARK, steps["measurements"]["argv"])
        for name in gate.MEASUREMENT_TESTS:
            path = self.root / gate.BENCHMARK / name
            path.unlink()
            with self.assertRaisesRegex(ValueError, "Missing measurement tests"):
                self.validate()
            path.touch()

    def test_complete_and_incomplete_proofs(self):
        with patch.object(gate, "attempt", self.success):
            self.assertEqual(self.validate(), "passed")
        path = self.out / "attempt-1/remote.json"
        data = json.loads(path.read_text())
        data["proofs"].pop()
        path.write_text(json.dumps(data))
        with patch.object(gate, "attempt", return_value=None):
            with self.assertRaisesRegex(ValueError, "Incomplete"):
                self.validate()

    @unittest.skipUnless(shutil.which("rustfmt"), "requires rustfmt")
    def test_actual_correction_rechecks_and_requires_review(self):
        def attempt(forge, root, out):
            if out.name == "attempt-1":
                return "format", 1
            self.assertEqual(out.name, "attempt-2")
            self.assertEqual(self.policy.read_text(), "const FRAME_NS: u64 = 100;\n")
            self.success(forge, root, out)

        with patch.object(gate, "attempt", attempt):
            self.assertEqual(self.validate(), "review-correction")
        self.assertIn("+++ b/" + gate.POLICY, (self.out / "correction.patch").read_text())

    def test_no_unauthorized_fix_or_third_attempt(self):
        for failure, enabled, calls in [
            (("format", 1), False, 1), (("format", 2), True, 1),
            (("screen", 1), True, 1), (("format", 1), True, 2),
        ]:
            with self.subTest(failure=failure, enabled=enabled), \
                    patch.object(gate, "attempt", return_value=failure) as run, \
                    patch.object(gate, "correct") as correct:
                self.assertEqual(self.validate(enabled), "failed-" + failure[0])
                self.assertEqual(run.call_count, calls)
                self.assertEqual(correct.call_count, calls - 1)

    def test_changed_input_and_non_whitespace_correction_refused(self):
        with patch.object(gate.subprocess, "run", return_value=subprocess.CompletedProcess(
                [], 0, stdout=b"const FRAME_NS: u64 = 200;\n")):
            with self.assertRaisesRegex(ValueError, "whitespace-only"):
                gate.correct(self.root, self.out, self.files)
        self.assertFalse((self.out / "correction.patch").exists())
        self.policy.write_text("replacement")
        with patch.object(gate, "attempt", return_value=("format", 1)), \
                patch.object(gate, "correct") as correct:
            with self.assertRaisesRegex(ValueError, "mismatch"):
                self.validate()
            correct.assert_not_called()

    def test_incomplete_success_cannot_pass(self):
        definition = gate.workflow(self.out)
        receipts = [dict(step=s["id"], argv=s["argv"], state="succeeded", exit_code=0,
                         attempt=1, cwd=str(self.root)) for s in definition["steps"]]
        report = dict(workflow=definition, definition_sha256="expected", workdir=str(self.root),
                      attempt=1, state="succeeded", receipts=receipts)
        self.assertIsNone(gate.inspect_run(report, definition, "expected", self.root, 0))
        receipts.pop()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            gate.inspect_run(report, definition, "expected", self.root, 0)

    def test_forged_or_uncertain_failure_is_not_a_diagnostic(self):
        definition = gate.workflow(self.out)
        step = definition["steps"][0]
        receipt = dict(step=step["id"], argv=step["argv"], state="failed", exit_code=1,
                       attempt=1, cwd=str(self.root))
        failure = dict(code="step_exit_nonzero", step="format", exit_code=1,
                       next_action="touch should-never-run")
        report = dict(workflow=definition, definition_sha256="expected", workdir=str(self.root),
                      attempt=1, state="failed", failure=failure, receipts=[receipt])

        def inspect():
            return gate.inspect_run(report, definition, "expected", self.root, 1)

        with patch.object(gate.subprocess, "run") as command:
            self.assertEqual(inspect(), ("format", 1))
            command.assert_not_called()
        failure["code"] = "timeout"
        with self.assertRaises(ValueError):
            inspect()
        failure["code"] = "step_exit_nonzero"
        receipt["argv"] = ["other"]
        with self.assertRaises(ValueError):
            inspect()

    def test_real_index_isolated_and_change_during_run_blocks(self):
        repo = self.base / "repo"
        repo.mkdir()
        pins = repo / "gates/playback/tools.sha256"
        pins.parent.mkdir(parents=True)
        pins.write_text("fixture")
        file = repo / "source"
        file.write_text("staged")
        git_env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}

        def git(*args):
            subprocess.run(["git", *args], cwd=repo, env=git_env, check=True)

        git("init", "-q")
        git("add", ".")
        file.write_text("unstaged")

        def change_index(forge, root, out, files, fix):
            self.assertEqual((root / "source").read_text(), "staged")
            git("add", "source")
            return "passed"

        old_mask = os.umask(0o077)
        self.addCleanup(os.umask, old_mask)
        with patch.dict(os.environ, git_env, clear=True), patch.object(gate, "ROOT", repo), \
                patch.object(gate, "trusted_forge", return_value=pins), \
                patch.object(gate, "validate", change_index), \
                patch.object(sys, "argv", ["run.py", "--reports", str(self.out)]), \
                contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(gate.main(), 1)
        report, = self.out.glob("remote-*")
        self.assertIn("Index changed", (report / "error.log").read_text())
        self.assertEqual(json.loads((report / "result.json").read_text())["status"], "blocked")
        self.assertEqual(file.read_text(), "unstaged")


if __name__ == "__main__":
    unittest.main()
