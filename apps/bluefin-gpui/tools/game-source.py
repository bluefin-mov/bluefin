"""Write a data-only personal game manifest beside a user's game files.

Run python3 tools/game-source.py /path/to/games. Serve the resulting folder
through your existing HTTPS file server with CORS for your Bluefin origin.
This utility does not upload files, start a server, or download games.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import unicodedata
from urllib.parse import quote

LIMITS = {'.ch8': 3584, '.nes': 2097168, '.gb': 8388608, '.gbc': 8388608, '.bluefin-level': 4096}

def build(folder, output=None):
    root = Path(folder).absolute()
    if root.is_symlink() or not root.is_dir():
        raise ValueError('Choose an existing game folder')
    destination = Path(output).absolute() if output else root / 'games.bluefin-games'
    if destination.parent != root:
        raise ValueError('Write the manifest directly in the selected game folder')
    games, seen, total, inspected = [], set(), 0, 0
    for current, dirs, files in os.walk(root, followlinks=False):
        path = Path(current)
        depth = len(path.relative_to(root).parts)
        dirs[:] = sorted(d for d in dirs if not (path / d).is_symlink() and not d.startswith('.')) if depth < 12 else []
        for name in sorted(files):
            inspected += 1
            if inspected > 200000:
                raise ValueError('Folder exceeds 200,000 files. Choose a smaller source')
            file = path / name
            suffix = file.suffix.lower()
            if suffix not in LIMITS or file.is_symlink() or not file.is_file():
                continue
            stat = file.stat()
            if not 2 <= stat.st_size <= LIMITS[suffix]:
                raise ValueError('A game exceeds the limit for its format')
            # Bounded reads also detect a file growing during generation.
            with file.open('rb') as stream:
                data = stream.read(LIMITS[suffix] + 1)
            if len(data) != stat.st_size or file.stat().st_mtime_ns != stat.st_mtime_ns:
                raise ValueError('A game changed during generation. Retry after it finishes saving')
            digest = hashlib.sha256(data).hexdigest()
            if (suffix, digest) in seen:
                continue
            seen.add((suffix, digest))
            total += len(data)
            if total > 64 * 1024 * 1024 or len(games) >= 128:
                raise ValueError('Source exceeds 128 games or 64 MiB. Choose a smaller folder')
            title = ''.join(c for c in file.stem if not unicodedata.category(c).startswith('C')).strip()[:72]
            if not title:
                raise ValueError('A game needs a readable filename')
            relative = file.relative_to(root)
            address = '/'.join(quote(part, safe='') for part in relative.parts)
            games.append({'title': title, 'url': address, 'sha256': digest})
    result = {'version': 1, 'games': games}
    encoded = json.dumps(result, ensure_ascii=False, indent=2) + '\n'
    if len(encoded.encode('utf8')) > 65536:
        raise ValueError('Source manifest exceeds 64 KiB. Choose a smaller folder')
    return destination, encoded

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path)
    parser.add_argument('--output', type=Path)
    parser.add_argument('--replace', action='store_true', help='Replace an existing manifest')
    args = parser.parse_args()
    try:
        path, encoded = build(args.folder, args.output)
        # Refuse existing paths unless replacement was explicitly requested.
        if path.is_symlink():
            raise ValueError('The manifest path must not be a symbolic link')
        with path.open('w' if args.replace else 'x', encoding='utf8') as out:
            out.write(encoded)
    except (OSError, ValueError) as error:
        parser.exit(1, str(error) + '\n')
    print('Game source created. Import its HTTPS address in Games → My games → Add game source.')

if __name__ == '__main__':
    main()
