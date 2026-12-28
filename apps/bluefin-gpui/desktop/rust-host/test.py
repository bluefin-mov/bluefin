"""Check trusted local ZIPs. Native registration tests use disposable directories."""
import json
import os
from pathlib import Path
import platform
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile

import package

if not __debug__:
    raise RuntimeError('Run tests without Python optimization.')


def native(root):
    setup = root / 'bluefin-remote'
    host = root / 'bluefin-remote-host'
    home = root.parent / 'temporary home'
    config = home / 'settings'
    env = {'HOME': str(home), 'XDG_CONFIG_HOME': str(config)}
    linux = sys.platform == 'linux'

    def run(*args, ok=True, program=setup, settings=env):
        result = subprocess.run([program, *args], cwd=root.parent, env=settings, timeout=10,
                                capture_output=True, stdin=subprocess.DEVNULL)
        assert result.returncode == (0 if ok else 1), (args, result.stderr)
        return result.stdout

    assert b'register chrome' in run()
    run('register', 'other', ok=False)
    run('register', 'chrome', 'extra', ok=False)
    run('status', 'chrome', ok=False)
    if linux:
        run('register', 'chrome', ok=False, settings=dict(env, XDG_CONFIG_HOME='relative'))
    assert not home.exists()
    assert not run('chrome-extension://invalid/', program=host)
    if linux:
        assert not run(f'chrome-extension://{package.ID}/', program=host,
                       settings=dict(env, XDG_SESSION_TYPE='wayland'))
    for browser in ('chrome', 'chromium'):
        if linux:
            profile = config / ('google-chrome' if browser == 'chrome' else 'chromium')
        else:
            profile = home / 'Library/Application Support' / ('Google/Chrome' if browser == 'chrome' else 'Chromium')
        path = profile / 'NativeMessagingHosts/mov.bluefin.remote.json'
        assert package.ID.encode() in run('register', browser)
        expected = path.read_bytes()
        assert json.loads(expected) == {
            'name': 'mov.bluefin.remote', 'description': 'Bluefin Remote', 'type': 'stdio',
            'path': str(host), 'allowed_origins': [f'chrome-extension://{package.ID}/'],
        }
        assert stat.S_IMODE(path.stat().st_mode) == 0o600
        run('register', browser)
        assert package.sha(host.read_bytes()).encode() in run('status', browser)
        other = root.parent / 'other'
        shutil.copytree(root, other)
        for action in ('register', 'status', 'remove'):
            run(action, browser, ok=False, program=other / setup.name)
        shutil.rmtree(other)
        assert path.read_bytes() == expected
        path.write_bytes(b'{}')
        for action in ('register', 'status', 'remove'):
            run(action, browser, ok=False)
        assert path.read_bytes() == b'{}'
        path.unlink()
        unrelated = home / 'existing'
        unrelated.write_bytes(expected)
        path.symlink_to(unrelated)
        run('register', browser, ok=False)
        run('remove', browser, ok=False)
        assert path.is_symlink() and unrelated.read_bytes() == expected
        path.unlink()
        run('register', browser)
        run('remove', browser)
        run('remove', browser)
        assert not path.exists()
        for file in (host, root / 'extension/manifest.json', root / 'extension/host.js'):
            original = file.read_bytes()
            file.write_bytes(original + b' ')
            run('register', browser, ok=False)
            assert not path.exists()
            file.write_bytes(original)
        run('register', browser)
        host.rename(root / 'disabled')
        run('status', browser, ok=False)
        run('remove', browser)
        (root / 'disabled').rename(host)
        assert not path.exists()
    if linux:
        settings = {'HOME': str(home)}
        run('register', 'chrome', settings=settings)
        assert (home / '.config/google-chrome/NativeMessagingHosts/mov.bluefin.remote.json').is_file()
        run('remove', 'chrome', settings=settings)


def verify(path):
    stem = path.stem
    target = stem.removeprefix('Bluefin-Remote-')
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        assert z.testzip() is None and len(names) == len(set(names))
        assert all(n.startswith(stem + '/') and '..' not in n.split('/') for n in names)
        assert all(stat.S_ISREG(i.external_attr >> 16) for i in z.infolist())
        files = {n.removeprefix(stem + '/'): z.read(n) for n in names}
        for name, data in files.items():
            assert not package.PRIVATE.search(data.replace(b'\0', b'')), name
        if target == 'source':
            assert files == package.sources()
            print(path.name, 'source matches')
            return
        assert target in package.TARGETS
        expected = ''.join(f'{package.sha(data)}  {name}\n' for name, data in sorted(files.items())
                           if name != 'SHA256SUMS')
        assert files['SHA256SUMS'] == expected.encode()
        source = {n.removeprefix('source/'): data for n, data in files.items() if n.startswith('source/')}
        assert source == package.sources()
        assert files['LICENSE.txt'] == source['LICENSE']
        assert files['README.txt'] == (package.HERE / 'README.txt').read_bytes()
        assert files['notices/Rust-library-notices.html']
        for manifest in (package.HERE, package.HOST):
            metadata = json.loads(package.output('cargo', 'metadata', '--locked', '--format-version', '1',
                                                 '--manifest-path', manifest / 'Cargo.toml',
                                                 '--filter-platform', package.TARGETS[target]))
            for dep in metadata['packages']:
                if dep['id'] in metadata['workspace_members']:
                    continue
                prefix = f"notices/{dep['name']}-{dep['version']}/"
                assert any(n.startswith(prefix) for n in files), prefix
        suffix = '.exe' if 'windows' in target else ''
        programs = ['bluefin-remote' + suffix, 'bluefin-remote-host' + suffix]
        allowed = {*programs, *package.EXTENSION, 'BUILD.txt', 'README.txt', 'SHA256SUMS', 'LICENSE.txt'}
        assert all(name in allowed or name.startswith(('source/', 'notices/')) for name in files)
        for name in programs:
            package.check_binary(target, files[name])
            assert (z.getinfo(f'{stem}/{name}').external_attr >> 16) & 0o111 == 0o111
        for name in package.EXTENSION:
            assert files[name] == (package.HOST / name).read_bytes()
        assert package.sha(files[programs[1]]).encode() in files[programs[0]]
    local = ((sys.platform == 'linux' and target == 'linux-' + {'aarch64': 'arm64', 'x86_64': 'x64'}.get(platform.machine(), ''))
             or (sys.platform == 'darwin' and target == 'macos'))
    if local:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve() / 'Bluefin "test" – extracted'
            root.mkdir(mode=0o700)
            (root / 'extension').mkdir(mode=0o700)
            for name in [*programs, *package.EXTENSION]:
                (root / name).write_bytes(files[name])
                (root / name).chmod(0o700 if name in programs else 0o600)
            native(root)
    print(path.name, 'contents OK,', 'native registration OK' if local else 'static checks only')


if __name__ == '__main__':
    if len(sys.argv) < 2:
        sys.exit('Pass one or more trusted Bluefin Remote ZIPs.')
    package.check_extension()
    for filename in sys.argv[1:]:
        verify(Path(filename))
