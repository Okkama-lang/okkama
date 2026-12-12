#!/usr/bin/env python3
"""#1404: fresh-process native instruction counts; run the entire batch under bench.lock."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess

FIXTURES = Path(__file__).resolve().parent
PREFIX = b"OKKAMA_STARTUP_COUNT "


def checked(command, env, cwd):
    try:
        return subprocess.run([str(x) for x in command], env=env, cwd=cwd,
                              capture_output=True, check=True, timeout=120)
    except subprocess.CalledProcessError as error:
        raise RuntimeError(f"{command}: exit {error.returncode}: {error.stderr.decode(errors='replace')}") from error


def sample(counter, command, env, cwd, expected):
    result = checked([counter, *command], env, cwd)
    lines = [line[len(PREFIX):] for line in result.stderr.splitlines() if line.startswith(PREFIX)]
    if result.stdout != expected or len(lines) != 1:
        raise ValueError(f"invalid sample {command}: {result.stdout!r}, {result.stderr!r}")
    measured = json.loads(lines[0])
    if measured.get("instructions", 0) <= 0:
        raise ValueError("native retired instruction counter required")
    return measured


def spread(values):
    return {"median": statistics.median(values), "min": min(values), "max": max(values),
            "range_percent": 100 * (max(values) - min(values)) / statistics.median(values)}


def phase_table(events, total):
    boundaries = {e["phase"]: int(e["instructions"]) for e in events
                  if e["name"] == "instruction boundary"}
    intervals = Counter()
    for event in events:
        if event["name"] == "instruction counter unavailable":
            raise ValueError("in-process instruction counter unavailable")
        if event["name"] == "instruction interval":
            phase = event["phase"]
            if phase.startswith(("emit ", "codegen ", "install ")):
                phase = phase.split()[0]
            intervals[phase] += int(event["instructions"])
    required = ["read SPB", "decode and verify SPB", "runtime construction", "execute inclusive", "runtime drop"]
    if any(name not in intervals for name in required):
        raise ValueError(f"missing phases: {intervals}")
    components = sum(intervals[name] for name in ("emit", "codegen", "install"))
    compilation = intervals["first-call compilation inclusive"]
    if compilation < components:
        raise ValueError("compile subphases exceed inclusive compilation")
    execution = intervals["execute inclusive"] - compilation
    if execution < 0:
        raise ValueError("nested/background compile intervals cannot be attributed")
    start, end = boundaries["main entry"], boundaries["before devtrace finish"]
    setup = end - start - sum(intervals[name] for name in required)
    table = {"process before first main snapshot": start, "host/launcher and instrumentation gaps": setup,
             "read SPB": intervals["read SPB"], "decode and verify SPB": intervals["decode and verify SPB"],
             "runtime construction (incl contracts)": intervals["runtime construction"],
             **{name: intervals[name] for name in ("emit", "codegen", "install")},
             "JIT orchestration and probes": compilation - components,
             "application and VM execution (excl compilation)": execution,
             "runtime drop": intervals["runtime drop"], "devtrace reporting and process exit": total - end}
    if any(n < 0 for n in table.values()):
        raise ValueError(f"non-monotonic counter: {table}")
    return table


def function_table(events, counters):
    units = [e for e in events if e["name"] == "unit emitted"]
    speculated = {int(e["function"]) for e in events if e["name"] == "unit speculated"}
    demanded = {int(e["function"]) for e in events if e["name"] == "unit demanded"}
    entries, closures = Counter(), Counter()
    for key, value in counters.items():
        if key.startswith("jit-calls.entry "):
            entries[int(key.rsplit(" ", 1)[1])] += value
        if key.startswith("jit-calls.closure "):
            closures[int(key.rsplit(" ", 1)[1])] += value
    calls = entries + closures
    compiled_functions = {int(e["function"]) for e in units}
    compiled_closures = {(int(e["function"]), int(e.get("captures", 0))) for e in units if e["closure"] == "true"}
    unentered_requests = [e for e in events if e["name"] == "closure entry requested"
                          and not calls[int(e["source"])]
                          and (int(e["function"]), int(e["captures"])) in compiled_closures]
    return {"emitted": len(units), "placed": counters.get("jit.functions placed", 0),
            "compiled_functions": len(compiled_functions),
            "compiled_functions_called_at_least_once": sum(calls[f] > 0 for f in compiled_functions),
            "compiled_functions_called_exactly_once": sum(calls[f] == 1 for f in compiled_functions),
            "called_at_least_once": len(calls), "called_exactly_once": sum(n == 1 for n in calls.values()),
            "stale": counters.get("jit.background units stale", 0),
            "ordinary_units_never_demanded": sum(e["closure"] == "false" and int(e["function"]) not in demanded for e in units),
            "speculated_functions_never_entered": sorted(speculated - calls.keys()),
            "closure_units_for_functions_never_entered": [e for e in units if e["closure"] == "true" and not calls[int(e["function"])]],
            "compiled_closure_requests_from_unentered_sources": unentered_requests,
            "calls_by_function": dict(calls), "closure_calls_by_function": dict(closures), "units": units}


def summary(report):
    columns = []
    for case, results in report["results"].items():
        for mode, result in results.items():
            if "attribution" in result:
                samples = result["attribution"]
                columns.append((f"{case} {mode}", samples, result))
    if not columns:
        return ""
    rows = ["| phase (retired instructions, median) | " + " | ".join(c[0] for c in columns) + " |",
            "|---|" + "---:|" * len(columns)]
    for phase in columns[0][1][0]["phases"]:
        rows.append("| " + phase + " | " + " | ".join(
            f"{statistics.median(s['phases'][phase] for s in samples):,.0f}" for _, samples, _ in columns) + " |")
    rows.append("| instrumented whole process | " + " | ".join(
        f"{statistics.median(s['whole']['instructions'] for s in samples):,.0f}" for _, samples, _ in columns) + " |")
    rows.append("| uninstrumented whole process | " + " | ".join(
        f"{statistics.median(r['instructions'] for b in result['batches'] for r in b['raw']):,.0f}"
        for _, _, result in columns) + " |")
    for _, samples, _ in columns:
        medians_sum = sum(statistics.median(s["phases"][p] for s in samples) for p in samples[0]["phases"])
        whole = statistics.median(s["whole"]["instructions"] for s in samples)
        if abs(medians_sum / whole - 1) > 0.02:
            raise ValueError("median phase table differs from whole process by more than 2%")
    return "\n".join(rows) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--std", type=Path, required=True)
    parser.add_argument("--counter", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--label", required=True, help="tag/commit and packaging/build provenance")
    parser.add_argument("--samples", type=int, choices=(5, 7), default=7)
    parser.add_argument("--batches", type=int, default=3)
    parser.add_argument("--historical-sync-jit", action="store_true",
                        help="old releases without a Sparrow interpreter or compile worker; do not label a JIT run as interpreted")
    parser.add_argument("--phases", action="store_true", help="requires a devtrace-enabled runtime from #1404")
    args = parser.parse_args()
    if args.phases and args.historical_sync_jit:
        parser.error("historical runtime cannot provide new devtrace phases")
    if args.batches < 1:
        parser.error("at least one batch required")
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("OKKAMA_", "SPARROW_CORE_"))}
    env["OKKAMA_STDLIB_DIR"] = str(args.std.resolve(strict=True))
    binaries = {name: args.bin.resolve(strict=True) / name for name in ("sparrow", "okkama")}
    report = {"label": args.label, "host": platform.platform(), "isa": platform.machine(),
              "stdlib": env["OKKAMA_STDLIB_DIR"], "binaries": {}, "results": {},
              "method": "native proc_pid_rusage; fresh processes; first run discarded per batch; no wall time"}
    for name, binary in binaries.items():
        report["binaries"][name] = {"path": str(binary), "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                                   "version": checked([binary, "--version"], env, args.out).stdout.decode().strip()}
    compiler_help = checked([binaries["okkama"], "--help"], env, args.out).stdout.decode()
    legacy_target = "--target sparrow" in compiler_help
    report["compiler_target_option"] = ["--target", "sparrow"] if legacy_target else []
    (args.out / "config-dev.json").write_bytes((FIXTURES / "config-dev.json").read_bytes())
    for case, fixture, argv, expected in [("empty", "empty.ok", [], b""),
            ("cli", "cli.ok", ["--interface", "cli", "--mode", "dev"], b"cli app v0.1 is running\n")]:
        artifact = args.out / f"{case}.spb"
        build = [binaries["okkama"], "build", "-o", artifact, FIXTURES / fixture]
        if legacy_target:
            build += ["--target", "sparrow"]
        checked(build, env, args.out)
        data = artifact.read_bytes()
        if data[:4] != b"SPRW":
            raise ValueError("compiler did not produce Sparrow bytecode")
        report.setdefault("artifacts", {})[case] = {"sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data),
            "spb_version": int.from_bytes(data[4:6], "big"),
            "fixture_sha256": hashlib.sha256((FIXTURES / fixture).read_bytes()).hexdigest()}
        command = [binaries["sparrow"], artifact, *argv]
        modes = {"jit-sync": {"SPARROW_CORE_COMPILE_THREADS": "0"},
                 "interpreter": {"SPARROW_CORE_INTERPRET": "1", "SPARROW_CORE_COMPILE_THREADS": "0"},
                 "check": {"SPARROW_CORE_COMPILE_THREADS": "0"}}
        report["results"][case] = {}
        if args.historical_sync_jit:
            modes = {"jit-default": {}, "check": {}}
            report["missing_observations"] = ["Sparrow interpreter absent", "compile worker absent; JIT is synchronous"]
        for mode, switches in modes.items():
            runenv = env | switches
            cmd = [binaries["sparrow"], "check", artifact] if mode == "check" else command
            output = b"" if mode == "check" else expected
            batches = []
            for batch in range(args.batches):
                sample(args.counter, cmd, runenv, args.out, output)
                raw = [sample(args.counter, cmd, runenv, args.out, output) for _ in range(args.samples)]
                batches.append({"raw": raw, "instructions": spread([r["instructions"] for r in raw])})
            report["results"][case][mode] = {"env": switches, "batches": batches}
            print(case, mode, [b["instructions"] for b in batches], flush=True)
        stats = checked([binaries["sparrow"], "--stats", artifact, *argv],
                        env | {"SPARROW_CORE_COMPILE_THREADS": "0"}, args.out)
        if stats.stdout != expected:
            raise ValueError("stats control output differs")
        (args.out / f"{case}-stats.txt").write_bytes(stats.stderr)
        if args.phases:
            for mode in ("jit-sync", "interpreter"):
                samples = []
                for batch in range(args.batches):
                    for index in range(args.samples + 1):
                        trace = args.out / f"trace-{case}-{mode}-{batch}-{index}"
                        runenv = env | modes[mode] | {"OKKAMA_DEV": "jit", "OKKAMA_DEV_OUT": str(trace), "SPARROW_CORE_CODE_BATCH": "0"}
                        measured = sample(args.counter, command, runenv, args.out, expected)
                        events = [json.loads(line) for line in (trace / "events.jsonl").read_text().splitlines()]
                        table = phase_table(events, measured["instructions"])
                        if index:
                            samples.append({"batch": batch, "whole": measured, "phases": table})
                report["results"][case][mode]["attribution"] = samples
                print(case, mode, "phases", {k: statistics.median(s["phases"][k] for s in samples) for k in samples[0]["phases"]}, flush=True)
            for mode in ("jit-sync",):
                trace = args.out / f"functions-{case}-{mode}"
                measured = sample(args.counter, command, env | modes[mode] | {"OKKAMA_DEV": "jit,jit-calls", "OKKAMA_DEV_OUT": str(trace)}, args.out, expected)
                events = [json.loads(line) for line in (trace / "events.jsonl").read_text().splitlines()]
                counters = json.loads((trace / "counters.json").read_text())["counters"]
                report["results"][case][mode]["functions"] = function_table(events, counters)
                print(case, mode, "functions", {k: v for k, v in report["results"][case][mode]["functions"].items() if k not in ("units", "calls_by_function", "closure_calls_by_function")}, flush=True)
        (args.out / "counts.json").write_text(json.dumps(report, indent=2) + "\n")
    raw = [sample(args.counter, [binaries["sparrow"], "--version"], env, args.out,
                  (report["binaries"]["sparrow"]["version"] + "\n").encode()) for _ in range(args.samples + 1)]
    report["version_control"] = {"raw": raw[1:], "instructions": spread([r["instructions"] for r in raw[1:]])}
    (args.out / "counts.json").write_text(json.dumps(report, indent=2) + "\n")
    table = summary(report)
    (args.out / "phases.md").write_text(table)
    print(table)


if __name__ == "__main__":
    main()
