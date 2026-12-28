"""Exercise interactive headless enrollment with disposable local responses."""
import contextlib
import io
import runpy
import unittest
import uuid
from pathlib import Path
from unittest.mock import patch


module = runpy.run_path(str(Path(__file__).with_name("bluefin-link-account.py")))
link = module["link"]


class AccountLink(unittest.TestCase):
    def attempt(self, answers, extra=False):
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
            if action == "listLibraries":
                return {"libraries": [
                    {"folderId": str(uuid.UUID(int=i)), "name": name, "collectionType": kind}
                    for i, name, kind in [(1, "Movies","movies"), (2, "Music","music")]
                ]}
            self.assertEqual((action, data), ("grantLibrary", {
                "endpoint": [1] * 32, "folderId": str(uuid.UUID(int=2))
            }))
            return {"libraryPending": True}

        with contextlib.redirect_stdout(io.StringIO()), patch("builtins.input", side_effect=answers):
            return link(control)

    def test_review_requires_exact_confirmation(self):
        identifier = str(uuid.uuid4())
        for command in ("", "approve", "approve " + str(uuid.uuid4()), "approve " + identifier, "deny " + identifier):
            requests = []
            def control(action, **fields):
                if action == "pendingApprovals":
                    return [{"id": identifier, "details": "\x1b[1m"}]
                requests.append((action, fields))
                return {"id": identifier, "approved": action == "approveRequest"}

            with self.subTest(command=command), contextlib.redirect_stdout(io.StringIO()) as out, patch("builtins.input", return_value=command):
                if command and not command.endswith(identifier):
                    with self.assertRaises(ValueError):
                        module["review"](control)
                else:
                    module["review"](control)
                self.assertNotIn("\x1b", out.getvalue())
                self.assertEqual(requests, [(command.split()[0] + "Request", {"id": identifier})]
                                 if command.endswith(identifier) else [])

    def test_explicit_confirmation(self):
        self.assertTrue(self.attempt(["2", "SHARE"]))
        self.assertEqual(self.calls[-1][0], "grantLibrary")

    def test_no_implicit_approval(self):
        for answers in [[""], ["2", ""], ["2", "LINK"]]:
            self.assertFalse(self.attempt(answers))
            self.assertFalse(any(action == "grantLibrary" for action, _ in self.calls))
        for answers, extra in [(["3"], False), ([], True)]:
            with self.assertRaises(ValueError):
                self.attempt(answers, extra)
            self.assertFalse(any(action == "grantLibrary" for action, _ in self.calls))


if __name__ == "__main__":
    unittest.main()
