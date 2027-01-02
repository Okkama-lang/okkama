#!/usr/bin/env python3
"""Checks a VSIX built from vscode-okkama before it is published (#1398).

    tools/vscode/check-vsix.py OUT.vsix [--source vscode-okkama] [--previous-package FILE --previous-changed yes|no]

The package must be the extension `Okkama-lang.okkama-vscode` at the version of the source's package.json, carry the
source's grammar, client, language configuration, icon, README, CHANGELOG and the repository's LICENSE byte for
byte, bundle exactly the production packages of package-lock.json at their locked versions, each with its licence
text and an allowed licence, and nothing else (no tests, no development packages). With --previous-package (the
package.json of the previous release), the version must not go down, and must go up when the extension's sources
changed since that release, so an installed copy can be upgraded. Exits 1 with every failure listed.
"""

import argparse
import json
import re
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
EXTENSION_ID = "Okkama-lang.okkama-vscode"
# Licences of the npm packages the VSIX may bundle; a new one needs a look before it ships.
ALLOWED_LICENSES = {"MIT", "ISC", "BlueOak-1.0.0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause"}
# Files of the source copied into the VSIX unchanged: source name -> name in the VSIX (vsce renames some).
COPIED = {
    "package.json": "package.json",
    "extension.js": "extension.js",
    "debug.js": "debug.js",
    "syntaxes/okkama.tmLanguage.json": "syntaxes/okkama.tmLanguage.json",
    "language-configuration.json": "language-configuration.json",
    "syntaxes/okkama-template.tmLanguage.json": "syntaxes/okkama-template.tmLanguage.json",
    "template-language-configuration.json": "template-language-configuration.json",
    "capabilities.code-snippets": "capabilities.code-snippets",
    "icon.png": "icon.png",
    "README.md": "readme.md",
    "CHANGELOG.md": "changelog.md",
    "LICENSE": "LICENSE.txt",
}
VSIX_FILES = {"[Content_Types].xml", "extension.vsixmanifest"}
VERSION = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")


def version_key(text):
    match = VERSION.match(text or "")
    return tuple(int(part) for part in match.groups()) if match else None


