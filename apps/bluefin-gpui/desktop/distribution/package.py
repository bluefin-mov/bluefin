"""Build a self-contained Bluefin desktop preview from pinned runtime archives."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import stat
import struct
import subprocess
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
DESKTOP = HERE.parent
ICONS = DESKTOP.parents[1] / 'bluefin-apple/Mac/Resources/Assets.xcassets/BluefinMacIcon.appiconset'
CHECKSUMS = json.loads((HERE / 'electron-sha256.json').read_text())
# Electron fuse wire v1. Require the exact initial flags from our pinned builds.
WIRE = b'dL7pKGdnNz796PbbjQWNKmHXBZaB9tsX\x01\x09'
ORIGINAL = WIRE + b'101100011'
# RunAsNode off, encrypted cookies on, NODE_OPTIONS and Node inspect off,
# unpacked app (no ASAR), default V8 snapshot, ordinary file: privileges, Wasm traps.
HARDENED = WIRE + b'010000001'


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def runtime(archive, target, root):
    if digest(archive) != CHECKSUMS[archive.name]:
        raise ValueError('Unexpected Electron SHA-256')
    system = target.split('-')[0]
    mac = system == 'darwin'
    suffix = '.exe' if system == 'win32' else ''
    bundle = root / 'Bluefin.app/Contents' if mac else root
    resources = bundle / ('Resources' if mac else 'resources')
    executable = 'electron' + suffix
    binary = ('Electron.app/Contents/Frameworks/Electron Framework.framework/'
              'Versions/A/Electron Framework' if mac else executable)
    patched = False
    with zipfile.ZipFile(archive) as upstream:
        for entry in upstream.infolist():
            name = entry.filename
            if entry.is_dir() or name.endswith('/default_app.asar'):
                continue
            if name in ('LICENSE', 'LICENSES.chromium.html', 'version'):
                dest = resources / 'notices/electron' / name
            elif mac:
                dest = bundle / Path(name).relative_to('Electron.app/Contents')
                if name.endswith('/MacOS/Electron'):
                    dest = dest.with_name('Bluefin')
            else:
                dest = root / ('Bluefin' + suffix if name == executable else name)
            dest.parent.mkdir(parents=True, exist_ok=True)
            data = upstream.read(entry)
            if stat.S_ISLNK(entry.external_attr >> 16):
                dest.symlink_to(data.decode())
                continue
            if name == binary:
                if data.count(ORIGINAL) != 1:
                    raise ValueError('Unknown Electron fuse layout')
                data = data.replace(ORIGINAL, HARDENED)
                patched = True
            dest.write_bytes(data)
            dest.chmod(0o755 if entry.external_attr >> 16 & 0o111 else 0o644)
    if not patched:
        raise ValueError('Electron binary missing')
    return resources


def checked(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f'Expected a regular file for {path.name}')
    data = path.read_bytes()
    if re.search(rb'/(?:home|Users|mnt|Volumes)/|[A-Za-z]:[\\/]Users[\\/]', data):
        raise ValueError(f'Unexpected local path in {path.name}')
    return data


def add_app(resources, target, helper, notices):
    app = resources / 'app'
    app.mkdir()
    source = DESKTOP / 'app'
    files = {'main.cjs', 'policy.cjs', 'preload.cjs', 'package.json'}
    for path in source.glob('*.cjs'):
        if not re.fullmatch(r'[a-z][a-z0-9-]*[.]cjs', path.name) or 'test' in path.stem:
            raise ValueError(f'Unexpected app module {path.name}')
        files.add(path.name)
    for name in sorted(files):
        (app / name).write_bytes(checked(source / name))
    system, arch = target.split('-')
    host = 'bluefin-remote-host' + ('.exe' if system == 'win32' else '')
    binaries = [host]
    if system == 'linux' and (helper / 'bluefin-remote-wayland').exists():
        binaries.append('bluefin-remote-wayland')
    for name in binaries:
        data = checked(helper / name)
        if system == 'linux':
            valid = data.startswith(b'\x7fELF\x02\x01') and data[18:20] == {
                'x64': b'\x3e\0', 'arm64': b'\xb7\0'}[arch]
        elif system == 'win32':
            offset = int.from_bytes(data[60:64], 'little')
            valid = data.startswith(b'MZ') and data[offset:offset+6] == b'PE\0\0' + {
                'x64': b'\x64\x86', 'arm64': b'\x64\xaa'}[arch]
        else:
            valid = data.startswith(b'\xca\xfe\xba\xbe\0\0\0\x02')
        if not valid:
            raise ValueError(f'Unexpected binary format for {target} {name}')
        (resources / name).write_bytes(data)
        (resources / name).chmod(0o755)
    (resources / 'LICENSE.txt').write_bytes((DESKTOP.parents[2] / 'LICENSE').read_bytes())
    if not (notices / 'Rust-library-notices.html').is_file():
        raise ValueError('Missing Rust notices')
    for path in sorted(notices.rglob('*')):
        if path.is_symlink():
            raise ValueError('Unexpected link in notices')
        if path.is_file():
            if not path.name.lower().startswith(('license', 'copyright', 'copying', 'notice', 'rust-library-notices.html')):
                raise ValueError(f'Unexpected notice {path.name}')
            dest = resources / 'notices/host' / path.relative_to(notices)
            dest.parent.mkdir(exist_ok=True, parents=True)
            dest.write_bytes(checked(path))
    shutil.copyfile(ICONS / 'Icon-256@2x.png', resources / 'bluefin.png')
    return json.loads((app / 'package.json').read_text())['version']


def apple_metadata(plist, name, identifier, version, main=False):
    info = plistlib.loads(plist.read_bytes())
    info.update(CFBundleName=name, CFBundleExecutable=name, CFBundleIdentifier=identifier,
                CFBundleShortVersionString=version, CFBundleVersion=version)
    if main:
        for field in list(info):
            if field.endswith('UsageDescription') or field == 'ElectronAsarIntegrity':
                del info[field]
        info.update(CFBundleDisplayName=name, CFBundleIconFile='Bluefin.icns',
                    LSApplicationCategoryType='public.app-category.entertainment',
                    NSScreenCaptureUsageDescription='Share the display you choose with a Bluefin viewer.')
    plist.write_bytes(plistlib.dumps(info))


def macos(root, version):
    bundle = root / 'Bluefin.app'
    contents = bundle / 'Contents'
    frameworks = contents / 'Frameworks'
    resources = contents / 'Resources'
    identifier = 'mov.bluefin.desktop'
    apple_metadata(contents / 'Info.plist', 'Bluefin', identifier, version, main=True)
    for helper in sorted(frameworks.glob('Electron Helper*.app')):
        old = helper.stem
        name = old.replace('Electron', 'Bluefin')
        helper = helper.rename(helper.with_name(name + '.app'))
        folder = helper / 'Contents'
        (folder / 'MacOS' / old).rename(folder / 'MacOS' / name)
        suffix = ''.join(c.lower() for c in name.removeprefix('Bluefin') if c.isalpha())
        apple_metadata(folder / 'Info.plist', name, f'{identifier}.{suffix}', version)

    def chunk(tag, data):
        return tag + struct.pack('>I', len(data) + 8) + data
    sizes = {b'icp4': 16, b'icp5': 32, b'icp6': 64, b'ic07': 128, b'ic08': 256,
             b'ic09': 512, b'ic10': 1024, b'ic11': 32, b'ic12': 64, b'ic13': 256, b'ic14': 512}
    icons = []
    for tag, size in sizes.items():
        scale = 2 if size in (64, 1024) else 1
        icons.append(chunk(tag, (ICONS / f'Icon-{size // scale}@{scale}x.png').read_bytes()))
    (resources / 'electron.icns').unlink()
    (resources / 'Bluefin.icns').write_bytes(chunk(b'icns', b''.join(icons)))


def sign_macos(bundle):
    # Ad hoc preview signing only. Do not access a private signing identity.
    subprocess.run(['codesign', '--force', '--deep', '--timestamp=none', '--sign', '-', bundle], check=True)
    subprocess.run(['codesign', '--verify', '--deep', '--strict', bundle], check=True)


def windows(root, version):
    subprocess.run(['node', HERE / 'windows.cjs', root / 'Bluefin.exe', ICONS, version], check=True)


def write_zip(root, output):
    with zipfile.ZipFile(output, 'w') as archive:
        for path in sorted(root.rglob('*')):
            link = path.is_symlink()
            if not link and not path.is_file():
                continue
            entry = zipfile.ZipInfo(path.relative_to(root.parent).as_posix())
            entry.create_system = 3
            mode = 0o100755 if path.lstat().st_mode & 0o111 else 0o100644
            entry.external_attr = (0o120777 if link else mode) << 16
            data = os.readlink(path).encode() if link else path.read_bytes()
            archive.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=6)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('electron', type=Path)
    parser.add_argument('bin_dir', type=Path)
    parser.add_argument('notices', type=Path)
    parser.add_argument('out', type=Path)
    parser.add_argument('--stage-only', action='store_true')
    args = parser.parse_args()
    if args.electron.name not in CHECKSUMS:
        parser.error('Provide a pinned Electron archive')
    target = args.electron.stem.split('-', 2)[2]
    args.out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.out) as work:
        root = Path(work) / 'Bluefin'
        resources = runtime(args.electron, target, root)
        shutil.copyfile(HERE / 'SOURCE.txt', root / 'SOURCE.txt')
        version = add_app(resources, target, args.bin_dir, args.notices)
        if target.startswith('darwin'):
            macos(root, version)
            sign_macos(root / 'Bluefin.app')
        elif target.startswith('win32'):
            windows(root, version)
        if args.stage_only:
            dest = args.out / target
            dest.mkdir()
            root.rename(dest / root.name)
            print(dest / root.name)
        else:
            name = f'Bluefin-{target}.zip'
            write_zip(root, Path(work) / name)
            output = args.out / name
            (Path(work) / name).replace(output)
            print(digest(output), output)


if __name__ == '__main__':
    main()
