#!/usr/bin/env python3
"""The accepted text in the idiom records against the catalogue it was taken from.

    python3 docs/agents/idioms/snapshot.py --check [--catalogue DIR]
    python3 docs/agents/idioms/snapshot.py --refresh DIR [--revision REV]

--check compares the accepted part of every OI-NNN.md with manifest.json; with --catalogue, a local clone of
Okkama-lang/okkama-idioms, also with the files of the manifest's revision there. --refresh takes the accepted texts of
REV (default: HEAD of DIR), rewrites that part of the records, manifest.json and LICENSE, and prints which idioms
changed: their guidance, above the marker, is reviewed by hand. An idiom without a record stops it before anything is
written. Uses git, no network. README.md has the procedure.
"""
import argparse
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MANIFEST = HERE / "manifest.json"
MARKER = b"<!-- accepted text: snapshot.py replaces everything below this line -->\n"
ACCEPTED = re.compile(r"^- \[(OI-\d+) — (.+?)\]\((OI-\d+\.md)\) · Accepted \(\[decision\]\(\.\./decisions/(DEC-\d+)\.md\)\)", re.M)
RESERVED = re.compile(r"^- (OI-\d+) — ", re.M)


def digest(text):
    return hashlib.sha256(text).hexdigest()


def git(catalogue, *args):
    return subprocess.run(["git", "-C", str(catalogue), *args], check=True, capture_output=True).stdout


def snapshot(catalogue, revision):
    """The manifest of a catalogue's revision, and the accepted text of each idiom."""
    revision = git(catalogue, "rev-parse", revision + "^{commit}").decode().strip()
    index = git(catalogue, "show", f"{revision}:idioms/README.md").decode()
    rows, texts = [], {}
    for name, title, file, decision in sorted(ACCEPTED.findall(index)):
        texts[name] = git(catalogue, "show", f"{revision}:idioms/{file}")
        rows.append({"id": name, "title": title, "source": f"idioms/{file}", "decision": f"decisions/{decision}.md",
                     "sha256": digest(texts[name])})
    return {"catalogue": "https://github.com/Okkama-lang/okkama-idioms", "revision": revision, "licence": "MIT",
            "copyright": "Copyright (c) 2026 Okkama contributors", "reserved": RESERVED.findall(index),
            "idioms": rows}, texts


def record(name):
    """(guidance, accepted text or None) of a record; None without the file."""
    path = HERE / f"{name}.md"
    if not path.exists():
        return None
    guidance, marker, accepted = path.read_bytes().partition(MARKER)
    return guidance, accepted if marker else None


def check(catalogue):
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    problems = []
    if catalogue and snapshot(catalogue, manifest["revision"])[0] != manifest:
        problems.append(f"manifest.json differs from the catalogue at {manifest['revision']}")
    names = [row["id"] for row in manifest["idioms"]]
    if names != sorted(path.stem for path in HERE.glob("OI-*.md")):
        problems.append("the records and manifest.json name different idioms")
    for row in manifest["idioms"]:
        found = record(row["id"])
        if not found or found[1] is None or digest(found[1]) != row["sha256"]:
            problems.append(f"{row['id']}: its accepted text is not the one of manifest.json")
        elif not found[0].startswith(f"# {row['id']} · {row['title']}\n".encode()):
            problems.append(f"{row['id']}: its heading is not `# {row['id']} · {row['title']}`")
    print("\n".join(problems) or f"{len(names)}/{len(names)} accepted texts match {manifest['revision']}")
    return 1 if problems else 0


def refresh(catalogue, revision):
    manifest, texts = snapshot(catalogue, revision)
    missing = [name for name in texts if record(name) is None]
    if missing or not texts:
        print(f"write the guidance of {', '.join(missing) or 'the idioms'} first; nothing was changed")
        return 1
    for name, text in texts.items():
        guidance, accepted = record(name)
        if accepted != text:
            print(f"{name}: new accepted text; review its guidance")
            (HERE / f"{name}.md").write_bytes(guidance.rstrip(b"\n") + b"\n\n" + MARKER + text)
    for path in sorted(HERE.glob("OI-*.md")):
        if path.stem not in texts:
            print(f"{path.stem}: no longer accepted; remove its record and its line in agents/idioms.rs")
    MANIFEST.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    (HERE / "LICENSE").write_bytes(git(catalogue, "show", f"{manifest['revision']}:LICENSE"))
    return check(catalogue)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--check", action="store_true")
    action.add_argument("--refresh", metavar="DIR", type=Path)
    parser.add_argument("--catalogue", metavar="DIR", type=Path)
    parser.add_argument("--revision", default="HEAD")
    args = parser.parse_args()
    return refresh(args.refresh, args.revision) if args.refresh else check(args.catalogue)


if __name__ == "__main__":
    sys.exit(main())
