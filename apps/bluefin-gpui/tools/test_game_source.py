import hashlib
import json
from pathlib import Path
import runpy
import tempfile
import unittest
from urllib.parse import unquote

build = runpy.run_path(str(Path(__file__).with_name('game-source.py')))['build']

publish = runpy.run_path(str(Path(__file__).with_name('game-source.py')))['publish']

class SourceTests(unittest.TestCase):
    def test_shared_source_updates_preserve_modes_and_refuse_accidental_overwrite(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for ext in ('ch8', 'sc8', 'SCH8'):
                (root / ('example.' + ext)).write_bytes(bytes([0x12, 0]))
            path, data = build(root)
            self.assertEqual(len(json.loads(data)['games']), 2)
            publish(path, data)
            with self.assertRaises(FileExistsError): publish(path, 'different')
            self.assertEqual(path.read_text(), data)
            (root / 'added.sc8').write_bytes(bytes([0x12, 2]))
            _, updated = build(root)
            publish(path, updated, True)
            self.assertEqual(len(json.loads(path.read_text())['games']), 3)
            with self.assertRaises(ValueError): publish(root / 'example.sc8', 'bad', True)
            self.assertFalse(list(root.glob('*.tmp')))
    def test_sega_and_pc_engine_sources_deduplicate_aliases_and_bound_reads(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for ext in ('SMS', 'gg', 'sg', 'SG1000', 'pce'):
                (root / ('game.' + ext)).write_bytes(bytes([0, 1]))
            games = json.loads(build(root)[1])['games']
            self.assertEqual(len(games), 4)
            self.assertEqual({'.sg' if Path(g['url']).suffix.lower() == '.sg1000' else Path(g['url']).suffix.lower() for g in games}, {'.sms', '.gg', '.sg', '.pce'})
            for ext in ('sms', 'gg', 'sg', 'sg1000', 'pce'):
                file = root / ('oversized.' + ext)
                file.write_bytes(bytes(4194305))
                with self.assertRaises(ValueError): build(root)
                file.unlink()
    def test_relative_links_percent_encoding_checksums_and_exact_copies(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / 'a space').mkdir()
            data = bytes([0x12, 0])
            game = root / 'a space' / 'A #? % +é.ch8'
            game.write_bytes(data)
            (root / 'a space' / 'zz-copy.ch8').write_bytes(data)
            (root / 'ignored.exe').write_bytes(b'ignored')
            path, text = build(root)
            source = json.loads(text)
            self.assertEqual(path, root / 'games.bluefin-games')
            self.assertEqual(len(source['games']), 1)
            entry = source['games'][0]
            self.assertEqual(entry['sha256'], hashlib.sha256(data).hexdigest())
            self.assertEqual((root / unquote(entry['url'])).read_bytes(), data)
            self.assertIn('%23%3F',entry['url'])
            self.assertIn('a%20space/',entry['url'])
            self.assertNotIn('?', entry['url'])
            self.assertNotIn('#', entry['url'])
    def test_unsafe_paths_oversized_games_and_too_many_entries_are_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with self.assertRaises(ValueError): build(root, root.parent / 'out.bluefin-games')
            bad = root / 'oversize.ch8'
            bad.write_bytes(b'x' * 3585)
            with self.assertRaises(ValueError): build(root)
            bad.unlink()
            for n in range(129):
                (root / (str(n) + '.ch8')).write_bytes(n.to_bytes(2, 'big'))
            with self.assertRaises(ValueError): build(root)
    def test_symlinks_do_not_escape_the_selected_folder(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / 'real').mkdir()
            (root / 'real/game.ch8').write_bytes(b'\x12\x00')
            (root / 'linked').symlink_to(root / 'real', target_is_directory=True)
            (root / 'copy.ch8').symlink_to(root / 'real/game.ch8')
            self.assertEqual(len(json.loads(build(root)[1])['games']), 1)

if __name__ == '__main__': unittest.main()
