"""Inventory all ignored native Connect cases and run explicitly selected tiers."""
import argparse
from collections import Counter
import os
from pathlib import Path
import subprocess
import tempfile

CARGO = ["cargo", "test", "--locked", "-p", "mesh-connect"]
NATIVE = ["--features", "native-account,mesh-protocols,update-host"]
# Each value identifies the test executable. Keep timings serial and the JSON
# microbenchmark in the release profile so it cannot be mistaken for network IO.
LOCAL = {
    "wildcard_listener_waits_for_real_routes_before_publishing": "installation_interface",
    "paired_device_recovers_after_port_change_without_implicit_sharing": "device_lan_recovery",
    "native::rooms::linked_tests::linked_screen_protected_paced_video_and_reverse_input": "lib",
    "native::rooms::tests::game_room_loopback_latency": "lib",
    "response_part_runtime": "response_parts",
}
LIVE = {
    "native::device_link::peer_relay_tests::saved_peer_invitation_connects_after_late_relay_registration": "lib",
    "native::device_link::manual::tests::live_manual_code_resolves_the_saved_relay_only_invitation": "lib",
    "native::relay_probe_tests::live_relay_only_pinned_pq_handshake": "lib",
}


def inventory(output):
    found = Counter(line.removesuffix(": test") for line in output.splitlines() if line.endswith(": test"))
    expected = Counter((LOCAL | LIVE).keys())
    if found != expected:
        raise SystemExit(f"Ignored test inventory changed. Missing {expected - found}, additional {found - expected}")
    for name in sorted(found):
        print("relay" if name in LIVE else "local", name, flush=True)


def require_pass(name, output):
    # cargo returns zero even when the filter matches no tests.
    results = [line for line in output.splitlines() if line.startswith("test result:")]
    if len(results) != 1 or not results[0].startswith("test result: ok. 1 passed; 0 failed; 0 ignored;"):
        raise SystemExit(f"Expected exactly one passing test for {name}")


def run_case(name, target, env):
    command = CARGO + (["--release"] if target == "response_parts" else NATIVE)
    command += ["--lib"] if target == "lib" else ["--test", target]
    command += ["--", "--ignored", "--exact", name, "--nocapture", "--test-threads=1"]
    print(f"Running {name}", flush=True)
    result = subprocess.run(command, env=env, text=True, stdout=subprocess.PIPE)
    print(result.stdout, flush=True)
    result.check_returncode()
    require_pass(name, result.stdout)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tier", choices=("inventory", "local", "relay", "all"))
    tier = parser.parse_args().tier
    listing = subprocess.check_output(CARGO + NATIVE + ["--lib", "--tests", "--", "--ignored",
                                                       "--list", "--format", "terse"], text=True)
    inventory(listing)
    if tier in ("all", "relay"):
        for key in ("BLUEFIN_TEST_RELAY_URL", "BLUEFIN_MESH_PROBE_SERVER_ADDRESS",
                    "BLUEFIN_MESH_PROBE_APPROVED_RELAYS"):
            if not os.environ.get(key):
                raise SystemExit(f"{key} must be set for the live tier")
    if tier in ("all", "local"):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "screen.ivf"
            subprocess.run([os.environ.get("BLUEFIN_TEST_FFMPEG", "ffmpeg"), "-v", "error",
                            "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=60", "-frames:v", "600",
                            "-an", "-c:v", "libvpx", "-threads", "4", "-deadline", "realtime",
                            "-g", "60", "-b:v", "4M", "-f", "ivf", str(path)], check=True)
            env = dict(os.environ, BLUEFIN_IVF=str(path))
            for name, target in LOCAL.items():
                run_case(name, target, env)
    if tier in ("all", "relay"):
        for name, target in LIVE.items():
            run_case(name, target, os.environ)
    print(f"Completed {tier} tier", flush=True)


if __name__ == "__main__":
    main()
