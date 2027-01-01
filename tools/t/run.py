#!/usr/bin/env python3
"""The t/ suite (#245): self-checking Okkama programs that print TAP.

    tools/t/run.py [--configs sparrow] [--jobs N] [--cage] [FILE|DIR ...]

Every file under t/ (or the ones given) runs on every configuration:

    sparrow         okkama run with SPARROW_CORE_TIER=0: every function is
                    compiled at its first call (so do the next two)
    sparrow-passes-off Sparrow with OKKAMA_IR_PASSES=none
    sparrow-debugger   the build for a debugger on the interpreter (#1863)
    sparrow-gc-stress  Sparrow with SPARROW_CORE_GC_STRESS=1 (a collection
                    at every safepoint, freed cells poisoned)
    sparrow-interp     Sparrow's interpreter (SPARROW_CORE_INTERPRET=1, #1123)
    sparrow-interp-gc-stress  the interpreter under GC stress (twenty times
                    the timeout: it collects far more often)
    sparrow-tier    Sparrow's tier (#1515): a run starts in the interpreter and
                    compiles a function at its second call or second back edge
    sparrow-tier-gc-stress  the tier under GC stress

A run of an interpreter configuration that okkama-rs/tools/engines/interp-exceptions.txt
explains (a known divergence of the design, each line with its ticket) is
reported as skipped with its reason, not compared.

Before the run, tools/t/gen.py writes the generated families to t/gen
(`--no-generate` keeps what is there). A file prints `1..N`, then `ok K - name` or `not ok K - name` for K = 1..N in
order; `# ...` lines are diagnostics. It fails on any `not ok`, a missing or
wrong plan, a check out of order, a non-zero exit, a budget stop, or a TAP
stream that differs from the first configuration's. Runs are bounded by
`--timeout` and `--max-memory`. `--cage` wraps sparrow runs in
okkama-rs/tools/new-runtime/caged.py for local use. Files import the modules of `t/support/` (the TAP helper
`tap.ok` and modules for t/lang) through OKKAMA_IMPORT_DIRS; they are not
tests themselves.

The summary follows `prove`: one line per file, then the failures and the
totals. Exit status 0 when every file passed on every configuration.
"""
import argparse
import concurrent.futures
import os
import re
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SUITE = os.path.join(ROOT, "t")
SUPPORT = os.path.join(SUITE, "support")
OKKAMA = os.path.join(ROOT, "okkama-rs", "target", "release", "okkama")
CAGE = os.path.join(ROOT, "okkama-rs", "tools", "new-runtime", "caged.py")

# configuration: (engine, environment, binary option)
CONFIGS = {
    # `sparrow` compiles every function at its first call and `sparrow-tier` starts in the interpreter; a run without
    # the variable is between the two (50,5000, #1519).
    "sparrow": ("sparrow", {"SPARROW_CORE_TIER": "0"}, "okkama"),
    "sparrow-passes-off": ("sparrow", {"SPARROW_CORE_TIER": "0", "OKKAMA_IR_PASSES": "none"}, "okkama"),
    "sparrow-debugger": ("sparrow", {"SPARROW_CORE_INTERPRET": "1", "OKKAMA_IR_PASSES": "debugger"}, "okkama"),
    "sparrow-gc-stress": ("sparrow", {"SPARROW_CORE_TIER": "0", "SPARROW_CORE_GC_STRESS": "1"}, "okkama"),
    "sparrow-interp": ("sparrow", {"SPARROW_CORE_INTERPRET": "1"}, "okkama"),
    "sparrow-interp-gc-stress": ("sparrow", {"SPARROW_CORE_INTERPRET": "1", "SPARROW_CORE_GC_STRESS": "1"}, "okkama"),
    "sparrow-tier": ("sparrow", {"SPARROW_CORE_TIER": "2,2"}, "okkama"),
    "sparrow-tier-gc-stress": ("sparrow", {"SPARROW_CORE_TIER": "2,2", "SPARROW_CORE_GC_STRESS": "1"}, "okkama"),
}
# The variables a configuration decides. Each one's own value replaces any inherited one, and one it does not set
# is removed: a parent with SPARROW_CORE_INTERPRET=1 (the Wave's interpreter job) must not turn `sparrow` into a
# second interpreter run, which would compare the interpreter's TAP with itself.
OWNED = sorted({key for _, extra, _ in CONFIGS.values() for key in extra})


