# Inline-first execution of blocking native work (#7): investigation and plan

Status: **HOLD, investigation approved, no implementation** (owner, 2026-11-08: stays in the backlog; owner,
2026-12-12: investigation and a plan in 0.7.10, nothing is built without approval). This note is the
code-side half of that investigation: where the time of a SQLite request goes in the current tree, which
optimizations keep the connection thread model, and what an inline-first design would have to prove before
anyone writes it. Nothing here changes behaviour; `PREFETCH_FIRST_PAGE` stays `false`, the per-connection
thread stays.

## 1. What one request costs today

A point query through `std/db` on SQLite is two awaited round trips plus one fire-and-forget job:

1. `sqlite_rows_cells` (`std/db/sqlite.ok:537`, native arm `native_sqlite.rs:2126`) opens the cursor;
2. `sqlite_fetch` (`std/db/sqlite.ok:1019`, arm `native_sqlite.rs:2358`) steps the statement and copies a
   page of rows, releasing the cursor at EOF (`native_sqlite.rs:910`);
3. `sqlite_release` (`std/db/sqlite.ok:1003`, arm `native_sqlite.rs:2236`) is queued through `maintenance`
   and is never awaited (`native_sqlite.rs:1607`).

Stages of one awaited request, with what each one spends:

| Stage | Where | Cost shape |
|---|---|---|
| Argument copy into owned `Send` data | `sqlite_cell_params` `native_sqlite.rs:1957` | one `Vec` of `Param`, strings and byte vectors cloned; bounded by 8 MiB (`:1983`) |
| Job allocation and enqueue | `sqlite_request` `native_sqlite.rs:1749`, `type Job` `:1382` | one `Box<dyn FnOnce>` per request, `mpsc` send |
| Reply channel | `native_sqlite.rs:1776` | Tokio oneshot pair per request |
| Future and driver frame | `native_io_threaded` `native_io.rs:174`, `Request::new` `native_io.rs:50` | `Box::pin` future, a `State::Io` cell on the VM heap, a waker, entries in `io.requests` and `io.off_reactor` |
| Scheduler wait | `wait_tokio` `io.rs:226` | spin up to `SPIN_MICROS = 50` (`io.rs:23`) reading `pending`, turning the reactor at most every `REACTOR_AT_LEAST = 1 ms` (`io.rs:28`); then a `Notify` sleep/wake |
| Service-side queue wait | `next_job` `native_sqlite.rs:1553`, `serve` `:1489` | the connection thread spins up to 50 µs for the next job before blocking on the channel, so a burst of two requests (the normal query shape) has a chance to be served without either side sleeping; how often that happens is part of the measurement |
| The SQLite work itself | `perform` `native_sqlite.rs:1572` | prepare, bind, step, copy cells into `Data` |
| Reply delivery | oneshot wake → `FrameWaker` `io.rs:72` → `poll_io` → `native_io_settle` `native_io.rs:190` | one wake, then publication: `ReplyOutput::publish` `native_sqlite.rs:1646` allocates an `Rc<Reply>` and a heap handle |
| Reading the reply | `sqlite_reply_*` arms `native_sqlite.rs:2415` onward | pure copies out of `Reply::data`, no thread crossing |

So the two round trips of a point query each pay: a job box, a oneshot pair, a future, a wake of the VM
scheduler, and one `Rc<Reply>` + handle. The claim in the ticket (about a quarter of a point query, two
round trips) is a claim about this stack, and it is **not measured in this note**: see section 5.

## 2. What the connection thread model already buys

These are deliberate properties of `native_sqlite.rs` (module doc `:1-11`) and must survive any change:

- One connection, one thread, one `Engine`: prepared statements, cursors, BLOB and backup handles never
  leave that context (`spawn_worker` `:1446`, `Pool::serve` `:1489`).
- A closed connection's thread parks in `Pool` (`:1434`, limit 4, 2 s) and serves the next connection, so
  opening a database does not pay for a new thread (`:1429`).
- Jobs cross as owned `Send` data; no VM value crosses (`:1956` comment, `Operation` `:1383`).
- Cancellation interrupts through the connection's interrupt handle and then waits for the reply; a reply
  that still succeeded releases its cursor, statement, BLOB or backup (`cleanup_cancelled` `:1628`).
- The reply future is `threaded` (`native_io.rs:33`): the scheduler spins for it without turning the
  reactor, because only the connection thread can wake it (`off_reactor` `native_io.rs:116`, tested at
  `:283`).

Two spin windows already exist for the burst case: 50 µs on the service side (`next_job`) and 50 µs on the
scheduling side (`wait_tokio`). Their CPU cost, and whether the second one is ever needed given the first,
is item 3 of the measurement plan.

