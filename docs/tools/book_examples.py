#!/usr/bin/env python3
"""Check the code blocks of The Okkama Book (EN and RU) against a toolchain.

Every Okkama block (fenced as `okkama` or `typescript okkama`) is classified
by the comment on the line before it:

    <!-- check: run -->                 a complete program; it compiles and exits 0
    <!-- check: run exit=42 -->         ... and exits with that status
    <!-- check: run output -->          ... and prints exactly the next fenced block
    <!-- check: check -->               a complete module (a library); `okkama check` accepts it
    <!-- check: test -->                a complete module; `okkama run -t` passes
    <!-- check: decls -->               declarations; wrapped in a module with an empty `main`, then run
    <!-- check: body -->                statements; wrapped in `main() is int { ...; 0; }`, then run
    <!-- check: mixed -->               declarations at module scope, the other statements into `main`, then run
    <!-- check: error "TEXT" -->        compilation or the run fails, and its stderr contains TEXT
    <!-- check: fragment -->            illustrative only; not compiled

Options after the kind: `async` (an `async main`), `id=NAME` (a later block may take this block's
declarations with `with=NAME`), `with=A,B`, `wrap=decls|body` (for `error` and `test`), `exit=N`, `output`,
`decl="..."` (hidden declarations or imports placed at module scope) and `pre="..."` (hidden statements placed
before a `body` block). They give a fragment the context its prose supplies, without showing it.
A block that starts with `module` and carries no comment is `run` when it declares `main`, `check` otherwise.
Any other block without a comment is reported as unclassified, and fails the check.

Usage: book_examples.py [--okkama PATH] [--std DIR] [--only SUBSTRING] [--list] [BOOK.md ...]
"""

import argparse
import os
import re
import shlex
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BOOKS = [os.path.join(ROOT, "docs", "OkkamaBook.md"), os.path.join(ROOT, "docs", "OkkamaBook-RU.md")]
MARK = re.compile(r"^\s*<!--\s*check:\s*(.*?)\s*-->\s*$")
FENCE = re.compile(r"^(\s*)(`{3,})(typescript[ \t]+okkama|\w*)\s*$")


class Block:
    def __init__(self, book, line, lang, code, mark, following):
        self.book, self.line, self.lang, self.code, self.following = book, line, lang, code, following
        self.kind, self.opts, self.expect = "", {}, None
        if mark is not None:
            parts = shlex.split(mark)
            self.kind = parts[0] if parts else ""
            for part in parts[1:]:
                if "=" in part:
                    key, value = part.split("=", 1)
                    self.opts[key] = value.replace("\\n", "\n")
                elif self.kind == "error" and self.expect is None:
                    self.expect = part
                else:
                    self.opts[part] = True
        elif code.lstrip().startswith("module "):
            self.kind = "run" if re.search(r"^\s*(async\s+)?main\(\)", code, re.M) else "check"

    def where(self):
        return f"{os.path.basename(self.book)}:{self.line}"


def blocks(path):
    lines = open(path, encoding="utf-8").read().split("\n")
    found, i, pending = [], 0, None
    while i < len(lines):
        m = MARK.match(lines[i])
        if m:
            pending = m.group(1)
            i += 1
            continue
        f = FENCE.match(lines[i])
        if f:
            indent, fence, lang, start = f.group(1), f.group(2), f.group(3), i + 1
            if lang.split() == ["typescript", "okkama"]:
                lang = "okkama"
            j = i + 1
            while j < len(lines) and lines[j].rstrip() != indent + fence:
                j += 1
            code = "\n".join(line[len(indent):] if line.startswith(indent) else line for line in lines[i + 1:j])
            found.append([start, lang, code, pending])
            pending = None
            i = j + 1
            continue
        if lines[i].strip():
            pending = None
        i += 1
    out = []
    for n, (start, lang, code, mark) in enumerate(found):
        following = found[n + 1][2] if n + 1 < len(found) else None
        if lang == "okkama":
            out.append(Block(path, start, lang, code, mark, following))
    return out


def split_imports(code):
    imports, rest = [], []
    for line in code.split("\n"):
        (imports if line.startswith("import ") else rest).append(line)
    return "\n".join(imports), "\n".join(rest)


DECL = re.compile(r"^(hidden\s+)?(object|role|enum|const|cap|native|test|async\s+test|import)\b")


def split_mixed(code):
    """Top-level declarations and the statements between them, by bracket depth."""
    decls, stmts, depth, current = [], [], 0, None
    for line in code.split("\n"):
        if depth == 0 and current is None:
            current = decls if DECL.match(line) else stmts
        current.append(line)
        clean = re.sub(r'"(\\.|[^"\\])*"', '""', line).split("//")[0]
        depth += sum(clean.count(c) for c in "({[") - sum(clean.count(c) for c in ")}]")
        if depth == 0:
            current = None
    return "\n".join(decls), "\n".join(stmts)


