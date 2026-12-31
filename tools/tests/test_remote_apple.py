"""Isolated provisioning and service checks using synthetic distribution identities."""
from datetime import datetime, timedelta
from email.message import Message
import importlib.util
import io
import json
from pathlib import Path
import unittest
from unittest.mock import patch
import contextlib
import os
import sys
import plistlib
import tempfile

spec = importlib.util.spec_from_file_location(
    'verify_apple', Path(__file__).resolve().parents[1] / 'verify-remote-apple.py')
apple = importlib.util.module_from_spec(spec)
spec.loader.exec_module(apple)


class RemoteAppleTests(unittest.TestCase):
    def fixture(self, bundle):
        team, prefix, leaf = 'ABCDE12345', 'ABCDE98765', b'fixture'
        platform = 'iPhoneOS' if bundle == apple.IOS else 'MacOSX'
        info = dict(CFBundleSupportedPlatforms=[platform], CFBundleIdentifier=bundle,
                    BluefinPasskeyRelyingPartyID='bluefin.mov')
        app = prefix + '.' + bundle
        key = 'application-identifier' if bundle == apple.IOS else 'com.apple.application-identifier'
        signed = {apple.TEAM: team, key: app, apple.DOMAINS: [apple.SERVICE], apple.GROUP: True}
        now = datetime(2026, 1, 2)
        profile = dict(CreationDate=now - timedelta(days=1), ExpirationDate=now + timedelta(days=1),
                       TeamIdentifier=[team], ApplicationIdentifierPrefix=[prefix],
                       Platform=['iOS' if bundle == apple.IOS else 'OSX'], DeveloperCertificates=[leaf],
                       Entitlements={**signed, apple.DOMAINS: '*'})
        return dict(team=team, bundle=bundle, info=info, signed=signed, profile=profile, leaf=leaf, now=now)

    def test_identifiers_come_from_both_signatures(self):
        for bundle in (apple.IOS, apple.MAC):
            values = self.fixture(bundle)
            for domains in ['*', ['*'], [apple.SERVICE]]:
                values['profile']['Entitlements'][apple.DOMAINS] = domains
                self.assertEqual(apple.identity(**values), 'ABCDE98765.' + bundle)

    def test_unauthorized_combinations(self):
        for bundle in (apple.IOS, apple.MAC):
            for path, replacement in [
                (('team',), 'ABCDE12346'), (('leaf',), b'other'), (('bundle',), 'mov.bluefin.app.other'),
                (('info', 'CFBundleIdentifier'), 'mov.bluefin.app.other'),
                (('info', 'CFBundleSupportedPlatforms'), ['iPhoneSimulator']),
                (('info', 'BluefinPasskeyRelyingPartyID'), 'example.com'),
                (('profile', 'TeamIdentifier'), ['ABCDE12346']),
                (('profile', 'ApplicationIdentifierPrefix'), ['ABCDE12346']),
                (('profile', 'Platform'), ['tvOS']),
                (('profile', 'ExpirationDate'), datetime(2026, 1, 2)),
                (('profile', 'CreationDate'), datetime(2026, 1, 3)),
                (('profile', 'Entitlements', apple.DOMAINS), []),
                (('profile', 'Entitlements', apple.GROUP), False),
                (('signed', apple.GROUP), 'true'),
                (('profile', 'Entitlements', apple.TEAM), 'ABCDE12346'),
                (('profile', 'Entitlements', 'application-identifier'), 'ABCDE98765.*'),
                (('signed', 'application-identifier'), 'ABCDE98765.*'),
                (('signed', apple.TEAM), 'ABCDE12346'),
                (('signed', apple.DOMAINS), ['*']),
                (('signed', apple.DOMAINS), [apple.SERVICE + '?mode=developer']),
                (('signed', apple.DOMAINS), [apple.SERVICE, 'webcredentials:example.com']),
            ]:
                with self.subTest(bundle=bundle, path=path):
                    values = self.fixture(bundle)
                    parent = values
                    for field in path[:-1]:
                        parent = parent[field]
                    parent[path[-1]] = replacement
                    with self.assertRaises(ValueError):
                        apple.identity(**values)

    def test_live_checker(self):
        expected = {'webcredentials': {'apps': [apple.identity(**self.fixture(bundle))
                                                for bundle in (apple.IOS, apple.MAC)]}}
        data = json.dumps(expected).encode()

        def response(status=200, body=data, mime='application/json; charset=utf-8'):
            r = io.BytesIO(body)
            r.headers = Message()
            r.headers['Content-Type'] = mime
            r.status = status
            return r
        apple.read_public(response(), expected)
        for r in [response(301), response(403), response(404), response(mime='text/html'),
                  response(body=b'{}'), response(body=b' ' * 4096 + data),
                  response(body=b'{"webcredentials":null,' + data[1:])]:
            with self.assertRaises(ValueError):
                apple.read_public(r, expected)


