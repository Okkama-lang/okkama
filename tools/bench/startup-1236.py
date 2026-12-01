#!/usr/bin/env python3
"""#1236 (branch experiment/1236-linux only, never merged): fresh-process wall time and peak RSS of two Sparrow builds on one host.

    measure.py OUT.json --build NAME=BINDIR --build NAME=BINDIR --spb NAME=FILE.spb ...
               [--startup-n 200] [--rss-n 10] [--warmup 5]

Every sample is a new process started with posix_spawn and reaped with wait4: wall time is perf_counter_ns from
spawn to reap (monotonic, ns); peak RSS is the child's ru_maxrss from wait4 (bytes on macOS, KiB on Linux, both
stored as bytes). Builds alternate in ABBA blocks so drift hits both. stdout/stderr go to /dev/null during timing;
outputs are compared once beforehand. Page cache: warm (each command runs --warmup times first); a cold filesystem
cache is not measured. Compilation is never timed: the .spb files are built before.
"""
import argparse, json, os, platform, statistics, subprocess, sys, time

def run_once(argv, env):
    devnull = os.open(os.devnull, os.O_WRONLY)
    try:
        start = time.perf_counter_ns()
        pid = os.posix_spawn(argv[0], argv, env, file_actions=[(os.POSIX_SPAWN_DUP2, devnull, 1),
                                                               (os.POSIX_SPAWN_DUP2, devnull, 2)])
        _, status, usage = os.wait4(pid, 0)
        wall = time.perf_counter_ns() - start
    finally:
        os.close(devnull)
    rss = usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
    return wall, rss, os.waitstatus_to_exitcode(status), usage.ru_utime + usage.ru_stime

def pct(values, p):
    ordered = sorted(values)
    k = (len(ordered) - 1) * p / 100
    lo, hi = int(k), min(int(k) + 1, len(ordered) - 1)
    return ordered[lo] + (ordered[hi] - ordered[lo]) * (k - lo)

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--build", action="append", required=True)
    ap.add_argument("--spb", action="append", required=True)
    ap.add_argument("--startup-n", type=int, default=200)
    ap.add_argument("--rss-n", type=int, default=10)
    ap.add_argument("--warmup", type=int, default=5)
    ap.add_argument("--startup-spb", default="00-hello")
    a = ap.parse_args()
    builds = dict(x.split("=", 1) for x in a.build)
    spbs = dict(x.split("=", 1) for x in a.spb)
    env = {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/tmp"), "LANG": "C"}
    cases = [("version", ["--version"], a.startup_n)]
    cases.append((a.startup_spb, [spbs[a.startup_spb]], a.startup_n))
    cases += [(name, [path], a.rss_n) for name, path in spbs.items() if name != a.startup_spb]
    result = {"host": {"platform": platform.platform(), "machine": platform.machine(), "python": platform.python_version(),
                       "uname": " ".join(os.uname())}, "builds": {}, "cases": {}, "units": {"wall": "ns", "rss": "bytes", "cpu": "s (user+sys)"}, "raw_columns": ["wall_ns", "rss_bytes", "exit", "cpu_s"],
              "method": __doc__.strip(), "env": env, "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
              "loadavg_start": os.getloadavg()}
    for name, bindir in builds.items():
        sparrow = os.path.join(bindir, "sparrow")
        version = subprocess.run([sparrow, "--version"], capture_output=True, text=True, env=env).stdout.strip()
        digest = subprocess.run(["shasum", "-a", "256", sparrow], capture_output=True, text=True).stdout.split()[0]
        result["builds"][name] = {"sparrow": sparrow, "version": version, "sha256": digest}
    for case, args, n in cases:
        outputs = {}
        for name, info in result["builds"].items():
            proc = subprocess.run([info["sparrow"], *args], capture_output=True, env=env)
            outputs[name] = (proc.returncode, proc.stdout if case != "version" else b"")
            for _ in range(a.warmup):
                run_once([info["sparrow"], *args], env)
        same = len({v for v in outputs.values()}) == 1
        samples = {name: [] for name in builds}
        order = list(builds)
        for i in range(n):
            # Every build takes every position equally often (with 3 builds, plain ABBA kept one build always in the
            # middle: candidate-round-*.json show that bias, +0.9% on 00-hello, gone in the pair rounds).
            k = len(order)
            block = order[i % k:] + order[:i % k]
            if (i // k) % 2:
                block = block[::-1]
            for name in block:
                samples[name].append(run_once([result["builds"][name]["sparrow"], *args], env))
        entry = {"args": args, "n": n, "outputs_equal": same, "exit": {k: v[0] for k, v in outputs.items()}, "builds": {}}
        for name, rows in samples.items():
            walls = [r[0] for r in rows]; rss = [r[1] for r in rows]
            entry["builds"][name] = {
                "wall_ns": {"median": statistics.median(walls), "p95": pct(walls, 95), "min": min(walls), "max": max(walls)},
                "rss_bytes": {"median": statistics.median(rss), "max": max(rss), "min": min(rss)},
                "exit_codes": sorted({r[2] for r in rows}), "raw": rows}
        result["cases"][case] = entry
        print(case, {k: (round(v["wall_ns"]["median"] / 1e6, 3), round(v["wall_ns"]["p95"] / 1e6, 3),
                         round(v["rss_bytes"]["max"] / 2**20, 2)) for k, v in entry["builds"].items()},
              "outputs_equal" if same else "OUTPUTS DIFFER", flush=True)
    result["loadavg_end"] = os.getloadavg()
    result["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    json.dump(result, open(a.out, "w"), indent=1)

main()
