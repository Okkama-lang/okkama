# #7 blocking-native investigation (no execution-policy change)

Plan/report: `okkama-docs/docs/design/7-inline-first-plan.md` (2026-12-12).
Run only in lane `p-0710-7`; all build products/raw results go to `t-0710-7`.
The standalone example is a scheduling diagnostic, **not** inline SQLite in Sparrow.

```sh
cd okkama-rs
CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7 \
CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=1 \
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
cargo build --release --offline -j 4 -p okkama-cli -p sparrow-cli -p sparrow-core \
  --bin okkama --bin sparrow --example blocking_counts
cd ..
clang -O2 -Wall -Wextra -Werror bench/blocking/macos-count.c \
  -o /Volumes/SamsungSSD/stuff/okkama-work/t-0710-7/blocking/macos-count
python3 bench/blocking/run.py snapshot
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock python3 bench/blocking/run.py prepare
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock python3 bench/blocking/run.py counts
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock python3 bench/blocking/run.py trace --rounds 7
python3 bench/blocking/run.py report
python3 bench/blocking/summarize.py
python3 bench/blocking/test_counters.py
python3 bench/blocking/test_tools.py
```

The host build override adds debug info only to host tools/build scripts/proc macros; it avoids this CLT's
misaligned LINKEDIT string pool in the release tokio-macros dylib. Target runtime remains release/fat-LTO/
one-codegen-unit. No global RUSTFLAGS or executable linker contract changes. Save original binaries/hash
manifest before the separate allocation pass:

```sh
cd okkama-rs
CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7 \
CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=1 \
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
cargo build --release --offline -j 4 -p okkama-cli -p sparrow-cli -p sparrow-core \
  --bin okkama --bin sparrow --example blocking_counts --features sparrow-cli/allocation-stats
cd ..
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock python3 bench/blocking/run.py allocations
```

`counts.json`: 14 shuffled rounds, all process OS counters, stdout/checksums, stderr/stats, wall sanity.
`manifest.json`: instruction-pass executable hashes. `summary.json`/`table.md`: differential medians and
independent 7-vs-7 base/base spread. `traces.json`/`trace/`: separate instrumented SQLite runs.
`allocations.json`: separate counting-allocator pass; native probe has per-thread Rust requests/bytes.
Instructions run with neither --stats nor devtrace. VM allocation-stats runs without --stats and is process-wide, including worker, not a caller/worker split. C/SQLite allocations
are outside Rust counting. VM --stats reports heap/GC work, not all Rust/C allocations.

N means batches: 128 point SELECTs/inserts, four batch100/scans, eight fs operations, or 128 existing
stdlib micro operations (N is scaled by the runner). Warmup=2 is constant. Filesystem fixtures write only the target's disposable
`blocking/fs-data`. Input generation/setup happen once and cancel in N=12 minus N=4.

Counter names (`OKKAMA_DEV=runtime`, diagnostic only):

- `sqlite request <op>`: dispatch attempt after connection validation, before queue send;
- `sqlite jobs performed`: calls to perform (includes maintenance, not raw barriers/close jobs);
- `sqlite replies posted`: result prepared, before oneshot send attempt;
- `sqlite replies received`: normal body consumes reply (cancel hook consumption is not included);
- `sqlite maintenance queued`: maintenance packaging attempt;
- `sqlite queue ready` / `sqlite spin hit`: dequeue on first/later poll;
- `sqlite recv entered` / `sqlite recv job`: recv attempted / returned a job;
- `sqlite reply pending polls`: Pending polls, not unique operations or kernel wakes.

Counters are exact for the successful fixture paths; names do not imply successful sends on failed or
cancelled paths. On shutdown the raw queue can have jobs not using perform. Counters must stay gated
and are compiled out with `okkama_release`. Keep PREFETCH_FIRST_PAGE false and the existing spin policy.
OS interrupt/package-idle counters are not thread-wake totals. Darwin raw switch fields are retained;
voluntary=0 is not proof of no sleeping. Instructions spent spinning depend on scheduler interleaving.

The initial VM count pass accidentally used --stats; it is archived as counts-with-stats.json and is
**not** the baseline. It remains useful for VM heap/GC counters. counts-vm repeats the 14 VM rounds
without stats, retaining the already uninstrumented native samples. Normal release copies are used
for instructions even after the allocation-stats binary is built. The diagnostic traces intentionally
use --stats; do not use their instructions, allocation traffic, or scheduling as normal-path performance.

