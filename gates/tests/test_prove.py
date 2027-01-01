"""Exercise fail-closed orchestration independently of the installed solvers."""
import importlib.util
import json
import io
import runpy
import tarfile
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

DRIVER = Path(__file__).resolve().parents[1] / 'prove.py'
SPEC = importlib.util.spec_from_file_location('bluefin_prove', DRIVER)
prove = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(prove)

# Keep the simulated Connect producer independent of the coordinator.
CONNECT_MODELS = ('Connect', 'Membership', 'Receiver', 'Enrollment')


class PackagedProofInputs(unittest.TestCase):
    def test_screen_sources_are_shipped_byte_for_byte(self):
        # Catch drift between admission proofs and the release file list
        # before building the client or running the solvers.
        root = DRIVER.parents[1]
        suite = runpy.run_path(str(DRIVER.parent / 'screen' / 'verify.py'))
        pack = runpy.run_path(str(root / 'apps/bluefin-gpui/site/source.py'))
        included = set(pack['inputs']())
        for path, data in suite['read_inputs']().items():
            name = path.relative_to(root).as_posix()
            if name.startswith('gates/'):
                continue
            with self.subTest(source=name):
                self.assertTrue(name in included, f'Missing packaged source {name}')
                self.assertEqual(pack['contents'](name), data)


class ProofBatch(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name).resolve()
        self.root = self.work / 'repo'
        self.out = self.work / 'proofs'
        self.archive = self.work / 'source.tar.gz'
        self.archive.write_bytes(b'test bundle')
        for name in prove.CLIENTS + prove.SERVER:
            p = self.root / 'gates' / name / 'verify.py'
            p.parent.mkdir(parents=True)
            p.write_text(name)
        self.calls = []
        self.change = lambda report: None
        for stub in (patch.object(prove, 'ROOT', self.root), patch.object(prove.subprocess, 'run', self.simulate)):
            stub.start()
            self.addCleanup(stub.stop)

    def simulate(self, argv, *, cwd, check):
        self.assertTrue(check)
        self.assertEqual(cwd, self.root)
        driver = Path(argv[2])
        self.calls.append(driver.parent.name)
        sources = {str(driver.relative_to(cwd)): prove.digest(driver)}
        report = dict(sources=sources, proofs=[])
        backends = (('kani',) + ('tlc',) * len(CONNECT_MODELS)
                    if driver.parent.name == 'connect' else prove.BACKENDS[driver.parent.name])
        for kind in backends:
            contract = dict(inputs={'source.sha256': prove.sha(prove.fingerprint(sources).encode())},
                            obligation={'kind': kind})
            if driver.parent.name == 'connect' and kind == 'tlc':
                model = CONNECT_MODELS[len(report['proofs']) - 1]
                contract['inputs'].update({model + ext: 'fixture' for ext in ('.tla', '.cfg')})
            proof = dict(contract=contract, receipt={'contract_sha256': prove.fingerprint(contract)})
            report['proofs'].append(proof)
        if '--source-archive' in argv:
            report['source_archive_sha256'] = prove.digest(Path(argv[argv.index('--source-archive') + 1]))
        self.change(report)
        Path(argv[argv.index('--out') + 1]).write_text(json.dumps(report))

    def test_web_receipt_uses_one_archive_and_only_client_drivers(self):
        prove.run(self.out, self.archive)
        report = json.loads((self.out / 'proofs.json').read_text())
        self.assertEqual(self.calls, list(prove.CLIENTS))
        self.assertIn('connect', self.calls)
        self.assertIn('game-controllers', self.calls)
        self.assertEqual(report['source_archive_sha256'], prove.digest(self.archive))
        self.assertEqual(report['scope'], 'web')
        for gate in self.calls:
            self.assertEqual(report['gates'][gate]['receipt_sha256'],
                             prove.digest(self.out / (gate + '-proofs.json')))

    def test_each_connect_model_is_required_once(self):
        # A stale four-proof fixture must fail even if every child exits zero.
        self.assertEqual(prove.CONNECT_MODELS, CONNECT_MODELS)
        self.assertEqual(prove.BACKENDS['connect'], ('kani', 'tlc', 'tlc', 'tlc', 'tlc'))
        for i, model in enumerate(CONNECT_MODELS, 1):
            for fault in ('omit', 'replay', 'ambiguous'):
                with self.subTest(model=model, fault=fault):
                    self.out = self.work / f'{model}-{fault}'

                    def corrupt(report):
                        if self.calls[-1] != 'connect':
                            return
                        proofs = report['proofs']
                        if fault == 'omit':
                            proofs.pop(i)
                        elif fault == 'replay':
                            proofs[i] = proofs[i % len(CONNECT_MODELS) + 1]
                        else:
                            proof = proofs[i]
                            proof['contract']['inputs']['other.tla'] = 'fixture'
                            proof['receipt']['contract_sha256'] = prove.fingerprint(proof['contract'])

                    self.change = corrupt
                    error = 'Incomplete' if fault == 'omit' else f'ambiguous {model}'
                    with self.assertRaisesRegex(ValueError, error):
                        prove.run(self.out, self.archive)
                    self.assertFalse((self.out / 'proofs.json').exists())

    def test_checkout_requires_server_and_refuses_repeat(self):
        prove.run(self.out)
        self.assertEqual(self.calls, list(prove.CLIENTS + prove.SERVER))
        with self.assertRaisesRegex(ValueError, 'fresh receipt'):
            prove.run(self.out)

    def test_changed_after_success_is_rejected(self):
        for label, filename in [('input', self.root / 'gates/playback/verify.py'),
                                ('receipt', self.out / 'playback-proofs.json')]:
            with self.subTest(label=label):
                self.calls.clear()
                self.out = self.work / label
                def change(_):
                    if len(self.calls) == 2:
                        target = filename if label == 'input' else self.out / filename.name
                        target.write_bytes(b'replacement')
                self.change = change
                with self.assertRaisesRegex(ValueError, 'changed'):
                    prove.run(self.out)
                self.assertFalse((self.out / 'proofs.json').exists())

    def test_missing_empty_or_mismatched_evidence_blocks_success(self):
        corrupt = [
            lambda r: r.update(proofs=[]),
            lambda r: r['proofs'].pop(),
            lambda r: r['proofs'].__setitem__(1, r['proofs'][0]),
            lambda r: r.update(source_archive_sha256='unrelated'),
            lambda r: r['proofs'][0]['receipt'].update(contract_sha256='wrong'),
            lambda r: r['proofs'][0]['contract']['inputs'].update({'source.sha256': 'wrong'}),
            lambda r: r['sources'].update({'../outside': 'wrong'}),
            lambda r: self.archive.write_bytes(b'changed'),
        ]
        for index, change in enumerate(corrupt):
            with self.subTest(index=index):
                self.out = self.work / str(index)
                self.change = change
                with self.assertRaises(ValueError):
                    prove.run(self.out, self.archive)
                self.assertFalse((self.out / 'proofs.json').exists())

    def test_never_put_results_inside_checkout(self):
        with self.assertRaisesRegex(ValueError, 'outside'):
            prove.run(self.root / 'generated')
        self.assertEqual(self.calls, [])