def check(vsix, source, previous_package=None, previous_changed=None):
    failures = []
    fail = failures.append
    package = json.loads((source / "package.json").read_text(encoding="utf-8"))
    lock = json.loads((source / "package-lock.json").read_text(encoding="utf-8"))
    version = package.get("version", "")
    if version_key(version) is None:
        fail(f"package.json version {version!r} is not MAJOR.MINOR.PATCH")
    if f"{package.get('publisher')}.{package.get('name')}" != EXTENSION_ID:
        fail(f"package.json names {package.get('publisher')}.{package.get('name')}, expected {EXTENSION_ID}")
    if lock.get("version") != version or lock.get("packages", {}).get("", {}).get("version") != version:
        fail(f"package-lock.json version differs from package.json {version}")
    changelog = (source / "CHANGELOG.md").read_text(encoding="utf-8")
    first = re.search(r"^## (\S+)", changelog, re.M)
    if not first or first.group(1) != version:
        fail(f"CHANGELOG.md's first entry is {first and first.group(1)!r}, expected {version}")
    if (source / "LICENSE").read_bytes() != (ROOT / "LICENSE").read_bytes():
        fail("vscode-okkama/LICENSE is not a byte copy of the repository's LICENSE")

    with zipfile.ZipFile(vsix) as archive:
        bad = archive.testzip()
        if bad:
            fail(f"corrupt entry {bad}")
        names = set(archive.namelist())

        def read(name):
            return archive.read(name) if name in names else None

        manifest = read("extension.vsixmanifest")
        if manifest is None:
            fail("no extension.vsixmanifest")
        else:
            # The manifest vsce writes; read with a pattern rather than an XML parser (no entities to expand).
            identity = re.search(rb"<Identity\b([^>]*)/?>", manifest)
            got = {key.decode(): value.decode() for key, value in
                   re.findall(rb'(\w+)="([^"]*)"', identity.group(1))} if identity else {}
            if f"{got.get('Publisher')}.{got.get('Id')}" != EXTENSION_ID or got.get("Version") != version:
                fail(f"vsixmanifest identity {got.get('Publisher')}.{got.get('Id')} {got.get('Version')}, "
                     f"expected {EXTENSION_ID} {version}")
        for name in VSIX_FILES:
            if name not in names:
                fail(f"no {name}")

        inside = json.loads(read("extension/package.json") or b"{}")
        contributes = inside.get("contributes", {})
        languages = contributes.get("languages", [{}])
        if inside.get("main") != "./extension.js":
            fail(f"main is {inside.get('main')!r}, expected ./extension.js")
        if not any(lang.get("id") == "okkama" and ".ok" in lang.get("extensions", []) for lang in languages):
            fail("the language okkama with .ok files is not contributed")
        grammars = contributes.get("grammars", [])
        if not any(g.get("scopeName") == "source.okkama" and g.get("path") == "./syntaxes/okkama.tmLanguage.json"
                   for g in grammars):
            fail("the grammar source.okkama is not contributed")
        if not any(lang.get("id") == "okkama-template" and ".tok" in lang.get("extensions", []) for lang in languages):
            fail("the language okkama-template with .tok files is not contributed")
        if not any(g.get("scopeName") == "text.html.okkama-tok"
                   and g.get("path") == "./syntaxes/okkama-template.tmLanguage.json" for g in grammars):
            fail("the grammar text.html.okkama-tok is not contributed")
        for src, dst in COPIED.items():
            data = read(f"extension/{dst}")
            if data is None:
                fail(f"extension/{dst} is missing")
            elif data != (source / src).read_bytes():
                fail(f"extension/{dst} differs from vscode-okkama/{src}")

        # The bundled npm packages are exactly the production ones of the lockfile.
        locked = {key[len("node_modules/"):]: entry for key, entry in lock.get("packages", {}).items()
                  if key.startswith("node_modules/") and not entry.get("dev")}
        bundled = {}
        for name in names:
            match = re.match(r"^extension/node_modules/((?:@[^/]+/)?[^/]+)/package\.json$", name)
            if match and "/node_modules/" not in match.group(1):
                bundled[match.group(1)] = json.loads(archive.read(name))
        for name in sorted(set(locked) - set(bundled)):
            fail(f"locked production package {name} is not bundled")
        for name in sorted(set(bundled) - set(locked)):
            fail(f"bundled package {name} is not a locked production package")
        for name in sorted(set(locked) & set(bundled)):
            if bundled[name].get("version") != locked[name].get("version"):
                fail(f"{name} {bundled[name].get('version')} bundled, {locked[name].get('version')} locked")
            licence = bundled[name].get("license")
            if licence not in ALLOWED_LICENSES:
                fail(f"{name} has licence {licence!r}, not one of {sorted(ALLOWED_LICENSES)}")
            if not any(re.match(rf"^extension/node_modules/{re.escape(name)}/licen[cs]e(\.\w+)?$", n, re.I)
                       for n in names):
                fail(f"{name} carries no licence text")
        allowed_top = {dst.split("/")[0] for dst in COPIED.values()} | {"node_modules"}
        for name in sorted(names - VSIX_FILES):
            parts = name.split("/")
            if parts[0] != "extension" or len(parts) < 2 or parts[1] not in allowed_top:
                fail(f"unexpected file {name}")

    if previous_package is not None:
        before = json.loads(Path(previous_package).read_text(encoding="utf-8")).get("version")
        old, new = version_key(before), version_key(version)
        if old is None:
            fail(f"previous version {before!r} is not MAJOR.MINOR.PATCH")
        elif new is not None and new < old:
            fail(f"version {version} is older than the previous release's {before}")
        elif new is not None and previous_changed and new == old:
            fail(f"the extension changed since the previous release but keeps its version {version}")
    return failures, version


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("vsix")
    parser.add_argument("--source", default=str(ROOT / "vscode-okkama"))
    parser.add_argument("--previous-package")
    parser.add_argument("--previous-changed", choices=["yes", "no"])
    args = parser.parse_args()
    if bool(args.previous_package) != bool(args.previous_changed):
        parser.error("--previous-package and --previous-changed go together")
    failures, version = check(Path(args.vsix), Path(args.source), args.previous_package,
                              args.previous_changed == "yes")
    for failure in failures:
        print(f"check-vsix: {failure}", file=sys.stderr)
    if failures:
        return 1
    print(f"check-vsix: {args.vsix}: {EXTENSION_ID} {version} OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