## 3. First-page prefetch: why it is off

`rows_with_page` (`native_sqlite.rs:760`) can return the cursor and its first page in one reply, which is
exactly one round trip instead of two. It is disabled:

```rust
const PREFETCH_FIRST_PAGE: bool = false;   // native_sqlite.rs:205
```

The reason in the code is conformance, not speed: with the separate fetch, reading a cursor's first row is
a fetch and a cancellation point, which `L11.sqlite.throughput-lifetime` relies on (its checks 14 and 15 are
"fetch cancellation propagates" and "cancelled fetch cleanup permits reuse"). Enabling the constant would
remove an `await` between opening a cursor and reading it, so a program could no longer cancel there. Any
future that re-enables it must first show an equivalent cancellation point in the protocol (a yielded reply
that still carries the page, or an explicit `std/db` step), not just a benchmark win.

## 4. Cheaper dispatch inside the connection thread (safe: no migration of live state)

Ordered by expected benefit against risk, all inside the current model:

1. **Decompose and measure first** (section 5). Nothing below is justified without it.
2. **Reply and job allocation.** One `Box` job and one oneshot pair per request; a per-connection slot
   (the queue already serves one job at a time) could hold the operation and the reply channel without a
   fresh allocation. Low risk: the channel types do not change, only who owns them.
3. **Parameter copying.** `sqlite_cell_params` clones every text and byte binding (`:1977-1980`). For the
   common small-parameter point query this is a handful of allocations per round trip; it can be bounded
   more tightly or built once per statement shape. Low risk, same `Send` contract.
4. **Publication.** `ReplyOutput::publish` allocates an `Rc<Reply>` and a handle slot per reply
   (`:1644-1656`); the reply could be written into an existing cell of the future's state. Medium risk:
   handle lifetimes and `sqlite_reply_close` (`:2736`) must keep their semantics.
