"""Compile the real input capabilities against permitted and rejected Rust callers."""
import json
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / 'apps/bluefin-universal/src/remote/permissions.rs'
HEAD = """#![allow(dead_code, unused_imports)]
mod permissions;
use permissions::{Gesture, Permissions, Queued, Write};
"""


@unittest.skipUnless(shutil.which("rustc"), "requires the Rust toolchain")
class RemoteOwnership(unittest.TestCase):
    def check_caller(self, body, expected=None):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            shutil.copyfile(MODULE, root / 'permissions.rs')
            caller = root / 'test.rs'
            caller.write_text(HEAD + body)
            result = subprocess.run(
                ['rustc', '--edition=2024', '--crate-type=lib', '--emit=metadata',
                 '--error-format=json', str(caller), '--out-dir', directory],
                cwd=ROOT, capture_output=True, text=True, timeout=60)
            errors = [d['code']['code'] for d in map(json.loads, result.stderr.splitlines())
                      if d.get('level') == 'error' and d.get('code')]
            self.assertEqual(result.returncode, 0 if expected is None else 1, result.stderr)
            self.assertEqual(errors, [] if expected is None else [expected], result.stderr)

    def test_permitted_move_and_borrow(self):
        self.check_caller("""
fn allowed(session: &Permissions, queued: Queued, now: u64) -> Option<u64> {
    let token = session.write(queued, now)?;
    session.may_flush(&token, now).then_some(token.deadline())
}
""")

    def test_no_reuse_or_forgery(self):
        cases = [
            ("fn bad(p: &Permissions, q: Queued) { p.write(q, 0); p.write(q, 1); }", "E0382"),
            ("fn bad(q: Queued) { let _ = q.clone(); }", "E0599"),
            ("fn bad(w: Write) { let _ = w.clone(); }", "E0599"),
            ("fn bad(q: Queued) { let _ = Write(q); }", "E0423"),
            ("fn bad(w: Write) { drop(w); let _ = w.deadline(); }", "E0382"),
            ("fn bad(w: Write) { let g = w.gesture(); drop(w); let _ = &*g; }", "E0505"),
            ("fn bad(p: &Permissions, q: Queued) { p.may_flush(&q, 0); }", "E0308"),
        ]
        for body, expected in cases:
            with self.subTest(body=body):
                self.check_caller(body, expected)
