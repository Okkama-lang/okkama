#!/usr/bin/env python3
"""Third-party notices of the Okkama release binaries (#1341).

    python3 tools/third-party/notices.py           # write tools/third-party/THIRD-PARTY-NOTICES
    python3 tools/third-party/notices.py --check   # the CI guard: fail if it is stale or a crate is not covered

The crates are those `cargo tree -e normal,no-proc-macro` links into okkama, sparrow and blade for every release
target of tools/third-party/inventory.json, with the features the release build resolves (all three packages in one
build, as tools/package.sh and packages.yml do). Each crate's licence must consist of the allowed SPDX identifiers and
it must ship a licence text (its root LICENSE*/COPYING*/NOTICE*/COPYRIGHT*/UNLICENSE* files, the extra files the
inventory names, or the texts of a crate from the same upstream release). Texts are reproduced byte for byte, each
distinct text once, followed by the list of packages it comes from. The data embedded in the binaries and std, and the
Rust standard library's notice, come from the inventory.

Needs cargo and the crate sources (cargo fetches them); --check also compares the Rust standard library's notice
with the pinned toolchain's when `rustc -V` is that toolchain.
"""
import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKSPACE = ROOT / "okkama-rs"
HERE = ROOT / "tools/third-party"
INVENTORY = HERE / "inventory.json"
OUTPUT = HERE / "THIRD-PARTY-NOTICES"
TEXT_FILE = re.compile(r"(?i)^(licen[cs]e|copying|notice|copyright|unlicense)")


def run(*args):
    return subprocess.run(args, cwd=WORKSPACE, check=True, capture_output=True, text=True).stdout


def linked_crates(inventory):
    """{(name, version): set of targets} of every crate linked into the release binaries."""
    selection = [arg for package in inventory["packages"] for arg in ("-p", package)]
    linked = {}
    for target in inventory["targets"]:
        tree = run("cargo", "tree", "--locked", "-e", "normal,no-proc-macro", *selection, "--target", target,
                   "--prefix", "none", "-f", "{p}")
        for line in tree.splitlines():
            fields = line.split()
            if len(fields) >= 2 and fields[1].startswith("v"):
                linked.setdefault((fields[0], fields[1][1:]), set()).add(target)
    return linked


def license_ids(expression):
    return {token for token in re.split(r"[\s()/]+", expression or "") if token and token not in ("AND", "OR", "WITH")}


def crate_texts(package, override, by_name):
    """[(label, bytes)] of a crate's licence texts, and the problems found."""
    directory = Path(package["manifest_path"]).parent
    texts, problems = [], []
    source = package
    if "texts_from" in override:
        source = by_name.get(override["texts_from"])
        if source is None:
            return [], [f"{package['name']}: texts_from {override['texts_from']} is not a linked crate"]
        if package.get("repository") and source.get("repository") and package["repository"] != source["repository"]:
            problems.append(f"{package['name']}: texts_from {source['name']} has another repository")
    source_directory = Path(source["manifest_path"]).parent
    for name in sorted(os.listdir(source_directory)):
        if TEXT_FILE.match(name) and (source_directory / name).is_file():
            label = f"{source['name']} {source['version']}: {name}"
            if source is not package:
                label = f"{package['name']} {package['version']}, the texts of {label}"
            texts.append((label, (source_directory / name).read_bytes()))
    for relative in override.get("files", []):
        path = directory / relative
        if path.is_file():
            texts.append((f"{package['name']} {package['version']}: {relative}", path.read_bytes()))
        else:
            problems.append(f"{package['name']}: {relative} named in the inventory is missing")
    # Licence files the package refers to but does not ship, fetched unchanged from its upstream commit.
    for item in override.get("upstream_texts", []):
        path = ROOT / item["text"]
        if not path.is_file():
            problems.append(f"{package['name']}: {item['text']} ({item['url']}) is missing")
            continue
        text = path.read_bytes()
        if hashlib.sha256(text).hexdigest() != item["sha256"]:
            problems.append(f"{package['name']}: {item['text']} does not have the sha256 of {item['url']}")
        texts.append((f"{package['name']} {package['version']}: {item['path']}, not in the package, from {item['url']}",
                      text))
    if not texts:
        problems.append(f"{package['name']} {package['version']}: no licence text (add files or texts_from to "
                        "tools/third-party/inventory.json)")
    return texts, problems


