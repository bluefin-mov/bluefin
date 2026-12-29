import json
import unittest

from inventory import evaluate, unique

REV = "a" * 40
BASE = dict(completed=True, revision=REV, physical=True, integrated=True)


class Inventory(unittest.TestCase):
    def test_exact_resume_is_independent_from_startup(self):
        row = dict(BASE, local=True, cold=True, same_item=True, direct=True, absolute_error_s=0,
                   advanced_s=6.8, window_s=8, stalls=0, motion_ms=5104)
        results = evaluate(REV, {"tv_resume": [row], "tv_start": [row]})
        self.assertEqual(results["tv_resume"], "observed")
        self.assertEqual(results["tv_start"], "missed")
        self.assertEqual(results["iphone"], "open")
        for k, bad in [("completed", False), ("same_item", False), ("advanced_s", 6),
                       ("integrated", False), ("absolute_error_s", float("nan")), ("motion_ms", 500)]:
            self.assertNotEqual(evaluate(REV, {"tv_start": [{**row, "motion_ms": 450, k: bad}]})["tv_start"], "observed")

    def test_repeats_cannot_erase_a_concurrent_failure(self):
        good = dict(BASE, profile="release", original_deadlines=True, workers=5, passed=181,
                    complete_inventory=True, selected=181, failed=0, skipped=0)
        self.assertEqual(evaluate(REV, {"server_concurrent": [good]})["server_concurrent"], "observed")
        for key, value in [("workers", 1), ("failed", 1), ("skipped", 1), ("passed", 172),
                           ("original_deadlines", False), ("selected", 182), ("revision", "b" * 40)]:
            self.assertNotEqual(evaluate(REV, {"server_concurrent": [dict(good, **{key:value}), good]})["server_concurrent"], "observed")

    def test_room_budget_is_joint_and_strict(self):
        good = dict(BASE, same_quality=True, steady_state=True, frames=1000, drops=0, gpu_hz=60,
                    display_hz=60, seek_ms=20, control_seek_ms=25, camera_ms=10, control_camera_ms=11)
        self.assertEqual(evaluate(REV, {"room": [good]})["room"], "observed")
        for k, v in [("gpu_hz", 2.7), ("drops", 1), ("drops", False), ("seek_ms", 198.9),
                     ("camera_ms", 100), ("same_quality", False), ("display_hz", 0)]:
            self.assertNotEqual(evaluate(REV, {"room": [dict(good, **{k:v})]})["room"], "observed")

    def test_cannot_assert_release_or_hide_duplicates(self):
        with self.assertRaises(ValueError):
            evaluate(REV, {"independent_release": [BASE]})
        with self.assertRaises(ValueError):
            json.loads('{"games":[],"games":[]}', object_pairs_hook=unique)
