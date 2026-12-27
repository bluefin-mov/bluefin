"""Offline regression checks for the static player notice generator."""
from io import BytesIO
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

notices = runpy.run_path(str(Path(__file__).resolve().parents[1] / "site/rust-notices.py"))
generate = notices["generate"]
collect = notices["collect"]
EXPECTED = {
    "binary-merge v0.1.2": ("MIT OR Apache-2.0", "Apache-2.0"),
    "genawaiter v0.99.1": ("MIT", "MIT template only"),
    "genawaiter-macro v0.99.1": ("MIT/Apache-2.0", "Apache-2.0"),
    "hexf-parse v0.2.1": ("CC0-1.0", "CC0-1.0"),
    "inplace-vec-builder v0.1.1": ("MIT OR Apache-2.0", "Apache-2.0"),
    "pharos v0.5.3": ("Unlicense", "Unlicense"),
    "seahash v4.1.0": ("MIT", "MIT upstream text from immediate successor"),
}


class RustNotices(unittest.TestCase):
    def test_report_from_locked_archives(self):
        report = notices["REPORT"].read_bytes()
        with patch.dict(generate.__globals__, urlopen=self.fail):
            self.assertEqual(generate(report), report)
        header, *sections = report.split(notices["SEPARATOR"])
        origins = {}
        bodies = []
        for section in sections:
            sources, _, data = section.partition(b"\n\n")
            bodies.append(data.removesuffix(b"\n"))
            for source in sources.decode().splitlines():
                origins[source] = bodies[-1]
        self.assertEqual(set(notices["GAPS"]), set(EXPECTED))
        for label, (declaration, kind) in EXPECTED.items():
            with self.subTest(package=label):
                self.assertIn(f"{label} | {declaration} | {kind}\n".encode(), header)
                package = {k: v for k, v in origins.items() if k.startswith(label + " | ")}
                line, = [k for k in package if "Cargo.toml.orig (declaration only)" in k]
                self.assertRegex(line, r"https://\S+ @ [0-9a-f]{40}$")
                self.assertEqual(package[line], f'license = "{declaration}"'.encode())
                if label == "seahash v4.1.0":
                    url, digest = notices["SEAHASH_LICENSE"]
                    text = package[f"{label} | upstream LICENSE added immediately after release | {url}"]
                    self.assertNotIn(b"<copyright holders>", text)
                    self.assertNotIn(b"Copyright", text)
                    self.assertEqual(len(package), 2)
                else:
                    url, digest = notices["STANDARD"][kind.split()[0]]
                    text = package[f"{label} | supplemental standard text ({kind}) | {url}"]
                self.assertEqual(notices["sha"](text), digest)
                self.assertEqual(bodies.count(text), 1)
                if label == "genawaiter v0.99.1":
                    self.assertIn(b"Copyright (c) <year> <copyright holders>", text)
                    self.assertEqual(len(package), 2)
                if declaration == "Unlicense":
                    excerpt, = [v for k, v in package.items() if "README.md#license" in k]
                    self.assertEqual(excerpt, b"## License\n\n[Unlicence](https://unlicense.org/)\n")

    def test_review_required_if_package_evidence_changes(self):
        label = "pharos v0.5.3"
        license_id, pin = notices["GAPS"][label]
        files = dict(notices["registry_files"]("pharos-0.5.3", pin))
        for key, value, error in [
            ("README.md", b"## License\n\nMissing link", "README license link"),
            ("Cargo.toml.orig", b'license = "MIT"', "license declaration"),
            ("LICENSE", b"New standalone file", "notice coverage"),
        ]:
            with self.subTest(file=key), patch.dict(files, {key: value}), \
                    patch.dict(collect.__globals__, registry_files=lambda *_: files):
                with self.assertRaisesRegex(ValueError, error):
                    list(collect(label, license_id, pin, {}, False))
        with patch.dict(collect.__globals__, registry_files=lambda *_: files):
            with self.assertRaisesRegex(ValueError, "notice coverage"):
                list(collect(label, license_id, "0" * 64, {}, False))
            files["src/lib.rs"] = b"// Copyright 2000 Example\n"
            self.assertIn(("src/lib.rs (source comment)", b"// Copyright 2000 Example"),
                          list(collect(label, license_id, pin, {}, False)))

    def test_pinned_text_failure_modes(self):
        read = notices["pinned_text"]
        url, digest = notices["STANDARD"]["MIT"]
        with patch.dict(read.__globals__, urlopen=self.fail):
            with self.assertRaisesRegex(ValueError, "Missing or changed"):
                read(url, digest, {}, False)
            with self.assertRaisesRegex(ValueError, "Wrong upstream"):
                read(url, digest, {digest: b"changed"}, False)
        cache = {}
        with patch.dict(read.__globals__, urlopen=lambda *a, **kw: BytesIO(b"changed")):
            with self.assertRaisesRegex(ValueError, "Wrong upstream"):
                read(url, digest, cache, True)
        self.assertEqual(cache, {})

    def test_seahash_notice_is_bound_to_the_release_and_upstream_bytes(self):
        label = "seahash v4.1.0"
        license_id, pin = notices["GAPS"][label]
        files = dict(notices["registry_files"]("seahash-4.1.0", pin))
        import json
        files[".cargo_vcs_info.json"] = json.dumps({"git": {"sha1": "0" * 40}}).encode()
        with patch.dict(collect.__globals__, registry_files=lambda *_: files):
            with self.assertRaisesRegex(ValueError, "SeaHash release revision"):
                list(collect(label, license_id, pin, {}, False))
        read = notices["pinned_text"]
        url, digest = notices["SEAHASH_LICENSE"]
        with patch.dict(read.__globals__, urlopen=self.fail):
            with self.assertRaisesRegex(ValueError, "Wrong upstream"):
                read(url, digest, {digest: b"Changed license"}, False)


if __name__ == "__main__":
    unittest.main()
