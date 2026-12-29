"""Generated observations only. No pairing, capture, stream or device access."""

import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import benchmark as bench


def fixture(side=0, mode="1080p120"):
    # Synthetic rig, build and run IDs. Use actual observations in the lab.
    hz = bench.MODES[mode][2]
    count = hz * (bench.WARM + bench.SECONDS)
    draws = [[i * bench.US // hz, bench.marker(i + 1, 32).hex()] for i in range(count)]
    viewer = [[t + 500 + side * 300, samples] for t, samples in draws]
    return {
        "kind": "fixture", "stack": bench.STACKS[side], "run_id": str(side) * 32,
        "host_sha256": str(side + 2) * 64, "viewer_sha256": str(side + 4) * 64,
        "conditions": bench.conditions(mode, 30_000_000, "a" * 32),
        "source": draws, "viewer": viewer, "stop_us": bench.END,
    }


class Comparison(unittest.TestCase):
    def test_source_and_observation(self):
        for mode, (w, h, hz) in bench.MODES.items():
            with self.subTest(mode=mode):
                stream = io.BytesIO()
                bench.source(mode, stream, frames=2)
                stream.seek(0)
                self.assertEqual(stream.readline(),
                                 f"YUV4MPEG2 W{w} H{h} F{hz}:1 Ip A1:1 C420jpeg\n".encode())
                previous = None
                for frame in (1, 2):
                    self.assertEqual(stream.readline(), b"FRAME\n")
                    y = stream.read(w * h)
                    start = h // 32 * w
                    time, samples = bench.observe(100, y[start:start + w])
                    self.assertEqual(time, 100)
                    self.assertEqual(bench.decode(samples), frame)
                    self.assertNotEqual(previous, y[-w:])
                    previous = y[-w:]
                    self.assertEqual(len(stream.read(w * h // 2)), w * h // 2)
                self.assertEqual(stream.read(), b"")

    def test_marker_rejects_noise_and_bad_complement(self):
        self.assertEqual(bench.decode(bench.marker(65535, 32).hex()), 65535)
        for code in ("00" * 32, "88" * 32, "not-pixels"):
            with self.assertRaises(ValueError):
                bench.decode(code)

    def test_paired_fixtures_are_not_lab_evidence(self):
        result = bench.compare(fixture(), fixture(1))
        self.assertEqual(result["status"], "fixture-only")
        self.assertNotIn("rig_id", result["conditions"])
        self.assertEqual(result["bluefin_minus_sunshine"]["age_p95_us"], -300)
        self.assertEqual(result["bluefin-remote"]["fresh_fps"], 120)
        self.assertEqual(result["sunshine-moonlight"]["fresh_frames"], 7200)

    def test_warmup_repeats_and_tail(self):
        run = fixture(mode="4k60")
        viewer = run["viewer"]
        viewer[0][1] = None
        # A held last warm-up picture is not a new measured frame.
        viewer[120][1] = viewer[119][1]
        viewer[121][1] = viewer[120][1]
        # A measured picture arrives one period late.
        viewer[122][1] = bench.marker(122, 32).hex()
        viewer[-1][1] = viewer[-2][1]
        score = bench.score(run)
        self.assertEqual(score["fresh_frames"], 3597)
        self.assertEqual(score["unseen_by_end"], 3)
        self.assertEqual(score["min_fresh_per_second"], 58)
        self.assertEqual(score["repeats"], 3)
        self.assertEqual(score["age_max_us"], 17167)
        self.assertEqual(score["age_p95_us"], 500)
        self.assertEqual(score["max_gap_us"], 33833)

    def test_fixed_delay_is_not_a_throughput_loss(self):
        run = fixture(mode="1080p60")
        viewer = run["viewer"]
        for i in reversed(range(1, len(viewer))):
            viewer[i][1] = viewer[i - 1][1]
        viewer[0][1] = None
        result = bench.score(run)
        self.assertEqual(result["carry_in"], 1)
        self.assertEqual(result["unseen_by_end"], 1)
        self.assertEqual(result["fresh_fps"], 60)
        self.assertEqual(result["min_fresh_per_second"], 60)
        self.assertEqual(result["gap_p95_us"], 16667)

    def test_viewer_with_no_measured_picture(self):
        run = fixture(mode="720p60")
        for event in run["viewer"]:
            event[1] = None
        with self.assertRaisesRegex(ValueError, "no fresh measured"):
            bench.score(run)

    def test_no_credit_for_short_or_unmatched_traces(self):
        a, b = fixture(), fixture(1)
        for key, value in (("stop_us", bench.END - 1), ("viewer", b["viewer"][:-1]),
                           ("source", b["source"][:-1]), ("kind", "lab"),
                           ("run_id", a["run_id"]), ("viewer", a["viewer"]),
                           ("stack", "moonlight-web"), ("host_sha256", ""),
                           ("extra", "private details")):
            with self.subTest(key=key), self.assertRaises(ValueError):
                bench.compare(a, {**b, key: value})

    def test_no_credit_for_different_conditions(self):
        a, b = fixture(), fixture(1)
        for key, value in (("rig_id", "b" * 32), ("bitrate_bps", 9_000_000),
                           ("route", "relay"), ("duration_s", 30), ("audio", True),
                           ("hardware_encode", 1), ("hardware_decode", False),
                           ("source", "different"), ("clock", "wall"),
                           ("endpoint", "decoder"), ("codec", "hevc")):
            c = {**b["conditions"], key: value}
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                bench.compare(a, {**b, "conditions": c})
        with self.assertRaisesRegex(ValueError, "mode"):
            bench.compare(a, fixture(1, "4k60"))

    def test_rejects_clock_errors_reverse_and_bad_markers(self):
        run = fixture()
        for field, value in (("source", run["source"][249]),
                             ("source", [run["source"][250][0], bench.marker(250, 32).hex()]),
                             ("viewer", [0, bench.marker(251, 32).hex()]),
                             ("viewer", [run["viewer"][250][0], None]),
                             ("viewer", [run["viewer"][250][0], "00" * 32]),
                             ("viewer", [run["viewer"][250][0], bench.marker(2, 32).hex()]),
                             ("viewer", [run["viewer"][250][0], bench.marker(252, 32).hex()])):
            events = run[field].copy()
            events[250] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                bench.score({**run, field: events})

    def test_cli_missing_malformed_and_matched(self):
        def cli(*paths):
            return subprocess.run([sys.executable, "-B", bench.__file__, "compare", *paths],
                                  capture_output=True, text=True, check=False)

        self.assertEqual(cli().returncode, 2)
        with tempfile.TemporaryDirectory() as temp:
            a = Path(temp) / "private-bluefin.json"
            b = Path(temp) / "private-sunshine.json"
            a.write_text(json.dumps(fixture()), encoding="utf-8")
            for raw in (None, 'private stuff', '{"kind":"lab","kind":"lab"}'):
                if raw is not None:
                    b.write_text(raw, encoding="utf-8")
                result = cli(a, b)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(json.loads(result.stderr)["status"], "blocked")
                self.assertNotIn("private", result.stderr)
                self.assertFalse(result.stdout)
            b.write_text(json.dumps(fixture(1)), encoding="utf-8")
            result = cli(a, b)
            self.assertEqual(result.returncode, 0)
            self.assertEqual(json.loads(result.stdout)["status"], "fixture-only")


if __name__ == "__main__":
    unittest.main()
