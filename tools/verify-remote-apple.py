#!/usr/bin/env python3
"""Bind the Remote webcredentials release to the two signed development apps."""
import argparse
from datetime import datetime
import importlib.util
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import tempfile
import urllib.request
import urllib.error

SPEC = importlib.util.spec_from_file_location(
    'native_passkeys', Path(__file__).with_name('prepare-native-passkeys.py'))
config = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(config)
require = config.require

TEAM = 'com.apple.developer.team-identifier'
DOMAINS = 'com.apple.developer.associated-domains'
GROUP = 'com.apple.developer.group-session'
SERVICE = 'webcredentials:bluefin.mov'
IOS = 'mov.bluefin.app'
MAC = 'mov.bluefin.app.mac'
NAME = 'apple-app-site-association'
URLS = ('https://bluefin.mov/.well-known/' + NAME,
        'https://app-site-association.cdn-apple.com/a/v1/bluefin.mov')


def app_id(entitlements):
    # Catalyst may contain both platform spellings.
    ids = [entitlements[key] for key in ('application-identifier', 'com.apple.application-identifier')
           if key in entitlements]
    require(ids and all(value == ids[0] for value in ids), 'Missing or inconsistent application ID')
    return ids[0]


def browser_configuration():
    domain = os.environ.get('BLUEFIN_REMOTE_BROWSER_DOMAIN', '')
    owner = os.environ.get('BLUEFIN_REMOTE_OWNER_KEY', '')
    config.canonical_rp(domain)
    require(re.fullmatch('[0-9a-f]{64}', owner) and owner != '0' * 64,
            'Set BLUEFIN_REMOTE_OWNER_KEY to the approved nonzero public owner key')
    return domain, owner


def identity(team, bundle, info, signed, profile, leaf, now, browser=None):
    require(re.fullmatch('[A-Z0-9]{10}', team) and bundle in (IOS, MAC), 'Unknown team or bundle')
    require(info.get('CFBundleIdentifier') == bundle, 'Unexpected bundle ID')
    if browser is None:
        require(info.get('BluefinPasskeyRelyingPartyID') == 'bluefin.mov', 'Incorrect RP in signed bundle')
    else:
        domain, owner = browser
        config.canonical_rp(domain)
        require(re.fullmatch('[0-9a-f]{64}', owner) and owner != '0' * 64,
                'Invalid approved browser owner key')
        require(info.get('BluefinRemoteBrowserDomain') == domain and
                info.get('BluefinRemoteOwnerKey') == owner, 'Browser identity differs from approved configuration')
        require(info.get('BluefinPasskeyRelyingPartyID') == '', 'Browser app must leave native RP empty')
    platform = 'iPhoneOS' if bundle == IOS else 'MacOSX'
    require(info.get('CFBundleSupportedPlatforms') == [platform], 'Incorrect target OS')
    require(profile.get('CreationDate') <= now < profile.get('ExpirationDate'), 'Inactive profile')
    require(profile.get('TeamIdentifier') == [team], 'Incorrect provisioning team')
    require(leaf and leaf in profile.get('DeveloperCertificates', []), 'Signing certificate is not provisioned')
    require(('iOS' if bundle == IOS else 'OSX') in profile['Platform'], 'Incorrect profile platform')
    grants = profile['Entitlements']
    require(grants.get(TEAM) == signed.get(TEAM) == team, 'Signing team mismatch')
    app = app_id(signed)
    require(app == app_id(grants) and re.fullmatch('[A-Z0-9]{10}', app[:10])
            and app[10:] == '.' + bundle and app[:10] in profile['ApplicationIdentifierPrefix'],
            'Incorrect or wildcard application identifier')
    if browser is not None:
        require(DOMAINS not in signed and GROUP not in signed,
                'Browser app must omit signed Associated Domains and Group Activities entitlements')
        if bundle == MAC:
            require(all(signed.get(key) is True for key in (
                'com.apple.security.app-sandbox', 'com.apple.security.network.client',
                'com.apple.security.network.server')), 'Browser Mac app needs sandbox and Connect networking')
        return app
    # Apple may allow any associated domain in the profile. The signed
    # entitlement must still be the single production webcredentials service.
    allowed = grants.get(DOMAINS)
    require(allowed == '*' or (isinstance(allowed, list) and
            (SERVICE in allowed or '*' in allowed)), 'Profile does not allow Associated Domains')
    require(signed.get(DOMAINS) == [SERVICE], 'Incorrect signed webcredentials domain')
    # Both Bluefin targets also include SharePlay. Check their declared
    # capabilities separately from the domain needed for the passkey.
    require(grants.get(GROUP) is True and signed.get(GROUP) is True,
            'Group Activities missing from this Bluefin target or its profile')
    return app


