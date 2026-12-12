#!/usr/bin/env python3
"""#1404: confirm two already-built release endpoints in alternating fresh-process pairs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from counts import sample, spread  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True, help="directory containing counts.json and its SPBs")
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--counter", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--samples", choices=(5, 7), type=int, default=7)
    args = parser.parse_args()
    sources = [args.baseline.resolve(), args.candidate.resolve()]
    reports = [json.loads((directory / "counts.json").read_text()) for directory in sources]
    clean = {k: v for k, v in os.environ.items() if not k.startswith(("OKKAMA_", "SPARROW_CORE_"))}
    result = {"method": "3 batches of alternating fresh-process pairs; first pair discarded; retired instructions only",
              "toolchains": reports, "results": {}}
    for report in reports:
        binary = report["binaries"]["sparrow"]
        if hashlib.sha256(Path(binary["path"]).read_bytes()).hexdigest() != binary["sha256"]:
            raise ValueError("runtime changed since the endpoint series")
    for case, argv, expected in [("empty", [], b""), ("cli", ["--interface", "cli", "--mode", "dev"], b"cli app v0.1 is running\n")]:
        commands, envs = [], []
        for directory, report in zip(sources, reports):
            artifact = directory / f"{case}.spb"
            if hashlib.sha256(artifact.read_bytes()).hexdigest() != report["artifacts"][case]["sha256"]:
                raise ValueError("artifact changed since endpoint series")
            commands.append([report["binaries"]["sparrow"]["path"], artifact, *argv])
            envs.append(clean | {"OKKAMA_STDLIB_DIR": report["stdlib"], "SPARROW_CORE_COMPILE_THREADS": "0"})
        batches = []
        for batch in range(3):
            pairs = []
            for index in range(args.samples + 1):
                pair = [None, None]
                order = (0, 1) if (index + batch) % 2 == 0 else (1, 0)
                for side in order:
                    pair[side] = sample(args.counter, commands[side], envs[side], sources[side], expected)
                if index:
                    pairs.append(pair)
            base = spread([p[0]["instructions"] for p in pairs])
            candidate = spread([p[1]["instructions"] for p in pairs])
            ratio = statistics.median(p[1]["instructions"] / p[0]["instructions"] for p in pairs)
            batches.append({"raw_pairs": pairs, "baseline": base, "candidate": candidate, "median_paired_ratio": ratio})
            print(case, batch, base, candidate, "paired ratio", ratio, flush=True)
        result["results"][case] = batches
    args.out.write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
