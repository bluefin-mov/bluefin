from datetime import datetime, timedelta
import unittest
from device_profiles import key, select


class ProfileTests(unittest.TestCase):
    def test_each_target_must_be_fresh_matching_and_never_shortened(self):
        now = datetime(2026, 5, 3)
        def profile(name, age=0, days=7, team="fixture", device="tv"):
            return dict(Entitlements={"application-identifier": name, "get-task-allow": True},
                        TeamIdentifier=[team], Platform=["tvOS"], ProvisionedDevices=[device],
                        CreationDate=now-timedelta(minutes=age), ExpirationDate=now+timedelta(days=days))
        app, shelf = profile("app", 99, 4), profile("shelf", 99, 4)
        required = {key(v): v for v in (app, shelf)}
        options = [("older", app), ("foreign", profile("app", team="elsewhere")),
                   ("wrong", profile("app", device="phone")), ("short", profile("app", days=2)),
                   ("good", profile("shelf", days=5)), ("best", profile("shelf"))]
        chosen = select(options, required, "tv", now)
        self.assertEqual(set(chosen), {key(shelf)})
        self.assertEqual(chosen[key(shelf)][0], "best")
        options.append(("current", profile("app")))
        self.assertEqual(set(select(options, required, "tv", now)), set(required))
