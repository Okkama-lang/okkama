# Native extensions

A native extension is trusted code loaded into the Okkama process. Use one for a
small typed interface to a native library, low call overhead, or native state
that should live with an Okkama resource. The complete example is
[imagekit and thumbs](../examples/extensions/README.md): concurrent PNG thumbnails
through a Blade package, with deterministic output and CI coverage.

Use [`os/port`](port-protocol.md) and a helper process for code that may crash,
needs a separate runtime, or should run under OS isolation. A helper pays for
process communication but can fail independently. CBOR is a data format, not a
third execution model: serialize deep structures with `cbor` into `@byte` for an
extension, or use the port protocol's CBOR messages and byte attachments. Keep
ordinary scalar arguments typed rather than serializing every call.

## C ABI 1

The contract is [okkama_ext.h](../okkama-rs/crates/okkama-ext-abi/include/okkama_ext.h).
Include it and export the data symbol `const okk_extension okkama_extension`.
The descriptor names exports, signatures, parameter names and state types; its
`abi` is `OKKAMA_EXT_ABI` (1), its `size` is `sizeof(okk_extension)`. ABI and size
must match exactly. ABI 1 currently loads on Unix with the host feature.

Each `okk_slot` has `bits` and `kind`. INT (signed i64), FLOAT (binary64), BOOL,
BYTE and CHAR hold values directly. BIGINT, RAT, STRING, ARRAY, MAP and STATE
hold opaque call-scoped tokens. NONE represents void or an absent Maybe.
`@byte` is an ARRAY with a bulk byte view. Large integers use signed magnitudes;
rationals use normalized integer numerator and denominator. Arrays have one
element shape and maps one key and value shape. A `Maybe<T>` is NONE or T's slot.
ABI 1 has no `any`: an extension native's declaration that takes or returns
`any`, also inside an array, a map or a `Maybe`, is refused when the module is
checked (`Extension native "opaque": parameter "value" is any, and extension
ABI 1 has no any`, #1463); a library's export of that shape is refused when it
is bound, and `okkama ext declare` refuses it with the same reason (#1467), so
it never writes a module that does not check.

Callbacks receive an `okk_call`; `call->host` is the only host table they use.
It reads text/byte views and collections, constructs values, reads or constructs
big integers and rationals, manages states, reports failure, and checks
interruption. `bytes_reserve` gives zeroed writable result storage until return.
Input buffers passed to constructors are copied. Tokens, views, and call pointers
expire when the callback returns: never keep them in global data or a job.

| Status | Meaning |
|---|---|
| `OKK_OK` | Successful result of the declared shape |
| `OKK_FAILED` | Pending failure set with `host->fail(code, message)` |
| `OKK_STOPPED` | Host resource stop; sticky and not catchable by the program |
| `OKK_PANIC` | Caught Rust panic; stops and poisons this runtime |
| `OKK_BAD_TOKEN`, `OKK_BAD_KIND`, `OKK_BAD_SHAPE` | Sticky contract faults |
| `OKK_BAD_TEXT`, `OKK_RANGE` | Recoverable host-operation errors; handle them before returning |
| `OKK_UNSUPPORTED` | Unimplemented host operation |

Returning an invalid status, a contract fault, or a result of the wrong shape
stops and poisons the runtime. For an ordinary domain error, call `fail` and
return `OKK_FAILED`. Okkama receives `NativeFailure` with `code()` and `message()`;
the host supplies `domain()` and `operation()`. Translate these codes into a
package error enum in the `.ok` wrapper, as imagekit and std do. Exceptions,
`longjmp`, and unwinding must never cross the C ABI.

`state_new(type, payload, bytes)` transfers an opaque payload only on success.
`bytes` is the native memory the state holds, as the extension declares it: it
brings the next collection closer, and until the payload drops it counts in
what the runtime holds and in the collection threshold (#1324), so a runtime's
own memory budget (`MemoryScope::Runtime`) sees it; the CLIs' `--max-memory`
reads the process allocator and checks `bytes` only when the state is created.
It is fixed at creation: ABI 1 has
no call to report growth (the extras below have none yet), and it is at most `u32::MAX`. The state's drop callback runs once on
the VM thread, at explicit release, dead-cell collection, or runtime teardown.
`state_get` and `state_release` after release fail with `already_closed`.
The `native object` carries no language ownership token. Put it in an ordinary
object with `destroy { release(state); }` for deterministic release on ordinary
scope exit, failure and cancellation. Budget stops do not promise that cleanup.

### Extras: what a newer host adds to ABI 1 (#1321)

ABI 1 is frozen: the descriptor, `okk_host`, the callbacks and ABI number 1 do
not change. A newer host can still offer more, as *extras*, by name. An
extension may export a second, optional function:

```c
uint32_t okkama_extension_attach(const okk_extras *extras);

typedef struct okk_extras {
    uint32_t size;      /* bytes of this table as this host built it */
    uint32_t revision;  /* the number of the last revision this host implements; 0: no entries */
    /* entries follow: function pointers only, appended only, never moved, never removed */
} okk_extras;
```

A host that knows it calls it once per process for this library, on the thread
that loads the library, after the descriptor is accepted and before any other
callback of the library. The rules:

1. **An entry is present** when `offsetof(entry) + sizeof(pointer) <= extras->size`
   **and** the pointer is not null. A host may null an entry it cannot offer on
   a platform or in a mode.
2. **Every entry is optional.** An extension that needs one and does not find it
   takes its ABI 1 fallback. A requirement that cannot fall back is ABI 2, not an
   entry.
3. The table lives as long as the process. The extension may keep the pointer.
4. `attach` returns `OKK_OK`. Any other status refuses the library with a load
   error that names it. The SDK's export always returns `OKK_OK`.
5. A host calls `attach` **before** any `prepare`, sync callback, `execute`,
   state `drop` of that library, in any runtime of the process.
6. An old host never calls it; a new host that does not find the symbol goes on
   as today.
7. Each entry's comment states its threads, how often it may be called and what
   it may not do. Nothing is inherited from `okk_host`'s rules.
8. Versions: a new revision of the table is an SDK patch release (0.1.x) and a
   host minor change. The descriptor, `okk_host`, the callbacks and ABI number 1
   do not change.

`attach` itself has no call, so it cannot use `okk_host`; it must return and must
not unwind. Never copy the table or read past `size`: an older host builds a
smaller one. `okkama_ext.h` holds the same rules next to `okk_extras`.

| | Host without extras (Okkama 0.7.9 and older) | Host with extras (0.7.10 and later) |
|---|---|---|
| Extension without attach | loads, ABI 1 | loads, plain ABI 1 |
| Extension with attach | loads; attach is never called, so the extension takes its ABI 1 fallbacks | loads; attach is called once; each entry is used where both sides have it |

| Revision | Okkama | Entries |
|---|---|---|
| 0 | (0.7.10 work, never released alone) | none: the table only tells the extension that its host has extras |
| 1 | (0.7.10 work) | `cancel_watch`, `cancel_unwatch`: the cancellation notification (#1289), below |
| 2 | 0.7.10 | `bytes_retain`, `bytes_release`, `bytes_alloc`, `bytes_finish`, `bytes_discard`: large `@byte` values without a copy on the VM thread (#1300), below |

This table lists each further entry when a release has it.

**Revision 1: the cancellation notification** (#1289). Two entries, so a call
is *told* instead of polling `okk_cancel`:

```c
uint32_t (*cancel_watch)(const okk_cancel *cancel, okk_notify notify, void *data);
void (*cancel_unwatch)(const okk_cancel *cancel);
```

- `cancel_watch`: any thread, while `execute` of the call that got `cancel`
  runs. Ask to be told when the cancellation is requested. `notify(data)` is
  called at most once: at once, inside this call, when it is already
  requested; otherwise on the thread that requests it. It must be short, must
  not block and must not call the host. **`notify` must not call
  `cancel_watch` or `cancel_unwatch`**: it runs under the registration's lock,
  so either call would hang, on the VM thread for a task cancellation; the host
  refuses them there (`OKK_RANGE`, and nothing). Statuses: `OKK_OK`, registered
  or already told; `OKK_UNSUPPORTED`, this call cannot notify, poll as before;
  `OKK_RANGE`, a null `cancel` or `notify`, or a call from inside a `notify`,
  nothing registered. One registration per call; a second replaces the first.
- `cancel_unwatch`: any thread. Ends the registration. When it returns,
  `notify` is not running and will not run. The extension calls it before
  `execute` returns if it registered; the host drops a registration left when
  `execute` returns.
- When: a task cancellation (`cancel()`, a `Within`/`Before` limit, a closing
  scope) and teardown are told at once, on the VM thread. A run interruption
  (`--timeout`, an embedding's interrupt flag) has no setter the host could
  hook: one host thread for the process reads the flags of the watched calls
  every 2 ms and tells them, and sleeps while no call is watched. A host API
  for immediate interruption can come later without changing the entries.

The Rust SDK uses them for `Cancel`'s `on_cancel`, `fd` and `wait` (below) and
falls back to its watcher thread on a host without them.
`OKKAMA_EXT_CANCEL_WATCH=0` makes this host offer revision 1 with both entries
null, as an older host would behave, so both paths run on one binary.

Three things hold under every ABI number: the first 8 bytes of a descriptor
are `abi` and `size`; a host never unloads a library before the process ends;
exported symbols whose names start with `okkama_extension` are reserved for
the ABI.

## Async and threads

**Keep VM-thread callbacks below 1 ms.** Longer work belongs in an async export:

1. `prepare` runs on the VM thread on first poll of the cold Future; copy inputs
   and retain independently owned state references.
2. `execute` runs on the blocking pool without VM access. Poll `okk_cancel` when
   appropriate. Never call the host table here.
3. `complete` runs on the VM thread in a new scope, constructing the result.
4. `drop(job)` runs once after completion, or instead on cancellation/teardown;
   it may run on either thread, after execute returns, and cannot use the host.

Successful prepare transfers job ownership even for a null pointer. On a failed
prepare the extension must free anything it allocated. Complete does not free
the job. Cancellation waits for execute to return, skips complete and then drops
the job; it cannot forcibly stop arbitrary native code. Copy a state reference
in prepare (an Arc in Rust), because the program can release the host state while
a job is executing. Shared-state payload destruction occurs after the last Arc.

**Cancellation is a request** (#1257). The host sets `okk_cancel` when the task
is cancelled (also by a `Within`/`Before` limit), when the run times out or is
interrupted, and at teardown; it never clears it. `cancelled()` may be called
from any thread, but only until `execute` returns: join helper threads that poll
it before returning. The host waits for `execute` either way, then discards
whatever it produced (`complete` is skipped even if `execute` had finished) and
drops the job. So the outcome of a cancelled or timed-out call is unknown to the
program: the operation may have completed, partly completed or not started, and
callers must treat its side effects as unknown. An extension that sees the flag
should stop waiting, make remote state definite if it can (cancel the statement
on the server, close the connection) and never reuse a connection left in the
middle of a protocol exchange. An `execute` that ignores the flag still delays
the cancelled Future until it returns.

**`@byte` crosses the boundary by copy, on the VM thread** (#1300). ABI 1 has no
byte view that outlives a callback and no constructor that adopts an extension's
buffer. An async export therefore copies each `@byte` argument into its job in
`prepare` and each `@byte` result into an Okkama array in `complete`, while no
other task runs: timers and other tasks wait that long.

What it costs depends on the machine and above all on whether the memory is
fresh: every page touched for the first time faults, and on a virtual machine a
fault is expensive. The argument is copied into memory the extension allocates
(for a Rust extension, the system `malloc`). On Linux, glibc maps a block of
32 MiB or more anew for every call and unmaps it afterwards, so such an argument
pays the faults on every call; smaller blocks are reused after the first call
of a size. The result's array comes from the host's allocator (mimalloc), which
keeps freed memory; `complete` also frees the extension's vector, which on Linux
unmaps a block of 32 MiB or more.

Measured on 2026-12-05 (#1334) with `tools/sdk/copy-cost`: an extension that
does nothing but the two copies, and the host's own timing of the two callbacks,
10 calls per size, three runs; the 0.7.4 candidate. "First" is the first call of
a size in a process, "later" the calls after it. The GitHub runners are shared
virtual machines: a run gets whatever CPU it is given (the Linux runner's two
CPUs below differ by a factor of 2.5) and single calls spike.

| VM thread per call | macOS arm64, Apple M2 Max, local machine | macOS arm64, GitHub `macos-15` runner (Apple M1, virtual) | Linux x86_64, glibc 2.39, GitHub `ubuntu-24.04` runner (Intel Xeon 6975P-C / AMD EPYC 7763) |
|---|---|---|---|
| argument, under 32 MiB | 0.022 ms/MiB | 0.07–0.1 ms/MiB (16 MiB 1.1–1.7 ms) | first 0.37–0.43 / 0.45–0.65 ms/MiB (16 MiB 6.6–6.9 / 9.3–10.5 ms), later 0.07–0.1 ms/MiB (16 MiB 1.2–1.6 ms) |
| argument, 32 MiB and more | 0.022 ms/MiB (64 MiB 1.3–1.8 ms) | 0.07–0.1 ms/MiB (64 MiB 4–6.5 ms, single calls to 10 ms) | every call 0.42 / 1.05 ms/MiB (48 MiB 20 / 51 ms, 64 MiB 27 / 68 ms) |
| result | first 0.07–0.09 ms/MiB (64 MiB 4.5–6 ms), later 0.022 ms/MiB (64 MiB 1.4–1.5 ms) | first 0.2–0.5 ms/MiB (16 MiB 4.7–7.8 ms, 64 MiB 14–23 ms), later about 0.05 ms/MiB (64 MiB 2.7–3.4 ms) | first 0.22–0.29 ms/MiB (16 MiB 3.6–4.7 ms, 64 MiB 14–18 ms), later 0.08–0.1 ms/MiB under 32 MiB, 0.16 ms/MiB from 32 MiB (64 MiB 10–11 ms) |
| 1 ms reached at | argument about 45 MiB; result about 12 MiB first, 45 MiB later | argument about 8–16 MiB; result about 4 MiB first (single calls from 1 MiB), about 20 MiB later | argument about 2–3 MiB first, 10–14 MiB later, every call from 32 MiB; result about 4 MiB first, about 12 MiB later |

A 1 MiB `@byte` stayed under 1 ms in every run on the local Mac and the Linux
runner; the macOS runner had single 1 MiB calls of 1.0–1.1 ms. Other machines
differ; the figures are for orientation, and `python3 tools/sdk/copy-cost/run.py
--okkama PATH` (a development or CI build, which reports every callback over
1 ms) repeats them on yours. An `@byte` that is not a flat byte array (built
element by element) and `OKKAMA_EXT_CHECK=1` add one copy more. A sync export's
`&[u8]` parameter is a borrowed view, without a copy, but the whole sync call
runs on the VM thread. For large data:

- keep it native: a `native object` owns the buffer and the program passes the
  object, not the bytes (an image package's decoded picture);
- pass a path and let `execute` read the file;
- do the steps in one call (decode, resize and encode in one job) so that only
  the input and the small result cross;
- exchange it in chunks of a MiB or two (an `append` or `read_range` on a native
  object), so that other tasks run between the calls; on Linux keep chunks well
  under 32 MiB, where each call maps fresh memory.

**Without the copies: revision 2 of the extras** (#1300). A host with the
[extras](#extras-what-a-newer-host-adds-to-abi-1-1321)' revision 2 (Okkama
0.7.10 and later) lets a *large* `@byte` cross without a copy on the VM thread:

```c
uint32_t (*bytes_retain)(okk_call *call, okk_slot value, const uint8_t **data, size_t *len, void **pin);
void (*bytes_release)(void *pin);
uint32_t (*bytes_alloc)(size_t len, uint8_t **data, void **block);
uint32_t (*bytes_finish)(okk_call *call, void *block, size_t used, okk_slot *result);
void (*bytes_discard)(void *block);
```

- **Arguments: a retained view.** `bytes_retain` (VM thread, in `prepare` or a
  sync callback) keeps the value readable after the callback returns, until
  `bytes_release(pin)` (any thread, exactly once, also after the runtime has
  ended). The host keeps the value alive while it is pinned, so a job that holds
  a view also holds the value's memory: release it when done. `OKK_UNSUPPORTED`
  for a small value, one that is not flat bytes, and always in checked mode:
  copy it as before.
- **Results: a block the host adopts.** `bytes_alloc` (any thread, `execute`
  too) gives a writable block of `len` bytes; `bytes_finish` (VM thread, in
  `complete` or a sync callback) turns its first `used` bytes into the `@byte`
  without a copy and consumes the block whatever the status; `bytes_discard`
  gives back a block that will not be finished. `OKK_UNSUPPORTED` for a small
  `len`: use `bytes_new`. The bytes count toward the run's memory when they are
  finished, which checks the budget (`OKK_STOPPED` past it). There is no way to
  adopt a buffer the extension allocated itself: a foreign pointer with a
  foreign `free` would be a second representation of `@byte`.
- "Large" is more than 1016 bytes (past the heap's largest small cell); below it
  a copy is cheap. In the Rust SDK, `HeldBytes` and `HostBytes` use the entries
  (below); `&[u8]` and `Vec<u8>` keep copying.
- `OKKAMA_EXT_BYTES_VIEW=0` makes this host offer the five entries null, as an
  older host behaves, so both paths run on one binary. `--stats` reports the
  bytes still pinned at the end of a run (`extension @byte bytes pinned`), and
  the devtrace counters `extension byte copies on the VM thread` and
  `extension bytes copied on the VM thread` (`OKKAMA_DEV=runtime`) count what
  the host and the jobs copied there.

Checked (`OKKAMA_DEV=runtime`, macOS arm64), okkama-image style: a 68 MiB
result returned and passed back as an argument cross with no copy on the VM
thread with `HostBytes` and `HeldBytes`, against two copies (68 MiB each) with
`Vec<u8>` and `&[u8]`, on both engines.

Sync, prepare, complete and state-drop callbacks have at least 768 KiB stack
headroom (`OKKAMA_EXT_STACK`). `OKKAMA_DEV=runtime` reports sync calls over 1 ms.
Independent runtimes can use the same library on different threads: protect
process-global state. A library's own Tokio runtime does not share Sparrow's
reactor. Model event streams with pull operations such as `native async next`.

## Rust SDK

The SDK is three crates in `okkama-rs/crates` (#1238). An extension depends only
on `okkama-ext`; the other two come with it:

| Crate | Holds | Dependencies |
|---|---|---|
| `okkama-ext` | `#[native]`, `#[state]`, `extension!`, `Failure`, `Shared<T>`, the value mapping | `okkama-ext-abi`, `okkama-ext-macros` (exactly the same version), `num-bigint` 0.4.8+ |
| `okkama-ext-macros` | the proc macros; their output names only `okkama_ext` | `syn`, `quote`, `proc-macro2` |
| `okkama-ext-abi` | ABI 1: the `okk_*` types and constants, and `include/okkama_ext.h` | none |

None of them depends on the compiler, Sparrow or any other workspace crate. The
host shares `okkama-ext-abi` (`okkama-runtime-abi` re-exports it as `ext`), and
its `tests/header.rs` compiles the C header against the Rust definitions.

**Versions.** The SDK has its own semver, apart from the Okkama toolchain's
version and from the wire ABI's number (`OKKAMA_EXT_ABI`, which the host matches
exactly). The three crates are released together with one version (a test checks
it), and `okkama-ext` pins `okkama-ext-macros` exactly. `okkama-ext-abi` 0.1.x is
ABI 1; `okkama-ext` and `okkama-ext-abi` state the ABI they speak in
`[package.metadata.okkama] ext-abi`. Before 1.0, a new wire ABI, a breaking change
to the Rust API or a higher MSRV raises the minor version; anything else the patch
version, including support for a new revision of the extras. MSRV 1.97 and edition 2024 are written in the SDK's manifests, not
inherited from the toolchain's. `num-bigint` 0.4 is a public dependency
(`okkama_ext::BigInt`); the SDK has no features and no build scripts. The C names
of ABI 1 live in `okkama-ext-abi` only; `okkama-ext` does not re-export them.

**ABI 1 is frozen.** `okkama-ext-abi` checks every structure's size and field
offsets at compile time on each target, `tests/header.rs` compiles the header
against the Rust definitions, and a test compares the header's declarations with
ABI 1 as released (the same in Okkama 0.6.8 through 0.7.9). The header's extras
section (`okk_extras`, `okkama_extension_attach`) is outside that comparison; its
own test lets a revision only append entries. That the declarations
are unchanged does not mean every release was tested: only the cells below were.

**License.** The three SDK crates are `MIT OR Apache-2.0`: their manifests
say so, each package holds `LICENSE-MIT` and `LICENSE-APACHE`, and each source
file and `okkama_ext.h` start with that SPDX identifier. This covers the SDK
crates only. The rest of Okkama (the compiler, the runtime and the standard
library) stays GPL-3.0-only. An additional permission under section 7 of the
GPL v3, for extensions that use only the C ABI described above, is being
drafted; it is not in effect, and until it is, the runtime's license has no
exception. This page describes the files and fields, not what the licenses
allow for a particular extension.

**Published.** `okkama-ext`, `okkama-ext-macros` and `okkama-ext-abi` 0.1.0
are on crates.io since 2026-12-05; an extension names `okkama-ext = "0.1.0"`.
The repository keeps `publish = false`: a publication is the owner's, from a
`git archive` of the release commit. The repository's SDK is 0.1.1, to be
published with Okkama 0.7.10. A checkout works too
(`okkama-ext = { path = "/path/to/okkama/okkama-rs/crates/okkama-ext" }`, at a
release tag).

What 0.1.1 adds for an extension (wire ABI 1 unchanged; an extension built
with it still loads on Okkama 0.6.8–0.7.9, which offer no extras, and keeps the
0.1.0 behaviour there):

- `extension!` exports `okkama_extension_attach`; a host with extras (0.7.10
  and later) hands it its `okk_extras` table, and `okkama_ext::extras::revision()`
  and `size()` say what it offers (`None` on an older host) (#1321).
- `Cancel::on_cancel`, `fd` and `wait` are woken by the host (extras revision
  1) instead of the SDK's watcher thread polling `okk_cancel` (#1289).
- `HeldBytes`, a `@byte` argument a blocking native reads in `execute` without
  a copy on the VM thread, and `HostBytes`, a `@byte` result written into a
  block the host adopts without a copy (extras revision 2; a small value, an
  older host or checked mode copies as `&[u8]` and `Vec<u8>` do) (#1300). The
  names belong to the SDK: a state may not take them, and a native may not use
  another type of either name.

Tested combinations: the SDK's contents as packaged from this repository's 0.7.4
work, with the named host's archive. The 0.7.4 rows and the Linux 0.7.3 row used the
final archives (`.crate` sha256: okkama-ext-abi `c533945a…38da04`, okkama-ext-macros
`b1371e19…e141f2b`, okkama-ext `033bca71…c2c4ff`):

| SDK | Wire ABI | Okkama host | Platform | Rust (consumer) | Checked |
|---|---|---|---|---|---|
| 0.1.0 | 1 | [0.7.3](https://github.com/Okkama-lang/okkama/releases/tag/v0.7.3) | macOS arm64 | 1.97.0, 1.97.1 | consumers on edition 2021 and 2024, the packages' own tests, `ext declare`, the conformance programs plain and with `OKKAMA_EXT_CHECK=1` (also `Cancel`, the watcher's `on_cancel` and `wait`, `Taken` delivered and given back), the Blade walkthrough below |
| 0.1.0 | 1 | [0.7.3](https://github.com/Okkama-lang/okkama/releases/tag/v0.7.3) | Linux x86_64 (glibc, GitHub `ubuntu-24.04`, no emulation) | 1.97.1 | okkama-mysql's CI ([run](https://github.com/Okkama-lang/okkama-mysql/actions/runs/47525561719)): the three crates packed with `cargo package` and found through source replacement, the native library built, the Okkama end-to-end tests against MySQL 8.4 plain and with `OKKAMA_EXT_CHECK=1`, `ext declare`, an independent Blade project's `blade sync`, `build` and `run` |
| 0.1.0 | 1 | 0.7.4 candidate (release/074 `1816c63b0`, archives of [Packages run 47538047174](https://github.com/Okkama-lang/okkama/actions/runs/47538047174)) | macOS arm64 | 1.97.0, 1.97.1 | `tools/sdk/check.py --okkama --blade` with that archive's `okkama` and `blade`: the packages' own tests, the three consumers, `ext declare`, the conformance programs plain and with `OKKAMA_EXT_CHECK=1`, the eight faults, the Blade walkthrough below |
| 0.1.0 | 1 | 0.7.4 candidate (the same commit and Packages run) | Linux x86_64 (glibc, GitHub `ubuntu-24.04`, no emulation) | 1.97.0, 1.100.1 | the same checks ([run 47543892973](https://github.com/Okkama-lang/okkama/actions/runs/47543892973)) |
| 0.1.0 (crates.io) | 1 | 0.7.10 work (#1321, extras revision 0) | macOS arm64 | 1.97.1 | an extension built against the published 0.1.0, which has no `okkama_extension_attach`: the okkama-cli Rust sample's values, states, failures and blocking jobs on the JIT and the interpreter, plain and with `OKKAMA_EXT_CHECK=1`; no attach (devtrace) |
| 0.1.0 with #1321 (repository, unpublished) | 1, extras | [0.7.9](https://github.com/Okkama-lang/okkama/releases/tag/v0.7.9) (its macOS arm64 archive) | macOS arm64 | 1.97.1 | an extension with `okkama_extension_attach` on a host without extras: the same sample, `okkama_ext::extras::revision()` `None` in a sync call and a blocking job on both engines, plain and checked; `ext declare`; the C attach sample never attached |

Other hosts and platforms are untested; extensions load on Unix only.

### From an empty project to a Blade package

This is the path checked for SDK 0.1.0 with the released
[Okkama 0.7.3](https://github.com/Okkama-lang/okkama/releases/tag/v0.7.3) (its
macOS arm64 archive, `okkama` and `blade`) and Rust 1.97.0 and 1.97.1, outside any
checkout of the repository, with an empty environment (its
own `HOME` and `CARGO_HOME`). The extension's manifest names the SDK by version
only: no `path`, `git` or `[patch]`, and no vendored crates (`num-bigint` and
the macros' `syn`, `quote` and `proc-macro2` are the crates.io releases).

**Where `okkama-ext = "0.1.0"` comes from.** Now from crates.io. Before the
publication, Cargo had to find the packaged crates in a registry that
replaces crates.io; the check used (and `tools/sdk/check.py` still uses) a Cargo
[local registry](https://doc.rust-lang.org/cargo/reference/source-replacement.html#local-registry-sources)
holding `okkama-ext-abi`, `okkama-ext-macros` and `okkama-ext` (from `cargo
package`, leaves first) and the crates.io releases they depend on, with this in
`$CARGO_HOME/config.toml` (`tools/sdk/check.py` builds such a registry from a
commit and runs this walkthrough). The crates stay `publish = false` in the
repository until publication is approved, and Cargo verifies `okkama-ext` against
the two packaged leaves only for publishable packages (otherwise it looks for
`okkama-ext-abi` on crates.io); check.py therefore lifts the flag in a throwaway
`git archive` copy and packages there with verification, never `--no-verify`:

```toml
[source.crates-io]
replace-with = "okkama-sdk-local"

[source.okkama-sdk-local]
local-registry = "/path/to/registry"
```

**1. Two empty projects:** the package `greet`, which carries the native code,
and the application `hello`.

```sh
blade new greet
blade new hello
cd greet
rm src/main.ok
cargo new --lib --vcs none --name greet-native native
```

**2. The crate.** `greet/native/Cargo.toml`:

```toml
[package]
name = "greet-native"
version = "0.1.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
okkama-ext = "0.1.0"
```

`greet/native/src/lib.rs`:

```rust
//! A small extension on the packaged SDK: scalars, text, bytes, collections, big integers,
//! a failure, and a shared state used by a blocking job.
use okkama_ext::{BigInt, Failure, Shared, extension, native, state};
use std::collections::BTreeMap;

#[native]
fn add(a: i64, b: i64) -> i64 { a.wrapping_add(b) }

#[native]
fn greeting(name: &str) -> Result<String, Failure> {
    if name.is_empty() {
        return Err(Failure::new("empty_name", "a greeting needs a name"));
    }
    Ok(format!("Hello, {name}!"))
}

#[native]
fn square(value: BigInt) -> BigInt { &value * &value }

#[native]
fn reversed(bytes: &[u8]) -> Vec<u8> { bytes.iter().rev().copied().collect() }

#[native]
fn counts(words: Vec<String>) -> BTreeMap<String, i64> {
    let mut counts = BTreeMap::new();
    for word in words { *counts.entry(word).or_insert(0) += 1; }
    counts
}

#[native]
fn initial(text: &str) -> Option<char> { text.chars().next() }

#[state(shared)]
struct Text(String);

#[native]
fn text(value: &str) -> Text { Text(value.to_owned()) }

#[native(blocking)]
fn shout(text: Shared<Text>) -> String { text.0.to_uppercase() }

#[native(release)]
fn release(text: Shared<Text>) { drop(text); }

extension!("greet/native", [add, greeting, square, reversed, counts, initial, text, shout, release],
    states: [Text]);
```

The module name in `extension!` is the package's name and the file the
declarations will live in (`greet/native` for `src/native.ok`). `extension!`
takes `states: [...]` even when there are none.

**3. Lock, build, declare.** `blade build` builds with `--locked`, so the
package keeps its own `Cargo.lock`:

```sh
cd native
cargo generate-lockfile
cargo build --release --locked
cd ..
okkama ext declare native/target/release/libgreet_native.dylib > src/native.ok
rm -rf native/target
```

On Linux the library is `libgreet_native.so`. `okkama ext declare` printed
this `greet/src/native.ok`, used unedited:

```okkama
module greet/native;

native object Text;

native add(a is int, b is int) is int;

native greeting(name is string) is string;

native square(value is int) is int;

native reversed(bytes is @byte) is @byte;

native counts(words is @string) is %string:int;

native initial(text is string) is Maybe<char>;

native text(value is string) is Text;

native async shout(text is Text) is string;

native release(text is Text) is void;
```

**4. The package.** `greet/blade.toml`:

```toml
[module]
name = "greet"
version = "1.0.0"

[native]
crate = "native"
```

A wrapper owns the native state, `greet/src/greet.ok`:

```okkama
module greet/greet;

import "native" take Text, text, shout, release;

// Text kept in native memory; released when the owner goes out of scope.
object Loud {
    has state is Text;
    // Copies the text into native storage.
    Loud(value is string) { state = text(value); }
    destroy { release(state); }
    // The text in upper case, computed on the blocking pool.
    async shouted() is string { await shout(state); }
}
```

**5. The application.** `hello/blade.toml` depends on the package and allows
its native code:

```toml
[module]
name = "hello"
version = "1.0.0"

[build]
entry = "src/main.ok"
output = "target/hello.spb"

[run]
args = []
env = {}

[dependencies]
greet = { path = "../greet", version = "1.0.0" }

[native]
allow = ["greet"]
```

`hello/src/main.ok`:

```okkama
module hello;

import "io/stdout" take Stdout;
import "pkg/greet/src/native" take add, greeting, square, reversed, counts, initial;
import "pkg/greet/src/greet" take Loud;

async main() is int {
    let out = Stdout();
    out.writeln(add(a: 2, b: 40));
    out.writeln(greeting(name: "Okkama"));
    out.writeln(square(value: 9223372036854775807));
    confirm reversed(bytes: [byte(1), byte(2), byte(255)]) == [byte(255), byte(2), byte(1)];
    let words = counts(words: ["a", "b", "a"]);
    out.writeln(words["a"]);
    out.writeln(initial(text: "") else '-');
    out.writeln(initial(text: "Okkama") else '-');
    out.writeln(await Loud(value: "async bird").shouted());
    try { greeting(name: ""); }
    catch failure is NativeFailure { out.writeln(failure.code() + ": " + failure.message()); }
    0;
}
```

**6. Build and run** in `hello`:

```sh
$ blade sync
+ greet 1.0.0
greet 1.0.0 carries native code
$ CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=4 blade build
built target/hello.spb
$ blade run
42
Hello, Okkama!
85070591730234615847396907784232501249
2
-
O
ASYNC BIRD
empty_name: a greeting needs a name
$ blade run --no-native
RuntimeError: Native symbol "greet/native@0::add/2" is not registered
```

`blade build` also prints Cargo's progress; the library is
`target/native/greet/extension.dylib`, which `okkama exec --ext
target/native/greet/extension.dylib target/hello.spb` loads the same way. With
`OKKAMA_EXT_CHECK=1` the output is the same.

**macOS and `debug = "line-tables-only"`.** Several external packages set
`[profile.release] debug = "line-tables-only"` because dyld refused their
libraries built with Xcode 27's linker (ld-27106) and no debug information
("mis-aligned LINKEDIT string pool"). The walkthrough's library and the
conformance extension load without it with that same linker (Command Line Tools
27.2, the default release profile). If dyld refuses a library with that message,
add the line.

The in-repository examples (`examples/extensions/imagekit/native`) depend on
the SDK by relative path and also patch `num-bigint` with the repository's
faster copy; an extension needs neither.

### Macros, states and types

`#[native]` generates the descriptor and a shim with panic containment; exported
functions remain ordinary Rust functions, under any name (`execute`, `job` and
`guard` too; the generated code names the SDK by full paths, #1256). Names that
begin with `__okk_`, `__Okk` or `__OKK_` are reserved for it, and so are exported
symbols that begin with `okkama_extension`: `extension!` exports the descriptor
`okkama_extension` and `okkama_extension_attach`. `okkama_ext::extras::revision()`
answers what the host offers beyond ABI 1: `None` on a host without extras
(Okkama 0.7.9 and older), otherwise the revision it implements (0 for 0.7.10).
Ask it in any callback, from any thread; the SDK keeps its ABI 1 fallback for
every extra a host does not offer. Use unwinding builds: `panic = "abort"`
ends the process. `#[native(blocking)]` copies borrowed inputs into the job and
publishes its result on the VM thread. It accepts `Shared<T>` for states, with
`T: Send + Sync`. To see cancellation, take `cancel: &Cancel` as the last
parameter and check `cancel.requested()` (see *Cancellation is a request* above):

```rust
// `start`, `poll` and `kill` stand for the driver's own calls.
#[native(blocking)]
fn query(sql: &str, cancel: &Cancel) -> Result<i64, Failure> {
    let pending = start(sql);
    loop {
        if let Some(rows) = pending.poll(Duration::from_millis(10)) { return Ok(rows); }
        if cancel.requested() { pending.kill(); return Err(Failure::new("cancelled", "query cancelled")); }
    }
}
```

Once cancellation is requested the host discards whatever the function returns,
this `Failure` too: returning it only ends the call early. `Cancel` is not part
of the Okkama signature (`native async query(sql is string) is int;`) and needs
no newer host: ABI 1 always passed the flag. It is lent for
the call; it is `Sync`, so scoped threads may poll it. Without the parameter the
function cannot see cancellation and must return for it to settle.

**Being told instead of polling** (#1289). A function blocked in a syscall (a
socket read, `connect`) does not see the flag until the syscall returns.
Instead of a helper thread per call, register with `Cancel`. On a host that
offers the extras' notification (revision 1, Okkama 0.7.10 and later) the host
tells the call: at once for a task cancellation, a limit or teardown, within
2 ms for a run interruption, and the extension starts no thread. On an older
host ABI 1's flag can only be polled: the extension's one watcher thread polls
the flags of registered calls every `CANCEL_TICK` (2 ms) and sleeps while none
is registered. The code is the same either way:

```rust
// `Conn`, `request` and `io_failure` stand for the extension's own code.
#[native(blocking)]
fn get(conn: Shared<Conn>, key: &str, cancel: &Cancel) -> Result<Vec<u8>, Failure> {
    let socket = conn.socket.try_clone().map_err(io_failure)?;
    let _guard = cancel.on_cancel(move || { let _ = socket.shutdown(Shutdown::Both); });
    conn.request(key).map_err(io_failure)  // the read fails at once when the socket is shut down
}
```

- `cancel.on_cancel(f)` returns a guard. `f` runs once on the thread that
  requests the cancellation (the VM thread for a task's; the host's ticker for
  a run interruption) or, on an older host, on the watcher thread; at once if
  cancellation was already requested. Keep it short, and do
  not register on the same `Cancel` from it. After the guard is dropped, `f`
  has run or never will.
- `cancel.fd()` (unix) returns a descriptor that becomes readable on the
  request. `poll(2)` it together with the call's sockets.
- `cancel.wait()` returns a future that resolves on the request. It works in
  any executor (`tokio::select!` inside `block_on`); the SDK depends on no runtime.

All registrations end before the function returns, even a leaked guard's,
because the borrow of the host's flag ends there. With the watcher, latency is
at most one tick (median 1.2 ms, max 2.4 ms measured). A registration costs
about 0.2 µs and an unused `Cancel` nothing. With Okkama 0.7.2, a `Within` of
100 ms around a read that would block for good returns after 102–105 ms, for
one call and for 32 concurrent ones, with one watcher thread. With the host's
notification no watcher thread starts; a `future.cancel()` of a call frozen in
a socket read settled in 0.3–0.8 ms against 0.5–2.8 ms with the watcher
(macOS arm64, a debug build on a busy machine: orientation only).

**Values taken from a source** (#1290). A function that *takes* something (a
consumer poll, a queue pop, a stream read) has already moved the source's
position when it returns. If the host then discards the result, the value would
be gone. That happens after a cancellation, also one that arrives after the
function returned, or when the host refuses an allocation while it writes the
value. Return `Taken<T>` (or `Result<Taken<T>, Failure>`) with the way to put
the value back:

```rust
#[native(blocking)]
fn next(queue: Shared<Queue>, wait_ms: i64) -> Taken<Option<Record>> {
    let record = queue.pop(Duration::from_millis(wait_ms as u64));
    let source = queue.clone();
    Taken::new(record, move |record| if let Some(record) = record { source.push_front(record); })
}
```

The Okkama signature is `T`'s (`native async next(queue is Queue, wait_ms is int) is Maybe<Record>;`).
The SDK calls the give-back exactly once with the value when it did not reach
the program, and drops it unused when it did. A value *reached the program*
when it was published: `complete` (or a sync function's shim) wrote it and
returned OK. The shim keeps the value in the job until the write succeeds, so a
refused allocation gives it back as well. ABI 1 already says which case
happened, because the job's `drop` runs once, after `complete` or instead of it.
So this needs no newer host, and functions that do not return `Taken` get
exactly the shims they had before. The host drops the job before the cancelled
Future settles, so the value is back before the program can make its next call.

The give-back runs on the VM thread or a pool thread, as part of dropping the
job, without host access: keep it short and do not panic in it. It also runs
when a `Taken` is dropped undelivered elsewhere, for example when the function
panics after taking. `T` is an ABI value (scalars, `BigInt`, `String`, `Vec`,
`BTreeMap`, `Option`) or one state; `Taken` must be the whole result, not part
of a collection. Two limits:

- A value given back can **reorder** with concurrent pulls from the same
  source: another call may take the next value before this one returns.
- At **process exit** the give-back may not run (the runtime does not drop
  every job). Keep a durable position for that case, as for a crash: commit
  offsets or acknowledge only what the program confirmed.

The hook covers what the host discards. It cannot see what the program does
after the value was published. A settled await is not undone (Bible 20.5): the
awaiter gets the value even if it is cancelled afterwards. (#1302: on 0.7.2 a
`Within` or a task cancel that races with publication can still drop a
published value.) Whether the program has *processed* a value is a protocol
matter. AMQP settles each delivery explicitly. A pull export can take a `seen`
argument, the sequence number of the last value the Okkama wrapper received,
and keep each value until a later call confirms it. Use that when the program
must confirm end to end; `Taken` is enough when the only risk is the host's
discard.

`#[state]` uses Box storage and supports `&T`, `&mut T`, and a by-value argument
that releases and moves the payload. `#[state(shared)]` uses Arc storage. Release
shared state with `#[native(release)]`, not a by-value T. Release shims always
release after the function, including on failure or panic. Conflicting borrows
fail with `state_borrowed`; shared mutable access requires a unique Arc.

A state that owns native memory (pixels, buffers, caches) says how much with
`#[state(bytes = method)]` or `#[state(shared, bytes = method)]`, a method
`fn(&self) -> usize` (#1301); another signature does not compile. The SDK adds
it to the payload box's size in `state_new`, so the host counts it as the
state's `bytes` (C ABI 1 above) while the state lives: in the collector's
threshold and in a runtime's own memory budget (`MemoryScope::Runtime`:
embedders, the playground). The CLIs' `--max-memory` reads the process
allocator, which does not see an extension's memory, and checks `bytes` only
when the state is created. A state cannot declare
more than 4 GiB: the SDK cuts the sum to `u32::MAX`, the limit of every ABI 1
host. It is read once, at creation: ABI 1 has no
call to report growth (#1321), so report the size the state will keep. Hosts
before 0.7.4 count it only until the next collection (#1324).

- The method runs on the VM thread when the state is created: in a
  `#[native(blocking)]` function, in `complete`. Keep it cheap, and do not block
  or panic there. A panic stops the run as any panic does; a `Taken` state goes
  back to its source.
- The host stops counting a `shared` state's bytes when the state is released,
  even if a blocking job still holds its `Arc` and so its memory.
- Under a runtime's own memory budget, a state left to the collector counts until a
  collection finds it dead, and the budget does not collect before it stops
  the run. Release states explicitly (`destroy { release(state); }`).

The SDK maps `i64`, `BigInt`, `f64`, `bool`, `u8`, `char`, `&str`/`String`,
`&[u8]`/`Vec<u8>`, `HeldBytes`/`HostBytes` (#1300), `Vec<T>`, `BTreeMap<K,V>`, `Option<T>`, states and `()`.
Use `Result<T, Failure>` for domain errors, and `Taken<T>` for a value taken from a source. An Okkama int outside i64 is
`out_of_range` when read as i64; use BigInt when arbitrary precision is needed.
`Vec<u8>` arguments, every argument of a `#[native(blocking)]` function and all
`@byte` results are copied, on the VM thread; a sync `&[u8]` parameter is a view
(see [Async and threads](#async-and-threads) for the cost and the alternatives).
For large values use the two types of #1300 instead:

- `HeldBytes`, an argument: the host's retained view, readable in `execute`
  (`Deref<Target = [u8]>`, cheap to clone, released when the last clone drops).
  `is_view()` tells whether the host kept it or it is a copy.
- `HostBytes`, a result: a buffer of fixed capacity, written in `execute`
  (`with_capacity`, `zeroed`, `extend_from_slice`, `push`, `resize`,
  `spare_capacity_mut` with `set_len`, `io::Write`, `&mut [u8]`), adopted by the
  host without a copy. Writing past the capacity panics (`io::Write` reports
  `WriteZero`); dropping it unreturned gives the block back. When the host
  cannot allocate the block, or past 4 GiB, `try_with_capacity` returns a
  `HostBytesError` and `with_capacity` panics with the size (in a native, that
  fails the call as any panic does); no vector of the same size is tried. A
  vector is used only where the host offers no block (a small size, an older
  host).

Each falls back to a copy, with the same values, for a small value, on a host
without revision 2 (Okkama 0.7.9 and older, or `OKKAMA_EXT_BYTES_VIEW=0`) and
in checked mode.

```rust
#[native(blocking)]
fn info(file: HeldBytes) -> Result<i64, Failure> { header_width(&file) }   // no copy of a 48 MiB file
#[native(blocking)]
fn pixels(file: HeldBytes) -> Result<HostBytes, Failure> {
    let mut out = HostBytes::zeroed(decoded_size(&file)?);
    decode_into(&file, &mut out)?;                                     // written off the VM thread
    Ok(out)                                                            // adopted, not copied
}
```

The macros read types by the last segment of their path, so these names are
the SDK's own in a native's signature: `Cancel`, `Shared`, `Failure`, `BigInt`,
`HeldBytes`, `HostBytes`, `Taken`, `Result`, `Option`, `Vec`, `BTreeMap` and `String`; a type of the extension's
with one of these names is read as the SDK's. `HeldBytes` and `HostBytes` (since 0.1.1) are guarded: a state
may not take either name, and a path to another type of that name (`my::HeldBytes`) is refused; write them bare
or as `okkama_ext::HeldBytes`. Other limits of the macros: the
dependency must be named `okkama-ext` (the output names `::okkama_ext`), the
natives must be in the module of `extension!` and textually above it, a crate
has one `extension!`, and the module's major version is always 0
(`module@0::name/arity`).

## Okkama declarations

`okkama ext declare` gives a skeleton; a module can also be written by hand. For
a library exporting `create`, `uppercase` and `release` over a shared `Text`:

```okkama
module small/native;

// Native storage, owned by TextOwner.
native object Text;
// Copies at most 4096 UTF-8 bytes; too_long on larger input.
native create(value is string) is Text;
// Uppercase on the blocking pool.
native async uppercase(text is Text) is string;
// Releases storage; active jobs retain their own references.
native release(text is Text) is void;

// Owns the state and releases it on scope exit.
object TextOwner {
    has state is Text;
    TextOwner(value is string) { state = create(value); }
    destroy { release(state); }
    async upper() is string { await uppercase(state); }
}
```

Keep doc comments on the public wrapper for `okkama man`. Imagekit's
[wrapper](../examples/extensions/imagekit/src/image.ok) also maps failure codes
into typed `ImageError` cases.

Symbols are `module@major::name/arity`, for example
`small/native@0::uppercase/1`. Package modules without a version have major 0.
State identity uses the full module and type name. A signature may name a state
type of its own module short (`State` in `small/native@0::create/0` is
`small.native::State`) or in full; a short name never reaches another module's
type. Std natives name every state type in full. Apart from those names, the
runtime checks an extension's signature by the same rule the SPB verifier uses
for std natives (#1223). A signature mismatch refuses
binding before any native callback; an absent provider refuses when called.
Duplicate symbols and names in the reserved `runtime/` namespace are refused.
The formats of the descriptor's strings (`symbol`, `signature`, `params`,
state names) are written out in `okkama_ext.h`, above `okk_export`.

```sh
okkama ext declare path/to/libsmall_extension.so > native.ok
```

This loads a trusted library and prints an editable module skeleton with native
objects and parameter names. Add author documentation and wrappers yourself.
It supports one export module per library. Loading can run OS constructors even
though no native callback is called. macOS libraries normally end in `.dylib`.

## Loading and Blade packages

```sh
okkama run --ext path/to/library.so main.ok
okkama exec --ext path/to/library.so main.spb
OKKAMA_EXT_CHECK=1 okkama run --ext path/to/library.so main.ok
okkama run --no-native --ext path/to/library.so main.ok
```

`--ext` is repeatable; `--no-native` suppresses loading regardless of option
order. It does not disable std natives. Checked mode copies and invalidates
views at callback return to expose lifetime mistakes. Libraries stay loaded
until process exit. An SPB never chooses a library path. Restricted native
groups and embedding profiles refuse external extensions; wasm has no loader.

A Blade package declares its source crate:

```toml
[native]
crate = "native"
```

The application's root manifest opts into every native dependency, including
transitive ones:

```toml
[dependencies]
imagekit = { path = "../imagekit", version = "1.0.0" }
[native]
allow = ["imagekit"]
```

`blade sync` records and reports native packages but runs no Cargo. `blade build`
builds allowed cdylibs with `cargo build --release --locked` into
`target/native/NAME`; its stamp covers package contents, tool versions and the
library digest. `blade run` builds as needed and passes each library to
`okkama exec --ext`. `blade run --no-native` skips native builds and loading.
Set `CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=4` for offline builds. Blade copies
the package into `pkg/` and does not rewrite Cargo path dependencies, so a crate
that depends on the SDK by version (as in the walkthrough above) builds the same
from there; a path dependency must remain valid from the installed tree. Prebuilt extension distribution is not part of ABI 1.

## Limits and trust

ABI 1 has no callbacks into Okkama, actions/closures, `any`, ordinary object
layouts, or persistent VM references. Nested Maybe is not representable. The C
ABI supports `rat`, but the Rust SDK has no rational type mapping yet. Use a
byte payload such as CBOR for deep application structures.

Native work consumes no VM steps. Host allocations obey the configured memory
budget, but extension allocations do not; native stdout/stderr bypass the output
budget. Timeout and cancellation remain cooperative. Building runs Cargo build
scripts and loading runs OS constructors. Read [security-model §6](security-model.md#6-native-extensions-1083)
before deciding to load a library.
