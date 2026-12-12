# #1404 Phase A — startup attribution and release retrospective

2026-12-12. Branch `feature/1404`, base `5d77f8ab0` (release/0710 after #457/#1222).
Owner D-1404(a); Fable design §11; release protocol including §19 refinements.

Phase A instrumentation, native evidence and the tier proposal are ready for review.
Full test acceptance remains blocked by the environment and the separate budget-test stall. No wall time is
used as evidence. No defaults or JIT policy have changed. The tier is design-only:
[`1404-tier-design.md`](/Volumes/SamsungSSD/stuff/okkama-docs/docs/design/1404-tier-design.md).

## Tracker

- [x] Read the ticket, protocol and mandatory architecture design.
- [x] Copy #1173's native child counter unchanged (from its uncommitted worktree).
- [x] Add gated process snapshots/intervals and a separate codegen timer.
- [x] Add emitted-unit CLIF instruction/block/parameter counts and separate entry diagnostics.
- [x] Add reproducible count collection and accounting tests, including mutations.
- [x] Native phase table: three batches, first sample discarded, median of seven; reconcile within 2%.
- [x] Repeat v0.5.8/v0.6.0 boundary in alternating pairs; classify before choosing bisection bounds.
- [x] Apply the conditional release-bisection rule: both boundary releases already have higher cost than current;
  no known-good/first-bad interval was established, so interior/commit bisection is not applicable.
- [x] Complete available local verification and record environmental blockers explicitly.
- [ ] Unrestricted host tests / 5 OCS network cases and the separate budget-test stall: blocked, not passed.
- [x] Design cold interpretation, call/back-edge hotness and OSR for the next release; no tier implementation.
- [x] Prepare the phase-table handoff to the coordinator/Fable before Part B.
- [ ] Coordinator/Fable review; quiet-window timing acceptance (external follow-up).

## Reproduction

All Cargo commands use
`CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1404`.
No installed PGO binary is a reference. Builds and batches use
`lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock`.

```sh
# From this worktree, plain release profile (devtrace retained, no PGO/release cfg):
CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1404 \
  lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
  cargo build --release --offline -j 4 -p sparrow-cli -p okkama-cli \
  --manifest-path okkama-rs/Cargo.toml
cc -O2 -Wall -Wextra -Werror tools/profile/macos-startup-count.c \
  -o /Volumes/SamsungSSD/stuff/okkama-work/t-0710-1404/startup-count
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
  python3 bench/startup/counts.py \
  --bin /Volumes/SamsungSSD/stuff/okkama-work/t-0710-1404/release --std std \
  --counter /Volumes/SamsungSSD/stuff/okkama-work/t-0710-1404/startup-count \
  --out /Volumes/SamsungSSD/stuff/okkama-work/t-0710-1404/current-counts \
  --label '5d77f8ab0 + uncommitted #1404 instrumentation; plain release, no PGO' --phases
```

`counts.json` keeps binary hashes/versions, artifact hashes/size, host, exact switches,
raw samples, medians and min/max spread. Each release compiles both public fixtures
with its own compiler and stdlib. Application stdout and exit status are asserted.
The child counter uses `proc_pid_rusage(RUSAGE_INFO_V4)` while the child is waitable,
then reaps it. Peak physical footprint is recorded; RSS is not used.

The phase run sets `SPARROW_CORE_COMPILE_THREADS=0`, `SPARROW_CORE_CODE_BATCH=0` and
`OKKAMA_DEV=jit`. The VM has its own thread, and host services may have threads;
“synchronous” means no compile worker, not literally a single OS thread. No phase
claim is made for a workload with application workers. `OKKAMA_DEV=jit-calls` adds
entry hooks (including inline entries) and is a separate diagnostic run. It does
not contaminate the phase samples. Counts include logical inline entries; they
are not interchangeable with compiled-unit counts. Native/intrinsic direct calls
that bypass an emitted body are outside this entry counter.

## Accounting boundaries

The first main snapshot includes Rust process setup and one devtrace initialization;
it is a measured upper bound for before-main work, not a separately isolated dyld
measurement (#1173 owns that attribution). Read, decode/verify, runtime construction
(including core contracts), execution and runtime drop have explicit counter reads.
An outer first-call compilation interval is nested within execution and subtracted
once to derive application/VM work. Emit, codegen and install are nested within that
compilation interval; its remaining work is shown as JIT orchestration/probes. This includes native file/JSON work and cleanup
inside the program; it is not “pure application instructions”.

The gaps between the explicit intervals are named launcher/host/instrumentation;
final reporting and exit are the native child total minus the last snapshot.
These residuals are shown rather than hidden in application work. Neither residual
is derived from another program such as empty main or interpreter. Per-run rows sum
to the same instrumented total; compare instrumented against uninstrumented totals
separately to quantify probe overhead. Median rows need not add to median total.

## Native result (plain release, before #1173 chained fixups)

macOS 27.2.1 arm64, Darwin 27.2.0; rustc 1.97.1 (release pin), no RUSTFLAGS,
PGO, CFLAGS or profile overrides. CPU/RAM per Fable's same-host inventory: M2 Max,
8P+4E, 32 GB; direct hardware sysctl is denied in this sandbox. Binary versions
report 0.7.9 because release/0710 has not bumped the package version.

Raw evidence: [current](results/1404-current.json), [full phase table](results/1404-phases.md),
[CLI stats](results/1404-current-cli-stats.txt). Timers in the stats are diagnostic
under load; they are not used to prove the findings. Each number below is a median
of 21 retained samples (3 × 7); the first run of each batch is discarded.

| CLI control, uninstrumented | batch 1, M instructions | batch 2 | batch 3 | all samples | peak physical footprint, median |
|---|---:|---:|---:|---:|---:|
| JIT, worker=0 | 540.372 | 540.337 | 540.430 | 540.393 | 12.42 MiB |
| interpreter, worker=0 | 61.358 | 61.365 | 61.298 | 61.358 | 4.84 MiB |
| check | 53.481 | 53.475 | 53.433 | 53.475 | 3.47 MiB |

JIT is 8.81× the interpreter's instructions. The range of the three batch medians
(base against base) is 0.017% for CLI JIT and 0.109% for the interpreter. Raw within-batch
ranges are retained, including the interpreter's 1.72% outlier range; no post-hoc
samples were removed. Empty JIT is 35.707M, interpreter 35.006M, check 32.376M;
`--version` is 32.011M. Those are controls, not quantities subtracted to assign phases.

| CLI phase, instrumented | JIT, M instructions | interpreter, M instructions |
|---|---:|---:|
| process before first main snapshot (upper bound) | 31.894 | 31.873 |
| launcher/host/probe gaps | 2.351 | 2.342 |
| SPB read | 0.400 | 0.395 |
| SPB decode and verify | 14.392 | 14.392 |
| VM construction, including contracts | 9.088 | 9.123 |
| emit CLIF | 91.804 | 0 |
| Cranelift codegen | 380.821 | 0 |
| install | 9.498 | 0 |
| JIT orchestration/probes | 5.417 | 0 |
| application/VM execution outside compilation | 3.801 | 2.937 |
| runtime drop | 1.138 | 0.528 |
| devtrace reporting and process exit | 5.385 | 2.437 |
| **instrumented whole process** | **556.041** | **64.053** |

The first-call interval is 487.540M (87.68% of the instrumented JIT total).
Its subphases show codegen dominating, not emission alone. No claim of pure
application instructions is made: the residual also includes remaining execution-side
probes. The three JIT instrumented total medians are 556.014M / 556.183M / 556.023M.
Per-run accounting sums to the measured total; the median phase-row sum differs from
median whole process by 0.010% (CLI JIT), 0.038% (CLI interpreter), and at most 0.132%
over all four fixture/mode tables, passing the 2% gate in all three batches.

Instrumented versus uninstrumented overhead is +2.90% CLI JIT, +4.39% CLI interpreter,
+8.48% empty JIT and +7.88% empty interpreter. The expensive reporting is visible as
its own phase. Do not present 556M as the uninstrumented 540M result, or subtract an
instrumented phase from an uninstrumented run.

Separate `jit-calls` profile (worker=0, not used for instruction deltas): 83 units
emitted, 83 placed, 83 distinct compiled functions entered; **33 of those were entered
exactly once**. Counting inline entries too gives 111 logical functions entered, 42
exactly once. Others are invoked 2–61 times; “every function runs once” is not the
literal result. Zero stale/never-demanded ordinary units and zero compiled closure
requests from unentered producers in this synchronous control. The original 104/83,
six stale and speculative overhead are Fable's **worker-enabled reference**, not
re-measured here: the binding worker=0 protocol removes speculation. Per-unit CLIF
instructions/blocks/block parameters and raw entry counts are in the JSON.

## Historical series

Published artifacts were attempted first: `gh release view v0.5.8 --repo
Okkama-lang/okkama --json tagName,targetCommitish,assets` cannot reach api.github.com
in the sandbox; the required network escalation failed with `approval request failed`.
Fallback: archive the local immutable tag into the dedicated target directory and
rebuild offline with its untouched Cargo.lock and release profile. Record rebuilt
provenance explicitly. Do not silently substitute modern stdlib or compiler sources.

The unchanged fixtures compile on v0.5.8; its CLI additionally requires `--target
sparrow`; v0.6.0 removed that option. Detect the build CLI from its own help,
record the flags, and do not change the fixture. No source/API substitution is needed.

Source inspection confirms that v0.5.8 and v0.6.0 have no Sparrow interpreter and no
compile worker. Use `--historical-sync-jit` for them: interpreter observations are
missing, not a second JIT run relabeled by an ignored environment variable. The old
IR interpreter is another engine and is not a Sparrow control. SPB versions are 15 (v0.5.8), 16 (v0.6.0) and 20
(current); no cross-runtime SPB reuse is attempted.

Material criterion, before classifying any interior tag, **per workload using its JIT
samples**: at least 5% instructions and at least three times the largest repeated
endpoint relative range. Check/interpreter outliers do not set the CLI JIT threshold. Repeat ambiguous
pairs. If both transition releases already have comparable high JIT cost, report that
it predates Tweed; do not invent a known-good v0.6.0 bound. If a stable endpoint gap
exists, test the midpoint of ordered tags, then the relevant half. Confirm neighboring
last-good/first-bad in paired runs; inspect reversals before further binary search.

## Historical result and bisection decision

Evidence: [v0.5.8](results/1404-v0.5.8.json), [v0.6.0](results/1404-v0.6.0.json),
[alternating pairs](results/1404-boundary-pairs.json). All stdout/exit assertions pass.
No source adaptation, engine substitution, PGO reference or cross-version SPB reuse.

| version / source | empty JIT, M instructions | CLI JIT, M instructions | provenance |
|---|---:|---:|---|
| v0.5.8 / a965d18ad | 35.988 | 764.650 | rebuilt unchanged tag, own std/compiler, SPB 15; paired medians |
| v0.6.0 / d82e7cdf8 | 35.908 | 669.242 | rebuilt unchanged tag, own std/compiler, SPB 16; paired medians |
| release/0710 base 5d77f8ab0 + telemetry | 35.707 | 540.393 | plain release, own std/compiler, SPB 20, worker=0 |

Historical `check` medians are 46.764M (v0.5.8), 49.080M (v0.6.0), and 53.475M
(current). This control grows while total CLI JIT cost falls; the SPB versions and
validation work differ. It is not evidence of a pure verifier regression or a phase
estimate obtained by subtracting `--version`. Only current has boundary instrumentation.

Three repeated CLI pair batches:

| batch | v0.5.8 median, M | v0.6.0 median, M | median paired ratio |
|---|---:|---:|---:|
| 1 | 764.369 | 669.124 | 0.875395 |
| 2 | 764.650 | 669.242 | 0.875193 |
| 3 | 764.712 | 669.490 | 0.875454 |

Largest within-batch CLI JIT endpoint range is 0.4624%; three times that is 1.3873%,
so the predeclared **5% material threshold** applies. The median of all 21 pair ratios
is 0.875321 (**−12.47%**, a decrease). Empty is −0.17% paired, within spread (one
retained 4.74% range outlier); it shows no material transition either.

**The high whole-process CLI cost predates Tweed.** Both transition endpoints already
cost more instructions than the current high-cost endpoint; v0.6.0 is not a known-good
bound. Per the ticket's explicit conditional, no interior tag sweep or binary search
from a fabricated good v0.6.0, and no commit-level regression boundary or reversion,
is claimed. Onset before v0.5.8 remains unisolated. Current is 29.3% below v0.5.8 and
19.3% below v0.6.0 in the independent endpoint series; those are accumulated historical
changes, **not a fix delivered by this patch**. Phase attribution is measured on current;
no exact component attribution is asserted for the historical runtimes.

## Scope of fixes

No Part B optimization is claimed in Phase A. Its closure-request queue, stale-unit
policy and speculation-budget changes require the phase table review first (Fable
§17), and byte-identical per-function machine code plus all eleven ladder counts.
Disabling all speculation is an existing control with a throughput tradeoff, not an
unqualified cheap fix. #1222 is in the base; #1182 is not in this branch. Their effects
must not be attributed to this patch without a matched build. About −20% is Fable's
Part B estimate, not a measured result of Phase A.

Docker arm64/amd64 observations and timings are not collected: the owner explicitly
forbids Docker in this lane. Coordinator: run the matched native cold CLI/empty
latency and warmed ladder after review; run the container controls separately in an
authorized environment. Container instructions are unavailable in the VM and cannot
be fabricated from native counters or wall time.

## Verification record

- Offline clippy of all three touched crates, all targets: passed (repeat after final edits).
- `cargo test -p okkama-devtrace -p sparrow-cli --offline -j 4`: passed (14 devtrace, 16 CLI, 1 extension tests).
- `cargo test -p sparrow-core --lib -- --skip host::`: 462 passed, 4 ignored, 181 filtered;
  all non-host unit tests passed. Native process-counter test passed.
- Fourteen core integration targets: 65 passed (the separate budget target stalls; see below).
- New CLI instrumentation tests: JIT/interpreter passed; deleting the codegen instruction
  span fails with `missing codegen main`; restored and touched. Counting a general
  small-int restart again fails the once-only entry test (2 versus 1); removing the inline
  entry hook also fails it. Restored and touched.
- Four Python accounting tests passed; omitting the subtraction of nested compilation
  fails two tests (double counting and invalid overlap); restored and touched.
- Full touched-crate test attempt: existing multicast/listen/TLS tests fail or wait
  indefinitely in the socket-restricted sandbox. Stopped the waiting run. Request to
  rerun outside sandbox failed with `approval request failed`; full pass not claimed.
- `t/`: 163 files, 51,334 checks, both `sparrow` and `sparrow-interp`: PASS.
- OCS full-release on each engine: **1815 PASS, 5 BLOCKED, zero FAIL**. The same
  four TCP cases and one TLS case cannot bind loopback in the sandbox. An unrestricted
  OCS rerun request also failed with `approval request failed`. The profile is not
  claimed green. Retained case IDs/reasons/commands: [verification](results/1404-verification.json).
- OCS uses the original adapter through a temporary wrapper in the target directory:
  its build command is `lockf -k .../bench.lock cargo build --release --offline -j 4
  -p okkama-cli`, profile `release`; this avoids the stock adapter's prohibited
  package-less debug `cargo build`. Cases still use the original protocol and runner.
- `cargo check --offline -j 4 -p sparrow-core --no-default-features`: PASS.
- `conformance/ocs validate`: validation OK.
- Generated maps updated and checked (repeat after final edits).

Separate verification stall (not fixed here): `sparrow-core/tests/budget.rs`,
`runaway_programs_stop_within_their_budgets`, did not finish in over 120 seconds in the
full integration attempt. Both the pre-#1404 #1222 test binary and this lane's test
binary timed out in an isolated 30-second repeat, without output beyond `running 1 test`.
Minimal reproduction: `cargo test --offline -j 4 -p sparrow-core --test budget --
--exact runaway_programs_stop_within_their_budgets --nocapture`, target as above.
The test exercises a step-bounded empty loop, an interrupt, repeated big-int squaring
and string doubling under an 8 MiB process budget. This is a pre-existing test stall;
the exact failing subcase is not established. Do not infer a performance regression
from its elapsed time on this shared machine. Socket permissions are a separate
environment restriction, not a product defect.