After all passes, run `python3 bench/blocking/validate_results.py`: checks VM workload checksum oracles,
native agreement across modes, unique sample keys and complete capture counts. The `counts-vm` recovery
phase needs the archived initial counts-with-stats.json; a fresh campaign should use `counts` directly.
The unprepared std API uses an implicit SQLite statement cache on repeated ordinary SQL. The native
probe's `unprepared` kernel forces uncached preparation and is not that VM path's exact kernel.

Filesystem probes set TMPDIR to the lane's blocking output directory, so caller/worker syscalls and
the VM fs fixture use the same SamsungSSD volume. Initial system-TMPDIR native fs samples are archived
as counts-before-fs-alignment.json and allocations-before-fs-alignment.json, and were replaced in the
final datasets by the focused fs-aligned recovery pass. Fresh counts/allocations runs apply this automatically.


## #1447 worker-first request/reply audit (2026-12-12)

This follow-up runs in `p-0710-1447`, with **every** Cargo invocation setting
`CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1447`. The #7 commands above
retain their historical lane; do not use their hardcoded target for this ticket.
Two independent process switches default ON (`=0` turns each off), use the shared boolean parser, and are cached at first use:

- `SPARROW_CORE_SQLITE_COMPACT_JOBS`: typed cells requests, fetch and explicit handle cleanup capture
  the owned operation directly in the job; the outer job box/channel/cancel hook remain.
- `SPARROW_CORE_SQLITE_INTEGER_WIDTH`: count decimal digits for i64 bindings/row byte widths;
  retain BigInt formatting outside i64 to preserve byte-budget/error ordering.

A reply-cell-vector prototype was rejected and removed: std/db/sqlite reads flat DbPage arrays,
not sqlite_reply_cells. Its complete first campaign is archived under prototype-collect/ and is not
part of the final performance baseline.

Normal release build, from `okkama-rs`:

```sh
CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1447 \
lockf -k /Volumes/SamsungSSD/stuff/okkama-work/bench.lock \
cargo build --release --offline -j 4 -p okkama-cli -p sparrow-cli --bin okkama --bin sparrow
```

From the worktree root, compile `macos-count.c` into `t-0710-1447/sqlite-audit/macos-count`, then run
`audit.py prepare` and `audit.py counts`, each under `lockf -k .../bench.lock` and with the same
CARGO_TARGET_DIR. `prepare` preserves the ordinary sparrow binary before the allocation build.
It reads the external ladder fixtures (override with `--ladder PATH`), writes only inside this target,
and saves source/SPB hashes. Six SQLite fixtures and all twelve ladder programs are measured.

Next build only `sparrow-cli --bin sparrow --features sqlite-audit` in the same release profile under
that lock; run `audit.py allocations` under the lock, then `audit.py report`. The feature implies
allocation-stats and sparrow-core/sqlite-audit. Ordinary runtime builds contain no diagnostic hooks
or private instruction-counter calls. `OKKAMA_SQLITE_AUDIT=1` enables the diagnostic scopes;
allocation-stats alone continues to support the existing region/GC scopes independently.

Both campaigns discard one run of each fixture/setting, shuffle seven rounds of N=4/12 with seed 1447,
check independent SQLite checksum oracles and cross-setting output agreement, and save raw JSON and binary
hashes. Use (median7(N12)-median7(N4))/8/repeats. `00-hello` has no repetition loop and reports cold
median7 at N4 instead. `base2` is a separate baseline group of seven for A/A spread. No --stats/devtrace
in normal instruction captures. No wall-time claim follows from these runs.

The stage matrix columns are alloc calls, requested bytes, realloc calls, requested new bytes, frees,
thread instructions, scope entries. Entries are exclusive synchronous scopes, restored on unwind;
none survives an await. Driver/future scopes also capture other native calls in these fixture processes;
constant setup cancels in the N difference, and language/GC/scheduler-wait allocations remain in row 0.
The driver includes argument staging, frame registration/polling and frame wakers; native future creation,
completion-output boxing and reply publication are separate rows. SQLite/C allocations are not counted.
Requested byte traffic is not retained memory. Handle slots are arena-backed; publication does not
necessarily allocate a distinct Rust block for each handle.

Diagnostic per-stage instructions are read by XNU `thread_selfcounts(THSC_CPI)`
([Apple ABI](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/resource_private.h)),
so a worker's simultaneous spins cannot be charged to the VM's parameter stage. They include scope/counter
instrumentation overhead and exclude instructions outside scopes; **do not add them up as ordinary query
instructions or subtract them from the RUSAGE totals**. Whole-process ordinary instructions, including
worker spins, come from the unchanged macos-count/RUSAGE_INFO_V4 helper. All switches use the same binary
within each campaign. Counter-unavailable errors fail the campaign instead of producing invented counts.