def config_env(config, base):
    """The environment of `config`'s runs: `base` without the configuration-owned variables, then the
    configuration's own."""
    env = {key: value for key, value in base.items() if key not in OWNED}
    env.update(CONFIGS[config][1])
    return env


# Timeout multiples: the interpreter under GC stress took 105 s on a file the JIT runs in 31 s (#1123). On the
# Wave's debug adapter t/gen/persistence/04 takes 121 s locally under it (the JIT under GC stress 57 s, either
# engine without stress 16-19 s) and ran out of 240 s on CI at 520 of 618 checks; a slow runner adds up to x1.86
# (#843), so ten times, 600 s, was the first guess; t/gen/persistence/06, the heaviest, still ran out of it on the
# Wave, so twenty, 1200 s: the whole suite stays in the Wave and the gate, and only a hang waits that long.
# The tier under GC stress is as slow as the JIT under it (t/lang/recursive-keys 88 s locally on that adapter), past the
# 60 s of one: ten.
TIMEOUT_SCALE = {"sparrow-interp-gc-stress": 20, "sparrow-tier-gc-stress": 10}

# #1613: these growing live graphs are walked at every stress safepoint.
# Keep their sizes (and stack-safety coverage); only the JIT stress budget changes.
# Measurements and minimal programs: tools/t/1613.md.
GC_STRESS_FILE_TIMEOUT_SCALE = {"op/split-while.ok": 20, "lang/recursive-keys.ok": 5}


def timeout_scale(path, config):
    if config == "sparrow-gc-stress":
        relative = os.path.relpath(os.path.abspath(path), SUITE).replace(os.sep, "/")
        return GC_STRESS_FILE_TIMEOUT_SCALE.get(relative, 1)
    return TIMEOUT_SCALE.get(config, 1)


def exceptions():
    """The interpreter's exceptions and their matcher (okkama-rs/tools/engines/differ.py)."""
    import importlib.util
    spec = importlib.util.spec_from_file_location("differ", os.path.join(ROOT, "okkama-rs", "tools", "engines", "differ.py"))
    differ = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(differ)
    return differ, differ.load()

PLAN = re.compile(r"^1\.\.(\d+)$")
CHECK = re.compile(r"^(not )?ok (\d+)(?: - (.*))?$")


def files(paths):
    found = []
    for path in paths or [SUITE]:
        path = os.path.abspath(path)
        if os.path.isdir(path):
            for directory, _, names in os.walk(path):
                found += [os.path.join(directory, name) for name in names if name.endswith(".ok")]
        else:
            found.append(path)
    # Support modules are imported by the tests, not run.
    return sorted(path for path in found if not path.startswith(SUPPORT + os.sep))


def tap(stdout):
    """Problems of one TAP stream and the number of checks it ran."""
    lines = [line for line in stdout.splitlines() if line and not line.startswith("#")]
    if not lines or not PLAN.match(lines[0]):
        return ["no plan `1..N` on the first line"], 0
    planned = int(PLAN.match(lines[0]).group(1))
    problems, ran = [], 0
    for line in lines[1:]:
        check = CHECK.match(line)
        if not check:
            problems.append(f"not TAP: {line[:80]}")
            continue
        ran += 1
        if int(check.group(2)) != ran:
            problems.append(f"check {check.group(2)} out of order (expected {ran})")
        if check.group(1):
            problems.append(line)
    if ran != planned:
        problems.append(f"planned {planned} checks, ran {ran}")
    return problems, ran


