#!/usr/bin/env python3
"""Dry tests of tools/third-party/notices.py (#1341): licence expressions and the choice of licence texts."""
import importlib.util
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("notices", Path(__file__).with_name("notices.py"))
notices = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notices)


def package(directory, name, files=(), repository=None):
    path = Path(directory) / name
    path.mkdir()
    (path / "Cargo.toml").write_text("")
    for file, text in files:
        (path / file).parent.mkdir(parents=True, exist_ok=True)
        (path / file).write_bytes(text)
    return {"name": name, "version": "1.0.0", "manifest_path": str(path / "Cargo.toml"), "repository": repository}


class LicenceIds(unittest.TestCase):
    def test_spdx_operators_and_legacy_slash(self):
        self.assertEqual(notices.license_ids("Apache-2.0 WITH LLVM-exception OR (MIT AND Zlib)"),
                         {"Apache-2.0", "LLVM-exception", "MIT", "Zlib"})
        self.assertEqual(notices.license_ids("MIT/Apache-2.0"), {"MIT", "Apache-2.0"})
        self.assertEqual(notices.license_ids(None), set())


class CrateTexts(unittest.TestCase):
    def test_root_licence_files_byte_for_byte_and_named_extras(self):
        with tempfile.TemporaryDirectory() as directory:
            crate = package(directory, "c", [("LICENSE-MIT", b"mit\r\n"), ("README.md", b"no"),
                                             ("vendor/LICENSE", b"c code")])
            texts, problems = notices.crate_texts(crate, {"files": ["vendor/LICENSE"]}, {})
            self.assertEqual(problems, [])
            self.assertEqual([text for _, text in texts], [b"mit\r\n", b"c code"])

    def test_a_crate_without_text_or_with_a_missing_extra_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            crate = package(directory, "bare")
            _, problems = notices.crate_texts(crate, {"files": ["LICENSE.txt"]}, {})
            self.assertEqual(len(problems), 2)
            self.assertIn("missing", problems[0])
            self.assertIn("no licence text", problems[1])

    def test_texts_from_a_crate_of_the_same_repository(self):
        with tempfile.TemporaryDirectory() as directory:
            source = package(directory, "base", [("LICENSE", b"bsd")], "https://example.org/r")
            crate = package(directory, "child", repository="https://example.org/r")
            texts, problems = notices.crate_texts(crate, {"texts_from": "base"}, {"base": source})
            self.assertEqual(problems, [])
            self.assertEqual(texts, [("child 1.0.0, the texts of base 1.0.0: LICENSE", b"bsd")])
            other = package(directory, "stranger", repository="https://example.org/other")
            _, problems = notices.crate_texts(other, {"texts_from": "base"}, {"base": source})
            self.assertIn("another repository", problems[0])
            _, problems = notices.crate_texts(crate, {"texts_from": "gone"}, {"base": source})
            self.assertIn("not a linked crate", problems[0])

    def test_upstream_texts_are_checked_by_sha256_and_must_exist(self):
        with tempfile.TemporaryDirectory() as directory:
            crate = package(directory, "sys", [("LICENSE", b"top")])
            text = Path(directory) / "upstream-LICENSE"
            text.write_bytes(b"bsd")
            item = {"text": str(text), "path": "third_party/x/LICENSE", "url": "https://example.org/x",
                    "sha256": notices.hashlib.sha256(b"bsd").hexdigest()}
            texts, problems = notices.crate_texts(crate, {"upstream_texts": [item]}, {})
            self.assertEqual(problems, [])
            self.assertEqual(texts[-1][1], b"bsd")
            text.write_bytes(b"substituted")
            _, problems = notices.crate_texts(crate, {"upstream_texts": [item]}, {})
            self.assertIn("sha256", problems[0])
            text.unlink()
            _, problems = notices.crate_texts(crate, {"upstream_texts": [item]}, {})
            self.assertIn("is missing", problems[0])


if __name__ == "__main__":
    unittest.main()
