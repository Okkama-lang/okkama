#!/usr/bin/env python3
"""#1404 Part B: fresh-process instruction counts and JIT unit tables of the CLI fixture, per configuration.

Each configuration is a set of environment switches on ONE binary (Fable §19.5). Samples alternate between the
configurations round by round; the first round is discarded. A traced run per configuration (`OKKAMA_DEV=jit`)
gives the unit table; at worker=0 it also gives emit/codegen instructions per unit, their fit `a + b × CLIF`, and
Cranelift's pass split. Run the whole batch under `lockf -k .../bench.lock`.

    partb.py --bin DIR --std STD --counter startup-count --out DIR \
        --config base: --config worker0:SPARROW_CORE_COMPILE_THREADS=0 [--samples 7]
"""
import argparse
import json
import os
import shutil
import statistics
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

FIXTURES = Path(__file__).resolve().parent
PREFIX = "OKKAMA_STARTUP_COUNT "


def run(command, env, cwd):
    return subprocess.run([str(x) for x in command], env=env, cwd=cwd, capture_output=True, check=True, timeout=300)


def sample(counter, command, env, cwd, expected):
    result = run([counter, *command], env, cwd)
    lines = [line[len(PREFIX):] for line in result.stderr.decode(errors="replace").splitlines() if line.startswith(PREFIX)]
    if result.stdout != expected or len(lines) != 1:
        raise ValueError(f"invalid sample {command}: {result.stdout!r} {result.stderr[-400:]!r}")
    return json.loads(lines[0])


def parse_config(text):
    name, _, switches = text.partition(":")
    env = dict(item.split("=", 1) for item in switches.split(",") if item)
    return name, env


def fit(points):
    """Least squares y = a + b x over (x, y)."""
    n = len(points)
    mx = sum(x for x, _ in points) / n
    my = sum(y for _, y in points) / n
    sxx = sum((x - mx) ** 2 for x, _ in points)
    b = sum((x - mx) * (y - my) for x, y in points) / sxx
    a = my - b * mx
    ss = sum((y - my) ** 2 for _, y in points)
    res = sum((y - a - b * x) ** 2 for x, y in points)
    return {"a": a, "b": b, "r2": 1 - res / ss if ss else 1.0, "n": n}


def unit_table(events, counters):
    units = [e for e in events if e["name"] == "unit emitted"]
    demanded = {int(e["function"]) for e in events if e["name"] == "unit demanded"}
    speculated = [int(e["function"]) for e in events if e["name"] == "unit speculated"]
    placed = [e for e in events if e["name"] == "code placed"]
    requests = [e for e in events if e["name"] == "closure entry requested"]
    closure_units = [e for e in units if e["closure"] == "true"]
    unentered_requests = {(int(e["function"]), int(e["captures"])) for e in requests if int(e["source"]) not in demanded}
    entered_requests = {(int(e["function"]), int(e["captures"])) for e in requests if int(e["source"]) in demanded}
    return {
        "units emitted": len(units),
        "ordinary units emitted": sum(e["closure"] == "false" for e in units),
        "closure-entry units emitted": len(closure_units),
        "units placed": len(placed),
        "speculated (background units emitted)": counters.get("jit.background units emitted", 0),
        "background units compiled": counters.get("jit.background units compiled", 0),
        "background units taken back": counters.get("jit.background units taken back", 0),
        "background units stale": counters.get("jit.background units stale", 0),
        "ordinary units never demanded": sum(e["closure"] == "false" and int(e["function"]) not in demanded for e in units),
        "speculated functions never demanded": len(set(speculated) - demanded),
        "closure entries of unentered producers": sum(
            1 for e in closure_units if (int(e["function"]), int(e["captures"])) in unentered_requests - entered_requests),
        "closure entries held (never released)": counters.get("jit.closure entries held", 0),
        "CLIF instructions emitted": sum(int(e["instructions"]) for e in units),
        "machine code bytes placed": sum(int(e["bytes"]) for e in placed),
    }