5. **The two spin windows.** Measure before touching: the service-side spin is what makes a two-request
   query sleep-free, and the scheduling-side spin exists because sockets need the reactor (`io.rs:227-233`).
   Removing either without data risks a regression in exactly the case it was added for (#943).
6. **First-page prefetch** (section 3): the largest single structural win (one round trip instead of two)
   but a protocol change, gated on keeping the cancellation point.

None of these moves a `sqlite3_step()` across threads, so none of them needs the owner's section 8 list to
be re-proven: cancellation, interrupt lifetime, statement and cursor lifetimes, exact error propagation,
autocommit reporting, serialization and cleanup after a cancelled success all stay as they are.

## 5. Measurement plan (the 0.7.10 deliverable)

No timings are reported in this note; the environment it was written in has no Rust toolchain and no
Docker, so every number below is a protocol, not a result. This is item 1 of the owner's 2026-12-12 comment
and it gates everything else.

**Decomposition.** One prepared and one unprepared point SELECT, one single-row INSERT, and a batched write
in a transaction, each split into: argument copy, job allocation, enqueue, service-side queue wait, SQLite
work, reply publication, scheduler wake, first fetch, cleanup. Count thread wake-ups and allocations per
query alongside wall time. `SPARROW_CORE_STATS=1` gives the runtime's own counters; the service-side and
scheduling-side spins need a devtrace event (`okkama_devtrace`, `io.rs:201` style) rather than throwaway
prints.

**Where.** The DB benchmark lives outside the repository (`../okkama-docs/benchmarks`, `db/main.ok` with
`DB_BENCH_ROWS`, `DB_BENCH_LOOKUPS`, `DB_BENCH_WARMUPS`); it runs in Docker (`okkama-dev` image, LLM-GUIDE
§4 and §6). Timing runs stay local or in the Docker VM, never on GitHub's runners.

**Variants to compare.** (a) current tree; (b) each item of section 4 that the decomposition
shows to matter; (c) `PREFETCH_FIRST_PAGE = true` as an experimental cell only, to size the prize before
the protocol work; (d) an inline experiment as a diagnostic, not a candidate (section 6).

**Decision thresholds** (from the ticket's review): an item is dropped if an important hot path regresses by
10% or more, or aggregate runtime by 5% or more; any cancellation or scheduler-fairness regression blocks
regardless of throughput.

## 6. Inline-first: what it needs, and what forbids the obvious version

The proposal is to run blocking work on the VM thread first and hand it to the connection thread only when
it turns out to be long, with SQLite's progress handler as the detector. The ticket's own review settled
what that cannot mean, and the code confirms it:

- **A progress handler aborts, it does not suspend.** Returning nonzero from `sqlite3_progress_handler`
  interrupts the running `sqlite3_step()`; there is no resumable continuation to hand to another thread.
  Interrupting and replaying is not equivalent to continuing: writes may have happened, the transaction
  state may have changed, side-effecting SQL functions may have run, and a repeated statement may observe a
  different database. **No mid-operation migration, no transparent replay of an interrupted statement**
  (owner's review, 2026-11-09).
- **An inline step cannot be cancelled while it runs.** Cancellation of a SQLite request today arrives as
  `interrupt()` from the cancel hook (`native_sqlite.rs:1803-1824`) because the VM thread is elsewhere. Run
  the step on the VM thread and the cancel is not even observable until the step returns: the VM is the only
  thread that processes cancels. `L11.sqlite.throughput-lifetime` checks 14 and 15 are exactly this
  behaviour. Any inline path must therefore be either provably short or interruptible from outside the VM
  thread, and the second is a new cross-thread control plane.
- **Worst-case length is not bounded by the input.** Classifying the natives by their worst single step:
  reply readers, `release` and `unprepare` are bounded by their inputs; `fetch` is bounded by the row count
  and byte budget (`native_sqlite.rs:860`, `:888`) but one row can itself cost a full scan; `execution`,
  `script`, `backup_step` and `rollback` (which undoes a whole transaction) have no bound at all. So "small
  threshold" cannot be an input limit alone, and a progress callback is not a deadline (it runs at SQLite's
  checkpoints and never covers a blocking VFS call).

What survives those constraints, in increasing order of ambition:

- **A. Current model (baseline).** One thread per connection; the VM never blocks on SQLite.
- **B. Connection-affinity with cheaper dispatch and completion.** Section 4. No live state moves; this is
  what the 0.7.10 measurements should be spent on first.
- **C. Fully inline.** Diagnostic experiment only, on controlled workloads (the ticket already allows this
  reading): it removes both round trips but blocks the VM event loop for the whole step and removes the
  in-step cancellation point. It can size the prize; it is not a candidate for a default.
- **D. Ownership migration at idle boundaries.** The Engine moves to the VM thread only while no operation
  is active and every connection, statement, cursor and thread-safety invariant is re-established, and moves
  back before a class of work that is known to be long. The detector may *predict* (the previous operation
  on this connection exceeded the budget, so the next batch of them goes to the connection thread) but may
  never *abort and restart* an operation that is already running. This is research, not an approved
  implementation, and it needs the section 8 cancellation and transaction list re-proven against the new
  placement before a line lands.

Scheduler fairness is a correctness requirement in C and D: a fast average query says nothing about the
worst case, and an inline call that holds the VM through a busy timeout, a cold page cache or a full scan
is a stall of every other task. The threshold, if there is one, must be measured on the tail (p99, p99.9),
not on the median.

## 7. Scope

The ticket names SQLite, DuckDB/RocksDB, synchronous file operations, compression and crypto as candidates,
and explicitly excludes the network drivers (PostgreSQL, MySQL, Redis, Mongo), which already wait on sockets
without a thread. Nothing here generalizes: each family has its own interruption and ownership model, and no
generic blocking-work scheduler is approved by this issue. File, compression and crypto natives run inline
today and were not re-analyzed in this note; SQLite is the one provider that chose a thread, and it is the
one this note covers.

## 8. Gates before anything is built

From the ticket's review, with where this note stands:

- [ ] Reproducible bottleneck demonstrated (section 5; not run here).
- [ ] Current implementation profiled (section 5; not run here).
- [ ] Simpler in-thread options evaluated (section 4; ranked, not measured).
- [ ] Inline-first has a credible scheduler fairness model (section 6; the open question).
- [ ] No interrupted statement needs unsafe replay (satisfied by construction: forbidden).
- [ ] Thread and connection ownership invariants documented (sections 1-2).
- [ ] Cancellation behaviour preserved (section 6; the binding constraint).
- [ ] SQLite transaction semantics unchanged (no replay, no migration mid-operation).
- [ ] `L11.sqlite.throughput-lifetime` passes (unchanged: no code touched).
- [ ] Full DB, stdlib, IR and cross-engine tests pass (no code touched).
- [ ] Tail latency under concurrent workloads does not regress (section 5).
- [ ] No unacceptable CPU from spinning (section 5, item on the two windows).
- [ ] No leaks, races or lifetime violations (nothing moved).
- [ ] Benefit measured under representative workloads (section 5).

## 9. What this note changes

One document. No Rust, no std, no conformance case, no benchmark result. The next step is the measurement
run of section 5 in 0.7.10 and a plan for the owner's approval; until that exists, the tree keeps the
per-connection thread and the disabled prefetch as they are.
