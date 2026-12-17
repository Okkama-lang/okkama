# Micro-benchmarks (protocol v2)

The suite contains **72 language programs** and **709 std/builtin programs**.
`manifest.json` is the machine-readable inventory. `coverage.py` reports declared
measurement targets, not incidental imports or whole-module API coverage.

These measure **optimized composite iterations**, including the loop, checksum,
any per-iteration construction and dispatch. They do not directly measure an
isolated CPU instruction, allocation, compiler phase or raw method-call latency.
The compiler may legally inline, fold, hoist or eliminate work. Inspect generated
code and use separate instrumentation before attributing a change to one operation.

## Protocol and measurements

All programs import `support/harness.ok`. Arguments are `N WARMUP`, with positive
N and nonnegative WARMUP. A single Bench instance runs the warmup and the measured
batch. Input parsing, fixture construction, printing and process startup are
outside the reported clock interval. The interval still includes the call into
Bench, GC, scheduler work and any compilation/tier transitions occurring inside it.
The warmup checksum is printed too, so warmup is observable.
The interval ends at the clock read in `Measurement.elapsed_since`, which `start()` runs once before it reads
the start instant, so the first call into the clock path and its compile fall before the interval (#1085).
Measured on 0.6.5 at N=25k/100k, the constant left in the interval went 1.25 → 0.38 ms on baseline with
`SPARROW_CORE_NO_INLINE=main` (the lazy compile of `finish` itself) and 1.40 → 0.51 ms on async-await, where the rest
is the async path after the loop, not the harness. At the release N (4·10⁶) that is below 0.13 ns/iteration; at
N ≤ 10⁵ judge a cell by its slope over two N.

Output is exactly:

```
micro-v2 N WARMUP ELAPSED_NS CHECKSUM WARMUP_CHECKSUM
```

This is a **warmed batch**, not proof of stationary steady state. JIT compilation
may still occur during measurement. Establish warmup sensitivity with W/2W/4W and inspect
compilation/GC counters in separate diagnostic runs. Do not mix instrumented and
uninstrumented samples or subtract JIT timing from wall time to invent steady state.

`oracles.py` specifies independent expected checksums for every case and N.
The runner checks both warmup and measurement. Before timed samples it checks
N=17 and N=31. Matching engine failures or matching wrong answers are never success.
These checksums catch important errors but do not prove that all intended work
survived optimization; full semantic tests remain necessary.

The primary result is **gross ns/iteration**. There is **no automatic baseline
subtraction**. `baseline` contains recursion, arithmetic and checksum accumulation;
it is not an empty loop and is not interchangeable with async loops or allocators.
`baseline-async` provides a separate successor/for-loop control. Use both as
context, not as a universal correction. Negative differences are not clamped into
fictional zero-cost operations.

`event-many-waiters` measures one batch of eight tasks per iteration, not one task.
N is identical across engines; there is no hidden N/8 adjustment. Preserve N when
comparing because it can change input distribution, GC frequency and JIT behavior.

## Running safely

The runner requires Docker and a **Linux** Okkama installation. It never falls
back to host execution and does not lower priority with `taskpolicy`.
The image must already exist locally and contain the runtime dependencies, Python
for debugging if desired, and `sha256sum`.

```sh
python3 run.py --image okkama-dev \
  --toolchain /path/to/frozen-linux-install \
  --stdlib /path/to/matching-stdlib \
  --okkama /toolchain/bin/okkama \
  --engines sparrow --runs 7 --n 10000 --warmup 10000 \
  --label candidate-unique-id --build-profile "release fat-LTO" --revision COMMIT
```

Build the toolchain as the packages are, with `toolchain.sh WORKTREE OUT [LAYOUT_SEED]`: fat LTO release,
`--cfg okkama_release -C force-frame-pointers=yes`, `-p okkama-cli -p sparrow-cli -p blade-cli`, in the `okkama-dev`
image, with the std of that worktree. A positive `LAYOUT_SEED` links with rust-lld and `--shuffle-sections=*=SEED`:
the same code with its functions in another order (#1086). A release A/B builds each version twice (seeds 1 and 2)
and runs one campaign per binary in the order A1 B1 B2 A2; `report.py` gives each cell the spread of its per-binary
medians («бинарник ±x%») and widens the noise band to twice it, so a change that only follows the runtime's own
layout (the v0.6.1 array-plus gap, #933) reads as noise. Without `okkama_release`
devtrace stays compiled in and its gates cost the Future, await and allocation helpers 2–5% (#1025: the 0.6.4
report's "async 4–6% slower" was this). The runner records `toolchain.devtrace` (the binary carries the name of
`OKKAMA_DEV_OUT` only then), warns, and compares such a campaign with no other.

After the build `toolchain.sh` runs `frame-check.sh` on the binary: `ops::rt_exec` runs every generic instruction,
and its frame must stay under 1 KiB with no stack probe. Up to 0.7.3 an inlined `worker::spawn` put a whole `Runtime`
on that frame (12–13 KB, probed page by page), so any change of the runtime's size moved unrelated cells by 10–30%
(docs/map/decisions.md). The check fails the build of a tree that carries `frame-check.sh` (a candidate) and only warns for an older tree,
so a baseline from before the fix still builds.

Alternatively, use a compiler already installed in an immutable image and pass
its absolute container path without `--toolchain`. An external toolchain requires
an explicit std directory; it must be a complete matching installation, not a
host macOS binary. The runner does not silently borrow std from `okkama-new`.
Crypto-dependent programs also require the matching native library in that installation.

Since 0.6.0 Sparrow is the only engine and `okkama run` has no
`--engine`; the runner passes it only to an older toolchain that knows it (whose default before #584 was IR). `--only NAME,NAME` validates all
names; `--plan` prints the selection without executing it. `--n` is now one positive
integer, not the old per-engine assignment string. Sparrow source setup occurs
outside the internal measured interval; it can still affect process history.

Every invocation has a wall deadline, CPU-time ulimit, CPU quota, memory+swap cap,
PID/FD caps, bounded stdout/stderr, no network, read-only root/source/toolchain and
a limited temporary filesystem. The runner explicitly removes the named container
on completion/error/timeout; killing the Docker CLI alone is insufficient.
No credentials, home or Docker socket are mounted. Resource failures invalidate
measurement; they are not timing samples. Do not change the machine's resource
limits between baseline and candidate.

**Do not benchmark while a gate, rebuild or other benchmark is running.** One CPU
of container quota is not a dedicated CPU. Record host load and thermal/power
conditions externally when producing release evidence. Container limits preserve
safety and reproducibility, not immunity to shared-host noise.

## Noise, GC and comparison

The runner shuffles program/engine order each round with a recorded seed and
stores every elapsed/checksum sample. At least three runs are required; seven is
the default. Median, range, MAD and full-range spread are preserved.

A complete cell is `VALID` only if every batch lasts at least `--min-ms` (default
10 ms) and full-range spread is at most 10%. Otherwise it is `INCONCLUSIVE`.
A failed or partial cell is `INVALID`; an earlier successful sample cannot overwrite
that state. Campaign `COMPLETE` means execution completed, not every cell is stable.
For automated release checks use `--require-valid`: exit 2 means at least one
cell remains inconclusive; exit 1 means an invalid execution/campaign.

For allocation-sensitive `closure-create` and `array-literal`, run **separate
N/2N/4N campaigns**, inspect raw sample distributions and GC/JIT diagnostic runs,
and look for a stable per-iteration region. Do not select the minimum, discard
slow GC samples, force a collection just for one candidate, or increase N until
a preferred result appears. Increasing N can also increase GC work or memory.
The runner refuses to call a visibly noisy series a speedup; it does not claim
that GC is the cause without counter evidence.

`--compare results/OLD.json` compares the same gross metric it reports. It checks
protocol, suite hashes, environment, N and warmup first. Std changes make the
comparison incompatible by default; diagnose a deliberate combined compiler+std
change separately. Raw artifact provenance is still retained for investigation.
A change must exceed 10% and twice the larger full-range spread. This is a
**conservative heuristic, not a confidence interval or statistical significance**.
`INCOMPATIBLE`, `INCONCLUSIVE` and `WITHIN_NOISE` must not be presented as a win.

### Code layout (#933)

Sparrow places every compiled function on a page of its own, at the same offset
(`SPARROW_CORE_CODE_SHIFT`, 0 by default), so the alignment of every instruction
within its page and cache line belongs to the function's own code and does not
depend on what was compiled before it. Only the page number follows the compile order.

`--placements 0,64,1024` runs each cell under those machine-code shifts in bytes:
`--runs` is split evenly between them (a multiple of their count, at least two
runs each), and every round runs every cell under every placement, shuffled
together, so a burst of host load falls on all placements alike. A cell then
records `layout` (the median per placement) and `layout_spread` (their
max/min − 1), and the runner prints it. The full-range spread, and so the
comparison band, covers every placement. Campaigns with different placements are
incompatible; report.py shows both sides' layout spread next to the run spread.
A toolchain older than 0.6.5 ignores the switch, so its layout spread is run noise.

### Stack depth (#1549)

A thread's stack starts on a page, so the place of a runtime function's locals within a page depends only on the
frames above them: it is the same in every run and passes the spread check. In 0.10.0 `int-big` was 23% slower with
the tier on only because a three-word struct crossed a page boundary there; the machine code was the same.

`--stacks 0,1360,2720` runs each cell under those shifts of the VM thread's stack (`SPARROW_CORE_STACK_SHIFT`, 0 to
4095 bytes, rounded down to 16), as `--placements` does with the code; with both, each stack runs with each
placement, and `--runs` is a multiple of their product. The runs of one layout decide whether a cell is `VALID`.
A cell whose per-layout medians differ by more than 10% is **layout-sensitive**: its value is the median over
all the layouts, and a difference inside its own spread is reported as `LAYOUT_SENSITIVE`, not as a change.
A toolchain older than 0.11 ignores the switch: sweep the depth of the calls around the loop there.

What the placements do not cover: in v0.6.1, `array-plus` ran 77–83 ns with
inlining into `main` and 60–66 ns with `SPARROW_CORE_NO_INLINE=main` on every
JIT placement tried (other pages, shifts 64/1024 bytes, 16 KiB granule), with
heap pages 4/64 KiB-aligned, after allocator padding and stack shifts; an
unrelated edit to the Rust runtime removed the gap (62.9 / 63.8 ns). That
lottery lives in the layout of the ahead-of-time runtime binary, which a runtime
switch cannot perturb. And `SPARROW_CORE_NO_INLINE=main` is not a pure layout
toggle: without inlining, `Measurement.finish` and its callees are compiled
lazily after the loop and before the closing clock read, about 1.2–1.5 ms inside
the timed interval (float: +5.9 ns/iteration at N=250 000, +1.15 at 10⁶,
+0.34 at 4·10⁶).

There is no instruction-count mode: Docker Desktop's Linux VM exposes no
hardware PMU (`/sys/bus/event_source/devices` lists only software, tracepoint,
kprobe, uprobe and breakpoint; `perf_event_open` of
`PERF_COUNT_HW_INSTRUCTIONS` fails with ENOENT even in a privileged
container). Instruction counts need a host with a PMU, such as an x86 runner
(#265).

## Immutable results and release workflow

Results use schema 2 and include source hashes, image ID, architecture, Docker host
identity/kernel, binary hash/version, declared source revision/build profile, installation hashes when mounted, explicit
stdlib hashes, configuration, sample order and raw samples.

- Labels are safe filename stems. Existing result names are never overwritten.
- Reserve unique candidate names, e.g. `v0.5.5-rc1-commit-host-run01`.
- Keep partial/invalid results with their status; do not edit them into successes.
- Final releases retain their evidence permanently. A correction is a new file
  linked to the old file in a report, not replacement of its contents.
- Legacy files, including `v0.5.4.json` and `v0.5.5.json`, are unchanged. They lack
  source hashes/raw samples and use different programs/methodology. V2 marks them
  `INCOMPATIBLE` rather than inventing provenance. Rebuild both versions against
  the same frozen v2 suite and matching std policy for a meaningful new comparison.
- Freeze input/toolchain directories during a campaign. Suite changes during
  execution invalidate the run. Do not point a benchmark at an active gate output.

The whole micro directory is versioned in the repository (`bench/micro`, #894):
results without exact programs, oracles and runner do not establish reproducibility.
Result files are not committed (`bench/micro/results/` is ignored); the archive lives
in `okkama-docs/benchmarks/micro/results`, which `--results` names. Do not commit
generated SPB artifacts or machine caches.

`check.py` runs the programs as correctness tests without timing or Docker: N=17
and N=31 against the oracles on Sparrow. The Wave CI
runs it on Sparrow; locally use `--cage`.

## Verification and coverage

```sh
python3 -m unittest test_runner          # use the limited Docker environment
python3 coverage.py --stdlib /path/to/std
python3 run.py --image IMAGE --okkama /path/in/image/okkama --plan
```

`test_runner.py` tests protocol/oracles, partial/noisy data, comparison compatibility,
late-failure retention, bounded output, timeouts and failed subprocesses.
The historical review lives outside this repository at
`okkama-docs/benchmarks/micro/REVIEW-2026-11-13.md`. The current workload inventory
is `manifest.json`. This suite does not replace conformance or release gates.

## Public action inventory and scaffolds (#244)

`manifest.json` keeps the existing module `targets` and adds optional `actions`:

```json
{
  "hex-decode": {
    "path": "std/hex-decode.ok",
    "targets": ["encoding/hex"],
    "actions": ["encoding/hex:HexDecoded.new", "encoding/hex:HexDecoded.bytes"]
  }
}
```

This example shows only the target fields; retain the protocol metadata when
adding a real entry. Every existing std program declares its measured calls.
Only calls inside the timed iteration count, including construction there;
fixture construction before timing and transitive implementation calls do not.
A supporting module called explicitly in the timed loop is also a target.
Builtin string targets use `builtin:string.replace` and `builtin:string.split`
and remain outside the std inventory.

```sh
python3 bench/micro/actions.py --okkama okkama --stdlib std
python3 bench/micro/actions.py --okkama okkama --stdlib std --check
```

`STD-ACTIONS.md` lists public typed signatures, measuring benchmark names, and
measured/total counts per module and overall. The generator discovers every
non-runtime `.ok` file in the selected std directory and calls
`okkama ast FILE --format json --mode production --prune-tests` for each.
It uses this checkout's std by default, never the installed library. Missing
compiler, parse failures and unknown/hidden manifest actions fail explicitly.
`--check` compares the complete deterministic report without writing it and
returns 1 for missing/stale output. Unmeasured actions are a work list and do
not make `--check` fail once the report is current. `--output` and `--manifest`
allow checking alternate reports/inventories.

Identifiers are `module:Owner.action`. Explicit object constructors use
`Owner.new`, payload enum constructors use `Enum.case`; role signatures are
separate targets from concrete implementations. Overloads share one identifier,
with every distinct signature shown; one measured identifier does **not** claim
coverage of every overload. Hidden objects/actions, runtime modules, cap fields
and non-callable enum constants are excluded. Generics and type bounds are
preserved. Module-level `STD-COVERAGE.md` remains the output of `coverage.py`.

```sh
python3 bench/micro/actions.py --scaffold 'encoding/hex:HexDecoded.bytes'
```

The scaffold validates the public target and writes a new `action-*.ok` under
`bench/micro/std/` plus a sibling `.oracle.py` stub. Existing files are never
overwritten. The source preserves protocol v2: one Bench, tail-recursive batch,
observable warmup, `N WARMUP`, and the shared Measurement harness. TODOs mark
input generation, the measured call and checksum reduction; the unresolved
`TODO_INPUT_AND_MEASURED_CALL` deliberately prevents accidental execution.
The oracle stub raises `NotImplementedError`.

**Real inputs and independent oracles stay hand-written.** Choose bounded,
representative inputs varying with the iteration index, call the listed action,
and derive expected checksums independently of VM output. Move the completed
oracle logic into `oracles.py`, remove the sibling stub, then register the
program and its `targets`/`actions` in `manifest.json`. The generator deliberately
does not register unfinished scaffolds or count them as measured. Validate the
new program with `check.py --only NAME` before collecting timings, then
regenerate both coverage reports.

Generator and runner unit tests need no installed Okkama or Docker:

```sh
python3 -m unittest discover -s bench/micro -p 'test_*.py'
```

`test_actions.py` uses recorded production AST JSON (see `fixtures/README.md`)
to check parsing, visibility, constructors, overloads, typed signatures,
determinism, stale checks, manifest errors and scaffold/oracle shape.

The #244 http/web/mail and work-action additions are included in `manifest.json`;
`STD-ACTIONS.md` records their measured targets and `oracles.py` their checksums.
The historical review reports are not included in this repository.
File fixtures create private temporary directories in the writable current working
directory: the program directory under `check.py`, or `/work` under `run.py`.
They remove the directories on destruction.

## Native extension cells (#1083)

`ext-scalar` calls an i64 successor; `ext-bytes` copies a 64-byte fixture and
reads one indexed byte; `ext-state` creates, reads and explicitly releases a Box
state; `ext-async` awaits one trivial blocking-pool job. All use the same harness,
observable checksums and independent `oracles.py` formulas. These are composite
iterations, including loop/checksum work. The async cell measures scheduling and
publication as well as the callback, and needs a much smaller N than scalar.

The standalone Rust crate `extension/` uses the local SDK and its own lock.
`check.py` builds it once with `cargo build --offline --locked -j 4` when any of
these cells is selected, under `$CARGO_TARGET_DIR/micro-ext` (default:
`okkama-rs/target/micro-ext`); `--ext-library /absolute/path` reuses a prebuilt
library. Only extension cells receive `--ext`; the other cells are unchanged.
They run only when named with `--only` (a release baseline cannot load
extensions, so the default campaign leaves them out).

For a timed Linux campaign, build the crate for the same platform as the frozen
toolchain and put `libokkama_micro_ext.so` inside its mounted installation. Pass
`run.py --ext-library /toolchain/lib/libokkama_micro_ext.so`. The runner records
its SHA-256 and includes the extension source and lock in suite provenance;
it never builds inside a timed invocation. The four cells require Sparrow.
Missing dependencies or a missing library are failures, not timing samples.

One quick host smoke (not a release measurement), after building the extension:

```sh
OKKAMA_STDLIB_DIR="$PWD/std" okkama run --ext "$CARGO_TARGET_DIR/micro-ext/debug/libokkama_micro_ext.so" \
  bench/micro/lang/ext-scalar.ok 17 3
```

Use `.dylib` on macOS and substitute `ext-bytes`, `ext-state`, `ext-async` for the
other cells. Correctness runs can select all four with
`check.py --only ext-scalar,ext-bytes,ext-state,ext-async --okkama BIN --cage`.
