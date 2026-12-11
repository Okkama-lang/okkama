#!/usr/bin/env python3
"""Paired, native, fresh-process latency for packaged Sparrow CLI workloads."""

import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


FIXTURES = Path(__file__).resolve().parent
CASES = {
    "empty": ([], b""),
    "cli-config": (["--interface", "cli", "--mode", "dev"], b"cli app v0.1 is running\n"),
}


def checked(command, *, env, cwd):
    return subprocess.run(command, env=env, cwd=cwd, capture_output=True,
                          timeout=30, check=True)


def versioned(bindir, stdlib, work):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("OKKAMA_", "SPARROW_CORE_"))}
    env["OKKAMA_STDLIB_DIR"] = str(stdlib.resolve(strict=True))
    programs = {name: bindir.resolve(strict=True) / name for name in ("okkama", "sparrow")}
    identity = {
        "stdlib": env["OKKAMA_STDLIB_DIR"],
        "binaries": {
            name: {
                "version": checked([exe, "--version"], env=env, cwd=work).stdout.decode().strip(),
                "path": str(exe),
                "sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
            }
            for name, exe in programs.items()
        },
    }
    return programs, env, identity


def measure(command, *, env, cwd, expected):
    start = time.perf_counter_ns()
    result = checked(command, env=env, cwd=cwd)
    elapsed = (time.perf_counter_ns() - start) / 1e6
    if result.stdout != expected or result.stderr:
        raise ValueError(f"{command}: expected stdout {expected!r} and empty stderr, "
                         f"got {result.stdout!r}, {result.stderr!r}")
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for side in ("baseline", "candidate"):
        parser.add_argument(f"--{side}-bin", type=Path, required=True)
        parser.add_argument(f"--{side}-std", type=Path, required=True)
    parser.add_argument("--samples", type=int, default=21)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.samples < 7:
        parser.error("at least 7 measured pairs are required")

    report = {"host": {"platform": platform.platform(), "machine": platform.machine()},
              "iterations": args.samples, "toolchains": {}, "results": {}}
    sides = ("baseline", "candidate")
    with tempfile.TemporaryDirectory(prefix="okkama-release-startup-") as directory:
        work = Path(directory)
        shutil.copyfile(FIXTURES / "config-dev.json", work / "config-dev.json")
        toolchains = {}
        for side in sides:
            toolchains[side] = versioned(getattr(args, f"{side}_bin"),
                                         getattr(args, f"{side}_std"), work)
            report["toolchains"][side] = toolchains[side][2]

        for workload, (argv, expected) in CASES.items():
            commands = {}
            for side, (programs, env, _) in toolchains.items():
                artifact = work / f"{side}-{workload}.spb"
                fixture = FIXTURES / ("cli.ok" if workload == "cli-config" else "empty.ok")
                checked([programs["okkama"], "build", "-o", artifact, fixture],
                        env=env, cwd=work)
                commands[side] = [programs["sparrow"], artifact, *argv]
            report["results"][workload] = {}
            for mode in ("jit", "interpreter"):
                envs = {side: toolchains[side][1].copy() for side in sides}
                if mode == "interpreter":
                    for env in envs.values():
                        env["SPARROW_CORE_INTERPRET"] = "1"
                samples = {side: [] for side in sides}
                for index in range(args.samples + 2):
                    order = sides if index % 2 == 0 else sides[::-1]
                    for side in order:
                        elapsed = measure(commands[side], env=envs[side], cwd=work,
                                          expected=expected)
                        if index >= 2:
                            samples[side].append(round(elapsed, 4))
                base, candidate = [statistics.median(samples[side]) for side in sides]
                ratio = statistics.median(c / b for b, c in zip(*samples.values()))
                report["results"][workload][mode] = {
                    "raw_ms": samples, "baseline_median_ms": base,
                    "candidate_median_ms": candidate, "median_paired_ratio": ratio,
                }
                print(f"{workload:11} {mode:11} {base:7.2f} → {candidate:7.2f} ms "
                      f"(paired {(ratio - 1):+.1%})")
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f"Raw samples: {args.out}")


if __name__ == "__main__":
    main()
