"""Fast checks for proof input binding and failure handling, without a proof toolchain."""
import io
import json
import os
from pathlib import Path
import subprocess
import tarfile
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import verify as gate


class MusicGateTests(unittest.TestCase):
    def setUp(self):
        self.inputs = gate.read_inputs()
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)

    def test_live_templates_cover_every_harness_and_fault(self):
        gate.check_callers(self.inputs)
        lib = gate.decisions(self.inputs)
        playlist = gate.occurrence(self.inputs)
        self.assertEqual(lib.count("#[kani::proof]"), len(gate.COVERS))
        for name, covers in gate.COVERS.items():
            body = lib.split(f"fn {name}() {{", 1)[1].split("\n}", 1)[0]
            self.assertEqual(body.count("kani::cover!"), covers, name)
        files = {"lib.rs": lib, "music_policy.rs": self.inputs[gate.POLICY].decode(),
                 "decision.rs": self.inputs[gate.DECISION].decode()}
        for harness, file, before, _, reason in gate.FAULTS:
            self.assertIn(harness, gate.COVERS)
            self.assertEqual(files[file].count(before), 1)
            self.assertIn(reason, lib)
        self.assertIn("indices.push(index)", playlist)
        self.assertIn("LibraryMatch::Matched(id) => ids.push(id)", playlist)

    def test_disconnected_policy_or_changed_loop_stops_the_gate(self):
        for path, old, new, check in (
            (gate.MUSIC, b"music_policy::prefer(", b"other(", gate.check_callers),
            (gate.FAVORITES, b"music_policy::favorite_visible(", b"other(", gate.check_callers),
            (gate.FAVORITES, b"music_policy::next_favorite(", b"other(", gate.check_callers),
            (gate.LIBRARY, b"preferred(recording, metadata)", b"preferred(metadata, recording)", gate.decisions),
            (gate.IMPORT, b"saturating_add(value.skipped)", b"saturating_add(0)", gate.occurrence),
            (gate.MUSIC, b".buffered(4)", b".buffer_unordered(4)", gate.occurrence),
        ):
            with self.subTest(change=old), self.assertRaises(ValueError):
                check({**self.inputs, path: self.inputs[path].replace(old, new)})
        with self.assertRaisesRegex(ValueError, "compare"):
            gate.decisions({**self.inputs, gate.LIBRARY: self.inputs[gate.LIBRARY] * 2})

    def test_output_needs_a_fresh_external_path(self):
        existing = self.work / "previous.json"
        existing.write_text("keep")
        for path in (gate.HERE / "receipt.json", existing):
            with self.assertRaisesRegex(ValueError, "new external"):
                gate.run(path)
        self.assertEqual(existing.read_text(), "keep")

    def test_incomplete_tool_manifest_is_rejected(self):
        with patch.object(gate.forge, "check_tools", return_value={"forge": "forge"}):
            with self.assertRaisesRegex(ValueError, "manifest"):
                gate.check_tools()

    def test_success_exit_with_stale_contract_does_not_count(self):
        folder = self.work / "kani"
        folder.mkdir()
        command = [str(gate.HARNESS), "lib.rs"]

        def stale_receipt(argv, **kwargs):
            workflow = json.loads(Path(argv[4]).read_text())
            self.assertEqual(workflow["name"], "bluefin-music")
            self.assertEqual(argv[-2:], ["--require-proof", gate.forge.fingerprint(workflow)])
            contract = workflow["steps"][0]["proof"]
            contract["obligation"]["harnesses"]["favorite_scope"] -= 1
            stale = gate.forge.fingerprint(contract)
            contract["obligation"]["harnesses"]["favorite_scope"] += 1
            proof = dict(contract_sha256=stale, stdout_sha256="a" * 64, stderr_sha256="b" * 64)
            receipt = dict(proof=proof, step="verify", argv=command, cwd=str(folder),
                           state="succeeded", exit_code=0)
            report = dict(state="succeeded", workflow=workflow, definition_sha256=argv[-1],
                          receipts=[receipt])
            return subprocess.CompletedProcess(argv, 0, json.dumps(report), "")

        with patch.object(gate.forge.subprocess, "run", side_effect=stale_receipt):
            with self.assertRaisesRegex(ValueError, "mismatched proof receipt"):
                gate.forge.prove(folder, "forge", command, [], dict(kind="kani", harnesses=gate.COVERS),
                                 "0" * 64, name="bluefin-music")

    def test_unrelated_failure_is_not_a_counterexample(self):
        file = self.work / "example.rs"
        file.write_text("original")
        error = subprocess.CompletedProcess([], 1, "", "compilation failed")
        with patch.object(gate.forge.subprocess, "run", return_value=error):
            with self.assertRaisesRegex(ValueError, "counterexample"):
                gate.forge.reject(self.work, [], file.name, "original", "fault", "Failed Checks:", 1)
        self.assertEqual(file.read_text(), "original")

    def test_source_change_during_proof_produces_no_receipt(self):
        changed = {**self.inputs, gate.POLICY: self.inputs[gate.POLICY] + b"\n"}
        tools = dict(forge="forge", verus="verus", **{"kani-driver": "kani-driver"})
        receipt = self.work / "proofs.json"
        with (patch.dict(os.environ),
              patch.object(gate, "read_inputs", side_effect=[self.inputs, changed]),
              patch.object(gate, "check_tools", return_value=tools),
              patch.object(gate.forge, "prove", return_value={}),
              patch.object(gate.forge, "reject")):
            with self.assertRaisesRegex(ValueError, "Inputs changed"):
                gate.run(receipt)
        self.assertFalse(receipt.exists())

    def test_packaged_production_files_must_match_once(self):
        archive = self.work / "source.tar.gz"
        sources = gate.snapshot(self.inputs)
        rows = [("bluefin/" + name, (gate.ROOT / name).read_bytes())
                for name in sources if not name.startswith("gates/")]
        name, data = rows[0]

        def check(records):
            with tarfile.open(archive, "w:gz") as bundle:
                for key, value in records:
                    info = tarfile.TarInfo(key)
                    info.size = len(value)
                    bundle.addfile(info, io.BytesIO(value))
            gate.forge.verify_archive(archive, sources)

        check(rows)
        for corrupt in (rows[1:], rows + rows[:1], [(name, b"!" + data[1:])] + rows[1:]):
            with self.assertRaises(ValueError):
                check(corrupt)


if __name__ == "__main__":
    unittest.main()
