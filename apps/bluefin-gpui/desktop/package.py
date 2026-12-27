"""Build the portable player from the same verified web assets as the website."""
import hashlib
from pathlib import Path
import re
import struct
import sys
import zipfile

root, launchers, output = map(Path, sys.argv[1:])
# Only inherit the global security policy. Each archive entry has its own
# unencoded body, MIME type and length, independent of CDN representations.
lines = (root/'_headers').read_text().splitlines()
if not lines or lines[0] != '/*':
    raise ValueError('Missing global player policy')
headers = ''
for line in lines[1:]:
    if not line.startswith('  '):
        break
    if line.strip().partition(':')[0].lower() not in ('cache-control', 'content-type', 'content-encoding', 'content-length'):
        headers += line.strip() + '\r\n'
types = {'.gz':'application/gzip','.svg':'image/svg+xml','.webp':'image/webp','.png':'image/png',
         '.css':'text/css','.html':'text/html; charset=utf-8','.js':'text/javascript',
         '.LICENSE':'text/plain','.txt':'text/plain','.json':'application/json','.webmanifest':'application/manifest+json',
         '.woff2':'font/woff2','.bin':'application/octet-stream','':'text/plain'}
player = bytearray()
for path in sorted(root.rglob('*')):
    if not path.is_file() or path.name in ('_headers', 'source.tar.gz', 'desktop.bin', 'update.bin'):
        continue
    key = ('/' + path.relative_to(root).as_posix()).encode()
    data = path.read_bytes()
    if path.name == 'index.html':
        data = data.replace(b'<head>', b'<head><meta name="bluefin-player" content="portable">')
        source = b'/assets/'+output.parent.name.encode()+b'/source.tar.gz'
        data = data.replace(source, b'https://bluefin.mov'+source)
    response = ('HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\n'
                f'Content-Length: {len(data)}\r\nContent-Type: {types[path.suffix]}\r\n'
                + headers + '\r\n').encode() + data
    player.extend(struct.pack('<HI', len(key), len(response)) + key + response)

with zipfile.ZipFile(output, 'w') as archive:
    def add(name, data, mode=0o644):
        info = zipfile.ZipInfo('Bluefin/' + name)
        info.create_system = 3
        info.external_attr = (0o100000 | mode) << 16
        archive.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    for name, magic in [('Bluefin.exe',b'MZ'), ('Bluefin-linux',b'\x7fELF'), ('Bluefin-macOS',b'\xca\xfe\xba\xbe')]:
        binary = (launchers/name).read_bytes()
        if not binary.startswith(magic):
            raise ValueError(f'Unexpected binary format for {name}')
        if re.search(rb'(?:/(?:home|Users|Volumes|mnt)/|[a-zA-Z]:[\\/]Users[\\/])', binary):
            raise ValueError(f'Remap local build paths in {name}')
        add(name, binary, 0o755)
    add('Bluefin.player', player)
    # Ship the reviewed source alongside the player, never auto-install a
    # privileged component or pick up anything from a local Cargo target.
    for leaf in ('README.md', 'Cargo.toml', 'Cargo.lock', 'install.py',
                 'extension/manifest.json', 'extension/host.js',
                 'src/main.rs', 'src/protocol.rs', 'src/platform.rs',
                 'src/platform/linux.rs', 'src/platform/windows.rs',
                 'src/platform/macos.rs', 'src/platform/unsupported.rs'):
        add('Remote/' + leaf, (Path('desktop/host') / leaf).read_bytes())
    add('LICENSE.txt', (root/'LICENSE').read_bytes())
    add('README.txt', Path('desktop/README.md').read_bytes())
    add('SOURCE.txt', ('https://bluefin.mov/assets/' + output.parent.name + '/source.tar.gz\n').encode())
print('Portable player SHA-256', hashlib.sha256(output.read_bytes()).hexdigest())
