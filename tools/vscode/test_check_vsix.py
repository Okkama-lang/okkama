#!/usr/bin/env python3
"""Tests of tools/vscode/check-vsix.py (#1398): a VSIX laid out from the source passes; each defect it guards
against fails with its own message.

    python3 tools/vscode/test_check_vsix.py
"""

import importlib.util
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("check_vsix", HERE / "check-vsix.py")
check_vsix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_vsix)
SOURCE = check_vsix.ROOT / "vscode-okkama"


def manifest(version, publisher="Okkama-lang", ident="okkama-vscode"):
    return (f'<?xml version="1.0" encoding="utf-8"?><PackageManifest Version="2.0.0"><Metadata>'
            f'<Identity Language="en-US" Id="{ident}" Version="{version}" Publisher="{publisher}" />'
            f'</Metadata></PackageManifest>').encode()


class CheckVsix(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = Path(self.tmp.name)
        self.package = json.loads((SOURCE / "package.json").read_text(encoding="utf-8"))
        self.version = self.package["version"]
        lock = json.loads((SOURCE / "package-lock.json").read_text(encoding="utf-8"))
        # What vsce lays out: the manifest, the copied sources, each production package with its licence.
        self.entries = {"[Content_Types].xml": b"<Types/>", "extension.vsixmanifest": manifest(self.version)}
        for src, dst in check_vsix.COPIED.items():
            self.entries[f"extension/{dst}"] = (SOURCE / src).read_bytes()
        for key, entry in lock["packages"].items():
            if key.startswith("node_modules/") and not entry.get("dev"):
                name = key[len("node_modules/"):]
                meta = {"name": name, "version": entry["version"], "license": entry.get("license")}
                self.entries[f"extension/{key}/package.json"] = json.dumps(meta).encode()
                self.entries[f"extension/{key}/LICENSE"] = b"licence text"
                self.entries[f"extension/{key}/index.js"] = b""

    def tearDown(self):
        self.tmp.cleanup()

    def run_check(self, entries=None, **previous):
        path = self.dir / "x.vsix"
        with zipfile.ZipFile(path, "w") as archive:
            for name, data in (self.entries if entries is None else entries).items():
                archive.writestr(name, data)
        failures, _ = check_vsix.check(path, SOURCE, **previous)
        return failures

    def assert_fails(self, entries, needle, **previous):
        failures = self.run_check(entries, **previous)
        self.assertTrue(any(needle in f for f in failures), f"{needle!r} not in {failures}")

    def test_a_vsix_laid_out_from_the_source_passes(self):
        self.assertEqual(self.run_check(), [])

    def test_the_identity_and_version_are_the_sources(self):
        entries = dict(self.entries, **{"extension.vsixmanifest": manifest("0.0.1")})
        self.assert_fails(entries, "vsixmanifest identity")
        entries = dict(self.entries, **{"extension.vsixmanifest": manifest(self.version, publisher="local")})
        self.assert_fails(entries, "vsixmanifest identity")

    def test_the_grammar_and_client_are_the_sources_bytes(self):
        entries = dict(self.entries)
        entries["extension/syntaxes/okkama.tmLanguage.json"] += b" "
        self.assert_fails(entries, "okkama.tmLanguage.json differs")
        entries = {k: v for k, v in self.entries.items() if k != "extension/extension.js"}
        self.assert_fails(entries, "extension/extension.js is missing")

    def test_the_template_language_ships_with_its_grammar_and_configuration(self):
        for name in ("syntaxes/okkama-template.tmLanguage.json", "template-language-configuration.json"):
            entries = dict(self.entries)
            entries[f"extension/{name}"] += b" "
            self.assert_fails(entries, f"{name} differs")
            entries = {k: v for k, v in self.entries.items() if k != f"extension/{name}"}
            self.assert_fails(entries, f"extension/{name} is missing")
        package = json.loads(self.entries["extension/package.json"])
        package["contributes"]["grammars"] = [g for g in package["contributes"]["grammars"]
                                              if g["scopeName"] != "text.html.okkama-tok"]
        entries = dict(self.entries, **{"extension/package.json": json.dumps(package).encode()})
        self.assert_fails(entries, "the grammar text.html.okkama-tok is not contributed")
        package["contributes"]["languages"] = [l for l in package["contributes"]["languages"]
                                               if l["id"] != "okkama-template"]
        entries = dict(self.entries, **{"extension/package.json": json.dumps(package).encode()})
        self.assert_fails(entries, "the language okkama-template with .tok files is not contributed")

    def test_capability_snippets_ship_unchanged(self):
        entries = dict(self.entries)
        entries["extension/capabilities.code-snippets"] += b" "
        self.assert_fails(entries, "capabilities.code-snippets differs")

    def test_the_licence_ships(self):
        entries = {k: v for k, v in self.entries.items() if k != "extension/LICENSE.txt"}
        self.assert_fails(entries, "LICENSE.txt is missing")

    def test_bundled_packages_are_the_locked_production_ones_with_their_licences(self):
        entries = {k: v for k, v in self.entries.items() if not k.startswith("extension/node_modules/semver/")}
        self.assert_fails(entries, "semver is not bundled")
        entries = dict(self.entries)
        entries["extension/node_modules/vscode-textmate/package.json"] = json.dumps(
            {"name": "vscode-textmate", "version": "9.3.2", "license": "MIT"}).encode()
        self.assert_fails(entries, "vscode-textmate is not a locked production package")
        entries = {k: v for k, v in self.entries.items() if k != "extension/node_modules/minimatch/LICENSE"}
        self.assert_fails(entries, "minimatch carries no licence text")
        entries = dict(self.entries)
        entries["extension/node_modules/semver/package.json"] = json.dumps(
            {"name": "semver", "version": "0.0.1", "license": "ISC"}).encode()
        self.assert_fails(entries, "semver 0.0.1 bundled")
        entries = dict(self.entries)
        entries["extension/node_modules/semver/package.json"] = json.dumps(
            {"name": "semver", "version": json.loads(self.entries["extension/node_modules/semver/package.json"])
             ["version"], "license": "GPL-2.0"}).encode()
        self.assert_fails(entries, "semver has licence 'GPL-2.0'")

    def test_tests_do_not_ship(self):
        entries = dict(self.entries, **{"extension/t/grammar.t": b""})
        self.assert_fails(entries, "unexpected file extension/t/grammar.t")

    def test_the_version_permits_an_upgrade_from_the_previous_release(self):
        previous = self.dir / "previous.json"
        major, minor, patch = (int(p) for p in self.version.split("."))
        previous.write_text(json.dumps({"version": self.version}))
        self.assertEqual(self.run_check(previous_package=previous, previous_changed=False), [])
        self.assert_fails(None, "keeps its version", previous_package=previous, previous_changed=True)
        previous.write_text(json.dumps({"version": f"{major}.{minor}.{patch + 1}"}))
        self.assert_fails(None, "is older than the previous release's", previous_package=previous,
                          previous_changed=True)
        previous.write_text(json.dumps({"version": f"{major}.{minor - 1 if minor else 0}.{patch}"
                                        if minor else f"{max(major - 1, 0)}.9.9"}))
        self.assertEqual(self.run_check(previous_package=previous, previous_changed=True), [])


if __name__ == "__main__":
    unittest.main()
