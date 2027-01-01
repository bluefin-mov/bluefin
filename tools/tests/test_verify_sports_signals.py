"""Offline tests for the local OTA verifier. No station or guide network access."""
from contextlib import redirect_stderr, redirect_stdout
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "verify-sports-signals.py"
SPEC = importlib.util.spec_from_file_location("sports_signals", SCRIPT)
signals = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(signals)
NOW = 1799983800
URL = "http://192.168.1.20:5004/auto/v22.1"
PROGRAM = """<programme channel="station" start="20270115030000 +0000" stop="20270115040000 +0000">
<title>Home &amp; Away</title><category>Sports</category>
<url>http://guide.example/ignore.m3u8</url></programme>"""


class Verifier(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.output = root / "signal.json"
        self.guide = root / "guide.xml"
        self.mapping = root / "stations.json"
        self.mapping.write_text(json.dumps([dict(station_id="station", channel_name="Regional",
                                                 channel_number="22.1", url=URL)]))
        self.guide.write_text("<tv>" + PROGRAM + "</tv>")
        self.args = ["--stations", str(self.mapping), "--guide", str(self.guide),
                     "--output", str(self.output)]
        clock = patch.object(signals.time, "time", return_value=NOW)
        self.clock = clock.start()
        self.addCleanup(clock.stop)

    def invoke(self, *extra, code=0):
        logs = io.StringIO()
        with redirect_stdout(logs), redirect_stderr(logs):
            status = signals.main(self.args + list(extra))
        self.assertEqual(status, code, logs.getvalue())
        self.assertNotIn(URL, logs.getvalue())
        self.assertNotIn("Home", logs.getvalue())
        return json.loads(self.output.read_text())

    @patch.object(signals, "probe", return_value=True)
    def test_singular_ota_sport_category(self, probe):
        self.guide.write_text("<tv>" + PROGRAM.replace("Sports", "Sport") + "</tv>")
        self.assertEqual(len(self.invoke()["entries"]), 1)
        probe.assert_called_once()

    @patch.object(signals, "probe")
    def test_only_current_unambiguous_sports(self, probe):
        for invalid in ["Sports News", "Esports", "Football"]:
            self.guide.write_text("<tv>" + PROGRAM.replace("Sports", invalid) + "</tv>")
            self.assertEqual(self.invoke()["entries"], [])
        for doc in [PROGRAM * 2, PROGRAM.replace("Home", "Checking for signal"),
                    PROGRAM.replace("station", "other"), PROGRAM.replace("Home", "Signal unavailable")]:
            self.guide.write_text("<tv>" + doc + "</tv>")
            self.assertEqual(self.invoke()["entries"], [])
        self.guide.write_text("<tv>" + PROGRAM + "</tv>")
        for instant in [NOW - 3600, NOW + 3600]:
            self.clock.return_value = instant
            self.assertEqual(self.invoke()["entries"], [])
        probe.assert_not_called()

    @patch.object(signals, "probe", return_value=True)
    def test_exact_snapshot_and_expiration(self, probe):
        result = self.invoke("--station", "station")
        probe.assert_called_once_with(URL)
        row = dict(channel_name="Regional", channel_number="22.1", program_title="Home & Away",
                   start=1799982000, end=1799985600, checked=NOW, audio_video_decoded=True)
        self.assertEqual(result, dict(schema=1, generated_at=NOW, entries=[row]))
        if os.name == "posix":
            self.assertEqual(self.output.stat().st_mode & 0o777, 0o600)
        self.clock.return_value += 180
        self.assertEqual(signals.publish(self.output, [row]), 0)
        self.assertEqual(json.loads(self.output.read_text())["entries"], [])

    @patch.object(signals, "probe", return_value=False)
    def test_failures_remove_prior_success(self, probe):
        self.output.write_text("obsolete")
        self.assertEqual(self.invoke(code=1)["entries"], [])
        probe.assert_called_once_with(URL)
        self.assertEqual(self.invoke("--station", "unknown", code=2)["entries"], [])
        self.guide.write_text("<tv>" + PROGRAM)
        self.assertEqual(self.invoke(code=2)["entries"], [])
        self.guide.write_text('<!DOCTYPE tv [<!ENTITY a "A">]><tv/>')
        self.assertEqual(self.invoke(code=2)["entries"], [])
        probe.assert_called_once()

    @patch.object(signals, "probe", return_value=True)
    def test_do_not_attest_after_program_ends_during_probe(self, probe):
        self.clock.side_effect = [NOW, NOW, 1799985600, 1799985600]
        self.assertEqual(self.invoke(code=1)["entries"], [])
        probe.assert_called_once()

    @patch.object(signals, "probe", return_value=True)
    def test_filter_and_probe_budget(self, probe):
        count = signals.MAX_PROBES + 1
        rows = [dict(station_id=f"s{i}", channel_name="Regional", channel_number=str(i),
                     url=f"http://10.0.0.1/auto/v{i}") for i in range(count)]
        self.mapping.write_text(json.dumps(rows))
        self.guide.write_text("<tv>" + "".join(
            PROGRAM.replace("station", f"s{i}") for i in range(count)) + "</tv>")
        self.assertEqual(self.invoke(code=2)["entries"], [])
        probe.assert_not_called()
        result = self.invoke("--station", "s2")
        self.assertEqual(result["entries"][0]["channel_number"], "2")
        probe.assert_called_once_with(rows[2]["url"])

    def test_url_boundaries(self):
        for bad in ["https://192.168.1.1/stream", "http://127.0.0.1/x", "http://169.254.1.1/x",
                    "http://public.example/stream", "http://1.1.1.1/x", URL + "#secret",
                    URL + "?token=secret", "http://user@10.0.0.1/x"]:
            with self.assertRaises(ValueError):
                signals.endpoint(bad)
        self.assertEqual(signals.endpoint(URL).path, "/auto/v22.1")

    @patch.object(signals.http.client, "HTTPConnection")
    def test_redirect_rejected(self, connect):
        reply = connect.return_value.getresponse.return_value.__enter__.return_value
        reply.status = 302
        self.assertEqual(signals.sample(URL), b"")
        connect.assert_called_once_with("192.168.1.20", 5004, timeout=3)
        reply.read1.assert_not_called()
        connect.return_value.close.assert_called_once()

    @patch.object(signals.subprocess, "run")
    def test_timeout_and_playlist_never_reach_decoder(self, run):
        run.side_effect = subprocess.TimeoutExpired("test", 9)
        self.assertEqual(self.invoke(code=1)["entries"], [])
        self.assertNotIn(URL, repr(run.call_args.args))
        self.assertFalse(signals.decoded(b"#EXTM3U\nhttp://example.org/stream.ts"))
        run.assert_called_once()

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required for decoder tests")
    def test_join_between_keyframes_and_stop_mid_packet_group(self):
        # The first usable video frame can arrive after many audio frames.
        stream = subprocess.check_output([
            "ffmpeg", "-nostdin", "-v", "error", "-itsoffset", "1.2",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=20",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono", "-t", "3",
            "-c:v", "mpeg2video", "-threads:v", "1", "-c:a", "mp2", "-f", "mpegts", "pipe:1"
        ])
        packets = len(stream) // 188
        self.assertTrue(signals.decoded(stream[:(packets * 83 // 100) * 188]))
        self.assertFalse(signals.decoded(stream[:(packets // 12) * 188]))

    @unittest.skipUnless(shutil.which("ffmpeg"), "ffmpeg is required for decoder tests")
    def test_real_mpegts_silent_audio_and_video(self):
        command = [
            "ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=20",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono", "-t", "2",
            "-c:v", "mpeg2video", "-threads:v", "1", "-c:a", "mp2", "-f", "mpegts",
        ]
        for flags in [[], ["-an"], ["-vn"], ["-frames:v", "1"]]:
            stream = subprocess.check_output(command + flags + ["pipe:1"])
            with patch.object(signals.http.client, "HTTPConnection") as connection:
                response = io.BytesIO(stream)
                response.status = 200
                connection.return_value.getresponse.return_value = response
                data = signals.sample(URL)
            # Feed the captured bytes through the unmodified CLI evaluation
            # and real FFmpeg. Only the network worker is substituted.
            run = subprocess.run

            def local_worker(args, **kwargs):
                if args[0] == "ffmpeg":
                    return run(args, **kwargs)
                self.assertEqual(args[-1], "--sample")
                self.assertEqual(kwargs["input"], URL.encode())
                return subprocess.CompletedProcess(args, 0, data)

            with patch.object(subprocess, "run", side_effect=local_worker):
                rows = self.invoke(code=1 if flags else 0)["entries"]
            self.assertEqual(len(rows), 0 if flags else 1, flags)
