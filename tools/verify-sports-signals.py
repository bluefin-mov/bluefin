#!/usr/bin/env python3
"""Publish short-lived decode observations for personally authorized OTA tuners."""

import argparse
from datetime import datetime
import http.client
import io
import ipaddress
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit
import xml.etree.ElementTree as ET

FRESH = 180
MAX_PROBES = 8
MAX_SAMPLE = 8 * 1024 * 1024
LAN = tuple(map(ipaddress.ip_network, ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")))


def local_file(path, limit):
    if not path.is_file():
        raise ValueError
    with path.open("rb") as source:
        data = source.read(limit + 1)
    if len(data) > limit:
        raise ValueError
    return data.decode("utf-8-sig")


def endpoint(url):
    # Only the operator map provides URLs. No DNS, environment proxy,
    # userinfo, query strings, fragments or HTTP redirect handling.
    if len(url) > 2048 or not re.fullmatch(r"http://[0-9.]+(?::[0-9]+)?/[A-Za-z0-9._~/-]+", url):
        raise ValueError
    parts = urlsplit(url)
    address = ipaddress.IPv4Address(parts.hostname)
    if parts.port == 0 or not any(address in network for network in LAN):
        raise ValueError
    return parts


def stations(path, selected):
    rows = json.loads(local_file(path, 256 * 1024))
    if not isinstance(rows, list) or not rows:
        raise ValueError
    result, numbers = {}, set()
    for row in rows:
        station = row["station_id"]
        number = row["channel_number"]
        name = row["channel_name"]
        if any(not isinstance(v, str) or not v.strip() or len(v) > 256
               for v in (station, number, name)):
            raise ValueError
        if station in result or number in numbers:
            raise ValueError
        numbers.add(number)
        endpoint(row["url"])
        result[station] = row
    if selected is not None:
        return {selected: result[selected]}
    return result


def timestamp(value):
    if not re.fullmatch(r"[0-9]{14} [+-][0-9]{4}", value):
        raise ValueError
    return int(datetime.strptime(value, "%Y%m%d%H%M%S %z").timestamp())


def current(guide, mapping, now):
    text = local_file(guide, 64 * 1024 * 1024)
    if "<!ENTITY" in text or "\x00" in text:
        raise ValueError
    # Parse the whole guide before touching the tuner. An overlapping
    # listing, even a non-sports one, makes this channel ambiguous.
    rows, seen = {}, set()
    depth = 0
    for event, node in ET.iterparse(io.StringIO(text), events=("start", "end")):
        if event == "start":
            depth += 1
            if depth > 32 or (depth == 1 and node.tag != "tv"):
                raise ValueError
            continue
        depth -= 1
        if depth != 1:
            continue
        station = node.get("channel")
        if node.tag == "programme" and station in mapping:
            start = timestamp(node.attrib["start"])
            end = timestamp(node.attrib["stop"])
            if start >= end:
                raise ValueError
            if start <= now < end:
                channel = mapping[station]
                title = node.findtext("title") or ""
                labels = [channel["channel_name"], title, node.findtext("sub-title") or ""]
                pending = any(marker in label.lower() for label in labels
                              for marker in ("checking for signal", "signal unavailable"))
                sports = any((c.text or "").strip().casefold() in {"sport", "sports"}
                             for c in node.findall("category"))
                if station in seen:
                    rows.pop(station, None)
                elif sports and title.strip() and len(title) <= 1024 and not pending:
                    rows[station] = dict(channel_number=channel["channel_number"],
                                         channel_name=channel["channel_name"],
                                         program_title=title, start=start, end=end)
                seen.add(station)
        node.clear()
    if len(rows) > MAX_PROBES:
        raise ValueError
    return rows


def sample(url):
    parts = endpoint(url)
    connection = http.client.HTTPConnection(parts.hostname, parts.port, timeout=3)
    try:
        connection.request("GET", parts.path, headers={"Accept": "video/mp2t"})
        with connection.getresponse() as response:
            if response.status != 200:
                return b""
            data = bytearray()
            stop = time.monotonic() + 4
            while len(data) < MAX_SAMPLE and time.monotonic() < stop:
                block = response.read1(min(65536, MAX_SAMPLE - len(data)))
                if not block:
                    break
                data.extend(block)
            # End at a transport packet boundary on continuous feeds.
            return data[:len(data) // 188 * 188]
    finally:
        connection.close()


def decoded(data):
    if len(data) < 188 * 5 or any(data[i] != 0x47 for i in range(0, len(data), 188)):
        return False
    # Force a TS demuxer and pipe-only protocols. framecrc gives one record
    # per decoded raw video or PCM packet, even when the audio is silent.
    # Live samples can start before a keyframe and end within a frame.
    # Bound by sample size and time. A per-stream cap would stop BOTH
    # decoders as soon as the audio reached its quota.
    command = [
        "ffmpeg", "-nostdin", "-v", "error", "-threads", "1",
        "-protocol_whitelist", "pipe", "-f", "mpegts", "-i", "pipe:0",
        "-map", "0:v:0", "-map", "0:a:0", "-vf", "scale=16:16",
        "-fps_mode", "passthrough", "-threads:v", "1",
        "-c:v", "rawvideo", "-c:a", "pcm_s16le",
        "-ac", "1", "-f", "framecrc", "pipe:1",
    ]
    result = subprocess.run(command, input=data, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, timeout=6,
                            env={k: v for k, v in os.environ.items() if k != "FFREPORT"})
    frames = [set(), set()]
    for line in result.stdout.splitlines():
        if line.startswith((b"0,", b"1,")):
            index, _, pts, _, size, *_ = line.split(b",")
            if int(size) > 0:
                frames[int(index)].add(int(pts))
    return result.returncode == 0 and all(len(stream) >= 4 for stream in frames)


def probe(url):
    # A hard deadline also bounds a peer that trickles headers or body
    # indefinitely. The URL stays off the command line and out of FFmpeg.
    try:
        result = subprocess.run([sys.executable, "-I", __file__, "--sample"],
                                input=url.encode("ascii"), stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, timeout=9)
        return result.returncode == 0 and decoded(result.stdout)
    except (ValueError, OSError, subprocess.TimeoutExpired):
        return False


def publish(path, entries):
    now = int(time.time())
    fresh = [row for row in entries if 0 <= now - row["checked"] < FRESH and now < row["end"]]
    payload = json.dumps(dict(schema=1, generated_at=now, entries=fresh)).encode()
    fd, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as out:
            out.write(payload)
            out.flush()
            os.fsync(out.fileno())
        os.replace(name, path)
    finally:
        Path(name).unlink(missing_ok=True)
    return len(fresh)


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stations", required=True, type=Path, help="private JSON station map")
    parser.add_argument("--guide", required=True, type=Path, help="local UTF-8 XMLTV file")
    parser.add_argument("--output", required=True, type=Path, help="absolute private snapshot path")
    parser.add_argument("--station", help="only probe this exact XMLTV station ID")
    args = parser.parse_args(argv)
    output = args.output
    try:
        if (not output.is_absolute() or output.is_symlink()
                or output.resolve() in (args.guide.resolve(), args.stations.resolve())):
            raise ValueError
        entries = []
        try:
            mapping = stations(args.stations, args.station)
            rows = current(args.guide, mapping, int(time.time()))
            for station, row in rows.items():
                before = int(time.time())
                if row["start"] <= before < row["end"] and probe(mapping[station]["url"]):
                    checked = int(time.time())
                    if before <= checked < row["end"]:
                        entries.append(dict(row, checked=checked, audio_video_decoded=True))
        except (OSError, ValueError, KeyError, TypeError, ET.ParseError, OverflowError, RecursionError):
            publish(output, [])
            print("Invalid station map or guide. Snapshot cleared.", file=sys.stderr)
            return 2
        count = publish(output, entries)
        print(f"Verified {count} of {len(rows)} current sports broadcasts.")
        return 0 if count == len(rows) else 1
    except (OSError, ValueError):
        print("Cannot write private snapshot. Check the output path.", file=sys.stderr)
        return 2


if __name__ == "__main__":
    if sys.argv[1:] == ["--sample"]:
        try:
            sys.stdout.buffer.write(sample(sys.stdin.buffer.read(2049).decode("ascii")))
        except (OSError, ValueError, http.client.HTTPException):
            sys.exit(1)
    else:
        sys.exit(main(sys.argv[1:]))
