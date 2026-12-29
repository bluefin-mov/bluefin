"""Isolated provisioning and service checks using synthetic distribution identities."""
from datetime import datetime, timedelta
from email.message import Message
import importlib.util
import io
import json
from pathlib import Path
import unittest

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
