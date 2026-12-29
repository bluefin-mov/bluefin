"""Exercise storage and admission with synthetic readings and tiny foreground jobs."""
from contextlib import redirect_stderr
import importlib.util
import io
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / 'remote-build.py'
spec = importlib.util.spec_from_file_location('guard', SCRIPT)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


class RemoteBuildTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.base = Path(folder.name).resolve()
        self.root = self.base / 'build space'
        self.root.mkdir(mode=0o700)
        self.outside = self.base / 'preserve'
        self.outside.mkdir()
        (self.outside / 'file').write_text('original')
        log = redirect_stderr(io.StringIO())
        log.__enter__()
        self.addCleanup(log.__exit__, None, None, None)

    def tearDown(self):
        self.assertEqual((self.outside / 'file').read_text(), 'original')

    def test_opt_in_and_untrusted_roots(self):
        link = self.base / 'redirect'
        link.symlink_to(self.root)
        (self.root / 'nested').mkdir(mode=0o700)
        for value in ['', '.', '/', str(guard.REPO), str(guard.REPO / 'tools'), str(Path.home()),
                      str(self.root / '..'), str(self.base / 'missing'), str(link), str(link / 'nested')]:
            with self.subTest(value=value), self.assertRaises((guard.Refused, OSError)):
                with guard.storage(value):
                    self.fail('unsafe storage accepted')
        self.assertFalse((self.base / 'missing').exists())
        self.root.chmod(0o755)
        with self.assertRaises(guard.Refused), guard.storage(str(self.root)):
            pass
        self.root.chmod(0o777)
        with self.assertRaises(guard.Refused), guard.storage(str(self.root / 'nested')):
            pass
        self.root.chmod(0o700)
        (self.root / '.git').touch()
        with self.assertRaises(guard.Refused), guard.storage(str(self.root / 'nested')):
            pass

    def test_lock_is_exclusive_and_leaves_no_files(self):
        with guard.storage(str(self.root)):
            with self.assertRaisesRegex(guard.Refused, 'Another build'), guard.storage(str(self.root)):
                pass
        with guard.storage(str(self.root)):
            self.assertEqual(list(self.root.iterdir()), [])

    def test_existing_work_and_names(self):
        (self.root / 'existing').mkdir()
        (self.root / 'existing' / 'scratch').write_text('keep')
        (self.root / 'link').symlink_to(self.outside)
        with guard.storage(str(self.root)) as fd:
            for name in ['.', '..', '../escape', '/absolute', 'new/file', 'existing', 'link', 'bad\n']:
                with self.subTest(name=name), self.assertRaises(guard.Refused):
                    with guard.workspace(fd, self.root, name):
                        self.fail('unsafe name accepted')
        self.assertEqual((self.root / 'existing' / 'scratch').read_text(), 'keep')

    def test_clean_only_our_scratch_even_on_failure(self):
        with guard.storage(str(self.root)) as fd:
            with self.assertRaisesRegex(RuntimeError, 'failure'), guard.workspace(fd, self.root, 'one') as env:
                target = Path(env['CARGO_TARGET_DIR'])
                (target / 'link').symlink_to(self.outside)
                os.link(self.outside / 'file', target / 'file')
                (target / 'build').mkdir()
                (target / 'build' / 'object').touch()
                (Path(env['BLUEFIN_APP_OUT']) / 'candidate').touch()
                raise RuntimeError('failure')
        self.assertFalse((self.root / 'one' / 'scratch').exists())
        self.assertTrue((self.root / 'one' / 'apps' / 'candidate').exists())

    def test_replaced_scratch_is_never_followed(self):
        scratch = self.root / 'two' / 'scratch'
        with guard.storage(str(self.root)) as fd:
            with self.assertRaisesRegex(guard.Refused, 'Scratch changed'), guard.workspace(fd, self.root, 'two'):
                scratch.rename(scratch.with_name('moved'))
                scratch.symlink_to(self.outside)
        self.assertTrue(scratch.is_symlink())

    def test_cleanup_refuses_another_mount(self):
        with guard.storage(str(self.root)) as fd:
            with patch.object(guard, 'mount', side_effect=[1, 1, 2]):
                with self.assertRaisesRegex(guard.Refused, 'mounted'), guard.workspace(fd, self.root, 'three'):
                    pass

    def test_space_uses_available_blocks_and_rejects_scarcity(self):
        fs = SimpleNamespace(f_blocks=100, f_bfree=99, f_bavail=48, f_frsize=guard.GIB,
                             f_files=200000, f_favail=100000)
        with patch.object(os, 'fstatvfs', return_value=fs), patch.object(guard, 'pressure'):
            self.assertEqual(guard.admit(9, 32 * guard.GIB, 16 * guard.GIB), 16 * guard.GIB)
            for fs.f_bavail, fs.f_favail in [(47, 100000), (60, 99999), (0, 200000), (-1, 200000)]:
                with self.assertRaises(guard.Refused):
                    guard.admit(9, 32 * guard.GIB, 16 * guard.GIB)

    def test_no_launch_after_space_loss_and_check_at_fast_exit(self):
        with patch.object(subprocess, 'Popen') as launch:
            with patch.object(guard, 'space', return_value=9), self.assertRaises(guard.Refused):
                guard.execute(['test'], {}, 9, 10)
            launch.assert_not_called()
            launch.return_value.wait.return_value = 0
            launch.return_value.returncode = 0
            with patch.object(guard, 'space', side_effect=[20, 9]), self.assertRaises(guard.Refused):
                guard.execute(['test'], {}, 9, 10)

    def test_linux_admission(self):
        def sample(cpu=0, io=0, memory=0, available=4 * 1024 ** 2):
            return [f'some avg10={v} avg60=0\n' for v in (cpu, io, memory)] + [f'MemAvailable: {available} kB\n']

        with patch.object(sys, 'platform', 'linux'), patch.object(os, 'cpu_count', return_value=4), \
                patch.object(os, 'getloadavg', return_value=(1, 1, 1)):
            with patch.object(Path, 'read_text', side_effect=sample()):
                guard.pressure()
            for readings in [sample(cpu=50), sample(io=15), sample(memory=5), sample(available=1),
                             ['invalid'], sample()[:-1] + ['invalid']]:
                with patch.object(Path, 'read_text', side_effect=readings), self.assertRaises(guard.Refused):
                    guard.pressure()

    def test_apple_load_without_procfs(self):
        with patch.object(sys, 'platform', 'darwin'), patch.object(os, 'cpu_count', return_value=4):
            with patch.object(os, 'getloadavg', return_value=(2, 1, 1)):
                guard.pressure()
            for load in (4, float('nan')):
                with patch.object(os, 'getloadavg', return_value=(load, 1, 1)), self.assertRaises(guard.Refused):
                    guard.pressure()

    def test_budget_exhaustion_or_lost_measurement_stops_only_owned_group(self):
        with patch.object(subprocess, 'Popen') as launch, patch.object(os, 'killpg') as kill, \
                patch.object(guard.time, 'sleep'):
            child = launch.return_value
            child.pid, child.returncode = 123, None
            for reading in (9, OSError()):
                child.wait.side_effect = [subprocess.TimeoutExpired('test', 2), 0]
                with patch.object(guard, 'space', side_effect=[20, reading]), self.assertRaises((guard.Refused, OSError)):
                    guard.execute(['test'], {}, 9, 10)
                launch.assert_called_with(['test'], env={}, start_new_session=True)
                self.assertEqual([c.args for c in kill.call_args_list], [(123, signal.SIGTERM), (123, signal.SIGKILL)])
                kill.reset_mock()

    def test_live_cancellation_stops_the_foreground_job(self):
        def reading(fd):
            if (self.root / 'cancel' / 'core' / 'ready').exists():
                signal.raise_signal(signal.SIGTERM)
            return 100

        probe = """
import os, signal, time
from pathlib import Path
def stopped(signum, frame):
    Path(os.environ['BLUEFIN_CORE_OUT'], 'stopped').touch()
    raise SystemExit(0)
signal.signal(signal.SIGTERM, stopped)
Path(os.environ['BLUEFIN_CORE_OUT'], 'ready').touch()
time.sleep(10)
"""
        with guard.storage(str(self.root)) as fd, guard.workspace(fd, self.root, 'cancel') as env, \
                patch.object(guard, 'space', side_effect=reading), patch.object(guard, 'POLL_SECONDS', 0.1):
            status = guard.execute([sys.executable, '-B', '-c', probe], env, fd, 50)
            self.assertEqual(status, 128 + signal.SIGTERM)
        self.assertTrue((self.root / 'cancel' / 'core' / 'stopped').exists())
        self.assertFalse((self.root / 'cancel' / 'scratch').exists())

    def test_cli_refuses_without_writing(self):
        for args in [['check'], ['--root', str(self.root), '--reserve-gib', '0', 'check'],
                     ['--root', str(self.root), '--budget-gib', '99999999', 'run', 'dry', '--', 'unused']]:
            result = subprocess.run([sys.executable, '-B', SCRIPT, *args], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn(str(self.root).encode(), result.stderr)
            self.assertEqual(list(self.root.iterdir()), [])

    def test_real_child_gets_bounded_environment_and_returns_its_status(self):
        # Isolate nice/affinity changes in the wrapper process. Only the host
        # readings are synthetic, so this also works on a busy development host.
        harness = """
import importlib.util, sys
spec = importlib.util.spec_from_file_location('guard', sys.argv.pop(1))
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)
guard.pressure = lambda: None
guard.space = lambda fd: 100 * guard.GIB
sys.exit(guard.main())
"""
        probe = """
import os, sys
from pathlib import Path
e = os.environ
assert os.nice(0) >= 10
if sys.platform == 'linux':
    assert len(os.sched_getaffinity(0)) == 1
assert e['CARGO_BUILD_JOBS'] == e['BLUEFIN_XCODE_JOBS'] == e['RAYON_NUM_THREADS'] == '1'
assert e['CARGO_INCREMENTAL'] == '0' and 'CARGO_BUILD_BUILD_DIR' not in e
run = Path(e['BLUEFIN_CORE_OUT']).parent
for key in ['TMPDIR', 'CARGO_TARGET_DIR', 'BLUEFIN_XCODE_DERIVED', 'BLUEFIN_TEST_CACHE']:
    where = Path(e[key])
    assert where.is_dir() and where.parent == run / 'scratch'
    (where / 'disposable').touch()
(Path(e['BLUEFIN_CORE_OUT']) / 'library').touch()
(Path(e['BLUEFIN_APP_OUT']) / 'bundle').touch()
sys.exit(7)
"""
        result = subprocess.run([sys.executable, '-B', '-c', harness, SCRIPT, '--root', self.root,
                                 'run', 'job', '--', sys.executable, '-B', '-c', probe],
                                env=dict(os.environ, CARGO_BUILD_JOBS='42', CARGO_BUILD_BUILD_DIR='elsewhere'),
                                capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 7, result.stderr)
        self.assertTrue((self.root / 'job' / 'core' / 'library').exists())
        self.assertTrue((self.root / 'job' / 'apps' / 'bundle').exists())
        self.assertFalse((self.root / 'job' / 'scratch').exists())
