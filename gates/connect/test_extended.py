import contextlib
import io
import unittest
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

    def test_filter_must_have_run_one_successful_case(self):
        passed = "test result: ok. 1 passed; 0 failed; 0 ignored; 2 filtered out\n"
        extended.require_pass("example", passed)
        for wrong in ("", passed.replace("1 passed", "0 passed"), passed * 2,
                      passed.replace("0 failed", "1 failed"), passed.replace("0 ignored", "1 ignored")):
            with self.assertRaises(SystemExit):
                extended.require_pass("example", wrong)


if __name__ == "__main__":
    unittest.main()
