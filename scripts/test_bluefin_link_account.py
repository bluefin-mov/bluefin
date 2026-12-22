"""Exercise interactive headless enrollment with disposable local responses."""
import contextlib
import io
import runpy
import unittest
from pathlib import Path
from unittest.mock import patch


link = runpy.run_path(str(Path(__file__).with_name("bluefin-link-account.py")))["link"]


class AccountLink(unittest.TestCase):
    def attempt(self, confirmation, extra=False):
        contacted = []
        self.calls = []

        def control(action, **data):
            self.calls.append((action, data))
            if action == "status":
                return {"peers": list(contacted)}
            if action == "issue":
                contacted.append({"endpoint_id": [1] * 32})
                if extra:
                    contacted.append({"endpoint_id": [2] * 32})
                return {"code": "fixture"}
            if action == "accountLinks":
                return {"profiles": [
                    {"endpoint": p["endpoint_id"], "owner": False, "account": "profile"}
                    for p in contacted
                ]}
            self.assertEqual((action, data), ("linkAccount", {"account": "profile"}))
            return {"linked": True}

        with contextlib.redirect_stdout(io.StringIO()), patch("builtins.input", return_value=confirmation):
            link(control)

    def test_explicit_confirmation(self):
        self.attempt("LINK")
        self.assertEqual(self.calls[-1][0], "linkAccount")

    def test_no_implicit_approval(self):
        for approval, extra in [("", False), ("LINK", True)]:
            with self.assertRaises(ValueError):
                self.attempt(approval, extra)
            self.assertTrue(all(action != "linkAccount" for action, _ in self.calls))


if __name__ == "__main__":
    unittest.main()
