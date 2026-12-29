"""Evaluate a private, revision-specific integration run. Never authorize a release."""
import argparse
import json
import math
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def number(row, key, *, positive=False, integer=False):
    value = row[key]
    if (type(value) not in (int, float) or not math.isfinite(value)
            or value < 0 or positive and not value > 0 or integer and type(value) is not int):
        raise ValueError(key)
    return value


def count(row, key):
    return number(row, key, integer=True)


def physical(row):
    return row["physical"] is True and row["integrated"] is True


def resume(row):
    return (physical(row) and row["same_item"] is True and row["direct"] is True
            and number(row, "absolute_error_s") <= 1
            and number(row, "window_s") == 8 and number(row, "advanced_s") > 6
            and number(row, "motion_ms", positive=True) > 0 and count(row, "stalls") == 0)


def server(row):
    return (row["profile"] == "release" and row["original_deadlines"] is True
            and row["complete_inventory"] is True and count(row, "workers") >= 3
            and count(row, "passed") == count(row, "selected") >= 180
            and count(row, "failed") == count(row, "skipped") == 0)


def room(row):
    # All samples must describe the same presentation. No mixing the best
    # video result from one variant with room throughput from another.
    return (row["same_quality"] is True and row["steady_state"] is True
            and count(row, "frames") > 0 and 1000 * count(row, "drops") < count(row, "frames")
            and number(row, "gpu_hz") >= number(row, "display_hz", positive=True)
            and number(row, "seek_ms", positive=True) <= number(row, "control_seek_ms", positive=True)
            and number(row, "camera_ms", positive=True) <= number(row, "control_camera_ms", positive=True))


def remote(row):
    return (physical(row) and row["native_capture"] is True and row["hardware_codec"] is True
            and row["physical_network"] is True and row["sustained"] is True
            and number(row, "presented_fps") >= 60
            and number(row, "input_to_photon_ms", positive=True) < 30)


def game(row):
    return (physical(row) and row["concurrent_load"] is True and row["lan"] is True
            and count(row, "ordered") == count(row, "inputs") > 0
            and number(row, "p95_ms", positive=True) < 10)


def library(row):
    return (row["profile"] == "release" and count(row, "titles") >= 10_000
            and row["incremental"] is True and row["artwork"] is True
            and number(row, "frame_ms", positive=True) * 120 <= 1000)


def confirmed(*keys):
    return lambda row: all(row[key] is True for key in keys)


# Different obligations can use the same run but cannot substitute for one another.
CHECKS = {
    "tv_resume": resume,
    "tv_start": lambda r: resume(r) and r["local"] is True and r["cold"] is True and r["motion_ms"] < 500,
    "iphone": lambda r: physical(r) and r["first_frame"] is True and r["seek"] is True and r["resume"] is True,
    "server_concurrent": server,
    "server_loaded": lambda r: server(r) and r["concurrent_workload"] is True,
    "connect_recovery": lambda r: physical(r) and confirmed("relay", "upgrade", "alternate_peer", "revocation", "inheritance")(r),
    "room": room,
    "native_remote": remote,
    "games": game,
    "library": library,
    "identity": confirmed("owner_approved", "production_migrated", "access_preserved", "recovery", "revocation"),
    "cellular_install": lambda r: physical(r) and confirmed("cellular_only", "locked", "owner_approved", "installed_readback")(r),
    "privacy": confirmed("source", "artifacts", "history"),
    "resilience": confirmed("public_site_offline", "relay_replacement", "private_access"),
}


def evaluate(commit, observations):
    if not isinstance(observations, dict) or not observations.keys() <= CHECKS.keys():
        raise ValueError("unexpected obligations")
    result = {}
    for name, check in CHECKS.items():
        rows = observations.get(name, [])
        if not isinstance(rows, list):
            raise ValueError(name)
        state = "open"
        for row in rows:
            if not isinstance(row, dict) or row.get("revision") != commit:
                state = "stale"
                break
            try:
                if row.get("completed") is not True or not check(row):
                    state = "missed"
                    break
                state = "observed"
            except (TypeError, KeyError, ValueError, OverflowError):
                state = "incomplete"
                break
        result[name] = state
    return result


def unique(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate key")
    return obj


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("observations", type=Path)
    args = parser.parse_args()
    git = lambda *a: subprocess.check_output(["git", *a], cwd=ROOT, text=True).strip()
    sha = git("rev-parse", "HEAD")
    if git("status", "--porcelain"):
        sys.exit("Use a clean checkout for qualification.")
    rows = json.loads(args.observations.read_text(), object_pairs_hook=unique)
    states = evaluate(sha, rows)
    # Only the protected verifier can satisfy release provenance. Trial keys,
    # pasted claims or a successful functional suite cannot do so.
    gate = subprocess.run([sys.executable, "-I", "-B", "gates/connect/release.py", sha],
                          cwd=ROOT, stdout=subprocess.DEVNULL)
    states["independent_release"] = "verified" if gate.returncode == 0 else "open"
    if git("rev-parse", "HEAD") != sha or git("status", "--porcelain"):
        sys.exit("Source changed during qualification.")
    print(json.dumps(dict(revision=sha, obligations=states), indent=2))
    if set(states.values()) - {"observed", "verified"}:
        sys.exit(1)


if __name__ == "__main__":
    main()