class ConnectSource(unittest.TestCase):
    def test_connect_models_match_the_production_snapshot(self):
        suite = runpy.run_path(str(DRIVER.parent / "connect" / "verify.py"))
        models = {name for name in suite["snapshot"]() if name.endswith((".tla", ".cfg"))}
        expected = {f"gates/connect/{model}.{ext}" for model in prove.CONNECT_MODELS
                    for ext in ("tla", "cfg")}
        self.assertEqual(models, expected)

    def test_packaged_connect_source_must_match(self):
        suite = runpy.run_path(str(DRIVER.parent / "connect" / "verify.py"))
        name = "crates/mesh-connect/src/trust.rs"
        expected = {name: suite["snapshot"]()[name]}
        original = (prove.ROOT / name).read_bytes()
        edited = bytes([original[0] ^ 1]) + original[1:]
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "source.tar.gz"
            for files in [[original], [], [edited], [original, original]]:
                with tarfile.open(path, "w:gz") as bundle:
                    for data in files:
                        entry = tarfile.TarInfo("bluefin/" + name)
                        entry.size = len(data)
                        bundle.addfile(entry, io.BytesIO(data))
                if files == [original]:
                    suite["forge"].verify_archive(path, expected)
                else:
                    with self.assertRaises(ValueError):
                        suite["forge"].verify_archive(path, expected)
