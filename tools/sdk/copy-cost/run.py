#!/usr/bin/env python3
"""What an `@byte` crossing ABI 1 costs the VM thread (#1300, #1334), apart from everything else an extension does.

Builds the extension next to this file (`take` copies its argument into the job in `prepare`, `give` fills a vector
on the blocking pool that `complete` copies into an Okkama array), then, for each size, runs one program that calls
`give` and `take` ROUNDS times, with OKKAMA_DEV=runtime. The host reports every extension callback over 1 ms with
its duration ("slow extension callback"): that is the VM thread's time in `complete` of `give` (allocate, copy,
drop the job's vector) and in `prepare` of `take` (copy). Nothing else runs in those callbacks; decoding, pool
scheduling and collections are outside them. A callback under 1 ms is not reported and shows as "<1".

The program's own wall time per call is printed as well (it includes the pool's round trip and, for `give`,
filling the vector on the pool), as an upper bound.

usage: run.py --okkama PATH [--sizes 1,2,4,8,16,32,48,64] [--rounds 5] [--target DIR] [--out DIR]
PATH must be a development or CI build (devtrace compiled in), not a release build made with --cfg okkama_release.
The repository's std is used unless OKKAMA_STDLIB_DIR is set.
"""
import argparse, json, os, platform, statistics, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
DYLIB = "dylib" if platform.system() == "Darwin" else "so"

PROGRAM = """module copy_probe;
import "./native" take take, give;
import "io/stdout" take Stdout;
import "time/clock" take SystemClock;

async main() is int {
    let clock = SystemClock();
    let size = SIZE;
    for 0..ROUNDS -> round {
        let start = clock.monotonic_instant();
        let made = await give(size: size);
        let given = clock.monotonic_instant();
        let length = await take(value: made);
        let taken = clock.monotonic_instant();
        confirm length == size;
        Stdout().writeln("round ", round.string(), " give_us ", (given.minus(start).nanoseconds() / 1000).int().string(),
            " take_us ", (taken.minus(given).nanoseconds() / 1000).int().string());
    }
    0;
}
"""


def build(target):
    command = ["cargo", "build", "--release", "--locked", "--target-dir", str(target)]
    subprocess.run(command, cwd=HERE, check=True)
    return target / "release" / f"libokkama_copy_cost.{DYLIB}"


def ms(values):
    return f"{statistics.median(values) / 1000:7.2f}" if values else "     <1"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--okkama", required=True)
    parser.add_argument("--sizes", default="1,2,4,8,16,32,48,64")
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--target", type=Path, default=HERE / "target")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    library = build(args.target.resolve())
    out = Path(args.out or tempfile.mkdtemp(prefix="okkama-copy-cost-")).resolve()
    out.mkdir(parents=True, exist_ok=True)
    (out / "native.ok").write_text((HERE / "native.ok").read_text())
    print(f"# {platform.system()} {platform.machine()}, {args.rounds} rounds a size; VM-thread callback time in ms "
          "(first round / median / max of the rounds over 1 ms), wall time of the await in ms (median)", flush=True)
    print(f"{'MiB':>4}  {'complete of give (result)':>34}  {'prepare of take (argument)':>34}  "
          f"{'give wall':>9}  {'take wall':>9}")
    for mib in [int(s) for s in args.sizes.split(",")]:
        size = mib << 20
        program = out / f"copy-{mib}.ok"
        program.write_text(PROGRAM.replace("SIZE", str(size)).replace("ROUNDS", str(args.rounds)))
        trace = out / f"dev-{mib}"
        env = dict(os.environ, OKKAMA_DEV="runtime", OKKAMA_DEV_OUT=str(trace))
        env.setdefault("OKKAMA_STDLIB_DIR", str(HERE.parent.parent.parent / "std"))
        run = subprocess.run([args.okkama, "run", "--ext", str(library), str(program)], capture_output=True,
                             text=True, env=env)
        if run.returncode != 0:
            sys.exit(f"{program}: exit {run.returncode}\n{run.stdout}\n{run.stderr}")
        wall = {"give": [], "take": []}
        for line in run.stdout.splitlines():
            words = line.split()
            if words[:1] == ["round"]:
                wall["give"].append(int(words[3]))
                wall["take"].append(int(words[5]))
        if len(wall["give"]) != args.rounds:
            sys.exit(f"{program}: expected {args.rounds} rounds\n{run.stdout}")
        if "okkama-dev:" not in run.stderr:
            sys.exit(f"{args.okkama} reported no devtrace summary: a release build (--cfg okkama_release)?")
        slow = {"give": [], "take": []}
        events = trace / "events.jsonl"
        for line in events.read_text().splitlines() if events.exists() else []:
            event = json.loads(line)
            if event.get("name") == "slow extension callback":
                name = str(event.get("symbol", "")).split("::")[-1].split("/")[0]
                if name in slow:
                    slow[name].append(int(event["micros"]))

        def cell(values):
            if not values:
                return "<1"
            text = f"{values[0] / 1000:.2f} / {statistics.median(values) / 1000:.2f} / {max(values) / 1000:.2f}"
            return text if len(values) == args.rounds else f"{text} ({len(values)} of {args.rounds} over 1)"

        print(f"{mib:>4}  {cell(slow['give']):>34}  {cell(slow['take']):>34}  {ms(wall['give']):>9}  "
              f"{ms(wall['take']):>9}", flush=True)


main()
