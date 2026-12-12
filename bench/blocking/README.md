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
