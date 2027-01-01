"""Exercise the release verifier with disposable local Forge signatures."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import release


class MutationEvidence(unittest.TestCase):
    def test_signed_proof_inventory_is_separated_by_suite_and_source(self):
        def rows(name, n):
            return ("Rejected fault in " + name + " first line\n continuation\n") * n

        logs = {
            "connect-proof": rows("resource_grant.rs", 19) + rows("trust.rs", 5)
                             + rows("Connect.tla", 4) + rows("Membership.tla", 4)
                             + rows("Receiver.tla", 8) + rows("Enrollment.tla", 7),
            "remote-proof": rows("lib.rs", 6) + rows("permissions.rs", 12) + rows("lifetime.rs", 1),
            "screen-proof": rows("lib.rs", 36) + rows("linked_screen.rs", 9) + rows("protocol.rs", 7),
        }
        self.assertEqual(release.mutation_counts(logs), dict(connect=47, remote=19, screen=52))
        screen = logs["screen-proof"]
        for changed in [
            {k: v for k, v in logs.items() if k != "screen-proof"},
            {**logs, "connect-proof": logs["connect-proof"].replace("Enrollment.tla", "Receiver.tla", 1)},
            {**logs, "screen-proof": screen.removeprefix(rows("lib.rs", 18))},
            {**logs, "screen-proof": screen + rows("protocol.rs", 1)},
            {**logs, "screen-proof": screen.replace("protocol.rs", "lib.rs", 1)},
            {**logs, "screen-proof": screen.removeprefix(rows("lib.rs", 1)),
             "remote-proof": logs["remote-proof"] + rows("lib.rs", 1)},
        ]:
            with self.assertRaisesRegex(ValueError, "Proof mutation inventory"):
                release.mutation_counts(changed)


class RetainedOutputs(unittest.TestCase):
    def setUp(self):
        import artifacts
        self.outputs = artifacts
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.base = Path(tmp.name)
        (self.base / "site").mkdir()
        (self.base / "site/index.html").write_bytes(b"fixture")
        (self.base / "candidate").mkdir()
        binary = self.base / "candidate/server"
        binary.write_bytes(b"executable fixture")
        site = "Bluefin CI SHA-256 site " + artifacts.site_digest(self.base / "site") + "\n"
        server = artifacts.file_digest(binary)
        self.logs = {
            "packaged-browser": site + "browser output\n" + site,
            "server-process": f"{server}  /ci/candidate/server\nprocess output\n/ci/candidate/server: OK\n",
        }
        for suite in ("connect", "screen", "remote"):
            path = self.base / (suite + ".json")
            path.write_text(json.dumps({"suite": suite}))
            self.logs[suite + "-proof"] = f"Bluefin CI SHA-256 {suite} {artifacts.file_digest(path)}\n"

    def test_retained_bytes_must_match_every_producing_step(self):
        self.outputs.compare(self.logs, self.base)
        for name in ("site/index.html", "candidate/server", "remote.json", "connect.json", "screen.json"):
            path = self.base / name
            original = path.read_bytes()
            path.write_bytes(original + b" ")
            with self.subTest(name=name), self.assertRaises(ValueError):
                self.outputs.compare(self.logs, self.base)
            path.write_bytes(original)
        (self.base / "site/added.js").write_bytes(b"extra")
        with self.assertRaises(ValueError):
            self.outputs.compare(self.logs, self.base)

    def test_missing_duplicate_and_wrong_step_are_not_evidence(self):
        for step, text in self.logs.items():
            for wrong in ("", text * 2, text.splitlines()[0], self.logs.get("screen-proof", "")):
                if wrong != text:
                    with self.subTest(step=step), self.assertRaises(ValueError):
                        self.outputs.compare({**self.logs, step: wrong}, self.base)


class ReleaseRequirements(unittest.TestCase):
    def test_missing_settings_are_reported_together_without_values(self):
        with patch.dict(release.os.environ, {"BLUEFIN_FORGE_CHECKOUT": "/private/checkout",
                                             "BLUEFIN_FORGE_RECEIPTS": " "}, clear=True):
            with self.assertRaises(ValueError) as caught:
                release.require_release_environment()
        reason = str(caught.exception)
        self.assertIn("BLUEFIN_FORGE_RECEIPTS", reason)
        self.assertIn("BLUEFIN_APPLE_FORGE_PUBLIC_KEY", reason)
        self.assertIn("BLUEFIN_LATENCY_FORGE_WORKFLOW_SHA256", reason)
        self.assertNotIn("BLUEFIN_FORGE_CHECKOUT", reason)
        self.assertNotIn("/private/checkout", reason)

    def test_each_source_workflow_requires_one_authorization_measurement(self):
        row = "n=100000 p50=20ns p95=25ns p99=999999ns\n"
        for name in ("bluefin-connect", "bluefin-apple-connect"):
            release.check_authorization(name, {"authorization": row})
            for invalid in ("", row * 2, row.replace("100000", "99999"), row.replace("ns", "ms"),
                            row.replace("20ns", "26ns"), row.replace("999999", "24"),
                            row.replace("999999", "1000000"), row.replace("999999", "NaN"),
                            row.split(" p99")[0], row.rstrip(), row + "partial"):
                with self.subTest(name=name, invalid=invalid), self.assertRaisesRegex(ValueError, "authorization"):
                    release.check_authorization(name, {"authorization": invalid, "other": row})
            with self.assertRaisesRegex(ValueError, "authorization"):
                release.check_authorization(name, {"other": row})

    def test_exact_measurement_is_required(self):
        text = "test " + release.ROOM + " ... "
        for cadence, arrival, batch in [(50, 137, 1), (25, 137, 1), (0, 137, 1), (0, 17, 1), (0, 17, 2)]:
            for stage in ("round_trip", "wake", "outbound", "reply", "return"):
                text += (f"game loopback cadence={cadence}ms (0=event-driven) arrival_base={arrival}ms "
                         f"batch={batch} samples=64 stage={stage} "
                         "p50=1.000ms p95=2.000ms p99=3.000ms max=4.000ms\n")
        text += "ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 241 filtered out;\n"
        release.check_latency({"room":text})
        for invalid in ["", text + text, text.replace("64", "63", 1), text.replace("17ms", "137ms"),
                        text.replace("1 passed", "0 passed"), text.replace(release.ROOM, "different"),
                        text.replace("2.000ms", "0.999ms"), text.replace("3.000ms", "1.999ms"),
                        text.replace("4.000ms", "2.999ms"), text.replace("batch=2", "batch=1"),
                        text.replace("stage=reply", "stage=wake", 1), text.replace("stage=wake", "stage=other"),
                        text.replace("batch=2", "batch=3"), text.replace("batch=1 ", ""),
                        text.replace("max=4.000", "max=inf"), text.replace("p99=3.000ms ", ""),
                        text + "game loopback cadence=bad", text + "test result: FAILED",
                        "".join(line for line in text.splitlines(True) if "batch=2" not in line)]:
            with self.assertRaises(ValueError):
                release.check_latency({"room":invalid})


class PlayerRelease(unittest.TestCase):
    base, commit, tree = "a" * 40, "b" * 40, "c" * 40
    css = "apps/bluefin-gpui/assets/media-dock.css"
    edit = ":100644 100644 " + "d" * 40 + " " + "e" * 40 + " M"
    remove = ":100644 000000 " + "d" * 40 + " " + "0" * 40 + " D"

    def setUp(self):
        import player
        self.player = player
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.site = self.root / "site"
        self.live = self.root / "live"
        self.source = self.root / "source"
        self.source.mkdir()
        self.args = self.source, self.base, self.commit, self.live, self.site, 176
        for site, build in ((self.live, "1"*24), (self.site, "2"*24)):
            assets = site / "assets" / build
            assets.mkdir(parents=True)
            (assets / "bluefin.wasm.bin").write_text(build)
            (assets / "vault.js").write_text("unchanged")
            (site / "_headers").write_text("immutable")
            (site / "manifest.webmanifest").write_text(json.dumps({"bluefin": {"id": build}}))
        self.folder = self.root / self.commit
        self.folder.mkdir()
        self.tests = {}
        for i, suite in enumerate(sorted(player.TESTS)):
            name = f"qa-player-{self.commit[:10]}-{suite}-1"
            (self.folder / (name + ".prov")).write_text("fixture")
            self.tests[suite] = dict(name=name, workflow_sha256="d"*64, statement_sha256=f"{i:064x}")

    def delta(self, *rows, status="", parent=None):
        changes = "".join(header + "\0" + name + "\0" for header, name in rows)
        with patch.object(self.player, "git", side_effect=[
                self.commit, status, self.commit + " " + (parent or self.base), changes]):
            return self.player.changes(*self.args[:3])

    def test_exact_production_parent_and_allowlist(self):
        self.assertEqual(self.delta((self.edit, self.css)), [self.css])
        self.assertIn(self.player.REMOVED, self.delta((self.remove, self.player.REMOVED)))
        for path in ("apps/bluefin-gpui/site/vault.js", "Cargo.lock", "gates/connect/player.py",
                     "crates/mesh-connect/src/device_link.rs", "apps/bluefin-gpui/src/settings.rs",
                     "apps/bluefin-universal/src/web_device_links.rs", ".github/workflows/release.yml"):
            with self.subTest(path=path), self.assertRaises(ValueError):
                self.delta((self.edit, self.css), (self.edit, path))
        for invalid in (self.remove, self.edit.replace("100644", "120000"),
                        self.edit.replace(" M", " A"), self.edit.replace(" M", " R")):
            with self.assertRaises(ValueError):
                self.delta((invalid, self.css))
        for kwargs in ({"status": "?? file"}, {"parent": self.tree},
                       {"parent": self.base + " " + self.tree}):
            with self.assertRaises(ValueError):
                self.delta((self.edit, self.css), **kwargs)
        with self.assertRaises(ValueError):
            self.delta((self.edit, "apps/bluefin-gpui/tests/player-layout.mjs"))
        with self.assertRaises(ValueError):
            self.delta()

    def test_site_rejects_non_player_files_and_policy_changes(self):
        with patch.object(self.player, "changes", return_value=[self.css]), \
             patch.object(self.player, "verify_archives"), patch.object(self.player, "git", return_value=self.tree):
            record, data = self.player.scope(*self.args)
            self.assertEqual(record["inventory_sha256"], self.player.hashlib.sha256(data).hexdigest())
            for name in ("_headers", f"assets/{record['build']}/vault.js", "new.js", "remote.html"):
                path = self.site / name
                old = path.read_bytes() if path.exists() else None
                path.write_text("unexpected")
                with self.subTest(path=name), self.assertRaises(ValueError):
                    self.player.scope(*self.args)
                if old is None:
                    path.unlink()
                else:
                    path.write_bytes(old)
            (self.site / "assets/third-version").mkdir()
            with self.assertRaises(ValueError):
                self.player.inventory(self.site)

    def test_archive_scope_checks_unrelated_sources_and_launchers(self):
        old = {"bluefin/"+self.css: 1}
        new = {"bluefin/"+self.css: 2}
        host = {"launcher": 1}
        for sources, launchers in ((new, {"launcher": 2}), ({**new, "vault.js": 3}, host), (old, host)):
            with patch.object(self.player, "archive_files", side_effect=[(old, host), (sources, launchers)]):
                with self.assertRaises(ValueError):
                    self.player.verify_archives(self.live, self.site, [self.css])

    def test_qa_requires_distinct_exact_verified_suites_and_both_manifests(self):
        import os
        statements = {r["name"]: r["statement_sha256"] for r in self.tests.values()}
        logs = {"revision": f"{self.commit}\n{self.tree}\n", "check": "live\nplayer\nok"}
        def check(tests):
            self.player.check_tests(tests, self.commit, self.tree, self.source, ["live", "player"])
        with patch.dict(os.environ, BLUEFIN_FORGE_RECEIPTS=str(self.root), BLUEFIN_FORGE_PUBLIC_KEY="7"*64), \
             patch.object(self.player.release, "trusted_forge", return_value="forge"), \
             patch.object(self.player.release, "verify", side_effect=lambda *args: statements[args[-1]]), \
             patch.object(self.player.release, "signed_logs", return_value=logs):
            check(self.tests)
            for name in self.tests:
                with self.assertRaises(ValueError):
                    check({k:v for k,v in self.tests.items() if k != name})
            for value in ("", "player\nlive", "live\nold"):
                with patch.dict(logs, check=value), self.assertRaises(ValueError):
                    check(self.tests)
            with patch.dict(logs, revision=self.commit+"\n"), self.assertRaises(ValueError):
                check(self.tests)
            with patch.dict(self.tests["scope"], statement_sha256="f"*64), self.assertRaises(ValueError):
                check(self.tests)

    def test_scope_review_requires_external_independent_pin(self):
        import os
        path = self.root / "review.json"
        path.write_bytes(b'{"schema":"fixture"}')
        pin = self.player.hashlib.sha256(path.read_bytes()).hexdigest()
        def read():
            return self.player.read_review(self.source, self.site, self.live)
        with patch.dict(os.environ, BLUEFIN_SCOPE_REVIEW=str(path), BLUEFIN_SCOPE_REVIEW_SHA256=pin):
            self.assertEqual(read(), {"schema": "fixture"})
            inside = self.source / "review.json"
            inside.write_bytes(path.read_bytes())
            with patch.dict(os.environ, BLUEFIN_SCOPE_REVIEW=str(inside)), self.assertRaises(ValueError):
                read()
            path.write_bytes(b'{}')
            with self.assertRaises(ValueError):
                read()

    def test_publication_always_has_all_native_inputs(self):
        import sys
        args = ["player.py", self.commit, str(self.source), str(self.live), str(self.site),
                "--installed", "176", "--verifier", "tool", "--publisher-pin", "pin",
                "--signature", "signature", "--state", "state"]
        with patch.object(self.player, "qualify", return_value=b"inventory"), \
             patch.dict(self.player.package, verify_signed=unittest.mock.Mock()):
            verify = self.player.package["verify_signed"]
            for record in (False, True):
                with patch.object(sys, "argv", args + (["--record"] if record else [])), patch.object(sys, "stdout"):
                    self.player.main()
                verify.assert_called_with(self.site, Path("tool"), 176, Path("pin"), Path("signature"),
                                          Path("state"), record=record, reviewed=b"inventory")
            for bad in (args[:-2], args + ["--signing-input", "out"]):
                with patch.object(sys, "argv", bad), patch.object(sys, "stderr"), self.assertRaises(SystemExit):
                    self.player.main()
            self.assertEqual(verify.call_count, 2)

    def test_blockers_and_publisher_controls_still_apply(self):
        import os
        data = b"reviewed"
        expected = dict(installed=176, build="d"*24, tree=self.tree, manifests=[])
        args = self.source, self.commit, self.live, self.site, 176, self.site
        with patch.dict(os.environ, BLUEFIN_PRODUCTION_BASE=self.base), \
             patch.object(self.player, "read_review", side_effect=lambda *_: dict(expected, tests=self.tests)), \
             patch.object(self.player, "scope", return_value=(expected, data)) as scope, \
             patch.object(self.player.release, "check", return_value=([], 1)) as guard, \
             patch.object(self.player, "check_tests") as qa, patch.object(self.player, "preflight") as build:
            with self.assertRaisesRegex(ValueError, "blocker"):
                self.player.qualify(*args)
            guard.return_value = (["a", "b", "c"], 0)
            self.assertEqual(self.player.qualify(*args), data)
            qa.assert_called_once()
            build.assert_called_once()
            scope.side_effect = [(expected, data), (expected, b"changed")]
            with self.assertRaisesRegex(ValueError, "changed"):
                self.player.qualify(*args)
        with self.assertRaises(ValueError):
            release.require_product("## Consolidation and release acceptance\n- [ ] open", 0, "web", "")
        with self.assertRaises(ValueError):
            release.require_product("## Consolidation and release acceptance\n- [x] done", 0, "player", "")
        files = [self.root / name for name in ("tool", "pin", "signature", "checkpoint")]
        for path in files:
            path.write_text("fixture")
        with patch.object(subprocess, "run") as runner, self.assertRaisesRegex(ValueError, "reviewed"):
            self.player.package["verify_signed"](self.site, files[0], 176, *files[1:], record=True, reviewed=data)
        runner.assert_not_called()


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
            release.signed_logs(self.receipt, "0" * 64)
        with self.assertRaisesRegex(ValueError, "Rust test exclusion"):
            release.summarize({"connect": "test unreviewed ... ignored, new fixture\n"
                               "test result: ok. 2 passed; 0 failed; 1 ignored;\n"})

    def test_source_evidence_cannot_clear_unfinished_qualification(self):
        section = "## Consolidation and release acceptance\n"
        complete = section + "- [x] Acceptance run\n"
        release.require_qualification(complete, 0)
        for document, blockers in [
            ("", 0), (section, 0), (complete + section, 0), (complete, 1),
            (complete + "\n## Integration\n- [ ] Recovery\n", 0),
            (complete + "- [ ] Physical custody\n", 0), (complete + "- Unknown\n", 0)
        ]:
            with self.subTest(document=document, blockers=blockers), self.assertRaises(ValueError):
                release.require_qualification(document, blockers)

    def test_delivery_products_keep_shared_checks_and_scope_hardware(self):
        complete = "## Consolidation and release acceptance\n- [x] Common\n"
        physical = "- [ ] StrongBox\n- [ ] BiometricPrompt\n"
        for product in ("web", "apple"):
            release.require_product(complete, 0, product, physical)
        for product in ("web", "apple", "full"):
            for document, blockers in [(complete + "## Other\n- [ ] Shared\n", 0),
                                       (complete.replace("[x]", "[ ]"), 0), (complete, 1)]:
                with self.assertRaises(ValueError):
                    release.require_product(document, blockers, product, physical)
        for hardware in ("", physical, "- [x] Partial", physical.replace("[ ]", "[x]", 1)):
            with self.assertRaises(ValueError):
                release.require_product(complete, 0, "full", hardware)
        release.require_product(complete, 0, "full", physical.replace("[ ]", "[x]"))
        with self.assertRaises(ValueError):
            release.require_product(complete, 0, "other", physical)

    def test_qualification_cannot_relabel_sensitive_or_mixed_changes(self):
        import qualify
        layout = "apps/bluefin-gpui/src/player_layout.rs"
        browser = "crates/mesh-connect/src/membership_consent.rs"
        self.assertEqual(qualify.eligible("application", [layout]), qualify.COMMON)
        self.assertIn("migration", qualify.eligible("browser-approval", [browser]))
        for category, paths in [
            ("application", []), ("application", [layout,browser]), ("application",[browser]),
            ("application",["gates/connect/release.py"]), ("unknown",[layout]),
            ("browser-approval",[browser,"crates/mesh-connect/src/account/authority.rs"]),
            ("application",["apps/bluefin-gpui/src/../src/player_layout.rs"]),
        ]:
            with self.assertRaises(ValueError):
                qualify.eligible(category, paths)
        digests = ["a"*64, "b"*64, "c"*64]
        record = dict(schema="bluefin-qualification/v1", category="application", base="a"*40,
                      commit=self.commit, files=[layout], evidence=dict.fromkeys(qualify.COMMON,"e"*64),
                      statements=digests, artifact_sha256=qualify.sha(self.receipt))
        def confirm(**change):
            return qualify.confirm({**record, **change},self.commit,self.receipt,digests,[layout])
        self.assertEqual(confirm(), qualify.COMMON)
        for patch in [dict(files=[]),dict(statements=digests[:2]),dict(evidence={}),
                      dict(artifact_sha256="0"*64),dict(commit="0"*40),dict(category="browser-approval")]:
            with self.assertRaises(ValueError):
                confirm(**patch)

    def test_missing_evidence(self):
        with self.assertRaises(subprocess.CalledProcessError):
            self.check(receipt=self.receipt.with_name("absent.prov"))


if __name__ == "__main__":
    unittest.main()
