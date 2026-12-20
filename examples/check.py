#!/usr/bin/env python3
"""Run every example and compare its output with NAME.expected.

    examples/check.py [PATH ...]

Each example runs in a fresh temporary directory, with the std of this
checkout, on every engine given (default: sparrow). Only the Python
standard library is used.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
OKKAMA = os.environ.get("OKKAMA", os.path.join(ROOT, "okkama-rs", "target", "release", "okkama"))

args = sys.argv[1:]
engines = ["sparrow"]
roots = [os.path.abspath(path) for path in args] or [HERE]
examples = sorted(
    os.path.join(folder, name)
    for root in roots
    for folder, _, names in os.walk(root)
    # The Bible's examples have their own format and runner (bible/check.py); the port examples need a helper
    # built by cargo, and okkama-rs/crates/okkama-cli/tests/port.rs builds it and runs them; the extension
    # example needs its library, and okkama-rs/crates/blade/tests/extension_example.rs builds and runs it.
    # blog-template2 needs Blade generation and runs in blade/tests/template2_example.rs.
    if os.path.relpath(folder, HERE).split(os.sep)[0] not in ("bible", "port", "extensions", "blog-template2")
    for name in names
    if name.endswith(".ok") and os.path.exists(os.path.join(folder, name[:-3] + ".expected"))
)
env = dict(os.environ, OKKAMA_STDLIB_DIR=os.path.join(ROOT, "std"))
failed = 0
for example in examples:
    expected = open(example[:-3] + ".expected", encoding="utf-8").read()
    for engine in engines:
        with tempfile.TemporaryDirectory() as scratch:
            run = subprocess.run([OKKAMA, "run", example], cwd=scratch, env=env,
                                 capture_output=True, text=True, timeout=60)
        ok = run.returncode == 0 and run.stdout == expected
        failed += not ok
        print("%-6s %-8s %s" % ("ok" if ok else "FAIL", engine, os.path.relpath(example, ROOT)))
        if not ok:
            print(run.stdout[-800:] + run.stderr[-800:])
print("%d examples, %d failed" % (len(examples) * len(engines), failed))
sys.exit(1 if failed else 0)
