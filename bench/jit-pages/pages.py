#!/usr/bin/env python3
"""#457: committed code pages against machine-code bytes, per fixture, from the JIT's devtrace counters.

Needs an okkama built with devtrace (a plain `cargo build --release`, not `--cfg okkama_release`). Counts, not
time: every number here is independent of machine load. `--time` adds instructions retired of the whole process
(`/usr/bin/time -l`, macOS), the median of `--runs` runs.
"""

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(HERE))
from chain import chain  # noqa: E402

LADDER = ["00-hello", "06-collections", "08-roles", "10-app", "11-ownership"]
COLUMNS = [
    ("compiled", "jit.functions compiled"),
    ("placed", "jit.functions placed"),
    ("riders", "jit.batch: riders placed"),
    ("riders called", "jit.batch: riders called"),
    ("riders again", "jit.batch: riders compiled again"),
    ("units stale", "jit.background units stale"),
    ("code bytes", "jit.code memory: bytes requested"),
    ("committed", "jit.code memory: bytes finalized (whole pages)"),
    ("finalizations", "jit.code memory: finalizations"),
    ("tail bytes", "jit.code memory: tail bytes"),
]


def fixtures(ladder, work):
    """(name, program, arguments, working directory, extra environment)."""
    many = work / "chain400.ok"
    many.write_text(chain(400))
    cases = [("chain-400", many, [], work, {"SPARROW_CORE_NO_INLINE": "*"})]
    for name in LADDER:
        main = ladder / name / "main.ok"
        if main.exists():
            cases.append((name, main, [], main.parent, {}))
    cases.append(("bible/25-section", REPO / "examples/bible/25-section.ok", [], REPO, {}))
    cases.append(("ownership.ok", REPO / "bench/ownership/ownership.ok", [], REPO, {}))
    startup = REPO / "bench/startup"
    cases.append(("startup/cli", startup / "cli.ok", ["--interface", "cli", "--mode", "dev"], startup, {}))
    return cases


def counters(okkama, case, batch, work):
    name, program, arguments, cwd, extra = case
    out = Path(tempfile.mkdtemp(dir=work))
    env = dict(os.environ, OKKAMA_DEV="jit", OKKAMA_DEV_OUT=str(out), SPARROW_CORE_CODE_BATCH=batch, **extra)
    run = subprocess.run([okkama, "run", str(program), *arguments], env=env, cwd=cwd, capture_output=True, timeout=300)
    if run.returncode != 0:
        sys.exit(f"{name}: exit {run.returncode}\n{run.stderr.decode()[-2000:]}")
    return json.loads((out / "counters.json").read_text())["counters"]


def instructions(okkama, case, batch, runs):
    name, program, arguments, cwd, extra = case
    env = dict(os.environ, SPARROW_CORE_CODE_BATCH=batch, **extra)
    env.pop("OKKAMA_DEV", None)
    samples = []
    for _ in range(runs):
        run = subprocess.run(["/usr/bin/time", "-l", okkama, "run", str(program), *arguments], env=env, cwd=cwd,
                             capture_output=True, timeout=300)
        found = re.search(rb"(\d+)\s+instructions retired", run.stderr)
        if run.returncode != 0 or not found:
            sys.exit(f"{name}: no instruction count (exit {run.returncode})")
        samples.append(int(found.group(1)))
    return statistics.median(samples)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--okkama", required=True, help="an okkama with devtrace compiled in")
    parser.add_argument("--ladder", default=os.environ.get("OKKAMA_LADDER", str(REPO.parent / "okkama-docs/benchmarks")),
                        help="the ladder programs (00-hello … 11-ownership; default $OKKAMA_LADDER or ../okkama-docs/benchmarks "
                        "next to the repository); missing ones are skipped")
    parser.add_argument("--batch", action="append", default=None,
                        help="SPARROW_CORE_CODE_BATCH values to compare (default: 0, callees, page)")
    parser.add_argument("--time", action="store_true", help="also instructions retired (macOS /usr/bin/time -l)")
    parser.add_argument("--runs", type=int, default=7)
    args = parser.parse_args()
    os.environ.setdefault("OKKAMA_STDLIB_DIR", str(REPO / "std"))
    batches = args.batch or ["0", "callees", "page"]
    with tempfile.TemporaryDirectory() as temp:
        work = Path(temp)
        header = ["program", "batch", *[title for title, _ in COLUMNS], "ratio"] + (["instructions"] if args.time else [])
        print("| " + " | ".join(header) + " |")
        print("|" + "---|" * len(header))
        for case in fixtures(Path(args.ladder), work):
            for batch in batches:
                found = counters(args.okkama, case, batch, work)
                row = [case[0], batch, *[str(found.get(key, 0)) for _, key in COLUMNS]]
                code = found.get("jit.code memory: bytes requested", 0)
                committed = found.get("jit.code memory: bytes finalized (whole pages)", 0)
                row.append(f"{committed / code:.1f}×" if code else "-")
                if args.time:
                    row.append(f"{instructions(args.okkama, case, batch, args.runs):,.0f}")
                print("| " + " | ".join(row) + " |", flush=True)


if __name__ == "__main__":
    main()