def generate(inventory):
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))
    packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
    linked = linked_crates(inventory)
    targets = inventory["targets"]
    allowed = set(inventory["allowed_licenses"])
    problems = []
    third_party = []
    for key in sorted(linked):
        package = packages[key]
        manifest = Path(package["manifest_path"]).resolve()
        # Okkama's own crates are covered by LICENSE; a workspace crate under another licence (the SDK, #1238)
        # is listed like a third-party crate, with the texts in its directory.
        if package["source"] is None and WORKSPACE / "crates" in manifest.parents \
                and package.get("license") == inventory["own_license"]:
            continue
        unknown = license_ids(package.get("license")) - allowed
        if not package.get("license"):
            problems.append(f"{package['name']} {package['version']}: no licence in its manifest")
        elif unknown:
            problems.append(f"{package['name']} {package['version']}: licence {package['license']!r} uses "
                            f"{', '.join(sorted(unknown))}, not in allowed_licenses")
        third_party.append(package)
    by_name = {package["name"]: package for package in third_party}
    for name in inventory["crates"]:
        if name not in by_name:
            problems.append(f"inventory names {name}, which is no longer linked")

    groups = {}  # text -> [labels]
    order = []
    rows = []
    for package in third_party:
        texts, found = crate_texts(package, inventory["crates"].get(package["name"], {}), by_name)
        problems += found
        for label, text in texts:
            if text not in groups:
                groups[text] = []
                order.append(text)
            if label not in groups[text]:
                groups[text].append(label)
        where = linked[(package["name"], package["version"])]
        only = "" if len(where) == len(targets) else " [" + ", ".join(t for t in targets if t in where) + "]"
        vendored = ""
        if package["source"] is None:
            vendored = " (vendored: okkama-rs/vendor)" if "vendor" in Path(package["manifest_path"]).parts \
                else " (workspace)"
        rows.append(f"  {package['name']} {package['version']}: {package['license']}{vendored}{only}")
        for field in ("why", "upstream"):
            note = inventory["crates"].get(package["name"], {}).get(field)
            if note:
                rows.append(f"      {note}")

    data_rows = []
    for item in inventory["data"]:
        data_rows += [f"  {item['name']} ({item['version']})", f"      licence: {item['license']}",
                      f"      source: {item['source']}", f"      in: {item['in']}"]
        if item.get("source_code_form"):
            data_rows.append(f"      Source Code Form: {item['source_code_form']}")
        text = item.get("text")
        if text and text.startswith(("tools/", "docs/")):
            body = (ROOT / text).read_bytes()
            if body not in groups:
                groups[body] = []
                order.append(body)
            groups[body].append(f"{item['name']}: {text}")
            data_rows.append("      text: below")
        else:
            data_rows.append(f"      text: {text or 'none reproduced (see the open questions)'}")

    std = inventory["rust_std"]
    lines = [
        "Okkama: third-party notices",
        "",
        "Okkama is licensed under GPL-3.0-only (LICENSE). The binaries okkama, sparrow and blade and the standard",
        "library also contain the third-party code and data listed here. Every licence text below is reproduced",
        "unchanged from the package or source named above it. This file is generated by",
        "tools/third-party/notices.py from tools/third-party/inventory.json and okkama-rs/Cargo.lock for "
        + ", ".join(targets) + ".",
        "",
        f"1. {std['name']}",
        "",
        f"  Notices: {std['installed_as']}, installed beside this file ({std['source']}).",
        "",
        "2. Data embedded in the binaries or in the standard library",
        "",
        *data_rows,
        "",
        f"3. Rust crates linked into the binaries ({len(third_party)}; targets in brackets when not all)",
        "",
        *rows,
        "",
        "4. Open questions",
        "",
        *[f"  - {question}" for question in inventory["open_questions"]],
        "",
        f"5. Licence texts ({len(order)} distinct)",
        "",
    ]
    out = "\n".join(lines).encode()
    for number, text in enumerate(order, 1):
        header = [f"===== Text {number} " + "=" * 60, "From:"] + [f"  {label}" for label in groups[text]] + ["", ""]
        out += "\n".join(header).encode() + text
        if not text.endswith(b"\n"):
            out += b"\n"
        out += b"\n"
    return out, problems


def check_rust_std(inventory):
    pinned = (ROOT / "tools/release-toolchain.txt").read_text().strip()
    version = run("rustc", "-V").split()[1]
    if version != pinned:
        return [], f"note: rustc {version} is not the pinned {pinned}; the Rust standard library notice is not compared"
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    installed = sysroot / "share/doc/rust/COPYRIGHT-library.html"
    copy = ROOT / inventory["rust_std"]["text"]
    if not installed.is_file():
        return [f"{installed} is missing"], None
    if installed.read_bytes() != copy.read_bytes():
        return [f"{copy.relative_to(ROOT)} differs from rustc {pinned}'s {installed}: copy it"], None
    return [], f"Rust standard library notice = rustc {pinned}'s COPYRIGHT-library.html"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="compare with the committed file, change nothing")
    args = parser.parse_args()
    inventory = json.loads(INVENTORY.read_text())
    out, problems = generate(inventory)
    std_problems, note = check_rust_std(inventory)
    problems += std_problems
    if note:
        print(note)
    if args.check:
        if not OUTPUT.is_file() or OUTPUT.read_bytes() != out:
            problems.append(f"{OUTPUT.relative_to(ROOT)} is stale: run python3 tools/third-party/notices.py")
    elif not problems:
        OUTPUT.write_bytes(out)
    for problem in problems:
        print(f"notices: {problem}", file=sys.stderr)
    if problems:
        return 1
    print(f"notices: {OUTPUT.relative_to(ROOT)} {'current' if args.check else 'written'} ({len(out)} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