def command(*args):
    return subprocess.check_output(args, stderr=subprocess.DEVNULL, timeout=90)


def inspect(team, bundle, path, browser=None):
    require(re.fullmatch('[A-Z0-9]{10}', team), 'Set BLUEFIN_APPLE_TEAM_ID to the approved team')
    require(path.is_dir() and not path.is_symlink() and path.suffix == '.app', 'Expected a signed app')
    path = path.resolve()
    root = path if bundle == IOS else path / 'Contents'
    profile = root / ('embedded.mobileprovision' if bundle == IOS else 'embedded.provisionprofile')
    require(profile.is_file() and not profile.is_symlink(), 'Missing embedded provisioning profile')
    requirement = f'anchor apple generic and identifier "{bundle}" and certificate leaf[subject.OU] = "{team}"'
    # Check nested code separately. Only the main executable should match the app identifier.
    command('/usr/bin/codesign', '--verify', '--deep', '--strict', '--all-architectures', path)
    command('/usr/bin/codesign', '--verify', '--all-architectures', '-R', '=' + requirement, path)
    signed = command('/usr/bin/codesign', '-d', '--entitlements', ':-', path)
    with tempfile.TemporaryDirectory() as temp:
        command('/usr/bin/codesign', '-d', '--extract-certificates=' + str(Path(temp) / 'cert'), path)
        leaf = (Path(temp) / 'cert0').read_bytes()
    profile_data = command('/usr/bin/security', 'cms', '-D', '-i', profile)
    return identity(team, bundle, plistlib.loads((root / 'Info.plist').read_bytes()),
                    plistlib.loads(signed), plistlib.loads(profile_data), leaf, datetime.utcnow(), browser=browser)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def read_public(response, expected):
    require(response.status == 200 and response.headers.get_content_type() == 'application/json',
            'Association needs HTTP 200 and application/json')
    data = response.read(4097)
    require(len(data) <= 4096 and json.loads(data, object_pairs_hook=config.unique_object) == expected,
            'Apple association differs from the signed apps')


def verify_public(expected):
    client = urllib.request.build_opener(NoRedirect)
    for url in URLS:
        request = urllib.request.Request(url, headers={'Accept': 'application/json',
            'User-Agent': 'BluefinReleaseCheck/1.0 (+https://bluefin.mov/)'})
        with client.open(request, timeout=20) as response:
            read_public(response, expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('iphone', type=Path)
    parser.add_argument('catalyst', type=Path)
    output = parser.add_mutually_exclusive_group(required=True)
    output.add_argument('--prepare', type=Path, metavar='NEW_DIRECTORY')
    output.add_argument('--check-live', action='store_true')
    output.add_argument('--browser', action='store_true',
                        help='Verify the personal browser pair against operator-approved domain and owner key')
    args = parser.parse_args()
    team = os.environ.get('BLUEFIN_APPLE_TEAM_ID', '')
    if args.browser:
        expected = browser_configuration()
        inspect(team, IOS, args.iphone, browser=expected)
        inspect(team, MAC, args.catalyst, browser=expected)
        print('Both signed personal Remote apps match the approved browser identity. Physical authorization check still required.')
        return
    apps = [inspect(team, IOS, args.iphone), inspect(team, MAC, args.catalyst)]
    data = config.prepare({'rp_id': 'bluefin.mov', 'apple_app_ids': apps})[NAME]
    if args.check_live:
        verify_public(json.loads(data))
        print('Signed Remote pair matches the origin and Apple CDN. Physical passkey check still required.')
    else:
        folder = args.prepare.resolve()
        repo = Path(__file__).resolve().parents[1]
        require(repo != folder and repo not in folder.parents, 'Keep release inputs outside the repository')
        folder.mkdir(mode=0o700)
        (folder / NAME).write_bytes(data)
        print('Prepared the BLUEFIN_REMOTE_WEB_CREDENTIALS JSON binding. No publication performed.')


if __name__ == '__main__':
    try:
        main()
    except urllib.error.HTTPError as exc:
        raise SystemExit(f'Association lookup failed with HTTP {exc.code}') from None
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError,
            plistlib.InvalidFileException) as exc:
        # subprocess arguments include the signing team and private installation paths.
        raise SystemExit(str(exc) if type(exc) is ValueError else
                         'Unable to verify both signed apps and the requested release inputs.') from None
