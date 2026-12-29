"""Offline Bluefin Remote and Sunshine/Moonlight video comparison.

Run with Python 3.10+ and -B. No network, desktop access, account or pairing
operations. This utility produces the same marked YUV4MPEG2 stream for both
stacks and scores observations from a separate lab instrument.

    python3 -B benchmark.py source 1080p120 | "$LAB_PLAYER"
    python3 -B benchmark.py compare bluefin.json sunshine.json
    python3 -B -m unittest discover -s . -p 'test_benchmark.py'

Only use a disposable, dedicated lab with virtual displays, fresh in-memory
test identities, no real input/audio devices, no external network or exposed
ports. Destroy test state between runs. Use native Moonlight, excluding web
gateways. Run one stack at a time. Alternate order across repeated pairs and
retain failed attempts. Check for throttling and unrelated load before each
run. Never redirect a full source to storage. The generator is unpaced.
Prebuffer the player and display at the declared cadence at 1:1 scale.

Use one monotonic clock on the same machine. At the host virtual display,
log each actual source update in order. At the viewer virtual display, log
the marker at each refresh, including repeats. Both observers must operate
from the same time origin through the whole window. Log only the 32 luma
samples, never pixels outside the marker. Sample at y = height // 32 and
x = (2 * bit + 1) * width // 64 for bits 0 through 31. Hex-encode those
32 bytes in left-to-right order. Use observe() to append [time_us, samples]
to the source and viewer arrays once per period. Only the viewer may report
null for initial blank frames. Missing, unreadable or reordered source
markers invalidate the trace. Stop recording at 62 s. Timestamps are integer
microseconds relative to the planned first update. Include the 2 s warm-up.

One JSON object per run. Use conditions() with the same random 32-hex
rig_id for the fixed hardware, OS, drivers, encoder, decoder, display setup,
observer, network, load and power configuration.
Rotate the ID whenever any of these changes. Keep a private inventory.
Supply actual negotiated settings, unique random run_id, separate SHA-256
build hashes, and trace arrays as in test_benchmark.py. Set kind to lab
only for collected observations. Fixture output is always labelled.
Conditions are operator attestations. The tool cannot authenticate traces.
It measures fresh video delivery and source-update-to-viewer age, excluding
input, physical scan-out, quality, audio and connection setup.

Fresh FPS counts changes at the viewer during the measured 60 seconds,
including carry-in from warm-up. Age uses the first sighting of each ID.
Unseen-by-end counts measured source frames still unseen at cutoff, including
frames in flight. It cannot establish permanent loss. Gap includes the wait
to the first change and any final stall. Percentiles use nearest rank.
Deltas are Bluefin minus Sunshine/Moonlight. A blocked pair exits with 2.
"""

import argparse
import json
import os
import re
import stat
import sys

MODES = {"720p60": (1280, 720, 60), "1080p60": (1920, 1080, 60),
         "1080p120": (1920, 1080, 120), "4k60": (3840, 2160, 60)}
STACKS = ("bluefin-remote", "sunshine-moonlight")
US = 1_000_000
WARM = 2
SECONDS = 60
END = (WARM + SECONDS) * US


def conditions(mode, bitrate_bps, rig_id):
    return dict(mode=mode, bitrate_bps=bitrate_bps, rig_id=rig_id,
                source="moving-grid-v1", codec="h264-420-sdr", hardware_encode=True,
                hardware_decode=True, audio=False, control=False, route="isolated-loopback",
                clock="shared-monotonic-us", endpoint="virtual-display-to-virtual-display",
                warmup_s=WARM, duration_s=SECONDS)


