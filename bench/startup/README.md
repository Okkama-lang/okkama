# Release startup scenarios

Run this **before tagging every release**, in addition to the regular test gate
and warmed microbenchmarks. Attach the JSON to the release evidence for the
exact candidate commit. A successful script run means outcomes matched and
measurements were collected; it is not itself a performance approval.

The control is an empty program. The realistic short CLI parses two options,
reads and parses a local JSON config, prints one line and exits. Each binary
builds the same sources against its own shipped stdlib. The timer starts before
launching a fresh Sparrow process on the ready `.spb` and stops after exit.
Build time is not included. Measure default JIT and interpreter separately.

```sh
python3 bench/startup/run.py \
  --baseline-bin /path/to/previous/bin --baseline-std /path/to/previous/std \
  --candidate-bin /path/to/candidate/bin --candidate-std /path/to/candidate/std \
  --out startup-ab.json
```

Use the previous published release and the release-profile binaries plus stdlib
for the exact candidate, on the same otherwise idle **native** machine. Record the
baseline tag, candidate SHA and hardware model alongside the JSON. Do not use
an emulated devcontainer or a shared CI timing run as the release baseline.
Pairs alternate execution order; two unreported pairs prime file caches, not
the JIT, which starts fresh on every launch. Both exit status and output are
checked. Keep the raw samples as well as the absolute medians and the paired
difference.

Compare both the absolute CLI latency and the change versus the previous release.
If either looks worse than the established baseline beyond run-to-run noise,
repeat on the same machine and investigate before tagging. Until a release
budget is agreed, record the decision and evidence explicitly; do not silently
treat a missing or inconclusive report as green. See [#1404](https://github.com/Okkama-lang/okkama/issues/1404)
for the existing startup cost and historical investigation. Don't mix this
pre-release check with warmed throughput or attribute a container result to JIT
without a native control.

## #1404: counts on a shared native macOS host

Use `counts.py`, not the latency script above, for Phase A. It builds each fixture
with the supplied compiler/std, checks stdout and exit status, and collects three
batches of seven fresh-process instruction counts (one discarded launch per batch).
Compile `tools/profile/macos-startup-count.c` with `cc -O2`; it is the unchanged
#1173 child-counter helper. Release builds **and the entire measurement batch** must
run under `lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock`.

```sh
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
  python3 bench/startup/counts.py --bin /path/to/release --std /matching/std \
  --counter /path/to/startup-count --out /path/to/results \
  --label 'tag/commit; shipped or rebuilt; profile/flags' --phases
```

`--phases` requires #1404's devtrace-enabled binary (plain Cargo release, no
`--cfg okkama_release`). It separates emit/codegen/install from inclusive execution,
uses `SPARROW_CORE_COMPILE_THREADS=0` for attribution, and writes a separate
`jit-calls` diagnostic run because counting calls changes emitted code. Raw JSON,
per-function CLIF sizes/parameters, `--stats` output and traces are preserved.
`jit compile` still means emission; `jit codegen` is a separate timer. Timers are
diagnostic only and are not performance evidence under load.

For v0.5.8/v0.6.0 use `--historical-sync-jit` without `--phases`: those runtimes have
neither a Sparrow interpreter nor a background compiler. Missing controls are
explicitly recorded. Never assume an old binary recognizes a current env switch.
Historical binaries must come with their own stdlib; do not reuse SPB across versions
without proving format and ABI compatibility. See [the Phase A record](1404-phase-a.md)
for methodology, provenance, outstanding work and environmental restrictions.

Confirm the historical boundary with alternating pairs after both version-matched
SPBs/binaries have been collected (each directory has its own `counts.json` and SPBs):

```sh
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
  python3 bench/startup/pair_counts.py \
  --baseline /path/to/v0.5.8/counts --candidate /path/to/v0.6.0/counts \
  --counter /path/to/startup-count --out /path/to/boundary-pairs.json
```

This takes three batches of seven alternating fresh-process pairs, discards the
first pair of each batch, checks artifact/runtime hashes, and preserves raw counts,
footprints and paired ratios. It does not time processes or label an ignored old
interpreter switch as an engine comparison.