def program(block, named):
    wrap = block.opts.get("wrap", block.kind if block.kind in ("decls", "body", "mixed") else "none")
    if wrap == "mixed":
        prelude = "".join(named[n].code + "\n" for n in filter(None, str(block.opts.get("with", "")).split(",")))
        decls, stmts = split_mixed(prelude + str(block.opts.get("decl", "")) + "\n" + block.code)
        imports, decls = split_imports(decls)
        main = "async main() is int" if "async" in block.opts else "main() is int"
        body = "\n".join("    " + line for line in (str(block.opts.get("pre", "")) + "\n" + stmts).split("\n"))
        return f"module book v1.0.0;\n{imports}\n{decls}\n{main} {{\n{body}\n    0;\n}}\n"
    prelude = ""
    for name in filter(None, str(block.opts.get("with", "")).split(",")):
        prelude += named[name].code + "\n"
    if wrap == "none":
        if prelude:
            head, _, tail = block.code.partition("\n")
            return head + "\n" + prelude + tail
        return block.code
    prelude += str(block.opts.get("decl", "")) + "\n"
    imports, rest = split_imports(prelude + "\n" + block.code)
    main = "async main() is int" if "async" in block.opts else "main() is int"
    if wrap == "decls":
        tail = "" if re.search(r"^\s*(async\s+)?main\(\)", rest, re.M) else f"\n{main} {{\n    0;\n}}\n"
        return f"module book v1.0.0;\n{imports}\n{rest}\n{tail}"
    # body: the prelude's declarations stay at module scope
    pimports, pdecls = split_imports(prelude)
    bimports, body = split_imports(block.code)
    body = str(block.opts.get("pre", "")) + "\n" + body
    body = "\n".join("    " + line for line in body.split("\n"))
    return f"module book v1.0.0;\n{pimports}\n{bimports}\n{pdecls}\n{main} {{\n{body}\n    0;\n}}\n"


def run(okkama, std, args, cwd):
    env = {**os.environ, "OKKAMA_STDLIB_DIR": std, "OKKAMA_TRACE": "off", "NO_COLOR": "1"}
    try:
        p = subprocess.run([okkama, *args], cwd=cwd, capture_output=True, text=True, timeout=60, env=env,
                           stdin=subprocess.DEVNULL)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return 124, "", "timeout"


def check(block, named, okkama, std):
    """None when the block behaves as marked, else the reason."""
    if block.kind in ("fragment", ""):
        return None if block.kind else "unclassified block"
    source = program(block, named)
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "main.ok")
        open(path, "w", encoding="utf-8").write(source)
        if block.kind == "check":
            code, out, err = run(okkama, std, ["check", "main.ok"], tmp)
            return None if code == 0 else f"check failed: {err.strip()[:400]}"
        tests = ["-t"] if block.kind == "test" else []
        code, out, err = run(okkama, std, ["run", *tests, "main.ok"], tmp)
        if block.kind == "error":
            if code == 0:
                return f"expected a failure with {block.expect!r}, but it ran: {out.strip()[:200]}"
            if block.expect and block.expect not in err + out:
                return f"failed, but without {block.expect!r}: {err.strip()[:400]}"
            return None
        want = int(block.opts.get("exit", 0))
        if code != want:
            return f"exit {code} (expected {want}): {err.strip()[:400]} {out.strip()[:200]}"
        if "output" in block.opts:
            if block.following is None or out.rstrip("\n") != block.following.rstrip("\n"):
                return f"printed {out!r}, expected {block.following!r}"
        return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--okkama", default=os.environ.get("OKKAMA", "okkama"))
    parser.add_argument("--std", default=os.path.join(ROOT, "std"))
    parser.add_argument("--only", default="")
    parser.add_argument("--list", action="store_true", help="list blocks and their kinds, run nothing")
    parser.add_argument("books", nargs="*", default=BOOKS)
    args = parser.parse_args()
    failures, counts = 0, {}
    for book in args.books:
        named = {}
        for block in blocks(book):
            if "id" in block.opts:
                named[block.opts["id"]] = block
            counts[block.kind or "unclassified"] = counts.get(block.kind or "unclassified", 0) + 1
            if args.list:
                print(f"{block.where()}: {block.kind or '?'} {block.code.strip().splitlines()[0][:60] if block.code.strip() else ''}")
                continue
            if args.only and args.only not in block.where():
                continue
            reason = check(block, named, args.okkama, args.std)
            if reason:
                failures += 1
                print(f"FAIL {block.where()} [{block.kind or '?'}]: {reason}")
    print("blocks:", ", ".join(f"{k} {v}" for k, v in sorted(counts.items())), f"; failures: {failures}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
