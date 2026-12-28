"""Build Bluefin Remote from the locked input host and setup projects."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

HERE = Path(__file__).resolve().parent
DESKTOP = HERE.parent
HOST = DESKTOP / 'host'
ROOT = DESKTOP.parents[2]
SOURCE = Path('apps/bluefin-gpui/desktop')
ID = 'jdchbbamjeagdfobblpbcnpfapoicmbg'
TARGETS = {
    'linux-x64': 'x86_64-unknown-linux-gnu',
    'linux-arm64': 'aarch64-unknown-linux-gnu',
    'windows-x64': 'x86_64-pc-windows-gnu',
    'windows-arm64': 'aarch64-pc-windows-gnullvm',
    'macos': 'aarch64-apple-darwin',
}
EXTENSION = ('extension/manifest.json', 'extension/host.js')
HOST_FILES = (*EXTENSION, 'src/main.rs', 'src/protocol.rs', 'src/platform.rs',
              'src/platform/linux.rs', 'src/platform/macos.rs', 'src/platform/windows.rs',
              'src/platform/unsupported.rs', 'Cargo.toml', 'Cargo.lock', 'install.py', 'README.md')
SETUP_FILES = ('setup.rs', 'Cargo.toml', 'Cargo.lock', 'package.py', 'zig-link.py',
               'test.py', 'README.md', 'README.txt')
PRIVATE = re.compile(rb'(?:/(?:home|Users|mnt|Volumes|var/folders|private/var)/|[a-zA-Z]:[\\/]Users[\\/])')


def sha(data):
    return hashlib.sha256(data).hexdigest()


def output(*command):
    return subprocess.check_output(command, text=True).strip()


def sources():
    # An allowlist excludes build products, editor files and local configuration.
    paths = [Path('LICENSE'), SOURCE / 'distribution/notices.py']
    paths.extend(SOURCE / 'host' / name for name in HOST_FILES)
    paths.extend(SOURCE / 'rust-host' / name for name in SETUP_FILES)
    return {p.as_posix(): (ROOT / p).read_bytes() for p in paths}


def check_extension():
    manifest = json.loads((HOST / EXTENSION[0]).read_bytes())
    key = base64.b64decode(manifest['key'], validate=True)
    identity = ''.join(chr(97 + int(n, 16)) for n in sha(key)[:32])
    if (identity != ID or manifest.get('permissions') != ['nativeMessaging']
            or manifest.get('externally_connectable') != {'matches': ['https://bluefin.mov/*']}
            or manifest.get('background') != {'service_worker': 'host.js'}
            or set(manifest) != {'manifest_version', 'name', 'description', 'version', 'key',
                                 'permissions', 'externally_connectable', 'background'}
            or manifest['manifest_version'] != 3
            or ID not in (HOST / 'src/main.rs').read_text()
            or ID not in (HERE / 'setup.rs').read_text()):
        raise ValueError('Unexpected extension identity, permissions or host binding')


def check_binary(target, data):
    arm = target.endswith('arm64')
    if target.startswith('linux'):
        valid = (data[:6] == b'\x7fELF\x02\x01' and
                 struct.unpack_from('<H', data, 18)[0] == (183 if arm else 62))
    elif target.startswith('windows'):
        offset, = struct.unpack_from('<I', data, 60)
        valid = (data[:2] == b'MZ' and data[offset:offset+4] == b'PE\0\0' and
                 struct.unpack_from('<H', data, offset+4)[0] == (0xaa64 if arm else 0x8664))
    else:
        valid = (data[:8] == bytes.fromhex('cafebabe00000002') and
                 {struct.unpack_from('>I', data, i)[0] for i in (8, 28)} == {0x1000007, 0x100000c})
    if not valid:
        raise ValueError(f'Wrong executable for {target}')


def write_zip(out, stem, files, executables=()):
    out.mkdir(parents=True, exist_ok=True)
    target = out / (stem + '.zip')
    # A ZIP extractor should preserve both the modes and a private package root.
    with tempfile.TemporaryDirectory(dir=out) as temp:
        archive = Path(temp) / target.name
        with zipfile.ZipFile(archive, 'w') as z:
            for name, data in sorted(files.items()):
                if PRIVATE.search(data) or PRIVATE.search(data.replace(b'\0', b'')):
                    raise ValueError(f'Remove private paths from {name}')
                mode = 0o755 if name in executables or name.endswith('/zig-link.py') else 0o644
                info = zipfile.ZipInfo(f'{stem}/{name}')
                info.create_system = 3
                info.external_attr = (0o100000 | mode) << 16
                z.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
        archive.replace(target)
    print(sha(target.read_bytes()), target.name)
    return target


def build(project, name, triple, env):
    subprocess.run(['cargo', 'build', '--locked', '--release', '--target', triple,
                    '--manifest-path', project / 'Cargo.toml'], check=True, env=env)
    return Path(env['CARGO_TARGET_DIR']) / triple / 'release' / name


def mac_binary(project, name, env, work):
    halves = [build(project, name, f'{cpu}-apple-darwin', env) for cpu in ('x86_64', 'aarch64')]
    binary = work / name
    subprocess.run(['lipo', '-create', *halves, '-output', binary], check=True)
    subprocess.run(['codesign', '--force', '--sign', '-', '--timestamp=none', binary], check=True)
    subprocess.run(['codesign', '--verify', '--strict', binary], check=True)
    return binary


def notices(triple, path, zig_root=None):
    # Reuse the desktop collector, including the actual Rust library notices.
    script = DESKTOP / 'distribution/notices.py'
    cmd = [sys.executable, script, triple, path]
    if zig_root:
        cmd.extend(['--zig-root', zig_root])
    subprocess.run(cmd, check=True)
    runpy.run_path(str(script))['collect']('rust-host', triple, path)


def environment(work, target, zig_root):
    triple = TARGETS[target]
    sysroot = Path(output('rustc', '--print', 'sysroot'))
    cargo = Path(os.environ.get('CARGO_HOME', Path.home() / '.cargo')).resolve()
    build_dir = Path(os.environ.get('CARGO_TARGET_DIR', work / 'target')).resolve()
    flags = [f'--remap-path-prefix={p}={label}' for p, label in
             ((DESKTOP, '/desktop'), (cargo, '/cargo'), (sysroot, '/rust'), (build_dir, '/build'))]
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS='\x1f'.join(flags),
               CARGO_TARGET_DIR=str(build_dir), CARGO_PROFILE_RELEASE_STRIP='symbols')
    if zig_root:
        if target == 'macos' or sys.platform != 'linux':
            raise ValueError('The optional Zig linker is for GNU targets from Linux.')
        cpu = triple.split('-')[0]
        suffix = 'windows-gnu' if 'windows' in triple else 'linux-gnu.2.17'
        env.update(BLUEFIN_ZIG_TARGET=f'{cpu}-{suffix}', BLUEFIN_ZIG_ROOT=str(zig_root),
                   PATH=str(work) + os.pathsep + env['PATH'])
        if 'windows' in triple:
            dlltool = shutil.which('llvm-dlltool')
            if not dlltool:
                raise ValueError('Install llvm-dlltool on the build machine.')
            (work / f'{cpu}-w64-mingw32-dlltool').symlink_to(dlltool)
        env['CARGO_TARGET_' + triple.upper().replace('-', '_') + '_LINKER'] = str(HERE / 'zig-link.py')
    return env


def package(out, target, setup, host, notice_dir, build_info):
    check_extension()
    files = {p.name: p.read_bytes() for p in (host, setup)}
    for data in files.values():
        check_binary(target, data)
    files.update({name: (HOST / name).read_bytes() for name in EXTENSION})
    files.update({'source/' + name: data for name, data in sources().items()})
    files.update({'notices/' + p.relative_to(notice_dir).as_posix(): p.read_bytes()
                  for p in notice_dir.rglob('*') if p.is_file()})
    files['LICENSE.txt'] = (ROOT / 'LICENSE').read_bytes()
    files['README.txt'] = (HERE / 'README.txt').read_bytes()
    files['BUILD.txt'] = (f'Bluefin Remote for {target}\n{build_info}\n'
                          f'Extension ID {ID}\n'
                          'Build instructions in source/apps/bluefin-gpui/desktop/rust-host/README.md\n'
                          'Both Bluefin programs and the extension are covered by LICENSE.txt.\n'
                          'Third-party notices are included in notices/.\n').encode()
    files['SHA256SUMS'] = ''.join(f'{sha(data)}  {name}\n' for name, data in sorted(files.items())).encode()
    return write_zip(out, 'Bluefin-Remote-' + target, files, (host.name, setup.name))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('target', choices=[*TARGETS, 'source'])
    parser.add_argument('out', type=Path)
    parser.add_argument('--zig-root', type=Path, help='Zig 0.14.1 distribution for cross-linking on Linux')
    args = parser.parse_args()
    check_extension()
    if args.target == 'source':
        write_zip(args.out, 'Bluefin-Remote-source', sources())
        return
    triple = TARGETS[args.target]
    suffix = '.exe' if 'windows' in triple else ''
    zig = args.zig_root.resolve() if args.zig_root else None
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        env = environment(work, args.target, zig)

        def compile_binary(project, name):
            if args.target == 'macos':
                return mac_binary(project, name, env, work)
            return build(project, name + suffix, triple, env)

        host = compile_binary(HOST, 'bluefin-remote-host')
        env['BLUEFIN_HOST_SHA256'] = sha(host.read_bytes())
        setup = compile_binary(HERE, 'bluefin-remote')
        notices(triple, work / 'notices', zig)
        info = output('rustc', '--version') + '\n' + triple
        if args.target == 'macos':
            info += ' and x86_64-apple-darwin, ad hoc signed'
        if zig:
            info += '\nZig ' + output(zig / 'zig', 'version') + ' ' + env['BLUEFIN_ZIG_TARGET']
        package(args.out, args.target, setup, host, work / 'notices', info)


if __name__ == '__main__':
    main()