def run(job, args):
    path, config = job
    engine, extra, binary = CONFIGS[config]
    timeout = args.timeout * timeout_scale(path, config)
    command = [getattr(args, binary), "run", "--timeout", str(timeout),
               "--max-memory", args.max_memory, path]
    if args.cage:
        command = [sys.executable, CAGE, "--cpu-seconds", str(timeout), "--timeout", str(timeout + 30),
                   "--memory-mb", "2048", "--writable", os.path.dirname(path), "--"] + command
    env = dict(config_env(config, os.environ), OKKAMA_IMPORT_DIRS=SUPPORT, OKKAMA_STDLIB_DIR=os.path.join(ROOT, "std"),
               OKKAMA_TRACE="off")
    try:
        result = subprocess.run(command, cwd=os.path.dirname(path), env=env, capture_output=True, text=True,
                                timeout=timeout + 60)
        stdout, code, stderr = result.stdout, result.returncode, result.stderr
    except subprocess.TimeoutExpired:
        stdout, code, stderr = "", None, "timeout"
    if "SPARROW_CORE_INTERPRET" in extra:
        reason = args.differ.excepted(args.exceptions, path, None, (code, stdout + stderr))
        if reason:
            return path, config, None, [], 0, reason
    problems, ran = tap(stdout)
    if code != 0:
        problems.append(f"exit {code}: {stderr.strip().splitlines()[-1][:160] if stderr.strip() else ''}")
    return path, config, stdout, problems, ran, None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("paths", nargs="*")
    parser.add_argument("--configs", default="sparrow")
    parser.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    parser.add_argument("--okkama", default=OKKAMA)
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--max-memory", default="1G")
    parser.add_argument("--cage", action="store_true")
    parser.add_argument("--verbose", "-v", action="store_true", help="print every failing stream")
    parser.add_argument("--no-generate", action="store_true", help="keep t/gen as it is (tools/t/gen.py writes it)")
    args = parser.parse_args()
    configs = [config for config in args.configs.split(",") if config]
    unknown = [config for config in configs if config not in CONFIGS]
    if unknown:
        parser.error(f"unknown configurations: {', '.join(unknown)} (known: {', '.join(CONFIGS)})")
    # Programs run from their own directory: a binary needs an absolute path.
    for binary in sorted({CONFIGS[config][2] for config in configs}):
        option = "--" + binary.replace("_", "-")
        setattr(args, binary, os.path.abspath(getattr(args, binary)))
        if not os.access(getattr(args, binary), os.X_OK):
            parser.error(f"no okkama binary at {getattr(args, binary)} (build it or pass {option})")
    args.differ, args.exceptions = exceptions() if any("SPARROW_CORE_INTERPRET" in CONFIGS[config][1] for config in configs) else (None, [])
    if not args.no_generate:
        subprocess.run([sys.executable, os.path.join(HERE, "gen.py")], check=True, stdout=subprocess.DEVNULL)
    tests = files(args.paths)
    started = time.time()
    results = {}
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for path, config, stdout, problems, ran, skipped in pool.map(lambda job: run(job, args),
                                                                     [(path, config) for path in tests for config in configs]):
            results[(path, config)] = (stdout, problems, ran, skipped)

    width = max((len(os.path.relpath(path, ROOT)) for path in tests), default=0) + 4
    failed, checks, skips = [], 0, {}
    for path in tests:
        name = os.path.relpath(path, ROOT)
        # The first configuration that ran the file is the reference of the others.
        ran_by = [config for config in configs if results[(path, config)][3] is None]
        reference = results[(path, ran_by[0])][0] if ran_by else None
        problems, skipped = [], []
        for config in configs:
            stdout, found, ran, reason = results[(path, config)]
            if reason:
                skipped.append(config)
                skips.setdefault(reason, []).append(f"{name} ({config})")
                continue
            problems += [f"{config}: {problem}" for problem in found]
            if stdout != reference:
                problems.append(f"{config}: TAP differs from {ran_by[0]}")
        checks += results[(path, ran_by[0])][2] if ran_by else 0
        verdict = "FAILED" if problems else "ok" if not skipped else f"ok, skipped on {', '.join(skipped)}"
        print(f"{name} {'.' * (width - len(name))} {verdict}")
        if problems:
            failed.append((name, problems))
            for problem in problems[:12]:
                print(f"    {problem}")
            if args.verbose:
                for config in configs:
                    print(f"  --- {config}\n{results[(path, config)][0]}")
    elapsed = time.time() - started
    print()
    if skips:
        print("Skipped by interp-exceptions.txt:")
        for reason, names in skips.items():
            print(f"  {len(names):4}  {reason}")
            print(f"        {', '.join(names[:4])}{', ...' if len(names) > 4 else ''}")
        print()
    if failed:
        # The first reason of a file, numbers folded, so files that stop at the same rule count together.
        reasons = {}
        for name, problems in failed:
            first = next((problem for problem in problems if ": exit " in problem), problems[0])
            reasons.setdefault(re.sub(r"\d+", "N", first), []).append(name)
        print("Failures by reason:")
        for reason, names in sorted(reasons.items(), key=lambda item: (-len(item[1]), item[0])):
            print(f"  {len(names):4}  {reason[:150]}")
            print(f"        {', '.join(names[:4])}{', ...' if len(names) > 4 else ''}")
        print()
        print(f"Failed {len(failed)}/{len(tests)} files: {', '.join(name for name, _ in failed)}")
    else:
        print("All tests successful.")
    print(f"Files={len(tests)}, Tests={checks}, Configs={len(configs)} ({', '.join(configs)}), {elapsed:.1f} s")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
