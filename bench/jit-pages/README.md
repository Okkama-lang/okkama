# JIT code pages (#457)

Every lazily compiled function is finalized on its own: its code is made read-execute in whole pages and the next
function starts on a fresh page (`sparrow-core/src/code_memory.rs`, W^X: a finalized page is never written
again). On 16 KiB pages a function of a few hundred bytes takes a page. `pages.py` prints, per fixture, the
functions compiled and placed, the machine-code bytes, the committed whole pages, the finalizations and the page
bytes left after each batch's code, from the JIT's devtrace counters (`OKKAMA_DEV=jit`).

```sh
cargo build --release -p okkama-cli          # devtrace compiled in (not --cfg okkama_release)
python3 bench/jit-pages/pages.py --okkama okkama-rs/target/release/okkama [--batch 0 --batch page] [--time]
```

Fixtures: the 400-method chain of #457 (`chain.py`, run with `SPARROW_CORE_NO_INLINE='*'`), the ladder programs
00-hello, 06-collections, 08-roles, 10-app and 11-ownership (`--ladder`, default `../okkama-docs/benchmarks`;
missing ones are skipped), `examples/bible/25-section.ok`, `bench/ownership/ownership.ok` and the #1404 CLI
(`bench/startup/cli.ok`).

`--batch` sets `SPARROW_CORE_CODE_BATCH` (the prototype, off by default): `0`, `callees` (a first compile is
finalized with up to 16 small static callees speculation already emitted, while they fit in the room left on its
last page) or `page` (also emits callees for the batch). Riders are published at their first call; `riders
called` and `riders again` (stale at their call, compiled again) give the riders never called as the rest.
Counts do not depend on machine load. `--time` adds the whole process's instructions retired (macOS
`/usr/bin/time -l`, median of `--runs`); wall time belongs to a quiet machine.
