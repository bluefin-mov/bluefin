import contextlib
import io
import json
from pathlib import Path
import runpy
from subprocess import CompletedProcess
import unittest
from unittest.mock import patch
import extended


class ExtendedQualification(unittest.TestCase):
    def test_inventory_requires_exactly_one_of_every_ignored_case(self):
        names = list(extended.LOCAL) + list(extended.LIVE)
        listing = "".join(f"{name}: test\n" for name in names)
        with contextlib.redirect_stdout(io.StringIO()):
            extended.inventory(listing)
        for wrong in (listing + "new_case: test\n", listing + names[0] + ": test\n",
                      listing.split("\n", 1)[1], listing.replace(names[1], "renamed")):
            with self.assertRaises(SystemExit):
                extended.inventory(wrong)

    def test_relay_gate_requires_each_relay_before_combined_success(self):
        gate = runpy.run_path(str(Path(__file__).with_name("relay-check.py")))
        self.assertEqual({gate["MANUAL"], gate["LATE"], gate["HANDSHAKE"]}, set(extended.LIVE))
        a, b = "https://a.invalid/", "https://b.invalid/"
        policy = json.dumps({"enabled": True, "version": 1, "relays": [a, b]})
        build = json.dumps({"executable": "fixture", "target": {"name": "relay-check"}})
        passed = "test result: ok. {} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"
        with (patch("sys.argv", ["relay-check.py", "--use-configured-relays"]),
              patch.dict("os.environ", {}, clear=True), patch.object(Path, "read_text", return_value=policy),
              patch("subprocess.check_output", return_value=build),
              patch("subprocess.run") as cargo, patch("subprocess.Popen") as listener,
              contextlib.redirect_stdout(io.StringIO())):
            host = listener.return_value.__enter__.return_value
            host.wait.return_value = 0
            host.stdout.readline.side_effect = [
                json.dumps({"relay_urls": urls, "direct_addresses": []}) for urls in ([a], [b], [a, b])
            ]
            cargo.side_effect = [
                CompletedProcess([], 0, passed.format(n), "mesh_relay_probe transport=relay_only pq_handshake=ok "
                                 "quic_group=X25519MLKEM768 network_change=same_channel_live")
                for n in (2, 1, 2, 1, 1, 1)
            ]
            gate["run"]()
        calls = cargo.call_args_list
        self.assertTrue(all("--exact" in c.args[0] for c in calls))
        policies = [json.loads(c.kwargs["env"]["BLUEFIN_MESH_PROBE_APPROVED_RELAYS"]) for c in calls]
        self.assertEqual(policies, [[a], [a], [b], [b], [a, b], [a, b]])
        late = [c.kwargs["env"]["BLUEFIN_TEST_RELAY_URL"] for c in calls if gate["LATE"] in c.args[0]]
        self.assertEqual(late, [a, b])

    def test_filter_must_have_run_one_successful_case(self):
        passed = "test result: ok. 1 passed; 0 failed; 0 ignored; 2 filtered out\n"
        extended.require_pass("example", passed)
        for wrong in ("", passed.replace("1 passed", "0 passed"), passed * 2,
                      passed.replace("0 failed", "1 failed"), passed.replace("0 ignored", "1 ignored")):
            with self.assertRaises(SystemExit):
                extended.require_pass("example", wrong)


if __name__ == "__main__":
    unittest.main()
