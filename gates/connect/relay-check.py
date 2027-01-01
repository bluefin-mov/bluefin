"""Opt-in qualification against the application relay policy and synthetic peers."""
import json
import os
from pathlib import Path
import subprocess
import sys

MANUAL = "native::device_link::manual::tests::live_manual_code_resolves_the_saved_relay_only_invitation"
LATE = "native::device_link::peer_relay_tests::saved_peer_invitation_connects_after_late_relay_registration"
HANDSHAKE = "native::relay_probe_tests::live_relay_only_pinned_pq_handshake"


def require_passed(result, count):
    summaries = [line for line in result.stdout.splitlines() if line.startswith("test result:")]
    if len(summaries) != 1 or not summaries[0].startswith(f"test result: ok. {count} passed; 0 failed; 0 ignored;"):
        sys.exit("Missing live relay test evidence")


def run():
    if sys.argv[1:] != ["--use-configured-relays"]:
        sys.exit("Select --use-configured-relays to run live transport tests")
    policy = json.loads(Path("apps/bluefin-universal/mesh-policy.json").read_text())
    relays = policy["relays"]
    if (policy["enabled"] is not True or type(policy["version"]) is not int or policy["version"] != 1
            or not isinstance(relays, list) or not 1 <= len(relays) <= 2
            or not all(isinstance(url, str) and url for url in relays) or len(set(relays)) != len(relays)):
        sys.exit("No configured relay policy")
    opts = ["--locked", "-p", "mesh-connect", "--features", "native-account,mesh-protocols,update-host"]
    test = ["cargo", "test", *opts, "--lib", "--", "--ignored", "--exact", "--test-threads=1"]
    build = subprocess.check_output(["cargo", "build", *opts, "--example", "relay-check",
                                     "--message-format=json-render-diagnostics"], text=True)
    listener, = [event["executable"] for event in map(json.loads, build.splitlines())
                 if event.get("executable") and event["target"]["name"] == "relay-check"]
    # A successful route through one relay cannot qualify the others.
    for index, relay in enumerate(relays, 1):
        print(f"Checking isolated relay {index}/{len(relays)}", flush=True)
        check_routes(test, listener, [relay])
    if len(relays) > 1:
        print("Checking combined relay policy", flush=True)
        check_routes(test, listener, relays)


def check_routes(test, listener, relays):
    env = dict(os.environ, BLUEFIN_MESH_PROBE_APPROVED_RELAYS=json.dumps(relays))
    cases = [MANUAL]
    if len(relays) == 1:
        env["BLUEFIN_TEST_RELAY_URL"] = relays[0]
        cases.append(LATE)
    pair = subprocess.run([*test, *cases], env=env, check=True, text=True, stdout=subprocess.PIPE)
    require_passed(pair, len(cases))
    print(pair.stdout, flush=True)
    with subprocess.Popen([listener], env=env, stdout=subprocess.PIPE, text=True) as host:
        try:
            address = json.loads(host.stdout.readline(8192))
            if address["direct_addresses"] != [] or address["relay_urls"] != sorted(relays):
                sys.exit("Unexpected fixture routes")
            env["BLUEFIN_MESH_PROBE_SERVER_ADDRESS"] = json.dumps(address)
            result = subprocess.run([*test, "--nocapture", HANDSHAKE],
                                    env=env, check=True, text=True, capture_output=True, timeout=60)
            require_passed(result, 1)
            expected = {"mesh_relay_probe", "transport=relay_only", "pq_handshake=ok",
                        "quic_group=X25519MLKEM768", "network_change=same_channel_live"}
            if not any(expected.issubset(line.split()) for line in result.stderr.splitlines()):
                sys.exit("Missing negotiated group or live channel evidence")
            if host.wait(timeout=12):
                sys.exit("Listener failed")
            print("Verified relay-only PQ handshake and same-channel network change")
        finally:
            if host.poll() is None:
                host.kill()

if __name__ == "__main__":
    run()