class BrowserRemoteAppleTests(unittest.TestCase):
    fixture = RemoteAppleTests.fixture
    approved = ('remote.example.org', '3a' * 32)

    def browser_fixture(self, bundle):
        values = self.fixture(bundle)
        info = values['info']
        info['BluefinPasskeyRelyingPartyID'] = ''
        info['BluefinRemoteBrowserDomain'], info['BluefinRemoteOwnerKey'] = self.approved
        for data in (values['signed'], values['profile']['Entitlements']):
            del data[apple.DOMAINS]
            del data[apple.GROUP]
        if bundle == apple.MAC:
            values['signed'].update({key: True for key in (
                'com.apple.security.app-sandbox', 'com.apple.security.network.client',
                'com.apple.security.network.server')})
        values['browser'] = self.approved
        return values

    def test_both_browser_apps_keep_exact_provisioned_identity(self):
        for bundle in (apple.IOS, apple.MAC):
            values = self.browser_fixture(bundle)
            self.assertEqual(apple.identity(**values), 'ABCDE98765.' + bundle)
            values.pop('browser')
            with self.assertRaises(ValueError):
                apple.identity(**values)

    def test_browser_cannot_change_owner_device_platform_or_profile(self):
        mutations = [
            (('team',), 'ABCDE12346'), (('leaf',), b'other'),
            (('bundle',), 'mov.bluefin.app.other'),
            (('info', 'CFBundleIdentifier'), 'mov.bluefin.app.other'),
            (('info', 'CFBundleSupportedPlatforms'), ['iPhoneSimulator']),
            (('info', 'BluefinPasskeyRelyingPartyID'), 'bluefin.mov'),
            (('info', 'BluefinRemoteBrowserDomain'), 'other.example.org'),
            (('info', 'BluefinRemoteOwnerKey'), '4b' * 32),
            (('profile', 'TeamIdentifier'), ['ABCDE12346']),
            (('profile', 'ApplicationIdentifierPrefix'), ['ABCDE12346']),
            (('profile', 'Platform'), ['tvOS']),
            (('profile', 'ExpirationDate'), datetime(2026, 1, 2)),
            (('profile', 'CreationDate'), datetime(2026, 1, 3)),
            (('profile', 'DeveloperCertificates'), []),
            (('profile', 'Entitlements', apple.TEAM), 'ABCDE12346'),
            (('profile', 'Entitlements', 'application-identifier'), 'ABCDE98765.*'),
            (('signed', 'application-identifier'), 'ABCDE98765.*'),
            (('signed', apple.TEAM), 'ABCDE12346'),
            (('signed', apple.DOMAINS), []),
            (('signed', apple.DOMAINS), [apple.SERVICE]),
            (('signed', apple.GROUP), False),
            (('signed', apple.GROUP), True),
        ]
        for bundle in (apple.IOS, apple.MAC):
            for path, replacement in mutations:
                with self.subTest(bundle=bundle, path=path, value=replacement):
                    values = self.browser_fixture(bundle)
                    parent = values
                    for field in path[:-1]:
                        parent = parent[field]
                    parent[path[-1]] = replacement
                    with self.assertRaises(ValueError):
                        apple.identity(**values)
            for field in ('BluefinPasskeyRelyingPartyID', 'BluefinRemoteBrowserDomain', 'BluefinRemoteOwnerKey'):
                values = self.browser_fixture(bundle)
                del values['info'][field]
                with self.assertRaises(ValueError):
                    apple.identity(**values)
        for key in ('com.apple.security.app-sandbox', 'com.apple.security.network.client',
                    'com.apple.security.network.server'):
            for value in (False, 'true', 1, None):
                values = self.browser_fixture(apple.MAC)
                values['signed'][key] = value
                with self.assertRaises(ValueError):
                    apple.identity(**values)

    def test_operator_browser_configuration_is_mandatory_and_canonical(self):
        domain, key = self.approved
        for environment in ({}, {'BLUEFIN_REMOTE_BROWSER_DOMAIN': domain},
                {'BLUEFIN_REMOTE_OWNER_KEY': key},
                *({'BLUEFIN_REMOTE_BROWSER_DOMAIN': bad, 'BLUEFIN_REMOTE_OWNER_KEY': key}
                  for bad in ('', 'https://remote.example.org', 'Remote.example.org',
                              '127.0.0.1', '*.example.org', 'remote.example.org.', 'a..example')),
                *({'BLUEFIN_REMOTE_BROWSER_DOMAIN': domain, 'BLUEFIN_REMOTE_OWNER_KEY': bad}
                  for bad in ('', '0' * 64, 'A' * 64, 'g' * 64, 'f' * 63, 'f' * 65))):
            with self.subTest(environment=environment), patch.dict(os.environ, environment, clear=True):
                with self.assertRaises(ValueError):
                    apple.browser_configuration()
        with patch.dict(os.environ, {'BLUEFIN_REMOTE_BROWSER_DOMAIN': domain,
                                     'BLUEFIN_REMOTE_OWNER_KEY': key}, clear=True):
            self.assertEqual(apple.browser_configuration(), self.approved)

    def test_browser_cli_checks_both_apps_without_association_or_network(self):
        domain, key = self.approved
        with patch.dict(os.environ, {'BLUEFIN_APPLE_TEAM_ID': 'ABCDE12345',
                    'BLUEFIN_REMOTE_BROWSER_DOMAIN': domain, 'BLUEFIN_REMOTE_OWNER_KEY': key}, clear=True), \
                patch.object(sys, 'argv', ['verify', 'phone.app', 'mac.app', '--browser']), \
                patch.object(apple, 'inspect', return_value='fixture') as inspect, \
                patch.object(apple.config, 'prepare', side_effect=AssertionError('association generated')), \
                patch.object(apple, 'verify_public', side_effect=AssertionError('network accessed')), \
                contextlib.redirect_stdout(io.StringIO()):
            apple.main()
            self.assertEqual(inspect.call_count, 2)
            self.assertEqual(inspect.call_args_list[0].args, ('ABCDE12345', apple.IOS, Path('phone.app')))
            self.assertEqual(inspect.call_args_list[1].args, ('ABCDE12345', apple.MAC, Path('mac.app')))
            for call in inspect.call_args_list:
                self.assertEqual(call.kwargs, {'browser': self.approved})

    def test_browser_cli_rejects_missing_config_and_second_app_failure(self):
        domain, key = self.approved
        with patch.dict(os.environ, {}, clear=True), \
                patch.object(sys, 'argv', ['verify', 'phone.app', 'mac.app', '--browser']), \
                patch.object(apple, 'inspect') as inspect:
            with self.assertRaises(ValueError):
                apple.main()
            inspect.assert_not_called()
        with patch.dict(os.environ, {'BLUEFIN_APPLE_TEAM_ID': 'ABCDE12345',
                'BLUEFIN_REMOTE_BROWSER_DOMAIN': domain, 'BLUEFIN_REMOTE_OWNER_KEY': key}, clear=True), \
                patch.object(sys, 'argv', ['verify', 'phone.app', 'mac.app', '--browser']), \
                patch.object(apple, 'inspect', side_effect=['valid-phone', ValueError('Mac identity differs')]), \
                contextlib.redirect_stdout(io.StringIO()) as output:
            with self.assertRaises(ValueError):
                apple.main()
            self.assertEqual(output.getvalue(), '')
        for options in (['--browser', '--check-live'], ['--browser', '--prepare', '/tmp/output']):
            with patch.object(sys, 'argv', ['verify', 'phone.app', 'mac.app'] + options), \
                    contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as error:
                    apple.main()
                self.assertEqual(error.exception.code, 2)

    def test_browser_inspection_keeps_strict_codesign_certificate_and_profile_checks(self):
        for bundle in (apple.IOS, apple.MAC):
            values = self.browser_fixture(bundle)
            now = datetime.utcnow()
            values['profile']['CreationDate'] = now - timedelta(days=1)
            values['profile']['ExpirationDate'] = now + timedelta(days=1)
            calls = []
            with tempfile.TemporaryDirectory() as folder:
                app = Path(folder) / 'Fixture.app'
                root = app if bundle == apple.IOS else app / 'Contents'
                root.mkdir(parents=True)
                (root / 'Info.plist').write_bytes(plistlib.dumps(values['info']))
                profile_name = 'embedded.mobileprovision' if bundle == apple.IOS else 'embedded.provisionprofile'
                (root / profile_name).write_bytes(b'synthetic-profile')
                def command(*args):
                    calls.append(args)
                    if '--extract-certificates=' in str(args):
                        prefix = next(x.split('=', 1)[1] for x in args if str(x).startswith('--extract-certificates='))
                        Path(prefix + '0').write_bytes(values['leaf'])
                    if '--entitlements' in args:
                        return plistlib.dumps(values['signed'])
                    if args[:3] == ('/usr/bin/security', 'cms', '-D'):
                        return plistlib.dumps(values['profile'])
                    return b''
                with patch.object(apple, 'command', side_effect=command):
                    self.assertEqual(apple.inspect(values['team'], bundle, app, browser=self.approved),
                                     'ABCDE98765.' + bundle)
                self.assertIn(('/usr/bin/codesign', '--verify', '--deep', '--strict', '--all-architectures', app), calls)
                anchored = [c for c in calls if '-R' in c]
                self.assertEqual(len(anchored), 1)
                self.assertIn('anchor apple generic', anchored[0][-2])
                self.assertIn('identifier "' + bundle + '"', anchored[0][-2])
                self.assertIn('certificate leaf[subject.OU] = "ABCDE12345"', anchored[0][-2])
                self.assertEqual(sum('--extract-certificates=' in str(c) for c in calls), 1)
                self.assertEqual(sum(c[:3] == ('/usr/bin/security', 'cms', '-D') for c in calls), 1)

    def test_native_cli_does_not_implicitly_select_browser_authorization(self):
        domain, key = self.approved
        apps = ['ABCDE98765.' + apple.IOS, 'ABCDE98765.' + apple.MAC]
        with patch.dict(os.environ, {'BLUEFIN_APPLE_TEAM_ID': 'ABCDE12345',
                'BLUEFIN_REMOTE_BROWSER_DOMAIN': domain, 'BLUEFIN_REMOTE_OWNER_KEY': key}, clear=True), \
                patch.object(sys, 'argv', ['verify', 'phone.app', 'mac.app', '--check-live']), \
                patch.object(apple, 'inspect', side_effect=apps) as inspect, \
                patch.object(apple, 'browser_configuration', side_effect=AssertionError('browser fallback')), \
                patch.object(apple, 'verify_public') as public, contextlib.redirect_stdout(io.StringIO()):
            apple.main()
            self.assertEqual(inspect.call_count, 2)
            self.assertTrue(all(not call.kwargs for call in inspect.call_args_list))
            public.assert_called_once_with({'webcredentials': {'apps': apps}})

    def test_private_bundle_is_explicit_and_cannot_enter_release_verification(self):
        values = self.browser_fixture(apple.IOS)
        custom = "org.example.phone"
        with patch.dict(os.environ, {"BLUEFIN_REMOTE_IOS_BUNDLE": custom}, clear=True):
            values["bundle"] = custom
            values["info"]["CFBundleIdentifier"] = custom
            for field in (values["signed"], values["profile"]["Entitlements"]):
                field["application-identifier"] = "ABCDE98765." + custom
            self.assertEqual(apple.identity(**values, local=True), "ABCDE98765." + custom)
            with self.assertRaises(ValueError):
                apple.identity(**values)
            with self.assertRaises(ValueError):
                apple.identity(**dict(values, browser=None), local=True)
            values["profile"]["Entitlements"]["application-identifier"] = "ABCDE98765.*"
            with self.assertRaises(ValueError):
                apple.identity(**values, local=True)
        for invalid in ["", apple.MAC, "*", "a.b/extra", "a.b\" or true", "a.b\n", "A.example"]:
            with patch.dict(os.environ, {"BLUEFIN_REMOTE_IOS_BUNDLE": invalid}, clear=True):
                with self.assertRaises(ValueError):
                    apple.local_iphone_id()

    def test_unprofiled_mac_has_only_the_fixed_browser_sandbox(self):
        info = self.browser_fixture(apple.MAC)["info"]
        entitlements = {k: True for k in ("com.apple.security.app-sandbox",
            "com.apple.security.network.client", "com.apple.security.network.server")}
        apple.local_mac(info, entitlements, self.approved)
        for key in [apple.DOMAINS, apple.GROUP, "keychain-access-groups", "com.apple.security.get-task-allow"]:
            with self.assertRaises(ValueError):
                apple.local_mac(info, {**entitlements, key: True}, self.approved)
        for key in entitlements:
            with self.assertRaises(ValueError):
                apple.local_mac(info, {**entitlements, key: 1}, self.approved)
        for field in ["CFBundleIdentifier", "CFBundleSupportedPlatforms", "BluefinPasskeyRelyingPartyID",
                      "BluefinRemoteBrowserDomain", "BluefinRemoteOwnerKey"]:
            with self.assertRaises(ValueError):
                apple.local_mac({**info, field: "mismatch"}, entitlements, self.approved)

    def test_unprofiled_mac_requires_same_anchored_signature_and_opt_in(self):
        values = self.browser_fixture(apple.MAC)
        signed = {k: v for k, v in values["signed"].items() if k.startswith("com.apple.security.")}
        calls = []
        def command(*args):
            calls.append(args)
            if "--extract-certificates=" in str(args):
                prefix = next(x.split("=", 1)[1] for x in args if str(x).startswith("--extract-certificates="))
                Path(prefix + "0").write_bytes(values["leaf"])
            if "--entitlements" in args:
                return plistlib.dumps(signed)
            return b""
        with tempfile.TemporaryDirectory() as folder, patch.object(apple, "command", side_effect=command), \
                patch.dict(os.environ, {"BLUEFIN_REMOTE_IOS_BUNDLE": "org.example.phone"}, clear=True):
            path = Path(folder) / "Example.app"
            root = path / "Contents"
            root.mkdir(parents=True)
            (root / "Info.plist").write_bytes(plistlib.dumps(values["info"]))
            args = (values["team"], apple.MAC, path, self.approved)
            with self.assertRaises(ValueError):
                apple.inspect(*args)
            with self.assertRaises(ValueError):
                apple.inspect(*args, local=True, iphone_leaf=b"other")
            calls.clear()
            apple.inspect(*args, local=True, iphone_leaf=values["leaf"])
            self.assertTrue(any("--strict" in c and "--deep" in c for c in calls))
            self.assertTrue(any("-R" in c and "anchor apple generic" in str(c) for c in calls))
            (root / "embedded.provisionprofile").symlink_to(root / "absent")
            with self.assertRaises(ValueError):
                apple.inspect(*args, local=True, iphone_leaf=values["leaf"])

    def test_local_pair_uses_verified_iphone_certificate_and_never_contacts_a_server(self):
        domain, key = self.approved
        team = "ABCDE12345"
        env = {"BLUEFIN_REMOTE_BROWSER_DOMAIN": domain, "BLUEFIN_REMOTE_OWNER_KEY": key,
               "BLUEFIN_APPLE_TEAM_ID": team, "BLUEFIN_REMOTE_IOS_BUNDLE": "org.example.phone"}
        with patch.dict(os.environ, env, clear=True), \
                patch.object(sys, "argv", ["verify", "phone.app", "mac.app", "--local-browser"]), \
                patch.object(apple, "inspect", side_effect=[b"verified", None]) as inspect, \
                patch.object(apple, "verify_public", side_effect=AssertionError("network")), \
                contextlib.redirect_stdout(io.StringIO()):
            apple.main()
        self.assertEqual(inspect.call_count, 2)
        self.assertEqual(inspect.call_args_list[0].args, (team, "org.example.phone", Path("phone.app")))
        self.assertEqual(inspect.call_args_list[1].args, (team, apple.MAC, Path("mac.app")))
        self.assertEqual(inspect.call_args_list[1].kwargs["iphone_leaf"], b"verified")
