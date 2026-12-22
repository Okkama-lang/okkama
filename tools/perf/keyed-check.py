#!/usr/bin/env python3
"""Compare release `check` scaling (#1629/#1631); executes no Okkama code.

Usage: python3 tools/perf/keyed-check.py BEFORE AFTER
Build both binaries with the same toolchain and release profile first.
"""
import argparse
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def source(size, mode):
    if mode == "overloads":
        # 13 fixed parameters distinguish 8192 signatures without introducing
        # extra objects or increasing the arity with the number of actions.
        actions = [
            "f(" + ", ".join(
                f"p{bit} is " + ("string" if key & (1 << bit) else "int")
                for bit in range(13)
            ) + ") is int { 1; }"
            for key in range(size)
        ]
        calls = ""
    else:
        actions = [
            (f"f(=> {key})" if mode == "keyed" else f"f{key}()")
            + " is int { 1; }" for key in range(size)
        ]
        calls = "".join(
            f"a.f(=> {key});" if mode == "keyed" else f"a.f{key}();"
            for key in range(size)
        )
    return ("module bench; object A { A();\n" + "\n".join(actions)
            + "\n} main() is int { let a = A(); " + calls + " 0; }\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    binaries = [args.before.resolve(), args.after.resolve()]
    env = dict(os.environ, OKKAMA_STDLIB_DIR=str(Path(__file__).resolve().parents[2] / "std"))
    print("mode,actions,before_ms,after_ms")
    with tempfile.TemporaryDirectory(prefix="okkama-keyed-check-") as directory:
        path = Path(directory) / "bench.ok"
        for mode in ("keyed", "distinct", "overloads"):
            for size in (1000, 2000, 4000, 8000):
                path.write_text(source(size, mode))
                timings = [[], []]
                # One warmup per binary, then three measured runs; alternate
                # which binary goes first to reduce ordering and thermal bias.
                for run in range(4):
                    for index in ([0, 1] if run % 2 == 0 else [1, 0]):
                        start = time.perf_counter()
                        subprocess.run([str(binaries[index]), "check", str(path)],
                                       env=env, capture_output=True, check=True, timeout=30)
                        if run:
                            timings[index].append((time.perf_counter() - start) * 1000)
                medians = [statistics.median(values) for values in timings]
                print(f"{mode},{size},{medians[0]:.2f},{medians[1]:.2f}", flush=True)


if __name__ == "__main__":
    main()
