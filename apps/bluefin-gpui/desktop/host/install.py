"""Register a user-built Bluefin Remote helper for the current user only."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent
NAME = 'mov.bluefin.remote'
EXTENSION = 'jdchbbamjeagdfobblpbcnpfapoicmbg'


def destination(browser):
    if sys.platform == 'linux':
        profile = {'chrome': 'google-chrome', 'chromium': 'chromium'}[browser]
        parent = Path(os.environ.get('XDG_CONFIG_HOME') or Path.home() / '.config') / profile
    elif sys.platform == 'darwin':
        profile = {'chrome': 'Google/Chrome', 'chromium': 'Chromium'}[browser]
        parent = Path.home() / 'Library' / 'Application Support' / profile
    elif sys.platform == 'win32':
        parent = Path(os.environ['LOCALAPPDATA']) / 'Bluefin' / browser
    else:
        raise SystemExit('Unsupported desktop platform')
    if not parent.is_absolute():
        raise SystemExit('Expected an absolute browser profile path')
    return parent / 'NativeMessagingHosts' / (NAME + '.json')


def registration(executable):
    manifest = json.loads((ROOT / 'extension/manifest.json').read_bytes())
    key = base64.b64decode(manifest['key'], validate=True)
    digest = hashlib.sha256(key).hexdigest()[:32]
    if ''.join(chr(97 + int(n, 16)) for n in digest) != EXTENSION:
        raise SystemExit('Extension ID mismatch')
    return {
        'name': NAME, 'description': 'Bluefin Remote', 'type': 'stdio',
        'path': str(executable), 'allowed_origins': ['chrome-extension://' + EXTENSION + '/']
    }


def windows_registration(browser, path, remove):
    import winreg
    profile = {'chrome': 'Google\\Chrome', 'chromium': 'Chromium'}[browser]
    key = f'Software\\{profile}\\NativeMessagingHosts\\{NAME}'
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as handle:
            if winreg.QueryValueEx(handle, '')[0] != str(path):
                raise SystemExit('A different helper is already registered')
    except FileNotFoundError:
        if remove:
            return
    if remove:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, key)
    else:
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, key) as handle:
            winreg.SetValueEx(handle, '', 0, winreg.REG_SZ, str(path))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('browser', choices=['chrome', 'chromium'])
    parser.add_argument('--remove', action='store_true')
    args = parser.parse_args()
    if hasattr(os, 'geteuid') and os.geteuid() == 0:
        raise SystemExit('Run as your regular desktop user')
    exe = 'bluefin-remote-host' + ('.exe' if sys.platform == 'win32' else '')
    binary = ROOT / 'target/release' / exe
    path = destination(args.browser)
    data = registration(binary)
    if path.is_symlink() or path.exists() and json.loads(path.read_bytes()) != data:
        raise SystemExit('A different registration exists. Remove it from its original folder first.')
    if args.remove:
        if sys.platform == 'win32':
            windows_registration(args.browser, path, True)
        path.unlink(missing_ok=True)
        print('Registration removed. Remove Bluefin Remote in your browser too.')
        return
    if not binary.is_file() or binary.is_symlink() or not os.access(binary, os.X_OK):
        raise SystemExit('Build the release helper in this directory first.')
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    fresh = not path.exists()
    if fresh:
        with path.open('x', encoding='utf8') as out:
            json.dump(data, out, indent=2)
    if sys.platform == 'win32':
        try:
            windows_registration(args.browser, path, False)
        except BaseException:
            if fresh:
                path.unlink()
            raise
    print('Registered for this user. Load the extension folder in your browser and reload Bluefin.')


if __name__ == '__main__':
    main()
