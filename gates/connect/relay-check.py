"""Opt-in qualification against the application relay policy and synthetic peers."""
import json
import os
from pathlib import Path
import subprocess
import sys

def run():
    if sys.argv[1:] != ["--use-configured-relays"]:
        sys.exit("Select --use-configured-relays to run live transport tests")
    policy = json.loads(Path("apps/bluefin-universal/mesh-policy.json").read_text())
    if policy["enabled"] is not True or policy["version"] != 1 or not policy["relays"]:
        sys.exit("No configured relay policy")
    opts = ["--locked", "-p", "mesh-connect", "--features", "native-account,mesh-protocols,update-host"]
    test = ["cargo", "test", *opts, "--lib", "--"]
    env = dict(os.environ, BLUEFIN_TEST_RELAY_URL=policy["relays"][0],
               BLUEFIN_MESH_PROBE_APPROVED_RELAYS=json.dumps(policy["relays"]))
    build = subprocess.check_output(["cargo", "build", *opts, "--example", "relay-check",
                                     "--message-format=json-render-diagnostics"], text=True)
    listener, = [event["executable"] for event in map(json.loads, build.splitlines())
                 if event.get("executable") and event["target"]["name"] == "relay-check"]
    pair = subprocess.run([*test, "--ignored", "--test-threads=1",
                    "live_manual_code_resolves_the_saved_relay_only_invitation",
                    "saved_peer_invitation_connects_after_late_relay_registration"], env=env, check=True,
                    text=True, stdout=subprocess.PIPE)
    if "2 passed" not in pair.stdout:
        sys.exit("Missing live enrollment evidence")
    print(pair.stdout, flush=True)
    with subprocess.Popen([listener], env=env, stdout=subprocess.PIPE, text=True) as host:
        try:
            address = json.loads(host.stdout.readline(8192))
            if address["direct_addresses"] or set(address["relay_urls"]) != set(policy["relays"]):
                sys.exit("Unexpected fixture routes")
            env["BLUEFIN_MESH_PROBE_SERVER_ADDRESS"] = json.dumps(address)
            result = subprocess.run([*test, "--ignored", "--nocapture", "live_relay_only_pinned_pq_handshake"],
                                    env=env, check=True, text=True, capture_output=True, timeout=60)
            if "1 passed" not in result.stdout or "network_change=same_channel_live" not in result.stderr:
                sys.exit("Missing live channel evidence")
            if host.wait(timeout=12):
                sys.exit("Listener failed")
            print("Verified relay-only PQ handshake and same-channel network change")
        finally:
            if host.poll() is None:
                host.kill()

if __name__ == "__main__":
    run()
