# JIT code pages (#457)

Every lazily compiled function is finalized on its own: its code is made read-execute in whole pages and the next
function starts on a fresh page (`sparrow-core/src/code_memory.rs`, W^X: a finalized page is never written
again). On 16 KiB pages a function of a few hundred bytes takes a page. `pages.py` prints, per fixture, the
functions compiled and placed, the machine-code bytes, the committed whole pages, the finalizations and the page
bytes left after each function's code, from the JIT's devtrace counters (`OKKAMA_DEV=jit`).

```sh
cargo build --release -p okkama-cli          # devtrace compiled in (not --cfg okkama_release)
python3 bench/jit-pages/pages.py --okkama okkama-rs/target/release/okkama [--time]
```

Fixtures: the 400-method chain of #457 (`chain.py`, run with `SPARROW_CORE_NO_INLINE='*'`), the ladder programs
00-hello, 06-collections, 08-roles, 10-app and 11-ownership (`--ladder`, default `../okkama-docs/benchmarks`;
missing ones are skipped), `examples/bible/25-section.ok`, `bench/ownership/ownership.ok` and the #1404 CLI
(`bench/startup/cli.ok`).

Placing small callees on their caller's last page (`SPARROW_CORE_CODE_BATCH`) was tried and removed: it saved pages
and no time (#1453). Counts do not depend on machine load. `--time` adds the whole process's instructions retired (macOS
`/usr/bin/time -l`, median of `--runs`); wall time belongs to a quiet machine.
