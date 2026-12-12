#!/usr/bin/env python3
"""List every public object or role in std/ that no inline test exercises (#1478).

Usage: tools/std/uncovered.py [--check] [--count] [STD_ROOT]

Rule ("covered"). std keeps its tests inline, in the module file itself:
`test "..." { ... }` (or `async test`) at module scope, or inside an object
body. An object or role counts as covered when its name appears as an
identifier token in the body of any test of the SAME module file (comments
and string literals do not count). A test in a sibling module does not
cover it: the principle (docs/std-principles.md, section 7) is that the
module that declares an object pins it. std/runtime/* is exempt by rule (the
"substrate" class of inventory_std.py: its contract is tested through the
public module that wraps it). Hidden, native and enum
declarations are not objects of the public surface and are not listed.
Scanning reuses the tokenizer of conformance/tools/inventory_std.py.

--check exits 1 when an uncovered object is neither in tools/std/uncovered-allow.txt
(temporary allow-list: one `module/name` per line, `#` comments; shrink it as
coverage lands) nor an allow-list line that has become stale (covered or gone).
--count prints only the number found (before the allow-list).
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "conformance", "tools"))
import inventory_std as inv  # noqa: E402


def skip(toks, j):
    return inv.skip_block(toks, j)


def scan(path):
    """Return (public object/role names, identifier set used in test bodies)."""
    with open(path, "rb") as fh:
        toks = inv.tokens(fh.read().decode("utf-8"))
    objs, used = [], set()
    n = len(toks)
    i = 0
    hidden = False
    while i < n:
        k, v, _ = toks[i]
        if v == "hidden" and i + 1 < n and toks[i + 1][1] in ("object", "role", "enum", "const"):
            hidden = True
            i += 1
            continue
        if v == "async" and i + 2 < n and toks[i + 1][1] == "test":
            i += 1
            continue
        if v == "test" and i + 2 < n and toks[i + 1][0] == "str" and toks[i + 2][1] == "{":
            end = skip(toks, i + 2)
            used.update(t[1] for t in toks[i + 3:end] if t[0] == "ident")
            i = end
            hidden = False
            continue
        if v in ("object", "role") and i + 1 < n and toks[i + 1][0] == "ident" and not (i and toks[i - 1][1] == "native"):
            if not hidden:
                objs.append(toks[i + 1][1])
            hidden = False
            # descend into the body so tests inside it are seen
            j = i + 2
            while j < n and toks[j][1] != "{":
                j += 1
            i = j + 1
            continue
        if v == "native" and i + 1 < n and toks[i + 1][1] == "object":
            i += 3
            continue
        hidden = False
        i += 1
    return objs, used


def find(root):
    out = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames.sort()
        for f in sorted(filenames):
            if not f.endswith(".ok"):
                continue
            full = os.path.join(dirpath, f)
            mod = os.path.relpath(full, root)[:-3].replace(os.sep, "/")
            if mod.startswith("runtime/"):
                continue
            objs, used = scan(full)
            out.extend("%s/%s" % (mod, o) for o in objs if o not in used)
    return out


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    root = os.path.abspath(args[0] if args else os.path.join(ROOT, "std"))
    found = find(root)
    if "--count" in argv:
        print(len(found))
        return 0
    allow_path = os.path.join(HERE, "uncovered-allow.txt")
    allow = set()
    if os.path.exists(allow_path):
        for line in open(allow_path, encoding="utf-8"):
            line = line.split("#")[0].strip()
            if line:
                allow.add(line)
    if "--check" not in argv:
        print("\n".join(found))
        print("%d uncovered public objects/roles" % len(found), file=sys.stderr)
        return 0
    bad = [f for f in found if f not in allow]
    stale = sorted(allow - set(found))
    for f in bad:
        print("no inline test names %s" % f, file=sys.stderr)
    for f in stale:
        print("stale allow-list entry (now covered or gone): %s" % f, file=sys.stderr)
    if bad or stale:
        print("std coverage check failed (rule: tools/std/uncovered.py)", file=sys.stderr)
        return 1
    print("std coverage ok: %d uncovered, all allow-listed" % len(found))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
