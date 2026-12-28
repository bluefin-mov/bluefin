"""Validate the provenance checks used for vendored emulator notice generation."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


ROOT = Path(__file__).resolve().parents[1]
notices = load('game_runtime_notices', ROOT / 'scripts/game-runtime-notices.py')
reader = load('game_notice_reader', ROOT / 'apps/bluefin-gpui/site/rust-notices.py')


class VendoredNoticesTests(unittest.TestCase):
    def test_every_vendored_crate_has_the_pinned_upstream_license(self):
        for name in notices.JGENESIS_FOLDERS:
            with self.subTest(crate=name):
                parts = list(notices.vendored_notices(reader, name, '0.15.1', 'GPL-3.0-only', notices.JGENESIS + '/' + name))
                self.assertTrue(parts)
                self.assertIn(notices.JGENESIS_REV, parts[0][0])
                self.assertEqual(notices.sha(parts[0][1]), notices.JGENESIS_LICENSE)

    def test_unreviewed_origins_versions_and_license_declarations_fail(self):
        for name, version, license_id, pin in [
            ('smsgg-core', '0.15.2', 'GPL-3.0-only', notices.JGENESIS + '/smsgg-core'),
            ('smsgg-core', '0.15.1', 'MIT', notices.JGENESIS + '/smsgg-core'),
            ('smsgg-core', '0.15.1', 'GPL-3.0-only', 'vendor/smsgg-core'),
            ('other-core', '0.15.1', 'GPL-3.0-only', notices.JGENESIS + '/other-core'),
        ]:
            with self.subTest(origin=pin), self.assertRaises(ValueError):
                list(notices.vendored_notices(reader, name, version, license_id, pin))

    def test_modified_gpl_text_fails_before_it_can_be_published(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / notices.JGENESIS / 'LICENSE'
            path.parent.mkdir(parents=True)
            path.write_text('changed license')
            with patch.object(notices, 'ROOT', root), self.assertRaisesRegex(ValueError, 'GPL text changed'):
                list(notices.vendored_notices(reader, 'smsgg-core', '0.15.1', 'GPL-3.0-only', notices.JGENESIS + '/smsgg-core'))


if __name__ == '__main__':
    unittest.main()
