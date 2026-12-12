#!/usr/bin/env python3
"""Shuffled macOS startup instruction counts (#1173); no wall-time measurements.

Compile macos-startup-count.c into the lane's target directory first. Example:
  python3 tools/profile/macos-startup.py --counter TARGET/startup-count \
    --binary base=TARGET/sparrow-base --binary candidate=TARGET/sparrow-new \
    --runs 51 --out TARGET/startup.json -- --version

The counter uses proc_pid_rusage(RUSAGE_INFO_V4). This is an alternative when
time -l cannot read kern.clockrate in a sandbox; it is not a profiler or a
separate estimate from elapsed time. Counts include the short child exec stub.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import random
import statistics
import subprocess


def sample(counter, binary, arguments):
    result = subprocess.run([str(counter), str(binary), *arguments], capture_output=True)
    prefix = b"OKKAMA_STARTUP_COUNT "
    lines = result.stderr.splitlines(keepends=True)
    counts = [json.loads(line[len(prefix):]) for line in lines if line.startswith(prefix)]
    if len(counts) != 1 or counts[0]["instructions"] <= 0:
        raise RuntimeError(f"missing instruction count: {result.stderr.decode(errors='replace')}")
    output = (result.returncode, result.stdout, b"".join(line for line in lines if not line.startswith(prefix)))
    return counts[0], output


def measure(counter, binaries, arguments, runs, seed):
    reference = None
    samples = {name: [] for name in binaries}
    rng = random.Random(seed)
    # Warm each file and its code-signing/page caches before the shuffled rounds.
    for path in binaries.values():
        _, output = sample(counter, path, arguments)
        if output[0] != 0:
            raise RuntimeError(f"{path} exited {output[0]}: {output[2].decode(errors='replace')}")
        if reference is None:
            reference = output
        elif reference != output:
            raise RuntimeError("compared commands have different status/stdout/stderr")
    for _ in range(runs):
        order = list(binaries)
        rng.shuffle(order)
        for name in order:
            count, output = sample(counter, binaries[name], arguments)
            if output != reference:
                raise RuntimeError(f"{name}: command output changed during measurement")
            samples[name].append(count)
    return {
        "metric": "proc_pid_rusage RUSAGE_INFO_V4 ri_instructions",
        "platform": platform.platform(), "runs": runs, "seed": seed,
        "binaries": {
            name: {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                   "arguments": arguments, "samples": samples[name],
                   "median_instructions": statistics.median(s["instructions"] for s in samples[name])}
            for name, path in binaries.items()
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--counter", type=Path, required=True)
    parser.add_argument("--binary", action="append", required=True, metavar="LABEL=PATH")
    parser.add_argument("--runs", type=int, default=31)
    parser.add_argument("--seed", type=int, default=1173)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("arguments", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.runs < 3:
        parser.error("--runs must be at least 3")
    binaries = {}
    for value in args.binary:
        name, separator, path = value.partition("=")
        if not separator or not name or not path or name in binaries:
            parser.error("--binary needs a unique LABEL=PATH")
        binaries[name] = Path(path).resolve(strict=True)
    arguments = args.arguments[1:] if args.arguments[:1] == ["--"] else args.arguments
    report = measure(args.counter.resolve(strict=True), binaries, arguments, args.runs, args.seed)
    args.out.write_text(json.dumps(report, indent=2) + "\n")
    for name, binary in report["binaries"].items():
        print(f"{name}: {binary['median_instructions']:,.0f} instructions (median of {args.runs})")


if __name__ == "__main__":
    main()