def marker(number, width):
    code = number | ((number ^ 0xffff) << 16)
    return b"".join(bytes([235 if code >> bit & 1 else 16]) * (width // 32)
                    for bit in range(32))


def source(mode, out, frames=None):
    w, h, hz = MODES[mode]
    count = (WARM + SECONDS) * hz
    if frames is not None:
        if not 1 <= frames <= count:
            raise ValueError("invalid preview length")
        count = frames
    out.write(f"YUV4MPEG2 W{w} H{h} F{hz}:1 Ip A1:1 C420jpeg\n".encode())
    # Shift patterned tiles and a colored bar underneath the numbered strip.
    cell = w // 32
    strip = h // 16
    rows = [b"".join(bytes([32 + ((x * 71 + y * 53) % 170)]) * cell
                     for x in range(32)) for y in range(16)]
    for number in range(1, count + 1):
        out.write(b"FRAME\n")
        out.write(marker(number, w) * strip)
        shift = number * 7 % w
        bar = number * 12 % (w - 2 * cell)
        for y, row in enumerate(rows):
            line = row[shift:] + row[:shift]
            line = line[:bar] + b"\xe0" * (2 * cell) + line[bar + 2 * cell:]
            height = ((y + 1) * (h - strip) // 16) - (y * (h - strip) // 16)
            out.write(line * height)
        for chroma in (72, 200):
            line = b"\x80" * (bar // 2) + bytes([chroma]) * cell
            out.write(b"\x80" * (w // 2) * (strip // 2))
            out.write(line.ljust(w // 2, b"\x80") * (h // 2 - strip // 2))


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def observe(time_us, luma_row):
    """Return one sample from the active 8-bit luma row, excluding padding."""
    if luma_row is None:
        return [time_us, None]
    width = len(luma_row)
    require(width in {w for w, _, _ in MODES.values()}, "invalid luma row")
    return [time_us, bytes(luma_row[width // 64::width // 32]).hex()]


def decode(samples):
    require(isinstance(samples, str) and re.fullmatch("[0-9a-f]{64}", samples),
            "invalid marker samples")
    levels = bytes.fromhex(samples)
    require(all(x < 96 or x > 160 for x in levels), "ambiguous marker")
    code = sum((x > 160) << i for i, x in enumerate(levels))
    number = code & 0xffff
    require(number ^ (code >> 16) == 0xffff, "corrupt marker")
    return number


def validate_metadata(run, stack):
    fields = {"kind", "stack", "run_id", "host_sha256", "viewer_sha256",
              "conditions", "source", "viewer", "stop_us"}
    require(isinstance(run, dict) and run.keys() == fields, "invalid trace schema")
    require(run["kind"] in ("lab", "fixture") and run["stack"] == stack, "wrong stack or kind")
    c = run["conditions"]
    require(isinstance(c, dict), "invalid conditions")
    for value, size in ((run["run_id"], 32), (c.get("rig_id"), 32),
                        (run["host_sha256"], 64), (run["viewer_sha256"], 64)):
        require(isinstance(value, str) and re.fullmatch(f"[0-9a-f]{{{size}}}", value),
                "missing or invalid run, rig or build identity")
    mode, rate = c.get("mode"), c.get("bitrate_bps")
    require(isinstance(mode, str) and mode in MODES and type(rate) is int and 0 < rate <= 10**9,
            "invalid video mode or bitrate")
    expected = conditions(mode, rate, c["rig_id"])
    require(c.keys() == expected.keys(), "incomplete or unknown conditions")
    for key, value in expected.items():
        require(type(c[key]) is type(value) and c[key] == value, "unsupported condition " + key)
    require(type(run["stop_us"]) is int and run["stop_us"] >= END, "incomplete window")


def observations(run, name, hz):
    events = run[name]
    require(isinstance(events, list) and len(events) == (WARM + SECONDS) * hz,
            "incomplete " + name + " observations")
    for i, event in enumerate(events):
        require(isinstance(event, list) and len(event) == 2, "invalid observation")
        t, samples = event
        require(type(t) is int and i * US // hz <= t < (i + 1) * US // hz,
                name + " missed cadence")
        yield t, samples


def score(run):
    hz = MODES[run["conditions"]["mode"]][2]
    draws = []
    for t, samples in observations(run, "source", hz):
        require(decode(samples) == len(draws) + 1, "missing or reordered source marker")
        draws.append(t)
    fresh, ages = [], []
    buckets = [0] * SECONDS
    last_id = -1
    repeats = carry_in = 0
    for t, samples in observations(run, "viewer", hz):
        if samples is None and last_id == -1:
            continue
        number = decode(samples)
        require(1 <= number <= len(draws) and number >= last_id, "invalid marker order")
        age = t - draws[number - 1]
        require(age >= 0, "viewer precedes source")
        if t >= WARM * US:
            if number == last_id:
                repeats += 1
            else:
                carry_in += number <= WARM * hz
                fresh.append(t)
                ages.append(age)
                buckets[t // US - WARM] += 1
        last_id = number
    require(len(fresh) > carry_in, "no fresh measured frames")
    ages.sort()
    gaps = [b - a for a, b in zip([WARM * US] + fresh, fresh + [END])]
    gaps.sort()
    return dict(fresh_frames=len(fresh), fresh_fps=round(len(fresh) / SECONDS, 3),
                min_fresh_per_second=min(buckets), repeats=repeats, carry_in=carry_in,
                unseen_by_end=SECONDS * hz - len(fresh) + carry_in, max_gap_us=gaps[-1],
                gap_p95_us=gaps[(95 * len(gaps) - 1) // 100],
                age_p50_us=ages[(len(ages) - 1) // 2],
                age_p95_us=ages[(95 * len(ages) - 1) // 100], age_max_us=ages[-1])


def compare(bluefin, sunshine):
    validate_metadata(bluefin, STACKS[0])
    validate_metadata(sunshine, STACKS[1])
    require(bluefin["kind"] == sunshine["kind"], "mixed fixture and lab evidence")
    require(bluefin["run_id"] != sunshine["run_id"], "reused run")
    require(bluefin["source"] != sunshine["source"] or bluefin["viewer"] != sunshine["viewer"],
            "identical traces")
    for key, value in bluefin["conditions"].items():
        require(value == sunshine["conditions"][key], "mismatched condition " + key)
    a, b = score(bluefin), score(sunshine)
    public = {k: v for k, v in bluefin["conditions"].items() if k != "rig_id"}
    return {"status": "paired" if bluefin["kind"] == "lab" else "fixture-only",
            "conditions": public, STACKS[0]: a, STACKS[1]: b,
            "bluefin_minus_sunshine": {k: round(a[k] - b[k], 3) for k in a}}


def unique_object(pairs):
    require(len(dict(pairs)) == len(pairs), "duplicate field")
    return dict(pairs)


def read(path, stack):
    require(path, "missing " + stack + " trace")
    try:
        with open(path, "rb") as f:
            data = f.read(4 * 1024 * 1024 + 1)
        require(len(data) <= 4 * 1024 * 1024, "oversized trace")
        return json.loads(data, object_pairs_hook=unique_object)
    except FileNotFoundError:
        raise ValueError("missing " + stack + " trace") from None
    except (OSError, ValueError, RecursionError):
        raise ValueError("unreadable " + stack + " trace") from None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True, dest="command")
    generate = commands.add_parser("source")
    generate.add_argument("mode", choices=MODES)
    generate.add_argument("--frames", type=int, help="short format check only")
    check = commands.add_parser("compare")
    check.add_argument("bluefin", nargs="?")
    check.add_argument("sunshine", nargs="?")
    args = parser.parse_args()
    try:
        if args.command == "source":
            require(stat.S_ISFIFO(os.fstat(sys.stdout.fileno()).st_mode),
                    "pipe generated video into the lab player")
            source(args.mode, sys.stdout.buffer, args.frames)
        else:
            if args.bluefin is None and args.sunshine is None:
                raise ValueError("missing bluefin-remote and sunshine-moonlight traces")
            bluefin = read(args.bluefin, STACKS[0])
            sunshine = read(args.sunshine, STACKS[1])
            print(json.dumps(compare(bluefin, sunshine)))
    except ValueError as error:
        print(json.dumps({"status": "blocked", "reason": str(error)}), file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