def per_unit(events):
    """worker=0 only: each unit's emit and codegen instruction deltas, in emission order."""
    rows, current = [], None
    for event in events:
        if event["name"] == "unit emitted":
            current = {"symbol": event["fn"], "function": int(event["function"]), "closure": event["closure"] == "true",
                       "version": event["version"], "clif": int(event["instructions"]), "blocks": int(event["blocks"]),
                       "block_parameters": int(event["block_parameters"]), "has_loop": event.get("has_loop") == "true"}
            rows.append(current)
        elif event["name"] == "instruction interval" and current is not None:
            kind, _, symbol = event["phase"].partition(" ")
            if kind in ("emit", "codegen") and symbol == current["symbol"] and kind not in current:
                current[kind] = int(event["instructions"])
    return [r for r in rows if "emit" in r and "codegen" in r]


def passes(counters):
    table = {k[len("jit.codegen pass: "):]: v for k, v in counters.items() if k.startswith("jit.codegen pass: ")}
    total = sum(table.values())
    return {k: {"instructions": v, "share": v / total} for k, v in sorted(table.items(), key=lambda kv: -kv[1])} if total else {}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--std", type=Path, required=True)
    parser.add_argument("--counter", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--config", action="append", required=True, help="NAME:K=V,K=V (empty after the colon: defaults)")
    parser.add_argument("--samples", type=int, default=7)
    parser.add_argument("--program", default="cli", choices=["cli", "empty"])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("SPARROW_CORE_", "OKKAMA_DEV"))}
    env["OKKAMA_STDLIB_DIR"] = str(args.std.resolve())
    (args.out / "config-dev.json").write_bytes((FIXTURES / "config-dev.json").read_bytes())
    artifact = args.out / f"{args.program}.spb"
    run([args.bin / "okkama", "build", "-o", artifact, FIXTURES / f"{args.program}.ok"], env, args.out)
    argv, expected = ([], b"") if args.program == "empty" else (["--interface", "cli", "--mode", "dev"], b"cli app v0.1 is running\n")
    command = [args.bin / "sparrow", artifact, *argv]
    configs = [parse_config(c) for c in args.config]
    raw = defaultdict(list)
    for round_ in range(args.samples + 1):
        for name, switches in configs:
            measured = sample(args.counter, command, env | switches, args.out, expected)
            if round_:
                raw[name].append(measured)
    report = {"command": [str(c) for c in command], "configs": {}}
    for name, switches in configs:
        instructions = [r["instructions"] for r in raw[name]]
        footprint = [r["footprint"] for r in raw[name]]
        median = statistics.median(instructions)
        entry = {"env": switches, "instructions": {"median": median, "min": min(instructions), "max": max(instructions),
                                                    "range_percent": 100 * (max(instructions) - min(instructions)) / median,
                                                    "raw": instructions},
                 "footprint_median": statistics.median(footprint)}
        trace = args.out / f"trace-{name}"
        shutil.rmtree(trace, ignore_errors=True)
        run(command, env | switches | {"OKKAMA_DEV": "jit", "OKKAMA_DEV_OUT": str(trace)}, args.out)
        events = [json.loads(line) for line in (trace / "events.jsonl").read_text().splitlines()]
        events = [e | e.get("fields", {}) for e in events]
        counters = json.loads((trace / "counters.json").read_text())["counters"]
        entry["units"] = unit_table(events, counters)
        entry["sizes"] = sorted((e["fn"], e.get("rider", "false"), int(e["bytes"])) for e in events if e["name"] == "code placed")
        if switches.get("SPARROW_CORE_COMPILE_THREADS") == "0":
            rows = per_unit(events)
            entry["per_unit"] = rows
            entry["fit_emit"] = fit([(r["clif"], r["emit"]) for r in rows])
            entry["fit_codegen"] = fit([(r["clif"], r["codegen"]) for r in rows])
            for loop in (True, False):
                chosen = [r for r in rows if r["has_loop"] == loop and r["clif"] > 0]
                if len(chosen) > 2:
                    entry[f"fit_codegen_loop_{loop}"] = fit([(r["clif"], r["codegen"]) for r in chosen])
            entry["passes"] = passes(counters)
        report["configs"][name] = entry
        print(f"{name:24} median {median / 1e6:9.3f}M  range {entry['instructions']['range_percent']:.3f}%  "
              f"units {entry['units']['units emitted']}/{entry['units']['units placed']}", flush=True)
    (args.out / "partb.json").write_text(json.dumps(report, indent=1))


if __name__ == "__main__":
    main()
