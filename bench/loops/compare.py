#!/usr/bin/env python3
"""Basic loops, branches, calls and role dispatch: Sparrow against Go (#1524).

    OKKAMA_STDLIB_DIR=std python3 bench/loops/compare.py --okkama PATH NAME=PATH/sparrow [NAME=PATH/sparrow ...]

Builds both programs into a temporary directory, runs every kernel of every engine in turn, checks that all results
are equal and prints the best time of a step in nanoseconds. `--json FILE` keeps all samples. On macOS the retired
instructions of a step are printed too.
"""
import argparse, json, platform, re, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
# Steps of one call of each kernel.
STEPS = {'for-range': 20e6, 'loop': 20e6, 'for-array': 10e6, 'array-index': 10e6, 'reduce': 10e6, 'map': 10e6, 'filter': 10e6,
         'chain': 10e6, 'search': 10e6, 'plain': 20e6, 'branch': 20e6, 'rem': 20e6, 'divisible': 20e6, 'branches': 10e6,
         'fib': 7.05e6, 'role': 10e6, 'alloc': 1e6}


def run(command, kernel):
    timed = ['/usr/bin/time', '-l'] if platform.system() == 'Darwin' else []
    result = subprocess.run(timed + command + [kernel], capture_output=True, text=True)
    if result.returncode:
        sys.exit(f'{command[0]} {kernel}: {result.stderr[:800]}')
    samples = [line.split() for line in result.stdout.splitlines()]
    retired = re.search(r'(\d+)\s+instructions retired', result.stderr)
    return [int(time) for _, time, _ in samples], {value for _, _, value in samples}, int(retired[1]) / len(samples) if retired else None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('engines', nargs='+', metavar='NAME=SPARROW')
    parser.add_argument('--okkama', default='okkama')
    parser.add_argument('--rounds', type=int, default=3)
    parser.add_argument('--only', help='comma list of kernels')
    parser.add_argument('--json')
    args = parser.parse_args()
    kernels = args.only.split(',') if args.only else list(STEPS)
    if unknown := set(kernels) - set(STEPS):
        parser.error(f'unknown kernels: {", ".join(sorted(unknown))}')
    with tempfile.TemporaryDirectory() as work:
        program, go = f'{work}/loops.spb', f'{work}/loops-go'
        subprocess.run([args.okkama, 'build', str(HERE / 'loops.ok'), '-o', program], check=True)
        subprocess.run(['go', 'build', '-o', go, str(HERE / 'main.go')], check=True)
        engines = {'Go': [go], **{name: [path, program] for name, path in (e.split('=', 1) for e in args.engines)}}
        times, retired, values = {}, {}, {}
        for _ in range(args.rounds):
            for kernel in kernels:
                for name, command in engines.items():
                    samples, results, instructions = run(command, kernel)
                    times.setdefault((kernel, name), []).extend(samples)
                    values.setdefault(kernel, set()).update(results)
                    if instructions:
                        retired[kernel, name] = instructions
    wrong = [kernel for kernel, found in values.items() if len(found) != 1]
    if wrong:
        sys.exit(f'results differ: {wrong}')
    print(f'{"ns per step":12}' + ''.join(f'{name:>12}' for name in engines) + '   times Go / instructions per step')
    for kernel in kernels:
        best = [min(times[kernel, name]) / STEPS[kernel] for name in engines]
        ratios = ' '.join(f'{value / best[0]:.1f}x' for value in best[1:])
        counts = ' '.join(f'{retired[kernel, name] / STEPS[kernel]:.1f}' for name in engines if (kernel, name) in retired)
        print(f'{kernel:12}' + ''.join(f'{value:12.2f}' for value in best) + f'   {ratios}  |  {counts}')
    if args.json:
        rows = [{'kernel': k, 'engine': e, 'steps': STEPS[k], 'ns': samples, 'instructions': retired.get((k, e))} for (k, e), samples in times.items()]
        Path(args.json).write_text(json.dumps({'machine': platform.platform(), 'engines': engines, 'samples': rows}, indent=1))


if __name__ == '__main__':
    main()
