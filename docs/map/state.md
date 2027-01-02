# State (update at the end of every task)

## The std revision measured (2027-01-02; #1894)

- The table and what is meant to be slower: `docs/std-revision-log.md`, its first entry. `okkama-native/src/roots.rs` opens the two frameworks of macOS with `dlopen`:
  linked, they cost every start 1.2 ms, and `ParallelMap` starts a process for each worker.

## Packages in Blade: P0 of the milestone (2027-01-02; #1947–#1952, #2033)

- `blade/tests/packages.rs` is the baseline of #1946: packages that say their name and version, run through the real `blade` and `okkama`. Resolver cases
  that `install.rs` had stay there.
- `install::check_installed` walks manifests, lock and `pkg/` without the network before check, build, run, test and the debugger (`project.rs`).
  `install::changed` finds packages changed by hand; the commands of `lib.rs` print them. `.blade-installed` has the digest of every file after the lock
  (`Files`), so the changed file is named without the repository; an earlier Blade reads such a record.
- The loader asks twice about an import: `check_import` by its path, before the file is looked for, and `check_found` by the file (#1951).
- `manifest::installed_in` gives the project and the name of an installed package. Names with a slash are looked up in `blade.lock`.
- `installed_as_tagged` in `install.rs`: what is in `pkg/` stands for a clone when tag, lock and files agree (#1966). Costs: `okkama-work/bin/blade-cost.py`.
- `blade/src/graph.rs`: `blade tree` and `blade why` (#1961, #1962), from the manifests in `pkg/` and the lock, after `check_installed`.
- `install::verify` is `blade sync --check` (#1957): `check_installed` and then every file against `blade.lock`, not against `.blade-installed`.
- `check_package` gives the compiler's own text of a syntax error (`commands::Report::syntax`), and `on_the_way` the chain to the package (#1958).
- Files of a package: `package_files` with `made_by_tools` for a directory (#1953); `install::outdated` compares a directory with the record (#1955).
- A `blade run` with nothing to build costs 1 ms more with 4 small packages (33 files), 15 ms with 24 packages (1009 files, 12 MB).

## The version of an unstable build (2027-01-02; #1971)

- `0.13-20270102-1`: made by `tools/build-version.sh` from `okkama-rs/Cargo.toml` (`0.13.0`; an odd minor with patch 0 is unstable) and the names already taken,
  given to the build as `OKKAMA_BUILD_VERSION`, checked and recorded by `okkama-build-info` (`VERSION`, `LINE`). Callers: the job `version` of `packages.yml`,
  `make install`, `make install-pgo`, `install.sh`, `tools/package.sh`. Without the variable: `0.13-DAY` with the day of the commit.
- A program of the toolchain says `okkama_build_info::VERSION`, never `CARGO_PKG_VERSION`. A text for every build of a line uses `LINE` (the stamp of `okkama agents init`).

## 0.12.9 is released (2027-01-02)

- v0.12.9: #1931, #1933, #1935, #1936, #1939, #1940, #1941. Released with seven tickets and not ten: #1940 and #1941 let a client stop a web server.
  The next patch milestone is v0.12.10.

## A server takes 1024 connections (2027-01-01; #1942)

- `HttpServerState.run` in `std/http/server.ok` accepts one connection over the limit; `place()` holds it until there is room, and `make_room()` closes the oldest
  HTTP/1.1 connection with `resting()`. `rested()` wakes `place()`, and costs a read of `crowded` for a request otherwise.
- `allow_more_files` in `sparrow-core/src/host/native_network.rs`, called where a TCP or Unix listener begins. Test: `signals.rs`.

## A test's port is held by any child before its exec (2027-01-02; #1938)

- `signals.rs`, `prefork.rs`: every process starts through `spawned`, under the lock `free_port` takes. `okkama build` in `drain_bytecode` did not: its child
  held another way's listener, which took the request instead of the server ("never said notes started" after 60 s). No defect of the server.

## The web server under load (2027-01-01; #1923)

- `bench/soak`: the server and the load (LLM-GUIDE, "Load test"). Found and fixed: #1939 (finished tasks kept), #1940 (a reset connection ended
  the server), #1941 (no free file ended it). Found later fixed: #1942 (64 connections by default, the others wait in silence), #1943
  (failures nobody takes pile up).
- develop df59594d3, 8 clients, 338,000 requests of 13 kinds in 40 s: no wrong answer, 132.6 MiB from the first window to the last, p50 0.51 and
  p99 6.5 ms. HTTP/2 was looked at only in memory (`bench/micro/std/http2-server-lifecycle.ok`): nothing stays.

## Streams and HTTP rules, checked (2027-01-01; #1925, #1926)

- Peak memory does not depend on the size of the input (20 and 100 MB, develop): CSV and lines 54–62 MiB, JSON items 63, a form with files sent
  51 (five files of 100 MB too), its parts saved 61–63. A kept CSV record holds its batch of some 64 KB (1190 kept of 1.19 million: 177 MiB); the texts
  of it do not. That is how `CsvReading` is fast, and its documentation says it.
- Files of a form are open one at a time. A file that changes size while it is sent is found by the sender, which counts the Content-Length.
- SQLite fails for a page of eight rows at once (#1715): those before the bad one in the page are not given. Said in `Query.rows()`.
- The rules of HTTP had tests except two, added to `http/client`: an answer that breaks off is not asked for again, and a request that an
  HTTP/2 server refused goes again, a POST too, when its body can.

## A client cannot stop the server (2027-01-01; #1940, #1941)

- #1940: `accepted` (`sparrow-core/src/host/native_network.rs`) takes connections until one is still there: `lost_in_the_queue` names the
  errors of `accept` that speak of a connection, `broke_off` those of its addresses and options. `Stream::tcp` reads both ends when the
  stream is made, and `tcp_endpoint` gives these: the system does not know them after a reset. `native_unix.rs` has the same loop.
- #1941: `HttpServerPeer.serve` (`std/http/server.ok`) waits 50 ms and lets the next peer try. `TcpListener.connection()` still throws.
- Tests: `a_connection_reset_at_once_*`, `a_server_out_of_files_*` in `okkama-cli/tests/signals.rs`.

## Lost failures (2027-01-02; #1943)

- `sparrow-core/src/lost.rs`. `spawned` is no root for a failed task (`Lost::may_hold`); when a collection has marked all else, `Search::look` takes the
  failed ones left. `Runtime::lose` lets go of them, `turns` writes one at a time (`next_lost`). `sparrow_core::draw_stacks` gives a process the
  stacks with source lines; `okkama run` sets it, `OKKAMA_TRACE=off` does not. Tests: `okkama-cli/tests/lost_failures.rs`.

## Finished tasks leave the root (2027-01-01; #1939)

- `Runtime::prune_root` (`sparrow-core/src/discarding.rs`) runs on every collection beside `prune_spawned`, and before the root closes. It
  takes out of the root region every Future that ended with nothing to close or report (`ended_with_nothing_to_close`). The owner stays
  the root, so a Future somebody still holds is awaited as before. Tests: `a_finished_task_*` in `okkama-cli/tests/cli.rs`.
- Still kept until the program ends: a result with a `destroy`, a failure nobody took, what a task borrowed (Bible 20.9).
- Found by the load test of #1923 (develop, `bench/soak`).

## own modules with std's paths, unused code of the main file, `Maybe` of extensions (2027-01-01; #1933, #1935, #1936)

- #1935: `SourceModule::replaces_std`, set by `lowering/modules.rs` from `ModuleLoader::resolve_std` and `identity`, and
  `ModuleInfo::is_std(name)`. Every rule that knows an object of std by its name asks `is_std`. Test: `okkama-cli/tests/imports.rs`.
- #1933: `lower_analyzed` takes an `Extent`. `Program` lowers what `main` reaches, makes the module of it, then lowers the rest of the root
  for its errors only. `Whole` is for test builds, `lower_program` and the REPL (`commands::lower_whole`). Test: `okkama-cli/tests/unused.rs`.
- #1936: `collection_slots` (`sparrow-core/src/host/native_ext/values.rs`) looks for the `Maybe` of the declared result first. The bug is
  older; the new order of types only showed it.

## #1859 — the debugger: the plan and the expected stops (2027-01-01)

- `docs/debugger/`: research, architecture, semantics, roadmap, tests. Start with the accepted plan in `roadmap.md`. P0 is done (#1872): the gate and its numbers stand there, and `okkama-docs/benchmarks/debugger-gate-2027-01-02.json` has them raw.
- #1862: `okkama-cli/tests/debugger/`, a program with named lines and a `.steps` file for each case: what a user does, where the program stops, the stack
  and the variables. The format stands in `tests/debugger.rs`, which keeps the files sound and runs the programs with and without passes. The
  speed before any change is in `okkama-docs/benchmarks/debugger-baseline-2027-01-01.json`.

- #1863, the build for a debugger: `commands::lower_debug` → `lowering::lower_linked_debug` (`Goal::debugger`). `BodyLowerer::point` emits
  `InstKind::Point` where a statement of the source begins (`thir::Body::statements`, filled by the checker); codegen makes it an instruction of its
  own that writes a spare register, so SPB has nothing new. `Function::points()` gives the instruction, the statement and how many bodies of
  collection actions it is inside. No passes, a register for each value. Tests: `okkama-cli/tests/debugger_points.rs` with
  `tests/debugger/points.ok`, and the configuration `sparrow-debugger` of `t/` (`OKKAMA_IR_PASSES=debugger` on the interpreter), in the gate.
- #1864, the variables: `Module::variables(func, pc)` gives the names an instruction sees, in the order of their declarations, with the register and
  type of each. `BodyLowerer::see` (`lowering/body/visible.rs`) writes a `Binding` into `module.debug.bindings` for each new name or value, and the
  builder puts `InstKind::Scope` before the next instruction of each block. A call of `see` belongs after every change of `vars`, `scopes` or
  `self_value`. Tests: `tests/debugger/variables.ok` names what each line sees, and each stop of the `.steps` files finds its variables.
- #1865, the session: `sparrow_core::debug::session(stops, paused)` gives a `Session` for the debugger's thread and a `Hold` for `run_held`. The run
  stops only at places (`Function::points`) and where a step comes back to (#1866). `Session::ask` runs a function on the VM
  thread while the run is stopped, and `Stopped` is what it sees. `interp::run<HELD>` is compiled twice; the held
  one publishes `pc` at each instruction, because a `destroy` runs inside an instruction that no call published. Not in the WASM build.
  Tests: `okkama-cli/tests/debugger_session.rs`.
- #1867, a program that waits: when no task is ready, `schedule_until` (`tasks.rs`) asks the hold after each `wait_external` (`Runtime::idles`, `Hold::idles`);
  a held run wakes every `INTERRUPT_LOOK` for it, as an interruptible one does. The stop is in `main`, which then waits (#1876).
- #1869, errors: `Session::errors(raised, uncaught)`. `interp::unwind` asks the hold at each activation an error reaches (`Hold::meets`, then `raised`), before
  any handler; `run_held` and `run_tests_held` call `Hold::ends` once the run is over, with the `Uncaught` the report is made of. `Stop::error` has the
  type and the text. The adapter offers the two as filters and answers `exceptionInfo`.
- #1866, breakpoints and steps: `commands::debugger::Debugged` (compiler) works out for each shown function its `okkama_sparrow::stops::Stops`, resolves
  a breakpoint on a line (`At`, or `Nowhere` with the reason), and names the actions and lines of a stack. `Session::breakpoints` replaces the whole
  set while the program runs; `Session::go(number, Way::{On, Into, Over, Out})`. The step itself lives in `Hold` (`looks`, `left`, `parks`, `arrive`), so the VM
  thread asks nobody on the way. `run_tests_held` is `run -t` under a debugger. Tests: `okkama-cli/tests/debugger.rs` runs the `.steps` files,
  `debugger_session.rs` has steps on one line, destructors, failures, tasks.
- #1868, values: `Debugged::variables(function, pc)` names what an action sees and its registers; `Stopped::value` and `Stopped::parts` (a question of
  `Session::ask`) read a value by a `Path`, a register of a frame and then places of parts, so nothing of the heap leaves the VM thread. The text is that of
  `debug.Dump`, `dump::Values`, cut at a limit; parts come in pages. Tests: the values of the `.steps` files, and `a_stop_shows_values_and_their_parts`.
- #1870, the adapter: `okkama debug --dap` (`okkama-cli/src/debug.rs`) speaks the Debug Adapter Protocol. `debug/streams.rs` moves the client's streams
  to descriptors of their own and gives the program pipes, `debug/wire.rs` frames the messages, `debug/launch.rs` builds the program (a file, the tests of
  one, a Blade project through `blade::project::ready`), `debug/values.rs` answers for the stack and the variables. One queue (`Event`) brings requests,
  output, stops and the end; `Hold::on_stop` empties the pipes before it reports a stop, so output never comes after the stop it precedes. The launch's
  variables go to the program through `host::set_environment`. `okkama help debug` lists the launch arguments; the main help and the CHANGELOG are silent
  until P0 is done. Tests: `okkama-cli/tests/debug_adapter.rs`, the real binary with a client; by hand `okkama-work/bin/dap.py`.
- #1871, VS Code: the extension (`vscode-okkama`, 0.16.0) contributes the debugger `okkama`. `debug.js` chooses what F5 runs for a file (its program, its
  tests, its Blade project) and has no VS Code in it; `extension.js` starts `okkama debug --dap` with the executable, std and import directories of the language
  server. Tests: `t/debug.cjs`; `tools/vscode/debug-smoke.py` installs a VSIX into a profile of its own and presses F5 in a real VS Code: by hand with the
  current one, in `packages.yml` (job `debugger`) with the package of the run and VS Code 1.91.1 on Linux.
- #1874 and #1873, breakpoints that wait and expressions: `debug/breakpoints.rs` (CLI) has the breakpoints of a client, `Watch`, which the VM thread
  asks at each of them (`Hold::on_breakpoint`): condition, then count, then message or stop. One that lets the program go on costs no message to the
  other thread. `debug/terms.rs` reads an expression with the language's parser (`syntax::parse_expression`) and finds its names at one place:
  variables, constants (`Debugged::constant`, from the sources) and cases; the result is a `sparrow_core::debug::Term`, which
  `sparrow-core/src/debug/eval.rs` works out over the words of the stopped run with the operators of `okkama_runtime_core::ops`. Each variable
  sent to the client has the expression that gives it again. Tests: `debug_adapter.rs`, from `a_breakpoint_waits_for_what_it_is_told` on.
- #1875, the terminal: `okkama debug FILE` (`debug/terminal.rs`) starts `okkama debug --dap` as a process and is its client. One queue (`Heard`) brings
  messages and interrupts; a thread waits for SIGINT, which all threads block. Lines come from `repl::Input`, the same editor as the REPL's.
  Tests: `okkama-cli/tests/debug_terminal.rs` with commands from a pipe, `tests/terminal/interrupt.py` in a pseudo-terminal.
- #1876, tasks: `sparrow-core/src/debug/tasks.rs` reads them from the runtime while it is stopped. A task is the program's entry, number 1, or a Future that
  `spawn` made, numbered as made (`Hold::spawned`, called by `tasks::spawn`). Its stack is its actions in progress, cut at the one it began with, then the async
  bodies that wait for them, with the registers of their heap frames. `Flow` is what a step follows: when the scheduler resumed the action that ends, the step goes on
  in `heir`, who awaits it. `Session::go_in` steps in a chosen task. In the adapter a task is a thread. Tests: `a_task_is_a_thread`, `a_task_is_looked_at`.
- #1877, attach: `debug/endpoint.rs` has both ends. `Endpoint::open` listens at `PID.sock` in `$XDG_RUNTIME_DIR/okkama-debug` or `$TMPDIR/okkama-debug-UID`; `sparrow_core::peer`
  asks for the other side's user. The program says one line of JSON, which `--list` reads, then speaks DAP itself: `Running::listen` is its loop, `part` what
  happens when a client leaves. The `okkama debug --dap` an editor starts only passes messages on (`Adapter::relay`), so an editor and the terminal attach the same way.
  `Running::compare` tells a client of a file that is newer than the program. Tests: `okkama-cli/tests/debug_attach.rs`; the client they share is `tests/editor/mod.rs`.
- #1878, compiled std: `debug/closed.rs` finds the functions that lead to no shown one, `Runtime::tier_unseen` lets the tier compile those (`Interp::tier_only` refuses the
  others), by `SPARROW_CORE_TIER` as in any run. `Interp::forgets` keeps every register of a waiting activation under a debugger. Tests: `what_a_debugger_cannot_see_is_compiled`,
  `debug::closed::tests`; the Wave runs the debugger's tests with `2,2` too, since `cargo test` itself has the tier off.
- #1879, looking back: `sparrow-core/src/debug/history.rs`. `Hold::arrive` hands each statement to `History::passes`, which keeps the registers of its action;
  the actions below are kept once per call. `Runtime` marks them as roots (`Interp::remembered`). `ObjInit` and `set_owner` tell it of the two things of an object
  that change. `Hold::waits` is the loop of a stop: `goes_back` and `goes_on` move through the history, `looks_at` answers questions there with a `Stopped` that has
  `past`. In the adapter: `stepBack`, `reverseContinue`, launch argument `history`; in the terminal `back`, `rewind`, `--history`. Why and what it costs:
  `docs/debugger/history.md`. Tests: `tests/debugger_history.rs` compares each statement of several programs, seen later, with what was seen at it. Under
  `SPARROW_CORE_GC_STRESS=1` `a_stop_waits_for_the_output` takes minutes: each collection walks the history.
- Measured for #1865 (release, macOS arm64): `okkama` 25,609,120 → 25,661,152 bytes (+0.2%), the machine code of the ordinary loop is the same but
  for one `nop` after its end.

## #1934 — a program does not load what only tests import (2027-01-01)

- `Parser::leave_to_tests` (`syntax/parser/mod.rs`): a production parse keeps the token ranges of the test bodies it skips and marks an import
  `tests_only` when its names stand there and nowhere else. `modules.rs` `imports_of` leaves it out. A folder's `uses` lose the names of tests.
- Of 2094 imports of std 112 are such. `json` loads 17 modules instead of 30, `web/app` 200 instead of 207. A module whose hidden objects serve its
  tests (`net/tcp`) keeps its imports. The start time of these programs did not change measurably. Tests: `okkama-cli/tests/imports.rs`.

## #1909, #1919 — a named quotient is a whole division (2027-01-01)

- `okkama-compiler/src/ir/quotients.rs`, in the pass `fold` after inlining and the scalar pass: a `rat.new` read by nothing but `cvt` to int becomes
  `int.div` in its place. Test: `whole_division_makes_no_rational`, `t/op/whole-quotient.ok`.

## #1852, #1899, #1900, #1902 — a map grows in place from any start (2027-01-01)

- `mbuilder.from` (`ops.rs` `MapBuilderFrom`): a builder with the entries of a given map, shared where it is large. `linear_accumulator` in
  `lowering/body/collections.rs` takes it for a `reduce` whose start is not `[:]`, when the values hold no resource.
- Tests: `t/op/map-accumulator-kept.ok` (versions against a list of writes), `mnemonics/map-from.spa`. `toml` lost its way around it.
- A `Cell` that is read and replaced in a loop still makes a version at every step: nothing says that no one else holds the last one.

## #1932, #1908, #1918 — sorting reads `order`, not names (2027-01-01)

- `okkama-compiler/src/lowering/sort_keys.rs` finds the fields an `order` compares; `ir::Object::order` and `okkama_sparrow::ObjectDecl::order`
  (SPB 25) carry them; `key_parts` in `sparrow-core/src/intrinsics.rs` follows them. `okkama ir` shows `order by FIELD [descending]`.
- Tests: `okkama-cli/tests/sort_keys.rs`, `t/op/sort-keys.ok`, `keys_follow_the_fields_objects_are_ordered_by`.
- Still known by name: the runtime's own objects (`OBJECTS` in `lowering/intrinsics.rs`, `group_decl`, `channel_decl`), of std's modules only (#1935).

## #1930 — a duration is a number times a unit (2027-01-01)

- `std/time.ok`: constants `Nanosecond`, `Microsecond`, `Millisecond`, `Second`, `Minute`, `Hour`, `Day`; `Duration` holds `nanoseconds is int` and not seconds as a rat. The whole
  repository is moved over.

## #1931 — XML prefixes that stand in values (2027-01-01)

- `XmlValuePrefixes` of `std/xml.ok` finds them among those in scope; `XmlReader.made` skips it where the document declares no prefix (`XmlScope.plain`).
  `XmlWriter.gather` and `meaning` declare them with those of the names.
- 0.12.9 has the same rule in `std/xml/internal/prefixes.ok`.

## #1892 — one name for one thing in std (2027-01-01)

- Names only, no mechanism: `boolean`, `items`/`names`, `zoned`/`local`, `maximum_*`/`limit`, `TomlField`/`PlistField`, `malformed`/`wrong_value`/`wrong_kind`, `…_size` of the
  limits. The table is in `docs/std-revision-log.md`, the rule in `docs/std-principles.md` section 3. The second pass is done.

## #1887 — mail heads beyond ASCII (2027-01-01)

- `message/header`: `MessageHeader.received` has the bytes of a value beyond ASCII; `MessageHeadLines` reads the head as Latin-1, one character for a byte, and
  each such value by `ReceivedText`.

## #1891 — a client sends forms with files (2027-01-01)

- `http/form`: `MultipartBody`, `FileBody` and the constructors of `FormPart` for a part to send. `JoinedBody` sends several bodies as one, `FileReading` a file.
  582 natives, next id 904 (`runtime/fs_root` `file_entry`).

## #1890 — a request without needless tasks (2027-01-01)

- `http/internal/client_pool`: `PoolOperation.immediate()` is the way with a free kept connection, `acquisition()` the one that waits. No `FutureGroup` for a request.

## #1889 — passwords beside the other tasks (2027-01-01)

- `crypto/password` awaits `runtime/password` (`native_crypto.rs`, `password_operation`): Argon2 on the blocking pool behind as many slots as processors.
  `host/blocking.rs` is the one way to run work that holds a thread; the DNS lookups use it too. 581 natives, next id 903.

## #1888 — TLS settings shared by a policy (2027-01-01)

- `runtime/tls_settings` (`host/native_tls.rs`, `Settings`) holds the rustls configuration of a policy; `net/tls` makes it with `once let` in `settings()`. Records
  go from and to the engine without buffers between (`Incoming`, `Wire`). 579 natives, next id 901.

## #1676 — `blade test` for the whole project (2027-01-01)

- `blade/src/suite.rs`: files of the project → modules (`units`) → one `okkama run -t` each (`run`), the total read from its lines. `project::test` generates,
  checks dependencies and builds native packages first. Tests: `blade/tests/suite.rs`.
- The sentences about `blade test` in `docs/agents` (workflow 6-7, layout 7, design 9) and in `AGENTS.md` say so.

## #1886 — older charsets (2027-01-01)

- The second pass of the std revision has begun: its table is at the end of `docs/std-revision-protocol.md`.
- `Charset` knows 29 more charsets of one byte. Tables: `okkama-runtime-core/src/charsets.rs`, generated by `okkama-rs/tools/encoding/charsets.py`; four
  natives `table_*` in `runtime/single_byte`: 575 natives, next id 895.

## #1880 — std `xml` (2027-01-01)

- `xml` (`std/xml.ok`) instead of `xml/parse`, `xml/node`, `xml/name`, `xml/write`, `xml/internal/events`. One error, `XmlError`. No native of its own.
- With it every module of `std/` has been through the revision; what each left for later is at the end of its entry in `docs/std-revision-log.md`.

## #1858 — std `web` (2027-01-01)

- `web` (`std/web.ok`) instead of `web/request`, `web/reply`, `web/exception`, `web/routing`, `web/internal/reply`; `web/app`, `web/around`, `web/session`,
  `web/testing` stay. Errors: `Exception`, `WebError`, `InvalidArgument`.
- `runtime/http` with `field_fault` (`okkama-runtime-core/src/native/http.rs`, served by `host/native_text.rs`) checks a header; `string_map_snapshot` is
  gone: 571 natives. `xml` is the last module of the revision.

## #1857 — std `uuid` (2027-01-01)

- `uuid` (`Uuid`, `RandomUuids`, `OrderedUuids`, `UuidNamespace`, `UuidHash`, `UuidVariant`, `UuidError`) instead of `uuid/value` and `uuid/generation`.
- `runtime/uuid` v2 (`okkama-runtime-core/src/native/uuid.rs`, served by `host/native_text.rs`): 571 natives. `native/value.rs` and `Provider::Value` are
  gone. `web` is next in the revision.

## #1854 — std `url` (2027-01-01)

- `url` (`Url`, `UrlHost`, `UrlQuery`, `QueryParameter`, `PercentEncoded`, `PercentDecoded`, `PercentNormalized`, `UrlError`) instead of `url/value`,
  `url/query`, `url/form`, `url/percent`; `http/internal/url_origin` is `Url.origin()`. `Request(url:)` and the shortcuts of `HttpClient` take a `Url` too.
- `runtime/percent` (`okkama-runtime-core/src/native/percent.rs`, served by `host/native_text.rs`): 567 natives. A host name in ASCII capitals needs no IDNA
  tables.

## #1853 — std `unicode` (2027-01-01)

- `unicode` (`UnicodeCharacter`, `UnicodeCategory`, `Normalized`) instead of `unicode/character` and `unicode/normalization`. Its natives answer from
  `host/native_text.rs` by `okkama-runtime-core/src/native/unicode.rs`; `Provider::Unicode` is gone. 562 natives. `url` is next in the revision.

## #1851 — std `toml` (2027-01-01)

- `toml` (`Toml`, `TomlField`, `ParsedToml`, `TomlError`) and `toml/internal/tree` instead of `toml/parse` and `toml/value`; reads TOML 1.1 and writes it.
  `config/document` walks it by kind. `unicode` is next in the revision.

## #1850 — std `time` (2027-01-01)

- `time` (`std/time.ok`) and `time/zone` instead of nine modules; `TimeError`. Text goes through `runtime/calendar`
  (`okkama-runtime-core/src/native/calendar.rs`, provider `host/native_calendar.rs`): patterns, RFC 3339, durations. Zones are asked by seconds and give all
  moments of a local time (`timezone_instants`). 563 natives.
- The intrinsics of `Within` and `Before` call `limit.seconds()`; the compiler no longer reads a view field for an intrinsic helper. `toml` is next in the revision.

## #1849, #1848 — std `text` (2027-01-01)

- `text` (`Indented`, `Dedented`, `Wrapped`, `Shortened`) instead of `text/layout`. Its four natives are in `host/native_text.rs` and work on
  `okkama-runtime-core/src/native/layout.rs`; `native/misc.rs` is gone. 561 natives. `time` is next in the revision.

## #1847 — std `testing` (2027-01-01)

- `testing` (checks, `RecordedCalls`, `Stub`), `testing/context` (`TestContext`, `TestingError`; light, imported by the rest), `testing/property` (`Any…`
  generators, `Claim`), `testing/report` (`TestReport` reads `--report json` of the runner). The tests of `async/timeout` with a manual clock moved to
  `async/internal/deadlines`.
- Natives `runtime/snapshot` and `test_state_*` are gone: 560 natives. `text` is next in the revision.

## #1846, #1845 — std `terminal` (2027-01-01)

- `Terminal` (`std/terminal.ok`) instead of eight modules; `terminal/style` and `terminal/width` stay. It opens the native session when it first has to
  (`TerminalSession`). Natives: `terminal_open`, `terminal_facts`, `display_columns`, `display_start`, `display_pieces`.
- `cli` wraps with `WrappedDisplay`; `TerminalLogs` needs no session. `testing` is next in the revision.

## #1844 — std `template2` (2027-01-01)

- The generator is rewritten: `PieceReading`, `HeadReading`, `PageWriting`, `ModuleText` (indent and source map), `TemplateRegistry`. The code scanner is
  `FilterCode` in `template/internal/syntax`, shared with `template`. The generated text is the same as before.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1843 — std `template` (2027-01-01)

- `TemplateError` with a source, a line and a column; `TextFilter`. A source is read by one regex (`TemplateReading`), `template/internal/syntax`
  speaks in offsets. `template_output_size` moved from runtime-core to `sparrow-core/src/natives.rs`.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1842, #1841 — std `strings` (2027-01-01)

- One module, `StringsError`. `runtime/number_text` is served whole by `sparrow-core/src/natives.rs`; `float_parse` reads whole numbers and
  exponents. The fix of `Number.float` for 309 digits still has to go to main (#1841, v0.12.8).
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1840, #1839 — std `statistics` (2027-01-01)

- `Sample`, `Population`, `Pairs`, `Modes` take arrays. The natives moved from runtime-core to `sparrow-core/src/host/native_statistics.rs`;
  the mean is exactly rounded there. 570 natives. The fix of the mean still has to go to main (#1839, v0.12.8).
- `size` needed nothing. The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1838 — std `representation` (2027-01-01)

- One module, `RepresentationError`; `RepresentationJson` checks and writes with one receiver (`JsonWriter`), `CheckedRepresentation` wraps
  each child (`CheckedLevel`). Names are compared by the native `json_repeated_name`.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1837 — std `regex` (2027-01-01)

- One module, `std/regex.ok`: `Regex`, `RegexMatch`, `RegexMaybeReader`, `RegexMatches`, `EscapedRegex`, `RegexError`. The checker of regexes
  (`analysis/check/regex.rs`, const `REGEX`), its habits and `okkama regex` know it under this name.
- Natives `regex_state_all/6`, `_parts/3`, `_replaced/5`, `_template/2` in `sparrow-core/src/host/native_regex.rs`; a regex handle is `Rc<State>`.
  571 natives.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1836 — std `random` (2027-01-01)

- One module. The source is the last argument with the default `SecureRandom()`; `Shuffles` and `Samples` are Fisher and Yates in place.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1834 — std `plist` (2027-01-01)

- One module: `Plist`, `PlistField`, `PlistUid`, `ParsedPlist`, `PlistError`; the tree is in `std/plist/internal/tree.ok`. `xml/internal/events`
  serves only `xml` now.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1833 — std `parallel` (2027-01-01)

- `ParallelMap(items, action, workers:).results()`, an array; a free worker takes the next item. A pool worker decodes and checks the program
  once (`serve_pool` in `sparrow-core/src/lib.rs`, `Runtime::checked`).
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1831 — std `os`, part 3: helpers (2027-01-01)

- `os/port`: `PortError`, `PortReply(json, bytes)`; a helper whose request was cut short is stopped. `ByteInput.ensure` of `io` joins pieces once.
- `os` is done. The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1830 — std `os`, part 2: environment, accounts, platform, storage (2027-01-01)

- `Environment` has `in`, `+`, `-`, `paths` and `program`; `SearchPath`, `Host` and `StorageUsage` are gone. One `EnvironmentError`, one
  `AccountError`.
- Natives: `environment_program/2` shares `program_file` of `sparrow-core/src/host/process_host.rs` with the start of a command. 578 natives.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1829 — std `os`, part 1: commands, processes, signals (2027-01-01)

- `os/command` (`Command`, `Pipeline`, `CompletedCommand`, `FixedCommand`, role `Commanding`), `os/process` (`Process`, `Exit`, `ProcessError`),
  `os/signal` (one `Signal`, `SignalNumber`). `os/run`, `os/command_capture`, `os/pipeline_capture` are gone. `Port` takes a `Command`.
- Natives: `runtime/process` has one start and one capture, asynchronous pipes only (`sparrow-core/src/host/native_process.rs`,
  `process_host.rs`). 580 natives.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1828 — std `numbers` becomes `math/integer` (2027-01-01)

- `Integer(n)`: `bits`, `gcd`, `lcm`, `power(exponent, bits:)`. `BigInt`, `BigRational`, `ShortestFloat` and the directory `numbers` are gone;
  `Decimal` takes a float.
- Natives: `runtime/integer` instead of `runtime/bigint`; `runtime/format` and the `sprintf` of `okkama-runtime-core/src/native/math.rs` are gone,
  so the only opaque natives are those of `runtime/debug`. 595 natives.
- `operators` needs no change; `os` is next in the revision.

## #1827 — std `net`, part 3: connections (2027-01-01)

- `net/tcp`, `net/tls`, `net/unix`: a connection is one object that reads, writes and closes; `net/udp` holds multicast. `net/stream`,
  `net/tcp_racing`, `net/multicast` are gone. `NetworkError` (`net/failure`) and `TlsError` are enums; codes of the runtime become them in
  `net/internal/failure`.
- `HttpServer.local()` and `HttpRequestContext.local()/remote()` instead of `ConnectionEndpoints`; `HttpUnpublished` in
  `http/internal/acquisition` holds any connection.
- Natives: `socket/3`, `stream_half_closed/2`, `unix_pair_release/1`, `unix_pair_close/1` are retired; `packet_*` borrow the socket. 596 natives.
- `net` is done. The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1826 — std `net`, part 2: name resolution (2027-01-01)

- `net/dns`: `Resolving` answers with `@IpEndpoint`; `FixedResolution(["api.test": ["127.0.0.1"]])`; `DnsError` is the one error.

## #1825 — std `net`, part 1: addresses (2027-01-01)

- `net/ip`, `net/endpoint`, `net/interface`, `net/public_suffix` are rewritten; `InvalidAddress` of `net/ip` is their one error.
- Natives: `runtime/net` works with plain address bytes (`ip_parse/1`, `ip_format/1`, `ip_endpoint/2`) and is no longer in `EFFECTFUL` of
  `analysis/once.rs`; `runtime/network.network_interfaces/0` is in sparrow-core `host/native_interfaces.rs`; `hostname_ascii` takes a
  plain name without the tables (`plain_hostname` in `host/native_idna.rs`).
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1821 — std `mail`, part 5: IMAP (2027-01-01)

- `mail/imap` is the whole client; `mail/imap_search` and `mail/imap_uid` say what to look for and which message. The protocol's words are
  in `mail/internal/imap`. Eleven modules and `mail/internal/gathering` are gone. `mail` is done; `net` is next in the revision.
- `MailLink` limits the silence of a server, not a step.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1820 — std `mail`, part 4: POP3 (2027-01-01)

- `mail/pop3` is the whole client over `mail/internal/link`; `mail/pop3_session`, `mail/pop3_reply` and `mail/pop3_reading` are gone.
- `mail/internal/testing` (`MailTestServer`) answers by a script in the tests of SMTP, POP3 and IMAP.
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1819 — std `mail`, part 3: mailboxes on disk (2027-01-01)

- `mail/flags` is for all of `mail`, IMAP too; `Maildir` (`mail/mailbox`) and `Mbox` (`mail/mbox`) do `MailKeeping` and give `KeptMail`.
  `mail/mbox_store` is gone. The same leniency to foreign mailboxes in 0.12: #1818 (v0.12.7).
- The API, numbers and decisions are in `docs/std-revision-log.md`.

## #1816 — std `mail`, part 2: SMTP (2026-12-31)

- `mail/smtp` is the whole client (session, one-call sending, capabilities, `SmtpError`); `mail/login` is for IMAP and POP3 too;
  `mail/internal/link` connects, goes on in TLS and reads lines within a time: parts 4 and 5 use it.
- `mail/smtp_session` and `mail/smtp_reading` are gone. The same leniency to replies in 0.12: #1817 (v0.12.7).
- Next: Maildir and mbox, POP3, IMAP.

## #1815 — std `mail`, part 1: messages (2026-12-31)

- `mail/message` is built on `mime/part`; new `mail/address`, `mail/date`, `mail/error`. The API, numbers and decisions are in
  docs/std-revision-log.md.
- `mail/internal/gathering` goes away with the parts that follow.

## #1813, #1814 — tools know the 0.13 language (2026-12-31)

- REPL: `repl.rs` `complete` asks the lexer (`LexOutput::unfinished`, bracket tokens, the last token). It has no scanner
  of its own. Test: `backtick_strings_and_regexes_do_not_open_brackets`.
- `okkama man`: `doc/mod.rs` `automatic_constructor`, not for `registry::runtime_constructed`. `coverage` skips it: the
  object's comment documents it.
- Completion after `::`: `ide/complete.rs` `selected`, from the member lists `views:TYPE` (`ide/index.rs` `views_of`).
  Main needs the same fix (#1814, v0.12.7).
- Lint `unused-let` for a selected field; the constant message (`check/consts.rs` `substitutes`).

## #1812 — expression layout (2026-12-31)

Started `feature/1812` from `release/013-layout` at main 465d9f5b1.
The CLI and LSP agree on the checked fixture in tools/vscode/fixtures.
All 72 formatter tests passed on the develop integration. A second format of std is clean, including
constructors with a collection argument followed by another call.

## #1811 — interpolated strings (2026-12-31)

`feature/1811` started on `release/013-interpolation` from main 465d9f5b1.
The report, exact decimals, boundaries and failure order in `t/lang/interpolation.ok`
passed on both Sparrow paths. Analysis tests pin the offending byte ranges.
The develop merge uses SPB 24. All 12 TAP cases passed in JIT and interpreter, including a keyed call with a named argument and a view.

## View declarations (#1807, 2026-12-29)

The parser, source tools, library and examples use `shows` for both declarations.
No identifier collisions in the checked-in Okkama sources on the release or develop line.

## [0.13 language work](language-013.md) (2026-12-29)

All seven changes passed the release and integration checks. The release branch started at main
465d9f5b1. The develop integration includes the newer std and keyed actions. See the linked record
for checks, performance measurements and the known locale test on the older branch.

## #1789 — `okkama agents`: design v0.7, layout v0.5, evaluate v0.3.0 (2026-12-27)

`docs/agents/{design,layout,evaluate}.md` have the SHA-256 the ticket gives; no code of the command changed. Tests in
`okkama-cli/tests/agents.rs`: what the short views say, and the contrasts compiled and run. Experiments with models
are the owner's.

## 0.12.8: fix release (2027-01-01; #1832, #1839, #1841, #1845, #1848, #1855, #1856, #1882, #1883)

Branch `release/0128` from main; the defects were found by the std revision in develop.

- std: `os/port.ok` (#1832), `strings/parse.ok` (#1841), `terminal/session.ok` (#1845), `url/value.ok` (#1855), `web/around.ok` (#1882),
  `xml/parse.ok` and `xml/internal/events.ok` (#1883). In develop these modules are rewritten (#1831, #1840, #1844, #1854, #1858, #1880)
  and have the fixes: a merge keeps develop's files.
- #1839: `okkama-runtime-core/src/native/math.rs` `mean`; #1848: `native/misc.rs` `words`. Develop has them in
  `host/native_statistics.rs` and `native/layout.rs`.
- #1856: `analysis/check/variants.rs` `unimported_enum`; test `a_pattern_of_an_enum_that_is_not_imported_says_so`. Only here: a merge
  takes it.

## 0.12.7: fix release (2027-01-01; #1774, #1779, #1782, #1786–#1788, #1814, #1817, #1818, #1822, #1823)

Branch `release/0127` from main; the defects were found by the std revision in develop.

- std: `http/http1_{framing,writing}.ok` (#1774), `locale/currency.ok` (#1782), `logging/{rotation,queue,redact}.ok`
  (#1786–#1788), `mail/{smtp,smtp_reply}.ok` (#1817), `mail/{mailbox,mbox}.ok` (#1818), `mail/imap_response.ok` (#1822). In develop
  these modules are rewritten (#1771, #1781, #1785, #1815–#1821) and have the fixes: a merge keeps develop's files.
- #1779 and #1814 come from develop (a11da1b83, e06f67f4d); a merge keeps develop's Rust and takes the test of caps out.
- #1823: `analysis/check/variants.rs` `foreign_variant_pattern`, called by `match_body`; test
  `a_variant_pattern_on_a_value_of_another_type_names_the_type`. Only here: a merge takes it.

## 0.12.6: fix release (2026-12-27; #1753, #1758, #1760, #1762, #1763, #1765, #1766, #1769, #1770, #1772)

Branch `release/0126` from main; the defects were found by the std revision in develop.

- #1753: `lowering/body/calls.rs` `waiting`, `wait`, `wait_over`; test `t/lang/computed-operands.ok`.
- #1758, #1760, #1762, #1763, #1765, #1766, #1769, #1770: `std/http/{form,static,websocket_server,sse,robots,redirect,xmlrpc}.ok`.
  In develop these modules are rewritten (#1757–#1768) and have the fixes: a merge keeps develop's files.
- #1772: `std/http/http1_body.ok` and `http1_body_writing.ok`. Develop has the same two files: a merge takes the fix.

## 0.12.5: fix release (2026-12-27; #1738, #1740, #1743, #1744, #1746, #1748–#1752)

Branch `release/0125` from main; the defects were found by the std revision of `http`, and `std/http` of develop is another
module: a merge keeps develop's files. #1752 is in the compiler: a `defer` and a returned value with `destroy`.

## 0.12.4: fix release (2026-12-26; #1710, #1713, #1716, #1718, #1722–#1724, #1726–#1729)

Branch `release/0124` from main; the defects were found by the std revision in develop.

- #1713: `okkama-native/src/roots.rs` asks the Security framework; `okkama-runtime-core/src/native/x509.rs` `platform_roots`
  keeps the answer for the process, `SSL_CERT_FILE` and `SSL_CERT_DIR` go first (`roots_named`).
- #1718: `lowering/body/collections.rs` `array_part_into`: a range in an `@any` literal is a loop that boxes each number; a
  literal with one goes through `guarded_array`. Test: `t/op/any-range.ok`.
- #1726: `sparrow-core/src/lib.rs` `test_program`: a runtime without its host has panicked, and its error is the failure.
  Test: `test_panic_tests` (`natives::PANIC_IN_HOST`).
- #1722, #1723, #1724, #1727, #1728, #1729: `std/fs/*.ok` and `sparrow-core/src/host/{native_directory,native_file_state,
  native_glob,file_lock}.rs`. In develop `std/fs` is another module (#1725) that has all six: a merge keeps develop's files.

## #1710 — `reduce` from a named empty map (2026-12-25, for 0.12.4)

Branch `fix/named-empty-map` from main. `lowering/body/mod.rs` `empty_maps`: the locals bound to `[:]`, captured ones too
(`ClosureTask::empty_maps`); `lowering/body/collections.rs` `is_empty_map` decides for the builder. Test:
`reduce_accumulators_grow_in_place_when_nothing_else_sees_them`.

## 0.12.3: fix release (2026-12-25; #1664–#1667, #1677, #1681, #1684, #1687, #1692, #1694, #1697, #1700, #1704)

Branch `release/0123` from main: the seven fix branches of milestone v0.12.3 and, cherry-picked from develop, #1664–#1667.

- #1684: `Http2FrameReading.frame()` and ten more std actions started one future in a `FutureGroup` only to await it. The
  group made it a task of its own, so a failure that settled in the turn its awaiter was cancelled was undelivered and
  became the run's. They `await` it now; a cancelled `await` cancels and drains what it waits for (#147). Test
  `a_reader_cancelled_as_its_input_ends_leaves_no_failure` in `okkama-cli/tests/cli.rs`.
- #1687: `Json.maybe` finds the pointer of its message when asked.
- #1697: `reduce` takes the in-place path for a map literal only when its keys cannot repeat one another.
- #1700, #1704: a view of `collections/views` takes every position of its source once and none past its end.

## Hotfix for 0.12.3: arguments that are not UTF-8 (2026-12-25; #1692)

`okkama`, `sparrow` and `blade` read their arguments with `std::env::args()`, which panics on a byte that is not
UTF-8. New `okkama-build-info/src/arguments.rs`: `text()` for the tool's own options and file names (lossy),
`bytes_as_given` / `as_given` for the program's arguments, which are always the last ones of the command line. Tests in
`okkama-cli/tests/cli.rs`, `sparrow-cli/tests/cli.rs`, `blade/tests/apps.rs`.

## #1736 — `okkama agents`: long guides in steps, read-only reviews, the accessor question, evaluate 0.2.1 (2026-12-26)

Done, by the owner's comment in the ticket. `okkama-cli/src/agents/reading.rs` derives an index, numbered selectors
(`3`, `3.5`, `3-3.5`) and a route of steps of at most 24 KiB from each guide's headings; std goes by groups. Tests: the steps
joined are the source byte for byte, every size in the index is what its command prints, and a reader whose tool shows
30 000 bytes gets from `okkama --help` to every guide. The number of KB and the first step at the start of each long guide
are text in `docs/agents/*.md`: after an edit that changes them `a_reader_with_a_clipping_tool_reaches_every_guide` names
the right ones. The rerun with four agents is the owner's.

## #1730, #1732–#1734 — `okkama agents`: idioms, design v0.6, layout v0.4, evaluate v0.2 (2026-12-26)

- `docs/agents/idioms/OI-NNN.md`: our guidance, a marker line, the accepted text byte for byte; `manifest.json` pins the
  revision and the SHA-256; `snapshot.py --check`, `--refresh DIR`; the procedure is in its `README.md`.
  `okkama-cli/src/agents/idioms.rs` makes every view from the records.
- `design.md` and `layout.md` are ports of the owner's Russian texts v0.6 and v0.4. Tests: `okkama-cli/tests/agents.rs`;
  examples: `docs/agents/check.py`.
- `evaluate.md` is the port of Design Evaluation v0.2; `okkama-cli/src/agents/evaluate.rs` cuts every view out of it.

## #1680 — `okkama agents`: audit, `design`, `layout` (2026-12-25)

Branch `feature/1680-agents-guides`. `docs/agents/{design,layout}.md`; `okkama-cli/src/agents.rs` reads the
checklists out of the Markdown; `man.rs` `std_public_index`. Tests: `okkama-cli/tests/agents.rs`,
`docs/agents/check.py`. Idiom catalogue audited: okkama-idioms `def8999`.

## Std revision, module by module (since 2026-12-25)

The owner's main task now. How it goes and where it stands: [std-revision-protocol.md](../std-revision-protocol.md);
what changed in each module, with every renamed action: [std-revision-log.md](../std-revision-log.md).

- `archive` (#1675): `std/archive.ok`, `std/archive/tar.ok`, `std/archive/zip.ok`. Both TAR readers share one state machine,
  `TarWalk`.
- `async` (#1679): `sparrow-core/src/primitives.rs` `Group.index`, `EventWaiters`; `intrinsics.rs` `refused` (a std error
  with a reason); `contracts.rs` (`AllFutures.results` returns an array); `lowering/intrinsics.rs` `related`. Tests:
  `group_tests`, `selection_tests`, `tests/all_futures.spa`.
- `calendar` (#1685): only `std/calendar.ok`; `SevenDates` makes the dates of a week from the length of the month.
- `cbor` (#1689): `sparrow-core/src/cbor.rs` `pointer`, `int_position`; `host/native_cbor.rs` `CborCborMember*`. Benchmark
  `cbor-round-trip`.
- `cell` (#1690): shared bytes in `sparrow-core`: `heap.rs` "byte buffers", `ops.rs` `concat_bytes`, `slice_bytes`; reads in
  `jit.rs` and `interp.rs` `element`. Tests: `bytes_1690_tests.rs`, `t/lang/byte_chains.ok`. Benchmark `bytes-append`.
- `checksum` (#1691): `std/checksum.ok`; `okkama-runtime-core/src/checksum.rs` (gzip uses it too); called in
  `sparrow-core/src/natives.rs` on the bytes where they are.
- `cli` (#1695): `std/cli.ok`: `CliReader` is a fold over the arguments, `CliPath` writes every report, `CliUsage` the
  text. `std/cli/arguments.ok` for raw arguments. Benchmarks `cli-*`, `bench/startup/cli.ok`.
- `collections` (#1702, #1704): `std/collections/*.ok`. Views share `Place`, `Search`, `Ahead`, `Gathered`; combinatorics
  one `SelectionCursor` and a rule for each kind. `SortedBy` natively: `sparrow-core/src/intrinsics.rs` `ranked_order`,
  `sort_ranked`. Tests: `t/op/sort-keys.ok`.
- `compare` (#1707): `std/compare.ok` `Descending`, `Keys`; sorted natively: `sparrow-core/src/intrinsics.rs` `key_parts`,
  `sort_keyed`, which know both by the fields the compiler recorded (#1932). Tests: `t/op/sort-keys.ok`. Benchmark `compare-keys`.
- `compression` (#1708): `std/compression.ok` (`Coding`, `CodedReading`, `CodedWriting`, `CompressionError`) and the five
  formats over `std/compression/internal/codec.ok`; `okkama-runtime-core/src/native/compression.rs` (zlib-rs inflates,
  miniz_oxide deflates) and `compression/zstd_codec.rs`. Benchmarks `compressed-reading`, `compression-*`.
- `crypto` (#1711): `std/crypto.ok` (`SecretBytes`, `Entropy`, `CryptoError`), `crypto/cipher.ok`, `crypto/key.ok` (Ed25519,
  ECDSA, RSA, PEM), `hmac`, `kdf`, `password`, `x25519`, `jwt`; the host behind `crypto/internal/host.ok`; the nonce in front is
  the host operation `aead-seal-front:` of okkama-native.
- `csv` (#1714): `std/csv.ok` over `runtime/csv`: `sparrow-core/src/csv.rs` (parser for whole texts and streams, writer) and
  `sparrow-core/src/host/native_csv.rs` (handles). Tests of the parser: `sparrow-core/tests/csv.rs`, every text also cut at
  every byte.
- `db` (#1715): `std/db.ok` (values, `Row`, `Query`, `DbRows`, `Committed`, the roles, `DbError`), `db/pool.ok`,
  `db/sqlite.ok`, `db/postgres.ok`; inside, `db/internal/page.ok` (a batch of rows as flat columns), `sqlite.ok` (`SqliteSession`
  over the worker thread of `native_sqlite.rs`, whose first eight rows come with the cursor) and `postgres*.ok` (`PgSession`,
  the wire, the login). 24 natives of `runtime/db` and `runtime/database` are gone. Benchmarks `db-*`, `sqlite-*`.
- `debug` (#1717): `std/debug.ok` `Dump` over `runtime/debug`; the text is written by `sparrow-core/src/dump.rs` (`Values`
  says what a word is, `Writer` lays it out) in one walk over the heap, `host/native_debug.rs` is the provider. The origin's
  `inspect.rs` and its `Context` are gone. The REPL shows results with it. Benchmarks `dumper-shape`, `debug-dumper-work`.
- `diff` (#1719): `std/diff.ok` over `runtime/diff`; the comparison and both texts are `okkama-runtime-core/src/lines.rs`,
  which `okkama fmt --check` uses too; handle in `sparrow-core/src/host/native_diff.rs`.
- `digest` (#1720): `std/digest.ok`, `std/crypto/blake2.ok` and `std/crypto/hmac.ok` over `runtime/digest`; the states are
  `Hasher` of `okkama-native/src/ops.rs`, the handle is in `sparrow-core/src/host/native_crypto.rs`. Benchmarks `digest-*`.
- `encoding` (#1721): `std/encoding/*.ok` over `runtime/{hex,base64,base32,base85,quoted_printable,utf,single_byte,pem,binary,
  bytes}`; the codecs are `okkama-runtime-core/src/codec.rs`, the providers `sparrow-core/src/host/native_encoding.rs` and
  `native_binary.rs`, the hot ones in `sparrow-core/src/natives.rs`. Benchmarks `encoding-*`, `utf16-encode`, `binary-*`.
- `http` (#1739): `std/http.ok` holds the messages (fields, methods, statuses, targets, versions, bodies, `HttpError`); every
  other module of `std/http/` and `std/web/` takes them from it. Part 2 (#1741): `MediaType` and `HttpToken` are there too,
  `http/negotiation`, `http/coding` and `http/date` speak in strings. Part 3 (#1742): the client.
  `http/client` (`HttpClient`, `HttpTransport` with the retry), `http/client_policy`, `http/exchange` (`ClientError`); the one pool
  is `http/internal/client_pool`, the opening `http/internal/selected_connection`. Part 4 (#1745): `http/auth` (`Authorizing`,
  challenges), `http/digest` over `http/internal/digest_answer`, `http/proxy`; `HttpClient(proxy:)`. Part 5 (#1747):
  `http/cookie` (what is written and read by name), `http/cookie_context`, `http/cookie_jar` over
  `http/internal/{cookie_shelves,kept_cookie,cookie_date}`. Part 6 (#1755): `http/conditional`
  (`EntityTag`, `EntityTags`, `ByteRanges`, `Preconditions`), which `http/static` uses. Part 7 (#1756): `http/cache`
  (`Caching`, `MemoryCache`, `CachedResponse`), `http/cache_control`, over `http/internal/cache_rules`. Part 8
  (#1757): `http/handler` (`Handling` answers with `Answering` of `http`: a `Response` or a `WebSocketUpgrade`),
  `http/server_policy`, `http/server`. Part 9 (#1759): `http/form` (`MultipartForm`, `FormPart`; `Request.form()`),
  `http/routing` (`Routes`, `Route`, `RoutePattern`), `http/static` (`StaticFiles`, `StaticPolicy`). Part 10 (#1761): `http/websocket`
  (`WebSocketMessage`, `WebSocketError`, `WebSocketConnection`), `http/websocket_client`, `http/websocket_server`,
  `http/websocket_origin`, over `http/internal/websocket_*`. Part 11 (#1764): `http/sse` (`EventStream`, `ServerEvents`,
  `ServerEvent`). Part 12 (#1767): `http/robots` (`RobotsPolicy`, `FetchedRobots`), `http/redirect`.
  Part 13 (#1768): `http/xmlrpc` (`XmlRpcValue`, `XmlRpcCall`, `XmlRpcClient`, `XmlRpcHandling`).
  Part 14 (#1771): HTTP/1.1 is `http/internal/http1_{input,head,framing,body,output,conversation}`, for the client
  (`Http1Conversation`) and the server (`http/server` over `Http1Input` and `Http1Body`).
  Part 15 (#1775): HTTP/2 is `http/internal/http2_{frame,settings,head,stream,output,connection,body,conversation,server}` with
  `hpack` and `hpack_static` (`tools/generate-hpack-static.py`); `Http2Connection` serves both sides, `Http2Conversation` is the
  client's and `Http2ServerSession` the server's. `http` is done.
- `locale`, part 1 (#1780): `std/locale.ok` (`Locale`, `Locales`, `LocaleError`, `LocaleDataVersion`; hidden `LanguageTagText` reads a tag with
  one regex over `locale/internal/iana`), `locale/system` (`SystemLocales`). Part 2 (#1781): `locale/number` (`LocaleNumbers`, `LocaleMoney`, `NumberFormat`, `Currency`; hidden `NumberData`, `NumberWriter`,
  `NumberReader`, `MoneyWriting`). Part 3 (#1783): `locale/date` (`LocaleDates`; hidden `DateData`, `DatePattern`, `ZoneNames`); both take the
  digits from `locale/internal/digits`. Part 4 (#1784): `locale/list`, `locale/case`, `locale/sorting` (`LocaleSorting`, `SortKey`). Benchmarks `locale-*`, `locales-chosen`, `likely-locale`, `system-locales`.
- `mime` (#1793): `mime/{error,media_type,disposition,transfer,word,types,part}` and `mime/internal/parameters`. `MimePart` keeps the head
  and the encoded body as bytes; hidden `MultipartDivision` of `mime/part` finds the boundaries when `parts()` is asked. Benchmarks
  `mime-*`. `mail/internal/gathering` is what `mail` took from it until its own revision.
- `message` (#1792): `message/header` has `MessageHeader`, `MessageHeaders`, `MessageHead` and `MessageError`; `mime/part` reads heads
  with `MessageHead`, and `mail` takes Bcc away with `headers - "Bcc"`.
- `math` (#1791): `math/decimal` (`Decimal`, `Rounding`, `DecimalError`) and `math/aggregate` over `runtime/decimal` and
  `runtime/math_aggregate`, both in `sparrow-core/src/host/native_numbers.rs`; `push_number` there also writes the numbers of JSON.
- `logging` (#1785): `std/logging/{level,error,record,write,filter,redact,stream,queue,file,syslog,logger}.ok`; lines by `log_line` of
  `runtime/json` (`sparrow-core/src/host/native_json/mod.rs`); rotation is hidden `LogRotation` of `logging/file`. Benchmarks `log-*`,
  `logger-*`, `logging-*`.
- `json` (#1778): `std/json.ok` over `runtime/json`; the parser is `sparrow-core/src/host/native_json/parser.rs`, the cutter of streams
  `okkama-runtime-core/src/native/json_split.rs`.
- `io` (#1777): `std/io/stream.ok` (roles, `IoError`), `std/io.ok` (`ByteBuffer`, `TextInput`, `TextOutput`, `BufferedReading`,
  `LimitedReading`, `ChainedReading`, `Chunks`, `TeeWriting`, `ReadUntilEnd`, `Copy`, the asynchronous wrappers, `ByteInput`),
  `io/stdin`, `io/stdout`. The natives `runtime/input_state` and `runtime/io_decorators` are gone. Benchmarks `io-*`,
  `byte-input-lines`, `read-until-end`.
- `i18n` (#1776): `std/i18n.ok` (`Translations`, `Message`, `PluralForms`, role `Translating`, `TranslationError`), `i18n/plural`
  (`PluralRules`, `PluralNumber`) over `locale/internal/plurals` (`tools/generate-cldr.py`), `i18n/gettext` (`GettextCatalog`,
  `GettextEntry`, `GettextPluralRule`; hidden `PoReading`, `MoFile`, `MoBytes`). `locale/number` uses `PluralRules`.
  Benchmarks `i18n-*`, `gettext-catalog`, `message-catalog`, `plural-ru`.
- `html` (#1737): `std/html.ok`: `EscapedHtml` over `runtime/html` (`html_escaped`, `sparrow-core/src/host/native_text.rs`),
  `UnescapedHtml`, `ParsedHtml` with the hidden `HtmlReader` (the tokenizer) and `HtmlReferences` (the names, one text for each
  first letter, generated from the list of the standard). Benchmarks `html-*`; OCS `L09.html.*`.
- `fs` (#1725): `std/fs.ok` (`File`, `OpenFile`, `Directory`, `FileStat`, locks, temporary files, `FileError`) over `runtime/fs`:
  `path_kind`, `path_facts` (nine integers, times in nanoseconds), `file_text`, `file_put`, `directory_kinds`;
  `sparrow-core/src/host/native_file_state.rs` holds the open file and what waits to be written, `native_directory.rs` the
  whole-file calls, `file_lock.rs` the locks (it counts the sharers of one process). Benchmarks `fs-*`; OCS `L10.fs.*`; a file
  left open at the end: `okkama-cli/tests/fs_faults.rs`.
- `crypto/x509` (#1712): `std/crypto/x509.ok` over `okkama-runtime-core/src/native/x509.rs`, which answers from the DER each
  time (`Facts` borrow its bytes); `named_roots` reads only the names of roots that the chain does not name. `net/tls` checks
  through `tls.authorize` and gives the refusal to `CertificateRefusal`. Benchmarks `x509-certificate`, `crypto-x509-*`,
  `verified-chain`.
- `config` (#1709): `std/config.ok` (`Setting`, `Settings`, role `SettingSource`, `SettingError`; `SettingMerge` reads the
  sources once), `config/document.ok`, `config/environment.ok`, `config/ini.ok`; `cli` gives its settings as such a source.
  Conformance `ini.native-equivalence`. Benchmarks `config-*`, `layered-settings`, `ini-parse`.
- #1698: a map accumulator read by its `reduce` block stays a builder: `analysis/thir.rs` `Mentions`, `lowering/body/`
  `collections.rs` `linear_accumulator`, `matching.rs` `grow_builder`, `ir/verify.rs` `check_builders` (reads apart). Tests:
  `t/op/map-accumulator.ok`, `reduce_accumulators_grow_in_place_when_nothing_else_sees_them`.
- #1703: a slice of an array in a buffer is a view from a quarter of the buffer's room: `ops.rs` `slice_shared`,
  `slice_bytes`. Tests: `queue_1703_tests.rs`.
- #1686: `lowering/body/calls.rs` `whole_division`; `int.div` (opcode 166, SPB 22), beside `int.mod` in the interpreter
  and the JIT. Tests: `t/lang/whole_division.ok`, `whole_division_truncates_toward_zero_for_every_size`.
- #1674: `okkama-runtime-core/src/heap.rs` `Repr::Bytes`, `Array::packed`, `ArrayHeap::bytes`; `native/support.rs` `bytes`,
  `byte_array`; `sparrow-core/src/host/native_origin.rs` `to_origin`, `from_origin`. CRC-32 is `crc32fast`. Tests:
  `packed_bytes_are_the_same_array`, `checksum::tests::checksums_are_their_definitions_at_every_length_and_offset`.

## v0.13 wave: lint, generators, limits, quota (2026-12-25)

- #1640, #1641, #1642: `ide/lint.rs` (`lint_with`, `lint_intact`, `Damage`), `lowering/mod.rs` (`pruned`,
  `intact_findings`, `inspect_checked`), THIR `defaulted`, `okkama-cli/src/lsp/source_set.rs` (`beside`, `neighbours`).
  Tests: `ide/tests.rs`, `ide/module_files.rs`, `okkama-cli/tests/cli.rs`.
- #1625: `blade/src/generate.rs` (`program`, `read_from`), `project.rs` `read_by_map_in`. Test: `blade/tests/generate.rs`.
- #1630: `codegen/sparrow/mod.rs` `fits`, `check_limits`. The limits are tested on the check, not with such a program.
- #1672: `sparrow-core/src/spin.rs`. Tests: `spin::tests`; the quota itself was only measured (decisions.md).
- #1673: the std inventory after #1670.

## #1670 — a server in several processes: `Prefork` of `std/web/app` (2026-12-25)

`std/web/app` `Prefork`, `AppStopping.supervise`; natives `prefork_worker`, `prefork_supervise`, `prefork_stop` in
`runtime/process`; `sparrow-core/src/prefork.rs`: `enter` (the commands call it), `supervise`, `listener` (a worker;
`host/native_network.rs` `Acceptor::Shared`). Tests: `prefork::tests`, `std/web/app`, `okkama-cli/tests/prefork.rs`. Not
done (#1671): Unix-domain listeners, rolling restart, Windows.

## #1669 — a spin offers its CPU (2026-12-24)

`sparrow-core/src/spin.rs` `Spin` (in `io.rs` until #1672), used by `wait_tokio` and `host/native_sqlite.rs` (decisions.md). Tests: `io::woken_tests`
and, on Linux, `okkama-cli/tests/db_pool.rs` (`a_spin_gives_way_to_the_thread_that_has_work`: one CPU, spinning forced).

## #1667 — ready tasks no longer starve sockets and timers (2026-12-24)

`sparrow-core/src/io.rs` `Looks` and `Runtime::look`, called by `tasks.rs` `schedule_until` (decisions.md). Statistics:
`scheduler look while busy`. Tests: `okkama-cli/tests/scheduler_turns.rs` (a timer and a child process while two tasks
keep each other ready), `io::woken_tests`.

## #1665, #1666 — a pool owns its connections; no spin with one CPU (2026-12-24)

`std/db/pool.ok`: a `DbKeeper` task per connection replaces `DbRetirement` and the `Atomic` lists that owned nothing
(decisions.md). `sparrow-core/src/spin.rs` `Mode` is read by the scheduler and `host/native_sqlite.rs`. Tests: `db/pool`
(a probe driver counts connections), `okkama-cli/tests/db_pool.rs` (nothing detached to the root; spins under
`SPARROW_CORE_SPIN` and, on Linux, `taskset`). `bench/micro` pool actions follow.

## #1664 — programs start on Linux with less than 1 GiB of RAM and swap (2026-12-24)

`sparrow-core/src/vm_thread.rs` starts the VM thread (runs, workers, the REPL) with the largest stack the system grants,
`STACK_BYTES` halved down to 16 MiB; `stack_bytes()` is the limit of every run (decisions.md). Tests: `vm_thread::tests`
and, on Linux, `okkama-cli/tests/small_stack.rs` (`ulimit -d` refuses the stack as a small machine does).

- 2026-12-24: #1661 uses bracketed prefix collection metaoperators (PR #1663). The Wave Bible fixture for #1662 now matches the specialization diagnostic on develop after #1643.

## #1661 — collection metaoperators in brackets: `[+] xs` replaces `@+ xs` (2026-12-24)

PR #1663, targeting develop. Syntax only:
parser (`metaoperator_follows`, `metaoperator`, `obsolete_prefix_metaoperator`, `obsolete_postfix_metaoperator` in
syntax/parser/expr.rs), formatter, analysis messages; lowering, OIR, codegen and runtime untouched. Both old spellings
are errors with a quick fix (decisions.md). VS Code 0.15.3; OCS COLL.METAOPERATORS, ledger D-049, new cases
L05.collections.metaop-{brackets,error-propagates,prefix-rejected,operand-rejected}; t/op/metaop-brackets.ok and the
migrated t/op, t/cross; Book 11.7, Bible 9.3 and A.4, docs/agents, README, examples. std and bench had no
metaoperators. Open, outside this repository: the website (Book, playground build) at the next stable release.

## #1647, #1653 — template becomes EPL-lite; template2 filters, no context refusals (2026-12-23)

`std/template.ok` (TextTemplate, HtmlTemplate; `%string:string` values; includes; TemplatePosition with a
readable include trace) replaces the 11 Mustache modules. Shared syntax in `std/template/internal/syntax.ok`
(FilterChain, FilterCode scanning Okkama lexical islands like the lexer: non-nesting block comments, qw,
regexes with spaces between parts). Filters in `std/template/filter.ok` (role TemplateFilter; html, url, json,
js, safe_url). template2: pipe filters, `% filter`, FilterInput/FilterCall in template2/html, uniform
`EscapedHtml quotes:true`; context refusals and the runtime URL check are gone with `template/html_state`.
LSP maps diagnostics on generated calls to the expression (`Template::diagnostic_range`). #1653 generator
fixes (multi-line literals, positioned errors for malformed params and stray braces, wrapper calls without
arguments). Tag-level errors point after the opening delimiter, include errors at the directive. OCS
L09.template.{epl-runtime,shipped-filters,filter-syntax}; t/template/epl.ok; Bible 22.18 and the Book
rewritten; VS Code 0.15.2 highlights `% filter`. Open: okkama-templates#4 (package still refuses href values).

## Behavioral representation library (2026-12-22)

PR #1644, retargeted to develop by the owner (#1646; the release/0140 branch from main and #1645 were dropped).
New std `representation` roles/adapters, `representation/checked` and the direct JSON adapter
`representation/json`; `JsonReply(value is Representation)` in `web/reply`. No parser, compiler or runtime
changes. Review fixes: `Record`/`Rows` rows refuse repeated names; `checked` refuses entering a value, record or
sequence from inside its own delivery, a callback that threw leaves the delivery failed, closed stays closed;
`InvalidRepresentation` lives in `representation`; Json arrays are walked by index and text that cannot fit is
refused before escaping. Tests pin the exact error case. The package `Okkama-lang/okkama-templates` consumes the
protocol (its PR #3 still pins the pre-review std commit and imports `InvalidRepresentation` from `checked`).

## #1643 — keyed actions named as declared in traces and lowering diagnostics (2026-12-20)

A keyed variant's internal name carries its key as written: `failure::keyed_symbol` gives `at$key$N$KEY` (bytes
other than ASCII letters, digits and `_` as `$hh`), and `failure::frame_name` reads it back as `at(=> KEY)` for
every stack renderer and for the recursion, specialization and pending-construction messages. Without the
module's source (tests' `lower_program`) the key reads `…`. No bytecode format change.

## #1634, #1633, #1635 — idiom lint: keyed names, CLI/LSP parity, keyed-forwarding (epic #1632, 2026-12-20)

Lint names keyed actions as declared (`get(=> "email")`) in accessor, unused-hidden and hidden-error;
compiler errors use `Registry::action_display`. `ide::rule_doc` maps a rule to its idiom (accessor OI-002,
hidden-error OI-038, non-exhaustive-match OI-028, keyed-forwarding OI-060): `okkama lint` prints
`    = idiom …: URL`, the language server sets `codeDescription`. A generated file (`// Generated by G from I. Do
not edit.`, `ide::is_generated`) gets no lint finding, errors stay. New note `keyed-forwarding`
(ide/lint.rs `keyed_forwarders`): 0 findings over 4190 corpus files (13 declare keyed actions, none forward).
`thir::Local.module`: locals of a default expanded from another module are not linted (crash fixed).
Open: #1640 (lint analyses files alone, editor the module), #1641 (syntax error hides notes), #1642 (findings
inside defaults expanded from another module), #1636, #1637.

## #1629, #1627 — keyed actions; template2 `render(=> "path", …)`; HtmlReply(page) (2026-12-20)

Language: `name(=> KEY [as b], params) is R` and calls `recv.name(=> KEY, args)`. Keys are string, int, char,
bool, payload-free enum, or a const of those. The variant is chosen statically and lowered to a direct call.
Checks and lowering are in analysis/check/keyed.rs, with the family index in the registry. The language server
gives key completion, signature help, "Add key", and a missing-arrow fix. OCS cases are `calls.static-key-*`
and `args.*`; t/ has lang/keyed-*.ok.

template2: one keyed `render` per `.tok` in target/generated/template2.ok. Examples blog-template2 and
feedback-service use it; feedback-service has a server check, examples/feedback-service/check.py.

std/web/reply has `HtmlReply(page is HtmlRendering | markup is Html, …)`.

Also: #1631 (linear compile for objects with many actions; 100k actions build in 0.8 s) and #1638 (cyclic
default → error). bench/template2 is the render benchmark: keyed ≈ direct, Mustache ×4.1.
Open: #1630 (unchecked `as u32` index narrowing in Sparrow codegen), #1625.

## #1626, #1628 — template2 Mojolicious forms; generated modules in target/generated (2026-12-20)

#1626: `%=`/`%==` lines, `<%==` raw (text only), `%%`/`<%%`, `=%>`, `\` continuation, `% end`; vscode-okkama 0.15.1.
#1628: Blade writes `target/generated/<path>.ok`; the loader resolves it like `pkg/` (cached package roots and
canonical paths: check of examples/web/notes.ok 0.37 s → 0.22 s); a real sibling `.ok` is a conflict.

## #1622 — std template2: typed `.tok` templates (2026-12-20)

`std:template2/generate` (Okkama) turns `.tok` into an object that does `HtmlRendering`; runtime `template2/html`
(`Html`, `Html.trusted`, `HtmlOut` overloads by place and type). HTML state machine shared with `template` in
`template/html_state`. `% template`, `% layout`, `begin … end` wrappers, `% import`; generated names use the
reserved `template2_` prefix; a source map closes each module. Example `examples/blog-template2` (Blade project),
checked in CI by blade's `template2_example` test (runs tools/std/test_template2.py). Render ~7 µs per blog page.
Editor support #1624 merged: vscode-okkama 0.15.0 grammar; `okkama lsp` serves `.tok` through the generated
module (worker thread, 10 s deadline, strict source maps, versioned snapshots).

## #1621 — Blade build hooks `[[generate]]` (2026-12-20)

`[[generate]] inputs = [globs] generator = "std:MODULE" | "path.ok"`; outputs beside inputs (`.ok`), header
`// Generated by GENERATOR from INPUT. Do not edit.`; run by `blade generate` and before build/run/test/check
(`blade test`, `blade check` are new). One project record `target/blade-generate.json` (all steps and apps,
atomic); outputs claimed by a current step are never deleted; symlinks refused; collisions found without case.
Open: #1625 (a local generator's imports are not in the stamp). Next: #1622 template2 (`.tok`) + #1624 editor.

## #1623 — Mustache `template` fixed for ordinary pages (2026-12-20)

`std/template` HTML mode: quoted URL attributes (`href`, `src`, `action`, `formaction`, `poster`, `cite`) allow
http, https, mailto and relative references, checked only where the scheme is not settled by static text; sections
and partials in an unsettled scheme position are refused at compile time. `title`/`textarea` take escaped text;
common form attributes accepted. Names search enclosing contexts (first segment only, null shadows).
`HtmlTemplate` takes `TemplatePartials` for layouts. Render cost on a 40 KB page: develop 1.161 ms, #1623
1.170 ms (+0.8%); first use costs ~10 ms more once per process (more engine code to load), not per template.

## 0.12.2: fix release, regex diagnostic and three std fixes (2026-12-23; #1648, #1650–#1652)

Owner 2026-12-23: the scheduled Fuzz on main failed three days running (`analyze`, `ir_verify`): a regex match or
substitution lowered without std panicked at `check/regex.rs` (`expect` on the runtime/regex native). Hotfix from main
(`release/0122`): `regex_match` reports a diagnostic and poisons the expression when the native module is absent.
Regression `fuzz/regressions/analyze/1648-regex-without-runtime.ok` in `tests/fuzz_lowering.rs`.
Owner 2026-12-23: every found bug that changes neither the language nor the std API is a 0.12.x hotfix from main.
Added to 0.12.2 from the web framework plan review: `WebRequest.form` maps `QueryLimitExceeded` to 400/413 (#1651),
`WebTestClient`'s cookie site is `https://127.0.0.1` so Secure session cookies flow (#1652), stale `web/form` comment in
`http/form` (#1650). Tests in `std/web/request.ok` and `std/web/testing.ok`, both mutation-checked.

## 0.12.1: collection metaoperators in prefix form (2026-12-19; #1619)

Owner 2026-12-19: `xs[+]` read like indexing next to `xs[0]`, `xs[..3]` and `xs[0, #]`; 0.12.1 replaces 0.12.0 with
`@+ xs`, `@< xs` (decisions.md). Branch release/0121 from main (v0.12.0). Parser (`unary()` → `metaoperator()`,
out of line), the bracket form refused with a fix, formatter, analysis messages, VS Code 0.14.1, OCS COLL.METAOPERATORS
(the postfix cases renamed, ledger D-048, five new cases), t/op/metaop-reduce.ok and metaoperators.ok, t/cross,
Bible, Book, README, examples. okkama-compiler 1127 and okkama-cli 723 tests pass; t/ 595 checks on both engines.
Published 2026-12-19: v0.12.1 = b650538b5 (PR #1620), 30 assets, Marketplace okkama-vscode 0.14.1, image 0.12.1
(amd64, arm64), /man/ and the site on 0.12.1 (site PR #34: the "Short syntax" home tab, playground from the tag).
The GitHub release 0.12.0 says it is replaced. Merged into develop (f04a0758d), which stays 0.13.0-dev.

## Release 0.12.0 published; develop is 0.13.0-dev (2026-12-19; PR #1617)

v0.12.0 = c6aa9e49f, the merge of release/0120 into main; the third stable line. The release branch added the
version, CHANGELOG ("What to check when you upgrade from 0.10"), the README section "Say it the short way" with
examples/syntax/requests.ok, the Book and Bible editions for 0.12.0 (md, html, pdf; EN and RU) and the conformance
badge (2114 cases). Micro A/B v0.10.0 against the 0.12.0 code: 68 cells, geomean -1.8%, no regressions; map-miss
moves only with stack depth (#1565). develop fast-forwarded to main and became 0.13.0-dev (16e9c8daa).
Milestones: v0.11 closed; v0.13 (freeze 2027-01-31) and v0.14.0 (2027-02-07) opened.

## Tests pin every 0.11 language change; cross-feature programs (2026-12-19; #1615, #1616)

Owner 2026-12-19: the scope of 0.12.0 is closed; no new features. An audit found four features without OCS contracts
and three type fixes without t/ files: #1615 adds COLL.WORD-LIST, CALL.SHORTHAND-NAMED, COLL.GUARDED-PARTS,
CTRL.FOR-GUARD (32 cases) and t/op/expected-type.ok; the Book's 12.5 gained the guarded `for`. #1616 adds t/cross/,
twelve programs where the features feed each other (496 checks), and six OCS cases `L12.cross.*`. A language change
now lands with its OCS contract, its t/ file and its place in a cross program.

## v0.11 language batch on develop (2026-12-19)

develop 22641e9e8 carries #1603, #1586, #1614, #1613, #1571, #1570, #1599, #1601 and #1568; every open v0.11
ticket is merged and In Testing. Merging them together made the checker's recursive frames overflow a 2 MiB debug
stack on a 128-link index chain; `Checker::index` and the heavy arms of `Flow::expr_inner` now run out of line
(decisions.md). The full local suite passes; under debug `sparrow-gc-stress` the generated `t/gen/persistence/04,06,07`
reach the 60 s timeout (the CI runs gc-stress on the checked profile). CI and Wave (`wave/0110-lang`) on 22641e9e8.

## #1601 — structural array patterns in match (2026-12-19; 0.11)

Merged into develop (7c9928a01). Parser (`syntax/parser/expr.rs`): non-inlined `array_pattern` selected
in case-pattern context, separate from literal guards, maps, selections and spreads; one postfix name or wildcard
rest per level. Analysis (`check/expr.rs`, `check/variants.rs`): direct brackets always structural, a shared subject
temporary; `PatKind::Array { fields, rest }` in `analysis/thir.rs`, typed item bindings and ordinary slice expressions
for named rests. `trim_array_rests` omits unused slices, including capture-aware use detection. Guard/body bindings
share a lifetime. Coverage (`analysis/patterns.rs`, `check/variants.rs`): length constructors below
`2 * greatest fixed width + 1`, one representative for all longer lengths; element tests remain in the rows;
guarded/opaque named-value rows prove no coverage, and redundancy is reported only for a wholly redundant pattern.
Expansion uses the existing complexity diagnostic. Lowering (`lowering/body/matching.rs`): structural tests branch
on length/tag before dependent reads, prefix/suffix indexing, no comparison array; ignored rests have no slice and a
used rest is shared by guard/body. `ide/index.rs` visits array fields for navigation/rename; formatter and IDE tests
cover the syntax.
Docs: Bible 9.4, 16.3, A.3 and Book 12.4 (EN/RU), agents 5; `examples/bible/09-array-patterns*`.
OCS: `CTRL.MATCH-ARRAY`, `L03.match.array` run and six rejected/control pairs (rests, subject type, computed items,
duplicate bindings, scope, coverage).

## #1571 — postfix operator reductions and adjacent comparisons (2026-12-19; 0.11)

Approved for stable 0.12.0; merged into develop (0cddc3a7f). Parser (`syntax/parser/expr.rs`): a supported
standalone operator followed by `]` creates `ExprKind::Reduce { collection, op, op_span }`; ordinary indexing,
including negative indexes, keeps its path. Unsupported standalone operators are syntax errors. AST printing,
limits, fmt and standard-path discovery visit the source; IDE tests inspect the source and `Maybe<int>` result,
and VS Code tokenization tests retain the ordinary arithmetic/bitwise/comparison scopes.

Analysis (`check/collections.rs::postfix_reduce`): only flat arrays and integer ranges, known non-any element type;
maps point to `.keys()`/`.values()`, nested collections to explicit `map`/`reduce`. A synthetic binary expression
uses ordinary operator/role checking, even for empty/singleton input; reductions require the result to equal the
element type (`int / int -> rat` fails). THIR uses `FunctionalOp::ReduceFirst` or `AllAdjacent`, with previous/item
bindings. Lowering (`lowering/body/collections.rs::postfix_functional`) evaluates the source once, branches on
emptiness before reading a seed, skips the first array/range element in traversal, and shares ordinary reduce or
early-exit lowering. `Maybe` is built outside the fold loop; comparisons return bool without allocating variants.
Ranges are traversed by bounds, not by an intermediate array. The follow-up adds cycle-based allocation checks in
`tests/lowering_collections.rs` and boundary coverage in `t/op/reduce-postfix.ok` (73 assertions).

Docs: Bible 8.2, 9.3 and A.4 (EN/RU); Book 11.1/11.7 (EN/RU); agents 5/9; examples/bible/09-postfix-*;
CHANGELOG Language. OCS: `COLL.POSTFIX-OPERATORS`, two run cases and six negatives with positive controls under
`L05.collections.postfix-*`.

## develop is 0.11.0-dev (2026-12-17)

0.10.0 is merged into `main` (PR #1548, 5ecfab008) and tagged v0.10.0; `main` is merged back here. The work of 0.11 is the
GitHub milestone `v0.11` (freeze 2026-12-27, release/0120); 0.12.0 is due 2027-01-03 (LLM-GUIDE §10). #1546 (regexes)
is in.

## Syntax sugar for 0.12 (owner, 2026-12-18; 0.11)

The accepted `enhancement` tickets were sorted by cost. In v0.11 now: #1567, #1576, #1566 and #1574 (easy, in that order),
then #1569 (medium). #1572 carries `question`: the owner is unsure it is worth it. #1568 and #1571 are too large before the
freeze of 2026-12-27; #1570 now has approved `$` syntax (entry below). All five are merged.

Second round (owner, 2026-12-18): of the 17 new accepted tickets, v0.11 takes the std ones #1583, #1589, #1587, #1590,
then the front-end sugar #1604, #1607, #1605, #1580, in that order; #1600 with #1602 if time remains. Not before the
freeze: #1599, #1601 (breaking), #1603 (interval coverage), #1591 (alias ownership), #1586/#1609, #1598.

## #1568 — membership tests with `in` (2026-12-19; 0.11)

std: role `Membership<T>` (`membership(value is T) is bool`) in `operators.ok`; the eight sets of
`collections/set.ok` do it (`Set<T>` itself does not). Registry `Operators.membership`. Parser: `operator_here` maps
the identifier `in` in operator position to the `==` level as `Operator::Membership`, building
`ast::ExprKind::Membership { op_span, value, collection }`; `membership_chain` refuses `in` next to `in`, `==`, `!=`
with the parenthesized fix; `in` stays an identifier everywhere else. Analysis (`check/membership.rs`): the value, then
the collection, go to hidden locals `$in{n}` (once, left to right); an array literal on the right gets the hint `@T`
from the value; arrays check comparability with the `==` rule and call `contains` (constant literal elements are
compared directly, no array built); int ranges compare `RangeBound` start/end (THIR `ExprKind::RangeBound`, lowered to
`InstKind::RangePart`), never iterating; maps call `has`; strings are refused; other types go through the declared
`Membership<V>` instance (`role_action`), with the exact-type rule and the `Set<T>` hint. Result: a `bool` block.
std: `redirect`, `session`, `gettext` use `in`. VS Code: contextual `in`. Tests: parser, analysis, format, lowering
(no `array.new` for constant arrays and ranges), `t/op/membership.ok` (40, 4 configs), OCS `VAL.MEMBERSHIP`
(`L02.membership.in` + five negatives with controls). Docs: Bible 9.3, 14.7, A (EN/RU), Book 11.1, 11.7, 22.3 (EN/RU),
agents 5 and operator roles, examples/bible/09-membership*.

## #1599 — array slices, selector lists and receiver-relative `#` (2026-12-19; 0.11)

Parser (`syntax/parser/expr.rs`): `Selector::Index` / `Range`, `ArraySelection` and `LastIndex` in `ast/expr.rs`;
outer range delimiters belong to the subscript, nested commas to their expression. A single scalar remains `Index`.
Printer, formatter and bounded syntax walks handle all selector bounds; `has_last_index` preserves the plain scalar
path. Analysis (`check/selection.rs`, `expr.rs`): bind the receiver once, exact `int` bounds, nearest receiver stack,
flat guarded selector checks; both current bounds run before checking, later selectors stop at the first miss.
Fallback is checked with `value()` and `join()` outside the selection's own receiver scope. `check/call.rs` lazily
captures the source-inaccessible receiver alias through nested actions. Failures show the stored actual scalar index
or original range bounds and length; inclusive conversion follows validation. Aggregate size is checked before
construction. One range uses `ArraySlice`; lists use `ArrayPart::Selected` and the existing single builder in
`lowering/body/collections.rs` (scalar pushes or counted range loops), no index array, segment slices or concat chain.
`flow.rs`, constant evaluation and `lowering/std_paths.rs` walk the new forms. TextMate grammar and tokenizer fixtures
cover the syntax. Existing tests: parser_expressions, analysis `array_selection*`, formatter/IDE, `t/op/array-selection.ok`.
Docs: Bible 8.1, 9.7 and A.4 (EN/RU), Book 8.1 (EN/RU), agents 4 and 9; examples/bible/08-array-selection*;
OCS `COLL.ARRAY-SELECTION` (L05 run and six rejection/control pairs).

## #1570 — `$` element shorthand for `filter` and `map` (2026-12-19; 0.11)

Lexer/AST: `Dollar`, `ExprKind::Element`; parser/print/formatter and traversal keep the source form. The parser
rejects standalone `_` binding names (parameters included), retaining wildcard/remainder patterns and `_name`.
Analysis (`check/call.rs`): resolve the receiver and real object/role/role-bound methods first; only collection
`map`/`filter` with one positional expression using `$` become a synthetic one-binding functional block. Unpacked
sources use the same source checker as explicit blocks. `check/collections.rs::functional_checked` is shared by
both forms; `element_uses` tracks own uses, so nested shorthands cannot supply an outer use. Typed maps and the
four excluded operations give explicit-block diagnostics. `check/expr.rs` resolves the hygienic `$` binding;
`check/mod.rs` keeps its scope state. Lowering receives ordinary `Functional` operations: only the AST leaf traversal
in `lowering/std_paths.rs` changes; no OIR, SPB or Sparrow path. IDE hover/index uses source spans; VS Code highlights
the standalone token without changing regex/string rules.
Docs: Bible 8.2 and grammar A.1/A.4, Book 3.1/13.1 (EN/RU), agents 5; examples/bible/08-element-shorthand*.
OCS: `COLL.ELEMENT-SHORTHAND` (L05 run and six negatives with controls), plus L01 standalone `_` rejection/control;
`lex.identifiers.minimal` now uses `ignored`, keeping `_b` and exit 7.

## #1586 — action delegation with `uses` (2026-12-19; 0.11)

Implemented by Codex, reviewed and finished by me. Parser (`syntax/parser/decl.rs`): after an object action's full
signature, the contextual name `uses` takes one field name and `;` (`ActionDecl.delegate: Option<Name>`, `body`
empty); constructors and `destroy` refuse it (`reject_lifecycle_delegation`); `uses` stays an ordinary identifier
elsewhere. Analysis (`check/delegation.rs`, called from `check/mod.rs` before the body is checked): the field must be a
direct field of the object; candidates are the field type's public actions of the same name (objects, roles, and
builtin actions of arrays, strings, maps and numbers through the builtin table); parameter names (builtin ones have
none: types and order only), types after substitution, result and `async` must match exactly (`Signature::matches`);
successors refuse. The result is a synthetic ordinary body `{ field.name(params...); }` (`await` for async) that goes
through the normal checker, so lowering, OIR and Sparrow see a handwritten forward. fmt groups consecutive delegations
like `has` (`format.rs::members`). std: `Http1Conversation`/`Http2Conversation` `closed`, `close`, HTTP/2
`accepting`. Tests: parser_declarations, analysis `uses_delegation*` and builtin, lowering_objects, format,
`t/lang/uses-delegation.ok` (46, 4 configs, incl. cancellation before and during the target's wait), OCS
`OBJ.ACTION-DELEGATION` (`L04.actions.uses-delegation` + five negatives with controls). Docs: Bible 12.7 and A.2,
Book 18.8 (EN/RU), agents 3.3, examples/bible/12-delegation*.

## #1611 — nested implied-case completion (2026-12-19; 0.11)

`ide/complete.rs`: `Context::NestedCase { brace, path }` comes from `nested_case_path`, which walks back from `(.` or
`, .` over each enclosing `.case(` / `Enum.case(` (counting commas for the field index) to the case's pattern list
(`implied_case_match`, only with no paren left open on the line). The completer infers the subject's type and goes down
the path with `payload_type`: `Maybe` is built in (`some`, field 0 = its argument); other enums use the index keys
`payload:Enum.case` (field types written with the enum's parameters) and `params:Enum` (`ide/index.rs`), substituted
textually with the key's type arguments (`type_args`, `substitute`). Test: `nested_implied_cases_complete_from_the_
payload_field` (direct, qualified, second field, after a sibling pattern, `Maybe<Maybe<D>>`, `Slot<D>`).

## #1602 — `[Color...]` enum case spread (2026-12-19; 0.11)

Built on #1600. Analysis: `array_literal` asks `enum_spread` (check/expr.rs) first for an `Unpack` element: a name or
`module.Name` that resolves to a type (not a local) is an enum spread; a payload case anywhere (`decl.payloads`) is
refused naming the case, a generic enum and any other type too; each case is the value `E.case` gives (`EnumCase`, or
`variant_construct` for error enums, which are variants without payloads). Unguarded, the cases become plain
`ArrayPart::Value`s (IR equals the written-out literal, passes none and all); guarded, `Guarded{Spread(Unpack(Array))}`,
and `array_part_into` appends the parts of a spread literal directly, so one branch pushes the cases and no array is
built. The same type rule as #1600 (no boxing into `@any`). `unpacked` (check/call.rs) refuses an enum elsewhere (let,
for, arguments, casts) with "only inside an array literal". std: the `CompletionShell` loop in `cli/command.ok`; the
SameSite lists in cookie are not full enumerations and stay. Tests: analysis, LSP (hover and definition), `t/op/
enum-spread.ok` (19, 4 configs, imports by name and module), OCS `COLL.ENUM-SPREAD` (`L05.collections.enum-spread` +
five negatives with controls). Docs: Book 8.1, Bible 8.1 and A.4 (EN/RU), agents 4.

## #1603 — interval patterns for int, char and byte (2026-12-19; 0.11)

Parser: in a case pattern (`case_patterns`) a prefix `..b`/`..=b` (`open_below`) and a trailing `a..` before `:`, `{`,
`if`, `,`, `)` or `]` (`open_above`) build `ast::ExprKind::Interval { start, end: Option }`; both are `#[inline(never)]`
so the recursive `unary`/`binary` frames stay small. A closed `a..b` stays `Range`. Bare `..`, `a..=` and chains are
syntax errors. THIR `PatKind::Interval { lo, hi, inclusive }`, bounds folded to `Constant`s. Analysis:
`interval_pattern` (check/variants.rs) in the scalar `match_body` and in `payload_pattern`: subject int/char/byte
(`Variants::domain`), a closed range over any other subject returns `None` and stays `==`; bounds of the exact type via
`consts::constant_scalar` (the `const` evaluator); empty/reversed against the domain (`patterns::empty_in`). Constant
scalar value patterns (`case byte(127)`, named constants) are folded too, so coverage sees them. Coverage (patterns.rs):
`Pattern::Range` with inclusive `Bound`s, `Domain {Int, Byte, Char}` (char pieces skip the surrogates), `segments` cuts
the domain at the bounds (never enumerates), interval branches in `useful`/`missing`, `Builder::build_pieces` for the
variant tree. A value match with a gap names it through `scalar_missing` ("match over int does not cover 0"). Lowering:
`interval_test` (Ge, then Lt/Le, branch-joined) in `case_matches`; `Head::Range` in the tree switch. `StatusCode.class()`
uses intervals (std test over 100–599). Tests: patterns unit tests (5 new), analysis
`interval_patterns_are_checked_against_the_domain`, parser `a_case_pattern_takes_an_interval_with_one_bound`,
`t/op/interval-patterns.ok` (59, 4 configs), OCS `CTRL.MATCH-INTERVAL` (`L03.match.interval` + 8 negatives with
controls). Docs: Bible 9.4, 16, A.3 and Book 12.4, 24.1 (EN/RU), agents 5. Found on the way: #1614 (parser_robustness
overflows locally in debug, predates this).

## #1600 — spread in array literals (2026-12-18; 0.11)

THIR `ArrayPart::Spread(Expr)` (the expr is the `Unpack`). Analysis: `array_literal` (check/expr.rs) reads
`xs...` through `literal_spread`: a variadic local as is, any other operand with the literal's element type as a hint;
a string is refused with `s.characters()...`, other non-arrays with "Make an array of it first". The spread's element
type joins the literal's types unless it is `never`; at the end a spread of another element type is refused ("A spread
adds its elements as they are"), so nothing is boxed or converted. Constants (`check/consts.rs`) extend with the
elements; `literal_size` treats a spread as unknown; flow evaluates it as a value. Lowering (`body/collections.rs`): a
spread forces the builder path and becomes `BuilderAppend{builder, array}` in `array_literal`, `streamed_array` and the
guarded path (`array_part_into`). IR: `[0, xs..., 9]` is new, push, append, push, finish; `[0] + xs + [9]` makes three
arrays and a concat. The old L01 negative (array-literal spread) became `L01.gram.unpack.map-value-spread`. Tests:
analysis (`an_array_literal_spreads_arrays_of_its_element_type`), `t/op/array-spread.ok` (22, 4 configs), OCS
`COLL.ARRAY-SPREAD` (`L05.collections.array-spread` + four negatives with controls). Docs: Book 8.1 and 18.4, Bible
8.1 and A.4 (EN/RU), agents 4 (the #1569 paragraph moved out of the type table, which it had split).

## #1580 — regex cases in match (2026-12-18; 0.11)

Lexer: `m/` and `m{` right after `case` lex as a regex (`scan_token`). Parser: `case_pattern` takes a `Regex` token as
the whole pattern (only `if`, `:` or `{` may follow). Analysis: `match_body` sees a regex case (`Checker::regex_case`,
regex.rs), names the subject for the guards (`regex_case_subject`: a name is read again, anything else goes into a
hidden `$match{n}` local bound before the match, a non-string subject is refused) and turns each such case into a
wildcard pattern with the guard `subject =~ m/…/ && guard` (`regex_case_guard`, through `condition` and the new
`guard_block` of variants.rs); `g` and unnamed groups are refused there, their named groups poisoned. Nothing reaches
lowering: IR equals the explicit guarded match (name subject: identical; call subject: same instructions, one constant
reordered). Tests: parser, `regex_literals.rs` mistakes (every fix compiles), LSP hover/rename, `t/op/regex-case.ok`
(20, 4 configs, compared with explicit guards), OCS `CTRL.MATCH-REGEX-CASE` (`L03.match.regex-case` + six negatives
with controls), VS Code tokens. Docs: Book 6.1, Bible 6.11 (+ example 06-patterns) and grammar (EN/RU), agents 4.1.

## #1605 — let-else exits (2026-12-18; 0.11)

`ast::StmtKind::Let.exit` (a `Return`/`Next`/`Last` statement without condition). The parser opens
`Parser::let_exit = Some(depth + 1)` around the value of a `let`: at that depth only, `else` followed by
`next`/`last`/`return` (not by `(`, `.`, `::`) is left to the `let` (`let_exit_follows`, also in the index postfix),
and `let_exit_statement` reads it; anywhere else `fallback()` refuses it with a message pointing at the whole-`let`
form. Analysis: `variants.rs` `Fallback::{Value, Exit}`; an exit is checked as the standalone statement and becomes a
`Never` block in the `none` arm of `optional_fallback`, or the miss arm of `index()` for an index or key read. Nothing
reaches lowering: IR of `let n = m else next;` equals the explicit match. Tests: parser (statements and the updated
expression refusals), analysis, `t/op/let-exit.ok` (22, 4 configs), OCS `CTRL.LET-EXIT` (`L03.let.exit` + four
negatives with controls). Docs: Book 11.5, Bible 7.5 and grammar (EN/RU), agents 5 and grammar.

## #1607 — `.case` in match patterns (2026-12-18; 0.11, phase 1)

`ast::ExprKind::ImpliedCase(Name)`, parsed only while `Parser::case_patterns` is set (the patterns of a match case,
`stmt.rs` `case_pattern`); anywhere else `.name` is a syntax error, and `value()` refuses it if it ever reaches an
expression. `Checker::implied_case` (variants.rs) resolves it against the expected type only: the subject in
`case_pattern` and in the scalar path of `match_body`, a payload field's substituted type in `payload_pattern`. A
refused case pattern now poisons its names. IDE: `index.rs` `pattern` gives every case pattern (both spellings, any
depth) a symbol; `complete.rs` `Context::ImpliedCase` completes the subject's cases after `case .` and `case a, .`.
VS Code grammar colours `.case` after `case`, `(`, `,`. Tests: parser, analysis, IDE (hover, definition,
completion), `t/op/case-shorthand.ok` (20), OCS `CTRL.MATCH-IMPLIED-CASE` (`L03.match.implied-case` + four
negatives with controls). IR of `std/http/status.ok` with all 63 `case Status.` written `case .`: identical.
Not in phase 1 (owner): other typed contexts; nested-payload completion after `(.` is not offered.

## #1604 — `if let` (2026-12-18; 0.11)

`ast::IfStmt.binding` (the name); the parser takes `if let NAME =` before the condition of a statement `if` and of each
`else if`, and refuses the compact form, a type and expression position. `Checker::if_let` (analysis/check/variants.rs)
checks the source once, requires `Maybe` (EnumId 0) and builds a `MatchBody` with `Maybe.some(name)` → the block and
`Maybe.none` → the else (an `else if` wrapped in a block, or empty) for `variant_match`; nothing reaches lowering. `if`
over a `Maybe` gets a hint (analysis/check/regex.rs `condition`). Tests: parser, analysis, IDE hover, std_paths (`std`
reserved), `t/op/if-let.ok` (24), OCS contract `CTRL.IF-LET` with `L03.if-let.*` (one run, four negatives with
controls). IR of if-let and the equivalent match: identical before and after passes. Bible example 25-after uses it.

## #1590 — `GroupedRuns` / `GroupedRunsBy` in `collections/views` (2026-12-18; 0.11)

Both are `Iterating<@T>` over one hidden `GroupedRunsCursor<T, K>` (`GroupedRuns` keys by identity). A cursor finds
its run once (`once let`) with a `loop` over the successor `GroupedRunsScan` and hands the first item of the next run,
with its key, to the next cursor (`RunItem`), so nothing is read or keyed twice and no chain of runs is kept. Equality
is the runtime `==` of T or K, as in `Frequencies`. Tests: std test, `t/op/grouped-runs.ok` (21: exact read and key
counts for keys [1, 1, 2, 2, 3], a fenced and an endless source), OCS `L09.collections.grouped-runs`. 10⁵ items in
0.01 s for one run, runs of 10 or runs of 1.

## #1587 — `SplitWhile` in `collections/views` (2026-12-18; 0.11)

`SplitWhile<T>(origin:, condition:)`: `prefix() is @T`, `remainder() is Iterating<T>` (`CursorItems` over the saved
cursor). The search is a `loop` with the successor `SplitWhileScan.accepted(item)` (cursor and prefix), shared through
`once let` in a hidden `boundary()`. Each item is read once, the failing item's cursor is not advanced. Tests: std test,
`t/op/split-while.ok` (18: a fenced source, an endless tail, 10⁵-item prefix), OCS `L09.collections.split-while`.

## #1589 — `SplitFirst` / `SplitLast` in `strings/split` (2026-12-18; 0.11)

New module `std/strings/split.ok`: `left() is string`, `right() is Maybe<string>`; the position comes from `find` /
`find_last` once per object (`once let` in a hidden `position()`); an empty separator is `InvalidArgument`
("separator must not be empty"). `http/target` (origin-form query) and `http/cookie` (pairs, until #1747) use `SplitFirst`.
Tests: std tests, `t/op/split-first-last.ok` (14), new query tests in `http/target`, OCS `L09.strings.split-first-last`
(contract `STD.STRINGS.SPLIT`). Cost equals manual find + slice on 100,000-character texts.

## #1583 — `ExtremesBy` in `math/aggregate` (2026-12-18; 0.11)

`ExtremesBy<T, K: Comparing<K>>(origin:, key:)`: `minimum()`/`maximum()` give the first item of the least/greatest key.
A private `extreme(wanted)` folds with a `Ranked` (item and key) seed over `CursorItems`; one walk per call, n key calls,
n - 1 comparisons. Tests: std test, `t/op/extremes-by.ok` (18), OCS `L09.math.aggregates` (+3) and
`L09.math.extremes-by-incomparable-key` (reject). 10⁵ generated items: 0.01 s, 17 MB against 0.05 s, 24 MB for
`SortedBy(…).first()` + `.last()`.

## #1569 — guarded elements and entries of literals (2026-12-18; 0.11)

- AST `ExprKind::Guarded { value, guard }` (only as an array element; the parser builds it) and `MapEntry::guard`.
  THIR `ArrayPart::Guarded { guard, part }` and `thir::MapEntry { guard, key, value }`; `exprs()` gives the expressions
  in evaluation order for the walkers. Analysis: `condition()` per guard ("Element guard" / "Entry guard"), a scope of
  its own for the regex groups; the type comes from all parts; constant duplicate keys as before.
- Lowering (`collections.rs`): a literal with a guard goes through a builder; `guarded_part` branches like `if_expr`
  (snapshot/restore/join), the part's values in a scope of their own (`part_value`), the other way passes the builder
  on. Unguarded literals take the old path: IR of 85 examples and 76 t/ files is byte for byte the same.
- Maps use the new `mbuilder.insert` (IR `MapBuilderInsert`, opcode 165, SPB 21): fails on a key the builder has,
  naming the written entry. `std/http/routing.ok` `allowed()` uses guards.
- Tests: `t/op/literal-guard.ok` (21, also gc-stress and OKKAMA_VERIFY_OWNERSHIP), parser, fmt, analysis,
  regex_literals, maps_954_tests, mnemonics `guarded-map.spa`.
- #1608: the first `ArrayPart::exprs` was recursive and returned a `Vec`; inlined through `thir::each_child` into
  the walkers (`analysis::once`), it kept the fat-LTO release build of okkama_compiler busy past every CI timeout.
  Now a flat iterator (guards do not nest); release okkama-cli builds in 2.5 min again.

## #1574 — `Windowed<T>` in `collections/views` (2026-12-18; 0.11)

- `Windowed(origin: Iterating<T>, size: int) does Iterating<@T>`, next to `Chunked` and `Pairwise`. The cursor carries
  the window and a cursor past it; a step is `window.drop(1) + [next]`, so arrays share the common part.
- Measured (0.10.0 PGO, n = 10⁵): k = 2 like `Pairwise` (0.02 s), k = 64 0.02 s, k = 1000 0.07 s; recomputing each
  window from the source took 1.72 s at k = 1000. First window over 10⁶: reads k items. Keeping all 10⁵ windows of 64:
  84 MB, about one copy each; a window keeps nothing of the source.
- Tests: std test in views.ok, `t/op/windowed.ok` (16); example `collections/views` prints local peaks.

## #1566 — word lists `qw/…/` and `qw{…}` (2026-12-18; 0.11)

The lexer reads `qw/`/`qw{` (as it reads `qr`) into `TokenKind::WordList` with `TokenValue::Words`; the parser makes
`ExprKind::WordList`, and analysis checks it as the array literal of its words with the target `@string`
(`check/expr.rs::word_list`), so lowering sees an ordinary array. fmt prints the literal as written. Lints
`word-list-comma` and `word-list-quotes` in `ide/lint.rs`. VS Code highlights it (extension 0.14.0, unreleased).
Tests: t/op/word-list.ok (16), lexer, fmt, analysis, ide; tokenization.cjs. The playground still colours `qw` as a
name and a division: the site update goes with 0.12.0.

## #1576 — a guarded `for` (2026-12-18; 0.11)

`StmtKind::For.guard` holds `for s -> x if c { … }`. Analysis checks it as `for s -> x { if c { … } }` (the `if` is
built in `check/stmt.rs`), so types, regex groups, `next`/`last` and every later stage need nothing new;
`Checker.for_guard` only makes its type error say `For guard`. The AST walkers that see source expressions
(`limits.rs`, `std_paths.rs`, fmt, printer) walk the guard. Tests: t/op/loop-guard.ok (15, three configs), parser,
analysis, regex_literals; Bible 9.5, grammar, `docs/agents/language.md`.

## #1567 — shorthand named arguments `:name` (2026-12-18; 0.11)

`Argument.shorthand` marks `:name`, which the parser expands into `name: name` (label and value share the identifier's
span), so analysis, lowering and codegen see the long form. fmt prints `:name` back; `ide::rename_edit` writes the
label out when a renamed local is a shorthand (`name: new`). Tests: t/op/call-shorthand.ok, parser, fmt and ide tests;
Bible 13.2 and grammar, `docs/agents/language.md`.

## Early micro A/B for 0.12.0 (2026-12-18)

v0.10.0 (Rust 1.97.1) against develop ff0492e7d (Rust 1.100.1), A1 B1 B2 A2, 68 cells: geomean −1.2% over the 26 fully
VALID pairs; report `okkama-docs/benchmarks/reports/2026-12-18-v0.12.0-pre/micro.html`. `int-big` −20%, `map-miss` +20% and
`map-merge-overlap` +11% are the depth in the VM thread's stack, not code (#1565: same IR, same speed under `--stacks` at most
depths). The final report on the release candidate runs these cells of the candidate under `--stacks`; the base toolchains
stay in `okkama-work/tc-0120-base-s{1,2}`.

## #1563 — the playground's regex colours and quick fix (2026-12-18; 0.11)

`commands::Finding` keeps the diagnostic's `fix`; `okkama-wasm` puts it into each diagnostic as `fix: {span, range, text}`
or `null`. The site's part (colours of regex literals in the editor and the Book, the button that applies `fix`) is on the
site's branch `site/regex-1563` and waits for 0.12.0 and the owner's OK.

## #1561, #1564 — matches of a regex without handles (2026-12-18; 0.11)

`RegexQueryState` and `RegexMatchState` are cells of the core heap (`host/native_regex/cell.rs`); see decisions.md. 40,000
matches, M2 Max, ms (before → after, Perl 5.42.2): numbered group 24 → 11.6 (6.2), named 24 → 12.8 (15.9), `\w+` × 80,000
38 → 16.7 (9.5), `Regex.parts` 28 → 13.7 (1.4), one group by `=~` 9.0 → 5.4 (6.9). #1564: walks over a text that is not
ASCII were quadratic. Left: a third of a walk is the calls of natives, about 12 ns each.

## #1537 — the walk of a deep stack asks for memory ahead (2026-12-17; 0.11)

`Jit::frame_roots` prefetches eight frames up by the distance of the last two. `http2-receiving-bodies`, N = 10⁶, M2 Max: 330 → 180 ms
with the tier, 171 → 173 without (its frame size was already a lucky one). Not done: a watermark over unchanged frames.

## #1172 — Rust 1.100.1 (2026-12-17; 0.11)

Pins: `tools/release-toolchain.txt`, `rust-version`, `tools/docker/Dockerfile`. The version of letter case is tested in
`t/op/string.ok`. The call inventory below (feature/1172) is of the preparation.

## #1549 — the stack shift of the micro A/B (2026-12-17; 0.11)

`sparrow-core/src/stack_shift.rs` runs the VM thread's body deeper by `SPARROW_CORE_STACK_SHIFT` bytes; `run.py --stacks`
and `report.py` use it. A cell is `VALID` by the runs of one layout, `layout_sensitive` by the spread between them.

## #1546, #1560, #1562 — regexes in the language (2026-12-17; 0.11)

Done: the engine (`host/native_regex/machine.rs`, dialect in `regex_dialect.rs`) and the syntax with its errors:
`syntax/regex.rs` (a literal and its refusals), `syntax/regex/explain.rs` (texts), `analysis/check/regex.rs` (types, groups),
`analysis/check/regex/habits.rs` (habits of other languages). `Error.fix` and `ide::Diagnostic.fix` carry a replacement;
`okkama lsp` gives it as a quick fix. Tests: `tests/regex_literals.rs`, `t/lang/regex.ok`, cases `gram.regex.*` and
`regex.*`. The extension is 0.14.0 (grammar `#regexes`).
Against Perl: seven of eight programs are faster, a walk by `g` with numbered groups is 1.8 times slower (#1561). The site
(colours, a fix button) is #1563. Later: regexes in `case`, `text =~ pattern`, lookahead.

## #1558 — feature/1558 (2026-12-17; 0.11)

Packages `linux-aarch64` (packages.yml) and the CLI image for linux/arm64 next to amd64 (image.yml: jobs pin, build,
publish, verify; Dockerfile stages `archive-amd64`/`archive-arm64`; `PLATFORM=` for smoke.sh). The first stable release with
them is the next one; nightlies have the packages from the merge on.

## #1545 — explained, no code changed (2026-12-17; 0.11)

The `alloc` kernel of bench/loops resonates with the collection threshold; see decisions.md and bench/loops/README.md. The
collector's side is #1559.

## #1170, #1557 — merged 48fa72e5e (2026-12-17; 0.11)

`host/path_syntax.rs` works without regular expressions; `host/path_regex.rs` is gone. The old version is
`host/path_syntax/oracle.rs`, compiled only for `path_syntax/tests.rs`, which compares the two on every short text;
fancy-regex is a dev-dependency. #1557: `/..` and a line break is a name. The rest of #1170 (one crypto provider, Brotli) is
not done for size, see decisions.md.

## #1553, #1554, #1555, #1556 — merged 229acc828 (2026-12-17; 0.11)

The checker's expected type has a strength: `Expected::{Free, Required, Hint}` in `analysis/check/expected.rs`. Hints come
from a `...string` tail, the two arguments of `rat` and a `reduce` seed under `any`. `infer_with` (generics.rs) skips the
textual tail once the target made `T` = string, and a refused constructor gives no types. Cases: `variadic.string-tail-*`,
`rat.byte-computed-in-place`, `any.target-*`, `variadic-ctor.*`. Astra's notes: okkama-docs/docs/design/expected-type-1553-astra.md
and any-generic-tail-1555-1556-astra.md.

## #1453 — merged af36b75e4 (2026-12-17; 0.9)

Removed `SPARROW_CORE_CHEAP_CODEGEN`, `SPARROW_CORE_REUSE_CONTEXTS` and `SPARROW_CORE_CODE_BATCH` with their code in
`jit.rs`, `jit/background.rs` and `code_memory.rs` (`Meter` became `Committed`) and their tests (`jit/batch_tests.rs`).
`bench/jit-pages/pages.py` prints one row per program and has no `--batch`.

## #1500 — feature/1500 (2026-12-16; base develop, 0.9)

New crate `okkama-build-info`: its build.rs records commit, tree, profile, PGO and rustc; `okkama`, `sparrow` and `blade`
print them by `--version`, the version alone by `-v`. `okkama --version` adds the std digest (okkama-cli/src/version.rs).
packages.yml checks the three binaries of every package against the commit.

## #1450 — merged af2b86d2f (2026-12-16; 0.9)

Faster checks, the owner's four points: `differ.py` fails on a timeout and asks the listed servers once; the cargo
profile `checked` for conformance, the corpora, GC stress and the Wave's compiler and CLI tests; no separate debug part
in the Wave; the gate in three parallel parts (`gate.sh --part`). Note: okkama-docs/docs/design/ci-1450.md.

## #1510 — merged 0f9391b8d (2026-12-16; 0.9)

A transaction mode on `SqliteAcquiring` and `SqliteConnector`, kept by `SqliteConnection`. Tests in std/db/sqlite.ok: the
lock at BEGIN, a refused BEGIN, a cancelled wait, the lease back in the pool.

## #1512 — merged 0f9391b8d (2026-12-16; 0.9)

`RouteChain` in std/web/routing.ok replaces the `@ExceptionScope` of `WebRouting.routes`; `ExceptionReplies` asks the
outer scopes. Tests in routing.ok, Bible 24.7.

## #1540 — fix/vscode-identity (2026-12-16; base release/084)

Extension 0.13.1, publisher `Okkama-lang` in the manifest, the checker, the docs. When `local.okkama-vscode` is
installed the new copy does not start (both register `okkama.restartServer`) and offers to uninstall it; `make vscode`
removes it. The owner uploaded 0.13.1 to the Marketplace by hand.

## #1542 — marketplace.yml (2026-12-16; base release/084)

packages.yml starts marketplace.yml after a stable tag's release; it publishes that release's VSIX with
`vsce publish --oidc`. Needs the publisher's Trusted Publishing policy (owner) and the file on `main` (the
default branch) to be dispatched, which the release's merge gives. Not yet run for real: the first time is 0.8.4. Left: Open VSX.

## #1538 — fix/1538-repl-08 (2026-12-16; base main v0.8.3, for 0.8.4)

The REPL's module header has no version (`module repl;`), so a cell compiles in a Blade project. `FileLoader::files`
records the file of each module read, and a carried type is imported by its file when the module's name does not lead
there. Backport of the 0.9 fix without folder imports (#1534).

## #1534, #1538 — feature/1534 (2026-12-16; on feature/1499, 0.9)

Folder imports and the REPL in a Blade project. Contract MOD.FOLDER with the cases `L06.folder.*`; compiler tests
`imports.rs`, IDE test, Blade stamp test, REPL test. Bible 19.2 and A.2, Book 26, agent reference 2.

## #1499 — feature/1499 (2026-12-16; on feature/1507, 0.9)

Async anonymous actions: parser, formatter, printer (`is_async`), checker, lowering. No engine change. Cases
`L08.anonymous.async`, `L08.anonymous.await-in-sync-rejected` (and control) replace `L03.anonymous.async-rejected`.
Bible 18.7, 20.11, A.4; Book 18.5. `examples/bible` copied again from the Bible (it lagged by 17 files).

## #1507 — feature/1507 (2026-12-16; on feature/wave-1216, 0.9)

Typed failures of process workers: `worker_wire.rs` writes and reads the reply, `Runtime::run_to_stop` gives the failure
value of a run. OCS `L08.spawn.worker-failures`, playground `workers/errors.ok`; Bible 21.5.1, OkkamaBook 31.5.1.

## #1536 — feature/1536 (2026-12-16; on feature/1535, 0.9)

Chained comparisons: the direction check in the parser's `binary`, the meaning in `check/expr.rs::comparison_chain`. OCS
`L03.compare.chain`, `L01.gram.precedence.chained-comparison`; Bible 9.3 and A.4, OkkamaBook, agents/language.md.

## #1535 — feature/1535 (2026-12-16; base develop, 0.9)

A postfix `if` on the three assignments (`name = v`, `self.name = v`, `^name = v`): `condition` on their AST nodes, the
checker's `assignment` inside the existing `guarded`, so lowering and flow see a `Guarded` as for any statement. `let`
refuses it with its own message. OCS `L03.assign.postfix-if`; Bible 9.6, 9.7 and A.3, OkkamaBook, agents/language.md.

## #1533 — feature/1533 (2026-12-16; stacked on feature/1522)

`HttpServerPeer.close()` reports `ExchangeEnd.shutdown` before it cancels the peer's work; for HTTP/2 it closes the
peer's `Http2ServerSession` first, whose `close()` tells every active stream (`Http2ServerState.stop`). Request logs:
info, `end=shutdown`, no cause. Tests: std/http/server.ok (both protocols), okkama-cli `signals` (every way).

## #1522 — feature/1522 (2026-12-16; base develop)

A cancelled SQLite operation stops waiting for a lock: `native_sqlite.rs` installs its own busy handler
(`wait_for_lock`, SQLite's pauses, a condition variable in `Shared`) instead of `sqlite3_busy_timeout`. Operations are
numbered (`Shared::submit`, `cancel`), so a cancellation before the worker starts is kept and a late one cancels nothing.
Unit test `sqlite_cancellation_ends_the_wait_for_a_lock`, OCS case `L11.sqlite.cancel-lock-wait` (62 s before the fix).

## Release 0.8.3 (2026-12-16) — released, v0.8.3 = 823d5144360f (PR #1523), merged into develop

The third fixes-only release of the stable line: #1514 (a cap costs what accessors cost), #1511 (concurrent cold start
of a WAL database), #1501 (install.sh removes the native library of 0.5.8 and older), #1521 (compiler panic on a
repeated enum case, found by Fuzz), #1530 (the same of an enum declared twice), #1531 (internal error on an
operand that panics). Found on the way: #1522 (cancelling a SQLite lock wait), 0.9.

## #1514 — feature/1514 (2026-12-16; base release/083)

Pass `caps` (ir/caps.rs, before `inline`): a `call.cap` of a cap made in the same function is the direct call of its
projection on the value the cap was made from. The JIT compiles the remaining `call.cap` through `Emitter::static_call`,
as any static call (accessor load, inline, call). Reproducer 2.13–2.16x → 0.98–1.02x of the accessor form; a cap passed
as a parameter about 1.05x. Micro pair `cap-read`/`accessor-read`.

## #1511 — feature/1511 (2026-12-16; base release/083)

`Engine::entered_wal` (native_sqlite.rs) repeats `PRAGMA journal_mode=wal` while it answers busy, within the busy
timeout; the failure reproduced in the first round of 8 connections before the fix. Only for wal: another explicit mode
fails while a connection holds the file, and waiting would not help.

## #1501 — feature/1501 (2026-12-16; base release/083)

install.sh removes by name what install.sh 0.1.0–0.5.8 put into lib/okkama/native (checked tag by tag; nothing reads it
since 0.6.0); tests in tools/test_install.py (stub binaries, temporary prefixes). The archive's installer replaces
lib/okkama whole, so it never left the file.

## #1531 — feature/1531 (2026-12-16; base release/083)

Local Fuzz: `binary_values_selected` gave `Unreachable` for a diverging operand, which lowering refuses as an internal
error. Now a diverged `Binary` with both operands: lowering stops at the one that does not return.

## #1530 — feature/1530 (2026-12-16; base release/083)

Fuzz on the release branch: the second declaration of an enum, refused at registration, replaced the payloads of the
first in `collect_enum_payloads` (objects, roles and natives already compared the declarations). Once per enum now.

## #1521 — feature/1521 (2026-12-16, ready; base main v0.8.2)

Compiler panic found by the scheduled Fuzz (red on main since 2026-12-13): a repeated enum case left `EnumInfo::cases`
shorter than `payloads`. `collect_enum_payloads` now keeps them parallel. Goes to develop with the merge of main.

## Epic #1524: loops, branches and role calls close to Go — feature/1525 (2026-12-16)

Owner (2026-12-16): base things must be fast; an immutable number is checked once, at birth; all of it in 0.9. Design
review by Fable (report in okkama-docs/runtime/loops-vs-go-2026-12-16/). Done: #1525 (range loops and array reads in
small-int versions), #1526 (one branch a turn, range facts, header read once). #1528 (role methods inlined;
08-roles steady −30%, cold −20%). #1527 part one (merged: builders, objects and inlined calls in small-int
versions; map 2.5 → 1.2 ns, filter 2.6 → 1.4, role 3.4 → 1.9; 08-roles steady −16% more, 06-collections −4%).
#1527 part two (merged): a recursive function calls its own code directly (fib 1.34 → 1.20); a small-int version
of `fib` gave 3% more and was dropped, so `Entry::Resume(pc)` is not needed. #1532 (merged): vendored
`cranelift-codegen`, SP moves once per prologue and epilogue on arm64 (09-closures −17% steady).
Benchmark: `bench/loops` (README has the numbers). #1529 (merged): early sealing is the default
(06-collections −15% steady). Known cost: a trie that flattens in the middle of one call keeps going through the
helper until that call ends.

## #1515 tier (#1516–#1520) — done 2026-12-16, in develop (dfc61727a), the default for every run

Worktree f1517, target t-1517. Epic #1515 (owner, 2026-12-15): start in the interpreter, compile hot code; sub-issues #1516
(switch), #1517 (closures), #1518 (correctness), #1519 (thresholds, ladder, default). `SPARROW_CORE_TIER=CALLS,EDGES`, off by
default; working value 50,5000. Fable's prototype made a per-runtime setting (`Engine::Tiered`, `Interp::tier`,
`Jit.cold.tiered`). #1517: `Runtime::closure_target` counts closure calls, compiles the closure entry and records it in
closures made before it. Found by running the two-engine tests tiered and fixed: an activation recorded twice in a trace
after it moved to compiled code (async resumption, OSR); counters not grown by a session's extension.
Non-PGO, against develop: 09-closures cold 27.7 → 21.9 ms (prototype 36.9), steady −16%; owner's script 6.95 → 3.76, CLI
fixture 33.7 → 6.1, n = 100 000 +7%; no ladder program over +0.4% cold. Switch off: instructions within 0.1% on the ladder.
Tiered `2,2`: OCS 1845/1845, t/ 51 363 checks with and without GC stress, examples 78, 751 crate unit tests; `50,5000`: micro
779 programs. Off: OCS 1845/1845.
#1519, the two steady losses explained: 11-ownership was still warming up in the N = 4..12 window (warm, N = 40..100:
instructions −0.4%, time +0.7%; late iterations over 13 code placements −0.9%); 06-collections is code placement (the warm
time alternates between 5.63 and 5.77 ms with the 64-byte phase of `SPARROW_CORE_CODE_SHIFT`, the JIT the other way round;
both phases weighted equally +0.7%), instructions +0.2%. Measure steady on N = 40..100 (`steady-warm.py`, `late.py`).
#1520 (found on the way, fixed here): an interpreted activation kept its dead registers' values alive for the whole run
(a table `main` was done with: 154 MB, JIT 88; now 88, also async and handed over as an argument). 06's higher peak (26-28
MB, JIT 21) is not that: it levels off after 4 iterations and moves both ways with the thresholds (when collections fall).
After #1520, tiered `2,2`: OCS 1845/1845 also under GC stress, t/, examples, micro; 753 crate unit tests; cold ladder same.
#1516 finished (2026-12-16): the JIT's entries are one type, `jit::Entry` {Body, Closure(captures), Osr(header)}, with one
table (`Jit::entries`); an OSR entry no longer counts a step of its own (the back edge was one): a step budget stopped one
step early. The Wave runs conformance and the corpora on `sparrow-tier` (`2,2`), t/ also under GC stress; `tools/t/run.py`
has the configurations `sparrow-tier` and `sparrow-tier-gc-stress`. Design document updated (as built).
#1518 (2026-12-16): Wave 49626388533 ran OCS 1845/1845 on all three engines on Linux x86_64 and Miri was green; its failures
were a helper the runtime list did not see (`call_cold`), the t/ time limit under tiered GC stress, and a Bible example
replaced by #1494. Locally tiered `2,2`: okkama-cli 707 tests but three that ask for JIT-only facts, blade, sessions. A
recursion alternating between both engines returns and overflows as one stack (about 1.5 KB of machine stack a pair,
optimized). The Wave has a part `tier` (command line, extension under GC stress).
Under the tier, `--stats` allocation sites and devtrace counters do not count interpreted code: note for #1519.
#1518 done: Wave 49699268859 green on Linux arm64 (runtime, command line, tiered command line, conformance and corpora on
`sparrow` and `sparrow-tier`); the Wave keeps these jobs.
#1519 (feature/1518): the tier is the default at 50,5000, hot code is made on a worker while the interpreter goes on.
Non-PGO, JIT from the start / tier, cold ms: hello 4.47 / 3.46, CLI 33.1 / 5.81, sum 6.79 / 3.67, n = 100 000 5.37 / 5.88,
08-roles 16.7 / 17.4, 06 and 04 level, the other ladder programs 4-20% faster; warm -2.8%..+2.1%, instructions level or fewer.
Steady speed of loops that run once (micro programs, all of them such loops): some were 12-146% slower when entered from the
interpreter (no small-int version, constants unknown). Fixed both; `lang.match` (+8%, 0.4 ns) and `lang.byte` (+5%, 0.15 ns)
remain, register allocation. Measured by `steady_all.py` (one binary, `SPARROW_CORE_TIER=0` against the default).
Benchmarks: okkama-work/tier-prototype (`ab.py`, `steady.py`, `instr.py`).

## Research: a tiny script against Perl (2026-12-15) — no code changed

Owner's question: two-pointer pair search on 6 elements + `debug/dumper`, `time sparrow` about equal to Perl. M2 Max, PGO
0.9.0-dev 9e613b87a, perl 5.42.2, medians of interleaved runs. Sparrow 6.7–7.0 ms, interpreter 3.8–4.0, Perl 8.1 (without
the dumper 5.0 / 3.5 / 4.15); `okkama sum.ok` from source 10.3. `--stats` (no background codegen): compile 5.08 of 5.54 ms,
Dumper 2.61, main 0.84, Sum.search 0.66, Stdout.writeln 0.62. Process start: `sparrow --version` 2.8, `perl -v` 2.7, own
minimal C binary 1.6. Crossover (one search over n elements): JIT overtakes the interpreter between n = 10 000 and 30 000;
at 100 000: JIT 5.8, interpreter 10.6, Perl 24.4 ms. Existing switches give at most 5% (CHEAP_CODEGEN=300); CODE_BATCH=page
is 30% slower. Lever: the tier of #1404 (`okkama-docs/docs/design/1404-tier-design.md`); no open ticket carries it yet.

## Release 0.8.2 (2026-12-14) — release/082

Fixes of the stable line found by Renewal, RoomBook and TaskRunner: #1506 (Future.cancel() binding ICE → void),
#1497 (ISO/RFC 3339 errors), #1509 (listen() drain deadline, logged Cancelled after main), #1503 (exception scope
inside its level's Arounds; cross-level follow-up #1512 in 0.9), #1505 A (SqliteJournal.default_mode keeps WAL;
SQLite concurrency docs), #1498 (authorizer docs), #1504 (web docs), #1508 (FileEntry.stat follows links). Local:
OCS 1844/1844 on both engines, crate tests incl. signals, t/, examples, micro, std tests, docs, Bible rebuilt.

## #1505 workstream A + #1498 — feature/1505 (2026-12-14, ready for review; base release/082)

Worktree f1505, target t-1505. All five RoomBook observations reproduced on the tree (DbBusy on a shared connection,
waiting within the busy timeout without blocking tasks, immediate refusal of a read-to-write upgrade, SQLITE_517 on a
stale WAL snapshot, DEFERRED pooled transactions, default_mode leaving WAL). default_mode fixed to set no journal mode
(std/db/sqlite.ok + native_sqlite.rs). Docs: db/sqlite module and declarations, DbBusy (db/error), db/pool
"Transactions". Tests: 5 inline tests in std/db/sqlite.ok, native `sqlite_default_journal_keeps_the_mode_of_the_file`,
OCS `L11.sqlite.default-journal-keeps-wal`. #1498: the authorizer's refusals and their alternatives documented in
db/sqlite, inline test. Pooled IMMEDIATE transactions → #1510 (0.9).

## Release 0.8.1 (2026-12-13) — release/081

The first fixes-only release of the stable line (#1493: 0.8.x on main, unstable 0.9 on develop). Fixes #1481
(CancellationToken built directly), #1485 (REPL stub line), #1486 (build -o DIR/), #1487 (comments), #1488 (compact
case with an exit), #1489 (#[cold]), #1490 (trace line cut), #1492 (--stats hinted room); #1310 was already fixed in
0.7.3. Docs: SDK 0.1.1 on crates.io, CHANGELOG 0.8.0 wording, Bible §16 (compact case), Book (trace cut). Local: OCS
1843/1843 on both engines, t/, examples, micro, std tests, docs checks, Bible rebuilt.

## #1503 — feature/1503 (2026-12-14, ready for review; base release/082 = main d65cba2df)

Worktree f1503, target t-1503. std/web/routing.ok: at each level (table, Scope) the level's exception scope now
stands inside its Arounds (`WebRouteTable.routes`, `Scope.routes`), so a table scope sees exceptions even with an
Around in the table; levels still nest outer before inner. Module header, `Surrounding` doc, Bible §24.6–24.7 EN/RU
rewritten; three inline tests. Left for the owner: an Around of an inner level still answers before an outer level's
scope (decisions.md, #1503).

## #1509 — feature/1509 (2026-12-14, ready for review; base release/082 = main d65cba2df)

Worktree f1509, target t-1509. `WebApplication.listen()` returns when the SIGTERM drain runs out of its 10 seconds
with a request still in flight, with or without a logger (std/web/app.ok only). Two causes:
`AppStopping.drained` let `TimedOut` from `server.drain(limit:)` (ServerDrain's `Within`) reach `close()`'s
`draining.wait()`, out of `listen()`; and `WebApplication.handling` (logger on) rethrew the cut-off handler's
`Cancelled` by value (`throw failure`), a new thrown failure, not a cancellation: the peer's own await ended as its
cancellation, nobody received the handler's failure, and the end of the program reported it (exit 1). Now
`catch e is TimedOut {}` in `drained` and a bare `throw;`. `HttpServer.drain(limit:)` still throws `TimedOut`
(public contract unchanged). Tests: okkama-cli tests/signals.rs + tests/signals/drain.ok (nothing in flight,
finished during the drain, cut off at the deadline; source and bytecode, JIT and interpreter, with and without
the logger). No OCS case: the behaviour needs a process signal.

## #1481 — feature/1481 (2026-12-13, ready for review; base release/081 = main 8ff446cee)

Worktree f1481, target t-1481. `CancellationToken()` built directly no longer fails the run: the runtime's `TokenNew`
gives it its own request nobody holds (sparrow-core intrinsics.rs, as `CancellationNew`), so it is never requested,
as its `//` docs say. Tests: std inline test, OCS `L08.cancellation.direct-token`, okkama-cli
tests/cancellation_token.rs; `async/cancellation/CancellationToken` left the uncovered allow-list.

## #1478 batch A — feature/1478-a (2026-12-12, ready for review; base release/080)

Worktree p-080-1478a, target t-080-1478a. Inline tests for std/async, fs, io, os, regex, terminal, web and net (all
public objects named by a test of their own module), and part of db (value, statement, wire, sqlite, postgres
credentials and TCP transport). New `tools/std/uncovered.py` (`--check` in tools/test-python.sh, unit test beside it,
temporary allow-list `tools/std/uncovered-allow.txt`): 747 uncovered public objects before, 607 after (186 -> 47 in
the batch's families). Left: 46 db objects (roles and pool/postgres/prepared/query/row/read need a fake connection:
db/sqlite imports every db module, so tests there would cycle) and async/cancellation/CancellationToken (a direct
construction is a runtime panic, not catchable).

## Release 0.8.0 (2026-12-12) — release/080

The first stable release (owner: even minor = stable, odd = development; the runtime is Sparrow Tweed). Code = 0.7.10 plus the fixes #1470–#1479, #1482;
documentation only: new README (+ docs/install.md, docs/tour.md, CONTRIBUTING.md), the Book, Bible and Sparrow Book EN/RU
checked against the code with audit ledgers, docs/tools/ checkers, reference docs. Devil books synced locally (#1429, private).
Published 2026-12-12: v0.8.0 = ce4617c1d (PR #1469), Packages 49010164620 (22 assets, Latest), image
ghcr.io/okkama-lang/okkama:0.8.0 (run 49017817127, `--version` = okkama 0.8.0); develop = be244934a. Late fixes from
the book checks: #1470–#1479, #1482 (fuzz lock). Site (#1430): branch feat/home-080 in okkama-site, all v0.8.0 download
links exist, VSIX sha256 matches, Dev Stack Dockerfile built on the real 0.8.0 image and runs the page's main.ok; the
merge into the site's develop (= production) waits for the owner's review.
SDK 0.1.1 on crates.io (2026-12-13, owner-run publish-sdk.sh from v0.8.0; registry-only smoke green). Site PR
Okkama-lang/okkama-lang.github.io#25 merged with the owner-approved homepage text (live pages checked); #1430 closed.
README front door: PR #1483 (docs only, into main, CI green, waits for the owner; #1484). Devil books synced to v0.8.0
locally (private): refcheck.py, three area passes, new Codex Gigas VI.0 (anatomy of values), AUDIT-0.8.0 per book,
PDFs rebuilt; findings #1485–#1492 in Hotfixes TBD. Then an independent proofreading of every chapter
(workflow, Sonnet low effort, ≈18k claims): 459 discrepancies, 431 fixed, 39 rejected, no code defects; hello-world
path re-taken on 0.8.0; PDFs rebuilt again (Codex Gigas 5791 pages); the 0-7 machine-code example replaced with one that 0.8.0 does not fold.
Next: the «парадный» run; owner decisions on #1483 merge, #1491, #1466 item 4.

## #1470 — feature/1470 (2026-12-12, ready for review; base release/080 6fc8babae)

Worktree p-080-1470, target t-080-1470. Rules in decisions.md (top).
- Bounds failures name the index and the length on both engines and every path (JIT helper `index_trap`, the
  interpreter's cold `index_trap`, `removed`/`replaced` in ops.rs, okkama-runtime-core `ops::array_get`):
  `Array index out of bounds: index 5, length 1`; one text, `failure::array_index_message`. The check is unchanged;
  only the failure path formats (a big index is named whole).
- The uncaught report cuts each message at `failure::REPORT_TEXT_LIMIT` = 4096 characters with
  `… (N more characters)` (`report_text`), in the printed report and in `Uncaught::message` alike; test reports and
  workers get it through `describe`. The program's own `text()` is never cut.
- `trap` helper coverage moved to tests/helpers/trap.ok (a failed `confirm`). Book §14.4 EN/RU and Bible 10.4 EN/RU
  quote the forms; book_diagnostics.py has both 14.4 cases.

## #1471 — feature/1471 (2026-12-12, ready for review; base release/080 6fc8babae)

Worktree p-080-1471, target t-080-1471. Rules in decisions.md (top).
- Parser: `none` is refused with "Null/none/nil values are not part of Okkama v1.0 syntax." at the `none` token in every
  binding position (parameters, grouped parameters, anonymous-action parameters, closure bindings, `let`, `for`,
  `catch`, `const`, import alias, rebind, pattern bindings). `consume_identifier` no longer takes `none`;
  `consume_member_identifier` keeps it for member declarations (enum cases, `has` fields, `^field`, `O(:field)`).
- Rebind (`field_bind`) takes `consume_binding_name`: `let Value = …; Value = Value.next();` compiles.
- Bible A.1/A.3 EN/RU: `rebind = BINDING …`, the `none` note names member and binding positions.
- Tests: parser_statements (`none_is_refused_in_every_binding_position`, `rebinding_accepts_every_binding_name`),
  analysis (`a_rebind_takes_every_name_a_binding_takes`); OCS `L01.lex.removed.none-parameter` (+ control),
  `L04.rebind.uppercase-local`. Corpus scan: no `none` binding in std/examples/t/conformance/Bible examples.
- #1472 (same branch, own commit): `self.none = …` parses as a field bind (`is_member_field_bind` takes a `none` field;
  `self.` uses `consume_member_identifier`); `^none = …` already parsed. Tests: parser_statements, analysis; OCS
  `L04.field.named-none` (OBJ.FIELDS boundary, SUCC.DECL normal).

## #1474 and #1476 — feature/1474 (2026-12-12, ready for review; base release/080 6fc8babae)

Worktree p-080-1474, target t-080-1474. Rules in decisions.md (top).
- #1474: `Rat::to_float` (okkama-runtime-core rat.rs, the one path of `x.float()`, `float(x)`, the cvt on both
  engines and constant folding) rounds the exact fraction once to binary64, ties to even: big-int quotient with
  55–56 bits plus a sticky bit, subnormals at 2⁻¹⁰⁷⁴, a signed zero below half of it, the existing error at or past
  f64::MAX + half ulp; |n|, d ≤ 2⁵³ take the IEEE quotient. Unit tests: ticket value, ties near 1 and below a
  power of two, subnormals, the carry into the smallest normal, the overflow midpoint; differential against
  Rust's f64 parse (4000 decimals), exact float midpoints ±2⁻¹²⁰⁰, and a big-int nearest check on random big
  fractions. t/op/rat-edges.ok; OCS L02.cast.rat-float-nearest, L02.cast.rat-float-overflow-fails. Bible 5.7.
- #1476: verified by running (debug and release, JIT and SPARROW_CORE_INTERPRET=1): `[n: 1]` with
  `Node() { link = Link.via(self); }` never ended (killed at 20 s, constant memory: the pending stack held one
  object). `==` already ended (visited pairs), true for two such nodes. Fix in sparrow-core ops.rs: the key check
  walks plainly up to 4096 objects, then again keeping the path, and refuses an object that holds itself
  (`map key must be a finite value: …`); a lookup (`m[k] else d`, `has`) answers absent. Unit test in
  key_depth_tests.rs (self, two-object, cycle under a 100000 chain, shared deep DAG accepted); t/lang/
  self-holding-keys.ok; OCS L05.map.key-holds-itself-fails. Bible 16.9 EN/RU.

## #1473, #1475, #1477 and lower-case cap names — feature/1473 (2026-12-12, ready for review; base release/080 7d400d39a)

Worktree p-080-1473, target t-080-1473. Rules in decisions.md (top).
- #1473: the boundary obligation is a flag of the action type (`ActionTy::written`), so an untyped alias, an
  element, a branch or a generic result of an untyped bound action is refused when called; a typed `let`,
  parameter, field, result or element type is the boundary.
- #1475: `call.role` and `call.fn` check an unfinished receiver before their arguments (intrinsics
  `okkama.object.ready`, `okkama.closure.ready` in sparrow-core); emitted only where an object with `$pending` can
  be reached, so programs without one (all of examples/) are unchanged.
- #1477: classified clear by #215's ruling ("exactly matching right operand type"); a right operand wrapped into a
  role, narrowed or boxed into `any` is refused. Book 22.3 (EN, RU), Bible 14.7 and 18.5 (EN, RU), agents 3.5.
- OCS: L03.bound.untyped-alias/element-call-rejected (+ controls), L04.invariant.escaped-self-{role,bound}-call-
  before-arguments, L04.operators.right-operand-{role-wrap,any-box}-rejected (+ controls), L04.caps.lowercase-name.
- Corpus scan (std, examples, Bible examples, bench, compiler corpus): nothing relied on the old behaviour; only the
  intended 18-bound-rejected example is refused, as before.

## Release 0.7.10 (2026-12-12) — release/0710

The last engineering release before 0.8.0 (the first stable). Runtime and performance board (#457, #1173, #1183–#1186,
#1222, #1289, #1300, #1321, #1396, #1404, #1442–#1448, #7 investigation, #1182 behind SEAL=early), CI timeouts and GC
stress split (#1449), and the fixes found while the books were synced for 0.8.0 (#1454–#1467). Micro A/B against 0.7.9:
geomean −0.25%; map-literal-12 stack placement → #1452; switch defaults → #1453; toolchain A/B → #1172 (Hotfixes TBD).
Version 0.7.10; Bible rebuilt with okkama 0.7.10. Next: 0.8.0 from docs/readme-080 (documentation only).

## #1467 — feature/1467 (2026-12-12, ready for review; base release/0710 b1ad20e47)

Worktree p-0710-1467, target t-0710-1467. Rules in decisions.md (top).
- `okkama ext declare` refuses `any` exports (sparrow-core ext.rs, `ext_declare_refuses_any`); docs/extensions.md.
- Non-UTF-8 environment variables are left out of the program's snapshot, never a panic; an unreadable switch is its
  #1205 error (okkama-runtime-core host.rs unit test; okkama-cli env_switches `invalid_utf8_in_the_environment_never_panics`).
- #1350 place: test `a_comparison_obligation_names_file_line_and_column_on_every_path` (root, imported module,
  stdin; check and run); no code change was needed after #1458.

## #1464, #1466, #1465 — feature/1464-1466 (2026-12-12, ready for review; base release/0710 18a8a1256)

Worktree p-0710-1464, target t-0710-1464. Rules in decisions.md (top).
- #1464: `MatchBody::else_keyword` (parser) replaces `keyword_before`'s `rfind` in `format.rs`. `okkama fmt --check`
  over the 853 tracked std/ and examples/ files: output byte-identical to the base binary (262 files differ from
  their formatted form before and after; 20 lines of syntax errors from the Bible's rejected examples, identical).
  The codex-gigas III-05 repro now formats as with a plain comment (it opens the block, as in a case).
- #1466: `run --all` stops every app when `try_wait` fails (`supervise` behind a `Process` trait, scripted in the
  test); `blade add`/`remove` edit apps' own dependency tables; missing entry message names `[apps."NAME"] entry`.
  Open for the owner (point 4, not changed): any app may import a package another app declares (verified: cmd/cli
  imports `pkg/u` declared only by `[apps."cmd/web".dependencies]`, builds and runs), because okkama's
  `check_import` reads the project manifest, whose `dependencies` hold every app's.
- #1465: `option_failure` maps ECONNRESET/ECONNABORTED/EPIPE/ENOTCONN/EINVAL from keep-alive/no-delay to
  `connection_reset` (connect and accept). Unit test of the mapping only; no socket test.
  The VI-09 backlog repro (8 runs) now ends `connection_reset` either way ("TCP connection failed" or "… reset
  before its options were applied").
- Checks: clippy -D warnings (okkama-compiler, blade, blade-cli, sparrow-core); cargo test of the four (blade's
  binary tests need OKKAMA_TEST_BIN_DIR=<target>/release); mutations red for each fix; t/ both engines 51334;
  OCS full-release 1823/1823 on JIT and interpreter; `ocs validate`; examples 76/76; maps; notices.

## #1461 and #1463 — feature/1461-1463 (2026-12-12, ready for review; base release/0710 18a8a1256)

Worktree p-0710-1461, target t-0710-1461. Rules in decisions.md (top).
- #1461: a key type through an object–variant cycle is accepted (no stack overflow); the key walk carries its path.
  Unit test `key_types_may_cycle_through_objects_and_variants`; t/lang/recursive-keys.ok (20000-deep keys, both
  engines); OCS `L05.map.key-cycle-through-object` (COLL.MAP boundary/interaction). Bible 16.9 EN/RU.
- #1463: `any` in an extension native refused at the declaration; one message for a recursive error enum, a refused
  constructor's use (fake field, shorthand, no constructor) and a #1350 instance; `a Reading.value key` in the
  duplicate-key failure. Tests in tests/analysis.rs, tests/equality.rs, okkama-cli tests/sparrow_failures.rs.
- Checks: clippy (okkama-compiler, okkama-cli, sparrow-core, all targets); tests okkama-compiler 953, sparrow-core
  805 (5 ignored), okkama-cli 691, all passed; mutations of each fix red, restored, touched; release build; t/
  both engines (164 files); OCS full-release 1824/1824 on JIT and interpreter; `ocs validate`; examples 76/76;
  Bible `--check` (0.8.0); maps; third-party notices.
- Open: `okkama ext declare` still writes `any` for an export whose signature has it (the file then fails the
  check); the #1350 message still prints the use as a byte range (`at app:169..175`).

## #1459 / #1462 — feature/1459-1462 (2026-12-12, implementation ready; unrestricted acceptance blocked)

Worktree p-0710-1459, target t-0710-1459, base ff1dd47de. No commit or push; measurements do not apply.
- Session merges retain old stub sites and match fresh occurrences, preserving multiple stubs on one line.
  The REPL warns after a successful load; a new input warns even when its file/line matches an earlier cell.
- Map-key refusal names variants. All listed comments, LSP help and the SDK type-name inventory are reviewed
  and updated; micro inventory is 72 language programs and 709 std/builtin programs.
- Build skips source maps for existing non-regular outputs (following symlinks), writes maps before SPB files,
  and retains compiler warnings on I/O failures. Contract-cell choices propagate env-switch errors.
- Pass profiling preserves unavailable counters, including missing child intervals, and emits `no counter`
  instead of recording zero work.
- `ocs coverage` regenerated both coverage files. `coverage --check` checks freshness independently of known
  gaps and runs in `tools/test-python.sh`; regressions cover stale/missing files and changed inputs.
- Eight mutations (session sites, REPL warnings, device maps, map-before-SPB order, contract choice errors,
  missing pass counters, map-key wording, coverage freshness) each failed assertions; sources restored and
  touched, focused tests green. The non-Unicode contract value has a direct subprocess unit test too.
- Final offline Clippy, all targets, -D warnings, six touched crates: PASS. Release build of okkama, sparrow
  and blade under the shared lock: PASS; release reproductions of REPL on both engines, /dev/null warnings
  and a bad contract choice: PASS. `t/`: 163 files / 51,334 checks per config, JIT + interpreter, PASS.
- Required offline `cargo test --no-fail-fast` on all six crates completed (132 targets): 2671 passed,
  35 failed, 9 ignored. Eleven initial Blade failures needed prebuilt blade-cli/okkama-cli; after building
  all three debug binaries, the four affected Blade targets were repeated and nine failures cleared.
  The remaining 26 failures in nine targets are environmental: loopback bind (including the signals tests'
  poisoned port lock), denied `ps`, denied `time -l` / `sysctl kern.clockrate`, no controlling terminal.
  All new regression tests passed; the slow runaway-budget test also finished and passed.
- OCS full-release: JIT and interpreter each 1818 PASS / 5 BLOCKED (loopback TCP/TLS), zero FAIL/TIMEOUT.
  The initial JIT report's adapter-info build probe had exit 101; subsequent case probes built successfully.
  Final JIT repeat: same 1818 PASS / 5 BLOCKED, zero FAIL/TIMEOUT, adapter build_exit 0 (as on interpreter).
- Python tooling: all 18 test files PASS. `ocs validate`: 1823 cases, PASS. Notices, maps and diff whitespace
  checks PASS. The regenerated coverage still shows 1127 existing aspect gaps / 360 uncovered mandatory
  contracts; freshness checking does not hide incompleteness.
- Outside-sandbox retries of Blade, affected Rust crates and an OCS TCP case were rejected with
  `approval request failed`. Full host acceptance needs an unrestricted rerun; no implementation work is
  known to remain within these tickets. Logs and the complete changed-file list: t-0710-1459/verification/.
- Separate defect (not changed): a non-Unicode process environment value panics in
  `okkama-runtime-core/src/host.rs:24` (`std::env::vars`) before CLI runtime construction reaches switch checks.
  Repro on `module app; main() is int { 0; }`: Python `e = os.environb.copy();
  e[b"SPARROW_CORE_CONTRACT_CELLS"] = b"\xff"; subprocess.run([...], env=e)`.
  The strict contract checker itself rejects this value, covered by its subprocess unit test.

## #1456 and #1457 — feature/1456-1457 (2026-12-12, ready for review; base release/0710 6312aa375)

Worktree p-0710-1456, target t-0710-1456. Rules in decisions.md (top).
- #1456: role-typed type arguments meet a role bound only by being that role. Corpus scan (`okkama check` over std,
  examples, t, conformance, bench, Bible examples: 3960 files): only `L05.generic.bound-role-argument` relied on the
  old acceptance (the defect itself); it now narrows to `Named` first. New negative
  `L05.generic.bound-role-other-role` (+ `.control`), GEN.BOUNDS invalid.
- #1457: `Maybe.none == m` checks. New positive `L02.equality.static-bare-left-constructor` (EQ.CONSTRUCTOR-TAG,
  EQ.EXPLICIT-CONSTRUCTOR, EQ.CONSTRUCTOR-PAYLOAD).
- Bible (another writer): 17.4 must drop the "narrows to the bound" paragraph and the known gap; 7.6 may write
  `Maybe.none == m`.
- Open, for the owner: the same "some object does both" test in role-to-role narrowing (`registry::narrows`,
  checked at run time; coordinator's Bible 14.4 repro `let tag is Labelled = a;`). Made strict, it breaks std at
  its root: `List<T>`, `Sequencing<T>`, `Set<T>` reach `Iterating<T>` (for, functional operations, constructor
  arguments) and `DbConnection` reaches `DbExecuting` only by narrowing; 664 of 3960 corpus files stop checking.
  Not merged; it needs declared role extension (`role List<T> is Iterating<T>`, a language change) or another
  ruling. Attempt and scan kept in the session scratchpad (narrowing-strict-attempt.patch).

## #1460 part 2 — feature/1460b (2026-12-12, ready for review)

Worktree p-0710-1460b, target t-0710-1460b, base release/0710 18a8a1256. Every `SystemClock()` std made for
itself outside tests is gone (decisions.md, #1460 part 2): TLS, the HTTP/1 and HTTP/2 openers, `Http1Session`,
`Http1TlsSession`, `WebApplication`, `StaticFiles` fold their overloads into one constructor with
`clock is Timing = SystemClock()`; `Files`, `FileReply`, `PostgresTls`, `PostgresDatabase(url)` gained one; the
openers, SMTP and Postgres pass theirs down. Bible §21.4 and §22.6 (EN/RU) and the Book say so.

- Tests (fake clocks; each mutation back to `SystemClock()` red): TLS, HTTP/2 opener, SMTP implicit TLS,
  PostgresTls, PostgresDatabase by URL: a certificate valid until 2048 is `expired` on a ManualClock at 2100;
  Http1Session, Http1TlsSession, Http1Connecting: the 100-continue wait registers on the manual clock and ends in
  TimedOut on `advance`; StaticFiles, FileReply, Files: Date (and Last-Modified) are the clock's 2001 instant;
  WebApplication without a policy: the log line's 0.412 ms comes from the manual clock.
- Checks: changed modules ×3 on JIT and interpreter; `cargo test -p okkama-cli` 690 passed; t/ both engines;
  examples 76/76; micro check 779; Bible `--check` (09-rpn and 24-notes-tests timed out under load once, pass
  alone); inventory current; OCS full-release 1823/1823 on JIT and interpreter; `ocs validate`.

## #1460 — feature/1460 (2026-12-12, ready for review)

Worktree p-0710-1460, target t-0710-1460, base release/0710 e34cea2bd. `Port` and `TcpConnecting` take their
clock from the caller in std's form, `clock is Timing = SystemClock()` (decisions.md, #1460): Port hands it to
every deadline and `Before` (ask, hello, write, answer, stderr drain); `TcpConnecting(host:, …, clock:)` staggers
the race on it, and `TcpEndpointRace(origins, clock:)` / `TcpRacing(origins, clock:)` gained the same default.
SMTP passes its clock. Callers elsewhere keep compiling through the default. Bible 21.5.3 (EN/RU) and the Book's
TCP line name the clock.

- Tests: "a port's timeouts run on the clock it was given" (ManualClock, one-hour timeout fired by `advance`,
  bounded by a 10 s real-clock `Within`); "a host's addresses are staggered on the clock the caller gives" (a
  recording fake `Timing`, the second attempt asks it for 250 ms). Mutations red: Port's answer wait and its
  deadline on `SystemClock()` → IncompatibleClock; the race on `SystemClock()` → no wait recorded.
- Checks: module tests ×10 on JIT and interpreter (port, tcp, tcp_racing, smtp_session); t/ both engines;
  examples 76/76; micro check 779; Bible `--check`; std inventory current (no public declaration changed);
  `cargo test -p okkama-cli` 690 passed; OCS full-release 1820/1820 on JIT and interpreter; `ocs validate`.
  Start-up of a program importing net/tcp and os/port: instructions unchanged (29.86M → 29.85M, median of 5).

## #1455 / #1458 small diagnostics — feature/1455-1458 (2026-12-12)

Worktree p-0710-1455; target t-0710-1455. No commit or push (owner task).
Implemented RuntimeError prefix for out-of-range main results (including integers beyond i64), source
file:line:column for generic comparison witnesses, construct-specific Maybe fallback diagnostics and
compare/order import guidance in exhaustive scalar builtin-action hints. No grammar or std API change.
Compiler/CLI unit coverage includes scalar Unicode columns, all rejected exits, accepted block-bearing
value forms, char.less without compare and run/exec/standalone outcomes on both engines. Shared outcome
and playground unit expectations are updated. No old expected text found under conformance/, t/ or examples/.
The requested Bible example 17-compare-rejected.ok is absent on this branch; the generic role fixture
in the CLI test checks the reported issue independently.

Five source mutations (small result, bigint result, comparison location, fallback, import hint) each
failed their intended assertion; every source was restored and touched. Focused compiler/CLI/runtime/
standalone/playground checks pass. Final verification (logs: t-0710-1455/diagnostics):

- Required offline Clippy compiler/CLI, all targets, -D warnings: PASS after removing a needless borrow.
  The same check for touched runtime-core, sparrow-core, sparrow-cli and sparrow-wasm: PASS.
- Required offline `cargo test --no-fail-fast -p okkama-compiler -p okkama-cli -p sparrow-core`, -j 4:
  completed, exit 101, 25 failed tests across 9 targets. All changed diagnostic tests passed.
  Compiler separately: 947 passed, 2 ignored. Sparrow unit tests: 732 passed, 6 network failures,
  5 ignored; all 15 integration targets passed, including the initially slow budget test. The budget
  test also passed on the interpreter with a 240-second watchdog (the first 60-second attempt expired).
- Failure targets: CLI cli/extensions/parallel_map/signals and Sparrow host network units cannot bind
  sockets (Operation not permitted); test_workers cannot run ps; native_budgets cannot read peak memory
  because `/usr/bin/time -l` is denied `sysctl kern.clockrate`; terminal_pty has no controlling terminal.
  REPL arrow recall failed under inherited TERM=dumb and passed when retried with TERM=xterm-256color.
  `cargo test -p okkama-cli --test cli --test extensions -- --exact` with the six failed names was
  requested outside the sandbox; the permission system rejected it with `approval request failed`.
  Full acceptance requires the coordinator's unrestricted host rerun with TERM=xterm-256color.
- Release build okkama + sparrow (-j 4, offline, under the shared lock): PASS. Release main=256 reproducer:
  exact RuntimeError text and status 1 on both engines. `t/`: 163 files, 51,334 checks per configuration,
  sparrow + sparrow-interp, PASS with this worktree's std.
- OCS full-release: 1815 PASS / 5 BLOCKED on each engine, no FAIL or TIMEOUT in the final runs. Five
  loopback TCP/TLS cases are denied by the sandbox. The initial JIT run had 16 timeouts while builds
  were active; a full repeat at the prescribed default timeout cleared all of them.
- `./ocs validate` (1820 cases), generated maps check and git diff --check: PASS.

No known implementation work remains within the assigned diagnostics; unrestricted environment checks
remain blocked as above. Measurements do not apply to these diagnostic-only changes.

## #1404 Part B — feature/1404 (2026-12-12, ready for review; release/0710 merged at 7e1fab93b)

Worktree p-0710-1404, target t-0710-1404. Script `bench/startup/partb.py` (one binary, switches per config, 7
samples alternating, first round dropped; traced run per config). Evidence `bench/startup/results/1404-partb-*.json`.

- Missing measurements (Fable §11): default config 617.4M, 102 units emitted / 83 placed, 58 speculated, 6 stale,
  13 never demanded, 0 closure entries (the fixture has no capturing closures, so F2 is 0 here). Fit at worker=0
  over 83 units: codegen ≈ −0.24M + 14.1k × CLIF (r² 0.99), emission ≈ −0.17M + 3.6k × CLIF: no fixed part.
  Loop units 30 (75% of CLIF). Cranelift split (instructions, self): regalloc 46.8%, egraph 21.3%, lowering 9.8%,
  pass glue 8.3%, emission 7.1%, domtree/CFG/const-phi 5.5%.
- CLI fixture, native retired instructions, median of 7 (base all switches off and base std):
  default 617.4M → 541.4M (−12.3%): speculation rules −38.2M, contract cells −3.3M, std split −34.5M;
  worker=0 537.5M → 466.6M (−13.2%). Units default 102/83 → 99/83, stale 6 → 0, never demanded 13 → 12.
  Footprint default 18.1 → 16.0 MiB, worker=0 12.0 → 10.2 MiB. Off by default: cheap codegen ≥300 CLIF −28.6M
  more; context reuse −4.4M.
- Ladder cold (11 + 00-hello, default config, 5 samples): all within −1.9%…+0.21% (10-app +0.21%, range 0.29%);
  06-collections −1.9%. Placed units' CLIF identical with switches on/off; code sizes within address noise.
- Checks: clippy sparrow-core; sparrow-core tests 559 passed (host:: and the budget stall skipped, as Phase A);
  t/ both engines; cli/command module tests on both engines and with cheap codegen for all loop-free units; std
  fmt/inventory; ocs validate; maps; OCS full-release 1820/1820 PASS on JIT and on the interpreter (prebuilt
  release binary; the adapter's per-case build under bench.lock was skipped). Mutations of each rule red,
  restored, touched.
- Fable's review (§11): a parked rider's held closure entries are now requested at its publication (`take_parked`,
  which also cancels units made stale by it); default-switch tests of the stale path for a finished pool unit and
  for a parked rider (both compiled again as a synchronous run compiles them) and of #1442's new behaviour; merged
  origin/release/0710 d1259183c (`jit.batches` → `jit.cold`).
- Coordinator: quiet-window wall time of the CLI fixture default/worker=0 (base: `SPARROW_CORE_SKIP_STALE=0
  SPARROW_CORE_SKIP_COLD=0 SPARROW_CORE_HELD_CLOSURES=0 SPARROW_CORE_CONTRACT_CELLS=scan` and old std), the ladder
  warm A/B of the speculation rules. (Both codegen switches left open here were removed by #1453.)

## #1404 Phase A — feature/1404 (2026-12-12, evidence ready; acceptance blocked)

Worktree p-0710-1404, target t-0710-1404, base 5d77f8ab0. Owner D-1404(a). No commits, default changes,
Part B optimization or tier implementation. Report/tracker: `bench/startup/1404-phase-a.md`; exact raw counts,
phase table, historical paired runs and test evidence: `bench/startup/results/1404-*`.

- Gated `jit` process counters: main/read/decode+verify/runtime/execute/drop; inclusive first-call compile,
  per-function emit/codegen/install and new codegen timer (#F5); CLIF instructions/blocks/parameters.
  Separate `jit-calls` profiles entries, inline entries and once-only small-int restarts. Default code has no
  profiling entry hooks. #1173's C child counter copied unchanged; `counts.py`, `pair_counts.py` are reproducible.
- Native plain-release, worker=0, median 3×7: CLI JIT 540.393M instructions, interpreter 61.358M (8.81×).
  Profiled JIT total 556.041M: emit 91.804M, codegen 380.821M, install 9.498M, JIT orchestration/probes 5.417M;
  first-call compilation 87.68%. Tables reconcile within 0.132% (2% gate); CLI probe overhead +2.90% explicitly
  recorded. Base-against-base batch-median range 0.017% JIT / 0.109% interpreter. Peak physical footprint
  12.42/4.84 MiB; no RSS claim. 83 emitted/placed/entered compiled functions, 33 entered exactly once;
  with inline entries 111 logical functions, 42 once. Worker-on 104/83 and speculation are Fable's reference,
  not re-measured against the binding worker=0 rule.
- Historical unchanged fixtures, own compiler/std, offline tag rebuilds (GitHub artifact download blocked):
  v0.5.8 764.650M → v0.6.0 669.242M CLI instructions, alternating 3×7 pairs, −12.47%, 5% material threshold.
  High whole-process cost predates Tweed; no known-good v0.6.0 and no fabricated interior/commit bisection.
  SPB 15/16/20 are not interchanged. Only CLI-flag adaptation: 0.5.8 requires --target sparrow; 0.6.0 removed it.
- Clippy 3 crates/all targets passed; devtrace/CLI 31 tests passed; core non-host units 462 passed/4 ignored;
  14 integration targets 65 passed; t/ 163 files/51,334 checks on both engines; no-default-features check;
  OCS validate and generated maps. Mutations: missing codegen read, duplicated general restart, missing inline
  entry and double-counted compilation fail and are restored/touched.
- OCS full-release each engine: 1815 PASS, 5 BLOCKED (same TCP/TLS loopback cases, sandbox denies bind), zero FAIL.
  Full host-unit tests likewise blocked; escalation requests failed `approval request failed`. Separate existing
  budget integration test stalls on both #1222 and current binaries (repro/report in Phase A record); not fixed.
  Full acceptance is not claimed. Coordinator must rerun unrestricted checks and diagnose the separate stall.
- Tier proposal: `okkama-docs/docs/design/1404-tier-design.md`, with lazy entries, bridge roots/loans, traces,
  handlers, captures and OSR; #1147's long-loop objection retained. Review the phase table before Part B.
  Coordinator later: cold CLI/empty and warmed ladder timings in the quiet window. Docker was not run (forbidden).

## #1182 JIT seals blocks as their last predecessor is emitted — feature/1182 (2026-12-12)

Worktree p-0710-1182, target t-0710-1182. `SPARROW_CORE_SEAL=early|late`, default late (flip after the quiet
window). Code `sparrow-core/src/jit/seal.rs`, tests `jit/seal_tests.rs` (9; source mutations of order, header
lookup, topological order, end check, guard each red). Counts (release, compile threads 0, lockf, discard first,
median of 7, one binary early vs late; steady = (N12 − N4)/8): 01 +0.01%, 02 −7.52%, 03 +0.28% (late spread
0.90%), 04 −0.06%, 05 −0.31%, 06 −13.83%, 07 −6.85%, 08 −0.77%, 09 −1.50%, 10 −3.87%, 11 −2.25%; cold 01 +0.28%,
03 +0.56%, the rest −0.03…−6.62%. 08-roles missed −4%: `Report.score`'s header lost its three invariant parameters
(5 → 2; loop stack stores 8 → 6) but that is little instruction weight; its gain, if any, is in cycles. CLIF
params / stack-mapped params, late → early: 08 189/49 → 116/31, 06 467/144 → 251/56, 11 447/213 → 190/87; code bytes
−0.2…−4.5%. #1404 CLI fixture (cold, process instructions): 536.7M → 542.4M (+1.07%): about half the header lookup's
liveness pass, half the sweeps/end check. Tests: sparrow-core (late and early) green; t/ release sparrow +
sparrow-interp, and early release sparrow + gc-stress, and early **debug** sparrow + gc-stress: 163 files, 51,334
checks pass; OCS full-release 1820/1820 on the JIT (late), the JIT under early (debug) and the interpreter.

## SDK 0.1.1 prepared — feature/sdk-011 from release/0710 (2026-12-12)

okkama-ext-abi, okkama-ext-macros and okkama-ext are 0.1.1 (okkama-ext: abi 0.1.1, macros =0.1.1), the owner's
decision to ship #1300's HeldBytes/HostBytes with #1321 and #1289. docs/extensions.md says what 0.1.1 adds; the
okkama-ext README names 0.1.1 and `extras::revision()`; extras.rs's docs say revision 2 for 0.7.10.
`tools/sdk/check.py --commit ab7751bb4` passed whole: file lists as tools/sdk/package-files.txt, licences,
`cargo package` with verification, the unpacked packages' tests, the three consumers (guide, README, conformance),
`ext declare`, the conformance programs plain and checked, the Blade walkthrough (host: this tree's release okkama
and blade in an installed layout). Candidate sha256: okkama-ext-abi 131f2b26…cde0c, okkama-ext-macros
98b91aa8…664b4, okkama-ext 10108110…651bb. Not published: the owner's handoff is okkama-work/sdk-publish-0711
(README.md, publish-sdk.sh with the tag commit and sha256 to fill in after v0.7.10).

## #1172 preparation — feature/1172 (2026-12-12)

Preparation only; pins unchanged, no timing, commit or push. Binding inputs: release protocol and
0710-fable-architecture §13; GitHub issue text unavailable offline. Rust probes confirm
1.97.1 `char::UNICODE_VERSION = (17,0,0)` and 1.100.1 `(18,0,0)`.

### Unicode 17 → 18 inventory (D-1172 pending)

Paths below are relative to `okkama-rs/crates/`; lines refer to this preparation tree.
“Observable” distinguishes executed values from compiler/tooling output. A reachable table-dependent call
is a review surface, not proof that Unicode 18 changes a particular result. Owner #1006 requires a documented
version and version tests **per surface**; this preparation does not silently adopt Unicode 18 or rewrite
public behaviour. In particular, string case conversion/trim and regex case folding require D-1172 before
toolchain adoption; IDNA, X.509 and diagnostic surfaces must be covered by that review too.
ASCII methods, `to_digit`/`is_digit` (ASCII radix digits), scalar encoding/validation and `len_utf8` do not
consult Unicode property/case tables and are excluded. No production direct `char::is_numeric` or
`char::is_alphabetic` call exists in the requested crates; character numeric properties use our data.

Every direct Unicode-sensitive `char` call/predicate in sparrow-core, okkama-compiler, runtime-core natives
and regex dialect (okkama-native has none), including tests:

| File:line | char method | Okkama observability / std API |
|---|---|---|
| `sparrow-core/src/host/native_regex.rs:163` | `to_uppercase` | Yes: std.regex pattern/search/match/replace with ignore_case; runtime/regex@1 query natives. D-1172 (case folding, not property sets). |
| `sparrow-core/src/host/native_regex.rs:164` | `to_lowercase` | Yes: std.regex pattern/search/match/replace with ignore_case; runtime/regex@1 query natives. D-1172 (case folding, not property sets). |
| `sparrow-core/src/host/native_regex.rs:246` | `to_uppercase` | Yes: std.regex pattern/search/match/replace with ignore_case; runtime/regex@1 query natives. D-1172 (case folding, not property sets). |
| `sparrow-core/src/host/native_regex.rs:1223` | `to_lowercase` | No: test-only simple folding reference/corpus, no additional std API. |
| `sparrow-core/src/host/native_regex.rs:1224` | `to_uppercase` | No: test-only simple folding reference/corpus, no additional std API. |
| `sparrow-core/src/ops.rs:2692` | `is_whitespace` | Yes: builtin string.trim (JIT and interpreter); trim_start/end delegate to runtime-core. D-1172. |
| `okkama-runtime-core/src/native/inspect.rs:116` | `is_alphanumeric` | Yes: std.debug.dumper via runtime/debug@1::data_type/data_leaf (short_type); identifiers themselves are ASCII. Audit D-1172; no new identifier acceptance. |
| `okkama-runtime-core/src/native/x509.rs:579` | `is_whitespace` | Yes: std.crypto.x509 via runtime/x509@1::verify_chain and certificate_* snapshot parsing. D-1172. |
| `okkama-runtime-core/src/regex_dialect/tests.rs:353` | `is_alphabetic` | No: test-only reference oracle; checked against Rust only when char::UNICODE_VERSION == (17,0,0). No std API. |
| `okkama-runtime-core/src/regex_dialect/tests.rs:354` | `is_whitespace` | No: test-only reference oracle; checked against Rust only when char::UNICODE_VERSION == (17,0,0). No std API. |
| `okkama-runtime-core/src/regex_dialect/tests.rs:355` | `is_uppercase` | No: test-only reference oracle; checked against Rust only when char::UNICODE_VERSION == (17,0,0). No std API. |
| `okkama-runtime-core/src/regex_dialect/tests.rs:356` | `is_lowercase` | No: test-only reference oracle; checked against Rust only when char::UNICODE_VERSION == (17,0,0). No std API. |
| `okkama-runtime-core/src/strings.rs:18` | `is_whitespace` | Yes: builtin string.trim/trim_start/trim_end, including compiler constant evaluation. D-1172. |
| `okkama-runtime-core/src/strings.rs:22` | `is_whitespace` | Yes: builtin string.trim/trim_start/trim_end, including compiler constant evaluation. D-1172. |
| `okkama-runtime-core/src/strings.rs:26` | `is_whitespace` | Yes: builtin string.trim/trim_start/trim_end, including compiler constant evaluation. D-1172. |
| `okkama-compiler/src/analysis/check/builtin.rs:424` | `is_uppercase` | Diagnostics only: snake_case suggestions for builtin members, no executed std API; member identifiers are ASCII. |
| `okkama-compiler/src/analysis/check/builtin.rs:428` | `to_lowercase` | Diagnostics only: snake_case suggestions for builtin members, no executed std API; member identifiers are ASCII. |
| `okkama-compiler/src/commands/trace.rs:115` | `is_control` | Diagnostics only: runtime failure source snippets; observable in reports, no std value/API. |
| `okkama-compiler/src/diagnostics/mod.rs:158` | `is_control` | Diagnostics only: escaping, display width/carets, visible snippets; no executed std API. |
| `okkama-compiler/src/diagnostics/mod.rs:175` | `is_control` | Diagnostics only: escaping, display width/carets, visible snippets; no executed std API. |
| `okkama-compiler/src/diagnostics/mod.rs:201` | `is_control` | Diagnostics only: escaping, display width/carets, visible snippets; no executed std API. |
| `okkama-compiler/src/doc/examples.rs:101` | `is_whitespace` | Doctest tooling only: Markdown language tag classification; no std API. |
| `okkama-compiler/src/doc/publish.rs:43` | `is_control` | Documentation tooling only: safe URL control-character filtering; no std API. |
| `okkama-compiler/src/doc/render.rs:141` | `is_whitespace` | Documentation tooling only: runnable Markdown info classification; no executed std API. |
| `okkama-compiler/src/ide/std_paths.rs:79` | `is_uppercase` | Tooling only: std path completion/token boundaries, no executed std API. Identifier alphabet is ASCII, so Unicode additions do not expand valid identifiers. |
| `okkama-compiler/src/ide/std_paths.rs:177` | `is_alphanumeric` | Tooling only: std path completion/token boundaries, no executed std API. Identifier alphabet is ASCII, so Unicode additions do not expand valid identifiers. |
| `okkama-compiler/src/ir/print.rs:930` | `is_control` | Tooling only: escaped char/string constants in OIR output (okkama ir), no std API. |
| `okkama-compiler/src/ir/print.rs:945` | `is_control` | Tooling only: escaped char/string constants in OIR output (okkama ir), no std API. |
| `okkama-compiler/src/lowering/std_paths.rs:491` | `is_uppercase` | Compile-time std.module.Declaration resolution (any std API); identifiers are ASCII, so no Unicode-version-dependent valid declaration names. |
| `okkama-compiler/src/syntax/lexer/mod.rs:815` | `is_control` | Diagnostics only: unexpected character description, not identifier/whitespace acceptance; no std API. |
| `okkama-compiler/src/syntax/lexer/mod.rs:815` | `is_whitespace` | Diagnostics only: unexpected character description, not identifier/whitespace acceptance; no std API. |
| `okkama-compiler/tests/common/json.rs:52` | `is_whitespace` | No: test-only JSON reader, no std API. |

Total: 25 production + 7 test-only = 32 direct calls/predicates (two methods on lexer line 815 are separate entries).

These additional **str** case conversions also use Rust Unicode tables (not direct char calls):

| File:line | str method | Okkama observability / std API |
|---|---|---|
| `sparrow-core/src/host/native_environment.rs:47` | `to_uppercase` | Windows only: std environment lookup/set name canonicalization via runtime/environment@1; D-1172; cfg!(windows), inactive on macOS. |
| `sparrow-core/src/host/native_idna.rs:458` | `to_lowercase` | Yes: std.net.endpoint hostname canonicalization via runtime/idna@1::hostname_ascii/hostname_unicode; D-1172. |
| `sparrow-core/src/host/path_syntax.rs:47` | `to_uppercase` | Yes: std Win32 path canonicalization; drive letter constrained to [A-Za-z], so no Unicode delta. |
| `sparrow-core/src/ops.rs:2720` | `to_lowercase` | Yes: builtin string.lower/upper, including constant evaluation; D-1172. |
| `sparrow-core/src/ops.rs:2721` | `to_uppercase` | Yes: builtin string.lower/upper, including constant evaluation; D-1172. |
| `okkama-runtime-core/src/host.rs:130` | `to_lowercase` | Yes: std host-native failure code classification fallback; searches ASCII OS-error phrases, audit D-1172. |
| `okkama-runtime-core/src/native/idna.rs:456` | `to_lowercase` | Yes: std.net.endpoint hostname canonicalization via runtime/idna@1::hostname_ascii/hostname_unicode; D-1172. |
| `okkama-runtime-core/src/native/math.rs:213` | `to_uppercase` | Yes: std number formatting (runtime/number_text); input is ASCII radix digits, so no Unicode delta. |
| `okkama-runtime-core/src/native/x509.rs:1317` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1377` | `to_uppercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1377` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1528` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1534` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1535` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1594` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1644` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/native/x509.rs:1651` | `to_lowercase` | Yes: std.crypto.x509 chain/hostname/name-constraint checks via runtime/x509@1::verify_chain; D-1172. |
| `okkama-runtime-core/src/ops.rs:420` | `to_lowercase` | Yes: builtin string.lower/upper, including constant evaluation; D-1172. |
| `okkama-runtime-core/src/ops.rs:421` | `to_uppercase` | Yes: builtin string.lower/upper, including constant evaluation; D-1172. |
| `okkama-compiler/src/doc/links.rs:264` | `to_lowercase` | Documentation search/render tooling only, no executed std API. |
| `okkama-compiler/src/doc/links.rs:274` | `to_lowercase` | Documentation search/render tooling only, no executed std API. |
| `okkama-compiler/src/doc/links.rs:275` | `to_lowercase` | Documentation search/render tooling only, no executed std API. |
| `okkama-compiler/src/doc/links.rs:276` | `to_lowercase` | Documentation search/render tooling only, no executed std API. |
| `okkama-compiler/src/doc/render.rs:107` | `to_lowercase` | Documentation search/render tooling only, no executed std API. |
| `okkama-compiler/src/ide/std_paths.rs:148` | `to_lowercase` | IDE std completion search only, no executed std API. |
| `okkama-compiler/src/ide/std_paths.rs:165` | `to_lowercase` | IDE std completion search only, no executed std API. |

Implicit `str::trim*`/`split_whitespace` are another Rust White_Space dependency: notably X.509
`native/x509.rs:1376` canonical names and its snapshot reader, compiler docs/formatter/module metadata,
and host protocol/config text parsing. They are not direct `char` calls; the tables above do not claim to
inventory all indirect std/dependency uses. Likewise Rust Debug/escape formatting and third-party crates
have their own version dependencies. Unicode 18 adoption needs the surface-level tests, not just this call list.

Related assembly tooling outside the requested four areas: `okkama-sparrow/src/asm.rs:346` is_whitespace,
`:412` is_alphabetic, `:414` is_alphanumeric, `:433` is_whitespace + is_control. Observable through Sparrow
assembly acceptance/escaping, no Okkama std API. `okkama-sparrow/src/codec.rs:669` is_whitespace is test-only.

### Already pinned independently of Rust

- #1220 `okkama-runtime-core/src/regex_dialect/unicode.rs:9`: `UNICODE_VERSION = "17.0.0"`.
  Own generated General_Category, Script, Script_Extensions, Alphabetic, White_Space, Uppercase,
  Lowercase and Emoji tables; offline generator `tools/generate-unicode-properties.py`, UCD inputs and
  SHA-256 manifest under `tools/data/ucd-17.0.0/`. Parser resolves names against these tables;
  `sparrow-core/src/host/native_regex.rs` Matcher::Property uses them; ignore_case does not fold property sets.
  `regex_dialect/tests.rs` pins version and checks against UCD; Rust oracle only runs for matching Unicode 17.
- `okkama-runtime-core/src/data.rs` / runtime `unicode.dat` (ICU4C 78, Unicode 17.0.0), reused by
  `sparrow-core/src/host/native_data.rs`: character categories/numeric values, widths; regex `\d`/`\w`
  use those categories; `\s` uses explicit White_Space ranges. Not Rust char properties.
- #1006/#1019: character properties and display clusters/widths 17.0.0; normalization 18.0.0;
  locale CLDR/ICU/UCA have their own pins. `native/unicode.rs::widths_and_clusters_follow_one_unicode_version`
  checks unicode.dat against unicode-segmentation. A toolchain bump does not update these surfaces.

### Verification and handoff

All builds/checks use `CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1172`, offline,
with `-j 4`; no workspace-wide cargo command. Raw commands/results, source-stamp snapshot and probes:
`/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1172/1172-preparation/`.
`clippy-results.json` records 48/48 final successes; final-lint-summary.log preserves the initial two failures
and `final/retry-100-{compiler,cli}.log` their successful retries. No running task is left behind.

- [x] Unicode call inventory and version probes; no Unicode semantics or pin changes.
- [x] Clippy on **both 1.100.1 and default 1.97.1**: each of the 18 workspace packages separately,
  `cargo [+1.100.1] clippy --offline -j 4 -p NAME --all-targets -- -D warnings`:
  okkama-ext, okkama-ext-abi, okkama-ext-macros, okkama-compiler, okkama-cli, okkama-native,
  okkama-sparrow, okkama-runtime-core, okkama-runtime-abi, sparrow-cli, blade, blade-cli,
  sparrow-core, okkama-persistent, okkama-devtrace, okkama-wasm, sparrow-wasm, okkama-port.
- [x] Both toolchains: sparrow-core `--all-targets` with `--no-default-features`, then
  `--no-default-features --features host`, then `--no-default-features --features jit`.
- [x] Both toolchains: separate `-p okkama-compiler`, `-p okkama-wasm`, `-p sparrow-wasm`
  wasm Clippy commands with `--lib --target wasm32-unknown-unknown -- -D warnings`.
  Compiler `--all-targets` is not a supported wasm check: its host-only dev dependencies enable aws-lc;
  the library check matches the compiler's wasm CI boundary. Native checks cover every test target.
  48 final matrix entries pass after two 1.100 retries (compiler printer and CLI logging lints).
- [x] `cargo test --offline -j 4 -p NAME` on default 1.97.1: okkama-ext, okkama-ext-macros,
  okkama-runtime-core and okkama-compiler pass. Compiler raw result groups total 946 pass / 2 ignored;
  runtime-core main group 132 pass / 2 ignored (the child-process test prints a duplicate result).
- [x] sparrow-core continuation: full crate + integrations pass with exactly the six denied socket tests
  excluded via `--skip` (names in test-rest-summary.log). The initial unfiltered unit result was
  701 passed / 6 failed / 5 ignored. No expectation/source changes hide those failures.
- [ ] Unrestricted sparrow-core tests: six TCP/multicast/TLS binds fail with OS error 1, PermissionDenied.
  Escalated repeat rejected: `approval request failed`.
- [ ] Unrestricted okkama-cli tests: initial `tests/cli.rs` has 125 pass / 4 denied TCP-listener failures;
  escalated repeat rejected. A `TERM=xterm-256color`, `--no-fail-fast` continuation excludes those exact
  four cases and checks all remaining targets: **671 pass / 15 fail / 4 filtered, 62 result groups**.
  Across the two runs: 18 environment-blocked cases + the separate helper-coverage defect below.
  The touched `tests/logging.rs` target passes 2/2. Remaining failed targets:
  - extensions (2): fixture frozen() at sample lib.rs:72 cannot bind TCP; no socket means no cancellation ticker.
  - helpers (1): separate #1186 helper-coverage defect, reproduced independently below.
  - native_budgets (1): sandboxed time(1) cannot provide the expected peak-memory field.
  - parallel_map (2), test_workers (3): denied process inspection (`ps`).
  - signals (5): TCP port reservation denied, then its shared port mutex is poisoned.
  - terminal_pty (1): controlling terminal unavailable even with TERM=xterm-256color.
  Exact names/errors are in test-okkama-cli-rest.log and cli-failures.json. No test expectations changed.
- [x] Fresh Cargo 1.100.1 build: copied sources + fresh `stamp-fresh-fixed` target, `stamp`,
  `cargo +1.100.1 build --offline -j 4 -p okkama-ext`, `seal`, `stamp`, `seal`: **905 → 0** new inputs.
  Editing only an existing nested fingerprint after the seal: old scanner misses it; fixed scanner
  reports **905 → 0** across invalidation/reseal/unchanged repeat. Stale probe cache removed on change.
  Regression `python3 tools/gate/test_stamp_sources.py` passes; disabling build traversal makes the
  five new-layout subcases red (native + target triple); restore/touch passes. No sleeps/timing in the proof.
- [x] `conformance/ocs validate`: 1,820 mandatory cases, validation OK.
- [x] Generated maps refreshed (`python3 tools/map/gen.py`); `--check` and `git diff --check` pass.
- [x] Own 1.97.1 release binaries built under the shared `lockf -k .../bench.lock`,
  `cargo build --offline -j 4 --release -p okkama-cli -p sparrow-cli`; no installed binary substituted.
- [ ] Required t-suite on both engines: `python3 tools/t/run.py --configs sparrow,sparrow-interp
  --okkama <target>/release/okkama --jobs 4 --cage` attempted all 163 files, but cage failed on `/bin/ps`
  with PermissionError(1) before any Okkama check (Tests=0). Escalated caged repeat rejected:
  `approval request failed`. Direct mass execution on macOS is prohibited by LLM-GUIDE safety rules.
- [ ] Full-release OCS on JIT + interpreter: unavailable Docker socket (PermissionDenied);
  escalated Docker access rejected (`approval request failed`). Not run directly on macOS, per safety rules.
- [x] All four pins unchanged; no CHANGELOG edit, wall-time/count benchmark, commit or push.

Lint changes, by crate (all preserve 1.97 compatibility and behaviour):

- okkama-ext / okkama-ext-macros: their `Cargo.toml` files explicitly opt out of workspace lint inheritance
  with empty `[lints]`; the standalone FFI SDK had no inherited policy, including no workspace unsafe forbid.
- okkama-runtime-core: `src/log.rs` statement-local deprecated allowance for fetch_update (try_update is too
  new for 1.97); `src/regex_dialect/tests.rs` useless format replaced by to_string.
- sparrow-core: `src/host/native_postgres.rs`, `src/host/native_text.rs`, `src/worker_wire.rs`:
  fixed-size chunks_exact becomes as_chunks; discarded remainders and error checks stay the same.
- okkama-compiler: `tests/printer.rs` map_or identity becomes eager unwrap_or.
- okkama-cli: `tests/logging.rs` chunks_exact(12) becomes as_chunks::<12>().0.
- Gate: `tools/gate/stamp_sources.py` scans nested build outputs and target-triple profiles;
  `tools/gate/test_stamp_sources.py` adds deterministic old/new-layout regression tests.
- Maps: `docs/map/state.md` (inventory/results), `decisions.md` (settled preparation boundary),
  `files.md` (regenerated source line counts).

### Separate finding: helper coverage after #1186 (unfixed)

Minimal reproduction on default Rust 1.97.1:
`CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1172 cargo test --offline -j 4 -p okkama-cli --test helpers every_runtime_helper_runs -- --exact`.
It fails at `okkama-cli/tests/helpers.rs:56`: `helpers no test runs: ["builder_new"]`.
With `SPARROW_CORE_BUILDER_HINTS=0`, the same test instead misses `builder_learned`.
Both were independently reproduced with the already-built 1.97 test executable (helper-repro-default/off.log).
`jit.rs:3955` chooses exactly one helper by the #1186 builder-hints switch, but the coverage test's four
program runs all inherit one setting. JIT, helper test and fixtures are unchanged against HEAD.
A separate ticket should exercise both settings and merge their seen-helper sets. Per the binding protocol
this is reported, not silently fixed; filing is left to the coordinator because GitHub is unavailable offline.

No performance result is claimed. Coordinator owns D-1172 and the later quiet-machine 1.97.1 vs 1.100.1
micro A/B (seeds 1/2, B1 C1 C2 B2) plus ladder steady state, before changing pins.

## #1447 SQLite request/reply audit complete — feature/1447 (2026-12-12)

Worktree p-0710-1447, all Cargo products/raw artifacts t-0710-1447/sqlite-audit. Owner authorized a
worker-first allocation audit; no std/API/behaviour change. Two process switches, default ON (owner 2026-12-12:
−4.26% allocations is the win; `=0` turns each off for A/B) and cached at first use: SPARROW_CORE_SQLITE_COMPACT_JOBS and SPARROW_CORE_SQLITE_INTEGER_WIDTH. Typed-cell/fetch/
explicit-cleanup operations can live directly in the existing boxed job; i64 binding/row byte widths no
longer need temporary decimal strings. Out-of-range BigInts retain formatting/budget/error order.
Oneshot, receiver/cancel hook, native future/output, Rc<Reply>/arena handle, both awaits, first fetch,
interrupt lifetime, worker affinity, close/settle, exact errors/autocommit and both 50 µs spins remain.
The reply-cell vector prototype was rejected/removed: std builds flat DbPage arrays and does not call
legacy sqlite_reply_cells. Rejected raw datasets/binaries are separate in prototype-collect and
rejected-legacy-cells; they are not the final performance baseline.

- [x] Read ticket #1447, #7 plan/code analysis, release protocol and architecture sections 12/19.
- [x] Implement gated operation-box removal and decimal widths; reject the unused cell-reader candidate.
- [x] Width and owned/boxed autocommit-contract mutations red; restore/touch green; ordinary/audit clippy pass.
- [x] Normal crate tests: 668 Sparrow unit + 66 integration, 14 CLI + one extension, three allocator tests pass.
  Five ignored; unfiltered test reports six known sandbox socket failures, excluded exactly on green rerun;
  doc tests zero/pass. SQLite unit suite 14 pass; diagnostic feature SQLite suite also passes.
  Optional diagnostic CLI golden-stderr tests fail seven checks on intentionally appended allocation counters;
  this is not reported as a green feature CLI suite (tests-diagnostic-cli.log).
- [x] Release/fat-LTO/one-codegen-unit, lockf bench.lock, compile threads=0, discard first, median7 N4/N12,
  separate A/A/per-switch/combined campaigns: 1,260 normal instruction + 420 allocation records, whole ladder.
- [x] SQLite std and L11.sqlite OCS on both engines, switches OFF/ON: 11/11 per setting/engine. The full-release
  profile's other 1,809 cases are NOT_RUN (exit 1 for incomplete coverage), not a full OCS profile pass.
- [x] t-suite 163 files / 51,334 checks on both engines; exact devtrace rows/fetch/cleanup boundaries and
  instrumentation-OFF output; OCS validate 1,820 mandatory cases; Python syntax/generated maps/diff checks.
- [x] Publish the stage tables and settled decisions; reconcile every raw stage/global allocator column,
  validate complete unique sample sets, workload checksums, source/SPB/helper/binary hashes and symbol isolation.

Prepared normal instructions OFF → both ON: **231,363 → 232,058 (+0.30%)**, A/A +0.85%: no point-query CPU
win established. Job-only 233,335 (+0.85%), width-only 227,604 (−1.62%). Unprepared combined +0.76% versus
A/A +0.95%; first-row −3.57% versus A/A −3.90% are unresolved within spread. Batch100 −2.84% (A/A +0.23%),
scan1000 −0.90% (A/A +0.09%). Entire ladder: largest cold +0.16%, largest steady +0.07%, none >+0.5%.
Prepared N12 lifetime footprint 19,808,832 bytes both OFF/ON; A/A 19,841,576. No RSS/time/fairness inference.

Final stage table per prepared query (rows request + fetch request + cleanup). Before = both OFF, after = both
ON in the same diagnostic binary. Rust allocation/reallocation requests and requested byte traffic exclude
SQLite/C. Thread instruction columns use synchronous exclusive XNU THSC_CPI scopes and include profiling/
allocator overhead; they are not slices of ordinary RUSAGE totals. No guard crosses an await. Ordinary
builds contain no private counter call (nm checked); the two preserved binaries have separate hashes.
Historical #7's ~157 requests/query is not the current checkout baseline.

| stage / query | allocations before | after | requested bytes before | after | diagnostic instructions before | after |
|---|---:|---:|---:|---:|---:|---:|
| outside stages | 88.153 | 88.139 | 3190.0 | 3198.3 | — | — |
| parameters | 4.000 | 2.000 | 75.4 | 64.0 | 2732 | 2130 |
| packaging | 0.097 | 0.097 | 72.7 | 72.7 | 48353 | 43594 |
| operation box | 3.000 | 0.000 | 72.0 | 0.0 | 5023 | 0 |
| job box | 3.000 | 3.000 | 72.0 | 96.0 | 5013 | 4986 |
| oneshot | 2.000 | 2.000 | 848.0 | 848.0 | 3740 | 3750 |
| receiver Rc | 2.000 | 2.000 | 80.0 | 80.0 | 3475 | 3546 |
| cancel hook | 2.000 | 2.000 | 80.0 | 80.0 | 3326 | 3396 |
| native future | 4.000 | 4.000 | 608.0 | 608.0 | 3715 | 3792 |
| worker service | 11.000 | 11.000 | 499.0 | 499.0 | 14549 | 14328 |
| reply publication | 2.000 | 2.000 | 784.0 | 784.0 | 3922 | 3927 |
| reply readers | 9.000 | 8.000 | 235.0 | 216.0 | 36738 | 36537 |
| driver | 9.039 | 9.043 | 345.2 | 345.4 | 44795 | 44779 |
| output box | 2.000 | 2.000 | 736.0 | 736.0 | 3540 | 3544 |
| reply send | 0.000 | 0.000 | 0.0 | 0.0 | 3446 | 3443 |

Total Rust requests **141.291 → 135.267 (−4.26%)**, bytes **7,697.8 → 7,627.5 (−0.91%)**;
A/A baseline 141.264 / 7,694.9. Fixed savings: three operation boxes + two parameter formatting requests
+ one reply width string. Outer job payload grows 24 B, so box traffic saves 48 B net/query. Residual/
waker/queue differences account for the small deviation from exactly six in process medians.

Detailed table/limits: docs/inline-first-7.md §5.1. Reproduction: bench/blocking/README.md, audit.py,
verify_audit.py. Final artifacts: counts.json, allocations.json, summary.json, stages.md, instructions.md,
fixtures.json, both *-manifest.json files, provenance.json, sparrow-instructions, sparrow-allocations,
macos-count, verification.json, OCS/t-suite/clippy/test/mutation logs. Defaults ON (owner, 2026-12-12); still pending: the
coordinator's quiet-window single-binary A/B (point/first-row/write/batch/scan, ladder, idle CPU and tail/
unrelated-task delay). No inline admission, public std change, commits, push, CHANGELOG or Docker.

## #1444 every may-reach-identity test through `interesting` — feature/1444 on feature/1183 (2026-12-12)

Worktree p-0710-1444, target t-0710-1444. Fable's §8a: `fields_may_reach_identity` (so `created_built` and
`packets::holds_members_of`), machine code's `pointer_may_reach_identity(…, false)` in the same commit,
`message_identities` (also skips objects that are no identity, #905) and the `lent.rs` stop walk ask
`heap::interesting`. Check mode compares with the tests before (`interesting(header & !INERT)`; the message walk runs
both filters). Machine code's inline test is a pre-filter: the `created` helper decides in Rust, so the twin's
effect is the helper calls it saves (test `machine_code_calls_the_created_helper_only_where_a_field_may_reach_an_identity`).

Proof: 7 new tests (6 of §8a plus the helper-call one), 4 mutations red. Destroy traces of the 417 programs of t/
and examples/ (tracked at b50cc51d8), base `git merge-base feature/1444 release/0710` = 458de483b against
feature/1444 (56bafc73b), release builds, each program on JIT and interpreter, the change with
`SPARROW_CORE_CHECK_INERT=1` (rerun for Fable's review; script, per-program table and traces in
t-0710-1444/traces/):

| category | programs |
|---|---:|
| no destroy on any run (empty trace): 234 exit 0; 100 exit 1 on all four runs (96 examples/bible pages that are rejected by design or modules without `main`, 4 extension sources without `main`); examples/port/text.ok exit 2 on all four; examples/web/hello.ok (a server) times out on all four | 336 |
| all four traces byte-identical | 69 |
| base = change once serials are replaced by their rank (fewer identities), JIT = interpreter on each side | 11 |
| differs: examples/web/guarded.ok, which varies run to run on the base too (concurrent tasks) | 1 |

The first comparison's "312 byte-identical" counted empty traces as identical, and its 9 varying programs were run
under the OCS run's load; alone, 8 of them are identical or rank-equal. guarded.ok repeated: 11 variants on the base,
58 of 60 change runs in the base's set; the destroyed types come in one order in all 120 runs, only the serials'
order varies. One exit status differed once (examples/fs/file/read_whole.ok, change-JIT): it shares notes.txt with
the examples beside it, which ran at the same time; alone, 12 of 12 runs exit 0. t/ on both engines with the
check; OCS full-release 1820/1820 on both engines (debug: the check on).

Counts: 11-ownership, 10-app and the async micro programs (`channel`, `spawn`, `async-await`) have no object over an
inert container: identities requested, packets dissolved and walk steps are equal before and after (the micro
programs use no resources at all); their instructions differ only by noise. The change shows in the 11 rank-equal
programs above (fewer identities).

## #1183 fix: a region met by a walk is never indexed or inert — fix/1183-inert-region (2026-12-12)

Found by #1183's debug tripwire in the interpreter-only build (`cargo test -p sparrow-core --no-default-features
--test region_payload`, the Wave wasm job): `region_push` met an INERT region. The interpreter (and
`SPARROW_CORE_PLAIN`) makes regions eagerly at `region.enter`; an object field of region type then holds an empty
region array, a walk through the object's fields reached it, found an empty index and made it inert. The JIT makes
a region at its first add, so the field held 0 there. Before #1183 the same walk cached the region's index (empty
or not) in the table, which went stale as the region filled.

Fix: `Heap::region_shaped` (an array of `1 + REGION_SLOTS` whose overflow slot is unbound or a `RegionValue`: no
value array has either) excludes regions, packets and lent holders from `inert_eligible`, and the walk treats one
like a map builder: its slots are pushed every time, no index, no summary (`Walked` record), not plain. Test
`a_region_met_by_a_walk_is_walked_every_time_and_never_inert` runs in both builds; mutation (detection off) red in
both and in `region_payload`.

## #1448 package.sh without --target under macOS bash 3.2 — feature/1448 (2026-12-12)

`tools/package.sh` expanded the empty `CARGO_TARGET` array as `"${CARGO_TARGET[@]}"`, which `/bin/bash` 3.2 under
`set -u` reports as unbound; now `${CARGO_TARGET[@]+"${CARGO_TARGET[@]}"}`. Checked under bash 3.2 (a cargo shim,
#1446's release binaries): with and without `--target`, with `--no-build`; the Mach-O guard still accepts them and
refuses a minos 11.0 binary. bash 5.2 (debian:12): same expansion, `bash -n`. `LICENSE_NAMES` is only expanded on
the Linux .deb/.rpm path and is never empty (tools/package-licenses.txt).

## #7 blocking native: investigation complete, implementation HOLD — feature/7 (2026-12-12)

Worktree p-0710-7, target t-0710-7. Owner D-7(a): research/plan only. Plan/report:
`/Volumes/SamsungSSD/stuff/okkama-docs/docs/design/7-inline-first-plan.md`.
Only runtime additions are gated SQLite devtrace counters + a mutation-tested unit test. No execution-policy,
50 µs spin, PREFETCH_FIRST_PAGE=false, ownership, cancellation or public API change. Standalone scheduling
example + fixtures/runner are under `sparrow-core/examples/blocking_counts.rs` and `bench/blocking/`.

Counts (release/fat LTO/one codegen unit, compile threads=0, lockf bench.lock, two independent groups of
seven N=4/12 differences): VM prepared point SELECT 245,560–248,563 instructions/query; API-unprepared
(warm implicit statement cache) 266,086–271,065; INSERT 89,615–90,155; batch100 8.13–8.29 M; scan1000
12.95–12.98 M. SHA-256(8 B) 6,359–6,475; streaming zlib 118,884–119,150; Zstd round trip 86,723–86,843;
1 KiB file write/open/close 496,868–504,679, with sync 706,505–716,464. Instructions are process-wide,
worker included. First VM pass mistakenly used --stats; archived for heap/GC only and repeated without it.
Normal instruction binaries are preserved separately from the allocation-stats build. Host-tools-only
CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_DEBUG=1 bypasses the local CLT tokio-macros LINKEDIT alignment defect.

Prepared point query: 2 awaited requests/replies + 1 release job; scan1000: 18 + 1; batch100: 102 + 0.
Both worker and VM already spin 50 µs. Actual VM prepared point query adds ~0.023 OS context switches/query
in group A, not a sleep/wake per message. The standalone cached native point operation: 3.34–3.94k inline,
36.93–38.00k sleeping worker, 26.88–40.68k spinning worker (+51% base/base spread). It is not an inline VM
A/B; the historical "quarter of time" remains unverified. Rust allocation/reallocation requests per VM
point query: ~157 prepared / ~168 API-unprepared; native transport alone adds ~1.032 requests / 96.23 bytes.
Recommendation: separately approve a scoped worker-first allocation/publication audit; history alone cannot
admit SQLite safely. Class limits, budgets/fairness targets, prefetch diagnostics and any implementation need owner decisions.

Artifacts: `t-0710-7/blocking/` — 1,316 instruction samples + hashes/preserved binaries, 658 separate allocation
samples, 84 diagnostic trace samples, tables, heap/GC pass, OCS and t-suite logs. Checksums independently
validated; native modes agree. Clippy passes; 638 core unit + 66 integration tests pass with six sandbox
socket failures excluded (unfiltered cargo test reports those failures; 5 ignored); doc tests zero/pass;
12 SQLite unit tests pass; counter mutation red/restore green; measurement/counter Python checks pass.
t/: 163 files / 51,334 checks on both engines pass. OCS SQLite subset 11/11 per engine passes including
throughput-lifetime; other 1,809 full-profile cases NOT_RUN, not a full gate pass. OCS validate/maps/diff checks pass.
The native fs subset was rerun on the same SamsungSSD volume as the VM fixture; final datasets and
checksums were revalidated, including the exact 1,024-byte VM file payload.
Quiet-window decomposition, idle CPU, p99/p99.9 fairness and the historical full implementation gates remain
future approval gates. No commits/push/CHANGELOG/Docker/PostgreSQL/MySQL work.

## #1446 macOS 12 target scoped to the CLI packages — feature/1446 (2026-12-12)

Worktree p-0710-1446, target t-0710-1446. #1173's workspace `[env] MACOSX_DEPLOYMENT_TARGET=12.0` also reached
host proc-macro dylibs; a 12.0 target makes ld-27106 emit chained fixups for them, and rustc's `dlopen` refused
the result (`libserde_derive…dylib: mis-aligned LINKEDIT string pool`, reproduced in an empty target dir with
the variable exported). Fix: the `[env]` entry is gone; `tools/cli-build.rs` emits
`cargo:rustc-env=MACOSX_DEPLOYMENT_TARGET=12.0` (cargo sets it on the rustc of okkama-cli, sparrow-cli,
blade-cli only; rustc passes `-mmacosx-version-min=12.0.0` to the link) next to the existing
`-Wl,-fixup_chains` for bins. Survives Make/package/PGO `RUSTFLAGS`; overrides an inherited variable.
Verified: fresh Makefile-flag release build (`--cfg okkama_release -C force-frame-pointers=yes`, three packages)
succeeds; okkama/sparrow/blade minos 12.0 + `LC_DYLD_CHAINED_FIXUPS`; `tools/package.sh --no-build` accepts them;
serde_derive, serde_repr, tokio_macros dylibs minos 11.0, `LC_DYLD_INFO`, no chains (as before #1173).
Separate defect found: `tools/package.sh` without `--target` fails under macOS `/bin/bash` 3.2
(`CARGO_TARGET[@]: unbound variable`, empty array under `set -u`); CI always passes `--target` on macOS.

## #1186 06-collections: int arrays as GC leaves, learned builder sizes — feature/1186 (2026-12-12)

Worktree p-0710-1186, target t-0710-1186, branch feature/1186 from release/0710 (with #1185 merged). Design: Fable
§9, CP0 okkama-docs `docs/design/0710-1186-cp0.md` (go); deviations in decisions.md.

- `heap::SMALLS` (bit 31, the header's last free bit): flat Int arrays of small ints are collector leaves, found
  by a tag scan when first marked, or born so (slice copy, flat concat, small-int sort, empty, removed/replaced).
  Debug/stress re-scan. Switch `SPARROW_CORE_SMALLS=0`.
- Learned builder sizes: JIT `builder.new` sites (`Jit::cold`, renamed from `batches`), hint = last length when the
  last two agreed within 2×, results ≥ 64 only, room taken at the first push. Switch `SPARROW_CORE_BUILDER_HINTS=0`.
- `--stats` lines: elements traced / scanned for smalls, arrays marked small, large builder buffers moved and bytes,
  hinted room unused.
- Counts, 06-collections, 20 repetitions (base = both switches off → default): elements traced 8 496 920 → 146 558
  (+4 407 940 scanned once), collections 50 → 41, large-buffer moves 1060 → 106, bytes moved 104 MB → 10 MB.
- Steady instructions per repetition ((N=12 − N=4)/8, threads 0, median of 5, one binary): 06 139.4 → 135.4 M
  (−2.9%); 10-app 668.6 → 670.2 (+0.24%); every other ladder program within ±0.1%. Timing (≤ 6 ms) is the quiet
  window's.

## #1184 float groups — feature/1184 (2026-12-12)

Worktree p-0710-1184, target t-0710-1184, branch feature/1184 from release/0710. Design: Fable §7, CP0
(okkama-docs/docs/design/0710-1184-cp0.md) and the CP1 ruling. Code: `sparrow-core/src/jit/float_group.rs`, hooks in
the float arms of `jit.rs`.

- `SPARROW_CORE_FLOAT_GROUPS=0|all|sinks`, default `sinks` (CP1). Sink = a checked result no later checked operation
  of the group carries; no liveness. Cold replay: inputs as block parameters, CLIF recompute, terminal slow path.
- Instructions retired (release builds, median of 5 after one discarded, `SPARROW_CORE_COMPILE_THREADS=0`), steady
  per repetition (N=12 − N=4)/8, CP1 table: 03-float 76.93M → −37.5% (cold −19.8%); micro `float` −2.2% per
  iteration, inside its spread (one group of 2). No other ladder program has a float group (devtrace); their machine
  code is identical to the base, and so is the whole ladder's under `0` (addresses masked).
- Frame: unchanged for Mandel.escape's published small-int version and inlined callers (test
  `grouping_keeps_the_frame`); the general version of a loop that already spills its floats around int helper calls
  takes one 16-byte slot more (the inputs live to the test).
- Open: the quiet-window time A/B through the switch (03-float, micro `float`, whole ladder).

General-version follow-up (2026-12-12, `4e3f682de`): one release `sparrow` built in `t-0710-1184`,
03-float using the same SPB/harness as above, with `SPARROW_CORE_SMALL_INTS=0` and
`SPARROW_CORE_COMPILE_THREADS=0`, groups `0` versus `sinks`; build and runs under `lockf -k bench.lock`.
Existing devtrace `code placed` events give `Mandel.escape` **1,236 → 1,328 bytes** (+92, +7.44%);
both runs print 1358606. Steady instructions per repetition ((N=12 − N=4)/8, median of 7 after a discarded
run): groups `0` **95.92M**, `sinks` **68.60M (−28.5%)**; base-against-base spread 0.001% (95.920M / 95.921M).
So the general version gains almost as much as the small-int one, despite the extra slot. Measured by the
coordinator outside Codex's sandbox (its `/usr/bin/time -l` is refused there).
Raw output, devtrace and binary/SPB hashes: `t-0710-1184/general-count/` (sibling target directory).

## #1443 a hard link to an extension is the same extension — feature/1443 (2026-12-12)

Worktree p-0710-1443, target t-0710-1443. `sparrow-core/src/ext.rs` loader: after `dlopen`, a per-handle map
(`LIBRARIES`) returns the first path's result (`describe`: descriptor + attach), so a hard link no longer fails
with "duplicate extension symbol … in two extensions". Tests (okkama-cli `tests/extensions.rs`, both engines):
`repeated_and_canonical_paths_share_one_descriptor` (repeat, symlink, hard link, all three; a copy keeps the
error text), `a_hard_link_to_an_attached_library_is_not_attached_again` now asserts the run succeeds. Mutation
(no handle map): both red.

## #1183 INERT header bit — feature/1183 from release/0710 (2026-12-12)

Worktree p-0710-1183, target t-0710-1183. CP0 (okkama-docs/docs/design/0710-1183-cp0.md) and Fable's verdict
(architecture note §8): bit 30, `set_inert` the only writer (eligibility checked in every build), one predicate
`heap::interesting` for the walk's pre-check, `may_hold_identity`, `may_reach_free`, `inherit_summary`; inheritance
at birth (slice, concat, map.new, map.merge, empty inherited slice index, shared empties); `MapValue::building`;
JIT region-add test `SUMMARY | INERT`; identity creation unchanged (#1444 routes the other copies, v0.7.11). The
array scan is a branch-free loop over headers. Reserves (index at `builder.push`, fused track/adopt) not taken:
the remaining steady cost of 11-ownership is the collector (about 40% of samples), not the walks.

Counts, 11-ownership (bench/ownership/ownership.ok), per repetition, base `release/0710` → change (release builds
with devtrace, both with `MACOSX_DEPLOYMENT_TARGET=11.0`, see below):

| counter | base | change |
|---|---:|---:|
| structure index built | 2 | 2 |
| structure index used | 607 | 337 |
| inert containers made at birth | — | 1 800 |
| resource graph walks | 1 210 | 940 |
| resource graph steps | 6 642 | 6 372 |
| summaries inherited / dropped | 2 999 / 3 000 | 2 099 / 2 100 |
| helper calls (`--stats`) | 7 799 | 7 529 |
| steady instructions (N=21 − N=1, medians of 7) | 75.36 M | 71.02 M (−5.8%) |

Fable's count target was −8%: missed by 2.2 points, remainder reported (rule against over-tuning). Ladder cold
instructions, medians of 11: −0.38%…+0.24% on 00–10, 11-ownership −1.4%.

Parity: destroy traces byte-identical, base against change and JIT against interpreter, on 415 of the 417 programs
of t/ and examples/ (incl. Bible), the change with `SPARROW_CORE_CHECK_INERT=1`. The other two
(examples/http/xmlrpc/greet.ok, examples/web/guarded.ok) vary run to run on the base too (concurrent tasks), and
the change gives only traces the base gives. t/ both engines with the check on; OCS full-release 1820/1820 on both
engines (debug build: the check is on).

Build note: since #1173 (`MACOSX_DEPLOYMENT_TARGET=12.0`), a fresh release target on this Mac (ld-27106) fails at
proc-macro dylibs (`mis-aligned LINKEDIT string pool`, serde_derive); reported to the coordinator. Measurements
here used `--config 'env.MACOSX_DEPLOYMENT_TARGET.value="11.0"'` for base and change alike.

## #1442 speculation never emits the function being compiled — feature/1442 on feature/457 (2026-12-12)

Worktree p-0710-1442, target t-0710-1442. `speculate` takes the function whose compile speculates and skips it: a
callee that calls it back (mutual recursion) reached it, and its unit was never installed (it stayed in
`pending`). Installed (published or placed) and pending functions were already skipped (`speculable`). New devtrace
counter `background units emitted`. Test: `ready_callees_tests::speculation_never_emits_the_function_being_compiled`
(pending after `compile(0)` is `[odd]` only; mutation: red).

Counts (`OKKAMA_DEV=jit`, functions compiled / background units emitted, before → after): chain-400 400/266 →
400/266, ownership.ok 16/12 → 16/12, 10-app 34/26 → 34/26: in these the demanded function of a cycle was already
pending from an earlier speculation. A fixture where it is not (main → a → b → even ⇄ odd, object methods,
`SPARROW_CORE_NO_INLINE='*'`): 11/6 → 10/5. Output identical on JIT and interpreter, before and after.

## #1396 The end's walk without O(d²) — feature/1396 (2026-12-12)

Worktree p-0710-1396, target t-0710-1396, branch feature/1396 from release/0710. Design: Fable, 0.7.10 architecture
note §13d (memo of proven frames for one epoch; `publish` untouched). Decisions: decisions.md, "The end's walk
remembers what it proved".

- `tasks::EndMemo` + `Runtime::end_epoch` (cold; Runtime 6272 → 6288 bytes). Bumps: `remove_waiter`,
  `Runtime::abandon` (all four ABANDONED sites), `drivers::inbox_settles` (collections, stream completion),
  `collect_at_safepoint`, `Runtime::end_new`. Switches: `SPARROW_CORE_END_MEMO=0` (old walk),
  `SPARROW_CORE_CHECK_END` (cross-check; default on in debug, set by the CLI root-cleanup and REPL harnesses).
- Stat line `end walk steps`. deep_chain.ok in a destroy at the end, both engines: 408 / 8 008 / 32 008 steps at
  200 / 4 000 / 16 000 deep (memo off: 21 114 / 8.0 M / 128.1 M). In main: 14.
- Instructions retired (release, same flags, median of 5, first run dropped, spread < 0.1%): deep_16000 at the end
  6 316 M → 1 702 M (= main_16000, 1 693 M); deep_4000 634 → 347 M; 200 deep unchanged (251 M).
- Ladder steady instructions (N=12 − N=4)/8, base vs change: every program within ±0.35% (03-float +0.33%,
  07-objects −0.35%; spread up to 0.6 M/it).
- Tests: unit (linear count; one per bump site with its mutation; cross-check), CLI deep_chain 200/4 000/16 000
  at the end and in main with step counts, leave_child.ok (cancel / Within / race leave a running child halfway up a
  300-deep unwind; end and scope; memo on and off).

- Micro cells, instructions per iteration ((N=120k − N=40k)/80k, median of 7): cancel −0.06%,
  cancel-async-cleanup +0.03%, async-await +0.06%, spawn −0.04%, event-wake +0.28%; channel is bimodal on its own
  (base 1 704–1 814 across three batches, change 1 795–1 803). The INBOX bump first sat in `drive`'s loop (channel
  +0.6% in a quiet batch) and was moved to the collection and stream arms.

Open: the coordinator's quiet-window micro A/B of the async cells (cancel, cancel-async-cleanup, channel, event-wake).

## #1185 memory — feature/1185 (2026-12-12)

Worktree p-0710-1185, target t-0710-1185, branch feature/1185 from release/0710. Design: Fable §5
(okkama-docs/docs/design/0710-fable-architecture.md); levers 1 and 2 measured and rejected (decisions.md).

- Step 0: `--stats` lines `heap pages, peak bytes`, `heap empty pages kept, peak`, `heap large objects, peak bytes`,
  `heap mark work list, peak bytes`, `heap liveness map, peak bytes` (`HeapStats::peaks`; with #457's
  `machine code, committed bytes`).
- Mark slices (`SPARROW_CORE_MARK_SLICES=0` off) and the compiled unit's context dropped after codegen
  (`SPARROW_CORE_KEEP_UNIT_CONTEXT=1` off). Both on by default. `Heap` and `Jit` keep their sizes (the cold fields
  are boxed in `Heap::memory`), so `runtime::layout_tests` is unchanged.
- Peak footprint, plain release build, median of 7, one binary: base (both switches off) → default. 01–03 and 07
  −0.2…−0.3 MB, 05 14.62 → 14.21, 06 19.92 → 18.02, 08 19.33 → 15.94, 09 9.11 → 8.86, 10-app 15.14 → 13.30,
  11 19.61 → 17.84, bench/startup cli.ok 27.26 → 19.56; 00-hello 4.51 → 4.52; 04-bigint 15.57 → 15.76 (+0.18 MB,
  from the context release with the worker on; equal with `SPARROW_CORE_COMPILE_THREADS=0`). Instructions: no
  program up; 06 −2.0%, 08 −1.5%, cli −1.0%, 11 −0.7%. The full table is in the commit body.
- Rejected with numbers: idle retirement of the compile worker, the `cycle` rule for empty pages (decisions.md).
- Open: the ≤ 5 MB hello and 1.5× Go targets are not reached on a plain build (binary pages, D-1185; the compile
  worker's remaining cost). The coordinator times both switches in the quiet window.

## #457 JIT code pages — feature/457 (2026-12-12)

Worktree p-0710-457, target t-0710-457, branch feature/457 from release/0710. Design: Fable,
okkama-docs/docs/design/0710-fable-architecture.md §#457 (Stage A and the Stage B prototype); one deviation below.

- Stage A (always on): devtrace `functions placed`, `code memory: tail bytes`, read-only and data memory apart
  from code; `--stats` line `machine code, committed bytes` (now `code_memory::Committed`); `bench/jit-pages/`
  (`chain.py` the 400-method chain, `pages.py` the table, README).
- Stage B (removed by #1453), `SPARROW_CORE_CODE_BATCH=callees|page`, **default off**: with background codegen a first compile
  (`compile_ordinary`, also through `take_pending`) defines after itself up to 16 riders (static callees left lazy,
  breadth first, ≤64 SPB instructions, 64-byte aligned) while their code fits in the room left on its last page
  (`Meter::room`, from the allocator), then one finalization. `callees` takes only units speculation emitted
  (completed: waited for or compiled on the VM thread); `page` also emits callees for the batch.
- Deviation from Fable's rule 7: riders are **parked, not published**: registered (maps, ranges) with the batch,
  published at their first call (`take_parked`) unless stale then (a lazy callee published since: compiled again
  under an anonymous FuncId, as a stale background unit is) or background codegen is no longer allowed (a
  budget or polling since). Publication order and timing, staleness and every published function's code stay
  those of today; Fable's rule-4 exclusion of riders naming earlier riders is not needed.
- `Jit` size unchanged (layout pin): the state is in `Box<Batches>` in the slot of `compile_threads`, now a byte.

Counts (release build with devtrace, macOS arm64 16 KiB pages; `pages.py`, committed code bytes off → callees →
page; instructions retired, median of 7, off → callees):

| fixture | off | callees | page | riders never called (callees) | instructions |
|---|---:|---:|---:|---:|---|
| chain-400 (NO_INLINE) | 6 553 600 (400 fin.) | 2 195 456 (134) | 409 600 (25) | 0 | −1.4% |
| 00-hello | 65 536 | 16 384 | 16 384 | 0 | −1.7% |
| 06-collections | 475 136 | 344 064 | 327 680 | 1 | −0.3% |
| 08-roles | 327 680 | 229 376 | 229 376 | 1 | −0.1% |
| 10-app | 491 520 | 147 456 | 147 456 | 3 | 0.0% |
| 11-ownership = bench/ownership | 245 760 | 81 920 | 65 536 | 1 | −0.4% |
| bible/25-section | 114 688 | 81 920 | 49 152 | 0 | +0.2% |
| startup/cli (#1404) | 1 359 872 | 1 048 576 | 1 032 192 | 11 | +0.2% |

Instructions retired are of the whole process (worker included); their run-to-run spread is ±1–2% (25-section
90.4–92.0 M off, 90.4–93.0 M callees), so no difference shows beyond noise. `functions compiled` is unchanged
under `callees` on every fixture; `page` compiles one more on 06, 08 and 11 and
one fewer on the CLI. Off equals v0.7.9's counters. Riders never called are units speculation compiled anyway;
they sit in room that was committed anyway.

Open: the quiet-window ladder A/B (off vs callees) by the coordinator; then the default (my proposal: `callees`)
and whether `page` stays. Seen, not changed: speculation emits the demanded function itself when a callee calls
it back (mutual recursion), a unit never installed.

## #1222 JIT literals shared across inline sites — feature/1222 (2026-12-12)

Worktree p-0710-1222, target t-0710-1222. `Runtime::literals` (`literals.rs`): literals by `(function, pc)`,
engine texts by content; JIT (`Const`, `Trap`, failure texts) and interpreter (`make_plan`) both use it.
Runtime size pin 6272 → 6280 (cold part only). Tests `jit/shared_constants_tests.rs` (inline sites, closure entry,
dropped unit, GC stress, engines, two runtimes, session extend; mutations: pc-only key, no lookup, no root).
`alloc runtime string` (sparrow --stats), base → change, interpreter in brackets: probe (8 callers × 12 inline
sites of one literal) 298 → 203 (202); 05-strings 270026 → 270024 (270022); 10-app 330103 → 330086 (330078).
The remainder is engine texts (1–2) and literals of code compiled but never run (devtrace `runtime`: literals made
vs interpreter: 98/98, 16/15, 29/23). Instructions retired of 10-app within noise (≈ +0.1%).

## #1300 large `@byte` without a copy — feature/1300 from feature/1289 (2026-12-12)

Worktree p-0710-1300, target t-0710-1300. Revision 2 of `okk_extras` (§13c): retained view + adopted block.

- Heap pins (roots, released at the next collection, handed to the pin at `Heap::drop`), `ByteBlock`/`adopt_bytes`;
  host entries in `native_ext/values.rs`; SDK `HeldBytes`/`HostBytes` (owner's names; guarded in the macros); switch `OKKAMA_EXT_BYTES_VIEW=0`.
- Proof (counts, okkama-cli `rust_large_bytes_cross_without_a_copy_with_the_new_types`, both engines): 68 MiB
  result + the same value as an argument: new types 0 copies / 0 bytes on the VM thread; old types 2 / 136 MiB;
  switch off 2 / 136 MiB; checked mode 3 / 204 MiB (every view copied), same values.
- Host tests: pin survives collections (mutation "no root" fails), released pin unrooted, runtime dropped while
  execute reads a pin (mutation "no hand-over" fails/crashes), adopted block = `allocate_bytes` for every padding.
- Instructions (release host, debug sample extension, `/usr/bin/time -l`, median of 5 after a discarded run,
  under the bench lock): 68 MiB result + argument with the new types 17 104.4 M, the same binary with
  `OKKAMA_EXT_BYTES_VIEW=0` 17 158.9 M (−54.6 M, the two copies; base-against-base spread ±2 M).
- Sanity only (shared machine): a 1 ms ticker's longest gap around a 48 MiB probe and a 68 MiB result: 2.8–3.5 ms
  with the view and block (the ticker's own baseline), 5.9–8.3 ms with the copies. The quiet-window figure is the
  coordinator's.
- Cross-version: released v0.7.9 runs the new-SDK sample on the copy path (`is_view` false); this host runs an
  extension built against crates.io okkama-ext 0.1.0 unchanged, both engines.

## #1289 cancellation notification — feature/1289 from feature/1321 (2026-12-12)

Worktree p-0710-1289, target t-0710-1289. Revision 1 of `okk_extras`: `cancel_watch`/`cancel_unwatch` (§13b).

- Host: listener under the call's lock, fired at once on task cancellation and teardown (VM thread), by one process
  ticker within 2 ms on a run interruption; `OKKAMA_EXT_CANCEL_WATCH=0` offers the entries null.
- SDK: `Cancel`'s `on_cancel`/`fd`/`wait` use the entries when offered, the watcher thread otherwise.
- Proof (counts): the frozen-socket sample (okkama-cli tests/extensions.rs) on both engines: `future.cancel()` and
  `Within(300 ms)` release the call with 0 SDK watcher threads and 2 host registrations, and with 1 watcher
  thread and 0 host registrations under the switch; `--timeout 0.3` releases it with one host ticker (devtrace)
  or none under the switch. Released v0.7.9 × this SDK: watcher path, works. Latency (debug, busy machine,
  sanity only): cancel 0.3–0.8 ms told vs 0.5–2.8 ms watcher; Within 302–306 ms either way.
- docs/extensions.md: revision 1, the SDK text, and the stale "Not published yet" section (0.1.0 is on crates.io;
  the extras go out as 0.1.1).

## #1321 extension ABI evolution — feature/1321 from release/0710 (2026-12-12)

Worktree p-0710-1321, target t-0710-1321. Mechanism only (no entries); contract: Fable's 0710 note §13a.

- okkama-ext-abi: `okk_extras` (size 8), `okk_attach`, `OKK_EXTRAS_REVISION = 0`, header extras section with rules
  1–8, reserved `okkama_extension*` symbols, descriptor's first 8 bytes, never unloaded. Header tests: ABI 1 hash
  unchanged; `extras_only_ever_append`.
- sparrow-core: `EXTRAS` table, attach in the loader (once per handle, status checked), `ext::extras()`.
- okkama-ext/-macros: generated `okkama_extension_attach` (always OK), `okkama_ext::extras::{revision, size}`,
  internal `get::<E: Entry>()`; tests/extras.rs (old host, malformed tables, new host, once).
- okkama-cli tests/extensions.rs: C attach sample (attach.c) on both engines, named twice and via symlink; hard
  link attached once (devtrace); refused descriptor never attached; non-OK attach refuses the library; Rust sample
  sees revision 0 in a sync call and a blocking job.
- The four combinations, macOS arm64: old host = the v0.7.9 release archive, new extension (Rust sample and C
  attach sample) runs, attach never called; new host × an extension built against crates.io okkama-ext 0.1.0 runs
  (both engines, plain/checked). Rows added to docs/extensions.md's tested table.
- Open: the brief said "revision 1"; §13a says 0 = no entries, taken. SDK needs 0.1.1 before publishing again.

## #1173 process startup attribution — feature/1173, release/0710 (2026-12-12)

Worktree `p-0710-1173`, target `t-0710-1173`, base `f22c1721a` (v0.7.9). Investigation followed by
the owner's 2026-12-12 choice: **chained fixups only; minimum macOS 12.0 instead of 11.0**, for
both arm64 and x86_64. Direct `/usr/lib/system` binding is rejected: its internal component partition
is outside the accepted compatibility contract. No runtime, dependency, CLI behavior, toolchain, CHANGELOG,
commit or push change. The temporary experimental `sparrow-cli/build.rs` remains removed.
#1146's wall-time conclusion is not revisited: no wall-time result is evidence here.

- [x] Reproduce the instruction gap on binaries built in this lane, release / fat LTO / one codegen unit.
- [x] Attribute imports/binding, rebasing, image loading, constructors, Rust initialization and CLI work.
- [x] Test a substantial optimization on the complete Sparrow, without removing a subsystem.
- [x] Retain the measurement tool and raw samples; verify the measurement guard with a red/green mutation.
- [x] Owner chose chained fixups alone and macOS 12.0; retain the normal libSystem umbrella.
- [x] Verify final shipping release-profile A/B, Mach-O contract, clippy and packaging.
- [ ] Complete affected-crate runtime tests without sandbox restrictions (TCP listeners, ps and time(1)
  counters and controlling TTY are denied; the unrestricted retry could not be authorized). See the final test results below.

### Measurement and provenance

Apple M2 Max, macOS 27.2.1 (26B131), rustc 1.97.1 (8bab26f4f), Apple clang 21.0.0, SDK 27.2,
ld 27106.1; no toolchain change. Builds: `CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1173
cargo build --release --offline -j 4 -p sparrow-cli` from `okkama-rs`. No `RUSTFLAGS` for the base or the
successful variants; experimental linker arguments were scoped to the executable by its temporary build script.
These are ordinary `cargo build --release` binaries (development instrumentation compiled in, disabled at run time),
not packaging's `--cfg okkama_release` builds. The final packaging-profile A/B is recorded separately below.

`/usr/bin/time -l` cannot print counters in the Codex sandbox: `sysctl kern.clockrate: Operation not permitted`;
the escalation request failed with `approval request failed`. The fallback stays inside the sandbox:
`tools/profile/macos-startup-count.c` reads the waitable, exited child's
`proc_pid_rusage(RUSAGE_INFO_V4).ri_instructions`, then reaps it. It includes the short pre-exec child stub;
all comparisons use the same helper. It records page-ins and lifetime maximum physical footprint too, never
elapsed time. This is an OS instruction counter, not a wall-time-derived estimate. A direct time(1) cross-check
is outstanding. Three warmups per binary for the attribution campaigns; 51 shuffled rounds, seed 1173.
The standalone A/B tool uses one warmup and checks equal exit status, stdout and stderr on every run.

Raw samples, binaries and diagnostic scripts live in
`/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1173/startup/`: `attribution-final.json`,
`mimalloc-loader-final.json`, `loader-control-final.json`, `chains-final.json`, `direct-final.json`,
`direct-chains-final.json`, `signing-final.json`;
the JSON A/B reports include executable SHA-256s. `sparrow-base`, `sparrow-direct`, `sparrow-chains`
preserve the actual measured artifacts. Diagnostic patches affect copies only, followed by ad-hoc signing:
an arm64 `mov w0, #0; ret` at LC_MAIN or the Rust main symbol separates loader / std / CLI work;
returning at the four initializer entry points separates constructors. For loader-only controls, initializer
and TLS-descriptor sections become regular unnamed data; selected LC_DYLD_INFO_ONLY stream sizes become zero.
These copies never execute runtime code and are not executable distributions. All reported samples exited 0;
early malformed-patch trials that aborted in dyld were discarded. `experiments.py`, `isolate.py` and
`bind-isolate.py` in that directory retain the diagnostic recipes, with the final valid controls in the JSON.

### Attribution (millions of retired instructions, medians)

The same-session main comparison is Sparrow `--version` **31.922M**, empty Rust + mimalloc **17.067M**:
**14.855M** excess. Empty C is 11.594M, empty Rust 15.737M. A Rust binary with the C entry point patched to
return still takes 15.623M: the extra cost is already in loading its imports, before std's Rust entry code.

Matched loader-only controls compare the full image with the minimal mimalloc image. The contribution of binds
is the difference with only bind streams disabled; rebases use the corresponding no-bind/no-fixup pair. These
are conditional A/B deltas, not profiler samples. Medians from separate campaigns need not sum exactly.

| Cause | Full Sparrow | Minimal Rust + mimalloc | Contribution to the excess | Evidence |
|---|---:|---:|---:|---|
| dyld symbol binding (including nominally lazy imports) | 15.698M | 4.454M | **11.244M (~76%)** | loader-only control minus no-bind; C with Sparrow's 268 explicit imports reaches 26.049M before main |
| dyld rebase processing / pages reached by it | 3.198M | 0.149M | **3.049M (~21%)** | no-bind minus no-fixup; 100k synthetic classic rebases add ~9.6M, chained pointers add <0.2M |
| common loading / metadata / pages / signing residual | 12.157M | 11.926M | ~0.231M | no fixups, constructors or Rust entry; includes all unseparated loader effects |
| static constructors | ~0.331M | ~0.308M | ~0.023M | same image, initializer entry instructions replaced by ret |
| std init/exit + CLI/shutdown after Rust main | ~0.503M | ~0.230M | ~0.273M | C entry vs Rust main return vs normal invocation |
| **Attributed excess** | | | **~14.82M** | measured excess 14.855M; ~0.03M difference between campaign medians |

For the full image, C-entry return is 31.419M, Rust-main return 31.711M, normal `--version` 31.922M:
std init/exit ~0.292M, CLI/shutdown ~0.211M. The four current initializer symbols are `_do_library_init`,
`___GLOBAL_init_65535`, `_mi_process_attach`, `___GLOBAL_init_101`; their aggregate is small, as #1146 found.

Structural checks: empty C/Rust load 82 images; Sparrow loads 84, adding libiconv/libcharset. Empty C explicitly
linked with iconv stays at ~11.6M: image count itself does not explain the gap. Sparrow has 26,560 rebases,
66 eager bind locations and 260 lazy binds; 25,294 of the rebases are in `__DATA_CONST,__const`.
Empty Rust has 577 / 6 / 67. `__DATA_CONST` is 655,360 bytes
(`__const` 653,600), `__DATA` 180,224 bytes, TLS initialized/BSS 352/1,504 bytes. Empty Rust's
`__DATA_CONST` is 16,384 bytes. Plain 20 MB TEXT, DATA and zero-fill C probes all remain around 11.7–11.8M;
size/zero-fill alone is not the missing work. Hiding unwind metadata or TLS descriptors in return-only copies
changes no material count. Steady measurement page-ins are zero. This does **not** isolate cold kernel
code-signing validation: it stays in the residual, not a claimed zero-cost component.
Re-signing an otherwise unmodified Sparrow is a control for the diagnostic patches: 31.898M → 31.925M
in 51 shuffled runs (+0.027M, immaterial to this gap). This bounds re-signing's warm-run effect only.

`DYLD_PRINT_LIBRARIES` and `DYLD_PRINT_INITIALIZERS` work; `DYLD_PRINT_STATISTICS` and
`DYLD_PRINT_STATISTICS_DETAILS` emit nothing on this OS. The observed mechanism agrees with Apple's dyld source:
[JustInTimeLoader::applyFixups](https://github.com/apple-oss-distributions/dyld/blob/main/dyld/JustInTimeLoader.cpp)
builds bind targets before initializers, and
[Loader::resolveSymbol / hasExportedSymbol](https://github.com/apple-oss-distributions/dyld/blob/main/dyld/Loader.cpp)
search re-exported dependents. The source is explanatory evidence, not a profile of this installed dyld version.

### Historical optimization experiments (before the owner's choice)

| Complete Sparrow variant | Before | After | Delta | Status / tradeoff |
|---|---:|---:|---:|---|
| only `_main` exported | ~31.9M | ~31.9M | none | discarded: 978 exports become 1, but code/imports/fixups do not change |
| chained fixups, min OS still 11.0 | 31.903M | 27.663M | **−4.240M (−13.3%)** | investigation only: #1146 had deferred this option; no macOS 11 compatibility established |
| directly bind libSystem's component dylibs | 31.875M | 19.830M | **−12.045M (−37.8%)** | prototype only: same 26,560/66/260 fixups; compatibility decision required |
| direct binding + chained fixups | 31.901M | 16.956M | **−14.945M (−46.8%)** | prototype only; the two gains overlap, so do not add the separate percentages |

The direct-binding prototype adds SDK `usr/lib/system` to native library search paths and puts
`system_c`, `system_kernel`, `system_malloc`, `system_pthread`, `system_platform`, `system_m`, `dyld`
before the usual libSystem at link time. It keeps libSystem and all runtime subsystems. It loads the same
84 images but has 9 direct LC_LOAD_DYLIB entries instead of 2. `direct-link-build.rs` in the target scratch
directory retains the exact prototype. It currently hardcodes this lane's SDK path and is not suitable as
production build logic. The gain demonstrates expensive re-export symbol lookup, not fewer loaded images.

Owner decision (2026-12-12): adopt chained fixups alone, raise the minimum macOS to 12.0 on
both architectures, and retain the libSystem umbrella. Only macOS 27.2.1 arm64 was used for the
attribution; the component-library prototype never established older-OS or x86_64 compatibility.
No dependency removal, private-symbol export restriction, custom allocator or CLI semantic change
is justified by this profile.

### Shipping implementation and final verification

- Cargo's deployment environment is pinned to 12.0, including native C dependencies.
  `okkama-cli`, `sparrow-cli` and `blade-cli` share `okkama-rs/tools/cli-build.rs`, which emits
  `cargo:rustc-link-arg-bins=-Wl,-fixup_chains` only for target OS macOS. This covers ordinary Cargo,
  Make/build/install, `tools/package.sh` (arm64 and Intel `packages.yml` jobs) and both PGO stages,
  including their `RUSTFLAGS` overrides. README and LLM-GUIDE state macOS 12.0 minimum.
- Audit: `install.sh` delegates builds to Make; `install-pgo` delegates to the two-stage PGO script.
  The existing `okkama-wasm/build.rs` is unchanged. `bench/micro/toolchain.sh`,
  `tools/docker/Dockerfile` and `tools/docker/runtime` are Linux-only; they and Linux/wasm compiler/linker
  flags are unchanged. No shipping config previously stated 11.0: it was Rust's arm64 default;
  old attribution reports above retain their historical version.
- Packaging refuses macOS inputs without `LC_DYLD_CHAINED_FIXUPS` and `LC_BUILD_VERSION minos 12.0`,
  including `--no-build`. The actual baseline (classic fixups / minos 11.0) is rejected as intended.
- A target-wide `RUSTFLAGS=-C link-arg=-Wl,-fixup_chains` trial failed: `tokio-macros` built, but
  `dlopen` refused its dylib with `mis-aligned LINKEDIT string pool, fileOffset=0x001FD78C`, surfacing
  as Rust E0463 (`can't find crate for tokio_macros`). Scoping the flag to executable links avoids forcing
  this on host proc-macro dylibs. The failed build log and dylib are retained under the lane's target;
  no dependency source was changed.


Final release-profile A/B (this continuation, not the prototypes): both builds use fat LTO / one codegen
unit, `--cfg okkama_release -C force-frame-pointers=yes`. Baseline: `cargo build --release --offline
--locked -j 4 -p okkama-cli -p sparrow-cli -p blade-cli` from `okkama-rs`, with those `RUSTFLAGS` before
the shipping changes. Candidate: `CARGO_TARGET_DIR=<target> CARGO_BUILD_JOBS=4 make build
CARGO='cargo --offline --locked'`. Both use the same fixed lane target. Each pair: one warmup per file,
**51 shuffled rounds, seed 1173**, the retained RUSAGE counter, identical successful status/stdout/stderr.

| Command | Before: classic / minos 11.0 | After: chains / minos 12.0 | Saved instructions | Change |
|---|---:|---:|---:|---:|
| `okkama --version` | 33,297,271 | 28,153,460 | 5,143,811 | **−15.45%** |
| `sparrow --version` | 31,920,636 | 27,654,469 | 4,266,167 | **−13.36%** |

These are retired-instruction medians, not elapsed time. Raw reports and SHA-256s:
`<target>/startup/{okkama,sparrow}-release-chains12.json`; preserved binaries:
`{okkama,sparrow,blade}-release-before` and `-release-chains12` in that directory. All 51 samples of each
baseline report 0 page-ins; all 51 candidate samples report 8. This OS-counter difference is recorded,
not converted to a wall-time claim or assigned a cause by this A/B.

`otool -l` on all three candidate release binaries confirms `LC_DYLD_CHAINED_FIXUPS`, no
`LC_DYLD_INFO_ONLY`, and `LC_BUILD_VERSION minos 12.0`. `otool -L` confirms exactly the same two
direct dependencies as the baseline: libiconv and libSystem; no `/usr/lib/system/` components.
`tools/package.sh --no-build --out <target>/startup/package-chains12` PASS. Extracted, stripped,
re-signed archive binaries all pass the same load-command checks, `codesign --verify --strict` and
`--version`. Package-guard probes independently reject missing chains and minos 11.0/13.0 and accept
chains + minos 12.0. Shared build-script target probes emit the flag for macOS and no flag for
Linux, WASI or unknown targets.
A minimal Cargo crate using the exact shared build script and repository Cargo config built successfully
for `aarch64-apple-darwin` and `x86_64-apple-darwin`; both Mach-O files have chains and minos 12.0.
The same crate passes `cargo check` for wasm32 and x86_64 Linux; verbose commands confirm the previous
frame-pointer flag and no macOS linker argument. Artifacts/log: `startup/chains-contract`,
`startup/contract-<triple>.loads`, `startup/cargo-contract.log`. Full CLI builds, tests and performance
measurements here are native arm64; neither a full Intel CLI package nor execution on macOS 12 was tested.

- Shipping-tree `cargo clippy --offline --locked -j 4 -p okkama-cli -p sparrow-cli -p blade-cli
  --all-targets -- -D warnings` PASS (`startup/clippy-chains12.log`).
- Initial `cargo test --offline --locked -j 4 -p okkama-cli -p sparrow-cli -p blade-cli` stops at
  `okkama-cli/tests/cli.rs`: 125 pass, 4 fail on `Cannot bind TCP listener`, `permission_denied`:
  `a_handlers_panic_still_ends_the_server`, `a_shared_clients_opening_keeps_nothing_of_a_request_that_left`,
  `an_http_clients_clock_and_resolver_end_with_its_scope`, `http_clients_leave_nothing_to_the_root`.
  A focused re-run of the first case confirms the denied `runtime/network@1::tcp_bound/4` operation.
  An escalated repeat was rejected with `approval request failed`; Docker is prohibited by the task.
  No test expectation or product source was changed to mask these environment failures.
  Initial log: `startup/tests-chains12.log`; continuation uses `--no-fail-fast` and skips only those
  four already diagnosed cases (`startup/tests-chains12-remaining.log`).
- Additional sandbox failures in the continuation: `native_budgets::a_join_past_the_memory_budget_is_stopped_before_it_is_built`
  reaches the intended memory-budget refusal but cannot parse RSS from sandboxed `/usr/bin/time -l`
  (`expect("peak memory")`; the same unavailable time(1) counters motivated #1173's RUSAGE helper).
  `parallel_map::{item_failure_preserves_spawn_diagnostic_and_stops_later_items,
  inline_map_contracts_leave_no_workers_after_success_cancel_or_dispatch_failure}` both fail while starting
  `ps -ax -o command` with OS error 1 / PermissionDenied, before checking that no workers remain.
- Remaining host-dependent failures: five `signals` tests cannot reserve a TCP port (`bind` PermissionDenied;
  the four later tests encounter the poisoned port mutex); three `test_workers` cases cannot start `ps`.
  `terminal_pty::terminal_reads_survive_cancellation_and_resizes_report_geometry` cannot open the controlling
  terminal. Re-running it with `TERM=xterm-256color` and a PTY-equipped executor still fails; a minimal Python
  `pty.fork()` probe independently confirms `/dev/tty` open returns PermissionError(1, "Operation not permitted").
- The `repl::the_up_arrow_recalls_the_previous_input` failure was ordinary environment setup (`TERM=dumb`),
  resolved without source changes: `TERM=xterm-256color cargo test --offline --locked -j 4 -p okkama-cli
  --test repl the_up_arrow_recalls_the_previous_input -- --exact --nocapture` PASS
  (`startup/test-repl-term.log`).
- Final unique Rust-test status across the **67 targets / 708 tests**: **692 pass, 16 blocked by the sandbox**;
  no ignored tests. `blade-cli` 11/11 PASS; `sparrow-cli` 14 CLI + 1 extension = 15/15 PASS;
  `okkama-cli` 666 pass, 16 blocked (9 TCP/signal, 5 ps, 1 time(1) RSS, 1 controlling TTY).
  The continuation itself reports 691 pass / 13 fail / 4 filtered, with its one TERM-related failure
  subsequently passing above. Full unrestricted cargo-test verification remains unchecked; these runs are
  not reported as a green suite. No runtime/compiler changes were made to work around host restrictions.
- Final counter compilation with `clang -O2 -Wall -Wextra -Werror`, all 5 measurement-protocol tests,
  `conformance/ocs validate` (1820 cases), `python3 tools/map/gen.py --check` and `git diff --check` PASS.
  No cargo fmt, workspace-wide command, Docker execution, CHANGELOG edit, commit or push.


### Verification and separate finding

- Prototype: `cargo clippy --offline -j 4 -p sparrow-cli --all-targets -- -D warnings` PASS;
  `cargo test --offline -j 4 -p sparrow-cli` PASS, 14 CLI tests + 1 native-extension integration test.
  These checks do not establish cross-version macOS compatibility.
- `clang -O2 -Wall -Wextra -Werror tools/profile/macos-startup-count.c -o <target>/startup-count` PASS.
  Native counter smoke checks: child status 0, 7, SIGTERM → 143, missing executable → 127 PASS; a scratch
  mutant forcing a zero instruction count is rejected. No counter failure is reported as a performance gain.
  `python3 tools/profile/test_macos_startup.py` PASS (5 tests). Removing the warmup output-equivalence guard
  produces two intended assertion failures; restored and touched, 5/5 pass.
- `conformance/ocs validate` PASS (1820 cases); `python3 tools/map/gen.py --check` PASS after removing
  instrumentation (`files.md` and `rules.md` current); `git diff --check` PASS.
  Runtime/compiler sources are unchanged, so the runtime/compiler t/ and two-engine OCS runs are not claimed.
- Optional coordinator follow-up outside this instruction-count task: wall-time checks of the shipped
  `--version` commands and trivial programs in a quiet window, after a counter cross-check against
  `/usr/bin/time -l` outside the sandbox. No milliseconds are inferred from these instruction savings.

Separate tool finding, not fixed (#1172 is separate): CLT's `dyld_info -fixups` rejects a runnable minimal
release Rust+mimalloc executable with `mis-aligned LINKEDIT string pool, fileOffset=0x000650B4`;
`-no_validate` traps instead. Repro sources are `<target>/startup/probes/{Cargo.toml,main.rs,Cargo.lock}`:
standalone package with `mimalloc = { version = "0.1.52", default-features = false }`, a MiMalloc global
allocator, empty `fn main() {}`, and the same fat-LTO/one-unit release profile (`[[bin]] name = "empty-mimalloc",
path = "main.rs"`). From the repository root (not `okkama-rs`, to avoid its new Cargo configuration):

```sh
CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1173 MACOSX_DEPLOYMENT_TARGET=11.0 RUSTFLAGS= \
  cargo build --release --offline -j 4 -p startup-probes \
  --manifest-path /Volumes/SamsungSSD/stuff/okkama-work/t-0710-1173/startup/probes/Cargo.toml
/Volumes/SamsungSSD/stuff/okkama-work/t-0710-1173/release/empty-mimalloc
xcrun dyld_info -fixups /Volumes/SamsungSSD/stuff/okkama-work/t-0710-1173/release/empty-mimalloc
# Also: xcrun dyld_info -no_validate -fixups <same executable> (traps).
```

The program exits 0, both before/after ad-hoc signing and `strip -S`; the inspector still refuses it.
The preserved `startup/mimalloc-control` reproduces the same `-fixups` error in this continuation too.
Owner will file the separate ticket; no inspector fix or new ticket is included in #1173.
It prevented a trustworthy dyld_info fixup count for that minimal probe, not the loader-control instruction A/B.

Artifact-restoration precaution: removing an auto-discovered experimental `build.rs` and running cargo build
reported a fresh build while the output still had the previous experiment's LC_LOAD_DYLIB/fixup commands.
Touching `sparrow-cli/src/main.rs` forced relinking; no source text changed. Always inspect/hash the output,
rather than interpreting cargo's "Finished" as proof that a linker-flag experiment was reverted.
Before the shipping change, the restored investigation release binary was byte-identical to `sparrow-base`, SHA-256
`889500ce360e6e5e20687c9366f085a2181dbc3e3d4f70901802cba2d14c3662`;
it had the original two direct dylibs and LC_DYLD_INFO_ONLY. Investigation clippy and tests were rerun
after removing the experimental build script. The shipping binaries recorded above supersede that output.

## Release 0.7.9 — release/079 (2026-12-12)

Contents:
- Language: role equality #1348–#1352 (roles never compare; constructor-directed ADT equality, symmetric DEC-04;
  generic obligations and CAS), #1439; literal subpatterns #1241; guards #1242 with `case _ if`; variant map keys
  #289; `...` stubs #1402; exact based literals #1433; argument order #1434; hidden const #1435; run without main
  #1436; const difference #1437; role-pattern diagnostic #1438.
- std: `\p{…}` #1220; role-equality migration #1351 (os/port, url/value, html/events, xml/parse).
- Conformance: the language gate #1400 (234 contracts, 1658 language cases, every negative with line and control;
  blocking Wave job, PR check `ocs changed`); OCS check mode analyses tests #1440.

Verification before the PR (local, release build of the tree):
- full-release OCS 1820/1820 on JIT and interpreter;
- `ocs gate --profile language-core` PASSED;
- t/ (51 334 tests) on sparrow and sparrow-interp;
- micro check 779 programs, examples 76, Bible examples 253, agents 122/122, std fmt;
- Bible rebuilt with 0.7.9.

Micro A/B 0.7.8 → 0.7.9 (toolchains tc-0780-rc-s1/s2 vs tc-0790-rc-s1/s2): 24 reliable pairs of 66, all noise,
geomean −0.11%. Report: okkama-docs/benchmarks/reports/2026-12-12-v0.7.9/micro.html. The next baseline is
tc-0790-rc-s1/s2.

Package: okkama-clickhouse PR #3 (comparable forms instead of Uuid equality) is merged into develop. It goes to
main after the release.

## #7 inline-first of blocking native work: investigation only, no code (2026-12-12)

Owner's contract: HOLD (issue comments 2026-11-08, 2026-11-09, D-7 a 2026-12-12: investigation and a plan in
0.7.10, nothing is built without approval). Delivered: `docs/inline-first-7.md`, the code-side investigation
(decomposition of one SQLite request with file and line references, what the per-connection thread model
buys, why `PREFETCH_FIRST_PAGE` stays off, ranked cheaper-dispatch options, the inline-first constraints and the
A-D architectures, the measurement protocol for 0.7.10 and the gates from the ticket's review). decisions.md
records the ruling. No Rust, std, conformance or benchmark change; `tools/map/gen.py --check` passes.
Not done here: every timing in the note's section 5 (no Rust toolchain and no Docker in this environment),
so the bottleneck numbers and the spin-window costs remain to be measured in 0.7.10.

## #1351 role-equality migration — feature/1351-migration on feature/1349-equality (2026-12-12)

Worktree p-0790-1351, target t-0790-1351 (Allowed, this tree). A throwaway scanner with
`ROLE_POLICY = Refused` was built from a detached copy (p-0790-1351r → t-0790-1351r); the
compiler on the branch is untouched. Card In Progress; #1352 flips the policy.

| Surface | What compared what | Migration | Allowed | Refused |
|---|---|---|---|---|
| std/os/port `PortWaiter.settle` | CAS on `Atomic<@PortOutcome>` (reaches the opaque JSON handle; failed already under #1350) | CAS on a private `Atomic<bool>` claim; the outcome is stored with `replace` before `done.set()` | import OK; examples/port/text.ok and okkama-cli tests/port/suite.ok match .expected (JIT; suite also interpreter) | same |
| std/url/value `UrlParts` (public, documented `==` over canonical parts) | `UrlParts.hosts: @UrlHost` (hidden role), 22 test sites | hidden enum `UrlHostForm` (empty/name/address/future) is the stored field; the hidden role gains `form()`; `UrlHostOfForm` rebuilds the role. No public declaration changed | run -t PASS | run -t PASS (also interpreter); url/query, url/form, http/redirect PASS |
| std/html/events test | `Cursor<HtmlEvent>` and `HtmlEvent` (public roles), 5 asserts | explicit projections: `item().kind()` per step, `available()`, dispatched `EventLog` text; document identity asserts kept | PASS | PASS |
| std/xml/parse test | `XmlElement` (children `@XmlNode`, role) | root name `lexical()` and `xml()` text | PASS | PASS |
| examples/bible/04-equality.ok | `Shape == Shape` | `first.area() == second.area()`; output unchanged | .expected | .expected |
| Bible §4.7, §12.9, §14.3 (EN/RU, chapters only); docs/agents/language.md §3.5, §4 | text: role values equal when same kind and fields; `contains` on `@Shape` | roles do not compare, nor anything holding one; compare what the role answers; payload-free constructor stays a tag test; `replaced(0, …)` as the builtin-parameter example | agents check 36/36 | 36/36 |
| OCS L04.once.computed-once | `Stats == Stats` (field `source: Source`, role) | slot-not-in-equality observed on `Total` (comparable field); stdout unchanged | run | run |
| OCS L04.roles.contextual-wrap (#299) | `contains`/`index_of` on `@Shape`; `s == t` | builtin parameter shown by `replaced`; last line compares `area()`; stdout changed | run | run |
| OCS L04.roles.compare-implementer-rejected (#299) | `Shape == Square` | purpose text only; rejection line 16 holds | reject | reject |
| OCS L02.equality.static-comparable, L05.equality.generic-role-allowed | assert roles Allowed | marked in `notes` for #1352; not flipped | pass | reject (expected) |
| okkama-clickhouse (PR #3 → develop) | `Value`/`@Value` (`Value.uuid(Uuid)`, role): 30 src + 6 tests/types.ok | test helper `ValueForm` + `Compared(value:).form()`, UUID as canonical text (hidden in src; exported from tests/support.ok) | 0.7.5 + this tree: check, lint, fmt, run -t; live types suite (0.7.5) | check, run -t (JIT, interpreter), live types suite |

Scans (both compilers, `okkama check`, stdlib = this tree): all 506 std modules, t/, examples/,
1452 conformance main.ok: after migration only the two staging cases differ. Packages: 28 org
repos cloned shallow (develop where present) into okkama-work/scan-pkgs; src from the package
root, tests/examples through a path-dependency consumer Blade project (native allowed);
the layout-specific files (openapi, mini-apps, sql-migrate mysql, ok-mail consumer) by hand.
Only ClickHouse differs. okkama-research `formal/adt-equality/{binding,direct_role,selected_role,structural}.ok`
are #1348 probes whose Refused rejection is the design's own prediction: left as is.

Public std types that stop comparing under Refused (probe: `a == b` per public object/enum,
generics at `int`): 371 in 391 probed modules, almost all mechanisms holding a role
(readers, clients, iterators, DB/Postgres, TOML/plist/XML trees, `HtmlStartTag`,
`Statement`). None but UrlParts documents `==`; no other model needs a decision.
List: scratchpad probe-types/lost-table.txt of this session (not kept).

Follow-up on feature/1351-corpora (after #1352 merged): t/gen roles and structures
(tools/t/gen.py: name()/area() instead of role ==), the plist/toml micro benches
(kind(), a TomlVisitor, the XML encoding; checksums unchanged) and the
12-cap-compare-rejected expectation (the #1349 message with its refusal path).

Not done here: Bible build.py/--check and the generated OkkamaBible*.md (release step);
CHANGELOG; the role-rejection conformance cases (#1352, with the flip).

## #1349 DEC-04 follow-up — feature/1349-equality (2026-12-12)

Worktree p-0790-1349, after #1349/#1350 and merge of release/079. Uncommitted.

- [x] Symmetric binary constructor selection: either payload-free constructor selects
  tag-only equality; otherwise both explicit payload cases require their own fields.
  General consumers, RolePolicy, runtime representation and once-only left-to-right
  evaluation remain unchanged. Type arguments/grouping were already recognized.
- [x] Three new Rust characterization groups fail on the prior implementation at the
  intended comparisons. `--test equality`: 28/28 pass, including JIT/interpreter and
  passes none/all, generic obligations for both cases, values and side-effect order.
- [x] Adapt equality test helpers and the comparability unit fixture to SourceModule's
  new `source` field from release/079; without this the existing test target did not compile.
- [x] Author 3 OCS run cases and 12 check-reject/control pairs (`static-symmetric*`,
  `static-explicit-forms`), with stdout, exact rejection lines and authority anchors.
- [x] Offline compiler clippy `--test equality -- -D warnings` passes; unit filter
  `--lib growing_comparability_summary` passes 1/1. Clippy's pre-existing useless
  format! in the touched diagnostic fixture was replaced with a string literal.
- [x] `./ocs validate` passes (1479 cases). All 66 selected L02.equality cases pass
  on JIT and interpreter (`SPARROW_CORE_INTERPRET=1`, timeout-scale 4), including
  all 27 new cases. All 12 new refusals report the intended opaque payload at
  main.ok:4. Full-release exits 1 because 1413 unrelated cases are NOT_RUN.
  Reports: t-0790-1349/ocs-dec04 and t-0790-1349/ocs-dec04-interpreter.
- [x] Decisions/pipeline maps updated; `python3 tools/map/gen.py` regenerated files.md.

Minor fixture adjustments: generic constructors receive an already typed any, and
left payload-free generic constructors use explicit arguments when no context exists.
The first cold adapter run timed out during its build and the initial explicit-forms
fixture had an any/int inference conflict; both were corrected and the runs repeated.
No pending DEC-04 work, commits, CHANGELOG edits, push, fmt or role-policy changes.

## #1350 generic equality — feature/1349-equality, release/079 (2026-12-12)

Compiler scope implemented in p-0790-1349, uncommitted, on #1349's 34e4170e4.

- [x] Design 1–2: ParamInfo.compared retains the first action, module/span, short
  comparison description and structural path; symbolic bodies mark their own parameters.
- [x] Design 3: nested objects, collections and selected ADT payloads reuse #1349's
  registry-cached structural summaries; action/Future identity leaves add no payload duty.
- [x] Design 4: a finite parameter fixpoint follows written/inferred specializations.
  Dedicated equality_uses supplements key_uses: body annotations without construction,
  expected-type inference, enum payloads and role signatures must also be covered.
- [x] Design 5: semantic refusals name the parameter, declaration and first comparison,
  and report at the specialization with the structural refusal path.
- [x] Design 6: Atomic CAS calls and bound CAS extraction check the payload; generic
  wrappers inherit the obligation. Atomic<any> value/replace remain legal.
- [x] Design 7: first witnesses are immutable and the parameter lattice is finite;
  recursive and mutually recursive generic positive/negative cases terminate.
- [x] Characterization tests preceded implementation (four new groups rejected the old
  acceptance); equality now passes 25/25, including std collection/CAS JIT+interpreter
  and existing constructor semantics with passes none/all. First-use diagnostic spans
  and selected payload paths are asserted. Roles remain Allowed until #1352.
- [x] Offline compiler cargo check, clippy, --lib growing_comparability_summary (1/1),
  --test analysis generic_map_keys_take_key_types (1/1); target t-0790-1349, -j 4.
- [x] 34 equality.generic-* conformance cases PASS on JIT and interpreter
  (SPARROW_CORE_INTERPRET=1, timeout-scale 4); ./ocs validate passes, 1139 cases total.
  Selection uses --case L05.equality (OCS prefixes end at a dot); the 1105 unrelated
  cases are NOT_RUN, so the full-release runner exits 1 without a selected-case failure.
  Reports: t-0790-1349/ocs-1350/{jit,interpreter}.

Std inventory: all 506 production modules statically analyzed in one import graph.
16 generic object declarations have compared T (12 public, 4 hidden); temporary test
and eprintln instrumentation were removed. With #1352 role refusal these instantiations
would exclude role arguments, even when their comparing action is unused:

- collections/frequencies: LinearFrequencies (since #1702).
- collections/set: LinearSet (since #1702).
- testing/check: SequenceEquals.
- statistics: Modes; hidden ModeValues.

Migration finding, left for #1351: the full std graph has one semantic refusal in
os/port's PortWaiter.settle CAS. Minimal consumer: `import "os/port"; main() is int { 0; }`.
Its path is `@PortOutcome → PortOutcome.answered(reply) → PortReply.json_payload →
Json.node → JsonNodeState` (opaque handle). Merely importing the module checks that body.
This is an existing equality-dependent std consumer exposed by the new CAS check;
no std API/model or runtime change was made. Targeted std set/frequency/Atomic execution
passes on both engines; the full std release gate is not claimed. No commits, push,
CHANGELOG edits, new syntax/opcodes, SPB or runtime changes.

## #1349 equality — feature/1349-equality, release/079 (2026-12-12)

Worktree p-0790-1349; compiler implementation committed as 34e4170e4. Static equality now
uses one registry-cached declaration-summary fixpoint: nested any/caps/handles are semantic
refusals with field/payload paths; roles stay Allowed (#1352 changes one policy constant),
Param obligations stay in #1350. Binary AST constructors select tag/one case only; bindings,
calls, collections, searches, array difference, test assertions and value patterns use the
general rule. Runtime, IR opcodes, SPB and numeric/action/Future identity are unchanged.

Validation (offline, `-j 4`, compiler only, target `t-0790-1349`): characterization 3/3
before implementation; regression `--test equality` 15/15, including JIT/interpreter with
passes none/all; `--lib growing_comparability_summary` 1/1, bypassing the declaration guard;
legacy `--test analysis` filters `values_holding_any_are_never_compared` and
`arrays_of_payload_enums_have_searches_and_errors_name_the_full_type` each 1/1.
`cargo check` and `cargo clippy` pass. 24 L02 `equality.static-*` conformance cases authored
but deliberately not run; std/full suites and release gates remain for the owner.

Separate existing defect, not fixed: `const REST = [1, 2] - [2];` reports `expected array
value` because const evaluation passes elements to an API expecting arrays. Module constants
also cannot hold VariantNew (`Maybe<any>.none`), so that contract row is an earlier refusal.
Generic constructor payloads in fixtures use an already typed `any`; constructor on the left
uses explicit type arguments when context cannot infer them. `next` payload names use `child`
or `tail`, because `next` is reserved. No CHANGELOG, commits or push in this task.

## #1438 variant pattern on a role — feature/1438-role-pattern on release/079 782f16e95 (2026-12-12)

Worktree okkama-work/p-0790-patterns, target t-0790-patterns; card In Progress. `check/variants.rs`
(`variant_pattern_enum`, `role_pattern_message`, `role_variant_pattern`, a role arm in `payload_pattern`),
`check/expr.rs` (scalar `match`: the refusal before the pattern is read as a value, one scope per arm for the
poisoned names, no absent-value join and no `uncovered_message` after a refusal). Wording in decisions.md.
- Tests: okkama-compiler `--test analysis` 101 (new `a_variant_pattern_on_a_role_names_the_role`: Error and a plain
  role, alternatives, a guard, nested in a payload, message at the pattern). OCS: new
  `L04.roles.variant-pattern-rejected` (check/semantic at line 20); `L07.catch.error-role-hides-fields` unchanged
  (line 12); L07.catch, L04.roles, L03.match, L05.variants 55/55 PASS on JIT and interpreter; `./ocs validate` OK.
  Mutants red (4): role subject not detected, nested role not detected, cascade kept, names not poisoned. SPB of
  2547 programs against release/079: identical but the two rejection messages.
- Same branch, owner's ruling 2026-12-12: guarded remainder `case _ if cond` (#1242 follow-up; decisions.md).
  `check/variants.rs` (variant arms, `is_wildcard`, `scalar_coverage` maps a top `Wild`), `check/expr.rs` (scalar
  arms), `lowering/body/matching.rs` (no pattern test, guard only). Tests: analysis
  `a_guarded_remainder_covers_nothing`, parser `case _ if`, sparrow_variants `a_guarded_remainder_falls_through`;
  OCS `L03.match.guard-remainder`, `…-unreachable` (control_of `…-control`): with L03.match, L04.roles, L07.catch,
  L05.variants 58/58 PASS on JIT and interpreter. Mutants red (3). language.md 5 and grammar, Bible 16 EN/RU.

## #1433–#1437 compiler findings — feature/1433-1437-findings on release/079 (2026-12-12)

Worktree okkama-work/p-0790-findings, target t-0790-findings; not pushed, not merged; CHANGELOG left to the merge.
Most from the #1400 Fable review (okkama-docs/docs/design/1400-fable-review.md IMPL-01/02/03, DEC-03, DEC-07).
- **#1433** (0de80793c): `0x`/`0b` literals are exact of any width (lexer cap removed; `IntLiteral::value` →
  `IntValue::from_radix_digits` → `Big::parse_radix`); bitwise window unchanged (`0x8000_0000_0000_0000 & 1` fails
  at run time). Tests: compiler `--lib literal`/`integer_values`; OCS `L01.lex.based.above-int64-max` (converted to
  exact values) and new `…-bitwise` (run failure). Bible A.1/5, language.md, Book, LEX.BASED-LITERALS title.
- **#1434** (2e54b78df): named arguments run as written, then left-out defaults in declaration order. THIR
  `ExprKind::Call` has `order: Option<Box<[usize]>>` (None = parameter order, so unchanged IR for calls already in
  order); `arrange` computes it, lowering `arguments_in` evaluates in it and binds in parameter order (worker spawn
  too), flow walks the same order. Tests: lowering_objects `named_arguments_run_as_written_then_defaults`; OCS
  `L02.eval-order.named-arguments`. Survey (temporary compiler patch, `okkama check` over std, t/, examples, Bible
  examples): no reordered call whose moved arguments contain an action, role or native call, await, spawn or
  panic; 63 sites reorder only object constructions (std http client/server/web app options, template, smtp). No
  test changed.
- **#1435** (05c5c6fd1): `Public constant "N" exposes hidden type "T"` in `consts::evaluate` via
  `Registry::hidden_in`. Tests: analysis `public_constants_do_not_expose_hidden_types`; OCS
  `L06.hidden.public-const-leak`. No std/t/examples/conformance constant affected.
- **#1436** (b351135b2): `okkama run` without `main` → `FILE: semantic error: Program requires main() declaration`
  before execution (`commands::require_entry`, shared with the OCS path). Tests: compiler `--lib
  a_run_requires_the_entry_point`, okkama-cli `--test cli a_run_without_main_is_a_semantic_error`; OCS
  `L00.entry.missing-main-fails` now check/semantic. `build`, `exec`, `sparrow` and the playground unchanged (open).
- **#1437** (7a766d710): the const evaluator passes the right array to `ops::array_difference`. Tests: consts
  `differences_of_constant_collections` (array and map); OCS `L06.const.collection-difference`.
- Verified: OCS `L01.lex.based`, `L02.eval-order`, `L06.hidden`, `L00.entry`, `L06.const` all PASS on the JIT and
  with `SPARROW_CORE_INTERPRET=1` (host, adapter build in t-0790-findings); `./ocs validate`; docs/agents/check.py
  36/36; std `run -t` of template/engine, template/html, http/message. Mutants red for every fix.

## #1241 literal subpatterns, #1242 case guards — feature/1241-1242-patterns on release/079 (2026-12-12)

Worktree okkama-work/p-0790-patterns, target t-0790-patterns; contract: the owner's #1241/#1242 sections of
okkama-docs/docs/design/079-language-sketches.md (accepted 2026-12-12). Board cards stay In Progress. Commits:
b62f00f18 (#1241), eb43741be (#1242), then the docs (language.md, Bible 16 and 27 EN/RU, Book 24.1, maps). Not
pushed; CHANGELOG not touched.
- #1241: `analysis/patterns.rs` (`Pattern::Lit`, `Head`, `specialize_lit`; bool and payload-free enums are case
  columns of `Variants`), `check/variants.rs` (`literal_pattern`, enum cases in `payload_pattern`, `scalar_pattern`,
  `redundant_message`, `scalar_coverage`), `check/expr.rs` (scalar `match` on the shared checker, `covers` and the
  `seen_patterns` keys removed), `lowering/body/matching.rs` (`head_value`: a scalar occurrence is compared by itself,
  a variant by its tag), `lowering/body/mod.rs` (`ir_constant`).
- #1242: AST `MatchCase.guard`, parser (the old refusal replaced; `catch … if` refused by name), formatter, printer,
  limits, std_paths; THIR `MatchArm.guard` = the binding `let`s again + the condition (`MatchArm::condition`), walked
  by flow, frame, thir walkers, ide index/lint, lowering; `case_guard` (bool, no await); `Decision::Guard` in the
  tree (flat chains in `decide_flat`); lowering `guard()` and, in a guarded match, shared arms and subtrees entered
  through `join` (a guard may rebind a successor local); scalar lowering joins the miss and the false guard.
- Tests: compiler `--lib analysis::patterns` 16 (4 new: literal columns, guarded rows, literal trees, failed
  guards; flat = walk over guard masks), `--test analysis` 97 (3 new), `--test parser_statements` 20,
  `--test lowering_match`, `--test printer`; okkama-cli `--test sparrow_variants` 2 new (literals, guards incl.
  scalar, rebinding none, throw). OCS L03 13 new cases (`match.literal-*`, `match.guard*`, `match.*-rejected`,
  `match.bool-exhaustive`): with L03.match, L05.variants, L01.gram.match/try 39/39 PASS on JIT and on the
  interpreter (`--timeout-scale 4`). docs/agents/check.py 120/120. Mutants red (10): guarded row covers, any literal
  matches, guard ignored in the tree, flat literal repeats unseen, await allowed, float accepted, guarded case
  counted in the flat message, failed guard ends the match, scalar guard ignored, literal compared with another.
- SPB identical to release/079 (e9875848a) for 1732 programs (conformance, examples, t, tests, bench; 777 more fail
  the same way); the only difference is the `catch … if` message (L01.gram.try.guard still a parse rejection).
- Not run locally: vscode-okkama `t/tokenization.cjs` (no node deps here; two checks added, grammar unchanged, no
  version bump), the Bible build/check (chapters only), clippy.
- Open for the owner: `case _ if cond`; a name in a scalar `case n if n < 0` (see decisions). Separate defects found:
  decisions.md conflict markers from the #289 merge; `sparrow_variants` `bad_patterns_and_recursive_variants_are_rejected`
  still expects a variant map key to be refused (#289).

## #1220 Unicode property classes in Regex Dialect 1 — feature/1220-unicode-properties on release/079 (2026-12-12)

Worktree okkama-work/p-0790-1220, target t-0790-1220; contract: the owner's #1220 section of
okkama-docs/docs/design/079-language-sketches.md (accepted 2026-12-12). `\p{…}`, `\P{…}`, `\pL`, in and out of
classes: General_Category (short, long, groups, aliases), `Script=`/`sc=`, `scx=`, Alphabetic, White_Space, Uppercase,
Lowercase, Emoji; loose names; an unknown name is `unknown Unicode property "NAME"` at the name. Tables:
`okkama-runtime-core/src/regex_dialect/unicode.rs`, generated by `tools/generate-unicode-properties.py` (`--check`)
from the SHA-pinned UCD 17.0.0 files in `tools/data/ucd-17.0.0`. Parser and `Property` in `regex_dialect.rs`,
matching in Sparrow's `native_regex.rs`, the message in std `regex/pattern.ok` `prepare()` (map key `length`),
`okkama check` warns at the whole name. Third-party notices list the tables.
- Tests: runtime-core `--lib regex_dialect` 8 (spellings, classes, failures and offsets, spot code points, every code
  point against the pinned files, GC against `unicode.dat`, four binary properties against Rust's `char`, the
  generator's `--check`); sparrow-core `--lib native_regex` 15 (matching under ignore_case/ascii, prepare's record;
  the #1221 record rerecords only the three `\p` lines #1197 refused); okkama-compiler `--lib commands::regex` 11;
  okkama-cli `--test cli` (check/lint warning, `man_*`); std `regex/pattern.ok`, `runtime/regex.ok` on the release
  build. Mutants red: `-` not loose, `^` accepted, Script_Extensions bound off by one, overrides ignored, no ascii cut,
  properties case-folded, one table range edited.
- Size: release `okkama` 23,893,472 → 23,977,552 bytes (+84,080, +0.35%) against release/079 2e916cd81 built the
  same way (t-0790-base): `__TEXT,__const` +49,152, `__DATA_CONST,__const` +12,672, `__text` +5,888.
- Open for the owner: `gc=`/`General_Category=`, long `Script_Extensions=`, bare script names (`\p{Greek}`),
  `Any`/`ASCII`/`Assigned`, `=Yes`/`=No` are refused as unknown (adding any later keeps old patterns valid).

## #289 variants as map keys — feature/289-variant-keys on release/079 (2026-12-12)

Analysis (`registry.rs` key_problem / variant_key_problem / mark_key_params), IR `is_map_key`, Sparrow `ops.rs` key
building. Tests: analysis `variants_are_map_keys_when_their_payloads_are`, `parameters_under_a_key_variant_are_key_parameters`;
OCS `L05.map.variant-keys`, `L05.map.variant-key-rejected` (22 L05.map/generic.key cases pass on JIT and interpreter).
Docs: language.md maps, Bible 16 (EN/RU), road-ahead entry removed, Book 24.1.

## #1402 `...` stubs — feature/1402-stubs on release/079 2e916cd81 (2026-12-12)

Worktree okkama-work/p-0790-1402, not pushed, not merged. Commits bc89d08f0 (implementation), 78e9f5cf3 (language
reference §6.1), 606bc92b1 (VS Code 0.13.0), 8ff368004 (conformance CTRL.STUB + okkama-cli `stubs`), 19df87fc6
(Bible 10.4 and appendix A, EN/RU).
- Parser `StmtKind::Unimplemented` (`;` as an expression statement's); formatter keeps the written `;`; analysis
  turns a stub into a panic whose message is `okkama_runtime_core::failure::unimplemented_message` (file as
  diagnostics name it, one-based line) and keeps every site in `Registry::unimplemented` (bodies never lowered
  too; `SourceModule::source` names the file); `ir::Module::unimplemented` → `Program::unimplemented`.
- SPB 20: the site table after the tests (codec, assembler `unimplemented "FILE" N`); every `sparrow 19` header in
  tests, fuzz, sparrow-wasm and the Sparrow book moved to 20 (book rebuilt, `build.py --check` passes).
- Sparrow: `execute` and the test profile write one line per site to stderr (`stdout::write_error`, so captures,
  the playground's sink and the conformance adapter see it) before any code; workers do not.
- Verified: okkama-sparrow `--test codec` and `--lib codec|asm`; okkama-compiler `--test parser_statements`,
  `--test analysis` (stub), `--test codegen` (an imported unused action leaves only its site), `--lib` formatter;
  sparrow-core `--lib embedding` (order before the first write); okkama-cli `--test stubs` (run and exec of a
  built `.spb`, JIT and `SPARROW_CORE_INTERPRET=1`, exact stderr); mutants red (checker without divergence, no
  warning call). OCS in Docker (okkama-dev, Linux): `--case L03.stub` 8/8 PASS on the JIT and with
  `SPARROW_CORE_INTERPRET=1`; L07.panic/L03.variadic neighbours 14/14. The run cases also built with `okkama
  build` and run by `okkama exec` and `sparrow`, both engines (in the cage). docs/agents/check.py 36/36; Bible
  `--check` of chapter 10; VS Code `perl t/grammar.t` and `node t/tokenization.cjs` (104/104).
- Owner's rulings 2026-12-12 (decisions.md): panic kept; production-only warnings for `run`/`exec`, test and fake
  bodies added by `run -t`; load order then ascending lines; placement wherever a statement stands. The tree
  already behaved so; tests added (okkama-cli `stubs` 4 tests, parser rejections, OCS 14 cases: Docker 14/14 on
  the JIT and the interpreter; the run cases built and run by `okkama exec` and `sparrow`, both engines, 20/20;
  order mutant red). The CHANGELOG lines (root and vscode-okkama) are left to the merge.

## #1400 language gate, slices 1-3 — feature/1400-gate on release/079 (2026-12-12)

Worktree okkama-work/p-0790-1400, target okkama-work/t-0790-1400. Plan: okkama-docs
`docs/design/1400-fable-review.md` section 9; owner rulings on DEC-01..DEC-11 of 2026-12-12 (decisions.md).
- Slice 1 (registry): every contract has a scope; 222 language contracts (from 232 core: 2 projection
  contracts retired, 8 moved out by the OUT set), all mandatory, 634 required aspects; every language
  reference resolves to language.md, the Bible, the ledger, decisions.md or an issue; the 210 blanket N/As
  are gone. MECH-06 (exact int, D-016), MECH-07 (exhaustiveness, D-024), MECH-10 (projections, D-001),
  MECH-11 (titles) done.
- Slice 2 (report and gate): `ocs report`, `ocs gate --profile language-core` (engines sparrow-jit and
  sparrow-interpreter), `ocs run --profile language-core`; runner-tests LanguageGateBehaviour holds the
  fixtures. How to run: conformance/README.md.
- Slice 3 (oracles): 321 multi-stage language negatives settled to one stage and category by running
  `okkama check`/`run` and the OCS endpoint (only L00.entry.missing-main-fails keeps two, #1436); every
  language negative names its diagnostic line (458); 4 negatives that failed on an unrelated shared error
  were repaired (L03.variadic.missing-prefix, .named-call, .tail-type; L04.hidden-actions.external-call);
  5 unearned invalid credits removed (MECH-04); MECH-05 role-typed negative and an X.ALIAS-NOMINAL
  same-shape pair added.
- Slices 6 and 4 (2026-12-12, after release/079 brought #1402, #289, #1220, #1433-#1437): builtin registry
  `contracts/builtins.json` (80 names, all called by a language case); VAL.NUMBER-ACTIONS, VAL.ORDER-ACTION,
  COLL.ARRAY-ACCESS, LEX.ENDL; MECH-13 a, f, g, h, i, k, l, r; MECH-09 pairs; IMPL-01 literal rows;
  language.md section 5 (nested patterns) and section 9 (native item, group default, panic operand,
  postfix fallback, try needs a catch). Positive controls for every GRAM, LEX, SRC, CTRL.STUB, VAL, COLL,
  TYPE (B04/B09/B10), GEN.KEY-PARAMS and ENUM negative: 218 left without control_of (OBJ, CALL, CTRL, MOD,
  ERR, SUCC, ROLE, CAP, ASYNC, X, ENTRY: slices 5, 7, 9). 13 missing mappings. Both engines pass all 1217
  language cases. Not done in slice 4: the Bible appendix A rows of MECH-09 (param_group, "the 0.6.2
  parser"), which need build.py; the second MECH-08 sentence waits for #1241 (slice 7).
- Slices 5 and 9 (2026-12-12, after release/079 a80dda4c2 brought #1241/#1242): MOD.ONE-FILE; test bodies by
  mode; hidden types in seven public positions; DEC-02 shadowing; DEC-10 package root; multi-file order;
  duplicate and variant constants; root async destroy awaited at the end; pure twins of the cross-surface
  spawn, no-progress and await-cap cases; primary failure over a failing cleanup and a root destroy failure
  overriding main's 3, without sqlite; next/last/return leaving a defer. DEC-06: `failure.exit_status` in the
  case schema, 1 on all 66 language failure cases. Bible A/B and 4.9 chapter fixes (EN, RU; not rebuilt).
  Now: 3 missing mappings (CTRL.MATCH interaction for slice 7; OBJ.EQUALITY and COLL.ARRAY-SEARCH-SHAPE
  interaction for slice 8), 138 negatives without control_of (OBJ, CALL, CTRL, SUCC, ROLE, CAP, GEN, TYPE.*,
  ENUM: slice 7). Both engines pass 1348 of 1349 language cases; the exception is DEF-013 (the OCS check
  mode skips test bodies), reported for a ticket.
- Slices 7 and 8 (2026-12-12, after release/079 3c4c7f9c4 brought #1349-#1352, #1439, #1440, `case _ if`):
  TYPE.SYSTEM-NAMES; action identity; generic limits; bound actions through written types; named-argument
  order (#1434, DEC-03); constants as whole cases; defaults through generics; caps x roles/generics/keys; the EQ
  family (contracts/equality.json: CONSTRUCTOR-TAG, CONSTRUCTOR-PAYLOAD, EXPLICIT-CONSTRUCTOR, NOT-COMPARABLE,
  GENERIC-OBLIGATION) mapped onto the lane's 87 equality cases; lines and controls for every negative.
  The language-core gate PASSES on release/079 + this branch, on sparrow-jit and sparrow-interpreter:
  234 contracts, 671 required aspects, 0 missing mappings, 1658 language cases PASS on each engine, 594
  negatives each with a line and a control. Left: slice 10 (Wave job, incremental check, residual limits,
  the 97 stale references outside the language scope).
- Slice 10 (2026-12-12, after release/079 7ad5f7501): Wave job "Language gate" (blocking) judges the two
  conformance runs with `ocs gate --profile language-core` and publishes `language-report`; CI job "Language
  rules changed with their tests" runs `ocs changed --base <merge base>` on pull requests; README has the CI
  section and the residual limitations; the 97 stale references outside the language scope are fixed
  (`okkama-docs:` prefix for documents of the sibling repository; scenario cases for the applications); the
  suite tree hash ignores `*.log`; revisions compare by the adapter's source fingerprint. Not yet run on an
  engine (the micro A/B held the machine): L03.match.pattern-nesting-over-limit and its control (DEC-08).
  #1400 slices 1-10 are done; what remains is the owner's call on 0.8.0 and the first CI run of the gate job.
- Language scope after slice 3: 18 missing mappings (10 aspects the review showed real, 8 left by cross-surface
  cases that need pure twins), 14 cross-surface cases, 455 negatives without `control_of`. The gate is NOT
  PASSED by design until slices 4-9 fill these.
- Remaining: slices 4-10 of the review (grammar/source, modules/constants/entry, values/builtins,
  control/calls/objects/generics, equality after #1349-#1352, errors/cleanup/async, CI job and the
  incremental check). Known tickets: #1433 based literals, #1434 named-argument order, #1435 public const of
  a hidden type, #1436 no main under run, #1437 const array difference. Stale references outside the
  language scope (97, std and application inventories) are counted by `ocs validate`, not gated.

## Release 0.7.8 — release/078 (2026-12-11)

Board v0.7.8 complete. The packages #1272–#1279 live in their own repos and are not in the CHANGELOG: Telegram Bot
and Mini Apps, OpenAI, Claude, Stripe, Postmark (okkama-email-api), GitHub App, Slack; each is merged to main with
CI green. One std change came out of the GitHub App package: #1431, approved by the owner 2026-12-11.
`ParsedPrivateKey.pkcs8()` reads PKCS#1 `RSA PRIVATE KEY` PEM as its PKCS#8 form (998e5fed3); Wave 48802393862 and
CI 48802383959 green.
- Version 0.7.8 (bab2591dc), CHANGELOG [0.7.8], the Bible rebuilt with okkama 0.7.8 (native build of bab2591dc;
  build.py --pdf --check passes).
- Micro A/B (okkama-docs/benchmarks/reports/2026-12-11-v0.7.8/micro.html): v0.7.7 (tc-0770-rc, 5f275220b) against
  tc-0780-rc (bab2591dc), A1 B1 B2 A2, 66 cells: 24 reliable pairs, all noise, geomean −0.16%. defer +14.4%,
  constructor-defaults −10.9% and match −8.6% are inconclusive pairs (spread 28–44%); the runtime is unchanged.
- 0.7.7 is out: v0.7.7 = 5407eb1ab, Packages 48793903458 green (22 assets, Latest), image
  ghcr.io/okkama-lang/okkama:0.7.7 published (48804447257); develop has main (436497d39).
- Next: PR release/078 → main, tag v0.7.8 on the merge commit (explicit SHA, checked before push), Packages, the
  image, main into develop.

## Release 0.7.7 — release/077 (2026-12-11)

Board v0.7.7 complete: #1403, #1406, #1281, #1426 (language and std) and the packages #1285–#1287 (their own repos,
not in the CHANGELOG). Version 0.7.7 (5f275220b), CHANGELOG [0.7.7], the Bible rebuilt with okkama 0.7.7.
- Micro A/B (okkama-docs/benchmarks/reports/2026-12-11-v0.7.7/micro.html): v0.7.6 (tc-0760-rc, code a5d65e367)
  against tc-0770-rc (5f275220b), A1 B1 B2 A2, 66 cells: 29 reliable pairs, all noise, geomean −0.61%; role-call
  +13.3% inconclusive (seed spread 25%, noisy in 0.7.5 too).
- Next: PR release/077 → main, tag v0.7.7 on the merge commit (explicit SHA, checked before push), Packages, then the
  image (`gh workflow run image.yml --ref main -f version=0.7.7 -f publish=true`), main into develop.

## #1281 the server reports what it wrote — feature/1281-wire-outcome on feature/1403-source-stacks 047cb7bfb (2026-12-11)

Worktree okkama-work/p-0770-1281. Owner 2026-12-11: do it in 0.7.7, API by std principles. `http/request_context`:
`ExchangeEnd` (answered/cut/reset/dropped), role `ExchangeWatching`, `HttpRequestContext.watch`/`report` (one hidden
`Atomic<ExchangeWatch>` per context, shared by routed successors; first report wins; a throwing watcher is ignored;
a late watcher is told at once). Reporters: server.ok `HttpServerPeer` (`exchange`, `report`, `delivered`;
failure_response answered/cut, else dropped; Cancelled → dropped; WebSocket 101 after the handshake),
http2_server.ok `Http2ServerStream` (`exchange`, `answering`; reset/dropped become cut once HEADERS went),
web/testing (the five rethrown errors as the server's statuses), around.ok's test dispatcher. Logs:
request_log `LoggedExchange`/`WrittenExchange`, `RequestLogEnd`; `status(cause)` prediction removed.
- Tests: std http/server in Docker (HTTP/1 and h2c on loopback: 200, the deadline's 503, a broken body cut),
  http2_server, request_log, app, around, testing; mutants red (HTTP/1 cut as answered, HTTP/2 without cut, reports
  not once). Micro (one binary tc-0760-rc-s1, std before/after, 8 http/web cells, A A A / B B): medians −0.5% to
  +2.3% (http-request-context-parameters +2.3%, the context's extra Atomic), inside the 10% band. Cell
  web-routing-dispatch now reports the end it runs by hand (AccessLog writes only from a report).

## #1403 source stacks for `blade run` — feature/1403-source-stacks on release/076 a5d65e367 (2026-12-11)

Worktree okkama-work/p-0770-1403. Part 1 (runtime stacks) done: map beside the SPB, `exec` renders from it (decision
in decisions.md). Tests: okkama-compiler `locations` (4 unit), okkama-cli `traces` (5; exec with the map equals
`okkama run` byte for byte), blade `stacks` (3, real `blade run`: two project files, vm, off, edited sources, a map
of another build, no map, a damaged map). Mutants red: no artifact digest check, no file digest check, `vm` ignored.
Part 2 done (owner chose sketch A, 2026-12-11): `cli/command` adds "; did you mean --NAME?" (or a child command)
to the `CliFailure` message through the hidden `CliSuggestion` (Levenshtein over bytes, dashes ignored, bound 2 for
names of 6+ letters, 1 for 3–5, 0 below; unique nearest only; the short-cluster "value option must be final" refusal
takes only the exact undashed name). No public API; inventory current. Tests: std `cli/command` (new block: 12
refusals, a short `-i`, child commands with a tie and with no near name), blade `stacks` 4 (a real `blade run` of a
cli app: `--interface cli` 0, `-interface cli` one line + hint and 2, `--colour` no suggestion, the app's own error
keeps its source stack), Bible `23-tally-tests` (tally now prints `token: message`). Mutants red: ties ≥ 1, exact
ignored, dashes kept, cost always 1.

## #1406 named apps in Blade — same branch (2026-12-11)

`blade/src/project.rs` (`Apps`, `Selection`, `check_app_name`, stamp format 3: tree + map), `manifest.rs`
(`app_dependencies`, the conflict rule), `native.rs` (`build_only`), new `supervise.rs` (`run --all`; signal-hook,
`kill -TERM` because blade forbids unsafe), `lib.rs` (CLI), okkama-cli `lsp/source_set.rs` (an app's entry list).
Tests: blade `--lib project` 12 (4 new), `--test apps` 5 (real CLI: own builds, per-app invalidation, broken
web-only file, build-all, run-all failure/stop, SIGINT reap, legacy). Mutants red: leaf selection, no digest check
in the map stamp, no stop on failure, start despite a failed build. LSP tests not run locally (hook: no --bin).

## Release 0.7.6 — release/076 (2026-12-11)

Owner 2026-12-11: release 0.7.6 as is (#1424, #1223), and the Debian slim image to GHCR with the nearest release
(#1237). Version 0.7.6 (c5c983f3f), Image `version` input (05b1d9948; dispatch on wave/076-image with version=0.7.5
built and smoked it, run 48754651538), CHANGELOG [0.7.6], the Bible rebuilt with okkama 0.7.6 (native release build).
- Micro A/B (okkama-docs/benchmarks/reports/2026-12-11-v0.7.6/micro.html): v0.7.5 (tc-0750-1421, 198fc342a) against
  tc-0760-rc (a5d65e367), A1 B1 B2 A2, 66 cells: 17 reliable pairs, all noise, geomean +1.02%; 49 inconclusive (series
  spread), large medians are layout (constructor-defaults −12.2%, baseline-async +8.9%, array-literal +7.9%).
- Next: PR release/076 → main, tag v0.7.6, Packages, then `gh workflow run image.yml --ref main -f version=0.7.6
  -f publish=true`; the new GHCR package is private until the owner makes it public.

## 0.7.6 — release/076 from main cc8e4c373 (v0.7.5), 2026-12-11

Worktrees okkama-work/p-0760 (release/076, fix/1424-etxtbsy) and p-0760-1223 (feature/1223-abi-contract).
- #1424 (bdfa12218): Blade toolchain tests run every fresh stand-in `okkama` through `through_busy` (ETXTBSY retry).
  Linux optimized blade lib tests in parallel: 1 failure in 300 before, 0 in 600 after.
- #1223: `native_signature_matches` / `abi_type_matches` / `HandleNames` in okkama-sparrow, used by the verifier
  and by `sparrow-core/src/ext.rs` (its own `abi_matches` removed); contract test with 36 type rows and 11
  signatures; four mutants (short name as a suffix, no async check, no case count, full taking a short name) red;
  sparrow-core `ext_` 98 tests, okkama-sparrow `verify handles`. docs/extensions.md names the handle rule.
- #1237 moved to v0.7.7 (needs the owner: GHCR publication, musl archive).

## #1421 cancel-async-cleanup: the close's rare parts out of its loop — fix/1421-cancel-async-cleanup, on release/075 27ae6cda2 (2026-12-11)

Worktree okkama-work/p-0750-1421, not pushed, not merged. Rule and reasons in decisions.md.
- Layout or code: both. The runtime counters per iteration are equal on v0.7.4 and the candidate (no walk at all in the
  cell); the instructions are not (callgrind on the release toolchains, exact): runtime code 8927 → 9214 per
  iteration (+287, +2.7% of the iteration; the JIT's code 639 both). Natively (macOS, instructions retired)
  10.58k → 10.83k. Time by link orders (the LTO object linked again with `--shuffle-sections` 1–8, five interleaved
  samples per binary, three runs): mean of the minima 608 → 635 ns (+4.5%; per run +4.8%, +4.9%, +3.1%); the link
  orders of one version differ by about 2% (sd), and one binary's minimum of five moves by 2–3% between sessions, so
  the report's two seeds (+1.3%, +13.8%) could not tell.
- Cause: `region_close_until` (failures.rs) grew from 22.1 to 33.5 KB of machine code with #1311, #1353, #1356,
  #1357/#1359, #1362, #1364 (`finished_keep` and the #1356 pass inline in it, `private_regions` no longer inline) and
  its loop gained per-close and per-Future steps: +215 instructions in the close, +30 `lend_runnable` (two calls
  that return at once), +14 `pinned_by_another` (two calls for a header bit), +28 elsewhere. No added walk.
- Fix (failures.rs, lent.rs; no rule changed): `lend_group_borrowers`, `rekeep_lent_child`, `finished_keep`,
  `lend_runnable_now`, `pinned_by_another_holder` out of line; the tests of an ended Future and of an unpinned value
  inline; `private_regions` inline again; the `arrived` drain only when something arrived. `region_close_until`
  25.2 KB. Runtime code 8948 per iteration (+21 against v0.7.4); natively 10.60k.
- Time with the fix against v0.7.4 in the same run (the candidate in brackets): eight link orders of the builds
  with line tables +0.9% (the first form of the fix; +4.9%) and −0.6% (the committed one; +3.1%); eight link orders
  of builds as `toolchain.sh` makes them (their seeds 1 and 2 are the report's layouts), ten samples each, 599 →
  611 ns, +2.1% (628, +4.8%); linked without a shuffle, as a release is, 573 → 591 ns, +3.2%, medians +2.6% (606,
  +5.8%). So about +1.5% is left of +4.7%. What is left is counted too: the same instructions, but 26 more branches
  and 56 more loads per iteration than v0.7.4 (20 and 31 of them in `region_close_until`: the tests of the new
  rules). On the report's own two seeds (`toolchain.sh` builds of the fix, okkama-work/tc-0750-1421-s{1,2}; twenty
  samples, minima): seed 1 599 → 617 → 610 ns, seed 2 596 → 662 → 643 ns (v0.7.4's seed 2 is one of its fastest link
  orders, 577 ns in the first run): two seeds cannot show the fix, eight can.
- The ladder (tools/pgo/workloads 01–10, callgrind): the same instructions with and without the fix (no workload
  closes a region on this path).
- Other cells by instructions per iteration (callgrind; v0.7.4, candidate, fix): 22 lang cells and 8 std cells with
  groups and channels, none moved by the fix beyond ±0.4% except `async-within` −1.0% (async-future-group +0.2%: the
  early pass is a call now).
- Tests: sparrow-core `packet_tests` 51, `channel_cycle_tests` 12, `async_destroy_tests` 23, `lent` 3; okkama-cli
  `tweed_ownership` 220, `channel_pins` 15, `repl` 11; `cargo check -p sparrow-core` with and without default
  features. Mutations: `lend_group_borrowers` returning at once →
  `a_group_a_running_child_borrows_goes_with_the_child_in_every_form` red; `rekeep_lent_child` returning at once →
  `a_finished_childs_result_holding_an_older_sibling_group_closes_once_with_it` red.
- Not run here (the Wave): clippy, the whole suites, GC stress, the corpora.
- Left in okkama-work: the worktree p-0750-1421 (this branch), tc-0750-1421-s{1,2} (the fix by `toolchain.sh`, for
  the report's A/B), r-0750-1421 (the protocol's results of the cell on six toolchains, the timing data of the link
  orders, and the scripts: `dbuild-nd.sh` keeps the LTO object and the link command, `relink-nd.sh` links it again
  with another seed, `timing.py` interleaves the binaries). Everything else of this task is removed.

## Release 0.7.5 — rel075-final on release/075 5d9772a1d (2026-12-11)

Board v0.7.5 complete (29 Done; #1396 moved to Hotfixes TBD by the owner). Version 0.7.5 (569b86b75: workspace and fuzz
lockfiles), CHANGELOG [0.7.5] with a summary and the compare links, the Bible rebuilt with okkama 0.7.5 (native release
build of 569b86b75; HTML and PDF, EN and RU).
- Micro A/B (okkama-docs/benchmarks/reports/2026-12-11-v0.7.5/micro.html): v0.7.4 (tc-0740-rc, 1816c63b0) against
  tc-0750-rc (569b86b75), A1 B1 B2 A2, 66 cells: 16 reliable pairs, all noise, geomean −0.59%; recheck of 8 suspicious
  cells clears all but `cancel-async-cleanup` (+4.8% and +7.7%, below the 10% threshold; #1421, Hotfixes TBD).
- Native cold start (bench/startup, #1405): published v0.7.4 macos-aarch64 against the native release build: empty
  +1.5% JIT / +1.2% interpreter, CLI with a JSON config −0.4% / −0.4%: noise (startup-ab.json beside the report).
- Next: Gate on release/075, PR release/075 → main (merge commit), tag v0.7.5 (pushed by me, standing permission),
  Packages, then install-pgo and cleanup (worktrees p-0750-1357, rel075; targets t-0750-1357, t-rel075-native; Docker
  volumes okkama-gate-target-rel075-seed{1,2}).

## #1356, #1360 a group a running task borrows goes with the task — fix/1356-1360-group-goes-with-child, on fix/1358 8d7b804f3 (2026-12-11)

Owner's decision 2026-12-10 (both issues). Fable's design 2 §5 (a) and the §5.6 flat prototype (recovered from the
design agent's transcript, r075b/p1356/flat.diff), narrowed (decisions.md).
- Fix: `region_close_until` (failures.rs): early pass for runnable Futures that borrow a non-discarding group of the
  close; survivors of a drained region leave at once.
- Tests: tweed_ownership `a_group_a_running_child_borrows_goes_with_the_child_in_every_form` (k9 flat_older,
  flat_newer, flat_outer, inner_group; k16 block_fails, block_fails_inner, with_async_destroy; k17 older/newer and
  twins); four async-destroy tests rewritten (owner) and renamed; the two #1317 let-go tests stay green unchanged;
  tweed_ownership 220/220.
- Mutations (r075b/m1356/mutate.py): no early pass → red; survivors only once no group is left → red; the "borrows a
  group" filter removed → no test tells (kept as the rule's scope).
- Differential fix1358 vs fix1356 (662): 17 changed (+2 fs/file parallel-run noise): k9/k16/k17 forms, k6 early/late/
  lent/taken_running (exit 1, the end reports the destroy waiting for a cancelled task), q2 dies_*, q4 * (the group at
  the end); no leaks. Bible `build.py --check` green.
- Old PR #1366 (fix/1356-carry-futures) is superseded: close it.

## #1358 variant C: a gated child's pins end with it — fix/1358-variant-c, on fix/1359 fea88a04c (2026-12-11)

Owner's decision 2026-12-10 (variant C), Fable's design 2 §6 (recovered from the design agent's transcript into
r075b/p1358/fable-design-2.md; prototype: drop `until_closed = true` in the gate). Probe k8 + twins as
tests/result_borrows/k18.ok (`finished`, `twin_finished`, `running`, `twin_running`, `whole`).
- Fix: lent.rs gate (G2 pins end with the child); comments on `Lent`, `release_lent_ended`, the header. Texts: Bible
  11.5 EN/RU (variant C wording), CHANGELOG #1353's line, decisions.md.
- Tests: tweed_ownership `a_received_object_whose_finished_child_used_its_group_is_destroyed_when_the_scope_closes`
  (with and without verify); packet_tests 51 (`pins_marked_until_closed_last_past_the_childs_end`, renamed: the
  mechanism stays for result pins); tweed_ownership `lent` 8. Mutation: `until_closed = true` back → the new test red.
- Differential fix1359 vs fix1358 (662 cases): 1 changed, k18 `finished` (now as its twin); no leaks. Bible
  `build.py --check` green with the fix.

## #1359 an unfinished Future keeps what its inputs borrow until the task finishes — fix/1359-cold-future-takes-inputs, on fix/1234 8429fb010 (2026-12-11)

Probe tests/result_borrows/k10.ok `cold_receiver` (+ `cold_receiver_dropped`); base: pool closed before
"maker returned"; fix: after "counts in local" (the task finished), JIT, interpreter, GC stress, verify on.
- Fix: `input_borrows` in `finished_keep` (lent.rs); decisions.md. Bible 20.9 EN/RU.
- Tests: tweed_ownership `an_unfinished_future_returned_by_an_action_keeps_what_its_receiver_holds_until_the_task_finishes`
  (cold_receiver, cold_receiver_dropped, cold_argument), with and without `OKKAMA_VERIFY_OWNERSHIP=1`; regression
  packet_tests 51, tweed_ownership `result` 29. Mutation: no `input_borrows` → the new test red.

## #1234 unbounded allocation candidates verified — fix/1234-unbounded-allocations, on fix/1395 94508eebd (2026-12-11)

Each candidate run with bounded inputs first (probes r075b/p1234/c1..c5.ok); results and choices in decisions.md.
Tests: okkama-compiler analysis `constants_are_computed_by_the_compiler` (+3 errors, +3 accepted edges);
okkama-runtime-core `field_bytes_tests` (2); budgets `every_budget_stops_sparrow` (+WIDE); sparrow-core
builders_1171 `a_packed_finish_writes_the_bytes_from_the_buffer`. `characters()`/`repeat` checked against the base on
small and large inputs (same output; under `--max-memory 40M` the base reached 174 MB RSS, the fix stops at 40 MB).

## #1395 what a run's end gave up is forgotten when the run is over — fix/1395-forget-abandoned, on fix/1411 45372421b (2026-12-11)

Hypothesis of the #1391 review, confirmed in the REPL: a cell whose end awaits an async destroy gives up a task a plain
destroy started (sleeps 50 ms); the next cell (`await d.wait(z)`) printed "sleeper woke". With the task sleeping 3 s
and the next cell awaiting an Event never set, that cell waited 3 s, woke the task, then reported the stall.
Probes r075b/p1395/cells*.txt (in the REPL `Event()` must be made before the cell declares objects: layouts).
- Fix: `forget_abandoned`, `only_given_up_await` (tasks.rs), called in `run_function_with` after the end; decisions.md.
- Test: repl `a_task_a_cells_end_gave_up_never_wakes_in_a_later_cell` (never resumed; not waited for: < 6 s with a
  10 s timer; a sync cell's spawned task still runs on). Regression: repl 11, tweed_ownership `end` 58.
- Mutations: no `forget_abandoned` → the test red (it waited 10.8 s). A check of ABANDONED in the ordinary scheduler
  was tried and dropped: no form reaches it (the session keeps no Event a given-up task waits on), hot path.
- Differential fix1411 vs fix1395 (tests/root_cleanup, channel_cycles, t/, examples; 527): 0 changed (examples
  fs/file read_lines and read_whole differed in the parallel run only: shared files; equal alone).

## #1411 the end keeps the wakes of frames it skips — fix/1411-end-keeps-skipped-wakes, on fix/1363 aca815e77 (2026-12-11)

From the independent review of #1394 (Fable); defect of the unpublished #1367. Same worktree and target
(bin/okkama-fix1411 = the fix).
- Fix (tasks.rs): `schedule_until::<true>` keeps the frames it skips (`skipped`, rooted) and `requeue_skipped` queues
  again those that are the end's now when nothing is ready; decisions.md.
- Probe from the ticket as tests/root_cleanup/shared_wake.ok (`early_end`, `late_end`, twins `early_scope`,
  `late_scope`); base `late_end` exit 1 five times out of five ("cannot complete"), the fix exit 0 five times, on the
  JIT, under GC stress and on the interpreter. Under `OKKAMA_DEV` the base passes too (the timers shift): measure
  without it.
- Tests: tweed_ownership `the_end_keeps_the_wake_of_a_future_that_becomes_its_own`; regression async_destroy_tests 23,
  `the_end` with `SPARROW_CORE_INTERPRET=1` 17, tweed_ownership `end` 58. Mutation: no requeue → the new test red.
- Differential fix1363 vs fix1411 (tests/root_cleanup, channel_cycles, t/, examples; 527 cases): 1 changed,
  `shared_wake late_end`; the requeue fired in 13 (output unchanged), no leaks.

## #1363 a capability hidden in a Future of a message counts inside the packet — fix/1363-hidden-capabilities, on fix/1364 e34ed482e (2026-12-11)

Fable's #1347 review (probe c1, recovered from the review's transcript into r075b/probes1363/c1.ok; the same shapes are
tests/channel_cycles/depth.ok). Same worktree and target (bin/okkama-fix1363 = the fix).
- Fix (failures.rs, primitives.rs): `hidden_capabilities` (a Future's own regions, and the Futures they own; only
  through a Future not RUNNING and not PINNED), records in `closed_channels`; `Channel::hidden`, a hint kept by
  `hidden_moved` (`capability_moved` for a FRAME, `take_packet`); `Channel::may_be_inside` in the four tests that start
  or admit a walk (`channel_released`, `packet_held_only_by_itself`, `unpinned_capabilities`, admission).
- Tests: channel_cycle_tests 12 (+1: cold, running, pinned Future; `Note` with a Future field in the test program);
  tweed_ownership `a_capability_hidden_in_a_future_of_a_message_counts_inside_the_cycle` (depth.ok `future_unread`,
  `future_none`, `future_cycle`, `both_hidden`; new tests/channel_cycles/hidden.ok `own`, `nested`, twins `own_read`,
  `nested_read`, `started`), `channel` filter 15, channel_pins 15, packet_tests 51; selection_tests' Channel literal.
- Mutations (r075b/m1363/mutate.py): no walk into Futures (unit + integration red), no hint (integration), a running
  Future looked into (unit), a pinned one (unit), its own channel's hidden capability not counted (integration), one
  level only (integration), admission without the hint (integration). The hint not taken back at `take_packet`: no
  change (a hint too high costs a walk only).
- Differential fix1364 vs fix1363 (debug, `OKKAMA_VERIFY_OWNERSHIP=1`): tests/channel_cycles, result_borrows,
  root_cleanup and c1 (240 cases): 10 changed, the hidden forms (depth.ok and c1 `future_unread`, `future_none`,
  `future_cycle`, `both_hidden`; hidden.ok `own`, `nested`), each now without leaks; no leak left anywhere; the walk
  found hidden capabilities in 6 more (twins, output unchanged). t/ and examples (419): 0 changed, never fires.

## #1364 a channel is checked again when the last pin of its capability goes — fix/1364-unpinned-capability, on release/075-int-4 a0f9bd268 (2026-12-11)

Follow-up of #1347 F1 (Fable's review; probe a2, recovered from the review's transcript into
r075b/probes1363/a2.ok). Worktree okkama-work/p-0750-1357 (the #1357 one), target t-0750-1357
(bin/okkama-int4 = a0f9bd268, okkama-fix1364 = the fix, debug); remove both after the merge.
- Fix (failures.rs, lent.rs): `unpinned_capabilities` checks the channel of a capability in a live packet whose last pin
  went, as `channel_released` does; `close_unpinned_into` drains what closes. Four places: the closing region's own
  pins (`release_pins_keeping` returns them), a packet drained in a close, a lent child dying in a close
  (`release_lent` returns its unpinned identities), a lent child ending on its own (`release_lent_ended`: into its
  keeper). Not `release_result_pins` (decisions.md).
- Tests: sparrow-core channel_cycle_tests 11 (+3: the region holding the pin closes, the packet holding it closes, a
  pair); packet_tests 51 (4 calls adapted to `release_lent`'s result); tweed_ownership
  `a_channel_whose_last_outside_holder_goes_closes_with_it` (tests/channel_cycles/unpinned.ok, 12 shapes: unread,
  taken, lent in a block of its own or in the channels' block, pairs and one channel, outside message first or
  second; three engines and `OKKAMA_VERIFY_OWNERSHIP=1`), `channel` filter 15, channel_pins 15.
- Mutations (r075b/m1364/mutate.py): no re-check of the closing region's pins (2 unit + integration red), of a drained
  packet's (1 unit + integration), of a lent child's end (integration), only the own-packet case (1 unit +
  integration). The PINNED early exit removed: no change (a shortcut; the walk sees the other pin).
- Differential int4 vs fix (debug, `OKKAMA_VERIFY_OWNERSHIP=1`): tests/channel_cycles, result_borrows, root_cleanup and
  c1 (235 cases): 6 changed, the #1364 forms, each now without leaks; leaks left only #1363's hidden forms (depth.ok
  and c1 `future_*`, `both_hidden`), as on the base. t/ and examples (419): 0 changed, the rule never fires.

## Integration batch 3 of 0.7.5 — release/075-int-3, from release/075 15c7ed0c0 (2026-12-11)

One item: #1398 (fix/1398-vsix-release 4fd22fd07, made on 995ec712d) cherry-picked onto batch 2. Conflicts only in
text: CHANGELOG.md, docs/map/state.md, docs/map/decisions.md (both entries kept) and vscode-okkama/README.md (the
#1399 sentence about a module's other files joined to #1398's "Diagnostics" point). Code maps current, std inventory
current, no Bible chapters touched. Worktree okkama-work/p-0750-int. Checks: CI, Audit, Miri on the PR into
release/075, Wave on wave/075-int-3 (incl. the VSIX job), all at the exact candidate SHA. Differential: none (#1398
is tooling, no runtime or compiler change).

## #1394 the end counts an await chain of any depth — fix/1394-end-chain-depth, on release/075 30ad5d072 (2026-12-07)

## #1394 the end counts an await chain of any depth — fix/1394-end-chain-depth-3, on release/075 15c7ed0c0 (2026-12-10)

Found by the independent review of #1391 (r075/review-1391.md; probe r075/p1391/deep). Cause: `of_the_end` (tasks.rs)
walked waiters recursively with `depth < 64`: an async destroy at the end awaiting a chain deeper than 61 calls was a
false stall (exit 1). Fix: the walk is exact and iterative (chain without allocation, Brent's cycle check; a set of
frames seen from a frame with several running waiters). `end_may_be_woken` uses it. No field, `schedule`, `publish`,
`run_body` machine code identical. Worktree p-0750-1391 (branch switched), target t-0750-1391 (bin/okkama-base1394
= 30ad5d072, okkama-fix1394 = head); remove after the merge.
- Probe: depth 61/62/200 base exit 0/1/1, fix 0/0/0. Cost (gate, cage): end 4 000 deep 0.37 s, 16 000 deep 1.83 s
  (main 0.78 s): each walk linear, the unwinding O(d²) in all; ticket #1396 (Hotfixes TBD).
- Tests: async_destroy_tests 23 (+4; also `SPARROW_CORE_INTERPRET=1`), tweed_ownership 208 (+1,
  tests/root_cleanup/deep_chain.ok) with and without `OKKAMA_VERIFY_OWNERSHIP=1`, layout_runtime 2.
- Mutations: the old recursive walk with `depth < 64` and a chain bound of 64 (unit + integration red); no cycle
  check on the chain and no set of frames seen (the unit cycle/shared-waiters test hangs, killed by an alarm at 60 s).
  After Fable's review (fix_then_merge, r075b/fable-review-1394.md): +2 unit tests from the review,
  `the_ends_walk_ends_on_a_tail_into_an_await_cycle` and `the_ends_walk_counts_running_waiters_only_and_tries_every_path`
  (`SPAWNED` is now `pub(crate)` in tasks.rs for them). Mutations they catch, all green on the 15 earlier tests: Brent's
  tortoise never moves (the tail test hangs), waiters counted in any state, the branching walk queues settled waiters,
  it returns the first root's verdict without trying the other paths, a SPAWNED frame is the end's even when a
  given-up frame awaits it (the last four: the rules test red).
- Rebased from 30ad5d072 onto release/075 15c7ed0c0 (integration batches 1 and 2; only CHANGELOG, decisions.md and
  state.md conflicted, both entries kept). The branches fix/1394-end-chain-depth (d84123668) and -2 (06c25a503, Wave
  48616056325 green) are superseded; this one is a fast-forward of release/075.
- Differential 30ad5d072 vs head: probes r075/** and rstack/probes 2904 pairs, 7 changed, all f3
  `leaves_child`/`leaves_group_child` (the known timer race); t/, examples, Bible examples 687 × JIT/interpreter: 0;
  std/async `run -t`: 0.

## #1357 a finished Future a close keeps takes what its result borrows — fix/1357-finished-future-takes-borrowed, on release/075 15c7ed0c0 (2026-12-10; made on 30ad5d072)

Fable's design 2 §4 (step 2), prototype ported onto release/075 (its #1354/#1356 parts were merged in another form).
Worktree okkama-work/p-0750-1357, target t-0750-1357 (bin/okkama-base = 30ad5d072, okkama-refactor = e053d4887,
okkama-final = 5ac1cac8d, debug); remove both after the merge.
- e053d4887: `pin_stops`'s walk as `holdings_walk` with a visitor (`AtHolding`, `Pins`), each step carrying `via`; no
  behaviour change. 5ac1cac8d: `finished_keep`/`result_borrows` (lent.rs) after the keep walk in `region_close_until`;
  `WalkInfo::beside_finished` (a walk that stops at a finished Future) for what stays beside; the keep walk again after
  the move. Not Fable's lent walk for "beside" (it keeps a pool a container result reaches, which the close then
  destroyed), and a kept packet counted by its members (decisions.md, #1357).
- Tests: sparrow-core packet_tests 51 (+5, packets on and off agreeing), async_destroy_tests 19, channel_cycle_tests
  8, held_tests 3; tweed_ownership 213 (+6 over tests/result_borrows k5, k10, k15; k15 gains the shapes `lit`,
  `twin_lit`: the maker's close resumes after an async destroy) and channel_pins 15, with and without
  `OKKAMA_VERIFY_OWNERSHIP=1`. Mutations (scratchpad r075b/1357/mutate.py): no fix (3 unit + 5 integration red), no
  beside check (2 unit), no packet members in it (1), no repeated keep walk (1, the pair the close does not list), one
  `via` (1), the lent walk as beside (1). Not caught by a mutation: a static resource collected (the moving walk takes
  only free or region-owned identities anyway).
- Differential 30ad5d072 vs the fix (debug, cage, `OKKAMA_VERIFY_OWNERSHIP=1`): probes r075/** and rstack (879 shapes ×
  JIT, GC stress, interpreter, `PACKET_MIN=1`): 35 changed, all #1357's forms in their copies (k5
  `returned_through_receiver`; k10 `through_receiver`, `through_block`, `wrapped`, `twice`, `raced`, `taken`,
  `taken_argument`, `dropped`, `dropped_argument`; k15 `bound`, `lent_to_child`, `passed`, `sour`, `slow`,
  `main_fails`, `read_by_child_waited`), each now its twin's output; noise as on the base (p16 stack-overflow crashes,
  f3 timer race; k4 `opened_again`/`opened_passed` timed out under load and are equal alone). The rule also fires,
  output unchanged, in `through_argument`, `passed_argument`, `argument_read_by_child*`, `read_by_child`,
  `returned_through_argument`. Refactor alone vs base: 0 changed (same noise). Leak counters only c1 (#1363) and a2
  (#1364), as on the base; no double destroy. t/ and examples with the Bible's (419 × JIT, interpreter): 0 changed, the
  rule never fires; std/async `run -t` (11 × JIT, interpreter): 0 changed, never fires. Bible `build.py --check`
  256/256 (24-notes-tests hit the cage's CPU limit once on the debug build, passes alone on base and fix).
- Wave on 5ac1cac8d: 48605986465 green. Micro A/B not run (the release's covers it): the common close pays one walk
  over the Futures its keep walk passed (none usually); a walk of a kept finished Future's result when there is one.

## Integration batch 2 of 0.7.5 — release/075-int-2, from release/075 995ec712d (2026-12-10)

One item: #1399 (fix/1399-lsp-source-set a8285b517, made on 30ad5d072) cherry-picked onto batch 1. Conflicts only in
text: docs/map/state.md (both entries kept) and vscode-okkama/README.md (batch 1 rewrote it in English; the #1399
paragraph became part of the "Diagnostics" point in English). Code maps current, std inventory current, no Bible
chapters touched. Worktree okkama-work/p-0750-int. Checks: CI, Audit, Miri on the PR into release/075, Wave on
wave/075-int-2, all at the exact candidate SHA. Differential: the one from #1399 (LSP only, no runtime change).

## #1399 the editor analyses a file with its module's other files — fix/1399-lsp-source-set, on release/075 30ad5d072 (2026-12-10)

`okkama lsp` checked each open file as a lone root, so a module split over files (the payment pilot: main.ok,
ledger.ok, wire.ok, `module payment_pilot;`) reported its siblings' declarations as unknown. Now `Server::check` takes
the file's source set (`lsp/source_set.rs`: blade.toml `[build] entry`, else same-directory same-module files joined
by need, `ide::needed_siblings`) and runs `commands::inspect_module` (multi-root `lowering::inspect_module`, the roots
`check` takes). A sibling's error is published on the sibling, not copied onto the first import; watched-file
registration (`**/*.ok`, `**/blade.toml`) re-checks the open files. LSP/IDE only; no language change.
Worktree okkama-work/p-0750-1399, target t-0750-1399 (okkama-base = 30ad5d072, okkama-fix2 = the fix); remove both
after the merge.
- Reproduction (protocol, only main.ok open): base `Undefined action "Helper"` (issue's sample) and 20+ false errors
  on the pilot's main.ok, wire.ok 'Type "PaymentState" is not declared'; fix: no diagnostics on main.ok/wire.ok,
  hover and definition reach wire.ok/helper.ok. `okkama check` of the pilot passes on both.
- Tests: okkama-compiler `--lib module_files` 4 (header, joining by need, multi-root inspection with hover,
  definition, sibling error/warning in the sibling, imports file-local, duplicates in both files; a sibling that
  does not parse; test mode from any file); okkama-cli `--test lsp_modules` 4 over stdio (closed siblings;
  open/edit/revert/close and add/remove through didChangeWatchedFiles with versions and definition targets; other
  directories, modules, versions, sibling imports, separate programs, blade listing; watcher registration).
  Unchanged: `--lib ide::` 60, `--lib commands::` 19, `--test cli lsp` 8 and `lint` 6.
- Mutations (all red): set always alone, listing ignored, sibling errors copied onto the import line, sibling
  warnings dropped, any module joins, two mains join, no watcher registration, watched changes ignored, test mode
  from the checked file only.
- Differential base vs fix (protocol, each .ok of the 54 directories whose files share a module, plus bench/micro/std (709 files, over the bound), opened alone then closed, own-file diagnostics):
  1 changed of 1619: conformance L06 multifile.shared-declarations/main.ok loses its false `Undefined action
  "Greeter"` (part.ok joins). The duplicate-declaration and imports-are-file-local cases, t/, Bible examples, cli
  test directories of separate programs: unchanged.

## #1398 the VS Code VSIX as a release asset — fix/1398-vsix-release, from release/075 995ec712d (2026-12-10)

Worktree okkama-work/p-0750-1398, target t-0750-1398 (gate okkama; vsix-old = v0.7.4's extension tree; vsc-profile-*
= isolated VS Code profiles); remove both after the merge. No runtime or compiler change: no differential.
- New: .github/workflows/vscode.yml (called by packages.yml and the Wave), tools/vscode/{build-vsix.sh,
  check-vsix.py, test_check_vsix.py, lsp-smoke.py, release-notes.md, package.json + lock (vsce 4.1.1)};
  packages.yml: `vscode` job, the LSP smoke in each platform's smoke test, publish needs it, verifies every .sha256,
  release body = VS Code section + generated notes; Makefile `$(VSIX)` through build-vsix.sh.
- Extension 0.12.0: grammar `test.case` (was highlighted as the `match` keyword), license GPL-3.0-only + LICENSE copy,
  repository field, devDependencies vscode-textmate 9.3.2/vscode-oniguruma 2.0.1, README (release install, server
  selection, the editor's diagnostics after #1382), CHANGELOG.
- Local checks: `npm test` 232/232, `npm run test:tokens` 97/97; mutation (grammar without `case`): 1 + 3 red.
  test_check_vsix 7/7; mutations of check-vsix (licence text, downgrade, bytes, unexpected file, dev packages) each
  red. build-vsix.sh --test: check OK (392 files). lsp-smoke on the tree's gate okkama in an installed layout: OK;
  without std or with a wrong version: red. lint on the smoke program reports 3 missing-docs, the LSP none.
- VS Code 1.147.0, isolated profile (--user-data-dir/--extensions-dir): v0.7.4's extension 0.11.0 installed, user
  settings written, `--install-extension 0.12.0 --force`: listed 0.12.0, settings.json byte-identical; app.ok opens as
  okkama, `test.case` scoped support.function.assertion, diagnostics (the type error only, no missing-docs), hover on
  Stdout from std, symbols Box/main/test — with the tree's okkama (gate profile), and again with the CI-built VSIX
  (Packages dispatch 48617655603 at b9c859a5) and that run's packaged macos-aarch64 tar.gz CLI as `okkama.serverPath`
  (both .sha256 verified after download): the same results.
- CI: Packages dispatch 48617655603 (b9c859a5; publish skipped, workflow_dispatch): VS Code job green (previous tag
  v0.7.4, extension 0.11.0, changed: 0.12.0 accepted), lsp-smoke OK on linux-x86_64, macos-aarch64, macos-x86_64
  (Rosetta). Found on the way, fixed here: the runner's Perl 5.38 vs `use v5.42` (grammar checks now in perl:5.42-slim),
  vsce 4 on Node 22.11.0 (ERR_REQUIRE_ESM; Node 24.11.0), a relative executable path in lsp-smoke.
- Not done here: publication. After the authorized v0.7.5 tag, download the VSIX and .sha256 from the release, check
  them and record it on #1398 (LLM-GUIDE §10 step 5).

## Integration batch 1 of 0.7.5 — release/075-int-1, from release/075 30ad5d072 (2026-12-10)

One candidate for a single fast-forward into release/075, in this order: #1408 (PR #1409, 2 commits, fast-forward:
serde_json 1.0.157 and the other RustSec/yanked updates in both lockfiles, notices), PR #1401 (2 commits
cherry-picked: VS Code extension in English, 0.11.1, brand icon), PR #1405 (1 commit cherry-picked: native
cold-start A/B `bench/startup/` required by tools/gate/gate.sh before a tag, related to #1404). No conflicts; this
commit adds their CHANGELOG entries. Worktree okkama-work/p-0750-int. Checks: CI, Audit (RustSec both lockfiles),
Miri on the PR into release/075, Wave on wave/075-int-1, all at the exact candidate SHA. No runtime code changes:
no differential needed.

## #1391 the end's stall report waits only for its own work — fix/1391-end-stall-report, on release/075 8cbfbe8fe (2026-12-07)

N1 of Fable's reviews of #1367 and of the stack. Cause: `schedule_until::<true>` (tasks.rs) called `wait_external` for
every pending timer and native request when nothing was ready, also those of frames the end gave up (ABANDONED) and
never resumes. Fix: `Runtime::end_may_be_woken` (cold): wait only when a pending timer or request belongs to a RUNNING
frame `of_the_end`; else report the stall at once. No timeout, nothing cancelled or removed (#1367 constraints).
Worktree okkama-work/p-0750-1391, target t-0750-1391 (bin/okkama-base = a70c66fcf, okkama-fix, okkama-fix2 = head,
gate profile); remove both after the merge.
- u5 `stall`: 3.5 s → 0.5 s (JIT, GC stress, interpreter), same output and report. given_up_waits.ok `stall`,
  `watch_stall` on the base: hang (cage timeout 60 s); on the fix: the report at once.
- Tests: sparrow-core async_destroy_tests 19 (+2: `the_end_waits_only_for_timers_and_io_of_its_own_work`,
  `a_stall_of_the_end_is_reported_before_a_given_up_tasks_timer_fires`; also with `SPARROW_CORE_INTERPRET=1`,
  `SPARROW_CORE_GC_STRESS=1`); tweed_ownership 207 (+4, tests/root_cleanup/given_up_waits.ok under a 120 s watchdog,
  three engines), with and without `OKKAMA_VERIFY_OWNERSHIP=1`; layout_runtime 2 (Runtime unchanged).
- Mutations: always wait (unit order test + 3 integration red, watchdog), never wait (control red), any running frame
  wakes (unit + 3 integration red), settled frames count, timers only, requests only (unit red; requests-only also
  the control).
- Differential base vs fix (gate, cage, `OKKAMA_VERIFY_OWNERSHIP=1`): probes r075/** and rstack/probes (2868 shape ×
  switch × JIT/GC stress/interpreter pairs): 0 changed but f3 `leaves_child`/`leaves_group_child` (the known timer
  race: every order appears on both binaries); wall time moved only on u5 `stall`. t/, examples, Bible examples (687 ×
  JIT/interpreter): 0 changed; std/async `run -t` (11 × 2): 0 changed. Machine code of `schedule`, `publish`,
  `run_body` identical to the base. Bible `build.py --check` green.

## Ownership stack for 0.7.5 — release/075-ownership-stack, from release/075 a5b2aa2f5 (2026-12-06)

One candidate for a single fast-forward into release/075, in this order: #1354 (2 commits), #1356 (4), #1367 (11:
the lone branch's chain before its rebase, then A2's tests and texts, and its state; #1316's and #1382's entries kept
in every commit), #1347 (7, the local rebase 49d04ed6a over #1356, the missing `}` in tweed_ownership.rs restored in
its tests commit), F2 (#1362, new), the stack's texts. Worktree okkama-work/p-0750-stack, target t-0750-stack; base
binary for the differential: p-0750-stack-base (a5b2aa2f5), t-0750-stack-base. Remove all three after the merge.
- F2 (#1362): `queue_private` puts a channel's capability in a queue of its own, taken after the Futures in
  `region_close_until`'s first loop. b2 `group_bound`/`spawn_bound` (one channel) and b1 (the pair) now equal their
  fresh twins (before: the message destroyed under the child); asyncq `spawn_bound`, `spawn_bound_unread` exit 0 with
  the async destroy after `main ends` (#1367). Not a twin: asyncq/b2 `group_bound_unread` keep the end until the
  group closes (lent to the group, Bible 20.9), the fresh twin closes it with the child. Tests: tweed_ownership
  `a_bound_receiving_end_a_surviving_child_borrows_closes_after_the_child_takes_it` (tests/channel_cycles/
  one_channel.ok, async_destroy.ok, tasks.ok), unit `a_close_queues_a_channels_capability_after_the_futures_not_with_
  the_groups`. Mutations: the capability back with the groups (both red), capabilities before the Futures (cli red).
- Texts: CHANGELOG [Unreleased] (Fixed #1362; #1356's entry with #1367; Known limitations #1363, #1364, #1360/#1356
  without the "cannot await" sentence, #1367's old paragraph gone), Bible 20.9 EN/RU, decisions (R3 settled).
- Head checks (debug): tweed_ownership 202/202 and channel_pins 15/15, with and without `OKKAMA_VERIFY_OWNERSHIP=1`;
  sparrow-core `--lib` packet_tests 46, channel_cycle_tests 8, async_destroy_tests 17 (also with
  `SPARROW_CORE_INTERPRET=1` and `SPARROW_CORE_GC_STRESS=1`), layout_runtime 2 (hot part 5920, `PINNED_SIZE` 6248 from
  #1347's `channel_packets`, unchanged by F2). Every ticket boundary compiles with its tests; `gen.py --check` green
  at every commit; Bible `build.py --check` 256/256.
- Differential release/075 a5b2aa2f5 vs the head (debug, cage, `OKKAMA_VERIFY_OWNERSHIP=1`): probes r075/** with
  fr1367 and asyncq (819 shapes × JIT, GC stress, interpreter, `PACKET_MIN=1`): 167 changed: 114 exit 0 both with a
  new order (the stack's fixes), 23 exit 1 → 0 and 26 exit 1 → 1 (refused "in a synchronous scope" on the base), 2
  exit 0 → 1 (fr1367 pa, pa2 `root_keeper`: A2), 2 p16 compiler-recursion crashes alike. q3/q5/asyncq/pa3 exit 0.
  Against the union binary of #1367's check (t-0750-1367/bin/okkama-union-v3) the JIT runs are equal but p16 and f3
  `leaves_group_child` (two timers race, as noted). Leak counters left: c1 hidden forms (#1363, 8 runs of 2 copies,
  leaking on the base too) and a2 (#1364, 4). a2 `own_unread`, `own_taken` did not leak on a5b2aa2f5: there #1312's
  rule C destroyed the message before it was read (#1365); they leak now as on 0.7.4. No double destroy. t/ and examples with the Bible's (419 × JIT, interpreter): 0
  changed (servers exit 232 in the cage on both); std/async `run -t` (11 × JIT, interpreter): 0 changed.
- PR #1390, CI pull_request 47665966858 (Linux "Tests (debug)"): two tweed_ownership tests failed on d35401ffc (push
  CI 47661758787 green on the same SHA): the destroy trace empty in one engine's run, stdout and exit equal. Cause: the
  test harness, not the runtime. #1362's and #1347's tests both run tasks.ok's `group_fresh`, and `three_engines` and
  `run_with` named their directory by the shape and the process only, so one test's `remove_dir_all` took the other's
  trace (both messages name /tmp/tweed-channel-cycles-tasks-group_fresh-13710; removing the directory 0.2 s into a run
  gives exit 0, the same stdout and an empty trace). Fix d470160b0: `run_dir` adds a per-call counter; regression test
  52a4286c2 (mutations red). Linux debug in Docker, whole tweed_ownership: d35401ffc 1 failure in 10 runs (the same
  message); the fix 0/20 unloaded and 0/20 with six busy loops, the two tests alone 0/25 on 2 CPUs with six busy
  loops; the head with the regression test 0/5 loaded. Fable's final review of the stack (r075/fable-review-stack.md):
  merge; T1–T4 applied (CHANGELOG #1362, Bible RU 20.9, a packet_tests comment, this entry).

## #1347 channels whose unread messages hold only each other's capabilities — fix/1347-two-channel-cycle (2026-12-06)

Branch from release/075 d60f96c7f; worktree okkama-work/p-0750-1347, target t-0750-1347. Not merged (the coordinator
merges). Runtime only (decisions.md, #1347's entry): `Channel::in_packets`, `Runtime::channel_packets` (cold),
`capability_moved` counts entering/leaving another channel's packet, `take_packet` for every packet taken,
`closed_channels` (forward walk plus fixpoint) from `channel_released` and `packet_held_only_by_itself`.
- Layout: hot part unchanged (5920), `PINNED_SIZE` 6240 → 6248 (+8, the boxed map). Micro A/B not run for this ticket:
  only moves of channel capabilities and packet closes touch the new code; the release's micro A/B covers it.
- Tests: tweed_ownership `CHANNEL_CYCLES` (two channels: fresh, bound, closed, mixed with an own capability, main's
  scope; borrowed capabilities handed in by pins, `backs`; three in a ring; a read breaking the cycle; a receiving end
  kept outside), three engines plus `OKKAMA_VERIFY_OWNERSHIP=1`, expectations from read twins on d60f96c7f; sparrow-core
  `channel_cycle_tests` (4). tweed_ownership 167/167 and channel_pins 15/15 with and without OKKAMA_VERIFY_OWNERSHIP=1,
  packet_tests 40/40, layout_runtime 2/2. Mutations: see the tests commit (the drop on leaving a packet only adds walks
  that close nothing: caught by a unit test only).
- Differential d60f96c7f vs the fix (debug, cage, OKKAMA_VERIFY_OWNERSHIP=1): Fable's probes p/n, joint j1–j11, joint2
  and joint3 k-probes, 246 shapes × JIT, GC stress, interpreter, `SPARROW_CORE_PACKET_MIN=1`: only n2 `two_channels`
  changed (now destroys both messages; no leak counter left anywhere); k1 `future_lent` timed out once under load on both,
  equal when rerun alone. t/ and examples with the Bible's examples, 419 programs × JIT and interpreter: 0 changed
  (web/login.ok timed out on the base under load, equal alone); std/async `run -t` 11 modules: 0 changed. The #1347
  counters fire in no corpus program.

### After Fable's review of 13720ee09 (rebased on release/075 4e28cdfa9, 2026-12-06)

Review: scratchpad r075/fable-review-1347.md. Done here: F1 (1ad6d7227), F3 (734294a57), tests (3454a3dfb), the hidden
form back in Known limitations (#1363). Not here: F2 (#1362, after #1354/#1356; done on the ownership stack, see its
entry); a2 (an outside pin gone, nobody took the capability: the messages stay, as on 0.7.4; #1364).
- Visible without F2: a bound receiving end that a group child or a spawned task borrows (`b1 group_bound`,
  `spawn_bound`) dies before the child takes it; the pair then closes under the child, which reads a destroyed message
  (on the base the leak hid it). F2 must land before the release.
- F3, Fable's p1 (median of 5, release, no cage), N = 100/200/400/800: base 0.028/0.027/0.029/0.029 s; before
  0.028/0.033/0.066/0.309 s; after 0.028/0.029/0.033/0.040 s. Debug after: N=800 0.420 s (before: 4.42 s).
- Tests: tweed_ownership 174/174 and channel_pins 15/15 with and without OKKAMA_VERIFY_OWNERSHIP=1, channel_cycle_tests
  7/7, packet_tests 40/40, layout_runtime 2/2 (Runtime unchanged by the review). Mutations: the tests commit.
- Differential 4e28cdfa9 vs the head (debug, cage, OKKAMA_VERIFY_OWNERSHIP=1): Fable's p/n, joint, joint2, joint3 and
  r1347 probes, 312 shapes × JIT, GC stress, interpreter, `SPARROW_CORE_PACKET_MIN=1`: of the old probes only n2
  `two_channels` changed; r1347: the former leaks now close, a1 `own_then_outside` and f1 `own_lent` are right again
  (#1312's form), a2 `own_*` leak instead of destroying early (as 0.7.4), b1 `group_bound`/`spawn_bound` (F2). Leak
  counters left: a2 (4) and c1's hidden forms (4). t/ and examples with the Bible's examples, 419 programs × JIT and
  interpreter: 0 changed (web/chat.ok timed out on the base's interpreter, servers time out in the cage on both);
  std/async `run -t` 11 modules: 0 changed. No #1347 walk in any corpus program.

## #1367 the end of the program awaits an async destroy — fix/1367-root-awaits-async-destroy, from release/075 4e28cdfa9 (2026-12-06)

Worktree okkama-work/p-0750-1367, target t-0750-1367; union check (local, not pushed) in p-0750-1367u / t-0750-1367u:
fix/1347-two-channel-cycle 49d04ed6a (over #1356 012b90021 over #1354 cce7e3a62) + F2 patch + this fix. Design:
decisions.md (#1367 entry), scratchpad r075/d1367-design.md; Fable's review r075/fable-review-1367.md (F1–F5, T1).
- Runtime: `close_root_awaiting` (awaits = true), `await_root_destroy` (shielded, observed destroy Future and the
  scheduler `schedule_until::<true>`), `end_cleanup_round` (what a destroy left; none after an engine stop, F4),
  `fold_let_go_failures`. Resumes by state (`tasks::End`, `of_the_end`, ABANDONED bit, `abandon_spawned`), after the
  review's prototype 2; the first rule (serial above `from`) is gone. No Runtime field.
- Probes: q3/q5/asyncq on the union exit 0, each destroy once and in order, four configurations with
  `OKKAMA_VERIFY_OWNERSHIP=1`; fr1367 f1, f2, f3 stuck_rounds, f5, f5b fixed; pa3 root_keeper on the union exit 0.
  A2, owner 2026-12-06 ("an unfinished cleanup is an error"): pa/pa2 root_keeper (a destroy at the end that needs a
  task the end cancelled) exit 1 on the union where release/075 lost the destroy (exit 0); with `main` failing, its
  report and code stay, the cleanup failure follows once (test `cancelled_dependency.ok`).
- Tests: tweed_ownership `root_cleanup_shape` block (tests/root_cleanup: end, let_go, closed_by_root,
  stalled_destroy, several, cold_future, cold_future_started; 17 tests, three engines, also with verification);
  sparrow-core async_destroy_tests (10 for #1367). Mutations (scratchpad r075/d1367/mut.py): every point turns a test
  red. Union: tweed_ownership 200/200 with and without verification.
- Differential 4e28cdfa9 vs the final code (debug, cage, `OKKAMA_VERIFY_OWNERSHIP=1`): probes r075/** with fr1367
  (811 shapes; JIT, GC stress, interpreter, `PACKET_MIN=1`): 49 changed, every one refused on the base ("released in a
  synchronous scope"): 23 now exit 0, 26 still exit 1 with their own report; none from exit 0 to a failure (the p16
  compiler-recursion probes crash alike); configurations agree but f3 leaves_child (two timers race, as in Fable's
  run). t/, examples and the Bible's (419; JIT, interpreter): 0 changed; std/async `run -t` (11): 0 changed. No new leak
  counter or double destroy. Bible `build.py --check` 256/256. Rebased on release/075 0eb49b22b (#1316: std and its
  tests; documents only conflicted).
- fix/1347-two-channel-cycle 49d04ed6a's tweed_ownership.rs misses a `}` after
  `a_future_leaving_at_a_drain_does_not_pin_a_group_another_packet_of_the_close_holds`. Stack texts to replace:
  scratchpad r075/d1367/stack-texts.md.

## #1356, owner's variant — fix/1356-carry-futures (2026-12-06)

On top of fix/1354-keeper-futures (worktree okkama-work/p-0750-1356, target t-0750-1354). The child that leaves at its
group's drain carries its Futures, not groups or channels (owner: no new async-destroy failure); it leaves once the
close's groups have closed.
- Runtime: `lent.rs::lend_runnable`, lend's owner-of-keeper check; `region_close_until` calls `lend_runnable` for
  the Futures out of drained regions once no group is left in its queue (Fable's review R1/R2 of 5e6af9945, whose
  `Closing.groups`/`queued_as_group` are gone).
- Tests: tweed_ownership 172/172 with and without `OKKAMA_VERIFY_OWNERSHIP=1` (k14 drain forms; `ends_cleanly_once`
  over k17 newer, k9 inner_group, k16 block_fails_inner, newer_lent, q4 message_first/group_first/twin; q2 kept and
  kept_pipe against their twins; k16 two_groups_own*); packet_tests 46/46.
- R3 settled by #1367 (the end awaits an async destroy): on the stack q3 `root_keeper`, `then_drained` and q5
  `spawn_running` end with exit 0, each destroy once.
- Probes against release/075: changed exactly the five #1354 forms of the branch below plus k14 `root_keeper`,
  `then_drained`, `twin_root`; k17 `newer` stays clean, `older` fails as on release/075; newer_lent, k9 inner_group,
  k16 block_fails_inner unchanged (#1356 stays open for groups).
- Probes j1–j11, p/n unchanged (only n2 `two_channels`, #1347). Differential release/075 vs this branch (debug, cage,
  JIT and interpreter): t/ 70, the Bible's examples 256, examples/ 342: 0 changed, no double destroy; std/async
  `run -t` 11 modules: 0 changed (before the R1/R2 fix; the repeat after it is in the coordinator's report). Mutations: drained Futures
  never leave, they leave before the close's groups (as 5e6af9945 did), the holder stays: each caught by a unit and an
  integration test; lend's owner check: unit test only (defensive).

## #1354 alone — fix/1354-keeper-futures (2026-12-06)

Owner, 2026-12-06: no new async-destroy failure from #1356, so the joint diff fix/1354-1356-keeper-futures (pushed,
not merged) is replaced by two branches from release/075 4e28cdfa9: this one (#1354) and fix/1356-carry-futures on
top of it (worktree okkama-work/p-0750-1356). Worktree okkama-work/p-0750-1354, target t-0750-1354.
- Runtime: `lent.rs::taken_by_keeper` (holder follows its Future; a finished one pins its result's borrows; one that
  can still run gets a holder without pins, `publish` pins later), called from `lend`'s `taken` loop and from
  `region_close_until`'s finished-child branch. No Runtime field (`--lib layout_runtime` green).
- Tests: tweed_ownership block at the end (`keeper_shape`: three engines plus `OKKAMA_VERIFY_OWNERSHIP=1`; files
  `tests/result_borrows/k5.ok`, `k14.ok`, k6 `taken_running`), 167/167 with and without `OKKAMA_VERIFY_OWNERSHIP=1`;
  channel_pins 15/15; packet_tests 44/44 (four new).
- Probes against release/075 (debug, cage, JIT/GC stress/interpreter/`PACKET_MIN=1`): changed exactly k5
  `taken_running_receiver`, `taken_running_argument`; k14 `two_readers`, `with_finished_child`,
  `with_finished_child_later` (each now equal to its finished twin). k14 `root_keeper`, `then_drained`, `twin_root`
  stay as on release/075 (they need the drain of fix/1356-carry-futures); nothing got worse.
- Probes j1–j11, p/n: unchanged (only n2 `two_channels`, #1347, leaks, as on release/075). Differential release/075
  vs this branch (debug, cage, JIT and interpreter; stdout, exit, report, destroy trace): t/ 70, the Bible's examples
  256, examples/ 342: 0 changed, no double destroy; std `run -t` std/async (11 modules): 0 changed. Bible --check green.

## #1382 the editor leaves out `missing-docs` warnings — fix/1382-lsp-missing-docs, from release/075 (2026-12-06)

Worktree okkama-work/p-0750-1382, target t-0750-1382 (remove after merge). The LSP had no diagnostic configuration
(initializationOptions carry only `stdlibPath`/`importDirs`), so the narrow filter: `lsp.rs::shown_in_editor` drops a
diagnostic with code `missing-docs` and severity Warning before publishing (own file, copies on the import line).
A completed std wave's `missing-docs` error still publishes (it fails `check`). No flag; `okkama lint`/`man`, doctests,
std documentation gates, `ide::lint`/`ide::index` unchanged; `Inspection.diagnostics` still carries the warning.
Playground (okkama-wasm) not touched. Docs: `okkama lsp --help`, Book 28.3 EN/RU, vscode-okkama README, pipeline.md.
- Tests: cli `lsp_leaves_out_missing_docs_and_publishes_the_rest` (stdio, default invocation: open, type and syntax
  errors on didChange, back to the text, opened import's own lint and its error copied on the import, then
  `okkama lint` still names all ten declarations); `lsp_an_importer_does_not_replace_an_open_file_diagnostics` now
  uses `unresolved-doc-link`; unit `the_editor_leaves_out_only_missing_docs_warnings` (bin test: Wave only, the hook
  refuses `--bin`). Mutation (filter off): both cli tests fail.

## #1316 a shared client's opening owns its connecting — fix/1316-shared-opening, from release/075 4e28cdfa9 (2026-12-06)

Worktree okkama-work/p-0750-1316, target t-0750-1316 (macOS, gate profile), Docker volume
okkama-gate-target-p-0750-1316 (Linux gate okkama and cli tests); remove all with the worktree. Std only
(http/client.ok; decisions.md, #1316 entry): `HttpSharedClientConnector`, `take(key, url)`,
`transport.opening(connector.connecting(url))`. Not merged into release/075 (the coordinator merges).
- Measured (`OKKAMA_DEV=runtime`, "discarding group: values kept until it closes"): two requests on one opening, both
  timing out (no socket, cage), 3 events: h2 9 → 0, mixed 6 → 0; 30 events: 90 → 0, 60 → 0. With a server (Docker),
  the first leaving by its timeout or cancelled, the second and a third answered: base 10 → 0; root entries 0 on both.
- Tests: std server.ok `a request waiting for the connection another opens is answered after that one leaves
  (#1316)` (h2c and mixed, timeout and cancel; JIT, interpreter, `OKKAMA_VERIFY_OWNERSHIP=1`, GC stress); cli
  `a_shared_clients_opening_keeps_nothing_of_a_request_that_left` (h2c, mixed, HTTP/1.1 control; counters). Mutations:
  base client.ok and a `let`-bound connecting in `take()` fail the cli test (kept 10); closing the conversation for
  the waiters and a leaving request awaiting the opening fail the std test.
- Differential vs release/075 (Docker, Linux gate okkama): 25 std http/web modules `run -t` identical (76 passes, plus
  the new one), also under `OKKAMA_VERIFY_OWNERSHIP=1` and the interpreter; examples/web and examples/http (14) and the
  Bible's 24-*-tests, JIT and interpreter, all green on both; t/ imports no HTTP.
- PR #1368, CI 47643873918 (Linux "Tests (debug)"): the cli test's first case printed `h2 timeout: a timed out late`.
  Cause: the old check bounded a's leaving at its deadline + 1 s, and the first timeout of a run pays the JIT's
  compile of the leaving path (the same on release/075's client). Docker, debug okkama: first timeout case +430…480 ms
  past the deadline (whichever protocol runs first; h2 again later +2…9 ms), gate build +240 ms, interpreter +68 ms;
  with 4 busy loops on 2 CPUs +1.4…1.5 s, base and fix alike ("late"). Fix of the check (cli and std test): a leaves by
  its own deadline (not before it on a timeout), while b still waits (`!b.done()`) and before b's deadline: a request
  that waited for the opening (held by the gate until a left) could leave only at b's deadline. No bound on the
  machine's time past the deadline; b starts 3.5 s after a (cli, limit 4 s; std 2.5 s, limit 3 s), so that much
  slowness is tolerated. Debug, loaded: 20/20 pass (a left 5.3–5.5 s with limit 4 s, ≥ 3.2 s before b's deadline),
  unloaded 10/10; the "awaits the opening" mutant now prints `late` (a left 7.76 s, b's deadline 7.72 s), the "closes
  for the waiters" mutant fails b.

## #1305 HTTP/2 per-frame cost — perf/1305-h2-frames, from release/075 d60f96c7f (2026-12-06)

Worktree okkama-work/p-0750-1305, target t-0750-1305; Linux toolchains okkama-work/tc-0750-1305 (release/075) and
tc-0750-1305b (with the Sparrow commit), Docker volume okkama-gate-target-p-0750-1305 (remove with the worktree).
Design and what was not taken: decisions.md, #1305 entry. Commits: Sparrow byte buffers copy slices (2047c8ad2);
HTTP/2 buffered reading, grouped writes, four-frame grants, end of stream on the last DATA frame (std internals only,
`inventory_std.py --write` changes one internal module's title).
- Measured (one process, client and server, h2c loopback, Docker, interleaved A/B, the bench program in the session
  scratchpad): 4 MiB PUT 35–41 → 10.6–11.1 ms, GET 34.5–35.6 → 10.8–11.0 ms, 3-byte PUT 473–500 → 358–377 µs, HTTP/1.1
  unchanged; curl → Okkama server PUT 21–23 → 10 ms, GET 7.4–8.1 → 4.0 ms. Std alone took the PUT to ~20 ms; the
  native buffer fix the rest. Per DATA frame: 146 → 39 awaits, 89 → 25 futures, 577 → 227 region adds; bytes
  allocated unchanged (~6.5 copies of a payload byte over both sides).
- Micro A1 B1 B2 A2 (n 20 000, 5 runs; 35 http2-* cells plus io-buffer-writing, http-body-stream, http1-body-bytes,
  websocket-reading-frame): −25% geomean; the two slower cells (+2.4%, +4.5%) are noise on a BAAB recheck.
- Tests: http2_reading (buffered frames, rule faults, frame limit), http2_output (one write per wake, cancelled group
  left out), http2_sending (four-frame group), http2_session/http2_server (END_STREAM on the last DATA frame; a
  buffered HEADERS keeps its CONTINUATION under the headers deadline); each mutant fails its test. HTTP/2 std modules
  also under `OKKAMA_VERIFY_OWNERSHIP=1` and `SPARROW_CORE_GC_STRESS=1`; curl (nghttp2 1.64) interop PUT/GET correct.
- Left: copies of DATA payloads (byte slices always copy, body buffer append/read, joins), the per-write cost of
  `StreamConnection.write_bytes`, a larger default SETTINGS_MAX_FRAME_SIZE/window (owner), small-request cost (stream
  setup, not frames).

## Second joint review (Fable) on b380a2e98: fix A for Futures, the keeper of a child in two groups (2026-12-06)

On fix/1346-result-borrow-pin (worktree okkama-work/p-0750-1314, target t-0750-1311), PR #1355:
- `region_add`'s `lone_frame` path owns a Future another holder pins (k3 `discarded_touch`,
  `discarded_running_touch` equal their bound twins); the big-array summary follows only an adopting walk (4.4).
- The keeper rule also runs for a child the closing region already owns (k1 `two_groups` equals
  `two_groups_reversed`). Not done, ticket #1356: a sibling group newer than the child's (k1 `newer_lent`).
- Tests (three engines plus `OKKAMA_VERIFY_OWNERSHIP=1`): `a_dropped_future_a_child_awaits_through_a_pin_is_the_
  receiving_scopes`, `a_child_in_two_groups_keeps_its_borrowed_group_with_it`; each mutation turns its test red.
- Words: SIBLING_GROUP and decisions.md say "older"; Bible 11.5 (EN, RU) and CHANGELOG #1353: the value waits for
  whoever keeps it for the task (its group or the program), and the CHANGELOG names the later destroy of a value an
  unread message or a kept result borrows when passed to a new child (k4).
- Next: the #1346 executor (20.9, tests k6).

## #1346 layout: `result_pins` is in Runtime's cold part (2026-12-06)

On PR #1355, CI's layout guard on macOS (`layout_runtime_hot_part_and_size_are_pinned`) failed: Runtime's hot part grew from 5920 to 5944 bytes, because #1346 added `result_pins: Vec<(Word, Word)>` to `Resources`.

The field now lives in Runtime's cold part, next to `let_go_failures`, so the hot part stays at 5920. Only closes that have such children touch it. `PINNED_SIZE` goes from 6216 to 6240 (+24). Following the guard, the micro A/B is measured again before release; for 0.7.5 it is required anyway.

Checks: `--lib layout_runtime` and `packet_tests` (40/40); `tweed_ownership` result_borrow (7) and async_destroy (7).

## #1346 a result keeps what it borrows through its destroy — fix/1346-result-borrow-pin (2026-12-06)

Rebased over fix/1311-ownership-cycles ef6a51951 (with fix A) and #1314's commits; worktree okkama-work/p-0750-1314,
target t-0750-1314. Runtime (decisions.md, #1314's entry): `pin_result_borrows` in the close's finished-child branch,
in `publish` and in `lend` (fix B), the holder released when the closing region's destroys have ended
(`defer_result_pins`); `drop_result_pins_of` removed (#1311's closing-region drop covers it). Bible 20.9 EN/RU,
CHANGELOG Fixed and Known limitations (#1354). Tests: tweed_ownership `RESULT_BORROWS`, the async destroy, and
`result_borrows_shape` over `tests/result_borrows` (Fable's j2–j10 probes: fix B, G2/G3/G4/§4.1 interactions, fix A,
main failing, a failing destroy); 158/158 with and without OKKAMA_VERIFY_OWNERSHIP=1, channel_pins 15/15,
packet_tests 40/40. Mutations: see the fix B commit. Probes (release builds, cage, JIT/GC stress/interpreter): j1–j11
fix B changes only j2 late_group/late_root and j3 lent_outer_group/lent_outer_root; p/n unchanged by fix B, n2
two_channels still leaks (#1347). Differential v0.7.4 vs this head (release builds, cage, JIT and interpreter;
stdout, exit, report, destroy trace): t/ and examples with the Bible's examples, 419 programs, 0 changed, 0 leak
counters, 0 double destroys; std/async `run -t` 11 modules, 0 changed (lock.ok and semaphore.ok repeat 3 trace lines
on both sides: their tests run apart). Bible build.py and --check green with this head.
Second joint review (Fable): Bible 20.9 and CHANGELOG name both cases not covered (#1354, #1357); tests k6 `late`
and `lent` (`tests/result_borrows/k6.ok`): a suspended async destroy of the result on fix B's `publish` and `lend`
paths, three engines, with and without OKKAMA_VERIFY_OWNERSHIP=1; mutations: without the call in `publish` the `late`
test fails, without the one in `lend` the `lent` test.

## #1314 a finished Future keeps no argument for a lent child — fix/1314-finished-future-lend (2026-12-06)

Branch from release/075 ff74aa0aa; owner's decision (decisions.md): variant B, scope narrowed after Fable's joint
review (a Future that finished with a result and is then given to a child; not extended). Runtime: `walk` (lent mode)
and lent's `pin_stops` take a DONE Future's result and its own regions' entries (`failures.rs::finished_holdings`).
Measured: a child given `f = lamp.shine()` after `await f` kept `lamp` to the keeper's end; 100 spawns kept 300 root
entries, 10 000 spawns RSS 29.6 MB; after: `off` right after `lend ends`, root 200, RSS 27.8 MB. Tests: tweed_ownership
block (11 cases, three engines), packet_tests two unit tests; Wave 47575025647 and, after the text, 47584493444 green.
On top of #1311 (cherry-picked in fix/1346-result-borrow-pin): tweed_ownership 142/142, packet_tests 40/40; conflicts
only in appended test blocks and documents.

## #1311, #1312, #1345: no ownership cycles, option B′ — fix/1311-ownership-cycles, local, not pushed (2026-12-06)

Worktree okkama-work/p-0750-1311 from release/075 ff74aa0aa (v0.7.4); target t-0750-1311 (cloned from Fable's
t-0750-fable). Not merged: the coordinator merges, before #1314 (p-0750-1314), with a joint review of both rules.
Design: Fable's review (B′, G1–G4 and rule C; decisions.md). Commits by step: G4 (#1345), G1+G2, G3, rule C (#1312),
the G1 keep re-walk, tests, documents.
- Probes (Fable's p1–p7, n1–n7, 94 shapes, JIT, interpreter, GC stress, `SPARROW_CORE_PACKET_MIN=1`): every former
  leak prints what its twin prints and leaves nothing owned at shutdown; every control unchanged; the four
  configurations agree. Still leaking: n2 `two_channels` (#1347, out of scope).
- Tests: tweed_ownership block at the end (`GROUP_CYCLES`, `OWN_GROUP`, `PINNED_RESULT`, `OWN_CHANNEL`, three engines,
  census and `identity left owned at shutdown` = 0; `the_gate_treats_a_kept_packet_as_its_members` at
  `SPARROW_CORE_PACKET_MIN=1`); packet_tests `owns_region`, G3, until-closed pins, G4, the keep re-walk. Mutations: see
  the commit of the tests (only the unpin of a value moved to the keeper is uncaught: defensive).
- Local differential v0.7.4 debug vs this branch's debug, in the cage: t/ 70, examples 77, the Bible's examples 268, on
  the JIT and on the interpreter: 0 changed stdout, exit, report or destroy trace; 0 leak counters on either side; the
  gate and rule C counters fired nowhere. std `run -t`, 506 modules on the fix (120 refused by the cage: network,
  processes): no gate, rule C or leak counter.
- Joint review (Fable): merge after fix A. Fix A (#1353, owner 2026-12-06: the receiving scope owns a value another
  holder pins; destroyed with it if the reader has finished, else after the last hold; once) in `region_add`, Bible
  11.5 EN/RU; a running lent child whose group drains gets the root as keeper (a borrowed sibling group goes with it).
  Tests j4, j7, j11, the sibling group (three engines plus `OKKAMA_VERIFY_OWNERSHIP=1`), unit tests for fix A and the
  closing-region drop; mutations in the commit.
- Differential v0.7.4 vs the new head (debug, cage): t/ 70, examples 77, Bible examples 268, JIT and interpreter: 0
  changes. Probes 94 + 52 (j1–j11), JIT, interpreter, GC stress, `SPARROW_CORE_PACKET_MIN=1`: the configurations
  agree; only `two_channels` (#1347) still leaks. std `run -t` 506 modules: no gate, rule C or leak counter; fix A fires
  in std/http/http2_session.ok (80 adds), with the same output and destroy trace as v0.7.4 (JIT, interpreter).
- Open: micro A/B of async and channel cells (`publish`, `hand_over`, `region_add` gained one check each).

## Release 0.7.4 candidate (2026-12-05)

- Code: release/074 1816c63b0. CI, Audit, Wave, Miri and Packages (47538047174) are green on it.
- The release commit adds documentation only:
  - CHANGELOG [0.7.4];
  - the SDK's tested combinations;
  - the Bible's HTML and PDF (EN, RU) and its std index, rebuilt with okkama 0.7.4 from that Packages run; `build.py --check` passes.
- Micro A/B against v0.7.3: no regression. 27 of the 66 pairs are reliable and all are noise (geomean −0.13%); the recheck and the std/HTTP pairs are noise as well. Report: okkama-docs/benchmarks/reports/2026-12-05-v0.7.4/micro.html.
- main is merged in: #1237, the official CLI image 0.7.3 (PR #1327). Its CHANGELOG entry moved to [0.7.4], and state and decisions keep both sides. Release PR #1344 had a conflict on these three documents.
- The Image workflow failed on the merged RC: image.yml compiled sample.c with `-I okkama-runtime-abi/include`, but #1238 moved okkama_ext.h to okkama-ext-abi/include. The path is fixed in image.yml.
- The SDK's first publication waits for the owner's own crates.io token. The handoff is okkama-work/sdk-publish-074/publish-sdk.sh; its `--check` mode passed.

## #1238: Linux x86_64 row of the SDK's tested combinations (2026-12-05)

`docs/extensions.md` said "being checked" for SDK 0.1.0 on Linux x86_64. That check has been done: okkama-mysql CI run 47525561719, SDK candidate 31325422a, whose crate and `tools/sdk` files equal release/074's. The row now lists what that run verified. Docs only.

The final preflight added two 0.7.4-candidate rows. Both ran `tools/sdk/check.py --okkama --blade` on 1816c63b0, with the archives from Packages run 47538047174:
- macOS arm64, local, Rust 1.97.0 and 1.97.1;
- Linux x86_64, run 47543892973 on branch preflight/074-sdk, which is merged nowhere, Rust 1.97.0 and 1.100.1.

Every check passed. The `.crate` sha256 values equal the final ones.

## #1341 follow-up: IANA Language Subtag Registry licence (2026-12-05)

The joint IANA/IETF statement (https://www.iana.org/help/licensing-terms) dedicates the applicable IANA/IETF rights
in registry data to CC0 1.0 (linked RFC text excluded, third-party rights untouched); iana.org/protocols and the
language-subtags-tags-extensions page point to the same registry file the 2026-09-17 snapshot pins. Inventory entry,
open questions (ISO 4217 now separate) and the pinned-input README updated; THIRD-PARTY-NOTICES regenerated by
tools/third-party/notices.py (--check 0). Snapshot, hash, generated tables, tzdb, SIX, RFC and WHATWG unchanged.

## #1238 SDK licence MIT OR Apache-2.0 — license/sdk-mit-apache-074, PR into release/074 (2026-12-05)

Worktree okkama-work/p-0740-sdklic from release/074 42f83bd55; target t-0740-lic. Cherry-picked from
license/sdk-mit-apache (SDK only; the §7 drafts are license/exceptions-draft-074): 3d81bb02d licence field literal
`MIT OR Apache-2.0` in the three manifests, LICENSE-MIT/LICENSE-APACHE in each crate as byte copies of
tools/sdk/licenses (Apache-2.0 as apache.org's, MIT with `Copyright (c) 2026 Alexander Ponomarev`), the GPL LICENSE
copies removed, test `sdk_crates_carry_their_license`, check.py `sdk_licenses`/`legal_problem`/`check_legal`;
d353ccc83 SPDX lines in every SDK .rs and okkama_ext.h, test `sdk_sources_state_their_license`; 9bf9b1110 docs
(extensions.md License paragraph, root README, CHANGELOG); 1ff437d58 okkama_ext.h documents the descriptor strings
(comments only, ABI 1 hash unchanged). Owner (2026-12-05): the rights to the relicensed SDK code, including the files
moved out of the core, are his; the copyright line is right. publish = false stays; no crates.io, no tags.
Checks: `--lib sdk_tests` 6/6, `--test header` 3/3, maps current; mutations (on license/sdk-mit-apache, same files):
workspace tests and check.py catch a changed byte, a missing text, GPL as LICENSE-MIT, an extra LICENSE/NOTICE, a
wrong or inherited licence field, license-file, a non-official reference, a missing SPDX line. Full check.py on
1ff437d58 (--toolchain 1.97.0 --toolchain stable, --minimal-versions, --okkama/--blade = Packages 47511766886
macos-aarch64, 0.7.4-nightly 54f9821): every check passed; .crate sha256 equal to license/sdk-mit-apache c3d053465:
- okkama-ext-abi-0.1.0.crate c533945a0625fbe190828c546fcd93926c19a720cbaece9ae8633aafdd38da04
- okkama-ext-macros-0.1.0.crate b1371e19eeb31fb8c5aaf4041851a30177547e755dd6796b9afdad059e141f2b
- okkama-ext-0.1.0.crate 033bca715b17d61834896c485557afe2df77c81c0700fd43a541d7c9f2c2c4ff

## #1341 third-party notices and symbols archives — fix/1341-third-party-notices, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1341 from 42f83bd55 (release/074, #1340 merged); target t-0740-1341. New
tools/third-party/ (notices.py, inventory.json, texts/MPL-2.0.txt, texts/rust-std-COPYRIGHT-library.html, generated
THIRD-PARTY-NOTICES 560 KB: 182 crates, 155 distinct texts); package-licenses.txt lists THIRD-PARTY-NOTICES and
RUST-STD-COPYRIGHT.html; package.sh copies the list into the symbols staging; check-installed-license.sh `symbols`
(and `dist` now checks the symbols archives); guard `notices.py --check` in packages.yml and audit.yml; .gitattributes
keeps the texts byte-exact. Local: guard green on macOS and in rust:1.97.1-slim (arm64 Linux, same output and std
notice); its mutations (licence outside the list, crate without text, missing inventory file, stale file) fail.
package.sh --no-build --installer on the candidate binaries of Packages 47511766886: macOS tar.gz/pkg/symbols and
Linux tar.gz/deb/rpm/symbols green; rpm -i --excludedocs on fedora 41, rocky 8/9, amazonlinux 2/2023 and dpkg -i on
debian 11/12, ubuntu 20.04/24.04 green. CLI test man_publishing_package_archive: symbols check, missing and
substituted THIRD-PARTY-NOTICES fail; mutation (no texts in symbols staging) fails it. Not local: packages.yml and
audit.yml themselves (after the merge). Open questions for the owner are in the file and decisions.md.
Second commit: aws-lc's s2n-bignum and jitterentropy LICENSE from aws/aws-lc fa9bc8d6 (upstream_texts, sha256
guarded; THIRD-PARTY-NOTICES 575 KB); the reference scan of all texts found nothing else missing.

## #1340 packages install the licence texts — fix/1340-installed-license, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1340 from 54f9821b4 (release/074); target t-0740-1340. Audit of Packages run 47511766886
(54f9821b4): tar.gz has LICENSE at its top only, install.sh --prefix installs none; .pkg payload none; .deb
/usr/share/doc/okkama/copyright = LICENSE; .rpm %doc /usr/share/doc/okkama/copyright (gone under --excludedocs and
Fedora's dnf tsflags=nodocs). Now (decisions.md): tools/package-licenses.txt (LICENSE + Unicode License V3 as
LICENSE.unicode) → share/doc/okkama in the tar.gz and the prefix, /usr/local/share/doc/okkama in the .pkg, the .deb's
copyright = the texts concatenated, %license /usr/share/licenses/okkama in the .rpm; tools/check-installed-license.sh
checks all, packages.yml runs it (dist step on all three platforms, deb-root/rpm-root in the 9 install images, rpm -i
--excludedocs). Local: package.sh --no-build --installer on the candidate's unstripped binaries (symbols archives of
the run, no rebuild): macOS aarch64/x86_64 tar.gz+pkg on the host, Linux tar.gz+deb+rpm in ubuntu:22.04 (amd64,
rustc stub for TOOLCHAIN); checker green under bash 3.2 and 5; dnf/rpm -i (--excludedocs) on fedora:41, rocky 8/9,
amazonlinux 2/2023 and dpkg -i on debian 11/12, ubuntu 20.04/24.04 green with okkama --version; mutations (a changed
or missing text, a changed archive copy) fail; the old candidate's packages fail. Not local: `.pkg` install by
`installer` (payload checked only), the real CI build; to confirm with Packages workflow_dispatch after the merge.
Open: third-party notices without a text in the repository (crates, PSL MPL-2.0, WHATWG entities): no ticket yet.

## #1339 async/collect: repeated calls are new Futures — docs/1339-collect-outcome, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1339 from f4ff94105 (release/074); binary okkama-work/t-0740-1339/okkama (copy of the
t-0740-lint release build, compiler unchanged here) with OKKAMA_STDLIB_DIR = the worktree's std. Text only, no
semantics: std/async/collect.ok drops "Repeated calls return the same future" and says each `results()`, `winner()`,
`outcome()` is a new Future over inputs that never restart, settled inputs answering at once in input order (a second
`winner()` / failed `results()` gives `Cancelled`), with the keep-the-Future pattern; Bible 20.7 EN/RU one bullet
(build.py and --check green). Tests in collect.ok: "a repeated winner() races the settled inputs again", "a repeated
results() collects the settled inputs again" (hidden CollectedInput/CollectedOutcome); green on the JIT,
SPARROW_CORE_INTERPRET=1 and OKKAMA_CHECK_REGISTERS=1; fmt --check and inventory_std --check clean. The other "same
future on every call" comments in std (mail/*_reading, imap_exchange, http1_reading) return a stored field and are
true; timeout.ok is #1335's. Open for the owner: whether a second call ending `Cancelled` is intended (ticket item 2).

## #1335 Within/Before: the origin's actual outcome decides — fix/1335-within-value-wins, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1335 from 183536218 (release/074); target t-0740-1335. 83d47c6f0: devtrace `async`
(cherry-pick of 63aa7a063). 5f45bde76: owner's option A in `drivers.rs::consume`: `Collection::timed_out` (the timer won
and the origin was asked to stop); when the origin then ends with a value or a non-cancellation failure and the wrapper
was not cancelled (`external` none), that outcome replaces `TimedOut` (value → winner, failure → the only, primary
failure); an origin ending `Cancelled` keeps `TimedOut` (a cleanup failure attached as before). Plain await untouched
(`wake_waiter`), the hot path too. Tests: sparrow-core `selection_tests` 4 new (value, own failure, stopped, cancelled
wrapper; mutation `!stopped` → false fails the first two; dropping `external.is_none()` survived, but was NOT
equivalent: the secondaries differed, Fable П2, fixed below); std/testing/time.ok 4 new ManualClock tests (value
before/at/past the limit, with and without a frame between; own failure; stopped origin, cleanup once; a cancelled
Within/Before, also during the origin's slow cleanup; Within and Before; defer and destroy counters): JIT and
interpreter PASS, the old runtime fails the value and failure tests. Repro within_settled.ok: lost 0 of 2993 (was
989/1000 timeouts). okkama-grpc tests/cancel-race.ok PASS; without the kept-origin pattern (scratch copy
cancel-race-plain.ok) PASS on JIT and interpreter, FAIL on the old host. A deeper origin (two Okkama frames above its
wait) still ends `Cancelled` by the plain-await rule and gives `TimedOut` (decisions.md). Bible 20.5/20.7 EN/RU,
timeout.ok comments, CHANGELOG Changed, decisions. Micro ABBA vs 183536218 (toolchains tc-1335a/b-s1/s2, results
p1335s1/s2 in okkama-docs, N 4M, A1 B1 B2 A2; seed 1 / seed 2 medians): async-await +0.8/+0.2, spawn +4.4/-2.9, cancel
-1.9/-0.6, cancel-async-cleanup -1.4/+4.0, event-wake +0.8/-1.4, event-many-waiters -0.1/+0.3, baseline-async +4.6/-3.9,
async-within +2.2/-1.3, async-cancellation +2.5/-5.8 (%): signs flip between seeds, no cell moves the same way on both;
noise (the change is off every path these cells run but the timeout decision). investigate/within-race and its worktree
p-0740-within: superseded, remove after the merge.

Fable's review, accepted with changes (2026-12-05); same branch: 334088b93 (П3, П2): `Collection::independent` (the
origin's CANCEL_REQUESTED read when the timer wins: a cancellation somebody else requested stays the origin's
`Cancelled`); `Collection::timed_out` is now the TimedOut record (traced), and `collect_finish` drops it when `external`
is set, so a cancelled wrapper carries no "Secondary cleanup failure: TimedOut" (Fable's ship2: exit 1 → 0); the timeout
part of `consume` moved into `timeout_result()` (one strategy check per consumed input for every collector). Unit tests
6 (selection_tests, 31 pass); mutations: no retain → the cancelled-wrapper unit test and the CLI test fail;
`independent` forced false → fails; dropping `external.is_some()` from `timeout_result` is equivalent for every outcome
now (collect_finish prefers `external` and drops the TimedOut), kept as the explicit rule. The earlier note here that it
was "equivalent" before this commit was wrong: the secondaries differed (Fable П2). CLI test tweed_ownership
`a_timed_out_wrapper_cancelled_at_the_end_of_the_run_is_not_reported` (three engines). 1f9346968 (Б1, П1, П4, П5,
owner's answer that plain await is out of scope): Bible 20.5/20.7 EN/RU, timeout.ok, CHANGELOG, decisions describe the
two-frame boundary (value stays in the inner future; put only the waiting call under Within or keep the inner future), a
caught `Cancelled` deciding the outcome, independent cancellation; "repeated outcome() returns the same future" replaced
(each call races anew; after TimedOut the next gives the origin's Cancelled). std/testing/time.ok now 15 tests, PASS on
JIT, interpreter, GC stress, interpreter + GC stress, OKKAMA_VERIFY_OWNERSHIP=1, OKKAMA_CHECK_REGISTERS=1; the canceller
test's path checked with devtrace (timer consumed, then external=true, outcome value). Repros on the final build:
within_settled lost 0 (15 timeouts in 3000), settled300 lost 0; okkama-grpc cancel-race.ok PASS, cancel-race-plain.ok
(no kept origin) PASS on JIT and interpreter. Micro ABBA after the review (toolchains tc-1335a and tc-1335c at
1f9346968, seeds 1/2, A1 B1 B2 A2, N 4M; results p1335cs*, p1335ds* in okkama-docs): async-all-futures (consume on every
input) +3.0/-0.3 and, repeated, +1.2/-0.8 (minima -2.2/-2.6); async-within +0.5/+4.5; cancel +2.3/+1.8; the control
async-await, which runs no collection, +2.7/+2.3 and +2.2/+1.1: the B binaries sit about 2% higher across the board
(layout), and all-futures is not above that; for All the path does the same single strategy check as the base. Open (not
in scope, reported): an origin that ends `Cancelled` because a future it awaited was cancelled by somebody else (no
request on the origin) still gives TimedOut; std/async/collect.ok says "Repeated calls return the same future"
(unverified, like timeout.ok's).

Audit of std under the new contract (Fable П7; 26 files name Within/Before/TimedOut, plus the non-rethrowing `Cancelled`
handlers): no std code changed. (1) Origins that are one waiting call or a future (no Okkama frame over the wait):
smtp_session 698 (connection future), 853 (write), io/decorators 391/396 (bytes), http2_server 295 (preface), 400
(event), 440 (ticket.delivered), 1178/1315/1328 (reads), http1_continue 142, sqlite 805/818, pool 392, os/port
373/419/570/687, websocket_session 276/323 (control delivered): only the window where the wait had finished changes, and
there the result that used to be dropped is now returned; their TimedOut handlers are unchanged. (2) Origins of Okkama
code: smtp_session 719 (TLS handshake), 871 (SmtpReplyReading.read), websocket_server 111 / websocket_client 228
(opening), websocket_session 404 (closing handshake), http/server 1280 (waiting), 1446 (drained), client 1376
(HttpDeadline's origin), http2_server 861 (the handler): a late completion is now returned instead of TimedOut; a
handler that catches Cancelled now answers with its own response instead of 503 (the contract); deeper origins keep
TimedOut as before. (3) Tests with real clocks: parallel/map 300 (never-ending origin), client 2727/2764 (10 s),
http2_session 1694 (20 ms, head never comes: PASS locally), channel tests (PASS). (4) TimedOut mapping only:
http/internal/failure_response, web/internal/request_log, web/around, net/failure, archive/tar, http/routing,
http1_session, server.ok 913/1380: unaffected. (5) Cancelled handlers that do not rethrow (net/tcp dispose, net/stream
guard collection, web/app signals, smtp_session 359 rethrows): not origins under a deadline. Run locally: async/timeout,
async/channel, async/collect, testing/time (all configurations), the http2 test above; the rest of std in the Wave.

Fable's delta (2026-12-05), same branch: 7d04a8ec1, 13285d469. Д1: two pending outcome() calls of one wrapper (like two
wrappers over one origin) are each other's "somebody else": TimedOut, then Cancelled (0.7.3: TimedOut twice);
timeout.ok, Bible 20.7 EN/RU, CHANGELOG, decisions say so, name the case that cannot be told apart (an origin cancelled
through a future it awaited gives TimedOut) and recommend keeping the Future outcome() returned to share one outcome;
test "two pending outcome() calls and one shared outcome". Unit: a cancelled wrapper whose origin ends Cancelled with a
cleanup failure keeps it as a secondary. Perf, macOS instructions retired (release cfg: --cfg okkama_release, frame
pointers, fat LTO; targets t-0740-1335-relA/relB, 4M rounds + 400k warm-up, whole process): async-await A 3.4077G, B
3.4066-3.4076G, equal, so its +1..2.7% in the Docker ABBA is layout (cycles vary run to run by ±3% here too).
async-all-futures was +1.1..1.4% instructions (33.44G → 33.81..33.90G): a base build padded by the same 24 bytes gave
33.79G, so the cost was the payload growing from 256 to 272 bytes (the TimedOut record as Option<Word>), not the code;
bisect: 83d47c6f0 (devtrace) +2.2% from an extra collection() lookup per input, 5f45bde76 +3.9%. With timed_out back to
a bool (TimedOut found as failures[0]) the payload is 256 bytes and all-futures is 33.43G → 33.50G (+0.2%);
timeout_result out of line (inlined: +0.2% more). Lesson: Collection payload size is hot for every collector; keep it ≤
256 bytes.

## Within/Before lose a value made after time won (#1283 finding) — investigate/within-race, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-within from c1675985a (release/074); target t-0740-within. Classification: not a runtime
defect under Bible 20.5/20.7 as implemented; a contract gap for the owner. Mechanism: time wins when the wrapper
consumes the timer's notification while the origin is not settled (#1302 R1); the origin is cancelled, but its last
`await` had already finished (its frame woken, AWAITING cleared by `wake_waiter`), so `deliver_cancel` leaves the
request for the next `await` (20.5), the origin runs to its value, and `consume` passes over it (finishing) and
throws `TimedOut`. Whether the origin settles before the wrapper looks depends on await-chain depth and wake order:
ManualClock, one `advance(2 ms)`, origin waiting 2 ms: a bare `clock.wait` beats a 1 ms limit; a one-frame wrapper
loses to it (value made, TimedOut) but beats a 2 ms limit; a two-frame wrapper loses even to 2 ms (the inner value
made, the outer await Cancelled). SystemClock (repro within_settled.ok, 3000 rounds, limits 1/2/3 ms): all 1000
TimedOut rounds are the 1 ms ones; 989–990 of them "await finished, same timer batch, value discarded", 10–11
"driver parked, cancelled" (nothing made); 0 cases of an origin settled before the decision losing (R1 holds), 0 of
an unpublished sleep driver; tokio wakes timers ~1.5 ms late (median), so the 1 ms and 2 ms timers fall due together.
Same counts and ManualClock outcomes on public v0.7.3 (aarch64 tarball). The origin's own future keeps the value:
`await origin` after `TimedOut` returns it (as #1306 says for race losers). Devtrace category `async` (permanent):
"timers due" (wait_external batch, lateness), "timeout timer consumed" (`drivers.rs::origin_progress`: settled /
driver parked / driver woken / await finished, depth, function), "timeout origin after the decision" (value /
cancelled / failure), "cancel waits for the next await" (`deliver_cancel`). Repros and tally script in the session
scratchpad (within-race/); not committed as tests, the intended behaviour is the owner's call.

## #1336–#1338 lint fixes — fix/1336-1338-lint, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-lint from 183536218; target t-0740-lint; logs okkama-work/ext-lintcheck (before: std-*,
ex-*; after: after-*; joint-*: the removal probe; lint-tree.sh, unused_import_joint.py). Commits: 4078c91d6 and
27db217ce #1336 (Registry::relied per module, Checker::rely at builtin signatures, `ordering`, operators,
negation, `for`, `<-`; lint keeps a relied name only where its import loads the module, `loaded_without`),
c1dcd0b26 #1337 (first version: lint ran commands::check after the inspection and merged its findings; std 43.7 s),
replaced by the single-analysis commit after f82c7426b (`lowering::inspect_checked` runs lower_analyzed and check's
Regex scan on the inspection's own analysis when it has no error; `commands::lint_inspect` = inspect's two passes
with it; CLI lint uses it, LSP keeps inspect; std 24.5 s at 183536218 → 27.1 s, twice measured, check alone 22.1 s;
output on std and examples identical as sets to the double run, rejected 69/69, Regex 61 lines = check's;
mutations: lint_inspect without the stages, an empty Regex scan, both fail the #1337 test), f82c7426b #1338
(help, Book §28.3 EN/RU, VS Code README, okkama-rs/README.md). Tests (cli.rs): lint_counts_an_import_a_builtin_
needs_as_used, lint_reports_what_check_reports_after_the_analysis, help_pages_are_complete_and_check_refuses_format
(doc-note); mutations (no relied check, no loads_it restriction, empty check merge) fail them. Narrow runs green:
okkama-compiler --lib lint, ide::, check::; okkama-cli --test cli lint, man_, check_rejects_fake_in_production,
missing_docs_user_warning, help_pages; --test agents lint. Release build of the branch over std (506 files, one at
a time) and examples (276, without *-rejected), before → after:

| | std | examples |
|---|---|---|
| unused-import | 105 → 104 (ini.ok `Comparing` kept, it loads `compare`) | 3 → 1 (08-collections, 08-words) |
| warning without rule (check) | 8 → 9 (+ regex/pattern.ok:571 Regex, as check) | 0 → 1 (06-patterns.ok:29 Regex, as check) |
| other rules (missing-docs, accessor, unused-let, doc-note, unreachable, snake-case, errors) | unchanged | unchanged |
| exit 0 / 1 | 177 / 329 → 177 / 329 | 77 / 199 → 78 / 198 |

Removing every import lint reports as unused, per file at once: before 3 of 59 files stopped compiling (08-collections,
08-words, ini.ok), after 0 of 57. Rejected Bible examples: lint gives check's diagnostic on all 69 compile-time ones
(before 68: 17-grow missed), no duplicate lines. Regex literals (81 patterns): lint's 61 lines equal check's.
Not run here: clippy, the whole suites (Wave).

## #1334 @byte copy costs per platform in docs/extensions.md — fix/1334-linux-copy-figures, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1334 from c1675985a (release/074); targets t-0740-1334 (okkama release, devtrace on),
t-0740-1334-copy; logs and tables okkama-work/ext-1334 (local-1..3, local-23.txt, ci-*.log, ci2-*.log). 7d023f47f
tools/sdk/copy-cost: an extension with `take` (argument copied in prepare) and `give` (result copied in complete),
run.py runs one program per size with OKKAMA_DEV=runtime and reads the host's "slow extension callback" events (only
callbacks over 1 ms are reported; "<1" otherwise), plus the program's wall time per await. 1de9e0a57: the docs
section is a table per platform (local M2 Max; GitHub macos-15, Apple M1 virtual; GitHub ubuntu-24.04, glibc 2.39,
Intel Xeon 6975P-C and AMD EPYC 7763 in two runs), CHANGELOG Documentation (#1334) and the #1300 entry no longer
quotes the old figures. Runs 47498472856 (EPYC; micro + Linux probe) and 47499272596 (Xeon; micro, Linux and
macOS probes) on the temporary perf/1334-x86 (perf-x86.yml cancelled both times; branch and worktree deleted).
Linux argument ≥32 MiB on every call 0.42 (Xeon) / 1.05 (EPYC) ms/MiB; the bare to_vec of the #1300 bench on the
same runners 0.37 / 0.53 (the EPYC gap of 2x through the host is not explained). Result side cheaper than the
#1300 bench/heap_bytes_1326_measure suggest (63 ms at 64 MiB there, 10–18 ms through the host): the CLI's heap
allocates with mimalloc, the tests with glibc. On Linux parallel copies are 3–5.5x faster than one thread at
64 MiB fresh (macOS ≤1.5x, why #1300 did not take them): a note for #1321, nothing changed.

## #1238 the licence inside each SDK .crate — fix/1238-crate-license, merged into release/074 (2026-12-05)

Worktree okkama-work/p-0740-1238l from 9b0bcf240 (release/074 with #1333); target target-p-0740-1238l; check output
okkama-work/check-1238l. f0bf83ea2: okkama-rs/crates/{okkama-ext,okkama-ext-abi,okkama-ext-macros}/LICENSE are byte
copies of the root LICENSE (GPL v3, sha256 3972dc97…6986); okkama-ext-abi's `include` lists "LICENSE";
`license.workspace = true` (GPL-3.0-only) unchanged; package-files.txt lists LICENSE for the three (cargo order:
after Cargo.toml.orig). Test okkama-runtime-abi `sdk_tests::sdk_crates_carry_the_project_license`: each crate's
LICENSE (and any root NOTICE*, COPYRIGHT*, AUTHORS*; none today) equal to the root's, listed in an `include`, no
`license-file`; mutations (one byte appended to okkama-ext-macros/LICENSE, LICENSE dropped from the ABI's include,
a root NOTICE.txt) fail it. tools/sdk/check.py `check_legal` reads LICENSE and notices out of each packaged .crate
and compares them with `git show <commit>:<file>`; a crate with one byte more or without LICENSE stops the run
(checked on synthetic .crate files). 0cc34779b: READMEs and docs/extensions.md say the packages hold LICENSE. git
archive of the commit carries the three copies identical to the root. Notices: none apply (no NOTICE/COPYRIGHT in
the repo; vendored num-bigint/cranelift-frontend, CLDR and tzdb are not in the SDK packages, which take num-bigint
from crates.io). Full check.py on 0cc34779b (--toolchain 1.97.0 --toolchain stable, --okkama/--blade released
0.7.3, --minimal-versions; Rust 1.97.0 and 1.97.1, macOS arm64): "# done: every check passed" (log
okkama-work/check-1238l/check.log), "legal: LICENSE in every package"; the six unpacked crates' LICENSE cmp-equal
to the root. .crate sha256:
- okkama-ext-abi-0.1.0.crate 514da5d29c86586aa61706bfe736e4fcc135dc39fb5e3d5f6d82501f8a8e3554
- okkama-ext-macros-0.1.0.crate 50951a7998385bfa24c90fdb6b473339191c8af81a6381095d5aa902a7404699
- okkama-ext-0.1.0.crate be7ae499fa33d0f86a050ad5617bd84e6b1868ef93a1817e1c9d1b85d4a39211

## #1333 in the required CI on the real JIT — fix/1333-ci-debug, merged into release/074 as 04995d398 (2026-12-05)

Worktree okkama-work/p-0740-1333ci from 9b0bcf240; target t-0740-1333ci. New lib test module
`loan_check_jit_tests` (cfg(test, debug_assertions, feature "jit")): `loan_check_on_the_jit_through_nested_entries`
runs tests/scope_reentry.spa's test, a region whose destroys concatenate text and tests/mnemonics/async.spa on the
JIT (`use_engine(Jit)`), asserting no interpreter and published machine code (9, 2 and 11 functions) and printing
it. ci.yml `Tests (debug)` gains the step "Loan check (#1333, debug, JIT)": the unit test and this one by exact name
(`--nocapture`; the unit test's expected panic messages show up in the log), a check for "2 passed" and the JIT
line, then `--test future_inputs --test scope_reentry --test all_futures`. Mutations (ext-1333ci): no loan at
drivers.rs 693, 874, hot `invoke`, hot `resume` → the test fails with the #1333 message.

## #1333 debug loan check (#1330 step 3) — fix/1333-loan-check, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1333 from 3d59397eb (release/074 with #1332); targets t-0740-1333, t-0740-1333-miri-nodef.
`runtime::derive` (helpers: `runtime()`, tasks/failures `parts`, ops.rs, `rt_intrinsic`) takes the loan out of
`ctx` under `debug_assertions` and `Held` puts it back on the helper's exit; `runtime::peek` (interpreter `parts`,
`jit::invoke`'s spread adapter) only checks. A missing loan panics "internal error (#1333 loan check)". Unit test
`loan_check_takes_the_loan_and_wants_a_new_one_for_nested_code`. Native debug: tasks:: 12, jit:: 70, interp:: 38,
async_destroy 7, drivers 30, session 7, host::ext 77, embedding 18, layout_ 7, --test closure_bridge 10,
future_inputs 10, scope_reentry 1, all_futures 2, all green. Mutations (logs ext-1333/mut): no loan at tasks.rs 518 →
future_inputs fails with the message on the JIT and with SPARROW_CORE_INTERPRET=1; drivers.rs 693 → scope_reentry,
both engines; hot `invoke` → jit::; hot `resume` → future_inputs (JIT); the interpreter's `resume_cold` branch →
future_inputs (interpreter). Release: all 14 434 functions of the release sparrow binary equal to 3d59397eb's but
one, whose only difference is the address of a string that moved 5 bytes (the build directory's name, 1332b →
1333, five times in __cstring); __text identical. Quick Miri (nodef, SB and TB): calls_of_every_kind,
a_region_runs_destroys_through_the_seam, scope_reentry green. 1332a/b worktrees, targets, toolchains and volumes
removed.

## #1332 the JIT's seam under the loan, `resume` included — fix/1332b-jit-resume, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1332b from 9343f49e9 (release/074 with fix/1332a-jit-invoke); target t-0740-1332b. Code
eaf58c5fe = Fable's `fable-1332-resume-on-1332a.diff` (with `compiler_fence`): `Runtime::lend_open` in `resume` and
both branches of `resume_cold` (both engines), `run_body` reads `ctx.runtime` before the step (`body_step`) and puts
it back after `running.pop`; `ctx_root` null under debug assertions on both engines. Linux run_body: the loan's store
before `blr`, the restore right after a `running.pop` store on the common exit. rt_exec frame 416 bytes. Native debug
with the null root: tasks:: 12, jit:: 70, interp:: 38, async_destroy 7, drivers 30, session 7, host::ext 77,
embedding 18, layout_ 7, --test closure_bridge 10, future_inputs 10, scope_reentry 1, all_futures 2; removing the
restore crashes jit:: (null pointer dereference, tasks.rs). A/B vs 9343f49e9: ladder 01–11 (JIT) instructions
−0.03…+0.19%, wall −0.8…+1.0%; full lang micro (71 cells, seeds 1/2, n 10^5; ext-1332/micro-1332b): over 3% on both
seeds compare, rat, string-rest, and under it async-await +2.8/+4.3, spawn +2.2/+4.5; ABBA within each seed
(abba-1332b): async-await +1.2/+0.5, spawn −0.2/+0.1, event-many-waiters −0.1/+0.9, compare +2.9/+1.1, rat
+3.1/−2.4, string-rest −0.3/−0.2, baseline-async −0.7/−0.1, cancel −3.1/+5.0 (minimum −1.3/+2.4): noise. x86-64
(GitHub ubuntu-24.04, Xeon 6975P-C, run 47489618035, branch perf/1332b-x86, 20 runs a side, A B B A): async-await
−0.3%, spawn −0.3%, event-many-waiters +1.0%, cancel +1.7%, baseline-async −1.5% (lower-half means). fix/1332-jit-seam,
its worktree, the old toolchains and Fable's (tc-1332-fable-*, volumes) removed; tc-1332a-*/tc-1332b-* kept until the
merge.

## #1332 part: the JIT's `invoke` under the loan — fix/1332a-jit-invoke, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1332a from 22f77d00b; target t-0740-1332a. Code e9b4da3ac: `lend_to_ctx` around
`jit::invoke` in the hot `Runtime::invoke` and the JIT branch of `invoke_cold`, provenance exposed in the loan;
`resume`/`resume_cold` (JIT) without a loan, their comment names the open part of #1332; `ctx_root` stays null only
with the interpreter (a null root on the JIT would need the `resume` loan). The full loan (with `resume`) is on
fix/1332-jit-seam 2f7a16dc7, where it cost 2–3 ns per async resumption on the Linux release build (not layout);
Fable looks for the mechanism and a cheaper form there. rt_exec frame 416 bytes on both toolchains; layout_ 7,
jit:: 70, --test closure_bridge 10, future_inputs 10. A/B vs 22f77d00b: ladder 01–11 (JIT) instructions
−0.10…+0.47%, wall −1.9…+2.2%; full lang micro (71 cells, seeds 1/2, n 10^5, A1 B1 B2 A2; ext-1332/micro-1332a):
the cells over 3% on both seeds (cancel-async-cleanup, map-plus, rat-div) and the large single-seed ones (async-await,
map-literal, map-keys, map-int-literal, ext-state, closure-create, constructor) were re-run as ABBA within each seed
(abba-1332a, abba2-1332a) and flip sign or fall within ±3% there: no reproducible regression. Toolchains
tc-1332-*/tc-1332a-* and their volumes kept for Fable's work on `resume`.

## #1331 interpreter entries lend the runtime (#1330 step 1) — fix/1331-reentry-interp, pushed, on review (2026-12-05)

Worktree okkama-work/p-0740-1331 from f652722bc (release/074 with #1329); targets t-0740-1331, t-0740-1331-nodef,
t-0740-1331-miri-nodef. Code 33dde69aa from Fable's probe (variant B): `interp::Owned`, `Runtime::lend_to_ctx` in the
interpreter branches of `invoke_cold`/`resume_cold`, the no-JIT `invoke`/`resume` and four direct helper calls
(tasks.rs finish inputs and scope cleanup, drivers.rs group wait), `step`/`allocate`/`created`/`unwind` without a
reference over a helper, `Runtime::ctx_root` (null with the interpreter under debug assertions). Miri, nine program-
running interpreter tests, `--no-default-features`: on f652722bc (same tests) all 9 UB under SB and TB; now 9 pass
under both, serially 158 s (SB) and 304 s (TB) wall on an M2 Max (logs okkama-work/ext-1331: base-sb, base-tb,
fix-sb, fix-tb, ci-sb, ci-tb). Under Miri `engines` runs no GC stress and frames_root runs one explicitly (after
Fable's review: before it no test ran GC stress under Miri), deep_recursion uses 64-register frames on 2 MiB, the
async test two budgets; without the JIT engines_with no longer runs the unstressed interpreter twice. New miri.yml
job sparrow-interp; on a8fbb5f68 it ran green on Linux in 14 min 37 s (SB 5:17, TB 8:45; run 47471023749). After
Fable's review: a matrix (SB and TB in parallel), the nine names in `env`, matched exactly and counted; a second
step runs `--test future_inputs --test all_futures --test scope_reentry` (new: a FutureScope whose body awaits a
scope, `tests/scope_reentry.spa`, lowered from an .ok program in its header), which reach the direct loans; removing
the loan at tasks.rs 518 or drivers.rs 693 or 874 is UB there under both models (logs ext-1331/mut). Locally (M2 Max)
the steps take 220 + 268 s (SB) and 331 + 327 s (TB). Native: interp:: 38, tasks 13, drivers 30,
layout_ 7, session on the interpreter, okkama-cli playground_run 5. A/B vs f652722bc (A1 B1 B2 A2): ladder JIT
instructions −0.24…+0.03%, wall −0.8…+1.3%; ladder on the interpreter instructions −0.19…+0.22%, wall −7.4…+0.3%
(01-arith −7.4% undoes #1329's +7.1%: the address `run` lands at); micro, JIT, seeds 1/2, n 10^5: async-await
+1.1/+0.7, baseline-async 0.0/+0.9, spawn −2.3/+1.2, channel +0.8/−1.3, cancel +2.1/−0.1, cancel-async-cleanup
+6.0/+0.1, ext-async −0.1/−2.0, event-wake −2.3/−1.6% (ranges overlap; mostly INCONCLUSIVE). Open:
cancel-async-cleanup on seed 1 is +6.0% by median and +4.7% by minimum, both runs VALID (seed 2 +0.1%); one A and one
B per seed, not ABBA within a seed. Three instructions per entry cannot give that, so probably layout, not proven:
to close in #1332's A/B (this cell, both seeds, ABBA twice). Builds, volumes and
the base worktree removed.

## #1329 interpreter register chunks as heap blocks — fix/1329-interp-stack, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1329 from release/074 a10af7174; targets t-0740-1329, t-0740-1329-miri(-nodef).
`Stack::chunks: Vec<heap::Block>` (6d187da9d). Test `the_register_stack_keeps_outer_frames_writable_1329`: UB on
a10af7174 under SB (read through a popped tag, interp.rs:171 created / 157 invalidated) and TB (write through a
Frozen tag), passes after; miri.yml `sparrow-heap` runs `heap:: the_register_stack` under both models. Interpreter
tests that run programs (11, `--no-default-features`, interpreter only) still stop under Miri before and after, all
in the runtime's re-entry aliasing, not the chunks: SB `interp::parts` (interp.rs:239, `&mut *(*ctx).runtime`;
an_entry_past_… at 386), TB heap.rs:988 (`add_page` through a runtime protected by `Runtime::invoke`, runtime.rs:1409)
and interp.rs:160/254 (`*mut Interp` frozen by the reborrow at 240). Reported as a ticket candidate; logs
okkama-work/ext-1329 (base-sb, fix-sb, fix-tb). A/B vs a10af7174 on the interpreter (`SPARROW_CORE_INTERPRET=1`,
the JIT path is untouched): ladder 01–11 instructions −0.20…+0.01%, wall −0.7…+7.1% (01-arith +7.1, IPC 4.98 →
4.58 with the same instructions). `interp::run` is the same code (relocations aside); `interp::enter` changed
(`Stack::push` is inlined there: 266 → 293 instructions, −0.16…−0.20% instructions on the call-heavy steps).
01-arith executes no changed function; its +7.1% is the address `run` lands at: with `run` at the same address in
both binaries (every function aligned to 128 bytes) the difference is −0.4% (Fable's control builds). Micro (Docker, seeds 1/2, n 10^5, INCONCLUSIVE): recursion −0.9/−0.3, baseline
−2.4/+0.8, constructor +1.5/+0.7, method-call +3.0/+1.2, role-call +4.4/+2.0, closure-call +1.1/+7.2% (ranges
overlap). Builds, volumes and the base worktree removed.

## #1328 heap blocks raw, Miri SB/TB — fix/1328-large-blocks, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1328, rebased on release/074 26001a65b; targets t-0740-1328, t-0740-1328-miri. `Block`
(raw `alloc`/`alloc_zeroed`, `Layout::array::<u64>`, exposed address, `Drop` frees) holds large objects (d60d61ff2)
and pages (53520e35f, not named in the ticket but the same defect and the first UB of nearly every test).
Miri per test (57 heap tests, -Zmiri-permissive-provenance): before 46 UB (SB) / 44 UB (TB); after 0 UB in both,
the rest pass or time out at 300 s (size, not UB; now `cfg_attr(miri, ignore)`, 14, plus the JIT-building
`a_sized_builder…`). Logs okkama-work/ext-1328 (base-sb, base-tb, fix-sb, fix-tb, final-*). New test
`heap_blocks_1328_are_addressed_only_by_words` (UB on 26001a65b). miri.yml job `sparrow-heap`: heap:: under SB
and under TB (41 tests each), paths sparrow-core/src/**. After Fable's review (accept with changes): the test also
takes a shrunk builder buffer (`Block::from_raw` with the wrong size now fails under Miri: incorrect layout on
deallocation) and frees pages while the heap lives on (#435's release of empty pages, Fable's phase). A/B vs 26001a65b (A1 B1 B2 A2): ladder
01–11 instructions −0.7…+0.4%; micro first had ext-bytes +6.6/+2.3 then +4.7/+8.5% — `allocate_large_bytes` out of
line (65ce8c922), after it +1.3/−4.4 and −0.5/+0.8%; ext-async, async-await, array-literal within noise — at n 10^5 nearly
every micro cell is INCONCLUSIVE by the harness's own policy (batches under 10 ms or spread over 10%), so "within
noise" means not distinguishable by this measurement. Ladder RSS is 65–115 KB higher on all 11 programs in both
pairs (+0.3…+1.1%), footprint within A1/A2 noise; no source in the change (same allocator requests), probably the
text layout (the sparrow binary is 17 KB larger); to watch in the release report. Host load 7–14 during the runs.

## #1326 large `@byte` written once + #1300 boundary in docs — fix/1326-byte-alloc, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1326 from release/074 67408a8ce; target t-0740-1326 (Miri t-0740-1326-miri). Heap:
`allocate_bytes` builds a large array in `Box::new_uninit_slice` (header, zeroed last word, copy) and hands it to
`adopt_large` (shared with `allocate`) only once whole; `allocate_zeroed_bytes` serves `bytes_reserve` (calloc for a
large cell, `write_bytes` for a reused small one), whose preflight is now one allocation. Tests: heap
`heap_bytes_1326_*` (every padding, dirty reuse, collector with stress on/off) and ext_values
`ext_values_large_bytes_*` (bytes_new and a half-written reserve under stress; RANGE, budget STOPPED and a failure
after the arrays leave nothing partial). Mutations (no copy, copy one byte short, small reserve not zeroed, padding
not zeroed) fail them. Measurement `heap_bytes_1326_measure` (ignored, release): bytes_new 64 MiB 1.80–1.88 →
1.30–1.31 ms, reserve 2.41–2.45 → 0.54 ms. docs/extensions.md "Async and threads" states the copy cost and the
alternatives (#1300 stays In Progress until it is merged). Prototype design/1300-byte-copies kept, not merged.
After Fable's review (accept with changes): T1 (one reserve fits a budget of 1.5 arrays, the second stops; the
mutation back to preflight(len, 2) fails it), T2 (each budget stop in its own run), docs D1/D2, notes C1–C5, and
`allocate_bytes` finds the size class once (cc9b57bb2). A/B base release/074 67408a8ce vs cc9b57bb2, A1 B1 B2 A2:
ladder 01–11 (macOS, 5 runs) wall −1.0…+2.2%, instructions −0.23…+0.24%; micro (Docker, n 10^5, 5 runs, seeds 1/2,
all INCONCLUSIVE at this n) ext-bytes −0.4/−1.1%, ext-async +2.8/+0.3%, async-await −6.4/−5.8% (ranges overlap),
array-literal −3.3/+7.5%. The first round (f009ac552) had ext-bytes +1.9/+2.4%: the extra class_of, removed.
Results in okkama-work/ext-1300 (ladder-1326, micro-1326, micro-1326-r2); toolchains, volumes and the base worktree
removed.

## #1290/#1289 SDK parts in 0.7.4 — feature/1290-1289-sdk-074, local, not pushed (2026-12-05)

Worktree okkama-work/p-0740-1290 from release/074 09bfbfb6c; target t-0740-1290. Cherry-picked 639067260 (Taken<T>,
#1290), b1e17ffed and d5c1398a9 (watcher: on_cancel, fd, wait, #1289) over #1238's narrowed surface (macro output via
`__private::abi`, cancel_watch.rs takes C names from okkama-ext-abi); no ABI or host change (#1289's host part and
#1300 are #1321, the owner's). check.py's conformance extension gains Taken (delivered, given back after a Within
cancel) and the watcher (on_cancel, wait); package-files.txt lists watch.rs and cancel_watch.rs. #1325:
okkama-ext-macros' lower bounds quote 1.0.35 / proc-macro2 1.0.91 (direct-minimal-versions failed); check.py
--minimal-versions (nightly, not in Wave). `cargo +nightly doc` with `--cfg docsrs -D warnings` clean for the three;
okkama_ext's docs show no okk_* names. External packages (grpc, image, kafka, memcached, mongodb, rabbitmq, redb;
not mysql/redis) built against the candidate from a local registry (their crates.io locks, 371 crates) on Rust
1.97.1: all build, `ext declare` matches each package's src/native.ok; `--locked` fails for 5 of 7 only because their
Cargo.lock has okkama-ext without source/checksum (regenerate after publication). Work in okkama-work/ext-sdk-074
(pkgs-work, final-1290.log). check.py green at 084ebb2e9 on 1.97.0 and stable with the released 0.7.3.

## #1289 SDK: one cancellation watcher per extension — done locally, not pushed (2026-12-04)

Same worktree/branch as #1290 (p-1290, fix/1290-1289-sdk). okkama-ext/src/watch.rs: `Cancel` gets a lazy
`OnceLock<Arc<Entry>>`; its Drop (end of the shim's `run`) closes the entry, so the watcher never reads a flag after
execute returns, even with a leaked guard. One thread "okkama-ext-cancel" per extension, condvar-parked while
nothing is registered, `CANCEL_TICK` 2 ms; flag read only under the entry lock while `raw` is set. API:
`on_cancel` → `CancelGuard`, `fd()` → `CancelFd` (std::io::pipe, unix), `wait()` → `CancelWait` (Waker-based, no
tokio dependency, so `sdk_dependencies_stay_outside_the_workspace` holds); hidden `__private::watcher_{threads,
ticks,registered}`. Tests okkama-ext/tests/cancel_watch.rs (callback once/never after guard/inline when already
requested; 64 concurrent calls → 1 thread, idle → no ticks; leaked guard deregistered before execute returns, flag
reads stop; fd readable via poll(2); future woken; ignored `measure_*`). Mutation (Cancel's Drop not closing) fails
them. Measured (release): latency median 1.2 ms, max 2.4 ms; register+deregister 0.17–0.23 µs; unused Cancel 4 ns.
v0.7.2 external: Within(100 ms) over a never-returning read (callback shutdown or poll on fd) 102–105 ms, 32
concurrent ~103 ms, one watcher thread. Owner options A/B for a host push recorded in decisions.

## #1290 SDK: `Taken<T>` gives back what the host discards — done locally, not pushed (2026-12-04)

Worktree okkama-work/p-1290, branch fix/1290-1289-sdk from fix/1257-blocking-cancel d79ec7cc4; targets
okkama-work/t-1290. Per Fable's contract (scratchpad w1290): `okkama_ext::Taken<T>` (value + `FnOnce(T) + Send`
give-back, run by its Drop when undelivered); `__private::{WriteRef, Deliver, Delivery}`, `complete_taken` keeps the
value in the job until the host's write succeeds, `deliver_now` for sync shims, `Call::state_kept` hands back a
refused state; `#[state]` implements `Deliver`. The macro takes `Taken<T>` / `Result<Taken<T>, Failure>` as a whole
result only (signature of `T`); other shims are byte-identical (11-function expansion diff against d79ec7cc4).
Tests: okkama-ext `tests::taken` (6, fake host with `text_status`), macros `taken_tests`; mutations (give-back never
called; refused write drops the value) fail them. External cdylib on released v0.7.2 (sha256 ok), 400 pulls ×
10 runs: control loses 19–31 per run, Taken 0 before publication (251 give-backs). Residual loss *after*
publication (Within / task cancel) is a runtime finding: #1302 (Hotfixes TBD). Probe in scratchpad w1290/probe.

## 0.7.3 released; 0.7.4 started (release/074, 2026-12-05)

v0.7.3 = 51678609f, the merge of PR #1258 (tree identical to the candidate 99781aac4), annotated tag pushed 2026-12-04.
On 99781aac4: CI, Audit, Miri (PR and dispatch), Wave and Packages with the gate were green, smoke passed on macOS arm64
and Linux x86_64, and the Bible `build.py --check` passed with the packaged binary (256 examples). Tagged Packages:
macos-aarch64 and the main CI's macOS tests were cancelled because GitHub had no Apple silicon runner ("not acquired by
Runner"); a rerun of the failed jobs on the same SHA was green, and Publish followed. The GitHub Release is Latest with
20 assets; all 10 sha256 match on an anonymous download, and the published archives pass the smoke. Micro: the owner
chose option 1 (decisions.md). release/074 starts from v0.7.3: #1238 SDK from the prototype d208221d1
(feature/1238-sdk-074), Fable's architecture review (accept with changes), then #1256, #1257, #1290/#1289; MySQL #4
native Linux x86_64 in okkama-mysql; #1321 ABI evolution awaits the owner. Nothing is published to crates.io.

## #1301 SDK state bytes + #1324 host accounting — fix/1301-state-pressure, local, not merged (2026-12-05)

Worktree okkama-work/p-0740-1301, rebased on release/074 7d14bcc9a (with #1290/#1289/#1325); target t-0740-1301;
check folder okkama-work/ext-sdk-074-1301 (released 0.7.3 archive, sha256 checked; logs, demo/). Backups of the
history before the rebase and the split: backup/1301-pre-rebase, backup/1301-rebased (local).
- #1324 (host, filed from #1301's test): a live state's `bytes` dropped out of `held_bytes()` and the threshold at
  the first collection. Fixed under the 0.7.3 contract (decisions.md); tests in host/ext_states_tests.rs (4) and
  heap `declared_native_memory_is_held_until_freed`. 100 dead 8 MiB states beside a live 64 MiB one: 13 collections
  (101 with the old threshold).
- Mutations: Fable's review found five surviving mutants (fresh bytes counted twice in `held_bytes`, `epoch = 0`,
  the fresh branch only at epoch 0, `set_stress(false)` without `native`, no `free_native` on the `reserve(0)`
  refusal); the review fixes add checks, and all five (plus `set_stress` counting fresh bytes) now fail the tests.
  The earlier mutants (threshold without `native`, no release in `Runtime::collect`, `held_bytes` without `native`,
  no stress guard) were killed before the review; those tests only gained assertions since.
- #1301 (SDK): `#[state(bytes = method)]` / `#[state(shared, bytes = method)]`, cut to u32::MAX (every ABI 1 host's
  limit; coordinator: keep); a panicking method gives a `Taken` state back (Fable). The conformance fixture has a
  `Buffer` state with it. check.py with released 0.7.3 and with the tree's okkama.
- Fable's review: accept with changes, all four blocking ones and the minor ones done.
- Merged into release/074 as 67408a8ce (without the process-scope commit d1df455c8, the owner's call). Its CI failed
  on the hot-layout pin (two `Heap` fields, +16 bytes): fix/1324-hot-layout (worktree okkama-work/p-0740-1324l,
  target t-0740-1324l) moves the total into the host and folds settled bytes into `external_live`; the pin is back
  at 5920/6216 unchanged. Side effect gone: the empty-page reserve is sized before settling, without `native`.
  Mutants killed there: fields back in `Heap` (layout guard), `epoch = 0`, fresh branch at epoch 0, no free on the
  `reserve(0)` refusal, no settle in `Runtime::collect`, dead states not subtracted in `released`, no threshold
  reset on a settled free, threshold reset ignoring stress. Fable accepted 9a3ecba6c (CI 47431958926 green); his
  four surviving mutants (`settle_native` assigning, a settled free subtracting twice with saturation,
  `reset_threshold` without `live`, settling before `released()` in `Runtime::collect`) fail since fix/1324-tests.
- d1df455c8 (process scope, the owner's call) does not carry over mechanically: its `watch.grow(…, self.native)`
  calls are in the heap, which has no such field and cannot reach the host; `memory_used()` cannot read
  `runtime.host` in `state_new`'s preflight, which runs inside a callback while `with_host` has taken it; its probe
  hunk conflicts with the rewritten test; a new `Runtime` field moves `PINNED_SIZE`. Options (Fable): add the host's
  total in `Call::preflight`/`reserve` (the host is at hand) and read `runtime.host` at polls; for the heap's probe,
  move `Watch::limit` by the declared bytes in the Process scope or drop the probe and keep polls and preflight; or
  re-measure micro A/B and move the pin.
- Growth after creation needs ABI 2 (#1321).

## #1238 Rust extension SDK for 0.7.4 — feature/1238-sdk-074, merged into release/074 (2026-12-05)

Worktree okkama-work/p-0740-1238 from v0.7.3 51678609f; targets t-0740-1238 (tests), t-0740-1238-pkg; external
check folder okkama-work/ext-sdk-074 (released 0.7.3 archive from the GitHub release, sha256 checked; logs
final-074.log). Holds the prototype (d208221d1, cherry-picked), #1256 and #1257 (cherry-picked from
fix/1256-native-names and fix/1257-blocking-cancel, SDK crates identical to the latter's), then Fable's review of
the architecture (accept with changes; decisions.md): the boundary test moved out of the okkama-ext package (it was
unbuildable there) to okkama-runtime-abi's sdk_tests (also: no include outside a crate, released together); ABI 1
frozen (compile-time layouts, header reference); header says cancelled() works from any thread; okkama-ext no longer
re-exports `okk_*`; READMEs, literal MSRV/edition, `[package.metadata.okkama] ext-abi = 1`; `extension!` documents
its descriptor (missing_docs warned in a consumer). tools/sdk/check.py + Wave job `sdk` (Rust 1.97.0 and stable):
package from a commit, file lists, local registry replacing crates.io in an empty CARGO_HOME, unpacked tests,
consumers (guide, README on edition 2021 with deny(unsafe_code)/warn(missing_docs), conformance); with
--okkama/--blade the conformance programs and the Blade walkthrough. Passed with released 0.7.3 on macOS arm64,
Rust 1.97.0 and 1.97.1. Not run here: Linux (okkama-mysql #4 CI), the Wave job itself (no push), clippy.
`publish = false` stays; license untouched (owner). Not integrated: #1290/#1289 (p-1290), coordinator decides.

## #1257 SDK: blocking functions see cancellation — done locally, not pushed (2026-12-04)

Worktree okkama-work/p-1257, branch fix/1257-blocking-cancel from fix/1256-native-names 736ff1754; targets
okkama-work/t-1257. Per Fable's contract review (no ABI or host change): `okkama_ext::Cancel` (`requested()` over
the `okk_cancel` the host passes to execute; null reads false; Sync, not Clone, lent for the call), taken as an
optional trailing `cancel: &Cancel` of a `#[native(blocking)]` function and kept out of the signature, parameter
names and arity; a sync function's `&Cancel` stays a state reference; a non-trailing one is refused. Tests:
okkama-ext/tests/blocking_cancel.rs (flag turns true, also from a scoped thread; unset stays false; signature
`async (int) -> int`, `/1`; mutation: the shim passing null instead of the flag fails it), macros cancel_tests.
Released v0.7.2 (macOS arm64, no cage for timing): `Within` 100 ms over a 3 s call: cooperative ~150 ms whole run,
plain ~3050 ms (unchanged). Also qualified `Some`/`None` in the export macro (#1256 leftover). docs/extensions.md
has the contract.
Fable's review (no must-fix): fix/1256 follow-up merged in (keeps 4efdb6822); the doc example says the host
discards a result returned after cancellation.

## #1256 SDK macro hygiene: fixed locally, not pushed (2026-12-04)

Worktree okkama-work/p-1256, branch fix/1256-native-names from feature/1238-ext-sdk d208221d1; targets
okkama-work/t-1256. ABI milestone 36, outside 0.7.3. The `#[native]` shim imports only `super::*`; every SDK item is
named by its full path (`::okkama_ext::__private::{guard, execute, job, Call, Read, State, Job}`, `::okkama_ext::okk_*`,
`::core`/`::std` for Ok/Some/Result/Box/drop/String/Vec/concat!/assert!/panic!), locals and parameters are
`__okk_*`, the job type `__OkkWork`; `#[state]`'s Read/Write impls likewise; `extension!` strips `r#` from export
macro names. Test okkama-ext/tests/native_names.rs (sync, blocking and release natives named execute, guard, job,
status, view, drop_state, sync, prepare, run, complete, cleanup, drop, read, write, take, `r#box`; states Job, Call,
Work; `std::io::{Read, Write}`, a `Result` alias and constants c/a/out/result in scope) — 357 errors on the old
macro. Green: okkama-ext lib 7, macros 4, header, okkama-cli --test extensions; external cdylib (add, BigInt
0/±2^63/±2^127, execute, async job, guard) on released v0.7.2 macOS arm64.
Fable's review (no must-fix): `ToOwned::to_owned` by full path (a user's blanket `to_owned` trait; tested),
`Some`/`None` of the export macro qualified here too, `__Okk` listed as reserved.

## #1237: official CLI image 0.7.3 (feature/1237-ghcr-073, from main 51678609f = v0.7.3) — PR, then publish

**Goal:** `ghcr.io/okkama-lang/okkama:0.7.3` only (owner's go through Alex, 2026-12-05): Debian slim, linux/amd64,
from the published v0.7.3 Linux x86_64 archive; no `latest`, SDK, Alpine or arm64. Worktree okkama-work/p-1237-ghcr.
**Built:** tools/docker/runtime (Dockerfile, smoke.sh, smoke/tls.ok, smoke/jit.ok, README), carried over from the
build-only feature/1237-runtime-image (65864888e, never pushed to GHCR) and pinned to 0.7.3: archive SHA-256
e93a96fc…7b612 (= the release's .sha256 asset), revision 51678609f (v0.7.3^{}), trixie-slim by digest (unchanged
since 0.6.11), OCI labels incl. created, LICENSE/README in /usr/share/doc/okkama, the CA bundle's copyright in
/usr/share/doc/ca-certificates. Workflow `Image`: `build` read-only on push/PR/dispatch (pin vs tag, wrong checksum
fails, smoke on x86_64); `publish` only on a manual main run with `publish=true`, packages: write in that job only,
GITHUB_TOKEN; an existing tag is checked (labels, smoke, digest) and never overwritten; after a push the digest is
pulled and smoked. **Smoke (local, emulated amd64):** platform, x86_64, 10001:10001, labels, `okkama 0.7.3`, license,
hello, collections, JIT (Fibonacci.at 2312 bytes of machine code), TLS 200, `--ext` C sample; 201 MB unpacked.
**Next:** PR to main (Alex merges), then `gh workflow run image.yml --ref main -f publish=true`, package visibility
(public needs a package admin in the UI if the token cannot), anonymous pull and smoke by digest, then #1237 Done.

## 0.7.3 candidate (release/073, 2026-12-04)

Final candidate after the first one (ea8bf5be1, superseded, never released): beyond #1221 and #1195 it holds
#1267–#1271, #1280/#1288, #1291 (option B, std-internal async/internal/discarding), #1292–#1299, #1302–#1304 (87f9906be
approved), #1306 (Fable's verdict: docs and tests), #1307–#1310, #1313 (option A: runtime + std HTTP), #1315,
#1317–#1320, each reviewed by Fable. Known limitations: #1311/#1312 (cycle; fix awaits a decision), #1316. Bible rebuilt
on the final tree with okkama 0.7.3 (std index, HTML, PDF; EN, RU), `build.py --check` rc 0; §20.7, §20.9 and §20.13
checked in HTML and PDF. Next: push release/073 and a wave branch, CI/Audit/Miri/Wave (both suites)/Packages with gate
on the exact SHA, micro A/B against 0.7.2, smoke of the artifacts; then merge #1258, a new tag v0.7.3, tagged Packages,
assets and checksums, smoke of the published archives. Not in 0.7.3: the ABI work of milestone 36, Docker, SDK, ICU;
#1305, #1311, #1312, #1314, #1316 stay open.

## 0.7.3 micro regression (#1320) — fix/073-micro-regression, local (2026-12-04)

Worktree okkama-work/p-0730-perf from release/073 e7e51ad90; target t-0730-perf; toolchains tc-0730-perf-s1/-s2. Not
pushed or merged. Bisect (release toolchain, seed 1) put map-merge-overlap, map-miss, map-replace and cancel on
05f0e7836 (#1320); d3896f905 is at v0.7.2. Cause (decisions.md): an emulated worker's `Runtime` built by value on
`ops::rt_exec`'s frame through an inlined `worker::spawn`, so `Runtime`'s size set every generic instruction's stack
probing; plus, for cancel, #1320's allocations per failed task. Fix: `worker::spawn` out of line, `Runtime`
`repr(C)` hot part first and cold part last, `FailedTasks` inline first task and in-place retain, the delivery walk
on the stack and out of line, a linkless record skips them; ArrayDiff scans up to eight removed keys;
`runtime::layout_tests`, `bench/micro/frame-check.sh`, `t/op/array-minus.ok`. string-rest's +7% in 84a86e391 was the
same mechanism. Reviewed by Fable (c173685f0, aa01ffe76: accept). A/B: commit messages and the report to the
coordinator; map-merge-overlap's remaining few % is codegen only (same runtime counters, ops/maps unchanged since
v0.7.2).

## #1320: a task's failure counts as received on delivery — fix/1320-undelivered-failure, local (2026-12-04)

Worktree okkama-work/p-0730-1320 from release/073 d3896f905 (#1315, #1317, #1318, #1319 merged); target t-0730-1320
(dev); remove both with the worktree. Not pushed or merged. Owner's ruling (decisions.md): `OBSERVED` means
delivered. tasks.rs: `delivered` (an `await` returned the failure: the Future and every spawned or let-go task its
record carries), `undelivered` (shutdown and `prune_spawned`; a `Cancelled` with a secondary is reported);
drivers.rs: no mark at a group `wait()`'s seal or a collection's, timeout's or stream's start, a collector's
passed-over failures delivered in `consume`. Tests (tweed_ownership, three engines): `delivery_*` 7 (waiters
cancelled first, caught, rethrown once, with main's failure per #1318, a group `wait()` cancelled, a let-go member
after a cancelled wait, collectors' passed-over failures); the exactly-once helpers of #1315/#1317 also count the
destroy bodies' stdout lines, the #1319 test the field's. Mutants caught: no delivery at await, observed at await
start, a cancellation with a secondary quiet, a race loser or FirstSuccessful's failures not delivered, no chain.
Base (d3896f905) vs fix over every program of examples, the Bible's examples, t/ and conformance L03–L13 (cases run
in place, cleaned between runs), JIT and interpreter: 0 changed outputs, no `.expected` or case.json touched. std
async (all modules), http server/client/http2_server green; tweed_ownership 108, future_outcomes 61. Bible 10 and
20.13 (EN, RU); md, HTML, PDF rebuilt, `--check` of chapters 10 and 20 green. Fable's review (two regressions, one
root): a spawned wrapper's caught failure was reported (the walk skipped a spawned Future's lone record) and a
collector passing over a nested wrapper left its origin unmarked; now the walk always runs through `failed_tasks`
(no scan of `spawned`) and `consume` calls `delivered`. Tests
`delivery_a_spawned_wrappers_caught_failure_is_not_reported` (Within, AllFutures, group-started),
`delivery_a_collector_passing_over_a_nested_wrapper_delivers_its_origin` (Raced, FirstSuccessful); mutants caught:
the spawned shortcut, entry-only marks in both `consume` sites, no walk, a let-go failure missing from the map. Cost
scenario 410 → 411 ms (debug).

## #1318: main's failure follows a task's as a secondary — fix/1318-main-secondary, local (2026-12-04)

Branch on fix/1317-lingering-failure 44c4b8a3d (Fable's review of #1317, then its early-ending tests made to wait
for an Event, not a timer: one GC-stress flake in six full runs), same worktree and target; not pushed or merged.
Owner's ruling (decisions.md): runtime.rs `run_function_with` links the root Future's failure to shutdown's primary
as a secondary (`failure_link`, skipped when it is the same word). Tests (tweed_ownership, three engines):
`ending_*` 4 (both fail with main's scope and the root's failing destroys in order; main alone and a task alone
pinned as before; with a let-go failure at both timings), and
`a_lent_value_is_destroyed_once_when_main_and_a_spawned_child_both_fail` now asserts the order. Mutants caught: the
old behaviour (main dropped; the "alone" tests pass under it), main as primary. Base vs fix over every failing
program of examples, the Bible's examples, t/ and conformance L03–L13 on the JIT and interpreter: 1454 programs, 0
changed. Bible 20.13 (EN, RU) one sentence; md, HTML and PDF rebuilt, `--check` of chapter 20 green.

## #1317, #1319 and #1315's missing tests — fix/1317-lingering-failure, local (2026-12-04)

Worktree okkama-work/p-0730-1317 from release/073 4350663de; target t-0730-1317 (dev); remove both with the
worktree. Not pushed or merged. #1317: a let-go member's failed result destroy (`let_go_past_close`, and the live
group's `let_go` after Fable's review) was reported only through shutdown's search of `spawned`: `prune_spawned`
dropped the frame while it was DONE (GC stress: exit 0), and at shutdown the drain runs after that search (always
exit 0). Now `let_go_failed` takes the member out of `spawned` and records (member, failure) in
`Runtime::let_go_failures` (GC roots), folded at the run's end after the drain unless the member was awaited since:
primary when there is none, else a secondary. Review tests: `a_live_groups_let_go_*` 2,
`a_let_go_failure_an_awaiter_{handles,rethrows}_*`; mutants caught: live path not recorded, no observed check,
member left in `spawned`. #1319: the destroy trace writes `destroy refused: <Type> <serial>` for an async destroy a
synchronous scope refuses (LLM-GUIDE §3). Tests (tweed_ownership, three engines): `let_go_*` 4 (both timings, main's
and a child's failure as primary), `a_lingering_member_ending_at_shutdown_is_let_go_on_a_failing_exit_too`,
`a_lent_value_is_destroyed_once_when_main_and_a_spawned_child_both_fail` (primary not asserted: #1318),
`the_destroy_trace_marks_a_refused_async_destroy_apart`. Mutants caught: failure not recorded, frame not observed,
never a secondary, drain only on a normal exit, refused not marked. Unchanged: tweed_ownership 74, future_outcomes
61, sparrow-core lib `packet`/`root`, sparrow_failures, traces, cli `root` (5), t/ async files on 3 configs.

## #1315: the root closes when a spawned child's failure ends the run — merged into release/073 4350663de (2026-12-04)

Worktree okkama-work/p-0730-1315 (removed) from release/073 5766f739a. runtime.rs `run_function_with` (primary =
shutdown's report, else the root Future's failure; drain and `close_root(ctx, primary)` on every path, primary
rooted) and failures.rs `close_root` (takes the primary). Tests: tweed_ownership 5 `lent_at_failure` tests (JIT, GC
stress, interpreter agree; SPARROW_TRACE_DESTROY census): child fails at shutdown / early, a failing root destroy
after the child's and after `main`'s failure (secondary), the normal-exit control. Mutants caught: root not closed
on failure (4 fail), primary not passed (2 fail). Unchanged: tweed_ownership 67, future_outcomes 61, sparrow-core
lib `root`, sparrow_failures, traces, t/ async files on 3 configs; base vs fix over every failing program of
examples, the Bible's examples and conformance L03–L13 on the JIT and the interpreter: 0 changed outputs.

## #1313 std: HTTP peers and openings belong to their tasks — fix/1313-http-std, local (2026-12-04)

Worktree okkama-work/p-0730-1313s from release/073 5766f739a with fix/1313-lent-inputs merged (9fbf9f0f9); target
t-0730-1313s (gate); remove both with the worktree. Not pushed or merged. Std only (http/server.ok, http/client.ok;
decisions.md): the server's peer is fresh in its work; a client transport's opening is a task of its own that hands
the connection over through a Channel. With the runtime fix: #1309 program root 0 entries / 0 bytes (was 28 / 822 618
at N=1), N=3 and GC stress 0, kept-for-group 0 (was 26: peers, listener connections, connecting state), clocks and
resolvers destroyed before `main ends`. Tests green: cli `http` filter (5, #1271/#1291/#1309), tweed_ownership 72, std
http/server and http/client (plain, OKKAMA_VERIFY_OWNERSHIP=1, GC stress), web testing/request_log/app, http proxy,
cache, websocket_client, retry, sse (Full); inventory --check, fmt --check. Peak RSS, 200 sequential closed clients,
native gate build, base 5766f739a vs this: h1 197/201 vs 193/200 MiB, h2 198/201 vs 203/196 MiB (noise). No session
read/write path touched. Then Fable's two std must-fixes (decisions.md) and runtime b8c268291 merged: the #1309
program unchanged (root 0, kept 0, N=1/3, GC stress), a connection-timeout program on all three clients root 0 / kept
0 (was 32 / 24), cli `http`+`panic` 7, tweed_ownership 81, std server/client under VERIFY and GC stress, web/http
modules under VERIFY. Mutations killed: `defer await opened.wait()` (cli timeout test), the cancel in
`HttpClientOpeningHalt.close()` (cli timeout test, bounded at 40 s), `sending.close()` (client.ok "a default client
reaches public endpoints only"). #1316 confirmed (kept 5), not fixed: needs a design (decisions.md).

## #1313: a child keeps what its fresh receiver borrows — fix/1313-lent-inputs, local (2026-12-04)

Option A (owner's rule: no release with a known contract violation); the runtime part here, std's rework by another
worker, Fable reviews the whole. Worktree okkama-work/p-0730-1313; target t-0730-1313 (dev); remove both with the
worktree. Branch: 65d1a8113 (fix), 1f35cb468 (CHANGELOG, state), merge of release/073 5766f739a (#1309, #1310), then
Fable's review items (foreign Future pins, `retained_arguments`, plain arrays skipped), then the result edge of a
finished Future in lent walks (Fable's #1314 assessment; #1314 itself not done), and in `pin_stops` for a foreign
Future too (Fable's must-fix #3: an outer group's finished Future reaching an inner block's lamp). Not pushed or merged.
Runtime only, `sparrow-core/src/lent.rs::pin_stops` (decisions.md). Tests: tweed_ownership `through_a_fresh_receiver`
(18: group, inner block, spawn, a Future in the receiver, cold and finished foreign Futures for group and spawn, the
result of a finished Future direct and held for group and spawn and owned by the receiver, an outer group's finished
Future reaching an inner block's lamp direct and held for group and spawn, finished child as control;
each with OKKAMA_VERIFY_OWNERSHIP=1 and GC stress 0/1) and
`a_fresh_receivers_array_of_ints_costs_one_lent_step`; mutations caught. Red alone, green with std's rework
(fix/1313-http-std, section above): cli `http_clients_leave_nothing_to_the_root` and
`an_http_clients_clock_and_resolver_end_with_its_scope`.

## #1310: a mixed HTTP/1.1+HTTP/2 client no longer hangs on a second request — fix/1310-mixed-client, local (2026-12-04)

Worktree okkama-work/p-0730-1310 from release/073 b62f3ccb2; Docker volumes okkama-gate-target-p-0730-1310 (debug
okkama) and okkama-work-p-0730-1310 (tree copy); remove all with the worktree. Not pushed or merged. Not a regression
(released 0.7.2 hangs alike). Std only (http/client.ok): busy HTTP/1.1 conversations are skipped while a new
connection fits; at the limit the request waits for the least used one (decisions.md). Tests: client.ok
`a mixed client opens a second connection while the first body is unread (#1310)` and `at its connection limit a mixed
client waits for the conversation in use (#1310)`; each fails under its own mutant (busy handed out / no wait at the
limit). std client/server/proxy/cache/retry/client_policy/client_protocols/web app/testing green in Docker (client also
Full); cli #1271/#1291 5 green. No micro cell builds an HttpClient.

## #1309: a client's connections end with the client — fix/1309-client-transport, local (2026-12-04)

Worktree okkama-work/p-0730-1309 (merged release/073 50ba9dca7 and fix/1310-mixed-client 3beff8f82); Docker volume
okkama-gate-target-p-0730-1309 (debug okkama); remove both with the worktree. Not pushed or merged; Fable reviews.
Fable's ruling (decisions.md): runtime LINGERING for a discarding group's cancelled members, std rework of both
clients, `bookings` removed (#1311 is the general cycle). Root at shutdown, clients over HTTP/1.1/h2c/mixed, closed and
dropped, N=1/3: before 2/6 entries (h1, 160 KB per client) and 3–5 never-destroyed client identities per h2/mixed
client; after 0 entries, 0 bytes, 0 never-closed. Peak RSS, 200 sequential closed clients (debug, Docker): h1 291 →
257 MiB, h2 260 → 251 MiB (20 clients: 258/251, 254/249). Tests: cli `http_clients_leave_nothing_to_the_root`
(un-ignored; also under GC stress), `an_http_clients_clock_and_resolver_end_with_its_scope`; tweed_ownership 10
`lingering` twins (plain and GC stress); std client (#1310 tests), server, proxy, retry, web app/testing green; all
401 std test modules and 162 t/ files scanned with the new counters: zero (collation is the known failure).
Mutations caught: cancelled condition, failure let go, no drain before close_root, no lend_survivor, no
`transports.cancel()`, `bookings` back, no `linger_after_close`.

## #1308: an unfinished object's async destroy adds no cleanup failure — fix/1308-pending-async-destroy, local (2026-12-04)

Worktree okkama-work/p-0730-1308 from release/073 83d960ee6; targets t-0730-1303 (release, now this branch),
t-0730-1303-test (dev). Not pushed or merged. Fable's ruling (decisions.md): `Resources.pending` (per descriptor, from
the field name at load), checked first in `destroy_one`; the single-async-close path maps a skipped destroy to Done.
Tests: tweed_ownership `a_failed_constructors_object_with_an_async_destroy_adds_no_cleanup_failure` (un-ignored:
Refused alone, `res 1`) and control `a_completed_object_with_an_async_destroy_is_still_refused_in_a_synchronous_scope`
(a sync callee owning a fresh argument), each on the JIT and with SPARROW_CORE_INTERPRET=1; tweed_ownership 49 plain and
Full. Mutant (no skip) fails the first. t/ 162 files on 4 configs (persistence 06/07 timed out once under load, green
on rerun) and Full green.

## #1291 option B into 0.7.3, group internal to std — fix/1291-b-internal, local (2026-12-04)

Owner's decision (decisions.md): option B into release/073, `DiscardingFutureGroup` internal to std. Worktree
okkama-work/p-0730-b from release/073 3d067b6e4 + merge of proto/1291-discarding-group a9adf00e7; target
t-0730-b (dev, release); Docker volume okkama-gate-target-p-0730-b (debug okkama for std's loopback tests); remove all
with the worktree. Not pushed or merged: waits for review. The group moved to `std/async/internal/discarding.ok`
(maintainer notes, both inline tests); async/scope is back to its 0.7.2 text, STD.ASYNC.SCOPE's title too; the
inventory lists STD.ASYNC.INTERNAL.DISCARDING as it lists http/internal. Lowering: `intrinsics::OBJECTS`,
`ctx::group_decl` name the new module, `intrinsics::family` keeps `okkama.scope.DiscardingFutureGroup.*`, a thrown
error enum may be imported. CHANGELOG #1291/#1303/summary and Bible 20.9 (EN, RU: one sentence, no type named).
Tests: future_outcomes 61 (plain and Full), tweed_ownership 51, cli #1291 3, intrinsic_contracts 4, compiler lib
`intrinsic` 3, sparrow-core lib selection_tests 25, `timeout` 7, `group` 2; std discarding/scope/http2_server/
http2_session/server 30 tests in Docker, plain and Full; mutant (family not mapped) fails tweed_ownership's 2.
Frame flags: KEPT 4096, DISCARDING_MEMBER 16384, DISCARDED 32768, 8192 free.

## #1291 option B: `DiscardingFutureGroup` prototype — proto/1291-discarding-group, local (2026-12-04; integrated above)

Worktree okkama-work/p-0730-1291b from release/073 08b252f89 (base worktree p-0730-1291b-base, detached at 08b252f89);
Docker volumes okkama-gate-target-p-0730-1291b(-base) (gate okkama), toolchains for micro A/B in the scratchpad
(volumes okkama-gate-target-p-0730-1291b{,-base}-seed{1,2}); local targets t-0730-1291b (dev), t-0730-1291b-rel.
Not pushed or merged: waits for review (Fable, owner). Design: Fable's design B (decisions.md).
- API (prototype; now internal, above): `async/scope.DiscardingFutureGroup<T> does Supervising<T>` (FutureGroup's four
  actions; intrinsics `okkama.scope.DiscardingFutureGroup.*`); inventory written. Runtime:
  `sparrow-core/src/discarding.rs` (flag on Group, frame flags DISCARDING_MEMBER/DISCARDED, queue drained by `schedule`
  between turns, let-go = unlist from entries/owned, packet, identity groups, then `close_future` when the packet owned
  it). Additions to the design (review needed): a member only group waits await is let go too (a group's wait reads no
  result; without it the 0.7.3 client settle kept every holding); a finished member still held by the scope that made it
  is closed with that scope; an orphan start (#817) leaves a child a live discarding group holds; a closed FutureGroup's
  wait counts a let-go child as settled; an outcome with an async destroy is kept to the group's close.
- std http: HttpServerState.connections, Http2ServerState.streams (Http2ServerStreamTask owns its entry),
  Http2SessionState.holdings; each work Future also stays in its object's own FutureGroup (cancel, settle unchanged).
- Tests: future_outcomes 11 `discarding_group_*`, tweed_ownership 2, cli devtrace + abandoned-body test, scope.ok 2;
  8 mutants caught. Unchanged: future_outcomes (61, also OKKAMA_VERIFY_OWNERSHIP=1), tweed_ownership 46,
  intrinsic_contracts, sparrow-core lib group/task/lent, t/ (157 files) on sparrow, passes-off, interp, gc-stress and
  sparrow with Full; std http/web module tests (Docker loopback, also Full).
- Numbers (Docker, gate build, one process): HTTP/2, one connection, 10^5 requests: peak RSS 2172 → 250 MiB (unread
  responses 2147 → 233); HTTP/1.1 10^5: 252 → 246. Live heap at the end, h2 8/40 requests: 485608/651496 →
  429480/429480. Root entries per run: server peers, server streams and client holdings 0 (were 1 per
  connection/stream); left: client transports (`HttpClientTransport.run`, `HttpSharedClientTransport.run`, one per
  client), not in scope.
- Fresh client per request (2000 PUTs, client transports dominate): h1 1167 → 1165 MiB, h2 1335 → 1334 MiB.
- Micro A/B (21 cells: ladder async, HTTP; n=10^5, A1 B1 B2 A2, seeds 1/2; results in the scratchpad, not in
  okkama-docs): geomean +0.1%; nearly every cell INCONCLUSIVE (another worker's container ran meanwhile);
  async-future-group +11% (samples overlap: 353–1006 base, 359–616 proto), channel −11%: rerun on a quiet machine.
- Quiet micro A/B against release/073 765ed19f0 (tip 440aa246d; 21 cells, n=10^5, 3 × A1 B1 B2 A2, 6 campaigns a
  side): geomean −0.2%; async-future-group −1.5%, channel +0.7% (ranges overlap: no effect); http2-session-exchange
  +1.9% with ranges apart (106.6–107.5 µs vs 108.6–109.9 µs: the holding's extra start in the session's group).
  HTTP/1.1 10^5 RSS, 3 runs alternating: base 224/244/234, prototype 229/230/236 MiB (no difference).
- Found: #1303 (a constructor storing a Future made from `self` closes the object's FutureGroup; the cause of the
  h2 server per-stream root residue).

## #1307: a failed constructor's object is never destroyed — fix/1307-pending-destroy, local (2026-12-04)

Worktree okkama-work/p-0730-1307 from fix/1303-ctor-future-self ceda23a40; targets t-0730-1303 (release, now this
branch) and t-0730-1303-test (dev). Not pushed or merged. Fable's ruling (c) (decisions.md): `lower_destroy` emits,
for an object with `$pending`, `obj.pending self` + `cond` → `ret` before the root region opens; no runtime change.
Tests: lowering_ownership `a_pending_objects_destroy_returns_while_construction_is_unfinished` (sync and async
destroy; none in `Res.destroy`); tweed_ownership `a_failed_constructors_object_is_never_destroyed_and_stays_refused`
(destroy reading an unbound field: no output, no trap; a keeper's later call refused);
t/lang/constructor-failed.ok 6 checks (failed node, completed control newest first, collaborator in a field runs its
own destroy, a keeper's object not destroyed, async failed/completed). Mutant (no prologue) caught by both Rust tests
and t checks 1, 3, 4. Green: t/ 162 files on 4 configs and Full; tweed_ownership 47 (plain, Full), lowering_ownership
32 and future_outcomes 50 (Full); Bible 12-partial, 12-escape, 12-objects, 20-keeps. Gap #1308 (Hotfixes TBD): an
async destroy is refused by the runtime in the constructor's synchronous unwind before the prologue runs (fixed by
#1308 above).

## #1303: a constructor's early `self` belongs to its root — fix/1303-ctor-future-self, local (2026-12-04)

Worktree okkama-work/p-0730-1303 from release/073 b8efe03ba (base worktree p-0730-1303-base, detached at b8efe03ba);
targets okkama-work/t-0730-1303 (release), t-0730-1303-base (release), t-0730-1303-test (dev); Docker volumes
okkama-gate-target-p-0730-1303(-base) (gate okkama for the HTTP/2 loopback probe; remove with the worktrees). Not pushed
or merged; Fable reviews next. Cause: `constructed_self` (lowering/body/mod.rs) built the object with `obj.new` and left
it free while its fields were adopted by the root; the first adopting walk (a Future's INPUTS via `Helper(self)`, a
spawn, a callee storing it) took it, the root's `leave keep %self` stopped at it and closed the fields (group set
`Dead` → every start an orphan, #817; resources destroyed while a child reads them). Fix: the root adopts the object
right after `obj.new`. Tests: lowering_ownership `a_constructors_early_self_belongs_to_its_root_region`; tweed_ownership
`a_constructor_storing_a_future_made_from_self_keeps_its_group` (devtrace: no detach, no root entries),
`a_running_child_of_a_constructor_made_group_keeps_the_objects_resource`; t/lang/constructor-self-futures.ok 5 checks
(field, local, nested, spawned in the constructor, started later in the own group; all 5 fail on base). Mutant (no
adopt) fails all three Rust tests. Green: t/ 160 files on sparrow, passes-off, gc-stress, interp and sparrow with Full;
lowering_ownership 31, future_outcomes 50 (Full), tweed_ownership 46 (plain and Full), ownership_census, linearity_std;
Bible 12-escape/12-partial/12-objects/20-keeps. HTTP/2 server (Docker, one process, h2 over TLS, 8/40 requests):
`Http2ServerStream.run` to the root 8/40 before and after (now at `headers()`'s close, where `entry` is held only by
the `Atomic` `active`, #1271's rule; std's part is #1291), root entries 9/41 → 25/121 (the running stream keeps the
entry and its group per Bible 20.9 instead of their being closed under it), root bytes 128/575 unchanged, live heap
after the last collection (n=40) 333344 → 334760 mean. Finding #1307 (Hotfixes TBD): a constructor that fails after
`self` escaped runs the unfinished object's destroy (long-standing, base too).
Fable accepted (no must-fix). Should-fix (second commit): t/lang/constructor-self-lent.ok pins the non-Future
shapes Fable found (a node lending self to a temporary, then binding a field, was destroyed as its constructor returned;
a Pair of such nodes before its first call): 2 checks, both fail on base; green on 4 configs and Full.

## #1293: HTTP/2 upload/download 14× slower than HTTP/1.1 — fix/1293-h2-upload, local (2026-12-04)

Worktree okkama-work/p-0730-1293 from release/073 789743146; Docker volumes okkama-gate-target-p-0730-1293 (gate
build) and okkama-gate-target-p-0730-1293-seed1 (release micro toolchain), toolchains okkama-work/t-0730-1293-tc/{A,B}-s1
(same binary, std before/after); remove all with the worktree. Not pushed or merged. Cause (SPARROW_CORE_STATS,
rusage): silly window syndrome between two Okkama peers: per-read WINDOW_UPDATE pairs + a sender that sends any
credit → 4 × 4 MiB PUT = 33 540 DATA frames (~500 B) and 67 072 WINDOW_UPDATEs, both processes CPU-bound (~7.4 s
user each for 8 × 4 MiB). Fix only in std/http/internal/http2_receiving.ok (`Http2ReceiveFlow.return_credit`,
`credit`, `data`; `Http2ReceivingSlot.held`/`hold`): announce when held credit reaches what the peer has left;
decisions.md. After: 1 536 DATA, 1 024 WINDOW_UPDATEs; steady 4 MiB PUT 650–760 → ~40 ms (h1 2–4 ms), 1 MiB 47 → 12,
GET 4 MiB ~830 → 50–95, 32 × 4 MiB 25.0 → 2.2 s, 4 concurrent PUTs 2.3 s → 0.17 s; curl (nghttp2) interop PUT/GET
unchanged (~43/~22 ms). Tests: http2_receiving 3 (5 mutants caught), http2_session, http2_server, http2_tls,
http2_settings, client, client_protocols, server green; http2_receiving/session/server with OKKAMA_VERIFY_OWNERSHIP=1;
micro check.py http2-* 35/35; micro A/B (one release binary, std A/B, A1 B1 B2 A2, n=10^5, 5 runs): receive-ledger
7.62 → 6.15 µs, receiving-bodies 402 → 335 ns (noisy), session-response/session-exchange/conversation/input-run/
body-reading within ±3 % (inconclusive spread). Remaining per-frame cost (~100 µs per DATA frame per side): #1305 (Hotfixes TBD).

## #1295: a void action under Within/Before — fix/1295-within-void, local (2026-12-04)

Worktree okkama-work/p-0730-1295 from release/073 d33522975; targets okkama-work/t-0730-1295 (dev, release) and
t-0730-1295-test. Not pushed or merged; Fable reviews next. Fable's option (a), owner approved (decisions.md): a type
parameter used only as a result is inferred as `void`; analysis (ty.rs `Ty::Void`, `subst_result`,
`value_params`; generics.rs unify arms; registry.rs `ParamInfo.value`, `note_declared_value_uses`,
`follow_value_uses`, the check in `check_key_arguments`; check/mod.rs body uses in `finish`; call.rs result
substitution and the FutureGroup `start` hint; variants.rs no void) and lowering's `ir_result`. Tests: analysis
`a_parameter_used_only_as_a_result_is_inferred_as_void`, `void_is_refused_where_the_parameter_stands_for_a_value`;
lowering_generics `void_results_lower_per_specialization`, `a_future_group_refuses_a_void_child_and_says_why`; ide
`a_void_specialization_hovers_as_void`; t/lang/void-results.ok 13 checks on sparrow, sparrow-passes-off,
sparrow-gc-stress, sparrow-interp, plain and with OKKAMA_VERIFY_OWNERSHIP=1. Mutants caught (13): either unify arm,
the void check, transitive following, body uses, declaration uses, Future/result substitution, the variant guard,
Future as a value position, the bound check skip, the FutureGroup hint, `ir_result`. Bible 17.3 (rule, examples
17-void-result, 17-void-rejected), 13.1, 20.7 (20-deadline-void) EN/RU, md rebuilt (HTML/PDF at release);
Book 25.2 and the void rule EN/RU; CHANGELOG [0.7.3] Added. A role done with `T` counts as a value use (stricter
than the rule's "or role"; widen with forwarding later). FutureScope with a void body (R = void) is admitted and runs.
Fable accepted (no must-fix); should-fixes in a second commit: Bible 17.3 rule quote narrowed to objects (role
argument and `does` among value uses), a discarded `await origin;` refuses anywhere, 20.7 names the wider reach;
lowering_generics `std_collectors_over_void_futures_lower_and_all_futures_refuses` (real std), t/ file 16 checks
(Raced, FirstSuccessful, FutureCompletions over void) on the four configurations, plain and Full.

## #1306: a losing receive keeps its message in its own future — fix/1306-race-docs, local (2026-12-04)

Worktree okkama-work/p-0730-1306 from release/073 b62f3ccb2; target okkama-work/t-0730-1306 (release); remove both.
Not pushed or merged. Fable's verdict (c): docs and tests only. Bible 20.7 EN/RU last item (md rebuilt, --check rc 0),
std/async/collect.ok header (example checked in a scratch program) and Raced/FirstSuccessful comments, channel.ok's
SelectedReceiving comment, CHANGELOG #1304 entry, decisions.md. Tests in std/async/channel.ok (26, plain and Full):
Raced over rendezvous, FirstSuccessful over buffers (FIFO), an uncommitted loser (Cancelled, receivers' order), a stop
winning over a receive committed before the decision, direct and wrapped (1007), each with the sender spawned before
the race and parked behind the race's stop. Mutants: no `committed_taking_below` → wrapped red; no `!c.finishing` →
T1, T2 (and T4, T5) red; no `receivers.retain` → green (equivalent: `pop_parked` skips frames that are not parked),
red with the skip removed too; T4 direct red only when the cancellation is also delivered to a committed receive.

## #1304: taking waits are finished at the commit — fix/1304-taking-waits, local (2026-12-04)

Worktree okkama-work/p-0730-1304 from release/073 b8efe03ba; targets okkama-work/t-0730-1304 (dev), t-0730-1304-rel
(release); base binary for A/B from a detached worktree p-0730-1304-base (t-0730-1304-base), remove both. Not pushed or
merged; Fable reviews next. Fable's ruling (decisions.md): `drivers.rs::taking`/`committed_taking`,
`tasks.rs::cancel_running` + `committed_taking_below` (publish a committed taking driver before the request is
recorded; `cancel_running`/`deliver_cancel` take ctx), `timeout_committed_taking` widened from SelectionItem. Tests:
selection_tests (task cancel after commit: receive at capacity 0 and 1, selection, sender; uncommitted receive cancels
and the next waiter gets the next value; plain receive wins over a timer observed first and over the wrapper's
cancellation), std/async/channel.ok (the issue's three, capacity 1, sender, uncommitted, plain receive under Within and
Before), lock.ok/semaphore.ok (a grant to a cancelled task gives its permit back; not taking). Mutants caught: taking
off (9 Rust tests), cancel_running not driving (3). Green: std/async/*.ok under Full and GC stress, channel/lock/
semaphore on plain, passes-off, gc-stress, interp, Full; t/lang async, awaited, void-results × 4 configs, plain and
Full; sparrow-core lib selection/tasks/drivers, future_outcomes 50, tweed_ownership 44; Bible --check rc 0. Bible 20.6
EN/RU one sentence (md rebuilt). Quick micro (release, A B B A ×5, n=10⁵, load ~15 from other lanes): async-lock-guard
−1.1 %, async-within +1.7 %, async-channel-items +5.6 % (spreads 7–12 %; the hot paths are untouched, only
`cancel_running` changed). Pending the owner: second commit reverses #940's control test (a consumed plain
receive survives the wrapper's cancellation during timer cleanup; the control keeps a non-taking origin).
Fable's review: accepted, one must-fix done in a third commit: a Within/Before that declines a delivered cancellation
for its committed origin re-arms it (`Runtime::decline_cancel`, KEPT flag in `wake_waiter`), so the task takes the
value and its next await raises. Tests: std/async/channel.ok "a cancellation after a committed receive stops the next
await" (receive, selection, Within and Before over each), selection_tests
`a_wrapper_that_declines_a_delivered_cancellation_re_arms_the_task`; mutants caught (no re-arm: "ran 105"; no KEPT:
"cancelled 0"; no decline call: Rust test). Bible 20.7 EN/RU (corrected by #1306): a losing origin of
Raced/FirstSuccessful keeps its outcome in its own future, the race does not return it; SelectedReceiving takes one.
Fable's re-review: a spawned frame that is itself the committed taking driver (a receive started in a group, then
awaited; probe c2) no longer ends the walk; tests channel.ok "group receive" form,
"a spawned child with a committed receive keeps it and its parent is cancelled", selection_tests
`a_spawned_committed_receive_publishes_before_its_awaiting_task_is_cancelled` (+ uncommitted: structured cancel);
mutant (spawned exception off) caught in Rust and Okkama.

## #1302: a settled await keeps its value under Within/Before and cancellation — fix/1302-settled-value, local (2026-12-04)

Worktree okkama-work/p-0730-1302 from release/073 d33522975; targets okkama-work/t-0730-1302 (dev), t-0730-1302-rel
(release), t-0730-1302-probe (the #1302 soak extension built from a `git archive` of fix/1290-1289-sdk b1e17ffed, and
the micro extension). Not pushed or merged. Fable's R1/R2 (decisions.md): `drivers.rs::consume` (a settled origin
wins over the timer), `drivers.rs::native_io` + `tasks.rs::cancel_requested` (a cancellation requested before
publication withdraws the result). Tests: std/testing/time.ok (ManualClock; async/timeout and async/channel cannot
import testing/time: module cycle through testing/check → diff) "an origin that settles with its timer wins over
Within and Before" (value; failure), "a channel receive that settles with its timer wins over Within", "an origin
still running when its timer settles is cancelled"; sparrow-core ext_async_tests
`ext_async_cancellation_before_publication_drops_the_job_without_complete` (on the future and on the awaiting task:
complete 0, drop 1, Cancelled) and `ext_async_cancellation_after_publication_keeps_the_value` (complete 1, drop after
it). Mutants caught: R1 off (2 std tests), R2 off, `cancel_requested` without the waiter walk (task case). Green:
testing/time, async/timeout, async/channel on sparrow, passes-off, gc-stress, interp and OKKAMA_VERIFY_OWNERSHIP=1;
t/lang 27 files × 4 configs + Full; sparrow-core lib selection/tasks/drivers/ext_async, future_outcomes (50),
tweed_ownership (44); Bible ch. 20 examples. Soak (#1302's 400-pull probe, SDK give-back): base 2 of 3 Within runs lose
one published value; fixed 12 + 12 runs (Within, cancel) 400/400, none published but not received. Quick local micro
(release build, A B B A ×3, n=10⁵): async cells within their spreads (ext-async +1.8 % at 12 %). Bible 20.7 EN/RU:
time wins only over an origin that has not settled (md rebuilt; HTML/PDF at release). Finding #1304 (Hotfixes TBD):
a committed channel receive is lost under task cancellation (plain, selection, buffered) and a plain receive
committed by a timer under Within.

## #1297–#1299 (ClickHouse findings) — fix/1297-1299-std, local (2026-12-04)

Worktree okkama-work/p-0730-1297 from release/073 7458e5548; targets okkama-work/t-0730-1297 (dev),
t-0730-1297-rel (release), Docker volume okkama-gate-target-p-0730-1297 (Linux release for the loopback repro;
remove with the worktree). Not pushed or merged; one commit per ticket.
#1298 (43ce40d01): net/failure overview → checked `okkama` fence (doctest compiles it; the old 4-field pattern fails
it); a scan of `Enum.variant(…)` in std comments vs declarations found only that one (+ smtp prose).
#1297 (48de535ac, docs only): loopback repro in Docker, body_bytes 1 MiB, 3 MiB answers: gzip →
CompressionLimitExceeded; identity chunked → Http1LimitExceeded after 1048576 bytes; identity Content-Length →
Http1LimitExceeded at the head. So the limit is cumulative for every body (contract), not only compressed ones (the
issue's "uncompressed reads to the end" does not hold on 0.7.3 HTTP/1.1). Behaviour options wait for the owner.
#1299: native x509 refusals carry the rule (`invalid_chain: the leaf has no authorityKeyIdentifier …`), shown under
"Caused by" (since #1712 in `CertificateError.invalid_chain(rule)`); std/crypto/x509.ok documents the strict profile. Fixtures
okkama-runtime-core/tests/x509-search/strict (gen.sh). Tests: x509 `a_strict_refusal_names_the_rule_it_broke`
(+ 5 module tests), trust.ok `a verifier's code is read …`; conformance L12.x509-path-search-budget output identical.
Mutants caught: AKI check off, plain message, no prefix parsing. Verification policy unchanged (owner).

## #1296: `fmt` keeps `case _ { … }` — fix/1296-fmt-case-remainder, local (2026-12-04)

Worktree okkama-work/p-0730-1296 from release/073 97b182b72; targets okkama-work/t-0730-1296 (dev) and
t-0730-1296-rel (release). Not pushed or merged. Parser sets `MatchBody.else_case` for `case _`; syntax/format.rs
`match_body` prints `case _ ` or `else ` by it (`keyword_before` finds the keyword for comments). Unit tests in
syntax/format/tests.rs (block, compact, else, nested, comments, only a remainder; idempotence by `fmt`), cli test
`fmt_keeps_a_case_remainder_block` (check 0/1, output); mutant (always `else`) caught by 3 tests.
Release build: `fmt --check` std 505/505 clean; examples 79 clean, 264 diff; t/ 32 clean, 34 diff; no formatter
errors. `fmt` output over all 914 files is byte-identical to release/073 97b182b72 (no corpus file uses `case _ {`);
the issue's repro: base rc 1 (token error), fixed rc 0.

## #1294: a default naming a generic object's type parameter — fix/1294-generic-default, local (2026-12-04)

Worktree okkama-work/p-0730-1294 from release/073 97b182b72; target okkama-work/t-0730-1294 (dev). Not pushed or
merged. Cause: `param_default` re-checked a default at the call with `generics` emptied, so `Maybe<T>` became an
error type whose errors were dropped (reported at the declaration only) → `internal compiler error: type <error>
reached lowering`. Fix in analysis/check (call.rs `param_default`/`DefaultRef::env`/closure, mod.rs `bound` +
`resolve_type`, stmt/variants/expr use it); decisions.md has the shape. Tests: analysis
`defaults_name_the_declaring_objects_type_parameters`, `an_ill_typed_generic_default_is_reported_at_its_declaration`,
lowering_generics `defaults_naming_type_parameters_lower_per_specialization`; t/lang/generic-defaults.ok 27 checks on
sparrow, sparrow-passes-off, sparrow-gc-stress, sparrow-interp, plain and with OKKAMA_VERIFY_OWNERSHIP=1; check, fmt,
LSP stdio smoke clean. Mutants caught: scope left empty (ICE back), no substitution, closure without the scope.
Book 11.4 EN/RU, Bible 13.2 EN/RU (md rebuilt; HTML/PDF at release), CHANGELOG [0.7.3] Fixed.
Fable's review (second commit): closure registry module (must-fix), call-site diagnostic deferred to the end of the
bodies (should-fix), Bible 17 "default type arguments" (nit). New tests: lowering_generics
`a_default_closure_resolves_types_in_its_declaring_module` (two modules), analysis
`a_default_that_fails_only_at_a_call_is_reported_there`; t/support/shelf.ok + 5 checks in generic-defaults.ok (32);
Fable's probes v1–v7, y, a3, k1–k3, r1 pass under Full (k1/k2 their own key error). Mutants caught: registry module
not set, failure not recorded, failure said despite other errors.

## #1292: `Expect: 100-continue` without a 100 — docs fixed (fix/1292-continue-docs), behaviour change parked (2026-12-04)

Worktree okkama-work/p-0730-cont-b from release/073 9cb7f4233; not pushed or merged. Fable's probe: no 100 within
`continue_wait` → `exchange` throws TimedOut, closes the session, never sends the body; the module header said the
body goes after the wait, the okkama-docs contract (docs/std/http1-continue.md) and the Book say TimedOut. Ruling
(decisions.md): 0.7.3 ships the documentation fix (http1_continue header and `reading` comment, the `continue_wait`
constructor comment in http1_session, Bible std-index json + md; HTML/PDF at release); CHANGELOG [0.7.3] Fixed.
Option A (send the body after the wait, as curl/Go do) is ready on fix/continue-wait 592bc66c7 (worktree
okkama-work/p-0730-cont, Docker volume okkama-gate-target-p-0730-cont kept for a rerun): `Http1ContinueState.answered`
replaces `reading`, session tests (no 100, 100, 417, deadline), client loopback test, 4 mutants caught, devtrace
clean, micro http1-request-progress moved to `answered`; it waits for the owner and needs the contract and the Book.

## #1291: an HTTP/2 client request no longer keeps its body — fix/1291-h2-root-leak, local (2026-12-04)

Worktree okkama-work/p-0730-1291 from release/073 9cb7f4233; Docker volume okkama-gate-target-p-0730-1291 (a
v0.7.2 build for comparison was made and removed). Not pushed or merged. Fable's ruling
(decisions.md): the response body keeps the stream's holding, the EOF read and the head-only prime await it once
released, holding and entry keep the request in an Atomic emptied at release/close. Client h2c 4 MiB PUTs N=4/16/32:
251/355/528 → 241/252/248 MiB; unread responses N=8/32: 298/539 → 260/262 MiB. Tests: http2_session (in-memory peer
answering after the request ends: read to end, head-only, abandoned ×8 across both answers, dropped connection ×4);
cli `an_http2_stream_that_ends_leaves_nothing_to_the_root`, `an_abandoned_http2_response_keeps_no_request_body`
(devtrace `root reaches bytes at shutdown`, new). Mutants caught: EOF settle, release not emptying, entry close not
emptying, body not keeping the holding; the prime settle survives (the FIFO scheduler finishes the holding first; kept
for determinism per the ruling). Module tests http2_session, http2_server, http2_tls, http2_settings, client, server,
client_protocols, web/testing green; http2_session/client/server/http2_server with OKKAMA_VERIFY_OWNERSHIP=1.
Fable's review of 5d5ae25da: must-fix (writer stops on `stopped` before the body; test "an entry closed as its head
goes out settles quietly", failed with Http2SessionClosed before) and should-fix (`Http2ExchangeCleanup` settles a
released holding; test "a request timed out before its head leaves nothing behind": 6 → 0 detaches, module 12 → 8)
done; both mutants caught.
Residue (owner's decision, #1291; long-standing: v0.7.2 built from its tag shows the same per connection,
~390/405 KB h1/h2 both sides, and 10 → 5 KB per h2 request): abandoned responses, server streams, connections. #1293 filed
(HTTP/2 PUT ~14× slower than HTTP/1.1; unchanged by this fix: 32 × 4 MiB 21.7 s).

## #1280 + #1288: `run -t` order, spawn's bound form — fix/1280-1288-cli-docs, local (2026-12-04)

Worktree okkama-work/p-0730-1280 from release/073 f0072ecaf; target okkama-work/t-0730-1280 (dev). Not pushed or
merged; one commit per ticket. #1280: `run -t` refuses any argument after its files with a usage error naming the
order (`main.rs::after_test_files`), help says options go before FILE; agents language.md §8 and workflow.md fixed.
Test cli `a_test_run_refuses_arguments_after_its_files` (both orders, `--`, missing .ok, plain word, no -t, help);
mutant (refusal off) caught. #1288: the spawn diagnostic adds "bind it first: `let run is async () is void =
batch.run; spawn run();`"; analysis test `spawn_of_an_existing_objects_action_shows_the_bound_form` (refused and
accepted, async and worker), mutant (old text) caught; language.md 3.10 (+ okkama,run example), style 7.2, Bible
20.4 EN/RU + example 20-started (docs/OkkamaBible/examples and examples/bible), md rebuilt (HTML/PDF at release).
Accepting `spawn local.action()` itself awaits the owner (#1288).

## #1271: an HTTP/1.1 client request no longer keeps its body — fix/1271-client-body-memory, local (2026-12-04)

Worktree okkama-work/p-0730-1271 from release/073 f0072ecaf; Linux gate-profile okkama in Docker volume
okkama-gate-target-p-0730-1271 (cloned from p-0730-1269's). Not pushed or merged. Cause: `Http1SessionLease` made its
write and head-read FutureGroups as constructor locals kept only in Atomics, so both were orphans; each request's
write (head + body bytes as its input) and head read went to the root until exit. Fix in std/http/http1_session.ok
(the exchange binds both groups). Repro (Python sink, 8 MiB PUTs, Docker RSS): N=1/4/16/32 278/278/386/607 →
279/273/277/277 MiB; fresh client per request 295→581 (4→32) before, 298→303 after; pieced body 304→582 before,
303→309 after; 1 MiB × 32/256 pieced 227/607 → 219/223. Test http1_session "an exchange releases its request's write
when it ends (#1271)" (fails with the old lease: mutant checked). Narrow: http1_session, client, connection,
http1_continue, server, proxy, redirect, retry, websocket_client, client_request, transport_observation,
http1_message_writing, web/testing green; http1_session/client/http1_continue and the repro with
OKKAMA_VERIFY_OWNERSHIP=1. Finding #1291 (Hotfixes TBD): HTTP/2 client still leaves `Http2StreamHolding.run` to the
root per request (4 MiB × 4/16/32: 245/367/526 MiB); server per stream and per connection.
Fable accepted a41f8a2a3 (no must-fix). Should-fix tests: cli `an_http1_exchange_leaves_nothing_to_the_root` (runs
http1_session.ok under OKKAMA_DEV=runtime, no "future detached to the root"; its transport now waits in reads and
writes, so both groups get running Futures) and `devtrace_counts_futures_left_to_the_root` (an orphan group: counter by
function and `root entries at shutdown`, 1 each). Mutants: writes group orphaned, heads group orphaned: both caught.

## #1268: a Surrounding learns the matched route's template — fix/1268-web-route, local (2026-12-04)

Worktree okkama-work/p-0730-1268 from release/073 ea8bf5be1; target okkama-work/t-0730-1268 (release). Not pushed or
merged. Per Fable's ruling (decisions.md): `web/request.WebRoute` (template/fallback), `WebRequest.route()`, optional
`route:` in the constructor; web/routing fixes the template at construction (MethodRoute, Files, WebSocket →
WebEndpoint/WebSocketEndpoint; fallback endpoint → fallback) and LinkScope carries it; http/routing, AccessLog,
app.ok, web/testing untouched. Tests: web/routing 13/13 (4 new + the Files test traces the route), web/request (hand-built
request), reply/around green; examples/web, app.ok, testing.ok check clean. Mutants caught: MethodRoute without prefix,
LinkScope without the route, WebEndpoint without the route, fallback given a template, WebSocketEndpoint without the
route. Inventory written (`conformance/tools/inventory_std.py --check` current); Bible 24.7 EN/RU paragraph, md
rebuilt (HTML/PDF at release); CHANGELOG [0.7.3] Added. Lint: `route()` is an `accessor` note by the ruling's shape.

## #1267: an index or a key fallback may throw — fix/1267-index-else-throw, local (2026-12-04)

Worktree okkama-work/p-0730-1267 from release/073 ea8bf5be1; targets okkama-work/t-0730-1267 (release) and
t-0730-1267-dev. Not pushed or merged. f22ff1588: `Parser::value_or_throw` (syntax/parser/expr.rs) is the right side of
the general fallback, the index fallback and a compact match case; check and lowering unchanged (decisions.md).
Narrow tests green: parser_expressions `an_index_fallback_may_throw_or_panic` (and the whole file, 41), analysis
`an_index_fallback_that_throws_has_the_elements_type`, lib `an_index_fallback_that_throws` (formatter round trip, IDE
inspection), parser_robustness/analysis neighbours of the compact match; t/lang/index-else-throw.ok 24 checks on
sparrow, sparrow-passes-off, sparrow-gc-stress, sparrow-interp, plain and with OKKAMA_VERIFY_OWNERSHIP=1; `okkama fmt
--check`, `check`, `lint` (no unused) and an LSP stdio smoke (hover, symbols, formatting) clean. Mutant (index fallback
back to `expression()`): parser, analysis, formatter and IDE tests fail. Docs: Book 11.5, Bible 7.4 + grammar appendix
(EN, RU; md/HTML/PDF rebuilt with this tree's okkama), CHANGELOG [0.7.3] Fixed. Waiting: Wave CI, merge into release/073.

## #1270: request log status = wire status — fix/1270-log-status, local (2026-12-04); merge waits for the owner

Worktree okkama-work/p-0730-1270 from fix/1269-test-client-500 (ec73110d5); binary: the #1269 Docker volume (same
Rust tree). Not pushed or merged. Tables `Http1FailureStatus`/`Http2FailureStatus` in http/internal/failure_response
(used by HttpServer.run(), http2_server, RequestLog, AccessLog); decisions.md has the ruling. Tests: failure_response
2/2 (table by phase), web/app 12/12 (new: a real HTTP/1.1 and an HTTPS HTTP/2 server, seven error kinds each, the
log's status token == the wire status, error level, cause; the 409 test now 500 at error), web/around 5/5 (AccessLog
writes 503 for TimedOut), request_log 3/3, testing 7/7, http/server 12/12, http2_server 7/7. Mutants 9/9 caught
(run's 408, the log's 408, HTTP/2 table ignored by log or server, the log's literal 500, AccessLog's 500, two table
arms, the old Exception arm). Bible 24.7 EN/RU, build.py, `--check` 252 rc 0. Inventory title updated.
Fable accepted 220c909a6; should-fixes in the next commit: a network-free test of `RequestLog.status` (seven kinds ×
HTTP/1.0, 1.1, 2; mutants on the 408 arm, the phase literal and the version switch caught), the HTTP/2 stream fault
documented with the cancelled handler, issue #1281 (the server should report what it wrote; owner's decision).
Owner approved #1270 for 0.7.3 (version must be the connection's): pins added — version.ok, http1_head.ok and a
loopback server test (seven non-1.x heads → 400, handler never called; h2c offer handled as HTTP/1.1), web/app's
handled 409 rows (thrown and replied → 409 at info, no cause). Mutant: ParsedHttp1Version accepting HTTP/2.0 as
HTTP/1.1 fails all three; as http_2 the head's own check still refuses it (version.ok fails).

## #1269: WebTestClient answers a failure as HttpServer — fix/1269-test-client-500, local (2026-12-04)

Worktree okkama-work/p-0730-1269 from release/073 ea8bf5be1; Linux gate-profile okkama in Docker volume
okkama-gate-target-p-0730-1269 (std tests with loopback servers run there, `--network none`). Not pushed or merged.
New internal module std/http/internal/failure_response.ok (`FailureResponse`), used by http/server (handling catch
and `failure_response`) and web/testing; the client's catch set mirrors the server's (ruling in decisions.md).
Tests: web/testing 7/7 (three new: 500 + HEAD + problem reply + an around sees the error; the five rethrown; a real
HttpServer over loopback against the test client), web/app 11/11 (four tests rewritten to the 500 + log record),
http/server and failure_response green. Mutants caught (8): client builds its own 500, stops catching, catches each
of the five; server builds its own 500. Bible 24 EN/RU (TimedOut → 503; arounds see the error; 24.10), build.py,
`--check` 252 examples rc 0 (in Docker, OKKAMA_BIBLE_RUNNER=env); HTML/PDF not rebuilt. Book EN/RU one clause.
Inventory: +STD.HTTP.INTERNAL.FAILURE_RESPONSE. Finding #1270 (Hotfixes TBD): the request log's status differs from
the wire for an escaped Exception (409 vs 500) and for TimedOut and the other four (500 vs 503/400/408/413).

## #1221: `okkama check` validates literal Regex patterns — feature/1221-regex-check, local (2026-12-03)

Worktree okkama-work/p-0730-1221 from release/073 ce097aac4; targets okkama-work/t-0730-1221. Not pushed or merged.
Commits: 504a0f56e (the dialect's front half moves to `okkama_runtime_core::regex_dialect`, recorded differential
test `sparrow-core/src/host/native_regex_dialect.txt`, 113 patterns × verbose on/off), then the check
(`okkama-compiler/src/commands/regex.rs`, hook `lowering::check_linked_inspected`, `lexer::string_scalars`).
Narrow tests green: sparrow-core `native_regex` 14, okkama-compiler `commands::regex` 9 + `string_scalars` 2,
okkama-wasm `check_warns_about_an_invalid_regex_literal`, okkama-cli `--test cli check_warns_about_an_invalid_literal_regex_pattern`;
`cargo check -p okkama-wasm --target wasm32-unknown-unknown` clean. Mutants: 15 caught (see the commits); the two arity
guards (`let [argument]`, the one-`string`-parameter shape) survive alone and are caught together. New warnings in
the corpora (by design, exit 0): std/regex/pattern.ok:571 (its test builds `Regex("a(b")`) and
examples/bible/06-patterns.ok:29 (shows the catch). Fable accepted 504a0f56e and 8bceb0b2f (no must-fix); follow-up commit: check's warnings sorted by
(file, position), and a default value written in another file is scanned as that file's (claimed, so the call's body
does not rescan it) and checked only when that file is checked. Waiting: Wave CI, merge into release/073.

## #1195 lint `accessor` (2026-12-03): committed on feature/1195-accessor-lint, not merged or pushed

Worktree okkama-work/p-0730-1195 from release/073 (ce097aac4); targets t-0730-1195 (dev) and t-0730-1195-rel.
`ide/lint.rs` `Linter::accessor`; rule and exclusions in decisions.md. Tests: ide `lint_reports_accessors`,
`lint_accepts_actions_that_are_not_accessors` (the examples must compile), cli `lint_reports_an_accessor_on_its_name`
and the help page; 12 mutants (each exclusion, the field check, the coercion, the one-statement shape, the warn)
caught. Scan with the release build (t/ with OKKAMA_IMPORT_DIRS=t/support): std 778 findings in 189 files, examples
83 in 51 (all examples/bible), t/ 28 in 18; every finding checked against the text (body is the field alone, span on
the name): 0 mismatches. Unflagged textual getters are hidden objects (541 in std), role answers (117) and
`string()` (34 in std). Style guide: only its Avoid examples are reported (1.2, 1.3, 1.5, 2.2); language.md has 3
good examples reported (Money.amount, Pair.key, Tag.label); rewritten after Fable's review (M2: Money tells another
Money `raised`/`ranking`, since neither a hidden action nor a field of another Money can be read; Pair answers
`entry()`; Tag gives `string()`), docs/agents/check.py 33/33, no `accessor` in language.md. Fable accepted the rule
and both exclusions; the `string()` test is one predicate, `registry::converts_to_text`, shared with
`check::call::textual`. M1 (owner, 2026-12-04, option a): `accessor` is a `note` (Information in the LSP, exit
status 0 when only notes are found); tests cli accessor (both exit directions), lsp_shows_an_accessor_note_as_information,
ide severities, wasm severity word; 4 mutants (exit rule twice, LSP mapping, note vs warning) caught. Docs: style.md 1.2 (lint, review) and 12, Book 28.3 EN/RU,
workflow.md 3, LINT_HELP, vscode-okkama README; CHANGELOG [Unreleased]. The #1195 `accessor` box is ticked by the
coordinator, not by me.

## 0.7.2 released; 0.7.3 opened (2026-12-03)

Owner's explicit permission («Тогда выпускай релиз», «Тег пушить можно»). PR #1255 merged = 95aceb8e3 (tree identical to
the checked candidate 5dc34fced); new annotated tag v0.7.2 (bb41d8d0c → 95aceb8e3); tagged Packages 47159542833 green
on the first attempt (builds, gate, Publish); https://github.com/Okkama-lang/okkama/releases/tag/v0.7.2 Latest, 20
assets, anonymous download + SHA-256 of all 10 checksummed assets OK, published macOS arm64 and Linux x86_64 archives
install and run. Gate std 399 modules, 1 known failure (std/locale/collation.ok, no pinned ICU 76.1 in CI; patch
fix/collation-pinned-icu 33c371364 awaits the owner). #1224, #1252 closed; milestone 0.7.2 closed (7/7).
develop not updated by this release (not requested). Side branches, not merged or pushed: #1237 image
(feature/1237-runtime-image 7e69ecbb2, smoked OCI archive okkama-work/images/1237), #1238 Rust SDK
(feature/1238-ext-sdk d208221d1; GPL-3.0-only for extension authors is the owner's call).
release/073 (local, from main 95aceb8e3, worktree okkama-work/p-0730): 0.7.3 = unstable release of the line; its
scope is not agreed yet (no milestone) — nothing is published.

## release/072 (0.7.2, stabilization #1224): #1250/#1253, #1254, the #1249/#1251 wave and #1252 merged locally (2026-12-03)

Merged: aa710fb47 (#1250 packets, #1253), d4b9886b4 (#1254), then the wave fix/1249-1251-wave (072d1090a; L07
change 30565c55e under D2, diff checked against the ruling by the coordinator). Then #1252 (lent values to
spawn/group children; D3 keeps §20.9; Fable accepted after one rework, k3 forms added in bdc57e058). Not pushed; no merge to main, tag or
publication without the owner's permission.
Checks on 2ec4feaaa: tweed_ownership under Full 42/42; 12 ownership t files (205 checks) green on 4 configs, under
Full and at SPARROW_CORE_PACKET_MIN=1; L07 run cases 67/67 with and without Full; examples/bible 248/248.
Candidate (release commit "Release 0.7.2"): version 0.7.2 (06d9be787), CHANGELOG [0.7.2] (afcd94c5f), #1252 merged
(d2c3f42c8); the Bible's std index, HTML and PDF (EN, RU) rebuilt with okkama 0.7.2, `build.py --check` rc 0,
examples/bible 248/248; 13 ownership t files (218 checks) on 4 configs and under Full; L07 67/67 under Full. Next:
push release/072 + wave/072-1, Miri and Packages (with gate) dispatched on the same SHA, PR to main without merge,
smoke of the Packages artifacts (macOS arm64, Linux x86_64). No manual full Fuzz; no merge/tag/publication.
First candidate 428676a2a (PR #1255): CI, Wave and the gate red on future_outcomes'
accepted_connection_survives_peer_start_and_dispatch, a #1252 regression (a running child sent to the root took the
Futures its own groups held); Audit, Miri green. Fixed on fix/1252-own-frame (ff1cf19c7, b5bf2ba6f after Fable's
must-fix, 5503973f5 for m2/m2c — a Future is a lent value too, pre-existing since d4b9886b4, fixed per the owner's
rule — and 6933b7de5 for Fable's should-fix), Fable accepted; fast-forwarded into release/072. The ICU patch for
std/locale/collation.ok (fix/collation-pinned-icu, 33c371364) waits for the owner's decision and is not merged: the
collation test stays a known failure of the environment (no pinned ICU in CI/gate).

## #1252 regression (0.7.2): a Future a group holds stays with its group on the root path — fix/1252-own-frame (2026-12-03)

CI on candidate 428676a2a failed `future_outcomes ... accepted_connection_survives_peer_start_and_dispatch`. A running
task rehomed to the root at its group's close took everything it reached of the closing block to the root, including
a Future it had registered in its own group; that group no longer settled it at the task's body end, so its value
lived to program end. Fix (ff1cf19c7, branch fix/1252-own-frame from 428676a2a, worktree okkama-work/p-0720-1252b,
targets t-0720-1252b, t-0720-1252b-test): the root path and the handover cascade skip Futures a group holds; the group
path (#914) is unchanged. t/lang/lent-to-children.ok check 5 (the peer shape; fails on the #1252 binary), mutants
grouped-futures-taken (check 5) and all-futures-kept (check 6) caught. Under Full: future_outcomes 50/50,
lowering_ownership 30/30, tweed_ownership 44/44; t/lang+base+op 63 files/900 checks on 4 configs green on release and
Full release; debug Full: only reduce-chains gc-stress over the 60 s limit, the same on the pre-fix trial binary
(97 vs 98 s, passes at --timeout 300). Fable's probes k1/k2/k3/c2 identical to #1252. Not pushed.
Fable's review (must-fix): skipping alone reopened a use-after-destroy (probe m1 `outer group`). Second commit: the
skipped Future is pinned with the survivor's holder; `hand_to_pin_holder` drops a lent pin when the frame running the
close (`running.last()`, which covers the synchronous `region.leave` the peer's group closes by) is the survivor
itself, and honours it otherwise. lent-to-children 16 checks: 6 "outer scope's group" (fails on ff1cf19c7), 7 "same
scope". Mutants: rev ff1cf19c7, skip-not-pinned (check 6), own-close-honoured, grouped-futures-taken (check 5) caught;
all-futures-kept now equivalent (pinned and handed over, as moved). Same runs green (future_outcomes 50, lowering 30,
tweed 44 under Full; t 63 files/902 checks; debug: the same reduce-chains timeout). Fable accepted b5bf2ba6f.
m2 (a use-after-destroy since before #1252: a Future another owner keeps, grouped or not, lent to a spawned child):
fixed in this release by the owner's rule, third commit: `lend` pins every Future the walk passed that another region
keeps (not `own`). lent-to-children 20 checks (the three m2 forms fail on b5bf2ba6f; a fresh task owned by a passed
task still ends with it). Mutants: rev b5bf2ba6f, frames-not-pinned, frames-own-pinned, own-close-honoured,
grouped-futures-taken caught.

## Wave #1249 + #1251 (0.7.2): step-owned reduce, fresh values read in place — merged into release/072 (2026-12-03)

Worktree okkama-work/p-0720-1251, branch fix/1249-1251-wave from release/072 aa710fb47 (#1250 packets, #1253).
Targets: okkama-work/t-0720-1251 (release cfg; `base-aa7/okkama` = aa710fb47) and t-0720-1251-test (Full).
Commits:
- b7204fb34 — #1251 cherry-picked;
- 67d42da82 — step-owned reduce;
- 42cfe496d — defer-direct 1–6, owner's ruling;
- 4858b5390 — Bible §11.5 EN/RU;
- the records.

Owner's rulings 2026-12-03 (D1 per Bible 11.11, D2, §11.5 one rule for fresh direct arguments) are in
decisions.md.

Checks:
- 17 ownership t files (281 checks) green on 4 configs, under Full and at SPARROW_CORE_PACKET_MIN=1.
- lowering_ownership, statics, tweed_ownership and sparrow_variants green under Full.
- L07 75/75 (with Full).
- examples/bible/check.py 248/248; docs/OkkamaBible/build.py --check 252 checked. 11-rotation matches again.
- Fable's probes a1–a8 and c3 green under Full.

SPB against aa710fb47: 1034 identical, 90 differ, 71 fail on both. 99 std functions differ, only in region
operations:
- an adopt of a read-in-place temporary (~58);
- a cursor item adopted by its step (11);
- a functional operation's own region (~29);
- HttpServerState.remove: step region and transfer.

Micro A/B (75 cells, 5 alternating pairs): median +0.1 %, none beyond its spread. http1-body-writing-output was
+2.5 % on its rerun (spread 3 %). Chains: 17 walk steps a link; 40k links 0.05 s (variant), 0.08 s (`Maybe`).

Fable's review: M1 fixed (eed6fd781: a temporary cursor/batch source belongs to the operation), defer-direct 7–9
(60b4a0154), L07 traversal.early-exits map/find rows (30565c55e, D2; diff checked against the ruling), test c
(`latest`, `twice`) and the temporary-list rows added.

HTML/PDF of the Bible not rebuilt (Docker; at the release). No push.

## #1254 (0.7.2): a large packet frontier is skipped — merged into release/072 as d4b9886b4 (2026-12-03)

## #1252 (0.7.2): a value lent to a child task is kept while the child can read it — merged into release/072 (2026-12-03)

**Rework after Fable's review:** M1 (not pinning what other Futures the walk passes own: k1 `nested` as on base), M2
(closed-Future release twin), pinning-steps bound test, packet-dissolve note; 9bfb7acf2. 11 mutants caught; 61 t files ×
4 configs on release, non-release and debug (rebuilt after the last edit) green; probes c2/k1/k2 differ from base only
where a lent value now outlives its owner. Trial merge redone (1d5823a52 on trial/1252-on-072): only state.md
conflicted; 63 t files × 4 configs under Full, tweed_ownership 44, lib failures 61 green.

Worktree okkama-work/p-0720-1252, branch fix/1252-lent-pins from d4b9886b4 (release/072 with #1254); targets
t-0720-1252 (release cfg; `base/okkama` = d4b9886b4) and t-0720-1252-test (Full, debug). Design in decisions.md
(D3 keeps Bible §20.9; lent pins, `lent.rs`). t/lang/lent-to-children.ok 10 checks (8 fail on d4b9886b4), 61 t files
× 4 configs on three binaries green, Full suites green, pins test, 9 mutants caught. Micro A/B: lang median +0.0 %
(−8.2…+7.2; event-many-waiters +7.2 % first, +1.5/+2.0 % on repeat), http +0.2 %, keep_8000 ±0. Differential (Docker, base d4b9886b4,
1281 programs × 4 configs, thresholds 8 and 1): packets off == on everywhere; against base only t/lang/lent-to-children.ok
differs (the fix); L07 67/67 on base, release, threshold 1, GC stress and Full. Trial merge into release/072 (982bd8b0f, worktree
p-0720-1252-trial, branch trial/1252-on-072, not for merging): conflicts only in CHANGELOG.md (adjacent entries) and
tweed_ownership.rs (tests appended at the same place; resolved by taking release/072's file and appending #1252's
test); failures.rs merged cleanly. On the trial: 63 t files × 4 configs under Full on release and non-release binaries,
tweed_ownership 43, lowering_ownership 30, lib failures 60, all green. No push.

## #1254 (0.7.2): a large packet frontier is skipped — committed locally, not merged (2026-12-03)

Worktree okkama-work/p-0720-1254, branch fix/1254-frontier from aa710fb47 (release/072 with #1250/#1253); targets
t-0720-1254 (release cfg; `base/okkama` = aa710fb47) and t-0720-1254-test (Full, debug). Design in decisions.md
(seal epochs, `fowners`, `cmax`). Chain of links each borrowing a distinct outer resource: 500/1000/2000/4000 links
0.5 M/2 M/8 M/— → 5 k/10 k/20 k/40 k walk steps (2 000 links 102 → 37 ms); the eight #1250 shapes unchanged or
better (fold 34 k → 28 k at 2 000). Twins 30 (10 new), 28 mutants caught, tweed_ownership walk-step bound on the
Okkama shape. Micro A/B (5 pairs): lang median −0.1 % (−6.2…+4.0), http +0.3 % (−2.2…+2.2), keep_8000 −1.1 %, e1/e2
±3 %. Full suites, t/ 60 files × 4 configs on three binaries green. Differential (Docker, base aa710fb47, 1280 programs × 4 configs, thresholds 8 and 1): all identical, base
included; L07 67/67 on base, release, threshold 1, GC stress and Full. No push. Next: #1252 after Fable's review.

## #1250 (0.7.2): kept packets — chains built by recursion are linear; committed locally, not merged (2026-12-03)

**Second review (2026-12-03):** M1, M2, oldest, equivalence closed by Fable; #1253 completed for kept values the scope
only tracks (`protect_kept`, 76e0cccfe; d3 probe; t file 11 checks; twins incl. 730c4cc2c). 18 runtime mutants caught.
Re-run on the final tree: Full suites, t/ 60 files × 4 configs on the release, non-release release and debug
binaries, L07 67/67, differential (1280 programs, 4 configs, thresholds 8 and 1): off == on everywhere; only the
#1253 test differs from base, by design.

**Rework after Fable's review (2026-12-03):** #1253 (0.7.1 defect: a close freed kept values before older destroys;
fixed, 80a0736ea, t/lang/kept-while-destroying.ok 9 checks failing on 0.7.1), M1 (kept through a dissolve) and M2
(smaller-side scans) fixed, the region's cached oldest refreshed, the split rule retired (moot after #1253);
8be91c3b6, a129cef37. The #1249 step-owned reduce shape (adopt → transfer → leave keep) is linear (twin test).
#1254 filed (Backlog: large frontier). Twins 19 tests, 16 runtime mutants + the JIT one caught. e1/e2 (20 000
chains of 8, caged): 2.58 → 1.24 s and 4.94 → 1.25 s (base → fix). Micro A/B on the reworked binary: lang median
+0.1 % (−7.6…+6.9, cells above +4 % within their spreads; cancel-async-cleanup steadily +5 %), http +0.2 %
(−1.9…+1.8), keep_8000 +2.7 %, e1-5000/e2-5000 −54 %/−65 %. Differential (1280 programs, 4 configs, thresholds 8 and 1): packets off == on everywhere; against base only
t/lang/kept-while-destroying.ok differs (the #1253 fix, by design). L07 67/67 on base, release, threshold 1, GC
stress and Full.

Worktree okkama-work/p-0720-1250, branch fix/1250-packets from b4622cabd (release/072 with #1249); targets
okkama-work/t-0720-1250 (release cfg; `base/okkama` = b4622cabd) and t-0720-1250-test (no release cfg, Full).
Design Fable's, built with one deviation (a frontier instead of the fmax seal; decisions.md). Runtime only:
`sparrow-core/src/packets.rs` (child of `failures`), `failures.rs`, the ephemerons in `runtime.rs`.

Recursion chain (macOS, release cfg, caged while Docker built; walk steps): 1k/2k/4k/8k links base 1.9/7.0/29/117 s
(12 M/48 M/192 M/768 M steps) → 0.7/0.2/0.3/0.3 s with the cage's own start-up (8 k/16 k/32 k/64 k steps); uncaged
2 000 links 1.68 → 0.01 s. Seven shapes linear (tweed_ownership): 8–34 steps per link at 2 000.

Micro A/B (local, base vs final, 5 alternating pairs, N ≤ 10⁵): 66 lang cells median +0.2 % (−6.0…+12.4; above
+4 % only cells with spreads 6–27 %: event-wake, method-call, spawn, event-many-waiters, cancel-async-cleanup),
20 http cells median −0.2 % (−1.4…+2.7). keep_8000 (64 M walk steps, no packet) 527 → 539 ms (+2.3 %, 6 pairs on the
final binary): the walk's per-step packet checks; the first build was +6.7 %, cut by #[cold] branches and a
once-per-walk `measure`. Remaining tax left for the owner (no over-tuning).

Tests: sparrow-core `packet_tests` (15; each runs packets on and off and compares owners, region holdings and the
destroy trace after every step), 13 mutants caught (frontier, walk dissolve, settle dissolve, split, set_owner guard,
held members, pin guard, drain expand, outcome whole, listing prefix, absorb listing, kept member, ephemeron);
tweed_ownership `a_chain_built_by_recursion_walks_each_link…` (fails with SPARROW_CORE_PACKETS=0: 32 M steps);
lib failures 45, region_payload, gc_layouts, lowering_ownership + statics + tweed_ownership + sparrow_variants
under Full, t/lang on 4 configs (release and Full binaries).

Differential (Docker, Linux builds of base b4622cabd and the final tree; scratchpad p1250/diff/differential.py):
1279 programs (t/ with t/gen, okkama-rs/examples, examples/bible, 866 conformance run cases), each with
SPARROW_CORE_PACKETS=0 and =1: stdout with the destroy trace interleaved (SPARROW_TRACE_DESTROY=/dev/stdout),
stderr and exit status. Configurations: release with trace (base too), release without trace (machine-code
ownership), GC stress, the non-release binary under OKKAMA_VERIFY_OWNERSHIP=1. All 1279 identical in all four, at
the default threshold and at SPARROW_CORE_PACKET_MIN=1 (the corpora form packets in 3 programs at 8, in 38
programs / 6 250 packets at 1). The stress run had found two differences (bible 11-resources, L12
return-defer-destroy-order): machine code skipped the pin of a static resource that came back as a packet member;
fixed (e02776b88, decisions.md). L07 run cases against their case.json: 67/67 on base, release, release at
threshold 1, GC stress at 1, Full at 1.

Commits: 66ce59726 (packets), ebba9e000 (cold branches), ca6be50fa (walk measure), 3aa2b361e
(SPARROW_CORE_PACKET_MIN), e02776b88 (machine-code pin), then the records. Not covered by a test: members a
destroy's code dissolves into the region whose destroy loop runs (`late`), a safety net. Docker volume
okkama-gate-target-p-0720-1250 kept for a rerun (remove with the worktree). No push.

## #1249 (0.7.2): a scalar `reduce` owns its accumulator — reworked after Fable's review, not merged (2026-12-03)

Worktree okkama-work/p-0720-1249, branch fix/1249-quadratic-adopt from v0.7.1 (52bf2cf52); targets
okkama-work/t-0720-1249 (release cfg; `base/okkama` = 52bf2cf52) and t-0720-1249-test (no release cfg, Full).
The first patch (e2d426c83) gave each step's value to the scope around. Fable rejected it: the result was no longer
fresh (a spawned task read destroyed resources), and the start was not owned. The rework is the design in
decisions.md: the reduce gets its own region, and the result leaves fresh. Fable's probes a1–a7: spawn, direct
arguments, sends and groups behave as on 0.7.1. Fixed: premature destroys of an accumulator passed to a call or
read by a step's defer, of cursor- or batch-made items, and the start's use after destroy. D1 timing: what the steps
drop dies when the reduce ends.

Before/after (macOS, release cfg, wall, 5k/10k/20k/40k):
- variant chain 0.99/3.89/15.8/>30 s → 0.04/0.04/0.05/0.07 s;
- `Maybe` chain 11.4/>30/>30/>30 s → 0.04/0.05/0.07/0.11 s;
- reversed fields 4.2/17.2/>30/>30 s → 0.04/0.05/0.06/0.10 s.

Walk steps: 31 per link (variant), 51 (`Maybe`); 1500 and 6000 per link before, at 500/2000 links.

Micro A/B (5 alternating pairs, local; bench/micro SPB identical): http cells −3.2…+1.0 %, keep_8000 488/488 ms,
lang cells within their spreads (map-reduce +4.4 % at spread 8 %).

SPB against 52bf2cf52: 1106 identical, 15 differ (4 functions: HttpServerState.remove, Store.new, Pool.named,
Runs.folded, plus the t file), 71 fail on both.

Tests:
- lowering_ownership `a_reduce_owns_its_accumulator_in_a_region_of_its_own`;
- tweed_ownership walk steps;
- t/lang/reduce-chains.ok (25 checks; 6 fail on 0.7.1).

Five mutants, each caught: step `adopt_into` (cursor/batch), no start adopt, no own region (direct/spawn/D1), no
step hand-over (walk test and 4 checks), no track collapse.

**#1251 not done:** the same wrapper for map/filter/builder reduce makes their elements free, and a call on an
element of a temporary result destroys it (`map().filter(r.number())`, `map()[0].number()`; 0.7.1 has this for
literals). Options are on the issue (comment 7365127866). Test program: scratchpad p1249/built-results-1251.ok.
Open: #1250 (recursion). No push.

## Release 0.7.0: published (2026-12-02)

**v0.7.0 = merge 32047a14b** (PR #1240 from release/070b, candidate a5ce92b58, tree identical). The tag was moved
from the unpublished first one (834e4521b on 020f09458; its Packages 46846186381 cancelled before the gate) by a
targeted `--force-with-lease` on that exact object, with the owner's permission; no release or package existed for
it. Packages 46898967737 (gate and Publish green) published "Okkama 0.7.0", Latest, 20 assets; downloaded
anonymously, every SHA-256 checked; macOS arm64 and Linux (ubuntu:22.04, no network) packages smoke-run. Checks on
a5ce92b58: CI, Audit, Wave 46883774854, Miri 46883774998, Packages 46883781743 (macOS arm64 runners refused three
times, green on the 4th attempt); the manual full Fuzz was taken out of 0.7.0 by the owner. develop = dfbe55fe6
(main merged; decisions.md kept both sides). #1201 closed by the owner with its numbers.

## #1245 (0.7.1): failure-path defers by scope identity — fixed locally, not merged (2026-12-03)

Worktree okkama-work/p-0710-1245, branch fix/1245-region-identity from 0df9163ff, release/071 9b0153609 (#1246)
merged in; targets okkama-work/t-0710-1245 (release; `base/okkama` = 9b0153609) and t-0710-1245-test (verify).
Fable's review: direct forms in a defer (reduce/map/filter/find/await outside a block) took a closed scope as home on
`next`; homes and tracking now skip `left` cleanups; t/lang/defer-direct.ok (18) and a lowering test cover them.
After the merge, against 9b0153609: SPB 1015 identical, 105 differ (2 t files, the same 99 std functions as before,
only region bookkeeping), 71 fail on both; keep_8000 491/492 ms, http cells −1.2…+0.4 % (noise).
Design in decisions.md. Tests: lowering_ownership (defer rebinds on both paths, a binding declared in a defer, a loop
left early in a failure-path defer, a bound await in a defer), tweed_ownership (failure-path keep, loop in a defer
on both paths), t/lang/defer-regions.ok (15, from Fable's positive programs and new ones); each mutation-checked.
SPB against 0df9163ff over bench/t/examples: 1014 identical, 104 differ (99 std functions; the same calls and
instructions, only region bookkeeping: 53 track a failure-path defer's temporary in the defer's scope instead of the
one around it, 46 also lose a region that only that track used), 71 fail on both. Perf base vs fixed: keep_8000
494/491 ms, six http cells −1.3…+1.0 % (noise). No push.

## #1243 (0.7.1): a rebound successor keeps what nested scopes owned — fixed locally, not merged (2026-12-03)

Worktree okkama-work/p-0710-1243, branch fix/1243-payload-lifetime from release/071 acb86179c; targets
okkama-work/t-0710-1243 (release, `--cfg okkama_release`; `base/okkama` = acb86179c) and t-0710-1243-test (no
release cfg, honours OKKAMA_VERIFY_OWNERSHIP). Rounds: 13d49bfbd/1900192b2/c0ea202b0; Fable's first review
8fcd660fb/e102ea992/9d28ea53e (chained transfers incl. constructor fields, closed regions skipped, builder guard,
JIT tests the source region first, docs: Bible 13.5 EN/RU, docs/agents/language.md, OIR-2 §3.3/§9.1 in okkama-docs,
uncommitted there); second review: the #1245 part taken out again (#1245 open), constructor-chain tests added.
Tests: lowering_ownership, tweed_ownership (payload, field/let, holder chain + defer, constructor chain),
t/lang/stored-payload.ok, kept-by-successor.ok, kept-chained.ok. Perf for the owner: keep_8000 (one resource in the
loop body) 341 → 482 ms, a walk of the growing keeper per iteration; http micro cells (local macOS release builds,
5 alternating pairs, ~1 s each) within noise: http1 cells calling Http1RequestStart.new −1.4…+0.2 %, cache/static
−1.5/+1.3 %, spreads 0.7–4.2 %; no micro cell calls HttpServerDeadline.new. Open: http redirect path not run locally; `return` inside a `defer`
overflows the compiler's stack (#1246). Merged into release/071 as 0df9163ff.

## Release 0.7.1 (release/071 from 32047a14b): #287 + #288 — implemented, reviewed, not pushed (2026-12-02)

Worktree okkama-work/p-0710 (feature/287-288-patterns, merged into release/071 locally); #288 built in
okkama-work/p-0710-288 by an Opus agent. **#287** recursive variants: 8ab6f6cd0 + Fable's review fixes 0f2a9e582
(size cap, all type parts walked, == only on comparable payloads). **#288** nested variant patterns per the approved
design: 560b4d796 (typed THIR Pat, analysis/patterns.rs usefulness + decision tree, lowering by the tree, old
desugaring removed), 81c7923f7 (guards refused by name), 536918763 (t/, 5 L05 cases), c21758216 (Bible, CHANGELOG),
review fixes 288690cb3/53e4181d2/21162e8a2 (flat matches outside the budget, shared subtrees, grouped bindings
refused, cascade fixed, t/lang/nested-patterns.ok, Book and docs/agents) and d37cab2b5 (a partial witness list
ends with "…"). Fable: two review rounds, no must-fix; 2,000 + 1,000 oracle-fuzzer seeds, SPB identity 1,067/1,067.
Checks: lib patterns 12, analysis 83, lowering_match 7, parser_statements 20, sparrow_variants 25, t/ 107 on 4
configs + Full verify, Bible 248/252 examples, SPB identity 1258 identical / 0 differ against 0f2a9e582.
**#1246** (owner's rulings): `return`, and `next`/`last` that leave a `defer` for an outer loop, are semantic errors;
inner loops keep their jumps (fix/1246-defer-exit 646c9132d + 0700e2f39, fix/1246-defer-jumps bdba82bcb/ce9b4d7ab/
e4aafbdce; Fable: three rounds, no must-fix left). Book, Bible 11/13, docs/agents and the external spec (local) changed.
Open in 0.7.1: #1247 (exit_scopes/run_defers_from guards, after #1245); #1245 (region identity) with the agent.
**Candidate (2026-12-03):** release/071 after #1245 (region identity: CleanupId, the failure path keeps the scope on
the stack, homes are the innermost open cleanup; Fable two rounds, no must-fix left) and #1247 (flow and lowering
guards against an exit re-running its defer). CHANGELOG [0.7.1]; Bible rebuilt with okkama 0.7.1 (std index 464
modules, html/pdf EN+RU, `--check`). Final checks on the release commit: see the PR.
**For the owner:** two diagnostic texts outside decision 5 ("Payload-free enum patterns are not supported inside a
variant pattern", "Case guards are not supported; test the binding inside the case."). Follow-ups #1241 (literal
subpatterns), #1242 (guards); findings #1243 (0.7.0 ownership: a match-bound payload kept after destroy), #1244
(a constant's name in a pattern binds). No push, merge, tag or publication without the owner's permission.

## Release 0.7.0, second candidate (release/070b, from main 020f09458): #1201 completed (2026-12-02)

**Why:** after PR #1239 was merged and v0.7.0 tagged on its merge 020f09458, Alex decided #1201 is part of 0.7.0;
the tagged Packages run 46846186381 was cancelled before the gate, no release was created. **Scope (owner):** only the
three checked #1201 commits — 747e91dcc (clock domain once per process, runtime), 0faf99818 (request duration from
nanosecond digits, std), 8727d69e9 (StderrLogs text line in one native call, runtime/json log_text_line, ABI 726) —
plus the CHANGELOG with the actual numbers. #1201 closed by the owner with them: no zero, no API change. Worktree
okkama-work/p-1201f. Tag v0.7.0 still points to 020f09458 (public, nothing published from it); how to handle it is
the owner's call (see the PR). Next: 0.7.1 (#287/#288) only after 0.7.0's public packages are checked.
**#1201 numbers (macOS arm64, ab -k c=32, 6 rounds alternating, all lines written, 0 errors):** hello request line
−10.3% → −8.7%, handler −6.3% → −4.7%, server CPU per line 5.5 → 4.8 / 3.0 → 2.8 µs; item route through a local
upstream 1–3% before and after. Bench: experiment/1201-fix-ab (not merged; bench.sh fix caef87979 local only).

## Release 0.7.0 (release/070, from main a8eb1359e = v0.6.11): stable baseline — candidate (2026-12-02)

**Milestone #31:** #1236 (baseline of Sparrow start and peak RSS), #1201 (web logging tax: baseline and only measured,
behaviour-preserving changes; target to be agreed). Order 0.7.0 → 0.7.1 → 0.7.2 (Alex, 2026-12-02): each version
finishes its milestone and the confirmed defects found on the way (own ticket, regression test); scope growth or a
public-contract change is raised, not fixed silently; merge/tag only after confirmation; next version only after the
public release is checked. 0.7.2 = stabilization, no features; experimental fuzzing paused (#35 closed out: #1231 no-go).
Worktree okkama-work/p-0700. Version 0.7.0: d1e56527d (CI 46753583766, Audit 46753583720 green; Packages dispatch
46753595295 green, gate green, Publish skipped).
**Scope (Alex 2026-12-02: a fixes release, not a bump):** #1202 fixed (inline/scalars no longer off in programs with
a destroy: the leaf check ignores unread undefs; Fable reviewed, "safe with changes", all required tests added;
merge 1fae57a86 + 5756d13a9); #1201 part (log writer lingers 1 ms instead of waking per line: tax −26% → −13…−16%
on the A/B run 46778222750; criterion not met, ticket open; merge a40abe608); #1236 closed (accepted with the public
Linux fixtures); #1196/#1198 closed as delivered in 0.6.11. #1226 fixed in the signals test harness
(10fbea188: a spawn never copies free_port's listener; new HTTPS drain test). Order 0.7.0 → 0.7.6 by 7 Dec (Alex): .1 #287/#288, .2 #1224, .3 one tooling win, .4 its
stabilization, .5 one start/memory win, .6 stabilization. #1237 (Docker) and #1238 (SDK) outside the chain.
**#1236 (report done; open for the owner's call on Linux):** standard report pages (artifact VtMpUuxyWFLHnNQmu16JRf;
okkama-docs/benchmarks/reports/2026-12-02-v0.7.0-1236): macOS ladder, Linux x86_64 and macOS public-fixture
baselines (experiment/1236-linux; runs 46765201785 Intel, 46764114960 AMD). Published v0.6.11 vs candidate packages,
same SPB, warm cache, fresh processes: all within noise (control). Linux RSS bimodal (06: 58/72 MiB; direction of
the pgo-06 wall shift flips between runners). Follow-ups: #1173 Linux --version 14 MiB RSS vs 3.3 on macOS; #1185
bimodal Linux RSS. Gap: no Linux ladder (okkama-docs stays local) — owner accepts the public baseline or gives an
x86_64 host. #1236 comment 7328700481.
**#1201 (control measurement done; target is the owner's):** experiment/1201-baseline, run 46767013270 (Linux x86_64
candidate package): paired tax log −17.7% (IQR −18.7…−15.1), sync −12.8%, handler −12.6%, n=16; p50/p99 in the
comment 7329050009. Docker on the Mac (original protocol): log −23.4%, bimodal host (P/E cores). Not measured: GC
share/allocations per request, no keep-alive. No optimization, behaviour or threshold change.

## #1226 (0.7.0): flaky signals test — cause confirmed, fixed in the test (feature/1226-https-sigterm, local)

Worktree okkama-work/p-1226 (from origin/release/070 d1e56527d), Docker volume okkama-gate-target-p-1226; not pushed.
**Cause (test harness, not the runtime):** `free_port` binds a listener on port 0 and closes it; a child that another
test forks meanwhile (`Command::spawn`) holds a copy of that listener until it execs, so the port still listens.
A test's readiness check (`TcpStream::connect`) then succeeded before its own program listened, and SIGTERM found
`okkama run` still compiling (one thread, SigCgt 0x440: no TERM handler; AppStopping takes the signals before the
bind) — killed by SIGTERM's default action. Evidence (Docker okkama-dev, --cpus 4, gate profile, the binary looped):
in each failure the LISTEN socket on the port had the inode of the listener `free_port` had created and closed in
the test binary (4 of 4 checked), owned by no process; the same cause gave `hello answer: Connection refused/reset`
(test 1), `connect refused` and SIGTERM (handshakes test), `/slow never started` (test 2). Not a self-connect
(local ≠ peer port), not a crash, not a handler released early.
**Fix:** `SPAWNING` lock in tests/signals.rs held across `free_port`'s listener and every spawn (`spawn` returns
after the exec). New test `an_https_application_drains_the_request_in_flight_on_sigterm` with `tests/signals/fetch.ok`
(an HTTPS client trusting the test CA): readiness is an HTTPS answer from the program, /slow over TLS survives the
drain, exit 0 with `stopped`; fails when the drain is replaced by `close()` (mutation in std/web/app.ok).
**Numbers:** pristine release/070: 3 failures in 210 runs (15 min) and ~11 in ~350 of the earlier diagnostic loops; fixed: 0 in 279
runs (30 min), 0 in 94 runs with the listener's life widened (unfixed widened: 5 in ~45 runs), 0 in 60 runs
under --cpus 2 with two busy loops. Loops: the test binary itself (not cargo), scratch scripts not committed.

## Release 0.6.11 (release/0611, from main 0b4e5e3dc = v0.6.10 + #1227): first hour with Okkama — candidate

**Goal (milestone #30):** the last 0.6.x verification release — a newcomer's first hour: `okkama man` covers builtin
types and a "no builtin action" error names the right action (#1196); `okkama fmt --check` shows the change, not only
the file name (#1198); the README says what Okkama is for (#1225). Commands verified against the clean package, EN/RU
docs where they apply, formatter exit codes unchanged. Worktree okkama-work/p-0611, target okkama-work/t-0611.
**Scope (exact):** #1196 (1e1eb1bac + 06df76a59 → 4378b350b, 468879e40), #1198 (adc1baf09 → d85b3220b), #1225's
README (be9d45774), version 0.6.11 (e4dc2bd00), release commit (CHANGELOG [0.6.11], Bible, maps). Conflicts of the
cherry-picks only in CHANGELOG and the generated files.md.
**README (Alex: README with 0.6.11; general-purpose language for complex backend software; payments do not open it):**
main held #1227 only (e316b1907, one compact `if` in the payment example), not #1225. The README is exactly
e5b43efa6's file (#1225's head, the background job lifecycle); #1227's line goes with the payment example #1225
replaces; the stale first edition (281ce2932 / feature/1225-readme a983c7c1f) is not used. Checked: 34 relative links
and anchors, 12 external URLs (200), the site's job-lifecycle.ok runs on the candidate (queued / running / completed),
`queued.complete()` is rejected (`Role "Queued" has no action "complete"`).
**Not taken (Alex, 2026-12-01):** #1195, #1234; milestone #35 after 0.6.11. No merge into main, tag or publication.
**Checks:** first pass on 04ad4b729 — Wave 46627605592, CI 46627596260, Audit 46627596232 green. Locally: Bible
rebuilt with okkama 0.6.11 (`--std-index --check --pdf`, 249 examples), inventory_std --check, fmt --check exit codes
equal to the published 0.6.10 (0 / 1 / 1 on a syntax error / 3 missing / 1 for several files), man pages and JSON.
Speed: no micro A/B — the 779 micro and 12 ladder programs build to byte-identical bytecode with 0.6.10 and the
candidate, std and the runtime crates (sparrow-core, okkama-sparrow) are unchanged; runtime-core only moves
`runtime/diff`'s LCS (no micro program uses it). Final checks on the release commit: see the release PR.

## Release 0.6.10: published (2026-12-01)

**v0.6.10 = merge ac0d85252** (PR #1228, candidate f269f7c6f), tag pushed by me with Alex's authorization (new tag,
none moved); [release](https://github.com/Okkama-lang/okkama/releases/tag/v0.6.10) Latest, 20 assets, sha256 checked,
the macOS aarch64 binary smoke-run (version, a range, #1233's two ranges under `--max-memory 64M`). Packages run
46616324536 (build ×3, gate, publish) green; main CI 46616269454 and Audit 46616269470 green.
Final checks on f269f7c6f: Fuzz 46596574564 (all targets green, no findings; exec 1800 s window, corpus cache hit,
INITED ≈ 640–790 s, then ~44k runs, 455 NEW + 203 REDUCE, peak 1458 MB ≤ 1.6 GB), CI 46596560681/46596568158, Audit
46596560707/46596568239, Wave 46596568207, Miri 46596568261.
**Open after the release:** #1214 (one green final Fuzz of the two its criterion asks; closes after a green nightly
on main with 0.6.10); #1226 (flaky signals test, cause not confirmed, not called fixed); #1234 (unverified unbounded
allocation candidates, 0.6.11). Not done (outside the authorization, as in 0.6.9): main → develop, install-pgo,
/man/ and playground updates.

## Release 0.6.10 (release/0610, from main 1e6b227fd = v0.6.9): stability — plan

**Goal (2026-11-30, Alex's brief):** the nightly Fuzz is green again with margin and guards releases; no code is
silently left unrun. Regressions, correctness, stability and real user blockers first; no large initiatives. Chosen
from the 51 open issues; independent read-only review by Fable (2026-11-30) folded in below. Worktree
okkama-work/p-0610, targets okkama-work/t-0610 (gate), t-0610-asan (ASan probe), t-0610-da. Main checkout (develop)
and the 0.6.9 worktrees untouched. Pushing release/0610 and wave/0610-* for CI is allowed by the brief; merge into main
and the NEW tag v0.6.10 only after a status report and Alex's separate permission (the v0.6.9 one does not carry
over); never move an existing tag.

**Scope (in order):**
1. [#1214](https://github.com/Okkama-lang/okkama/issues/1214) (P0) nightly Fuzz red since 0.6.6: exec reaches
   ~2 GB peak RSS during the seed pass, at 3–17 exec/s. Window (Fable, from the artifacts): c729e7d06 (#1089) still
   39k execs flat at 734 MB; first OOM 418da2b86, so the suspect is #1091 (exec links and lowers the std closure of
   every input; 08a63b30b was red for other reasons). Done = margin and throughput, not one lucky green run:
   exec peak ≤ ~1.2 GB and flat after INITED, two consecutive green dispatches of fuzz.yml on the release branch at
   600 s (the second with the corpus cache restored), exec/s and slowest unit reported; a regression test that
   per-run retention returns to baseline (counted bytes; mappings). Folded in: the fuzz caches miss on main (every
   nightly is cold, seeds only), ASan stacks unsymbolized, nothing alerts on a red nightly, release checklist item
   "last Fuzz on main green". **Not a fix (hiding):** ASAN_OPTIONS quarantine/release knobs, -ignore_ooms, fork mode,
   restarts every N runs, fewer std seeds, lower -max_len, looser -timeout, a higher -rss_limit_mb, lower budgets.
2. [#1194](https://github.com/Okkama-lang/okkama/issues/1194) a dropped Future of a non-successor action is silently
   never run. **Decided by Alex 2026-11-30: compile error for the explicit drop only** (an expression statement whose
   value is a Future made by a call); spawn results may be dropped; no ambiguous cases (unused binding stays legal);
   cancellation semantics unchanged. DONE locally (see Progress); Wave pending.
3. Bugs found while working (so far #1215, #1216), including what the exec target finds once it really fuzzes again. Triage rule proposed
   to Alex: crash/panic/miscompile/engine divergence → this release; a slow unit → fixed if the cause is ours;
   anything needing design → listed for Alex before the release.
4. #1207 doc remainder only (`rt_trace` and an async body's frame). Its code items (JIT string constant per inline
   site, one `abi_matches`/`Typing::abi` helper) are deferred: no regression, and the second changes an extension load
   gate the ticket calls deliberately different (Fable). Diagnosis for later: `Emitter::constant_text`
   (sparrow-core/src/jit.rs:1915) allocates per emitted `const str`, so each inline site and each recompile adds one;
   a runtime map (function, pc) → word shared with `interp::make_plan` fixes it.

**Deferred / owner:** #1197 `\p{L}` (std decision; the only other open `bug` — asked, not deferred silently) and
part 4; #1198, #1196, #1195 (DX); #1201 (owner's options); #1202 (perf, soundness-sensitive); Performance #1170
#1172 #1173 #1182–#1186; Standalone #1154–#1165; Fuzzing #58–#67 (incl. nightly differential mode); #884 (frozen);
#925; #457; #945; #287–#289; #7; #1046; #1084. Must not grow into the release: Fuzzing program, #457, cross-exec
caches of lowered std in the harness (reproducibility).

**Release checks:** #1214 as above; #1194 scan over std, examples, t/ (incl. `tools/t/gen.py`), Bible, conformance
with the final rule; micro A/B v0.6.9 → candidate (incl. 0.6.9's string-concat +4% watch item); CI + Wave green;
CHANGELOG [0.6.10], version bump (+ fuzz lock), inventory_std --check, Bible rebuild, `tools/map/gen.py --check`.

**Release status (2026-12-01):** Alex authorized 0.6.10 end to end (exec window 1800 s + timeout 180 min, no
warm_std; after green final Fuzz, CI, Audit and Wave on one candidate: merge the release PR, push the new tag v0.6.10,
publish, check packages). Candidate = release/0610 with version 0.6.10 (3ed413980), the exec window (ba79588bd),
CHANGELOG [0.6.10], Bible rebuilt with okkama 0.6.10 (build.py --std-index --check --pdf, 249 examples checked).
Micro A/B v0.6.9 (1e6b227fd) → 3ed413980: −0.53% over 66 cells, none beyond noise (30 noise, 36 inconclusive);
recheck array-literal +1.4%, string-concat −0.4% (0.6.9's watch item closed), closure-create −2.1%. Report
okkama-docs/benchmarks/reports/2026-12-01-v0.6.10/micro.html. Toolchains okkama-work/micro-tc/{v0.6.9,rc0610}-s{1,2}.
#1226 stays open (cause not confirmed).
**Blocker and fix (2026-12-01):** the final Fuzz on e9ee535d1 (46519361791) was red: exec OOM, `malloc(2 GiB)` on
`[0..4611686018427387906]` (a range expanded past the memory budget and the length limit; 0.6.9 too). CI, Audit, Wave
and PR #1228 were green; nothing merged or tagged. #1233 fixed in 0.6.10 (feature/1233-range-budget f69247ba1 +
82feeb9c4, Fable reviewed), the input pinned in fuzz/regressions/exec; Alex moved the authorization to the fixed
candidate. That run's #1214 numbers: corpus cache missing on main (cold run, 1634 seed files), seed pass ~400–440 s,
~1400 s of mutation, +1711 units (corp 1511 → 2859), RSS ≤ 1450 MB before the OOM input.

**Owner questions (sent 2026-11-30):** ~~#1194 error or lint and its scope~~ (answered: error, explicit drop); #1197 `\p{L}`; triage rule and timebox
for exec findings; Fuzz as a release check (dispatch on the release head, ~2 h) and an issue opened by the workflow
on a red nightly; 0.6.9 tails (merge main → develop = nightly, /man/, playground, cleanup); a v0.6.10 option in the
board's Release field.

**Progress:**
- #1214 diagnosis (2026-11-30): scratch probe (okkama-compiler/tests/zz_fuzz_memory_probe.rs, not committed) runs
  `linking::run` over the red run's exec corpus (1833 inputs, sorted by size like the seed pass). Without ASan:
  retained heap 75 MB (the std AST cache), per-input peak ≤ 80 MB, RSS 229 MB; debug-assertions change nothing
  (249 MB). With ASan (nightly -Zsanitizer=address, macOS): RSS 1962 MB at the end with the same 75 MB retained —
  reproduced locally. One input ×400: RSS 46 → 401 MB plateau with zero retained heap; with quarantine off
  (diagnostic only) flat 45 MB — no per-exec leak; the growth is ASan's quarantine and free pools filled by the
  allocation churn of linking and lowering the std closure per exec.
  ASan exit stats over the corpus: 21 GB malloced (6.4 GB red zones), allocator high water 1093 MB (quarantine
  included), **StackDepot 718 MB** (3.0M unique allocation/free stacks: deep recursive lowering over std ASTs); the
  libFuzzer OOM report of the CI run agrees (live heap 147 MB, quarantined 238 MB). Allocation by phase (no ASan,
  1091 programs): link+lower 11.9 GB (std AST clones 1.2 GB), codegen+encode 3.2 GB, run 2.7 GB; sampled by call
  site it is spread over check_object (~17%), lower_method, ownership::analyze, cfg passes, dominators, the OIR and
  SPB verifiers and register allocation — no single wasteful site. The product is fine: `okkama build std/web/app.ok`
  0.34 s, 124 MB peak. Diagnostic variants (not applied): malloc_context_size=10 → 1399 MB (depot 76 MB),
  =3 → 1323 MB; no std AST cache → 1980 MB (retained 3.8 MB; the cache is not the cause), no cache + context 10 →
  1327 MB. So within the harness the remaining ~1.3 GB is ASan's allocator high water from the transient compile
  peaks of the heaviest inputs (mutated std modules such as web/app). Main dispatch 46315365267 (v0.6.9): exec OOM
  at 6074 units, 2085 MB; the other seven targets green (peaks 479–1092 MB). Options → Alex (2026-11-30).
- #1214 infrastructure (feature/1214-fuzz-memory, 118826702): fuzz.yml restores and saves the build and corpus
  caches as separate steps, saved whatever the outcome; run.sh exports ASAN_SYMBOLIZER_PATH; test
  okkama-compiler `tests/fuzz_exec_retention.rs` (own binary): five programs over a run's outcomes (std async
  result, uncaught error, memory budget, steps, stack overflow), 30 rounds after warm-up, counted bytes within
  64 KiB and Linux mappings stable; mutation (1 KiB forgotten per run in linking::run) caught (153600 bytes kept).
  Pushed release/0610 + wave/0610-1 at 118826702.
- [#1216](https://github.com/Okkama-lang/okkama/issues/1216) found by Fable's audit (pre-existing): `await if flag { a; }
  else { b; }` discharged both Futures (value obligations merged as a union). Fixed on feature/1216-await-if (72a3e6fde):
  `State::merged` keeps an obligation in a branching value only if every arm leaving it pending carries it (If, Match,
  Try). Test analysis `a_value_chosen_between_bindings_consumes_neither` (mutation caught); 75 analysis tests; corpus
  `okkama check` (std, examples incl. Bible, t/ + t/gen, conformance): nothing newly refused against 0.6.9.
- [#1217](https://github.com/Okkama-lang/okkama/issues/1217) found on wave/0610-2 (pre-existing flake, 2 of 40 Wave runs):
  signals test's first request refused/reset before any signal. feature/1217-signals-ports (5eed99e4d): `free_port`
  never repeats a port within the binary, a failed request prints the program's state and stderr. Stays open until it
  stays quiet or the new output names the cause.
- Waves: wave/0610-1 (118826702) green; wave/0610-2 (e55b55c64) CI + Audit green, Wave red only on #1217;
  wave/0610-3 = release/0610 (5eed99e4d) CI + Audit + Wave green. #1215, #1216 closed (Done).
- Scratch (untracked, not to commit): okkama-compiler/tests/zz_fuzz_memory_probe.rs, zz_fuzz_phase_probe.rs (the
  #1214 probes; targets t-0610-asan, t-0610-tally, t-0610-da); remove once #1214 is decided and verified.
- #1207 doc item (feature/1207-docs, 3a575bda6): `rt_trace`'s comment names the inline depth and an async body's
  heap frame.
- [#1215](https://github.com/Okkama-lang/okkama/issues/1215) found by the #1194 scan (filed 2026-11-30): a successor's
  Future bound before a `try` and awaited inside it was rejected (every handler started from the try's entry state).
  Fixed on feature/1215-try-await (364b36ad2): flow.rs `Failing` per open try body (entry obligations, those pending
  at a point that can fail, `other` = discharged other than by await), `can_fail`, `discharge`; handler entry = try
  entry minus what every failure point had discharged by an await. Test analysis
  `a_future_awaited_in_a_try_is_discharged_in_its_handlers` (mutation: non-await discharge unmarked → unsound program
  accepted, caught); 74 analysis tests; the ticket's programs run with OKKAMA_VERIFY_OWNERSHIP=1 on both engines.
  Fable's soundness audit (2026-11-30): one hole — an Iterating source's `cursor()` runs before a `reduce`'s initial
  value and recorded no point — fixed in 1deb285b9 (`Flow::source` records a point after Iterating/Batching; cli test
  `check_keeps_a_future_awaited_after_a_failing_cursor_pending_in_the_handler`, mutation caught), more cases pinned,
  Bible 13.6 + pitfalls (EN/RU) updated; await-discharges-on-failure SOUND (successor throws, Future cancelled,
  waiter cancelled while suspended); OIR `check_obligations` tracks only `^C` on normal edges, so no later internal
  error. RISK for the owner (with #1194): a cancellation requested earlier is raised by the next `await` before it
  touches its operand, so that Future stays cold and a `catch Cancelled`/`Error` carries on — already so outside a
  `try` and for `try { await C().inc() }`. Precision only (sound, still rejected): an infallible-in-fact operation
  before the await (`let m = k + 1;`, bare `confirm`). #1194 rescan on top of it (same scratch widening): 8 files
  of 2147, no std site left; every remaining hit drops the result of `spawn` (conformance spawn/shutdown/destroy
  cases, Bible 20-lost, examples/web/events.ok:36) — a spawned task runs, so #1194's rule excludes spawn and then
  reports nothing in the corpora.
- #1214 experiment (Alex 2026-11-30: ASan option as a reversible fuzz-job-only experiment, Fable review, two 600 s
  runs). Fable (read-only): no blockers for ctx=10; try `compress_stack_depot=2` first (full depth); ≤ 1.2 GB is
  out of reach for both (ctx=3 still 1323 MB: allocator high water), proposed criterion peak ≤ ~1.6 GB, INITED→end
  ≤ 50 MB, run 2 − run 1 ≤ 100 MB; risks: exec's seed pass eats 440–480 s of 600 cold and grows with the restored
  corpus, `ir_verify` not flat (666 → 1053 MB), leak reports hit hardest by ctx=10. Local probe (1833 inputs):
  ctx30 2038 MB / depot 718 MB; ctx10 1401 / 76; compress=1 1668 / 344; compress=2 1397 / 77, same time.
  Candidate: run.sh `asan_options` → exec only `compress_stack_depot=2:atexit=1`; log grep adds INITED, slowest
  unit, StackDepot.
- #1214 runs of the candidate (f9f6d63ca): #27 = 46385906333 (cold: no build, no corpus cache), #28 = 46402414880
  (cache hit: build + `fuzz-corpus-46385906333`). exec peak 1302 / 1310 MB (margin 738 MB to 2048), INITED rss 1246 /
  1294 MB, INITED→peak +56 / +16 MB, run 2 − run 1 +8 MB; StackDepot 4.52M ids, 118 / 119 MB (option applied);
  avg 34 / 22 exec/s, new units 643 / 208, slowest unit < 10 s (libFuzzer records only ≥ 10 s); seed corpus 1634 / 2230 files, seed pass ≈ 350 / 470 s
  of 600 (the growing corpus leaves ~2 min of mutation). Other targets (#28): lex 699, parse 825, analyze 931,
  ir_verify 1097 (#27 1035), spb 509, cbor 566, ext 530 MB, no findings. Criterion of this plan (≤ ~1.2 GB) not met;
  Fable's (≤ 1.6 GB, ≤ 50 MB after INITED, ≤ 100 MB between runs) met by #28 (#27: +56 after INITED). #1214 stays
  open: Alex decides the criterion and what to do about the seed pass (corpus minimization with `-merge` keeping
  coverage, a longer or split exec job: none taken without him). #30 = 46417811490 on 26fb9b4dd (#1218 fix) for the
  job-log check and a third point of the corpus growth; the nightly #29 on main runs without the option.
  #30 (cache hit `fuzz-corpus-46402414880`): seed corpus 2430 files, INITED #2544 at 1310 MB with 5 exec/s → seed
  pass ≈ 510 s of 600; peak 1310 MB (margin 738), StackDepot 118 MB, avg 23 exec/s, new units 179, slowest < 10 s, no
  findings. Memory flat over three runs; the seed pass keeps growing (≈ 350 → 470 → 510 s). Recorded on #1214.
- [#1218](https://github.com/Okkama-lang/okkama/issues/1218) closed (2026-11-30): #30's job log shows exec's INITED,
  Done, `stat::` and StackDepot lines; CHANGELOG 24cf4cbb6.
- #1214 decided by Alex (2026-11-30): criterion = observed peak RSS ≤ 1.6 GB (runner limit 2048 MB unchanged, full
  ASan stacks: compress_stack_depot=2, malloc_context_size untouched). Corpus minimization checked on an isolated copy
  only: branch experiment/1214-merge (113218b6c, never merged; worktree okkama-work/p-1214m), workflow
  fuzz-merge-1214.yml + tools/fuzz/merge-experiment.sh, run 46445315051: #30's corpus artifact → base / merge1 / cold /
  merge2 / warm on one runner, no cache saved. Result (Fable reviewed from the raw logs): start → INITED 621 / 557 /
  533 s (base / cold / warm; base never mutated), mutation 0 / 45 / 68 s, new units 0 / 47 / 77, cov/ft at INITED
  89627/412641, 89610/412579, 89626/412644 (−0.02 %, no A/A noise band), peak 1302 / 1276 / 1349 MB (≤ 1.6 GB, margin
  ≥ 699 MB to 2048); both pinned inputs present by content everywhere (the script's "missing" is its own
  `grep -q`+pipefail bug); merge costs 515 s once and 811 s per night (run.sh re-adds 1632 seeds, cksum names vs
  sha1). Not adopted: 13.5 min of job for ~1 min of window. The pass is dominated by large inputs (the last ~560 files
  ≥ 6.3 KB take 66 %: cost follows the std closure an input imports), and libFuzzer re-runs ~113 inputs per pass for
  its leak check (mallocs > frees: the lazily filled `MODULES` cache of fuzz_targets/support/linking.rs), ~93–108 s.
  Proposed next step: fill the std cache before the first input (`fuzz_target!(init: …)`, libfuzzer-sys 0.4.13);
  check: runs at INITED = files + 1. Slow unit: std/web/app.ok as input, 10 s (timeout 30). Awaiting Alex.
- #1214 warm-std A/B (Alex 2026-12-01, isolated): branch experiment/1214-warm (738260a59, worktree p-1214w, never
  merged), run 46505527325: lazy → warm INITED 493.8 → 417.5 s, mutation ≈88 → ≈169 s, re-runs 113 → 5, new units
  134 → 194, peak 1392 / 1398 MB, cov/ft step at INITED is accounting (Fable). Fable: the old corpus still takes 69–72 %
  (≈91 % slow runner) → owner's rule, second branch: no more optimizing. Proposal feature/1214-exec-window
  (827c09267, worktree p-1214x, not merged): exec 3× window (1800 s), job timeout 180 min; warm_std optional rider.
- Release prep: version 0.6.10 on release/0610 (3ed413980, local until the decision); micro toolchains
  micro-tc/rc0610-s{1,2} from worktree okkama-work/rc0610 (detached 3ed413980); micro A/B v0.6.9 (1e6b227fd) →
  3ed413980 running (micro-tc/abba-rc0610.log, only-rc0610.txt = 0.6.9's 66 cells).
- #1217 on Linux (Docker okkama-dev, 4 CPUs, gate profile): 100 runs of the signals binary → `sigterm_drains…` 100/100,
  one failure of `an_https_application_stops_on_sigterm` (status code None = killed by a signal, empty stdout/stderr,
  run took 3.9 s); 300 direct starts of serve.ok tls with SIGTERM right after the first connect → 300 × rc 0; TCP
  self-connect ruled out (0 in 80 000 connects to a freed port). feature/1217-exit-signal: the exit asserts print the
  status (signal name); 300 more runs of the binary → 300/300. Total 400 runs: #1217's test 400/400 on Linux; the
  https failure filed as [#1226](https://github.com/Okkama-lang/okkama/issues/1226) (milestone 0.6.10; open until it
  recurs with the signal named or the waves stay quiet).
  wave/0610-6 (1fc35185b) and CI on it green; #1217 closed 2026-11-30 with that evidence, #1226 stays open.
- Coordination (2026-11-30): release coordination handed over by Alex. Milestones 0.6.10 #29, 0.6.11 #30, 0.6.12 #31,
  0.6.13 #32. 0.6.11 work, kept out of 0.6.10: #1196 on feature/1196-builtin-man (worktree okkama-work/p-1196, from
  v0.6.9; 1e1eb1bac, Wave wave/0611-1196-1 red on clippy `manual_contains` only → 06df76a59, wave/0611-1196-2 green; Fable
  review folded in); #1198 done on feature/1198-fmt-diff (worktree okkama-work/p-1198, from v0.6.9; adc1baf09, Wave
  wave/0611-1198-1 green: `--check` prints a GNU `diff -u` unified diff, LCS moved to `okkama_runtime_core::lines`);
  #1195 pilot not started (Fable: wait for the owner's style-guide review; if forced, `vague-name` only); README of
  PR #1225 staged as feature/1225-readme (a983c7c1f, cherry-pick -x of 281ce2932 onto v0.6.9) → into release/0611
  before its final checks, never into main on its own; links, anchors and the /start/ model checked on 0.6.9.
- #1194 done (2026-11-30, Alex's decision): `Flow::dropped_future` (analysis/flow.rs) refuses an expression statement
  whose value is a `Future` made by a non-builtin call or an action-value call, not a successor's (that keeps its
  obligation error, one message). Tests: analysis `a_future_dropped_by_a_statement_is_an_error` (7 refused + last
  statement of a void async action + sync main; 17 accepted: await incl. `try`, spawn, return, tail value, pass,
  store, unused let, cancel, done, array, branch value; mutation caught), cli
  `check_refuses_a_dropped_future_and_accepts_a_used_one`, conformance `L08.future.dropped-statement` (L08.future 6/6
  PASS with `never-awaited` still accepted). Scan with the real rule: 2422 .ok files (std, examples, okkama-rs
  examples, t/ with t/gen, conformance, docs) → 0 hits. Bible 20.1, 20.16, 13.14 EN/RU (`build.py --check` rc 0),
  docs/agents/language.md, CHANGELOG. Ch. 27 untouched (its lists are the audit's and the Book's findings; #1194 came
  from the style guide).
- #1194 scan (2026-11-30): `successor_future` (analysis/flow.rs:184) widened to any `Future` in a scratch build,
  `okkama check` over std, examples, t/ (with t/gen), conformance: 63 files refused only by the widened rule, from
  ~9 std sites (async/channel.ok:423, http/sse.ok:736, http/websocket_session.ok:235 and :303,
  http/internal/http2_input.ok:218 and :246, http/internal/http2_sending.ok:477, http/xmlrpc.ok:2233,
  io/decorators.ok:816), Bible examples 10-tasks and 20-lost, ~10 conformance cases (some test unawaited futures on
  purpose). The std sites read are false positives: the Future is awaited first thing inside a `try`
  (`let p = …; try { [await p]; } catch …`), which the obligation flow treats as a possible exit. An error-level
  rule therefore needs either that precision fixed or a narrower rule (an expression statement / a binding never
  awaited, handed on, cancelled or spawned anywhere).

## Release 0.6.9 (release/069, from main 3b71c7eb0 = v0.6.8): stabilization — plan

**Goal (2026-11-29, owner's request through Alex):** fix the regressions and correctness defects of 0.6.7–0.6.8 and
what blocks users in fmt/lint/man and in servers; no large initiatives. Chosen from the open issues across milestones
(55 open; every open `bug` except #1194 is in). Second look by Fable (2026-11-29), folded in below. Not pushed, no tag,
no publication without Alex's separate permission. The Release field has no v0.6.9 option yet (the board belongs to
the owner): the plan lives here; tickets get Status In Progress/Done as usual.

**Scope (in order; three waves):**

Wave 1 — runtime:
1. [#1206](https://github.com/Okkama-lang/okkama/issues/1206) `builder.sized` charges a hint past the memory budget
   (0.6.7 regression of the budget guarantee). Only hot-path change of the release.
2. [#1199](https://github.com/Okkama-lang/okkama/issues/1199) EPIPE on stdout/stderr is a Program failure, so servers
   with a Logger die on a closed pipe. Low layer only: `natives.rs` write/flush → `FailureKind::Native`
   (`broken_pipe`, host/mod.rs). A typed `io/stream` case would be new public std API → the owner.
3. [#1204](https://github.com/Okkama-lang/okkama/issues/1204) CBOR (0.6.8): deterministic encoding of map keys is
   quadratic in nesting depth (`cbor.rs` `encode(k, true)` per level).

Wave 2 — tools users hit:
4. [#1192](https://github.com/Okkama-lang/okkama/issues/1192) `okkama fmt` refuses files with `test.case` (precedent:
   `test.throws` in syntax/format.rs; no parser change).
5. [#1193](https://github.com/Okkama-lang/okkama/issues/1193) lint `missing-docs` on role fakes (and `Carts$fake` names).
6. [#1197](https://github.com/Okkama-lang/okkama/issues/1197) parts 1 and 3 only: the regex error names the unsupported
   `\p{…}`; `okkama man GROUP` lists the group's modules. `\p{L}` support is an std decision → the owner.
7. [#1205](https://github.com/Okkama-lang/okkama/issues/1205) small findings: `ext declare` output fmt-clean (after
   #1192), extension tests must not pass silently without `cc` (and never skip in CI), `ir --help` 8/10 passes (fix
   with #1207's `Passes` doc, one fact), ext-macros alias: refuse at macro time (a proc macro cannot resolve aliases).
8. [#1207](https://github.com/Okkama-lang/okkama/issues/1207) one item only: conformance `sabotage-int-add` must not
   corrupt a dead inlined body (weakens the suite's self-check).

Wave 3 — separate push, first to drop if late:
9. [#1203](https://github.com/Okkama-lang/okkama/issues/1203) verifier `Attr::Inlined` grants scoped to the inlined
   instructions (Full runs in CI only; false rejections possible after scalars/fold). Before any #1202. With it the
   `verify.rs:757` comment of #1207.

**Found during 0.6.9 (owner via Alex, 2026-11-30: every bug filed while working on 0.6.9 is in this release,
fixed with a regression check and reported; not the old backlog):**
- [#1211](https://github.com/Okkama-lang/okkama/issues/1211) curve25519-dalek 5.0.0, RUSTSEC-2026-0620 (Audit red on
  wave 1) — fixed in 8d6f36dba.
- [#1212](https://github.com/Okkama-lang/okkama/issues/1212) a request log line that cannot be written turns every
  response into 500 (found by the #1199 release check in Docker) — fixed on feature/1212-request-log.

**Candidates, not in scope:** #1198 fmt --check diff, #1196 man for built-in types, rest of #1207, #1202 inline per
function (perf; after #1203). **Owner's decisions:** #1194 dropped future (compile error or lint `dropped-future`;
silently unrun code — Fable: ask at the start), #1201 logging tax (options on the ticket), #1199's typed stream case,
#1197's `\p{L}`.

**Release checks:**
- #1206: ladder 01–11 A/B vs v0.6.8 and micro (no loss of 0.6.7's builder gains); budget tests on both engines.
- #1199: integration test with a closed reader (not caged): `catch` catches; uncaught → rc=1, no panic/SIGABRT with
  stderr closed; a server with a Logger survives N requests (Docker).
- #1203: corpus scan (t/ incl. `tools/t/gen.py`, examples, std, Bible) with `OKKAMA_VERIFY_OWNERSHIP=1`, JIT and
  interpreter; the ticket's negative test with a mutation.
- #1192/#1193/#1205: `fmt --check` and `lint` over std, examples, t/ — no new findings.
- Per wave: Wave CI green (needs a push of wave/069-* — only with Alex's permission); release: CI + Wave green,
  micro A/B report vs v0.6.8, CHANGELOG [0.6.9], version bump (+ fuzz lock), inventory_std --check, Bible rebuild,
  `tools/map/gen.py --check`; PR release/069 → main, tag and publication only with Alex's permission.

**Release status (2026-11-30):** every scope ticket and both found ones are fixed and closed except #1197 and
#1207, open for their remaining parts (owner decisions / outside the release). CI + Wave green on release/069 759c6591e
and on wave/069-4 dda932db2 (version 0.6.9). Micro A/B v0.6.8 (3b71c7eb0) → dda932db2: +0.15% over 66 cells, none
beyond noise (25 noise, 41 inconclusive); recheck of the largest movers: role-call −0.3%, baseline-async −2.3%,
string-concat +4.0% (twice ≈ +4%, inconclusive, path unchanged: watch). Report
okkama-docs/benchmarks/reports/2026-11-30-v0.6.9/micro.html. Toolchains okkama-work/micro-tc/{v0.6.8,rc069}-s{1,2}.
Bible rebuilt with okkama 0.6.9 (build.py --std-index --check --pdf). Next: PR release/069 → main, merge, tag v0.6.9,
packages, install-pgo, /man/, playground, merge main into develop, cleanup.

**Progress:**
- [x] #1206 (feature/1206-builder-budget → local release/069; worktree okkama-work/p-069, target okkama-work/t-069):
  `ops::builder_sized` drops a hint whose room (`(room + 1) * 8` bytes) `would_exceed` the budget. Tests
  `heap::builders_1171_tests::a_sized_builder_takes_its_count_as_room_within_bounds` (budget part) and
  `interp::tests::a_sized_builder_hint_past_the_memory_budget_is_no_hint` (both engines, GC stress; empty and 1000
  under 1 MiB pass, 200 000 still exhaust); mutation (check off) caught by both. CLI: Malleus `edges.spb` under
  `sparrow run --max-memory 24M` — v0.6.8 "budget exhausted", tree rc=0 (JIT and interpreter); `okkama run` of a 4M
  `map` over a range: no budget / 64M → 4000000, 24M → budget refusal rc=1 (no abort), same as v0.6.8. Not pushed:
  the issue stays open (Status In Progress) until the wave is pushed; ladder/micro A/B at the release.
- [x] #1199 low layer (feature/1199-stdio-failure → local release/069): `natives::stream_failure` — stdout/stderr
  write and stdout flush errors → `FailureKind::Native` (NativeFailure core.stdio, `host::io_code`, operation = the
  native's symbol); a program without a NativeFailure descriptor keeps the Program failure. std/io/stdout.ok
  `# Errors` documents it (doc only; inventory --check current). Tests okkama-cli `tests/stdio_failures.rs` (3, real
  `okkama run` with a pipe whose reader is closed: caught as NativeFailure and as Error; uncaught → rc 1, no signal;
  stdout flush caught); mutation (always Program) caught by 2, the uncaught test guards the unchanged path. Left for
  the release check: a server with a Logger over `TextStreamLogs(Stderr())` and a closed log reader (Docker). The
  typed `io/stream` case stays the owner's call.
- [x] #1204 (feature/1204-cbor-keys → local release/069): cbor.rs `Map.order` (OnceCell, set only after the maps
  under it), `order_maps` (iterative post-order, skips ordered maps), `Encoder` (one item per `next_into`;
  `Pending::Entry(map, at)` walks the cached order), `compare_encodings` (streams both, stops at the first differing
  byte), `same_encoding` for `same_key`. Test sparrow-core `tests/cbor.rs`
  `deeply_nested_map_keys_encode_in_linear_time` (100 000 levels; exact deterministic and preferred bytes, decode,
  fixed point; 0.34 s for the file); the old encoder overflows the stack on it (SIGABRT). `okkama run` scaling of
  `reduce`-built nested keys (canonical_encoding): v0.6.8 release 3.2/13.1/40.3 s at 100k/200k/400k, tree debug
  7.9/15.5/31.0 s, same bytes.
- Wave 1 pushed 2026-11-30: release/069 and wave/069-1 at f21e0d6c8.
- [x] #1211 (found by Audit on wave 1, advisory of 2026-11-29): curve25519-dalek 5.0.0 → 5.1.0 in Cargo.lock and
  fuzz/Cargo.lock (RUSTSEC-2026-0620); okkama-native `--test vectors` 16 pass, ed25519 zeroing test passes.
- [x] #1192 (feature/1192-fmt-test-case): syntax/format.rs `test_case` recognises the parser's `if test.case(name)
  { try { …; case#end } catch test.case#error … } else {}` and prints `test.case(name) { … }` (block without the
  appended `case#end`). Test `syntax::format::tests::test_case_blocks_keep_their_form` (compressed, in a loop, a plain
  `if test.ok(…)` untouched); mutation (recognition off) gives the ticket's token error. CLI: v0.6.8 refuses the
  ticket's file; tree `fmt -w` then `fmt --check` rc 0, `run -t` passes rows/x.
- [x] #1193 (feature/1193-lint-fakes): doc/mod.rs `ModuleDoc::of` skips `Role$fake` objects
  (`syntax::prune::is_fake_object_name`); lint runs in test mode when a module has fakes, which desugars them into
  module objects. Test `ide::tests::missing_docs_skips_a_roles_fake` (test mode and production; mutation caught in test
  mode). CLI: v0.6.8 `lint carts.ok` → `Carts$fake.Carts$fake`, tree rc 0; an undocumented role still reported.
- [x] #1197 parts 1 and 3 (feature/1197-regex-man): native_regex.rs `CompileFailure::Unsupported(offset, 0)` for
  `\p`/`\P` (status 1, `kind` 0); std/regex/pattern.ok `prepare` names it, overview lists escapes and shorthands;
  okkama-cli man.rs `std_group`/`group_index`/`index_of` (`man regex`, `man std/regex`). Tests: native
  `unicode_property_classes_are_named_as_unsupported`, std test "a Unicode property class is named in its syntax
  error (#1197)", cli `man_lists_the_modules_of_a_std_group`; 16 man tests pass; inventory current. `\p{L}` support
  and a compile-time check of literal patterns (part 4) stay open on the ticket.
- Wave 1 CI (f21e0d6c8): everything green but one clippy finding in my CBOR encoder (explicit_auto_deref, which also
  failed the wasm and playground builds) → fixed 370a0b0f4; Audit red on the new RUSTSEC-2026-0620 → #1211.
- [x] #1205 (feature/1205-small): ext.rs `declarations()` blank line between declarations (unit test runs the
  formatter on the output; Bible 21.5.4 EN/RU sample updated); okkama-cli tests/extensions.rs: `fmt --check` of the
  declared C and Rust modules, no-cc is a failure under `CI`, new `a_type_alias_in_a_native_signature_fails_the_build`
  (copied sample + alias, `cargo check --offline`; mutation: checks off → compiles, caught); okkama-ext-macros
  `state_types` + per-shim `const _: fn() = __okk_is_state::<T>` (quote_spanned at the type), `State`
  `#[diagnostic::on_unimplemented]`; okkama-devtrace env_switch `count`/`choice` (+ `value_*`, unit test), jit.rs reads
  COMPILE_THREADS (0..64) and RELOADS (always|never) through them in `with_code_shift` (RELOADS OnceLock set there);
  IR_HELP and the `Passes` doc list the 10 passes (bin unit test `ir_help_names_every_pass_in_order`, CI only: the
  hook refuses `--bin`); ADCS comments (Cargo.toml, heap.rs); Blade dead `compiler-message` branch removed; glued
  docs moved (jit `compile`/`compile_entry`/`compile_ordinary`, runtime `held_objects`, heap `summarized`, ops
  `str_split`). The #1207 `Passes` doc item is done here too.
- [x] #1207 sabotage item (feature/1207-sabotage): lowering `sabotage_int_add` takes the first `int.add` of a
  function in `runnable_functions` (entry, tests, witness slots, destroy, field defaults, caps, globals, intrinsic
  helpers; edges Call/FnClosure), dead bodies last. Sample okkama-cli tests/ir-passes/inlined.ok (an action inlined
  into main; a `reduce` keeps the sum unfolded), test `a_wrong_pass_is_caught_after_inlining` (+ every pass
  selection); mutation (no live set) caught: 42 = 42. Remaining #1207 items (inline string constants, abi_matches
  copy, other doc comments) stay open on the ticket.
- Wave 2 pushed 2026-11-30 (release/069, wave/069-2 at 20f2fecd4); Audit green there → #1211 closed.
- [x] #1203 (feature/1203-inlined-grants): `ir::Inst.origin: Option<FuncId>` (not printed), set by `inline` on every
  copied instruction (straight-line and branched); verify.rs `rights(origin)`, `grants(attr, origin)`,
  `require_owner(object, what, origin)`, `check_inst(…, origin)`; `Attr::Inlined` stays for listings. Every `Inst`
  literal got `origin: None` (src and tests). Test okkama-compiler `tests/ir_verify.rs`
  `inlined_rights_cover_only_the_inlined_instructions` (main marked Inlined(C.value): own obj.get rejected, the same
  with origin accepted); mutation (own instructions get the first inlined callee's rights) caught. Tests
  scalar_replacement (8) and ir_passes (4) pass. Corpus sweep (scratchpad sweep1203.py: `okkama ir` with
  OKKAMA_VERIFY_OWNERSHIP=1 over examples + t/ incl. t/gen, OKKAMA_IMPORT_DIRS=t/support; tree vs v0.6.8): 483 files,
  413 accepted, 70 refused by both (rejected-on-purpose samples, multi-file programs), 0 refused only by the tree.
- Release check #1199 (Docker, Linux toolchains micro-tc/rel06{8,9}-s1, scratchpad s1199/logged.ok: a server with
  `logger: Logger(…, TextStreamLogs(Stderr()))` calling itself 50 times, stderr reader closed): 0.6.8 died with no
  output; release/069 survived but answered 50 × 500 → #1212.
- [x] #1212 (feature/1212-request-log): web/internal/request_log.ok `write`/`info`/`error` drop a line the output or
  destination refuses (`catch _refused is Error {}`). Tests: request_log "a line the destination or the output refuses
  is dropped (#1212)", app.ok "a request log line the destination refuses does not change the response (#1212)"
  (WebTestClient, 201/404 with a refusing destination); mutation (no catch in `info`) caught; request-log, shutdown and
  access-log tests pass; inventory current. Docker re-check with the tree std: 50 × 200, drained; control with stderr
  open writes 50 lines.

## Release 0.6.8 (release/068, from main 0d9369755 = v0.6.7): extensions, web logging, agent onboarding

Owner on vacation until ~2026-12-12 (memory vacation-release-0-6-7): release alone, the same authorizations as 0.6.7.
Baseline: v0.6.7's release micro A/B and showcase (okkama-docs/benchmarks/reports/2026-11-28-v0.6.7; the candidate
toolchains okkama-work/micro-tc/rel067-s{1,2} are v0.6.7's code). Board v0.6.8, order (owner's farewell, 2026-11-28): finish what is
started (#1188 language reference — agent, worktree p-1188; #1190 `okkama agents` — p-068, feature/1190) → **ABI
first**: #1083 native ABI (design by Fable, then implementation) with #1081 helper processes and #1082 CBOR (#1084 only
if it falls out) → #1189 style guide, #1191 trial → web logging #1179 → #1180 (if needed) → #1181 → at the very end,
after every feature branch is merged, rewrite the implementer books. Micro A/B after each ticket that can move speed.

- [~] #1083 native ABI (Fable's design: okkama-docs/runtime/native-abi-1083.md, steps 0–7). Step 0 done
  (feature/1083-handle-names): full handle names in the table (gen-abi qualifies, refuses one name in two modules),
  `Type::Maybe`/`?T`, `Signature::try_parse`; typing and lowering compare full names, `Maybe` by `$variant_Maybe_N`
  shape; verify.rs #976 rule removed; root-module handles qualified too (`Ctx::handle_name`, test okkama-cli
  handles_1083). Step 1 done (Codex, reviewed; a241144ca): okkama-runtime-abi ext.rs + include/okkama_ext.h,
  Limits.extensions, ext::bind, Runtime.external, host/native_ext.rs (sync, scalars, views, text_new, bytes_new,
  fail, interrupted; contract faults stop and poison), 15 ext_tests, cost 0.25× std crc32. Step 2 done (Codex, reviewed;
  feature/1083-values): host/native_ext/values.rs (bigint, rat, arrays, maps, bytes_reserve, ?T; memory stop is a
  sticky OKK_STOPPED → Exhausted::Memory), ext_values_tests, fuzz target `ext` (hostile extension). Step 3 done (Codex,
  reviewed; feature/1083-states): native_ext/states.rs (Handle::External {type, shape, payload}, Shape::External(handle
  id, descriptor address); drop from External's Drop = release / sweep / teardown), ext_states_tests (real wrappers via
  okkama-compiler dev-dependency), fuzz `ext` states. Step 4 done (Codex,
  reviewed): native_ext/asynchronous.rs (Job, Cancellation, Pending over spawn_blocking; Completed: Output),
  host::NativeKey {Builtin, Extension} through start/poll/settled, Output::publish → Refusal, ext_async_tests (20);
  builtins keep start-then-cancel on a delivered cancellation (my fix). Step 5a done (Codex, reviewed;
  feature/1083-load): ext::load (dlopen, cache, validation incl. null callbacks), --ext/--no-native (okkama run/exec,
  sparrow, workers, REPL), OKKAMA_EXT_CHECK views, playground lists external natives; C sample in okkama-cli
  tests/extensions/c, tests extensions.rs (okkama-cli 11, sparrow-cli 1) run by CI's nextest job. I removed an
  unrequested `okkama test` alias. Step 5b done (Codex, reviewed):
  crates okkama-ext (+ __private shims, fake-host tests) and okkama-ext-macros; okkama-cli src/ext.rs (`ext
  declare`, one module per library); Rust sample tests/extensions/rust (excluded from the workspace, own lock);
  ruling: shared states release through `#[native(release)]` (always releases, also on Failure/panic), by-value
  shared T is a compile error; Rust `rat` deferred (no num-rational in the lock). Step 6 done (Codex, reviewed): blade
  src/native.rs (crate_dir inside the package, consent over the whole lock, build with stamp, cargo JSON artifact),
  manifest/lock/install/project; tests blade/tests/native.rs (7) + fixture tests/fixtures/native. Step 7 done (Codex, reviewed):
  examples/extensions/{imagekit,thumbs} (symlink okkama-rs for the SDK path inside thumbs/pkg), blade
  tests/extension_example.rs (CI nextest; Wave `rest` under GC stress), bench/micro ext-* cells (only with --only),
  docs/extensions.md, security-model §6. Left: Bible chapter 21 section on extensions (EN/RU), then close #1083;
  #1084 not started (only if it falls out). Deferred to the ABI freeze (owner's call on return): SDK license
  and crates.io publication of okkama-ext/okkama-port.
- [x] Web logging: #1179 researched (agent; design note on the ticket; decision in decisions.md), #1180 reworked
  (formatting → host non-blocking stderr buffer → StderrLogs, drain); step 1 formatting in progress (agent,
  feature/1180-format); step 2 host sink done (Codex, reviewed): okkama-runtime-core log.rs, sparrow-core
  host/native_log.rs, runtime/stdio natives log_write / async log_drain / log_dropped / log_buffer_limit;
  stdout::flush stays stdout-only, flush_with_logs at exit/report. #1181 done (Codex, reviewed): std/web/app.ok
  WebApplication(…, logger:) does Handling, web/internal/request_log.ok (shared with AccessLog), silent-logger fast
  path (mine); `// #1180` marks where listen() drains. Step 1 merged (agent, feature/1180-format: rat in
  machine words okkama-runtime-core/src/rat.rs, natives rfc3339_text (724) and json_quoted (725), LogLine/LogFields
  rewrite; line 0.86/1.46/1.97 µs for 0/1/3 fields, filtered call 31 ns; corpus sweep 365/365 same; ladder A/B
  within ±1.4% after a re-run of 11-ownership). Step 3 done (Codex, reviewed): StderrLogs (logging/stream)
  default of Logger, `async drain()` on LogWriting and loggers, dropped(), AppLogging.settle drains in both
  listen() paths, module overview std/logging.ok, okkama-cli tests/logging.rs (2). Web benchmark in Docker (ab -k,
  21.5k req/s): a line per request costs −21…25% (sync destination −13%); the sink was not the cause (batching
  kept, 0a348c260); likely allocation/GC in the server's heap → #1201 for the owner. #1179–#1181 closed. Found: #1199 EPIPE on stdout/stderr cannot be caught.
- [x] #1200 liveness map (found in Wave debug playground_run, recurred): Liveness::clear checks on/bounds first
  (d1839f4c4); CI and Wave green on d1839f4c4 — the whole release/068 passed the gate. #1083 closed.
- [x] Release 0.6.8 PUBLISHED (2026-11-29): GitHub Release v0.6.8, Latest, 20 assets (same set as 0.6.7), published
  07:16Z by Packages run 46232962731 (three platforms, release gate, Publish all green). The tag v0.6.8 was moved, with
  the owner's explicit permission for this tag only, from 966574f6f to main's tip 3b71c7eb0 (gate fix #1209 + Bible
  21.5.4 #1210); the remote tag was checked first (it still pointed at 966574f6f). The first tag run 46176064229 had
  failed its release gate (gate.yml fetched only the workspace's crates, blade/tests/extension_example.rs could not
  build examples/extensions/imagekit offline). Done earlier: PR #1208 (966574f6f), install-pgo 0.6.8, /man/
  (okkama-man 97f94b3), playground (okkama-site 8a7c7bb), Docs card (okkama-site 90489fd), #1191 and #1082 closed.
  Cleanup done: worktree p-068 (branch state/068-gate-ok), targets t-068 and t-068-codex, volume
  okkama-gate-target-p-068.
- [x] Bible 21.5.4 (EN/RU) "An extension from scratch" (owner's request for the 0.6.8 docs): Cargo.toml (cdylib,
  okkama-ext by path), lib.rs (#[native], extension!), cargo build, okkama ext declare, a .ok call under --ext with its
  output, .dylib/.so, Blade packaging, NativeFailure caught; checked on 0.6.8 (installed okkama 0.6.8, a fresh crate on
  the 0.6.8 SDK; the Blade route too); Bible rebuilt (build.py --check --pdf). PR #1210 merged (main 3b71c7eb0) and part of
  the published 0.6.8 (the tag is on 3b71c7eb0).
  Found: `okkama ext declare` output is not fmt-clean (no blank line between natives) → #1205.
- [x] Devil books checked against the v0.6.8 tag (966574f6f), local commits only: Codex Gigas 7a2e4e4 (VI.2, VI.14,
  VII.1, VII.9, 0.1, 0.2, 0.4, VII.2, VII.5, appendices; samples re-taken; 4470 pages), Malleus 1ac44e1 (current;
  five line references remapped; samples re-run, same but addresses/timings; 293 pages), Clavicula 40648b5 (current;
  70 listings identical). Findings → #1202–#1207. Still valid for the final tag 3b71c7eb0: 966574f6f..3b71c7eb0
  changes only gate.yml, CHANGELOG and the Bible, no code.
- [x] Release 0.6.8 prepared: version 0.6.8 (Cargo.toml, all locks incl. the sample crates'), CHANGELOG [0.6.8],
  Bible rebuilt (--std-index --check --pdf; preface line on `okkama agents`, #1191 step 4), reports
  okkama-docs/benchmarks/reports/2026-11-28-v0.6.8/{micro.html (+0.1%), report.html (cold ±0.0%, steady −0.2%)}.
  Devil books re-checked against release/068 (local commits 821c3ee, f68c52a, df1d951). Next: PR → main, merge, tag
  v0.6.8, GitHub Release, install-pgo, /man/, playground, cleanup; then the site's Docs page (#1191).
- [x] Release 0.6.8: micro A/B v0.6.7 (micro-tc/rel067) vs rel068 (d1839f4c4, worktree okkama-work/rel068,
  toolchains micro-tc/rel068-s1/s2), only-list micro-tc/only-rel068.txt (775 cells, ext-* excluded), log
  micro-tc/abba-rel068.log. Devil books re-check in progress (Codex Gigas by an agent; Malleus, Clavicula next).
- [x] #1081 helper processes (agent; feature/1081): std/os/port.ok (Port, PortReply, PortCodec, PortFailure; 10 std
  tests with sh helpers, 3 doctests), docs/port-protocol.md v1, crate okkama-rs/crates/okkama-port (serve, Server,
  Call, Reply, Failure, Value; own CBOR; 12 lib tests; examples text_helper, port_test_helper), examples/port (Rust
  and Python helpers; examples/check.py skips it), okkama-cli/tests/port.rs (builds the helpers with cargo into
  CARGO_TARGET_TMPDIR), Bible 21.5.3. Appendix C (`build.py --std-index`) is refreshed at release. Blade packaging of
  helpers waits for ABI step 6.
- [x] #1082 CBOR (agent; feature/1082): std/cbor.ok over std/runtime/cbor.ok (39 natives, IDs 681–719),
  sparrow-core/src/cbor.rs (no recursion), host/native_cbor.rs, tests sparrow-core/tests/cbor.rs (14), std inline 12+2,
  examples/cbor/message.ok, fuzz target `cbor`. runtime/cbor is PURE (playground allowed).
- [~] #1191 trial PASSED (fresh Opus agent, installed-like prefix, only `okkama help` → `okkama agents` → man): words.ok
  passes check, fmt --check, lint, 8 tests; transcript on the ticket. Doc fixes 3c86ccb17 (`let none`, module
  overview place, comparing through caps). Findings → #1196 (man for built-in types), #1197 (regex \p{L}, man of a
  group), #1198 (fmt --check diff). Left for the release: the site's Docs page and the Bible preface line.
- [x] #1189 style guide, draft 1 (agent; feature/1189): docs/agents/style.md (13 sections, 86 checked examples, 71 KB —
  kept: the growth is lint-clean examples with doc comments), okkama-cli tests/agents.rs checks the full guide.
  Findings: #1192 fmt and `test.case`, #1193 missing-docs on fakes, #1194 dropped futures run never (language.md
  corrected, a475e522c), #1195 lint rules for the guide (14). Open for the owner: Bible 25.7 `Section` writes from
  its constructor against std-principles; doc-note's "module overview" warning on a first documented enum.
- [x] #1188 language reference for agents (agent; 8945e8acf): docs/agents/language.md (50 KB, 31 checked examples),
  docs/agents/check.py (fences okkama / okkama,run / okkama,test / okkama,fail / okkama,ignore), Wave "Corpora" step.
  Findings fixed: LLM-GUIDE §8 arguments line. Bible ch.17 gap (unbounded type parameter answers no action) noted.
- [x] #1190 `okkama agents` (feature/1190): okkama-cli src/agents.rs (texts include_str! from docs/agents),
  `man::std_index`, help line and command entry; tests okkama-cli/tests/agents.rs (5). docs/agents/workflow.md,
  style.md (short form until #1189). README "Using Okkama with AI agents".

## Release 0.6.7 (release/067, from main 418da2b86): performance

**Release 0.6.7, 2026-11-28 (owner on vacation, authorized):** every v0.6.7 ticket closed (remainders POSTPONED:
#1182–#1186). Gate = CI + Wave green on 59acebe33 (local gate refused by the test-protocol hook). Micro A/B v0.6.6 →
release/067: −30.2% over 66 lang cells, none slower than +3% (okkama-docs/benchmarks/reports/2026-11-28-v0.6.7/micro.html).
Showcase vs v0.6.6: cold −27%, steady −41% (report.html there). Version 0.6.7, CHANGELOG [0.6.7], Bible rebuilt; then PR
release/067 → main, tag v0.6.7 on the merge commit, packages, install-pgo, /man/, playground (SPB 19), develop.

**Owner on vacation 2026-11-28 → ~2026-12-12; release alone in /loop (memory vacation-release-0-6-7).** Authorized:
merge PR release/067 → main, tag v0.6.7, GitHub Release, design decisions with Fable, close/postpone myself. Plan:
#1177, #1176 done → #1152 (Fable's design in hand: structure index known at birth) → #1151 (Fable design pending; naive sync explicit roots measured 02 +122%, 09 +36%) → #1178 done → #1151 → #1152 → #1150/#1153 → release process (micro A/B vs v0.6.6,
showcase, Bible, man, CHANGELOG, version, PR, merge, tag, release, install-pgo, cleanup). Line: worktree
okkama-work/p-1110 (feature/1110) → release/067 + wave/067-*.

Baseline: micro A/B v0.6.5→v0.6.6 (+0.5%, layout noise) and the showcase ladder report
(okkama-docs/benchmarks/reports/2026-11-27-v0.6.6/); per-ticket micro A/B against the v0.6.6 toolchains
(okkama-work/micro-tc/v0.6.6-s{1,2}). Board v0.6.7: Perf 1–10 (#1105–#1114), Perf 11–18 from the showcase
(#1146–#1153), book findings #1138–#1145. Perf tickets: lead + Fable; small low-risk chores may go to Opus agents.

- [x] #1178 floats: `small_eligible` admits Kind::Float and float add/sub/mul/div/neg/abs/sqrt/cmp and float constants
  (not `Convert`, whose fast path reads an int tag); 03-float 10.44 → 5.20 ms. Test okkama-cli small_ints
  `float_functions_get_small_int_versions_with_the_general_versions_results` (restart with live floats, a float
  overflow's trace, on = off). Remaining 03 gap: per-op finiteness checks (fsub/fcmp/branch after each op).
- [x] #1176 string slices: `Heap::text_chain` (SHARED and the storage is a BUFFER) guards `concat_text`/`concat_parts`;
  `text_buffer_write` asserts BUFFER; `substring` shares via `Heap::allocate_text_slice` when ≥ `SLICE_MIN` (64) and
  2×piece ≥ storage (`text_storage_bytes`: flat length or buffer room), never a view of a view. Tests
  `ops::strings_1176_tests` (5; mutations of the sharing and of the guard caught); micro cell `string-rest`.
  Ladder ±1.4%.
- [x] #1177 string chains: lowering `string_concat` flattens `a + b + c …` (as `collection_operator` does) into
  `InstKind::StrConcatN` / SPB `str.concat_n` (164, SPB 19); `ops::concat_parts` (one allocation; a part ≥ 256 B or
  SHARED/APPENDED/PREPENDED → pairwise `concat_text`; APPENDED when all but the last reach 256 B), `rt_concat_n`
  (JIT spills the parts, interpreter gathers them). Tests `ops::strings_1177_tests` (4, mutation caught), lowering
  `a_chain_of_string_plus_is_one_concat_of_its_parts_in_order`, mnemonics. 05-strings −16%. Owner chose the
  compiler over the ticket's JIT-only plan: consecutive concats are rare (1 pair in ~20 per program).
- [x] #1171 builders in the heap: `heap::BUILDER` cell (length, capacity, buffer: an ARRAY cell of length 0, a leaf
  the builder traces up to its length), inline push in the JIT, `Heap::builder_finish` in place when the cell fits
  (same class, large ≤ 1/8 room) else copy, spare buffers until the next collection (`Heap::spare_buffers`),
  `builder.sized` (SPB 19, opcode 163; `map` over range/array/dictionary via `Lowerer::source_count`, capped at
  4M); Builder payload and `payload_mut_unchecked` gone. Tests `heap::builders_1171_tests` (7, mutations caught),
  dispatch_537, mnemonics. Steady 10-app −14%, 11 −14%, 08 −8%, 05 −3%, 06 ±0; 08 footprint 28.4 → 21.1 MB.
  `filter` sized by its source rejected (06 −4…−6%, 10-app +5%).
- [~] #1150 collections: int sort by tagged words (`sort_natural` fast path, test `ints_sort_in_value_order_small_or_big`);
  large builder buffers are raw allocations resized by realloc (`Heap::builder_large`, `allocate_large_buffer`,
  `resize_large_buffer`, `take_large_buffer` → `large`, freed by the sweep when unreachable); 06-collections
  10.9 → 6.67 ms (target ≤ 6), 50 collections per 20 repetitions (40 before #1171 counted builder memory, 80 after;
  room given back by a shrink is uncounted).
  Left: GC share (~25%) and the closures' JIT code.
- [~] #1151 roots (Fable's design): vendored `cranelift-frontend` 0.137.0 (`vendor/cranelift-frontend`, OKKAMA.md) with
  `FunctionBuilder::set_stack_map_reloads`; jit.rs `reload_policy` (default: no reloads in synchronous functions with a
  loop; `SPARROW_CORE_RELOADS=always|never`). 07 −16%, 10 −7%, 06 −2.5%, 09 +4.8% (bisected: lambda#3's closure-calling
  loop), 08 unchanged (12.6 ms; target ≤ 10 not met: Fable's next lever is sealing an instruction's blocks early, so
  loop-invariant values stop going through loop-header parameters). Naive sync explicit roots: 02 +122%, rejected.
  Earlier: breakdown on the ticket; a per-(role, slot) code table measured no gain (+0.4%), not kept; the
  lever is the frontend's spills around calls (#1147's deferred own root slots).
- [~] #1152 ownership, Fable's design (structure index known at birth): step 1 done — `Resources::positions`,
  `array_structure`, `inherit_slice_structure` (from `ops::slice_array`, copied slices), `may_hold_identity`; test
  `structure_tests::a_copied_slice_inherits_its_parents_index_inside_its_range` (range mutation caught); 11 −7%,
  indexes built 1002 → 2. Next: the INERT header bit (bit 30) and a table-driven array scan.
  Earlier: breakdown on the ticket (GC ~40%, region transfer walk ~8%); 2× growth threshold measured
  (−4%, +6…21 MB footprint), not kept; first repetition ≤ 2× steady met by #1147. Steady ≤ 4 ms needs a model design.
- [~] #1153 memory: breakdown on the ticket (builder Vec doubling 4.2 MB on 08-roles → gone with #1171: 28.4 → 21.1 MB;
  collection floor #920; compile worker +2.6…4.4 MB); macOS `time -l` RSS of the `sparrow` binary reads ~1 MB (odd).
- [x] #1149 strings: known-ASCII allocation (`allocate_text_with`, `text_new_of`), char split, `match_starts` (direct
  search ≤ 256 bytes), one-pass replace (`allocate_text_filled`), `Runtime.scratch_{offsets,ranges,words}`,
  `heap::copy_text`; tests `ops::strings_1149_tests` (5, mutations caught). 05-strings 12.3 → 9.05 ms. Views for
  split pieces rejected (Fable: −1%, retention); latent: `concat_text` treats any SHARED string as a buffer — a
  guard (`text_chain`: backing has BUFFER) is needed before anyone builds flat-backed views.
- [x] #1174 marking: generic `trace_object<P>`, leaf kinds unqueued in `mark_and_queue`; test
  `heap::tests::leaves_are_marked_without_tracing_and_containers_still_trace_1174` (mutation caught); corpus under
  GC stress unchanged (457/457).
- [~] #1147 first-run compile: step 1 done (A5 no-std frontend, A1 exits by handler target + shared cold return
  from the second exit, A4 no check after int add/sub/mul without budget/polling); reverted: A2 (no check after
  rt_compile: regalloc loss on 09-closures), A3 (direct branch edges: 07-objects +32%); A6 (context reuse) no gain.
  Step 2 done: `emit_unit`/`codegen`/`install` split (2a, same code), `jit/background.rs` Pool (queue, steal,
  wait), `compile_ordinary`, `speculate` (depth 2, 64 pending), `take_pending` (stale rule), `background_allowed`;
  default 1 worker (2 were no faster, +3 MB more peak footprint). Tests: background_units_install_as_a_synchronous_run_compiles_them (stale
  mutation caught), a_runtime_with_units_in_flight_drops_cleanly; corpus identical 0/2 threads, also GC stress.
  Tests: ready_callees_tests::handlers_with_one_target_share_one_failure_exit,
  budgets SQUARE (mutations caught). Step 2 (background codegen, Fable's design on the ticket) next.
- [x] #1175 safepoint not-due check: `Runtime::safepoint` inline + `collect_at_safepoint` cold; `Heap.node_counters`
  (`pmap::memory_cell`, Heap !Send by the pointer); test `heap::tests::map_nodes_of_this_thread_bring_a_collection_due_1175`
  (mutation: node growth ignored, caught). Steady: 10-app −6.2%, 05 −7.2%, 06 −7.1%, 11 −2.8%, 08 −2%.
- [x] #1148 bigint add/sub: vendor/num-bigint (0.4.8 + `|` carries, 4-digit add step; OKKAMA.md), workspace
  `exclude = ["vendor"]`, `[patch.crates-io]`; test `heap::tests::bigint_addition_matches_a_reference_1148`
  (mutations caught); micro cell int-big-add + oracle. 04-bigint 205 → 118 ms (an ADCS asm variant: 104 ms,
  not taken: upstream wants Rust-native, num-bigint#314). Upstream PR: owner yes.
- [x] #1114 GC: steps 1–2 done (design Fable on the ticket): `OWNER_BIG`/`OWNER_PAYLOAD`, `CELL_WORDS`,
  `Liveness` (granule 4 KiB, cap 2^20), `Marker`, `Reserved { head, bytes, page, threaded }`, `thread()`,
  `dead_pages_unread`; poison after `release_empty_pages`. Tests `heap::tests::*_1114` (3, mutations: owner
  allocation, granule shift, poison skip, threading short — all caught). Corpus under GC stress vs base: 364/364.
  Step 3 (bump lanes) rejected by its gate: 10-app +0.8…+5.6% vs step 2 (cycles +5.6%), 05-strings +2…6%;
  reverted (numbers on the ticket). Burst's +1.1 MB allocated with owner classes is
  unexplained (not whole pages; a separate empty-page allowance did not change it).
- [x] #1146 closed: no start-up regression (A/B v0.6.0/v0.6.6/now); breakdown on the ticket; pre-main → #1173.
- [x] #1103 DB schema → std RandomState (Opus agent, feature/1103, cherry-picked): benchmarks in the ticket
  comment (scratchpad hbench), FastHasher `write` debug_assert (no text keys), integer writes mixed directly;
  tests `cargo test -p sparrow-core --lib 1103` (4, mutation-checked). Audit: no other FastMap with external keys.
- [x] #1113 small-int function versions (feature/1110; toolchains micro-tc/f1113a tagged, f1113b untagged):
  `jit::{small_eligible, Version, GENERAL_VERSION}`, `Jit::{general, general_ids, small_ints}`, Emitter
  `small`/`entry_args`/`restart`; `compile` makes the small version as the code, `rt_compile(f | GENERAL_VERSION)`
  the general one at the first restart. Test `okkama-cli/tests/small_ints.rs` (exact results at the boundaries,
  `% 0` trace, on = off; mutations: no overflow check, no entry guard, no range check — all caught). Sweep
  scratchpad sweep1113.py: 364/364. Micro baseline −60%, int-small −40%; 01-arith 10.8 ms. Not done: mid-function
  transfer (restart from the entry instead), versions of functions with calls or allocations.
- [x] #1112 OIR `inline` + `scalars` (feature/1110 line; design Fable; owner: accept the step-count shift):
  `ir/inline.rs` (`inline_leaves`, `inline_branched`, `has_cycle`, `INLINE_INSTRUCTIONS` 24 /
  `INLINE_BRANCHED` 64 / `CALLER_INSTRUCTIONS` 400, `Attr::Inlined` + verifier `grants`), `ir/scalars.rs`
  (candidates incl. block parameters; never split parameters an edge fills itself or of unwind targets),
  `cfg::renumber_values`; passes after tail-calls, PASSES has 10 names. Tests `tests/scalar_replacement.rs` (8,
  mutation-checked; the unwind-target rule has no unit reproducer, the examples corpus covers it). Corpus sweep
  script scratchpad sweep1112.py (examples+t/ with passes all vs without, verifier on): 364/364. Micro successor
  −76%, constructor −58%, for-loop −66%; 07-objects 8.4 → 5.4 ms; 10-app unchanged. Not done: in-place reuse
  (Fable: adds nothing after scalar replacement), materialisation of escaping candidates.
- [x] #1111 closed with its cheap parts (owner, 2026-11-27: the full builder redesign is #1171, POSTPONED): fast
  small-int text (fa3bd1836, ebebaf4e8 the length limit), empty builder → shared empty array (test
  `an_empty_builder_finishes_as_the_shared_empty_array`). 10-app 53.5 → 52.5 / 53.6 → 53.6 ms (two seeds),
  06-collections −1.5% / +0.5%: noise. Fable's design and the cost estimate are on #1111 and #1171.
- [x] #1110 closure entries (feature/1110; worktree okkama-work/p-1110, target t-1110; toolchains micro-tc/f1110a
  base, f1110b stage 1, f1110c both): closure layout `[Raw entry] ++ params` (`heap::CLOSURE_ENTRY` 8,
  `CLOSURE_CAPTURES` 16, `Heap::capture`), `CallTarget::Code`, the call site's entry fast path, `compile_entry`
  with `captures`, `Jit::{closure_ids, closure_entries, closure_requests}`, `Emit::closure_entry`,
  `CLOSURE_ENTRY_INSTRUCTIONS` 400. Stage 1 alone (only capture-less closures) was +2% on 09-closures: captured
  closures paid the entry test; stage 2 made it −23%. Tests `interp::tests::closure_entries_call_with_a_trailing_
  closure_past_the_register_arguments` (10 params), the inline-closure tests under GC stress; mutations (argument
  order, capture offset) crash. Agents merged on this line: #1139 #1141 #1142 #1144 #1138.
- [x] #1109 binary diet, closed by the owner with its first parts ("not a top priority"; the rest in #1170,
  POSTPONED): strip + symbols archive in tools/package.sh (771a3f470), core tables re-exported from runtime-core
  (8b52c1f24; −16 KB only: LTO had merged the copies), opt-level "s" for rustyline, pulldown-cmark, toml,
  libsqlite3-sys, brotli, brotli-decompressor, regex-syntax (−0.80 MB on Linux; SQLite alone −0.75 MB). The micro
  ABBA at N=4M does not fit std cells of milliseconds per iteration (the B campaigns failed): probe with --n 4000
  --runs 3 instead. Toolchains micro-tc/f1109{a,s,u}-s*. Slim build: no, it is #1154.
- [x] #1169 flaky listen-backlog test (feature/1169 0ba0eef5e): macOS reads SO_LISTENQLIMIT instead of counting
  peers (8 of 8 completed under parallel load); an Opus agent's first fix (1 s patience) failed under load.
- [x] #1108 shared failure exits + map registration (feature/1108; worktree okkama-work/p-1108, target t-1108;
  toolchains micro-tc/f1108m-s1 maps only, f1108x-s{1,2} both): `Emit::exits` keyed (function, inline fail block,
  handler index), `failure_exit`, `record_and_handle`; async bodies with explicit roots keep an exit per call.
  `register_code` (sorted splice of a function's maps, ordered insert of its range). Tests
  `register_code_tests`, `ready_callees_tests::calls_share_one_failure_exit` (one `trace` per handler context);
  `ready_static_target…` expects +2 branches (the compile path shares the call's exit). 10-app: code −22%, CLIF
  −14%, compile −10% (target −25% not reached); map registration not measurable at 34 functions; micro +0.3%.
  Compile profile script: scratchpad compile-profile.sh (SPARROW_CORE_PROFILE_COMPILE, sums of the marks).
- [x] #1107 stage 2 cold blocks (feature/1107; worktree okkama-work/p-1107, target t-1107; toolchains
  micro-tc/f1107c-s{1,2}): `check`'s failure blocks always cold (the `Emit::cold` flag of #1105 removed), cold
  allocation refill, compile-on-first-call, array index outside, int arith/compare/bitwise/not-neg slow paths,
  atomic intrinsic slow path. Not cold (frequent on real data): equal-length string compare, non-ASCII `StrLen`,
  structural `val.cmp`. Micro recursion −11.9%, method-call −8.1%, int-big +0.1%. Stage 1 (explicit roots for
  sync functions) prototyped on Fable's design and rejected with numbers (decisions.md); wave 067-a fixes in
  29bc8987a (dead `closure` helper removed, helpers test array literal, clippy).
- [x] #1168 (#1106 stage 3) shared instances (design and safety review: Fable): `heap::Canonical` (empty arrays per
  repr incl. ARRAY_BYTES, empty maps per (key, value) Repr, fieldless objects per shareable descriptor; marked in
  `collect_inner`, cleared in `Drop`), `Heap::{set_shareable, empty_array, empty_map, shared_object}`,
  `runtime::shareable_objects` (no fields, no destroy, not builtin, not held, no traced slot, no Error witness),
  `extend` refuses "the extension changes published object sharing". Substituted at construction only: JIT
  (`ObjNew`/`VariantNew`/`arr.new []`/`map.new []` as constants), interpreter, `rt_array` count 0, ops `MapNew`
  without entries. Tests `interp::tests::{shareable_types_and_shared_instances, shared_empty_values_stay_empty}`;
  mutations (no rooting, no Error exclusion) caught. Micro map-empty 39.37 → 7.33 ns, match −8.7%. Also: the
  no-JIT build's dead-code warning on `closure_words` (#1167) silenced.
- [x] #1167 (#1106 stage 2) inline array literals ≤ 16 (`INLINE_ARRAY_LITERAL`, `Emit::array_literal`, byte arrays
  PACKED eight to a word) and closures (`Heap::closure_words`, the `closure_new` layout; rt_closure's checks are a
  guard, else the helper). Tests `interp::tests::inline_array_literals_match_the_interpreter` (int with a BigInt,
  str, byte × sizes 0–17, JIT with GC stress too), `inline_closures_keep_their_captures_under_collection`;
  mutations (byte packing, a skipped capture) caught. Micro closure-create 14.32 → 5.49 ns, array-literal 12.42 →
  8.22 ns (the cell also pays two `%` and an index). Toolchains micro-tc/f1167-s{1,2}.
- [x] #1166 (#1106 stage 1) scalar inlining (feature/1106; worktree okkama-work/p-1106, target t-1106; toolchains
  micro-tc/f1166-s{1,2}): byte `& | ^ ~ << >> >>>`, `int.ushr`, `int.abs`, `sign` (int, float), `float.sqrt`,
  `bits` actions inline (`Emit::{small_count, tag_if_small, tagged_sign, slow_generic, fail_generic, bits}`, trap
  `GENERIC_SLOW_PATH_RETURNED` = 2). Tests `scalar_inline_tests.rs` (inline vs `jit.plain` on edge values, fast
  inputs never reach rt_exec; mutations clz offset and abs overflow caught). Micro byte 10.18 → 2.72 ns (−73%).
  Design of all three stages on #1106 (sub-issues #1166–#1168).
- [x] #1105 Perf 1 float fast paths (feature/1105; worktree okkama-work/p-1105, target t-1105; toolchains
  micro-tc/f1105-s{1,2}): `rt_scalar_safepoint` removed, float `+ − × ÷` finiteness by `x − x`, cold diverging slow
  path with `trap(user 1)` after `check`, cold `check` blocks inside slow paths (`Emit::cold`), `fcvt_to_sint_sat`
  after the range proof (Fable's review); test `float_arithmetic_fails_on_non_finite_results_and_handlers_take_
  the_failure`. Micro float 9.09 → 3.40 ns (−63%); full suite before the review fixes −1.9% (56 cells), short A/B
  after them (10 cells) within ±1.7%; 03-float steady 13.6 → 10.6 ms in Docker (−22%). Bench.run: 2016 → 1800 code
  bytes, stack-map words 31 → 16. rat cells move ±5% between the two seeds of one binary: the rat "+5%" of the
  0.6.6 A/B is layout. Fable's side question (a loop of caught float failures with no safepoint under
  --max-memory) has no source form: `catch error is Error` does not catch the RuntimeError (same on 0.6.6).

## Release 0.6.6 (release/066)

- [x] Release commit 0.6.6 (2026-11-27): version 0.6.6, CHANGELOG [0.6.6], fuzz/Cargo.lock brought up to the wasm
  dependencies (it lacked js-sys since #1124), Bible rebuilt (md/HTML/PDF, EN/RU); the owner confirmed the design's
  §9 answers («дада»). No release-wide micro A/B (per-change A/Bs in the CHANGELOG). Published with the release: the
  playground on the website (okkama-site playground/, rebuilt from the release commit).

- [x] #1127 workers (owner's decision 8; feature/1127w from release/066 9d42172fd, not committed; worktree
  okkama-work/hf-1127w, targets t-1127w and t-1127w-nd): `worker_emulated.rs` (replaces `worker_absent.rs`),
  `worker_wire.rs` (codec moved out of `worker.rs`), `Runtime::emulated_workers`, `State::WorkerBinding` without
  the host (`WorkerPoolRef`), `Loaded`/`FunctionInfo` Clone, `system_cpu_count` = 1 without the host (profile
  allows it), `permits_workers` without the profile refusal. Tests: `embedding_tests::workers_are_emulated_in_the_
  same_instance` (both builds), `one_processor_without_the_host`; playground_run
  `the_playground_emulates_workers_as_the_cli_runs_them` over `tests/playground/workers/` (6 programs, equal to
  the CLI's process workers); smoke: parallel map and worker output in wasm. sparrow_wasm_bg.wasm 3,846,641 bytes,
  1,887,848 gzip.
- [x] #1136 (feature/1136 from release/066 554a3f99c, not committed; worktree okkama-work/hf-1136, targets t-1136
  and t-1136-nd): `stdout::{with_tick, tick}`, `rt_poll` ticks; `Batching {Write, Window}`, `BATCH_BYTES`,
  `Receiver` (replaces `piece_sink`); `Limits::slice`/`Profile::slice`/`SLICE_PLAYGROUND` (= SLICE after
  measuring); sparrow-wasm `window` request field (`WINDOW_MS` 16), `version().profile.stopped` (`STOPPED`,
  wording awaiting the owner); tests in embedding_tests (poll hands over, stream and size bounds), stdout,
  sparrow-wasm; smoke: 6000 lines batched vs per write, the stopped worker prints `stopped`. Measurement in
  decisions.md. sparrow_wasm_bg.wasm 3,829,703 bytes, 1,881,648 gzip.
- [x] #1127 (parts without owner decisions; feature/1127 from release/066 acea75ebb, not committed; worktree
  okkama-work/hf-1127, targets t-1127 and t-1127-nd): `sparrow_core::run_tests_embedded`, `EmbeddedTests`,
  `TestSetup` (engine, stdin) threaded through `test_profile`, `piece_sink`; sparrow-wasm `test`/`test_streaming`
  (+ wasm `test(spb, request, sink?)`); `budget::tests::the_playground_offers_digests_macs_uuids_and_checksums`;
  playground_run: `the_playground_runs_tests_as_okkama_run_t` (38 suites: 13 Bible + 25 std, all equal),
  `the_playground_hashes_as_the_cli_does` (`tests/playground/digests/main.ok`); smoke.mjs: tests and digests in
  wasm. sparrow_wasm_bg.wasm 3,826,377 bytes, 1,879,943 gzip (+16.7 KB). CLDR on demand: done in #1125. Workers
  emulation (§9 #8) and the resumable scheduler (§9 #3) wait for the owner.
- [x] #1133 and #1128 (feature/1133 from release/066 d7e6c5d79, not committed; worktree okkama-work/hf-1133,
  target t-1133). #1133: `budget.rs` (`Reach::classify`, `PURE`, `SYSTEM_CONSTANTS`, PLAYGROUND `allowed` = stdin
  only) and `okkama-runtime-abi/src/catalogue.rs` (PURE/HOST lists, `effect`, counts 275/3/264); five family tests
  (`pure_family`), green in default and no-default builds with the companion test and the profile-consistency test;
  mutation (net back in Net) fails three tests. #1128: `ide::Answering` + `Inspection::analysed`, used by
  `lsp.rs` and okkama-wasm; unit test `answers_come_from_the_last_analysed_inspection` (mutation: record parsed
  fails it); `tests/playground.rs` completes `bottle.` after `std.coll` (failed before: the LSP offered nothing);
  `cli.rs` lsp_* green; Bible `build.py --check` without the replace: 249 examples, 0 failures (gate build of the tree).
- [x] #1134 + #1135 Playground streaming and reachable natives (feature/1134 from release/066 d7e6c5d79, not
  committed; worktree okkama-work/hf-1134, targets t-1134 and t-1134-nd): `Embedding::pieces`/`PieceSink`;
  sparrow-wasm `run(spb, request, sink?)`, `run_streaming`, `Decoder`, `version().profile.{interrupted,exhausted}`;
  `sparrow-core/src/reach.rs` (`functions`, `RUNTIME_CALLS`), `ProgramNatives {declared, reachable}`,
  `requirements` → `{refused, declared, files}`; playground_run streams and checks over examples/ that a refusal
  hit is named (315 programs, 47 stopped, all named); smoke.mjs: sink, stopped worker, texts, declared/refused
  (file program 8→4). sparrow_wasm_bg.wasm 3,773,197 bytes, 1,863,281 gzip (+8.3 KB; budget 2,000,000).
- [x] #1125 Playground runtime (feature/1125 from release/066, rebased on f5e49d602, not committed; worktree
  okkama-work/hf-1125, targets t-1125 and t-1125-nd): crate `sparrow-wasm` (run/requirements/provide/version/
  lastPanic, clocks from the page); `budget::Profile`/`PLAYGROUND`/`Limits::playground()`/`permits_workers`;
  `stdout::with_sink`; `run_embedded`, `program_natives`, `refused_natives`, `Heap::set_stdin`; `native/secure.rs`;
  runtime-core feature `cldr` + `provide_cldr`, `gunzip_checked`; `Uncaught`/`main_outcome` in runtime-core
  `failure.rs`; `okkama_compiler::commands::{compile, trace}`; okkama-wasm `build`/`builtSpb`/`failureText`;
  `okkama-cli/tests/playground_run.rs` (160 compared, 8 failing, 10 refused, all equal); `tools/playground/
  smoke.mjs`; CI wasm job and Wave `wasm` part. Size: sparrow_wasm_bg.wasm 3,749,216 bytes, 1,854,972 gzip (budget 2,000,000; okkama_wasm_bg.wasm 2,437,086 gzip). Owner's §9 #4, #6–#10
  provisional (decisions.md); no `--profile playground` flag.
- [x] #1122 follow-up (feature/1122b from release/066 9bbd43bce, not committed; worktree okkama-work/hf-1122b,
  target t-1122b): release/066 red after #1122. `Runtime::extend` loads an interpreter session's extension
  without the pointer-free proofs (3 session tests of the no-default suite; new
  `session_tests::a_session_on_the_interpreter_extends_as_on_the_jit`, fails with the fix removed); t/run.py
  `sparrow-interp-gc-stress` timeout ×10 (persistence/04 121 s locally on debug, CI ran out of 240 s).
- [x] #1130 and #1131 (feature/1130 from release/066 9bbd43bce, not committed; worktree okkama-work/hf-1130,
  target t-1130). #1130: `ops.rs` key walks on explicit stacks (`is_object_key`, `object_key`, `cmp_fields`,
  `owned_object_bytes`, `object_data_bytes`, `Fields` + `take_apart` for the drop; all out of line), tests
  `ops/key_depth_tests.rs` (100 000-deep key on a 1 MiB thread, default and no-default builds; 300 keys against
  the recursive definitions); mutations caught: compare order, no drop walk, recursive build (stack overflow).
  Micro A/B (toolchain.sh at seeds 1 and 2, release/066 9bbd43bce vs candidate, A1 B1 B2 A2, n = 25 000 and
  100 000, 5 runs, 14 map cells): round 1 +1.5% (map-long-key +4%, the new walks inlined into `cmp_other`); with
  them out of line, round 2 −0.6% geomean, slope −0.9%, every cell within ±7% and within the protocol's noise
  (map-miss +3–4% in both rounds, inside its band; worth a look in the release A/B). Toolchains and results in
  okkama-work/micro-tc/1130-{base,cand}{1,2}, 1130-results (round 2) and 1130-results-round1.
  #1131: i686-unknown-linux-musl build of sparrow-core's no-default suite (rust-lld, host target added with
  rustup), run in `linux/386` alpine containers by module filter and per integration file: every lib module and
  all 13 files pass after the fixes (`budget` 155 s emulated in the gate profile). Found: 1 GiB VM stacks exhaust
  the 32-bit address space (`STACK_BYTES` 128 MiB on 32-bit), `length_tests` 64-bit only, and a #1122 regression
  in the no-JIT build (a session on the interpreter refused every extension: pointer-free proofs). Wave `wasm`
  part runs the i686 suite on the runner (gate profile).
- [x] #1122 Interpreter 3 (feature/1122 from release/066 29d0bf49e, not committed; worktree okkama-work/hf-1122,
  target t-1122): `interp::resume` (registers in the Future's frame, `RESUME`, a step per resumption), await,
  await.take, region/resource settle and settle_unwind, `rt_complete`; `Loaded::without_pointer_free` +
  `Heap::relayout` for the interpreter; `Interp::depth`/`reentries` (`REENTRIES` 200 on wasm32); the #1122
  `#[ignore]`s of #1124 removed (26 tests; all pass on the no-default-features build); `tests/mnemonics/async.spa`,
  coverage test now all 142 mnemonics. §6.4 confirmed: the JIT recorded an async body twice after a suspended
  `region.settle_unwind`; fixed (`Emitter::check` passes the heap frame), ticket #1132. Also fixed: #1129 broke
  `jit::ready_callees_tests::lazy_compilation_failure…` (it dropped a memory budget between runs; now a large
  one). Tests: `interp::tests` 28, 9 mutations caught. Corpus (release, cage): t/ 142 identical on the JIT and
  both interp configs (no skips); examples 263 identical (differ.py now runs a directory's programs serially:
  examples/fs share files); bench/micro check 749/773 on the interpreter, the 24 cage failures the JIT's;
  conformance on the interpreter (okkama-dev) 1075/1075. Micro A/B async cells (toolchain.sh seed 1, A B B A,
  n=10⁵): geomean +0.3%, all within ±2.7%. The async exception line is gone; the Wave's sparrow-interp branch and
  the gate's interpreter step are blocking. Toolchains okkama-work/micro-tc/1122-{base,cand}.
- [x] #1129 (feature/1129 from release/066 cd4548694, not committed; worktree okkama-work/hf-1129, target t-1129):
  `Budget::polled` fixed in `start_budget`, `Runtime::polled()` read by `jit::compile`, `interp::step`,
  `intrinsics::sort_natural`; refusal text `polling_fixed`; test `interp::tests::the_polling_of_a_runtime_is_fixed…`
  (three budget pairs, JIT = interpreter; 2 mutations caught); sparrow-core `--test budget` and `runtime::` green.
  JIT code unchanged when budgets do not change between runs (no A/B). `bench/micro/toolchain.sh`: fetch step
  (exit 3) and build step (exit 4); end-to-end build checked.
- [x] #1123 Interpreter 4 (feature/1123 from release/066 32f74e98b, not committed; worktree okkama-work/hf-1123,
  target t-1123): `okkama-rs/tools/engines/{differ.py, interp-exceptions.txt, test_differ.py}`; t/run.py configs
  `sparrow-interp`, `sparrow-interp-gc-stress` (×4 timeout, exceptions → "skipped" with reason); wave.yml
  conformance matrix `[sparrow, sparrow-interp]` (interp `continue-on-error`, `--adapter-env
  SPARROW_CORE_INTERPRET=1 --timeout-scale 4`, `differ.py ocs`, corpora with the interp configs and `differ.py
  run examples`; actionlint clean, not yet run on GitHub); gate.sh step "interpreter" (informative); okgen
  `--engines sparrow,sparrow-interp`; mutants.sh JIT mutant `sparrow-jit` (+ `MUTANTS_ONLY/TARGET/OUT`); fuzz
  exec `OKKAMA_FUZZ_DIFFERENTIAL=1` (`linking::differ`, test in okkama-compiler `fuzz_lowering`). Local runs:
  conformance on the interpreter (okkama-dev, gate-like) 986/1075 PASS, 89 async refusals explained, 0
  unexplained; t/ 142 files on sparrow + both interp configs: all ok, 3 async skipped (213 s, cage); differ.py
  examples: 211 same, 52 async excepted, 0 differ; okgen 30 seeds clean: 0 disagreements; mutants.sh
  sparrow-jit: 8/30 seeds disagree, minimized to 1 statement. Found by the fuzz differential test: a deep
  recursion stops on steps under the JIT and on memory under the interpreter (§6.3, `either:` exception).
  Docker volumes okkama-gate-target-hf-1123{,-mutants}; results in okkama-work/ocs-1123.
- [x] #1121 Interpreter 2 (feature/1121 from release/066 c828a2d62, not committed; worktree okkama-work/hf-1121,
  target t-1121): handlers and `catch` in `interp.rs` (`unwind` returns whether a handler caught; `fail!` in the
  loop resumes there; `jump_then!` shared by catch and the lookups); `sparrow_core::{Engine, Observed, observe}`,
  `Runtime::use_engine`; okkama-runtime-core `stdout::{capture_streams, write_error}` (natives.rs stderr goes
  through it); `okkama-cli/tests/differential.rs` (t/ 49, 16 examples, conformance run failures 58 that build,
  step parity on 3 programs × 5 budgets); `sparrow-core/tests/mnemonics/*.spa` (6 programs) and
  `interp::tests::every_synchronous_mnemonic_runs_on_both_engines` (dynamic coverage, test-only recorder in the
  loop; async mnemonics and `fut.spawn` wait for #1122). Tests: `interp::tests` 24, differential 4,
  `stdout::tests::capture_streams…` 1; 11 mutations caught. Corpus (release, cage, JIT/interp/interp+GC):
  t/ 139/142, examples 211/263, conformance run failures 55/58 same, the rest async refusals, 0 differ;
  bench/micro check 621/773 on the interpreter (128 async, 24 cage-only on both). JIT path untouched (no A/B).
- [x] #1124 Interpreter 5 (feature/1124 from release/066 c828a2d62, not committed; worktree okkama-work/hf-1124,
  target t-1124; baseline worktree okkama-work/hf-1124-base + target t-1124-base, both to remove): sparrow-core
  features `jit` and `host` (default), okkama-runtime-core `native` = `providers + host + zstd + brotli +
  crypto`, okkama-native `aws-lc`; `clock.rs` (std::time natively, virtual timeline on wasm32: `install`,
  `skip_to`), `io.rs` split (portable part + `wait_tokio` / `wait_sleeping` / `skipping`), `worker_absent.rs`,
  stoppable merge sort under `panic = "abort"`, budget math in i64; decisions.md #1124 has every gate and the
  recursion audit. `cargo check -p sparrow-core --no-default-features --target wasm32-unknown-unknown` clean (no
  tokio, cranelift, libc, aws-lc, rusqlite, zstd, brotli in its tree: 130 crates); `cargo check` clean (lib and
  tests) for default, none, `jit`, `host`; runtime-core providers/providers+crypto/host/zstd/default clean;
  okkama-compiler + okkama-wasm wasm32 still clean. Tests without defaults, run locally by module filter: lib, every module
  (all modules; 7 async tests ignored #1122), integration all 13 files (19 ignored #1121/#1122, compile limits
  and ready_callees JIT-only); `timer_wait` on the Tokio and the sleeping wait (`--features jit`); mutations
  caught: no interrupt look in the sleeping wait, waker not notifying, unstable merge. Default build: `cargo tree
  -e features` of okkama-cli/sparrow-cli identical for every external crate (only the three crates' new feature
  names); corpus A/B of gate builds (release/066 c828a2d62 vs candidate, cage, scratchpad compare.py): t/ 142,
  examples 333, std -t 125 (every 4th module), conformance 1075 cases: exit, stdout, stderr identical, 0 flaky;
  SPB of 2121 files identical. Wave part `wasm` and a CI "Playground wasm" step added, not yet run on GitHub
  (clippy of the no-default combinations is first checked there). Cargo.lock gains js-sys (getrandom `wasm_js`
  on wasm32 only).
- [x] #1120 Interpreter 1 (feature/1120 from release/066 39a627b67, not committed; worktree okkama-work/hf-1120,
  target t-1120): `sparrow-core/src/interp.rs` behind the seam `Runtime::invoke`/`Runtime::resume` (runtime.rs;
  the six entries of tasks.rs, intrinsics.rs, failures.rs ×2, runtime.rs ×2 go through it) and the root branch in
  `Runtime::safepoint`; `SPARROW_CORE_INTERPRET` read in `Runtime::assemble` through `env_switch`; devtrace
  category `interp`. 141 instructions: 74 `generic` → `rt_exec`, 12 `failure_or_region` → `rt_failure_op`, 48 own
  branches (142 / 75 / 55 since #1122, #1145), 7 refused (catch, 6 async). Moved out of jit.rs: `program::{generic, failure_or_region, suspends,
  dispatch_table, role_slot_is_async}`, `texts.rs`. Tests: `interp::tests` (19, in-process JIT/interpreter/GC
  stress comparison `engines`), 21 mutations of interp.rs/runtime.rs each caught. Corpus (release build, cage):
  t/ base+op+lang+gen 135 same / 7 refused / 0 differ, under GC stress the same (persistence/06 needs 105 s vs
  31 s); examples 133 same / 130 refused / 0 differ; SparrowBook examples and sparrow-core/sparrow-cli .spa: all
  without handlers/async identical; bench/micro check.py 560/773 pass on the interpreter (61 handler and 128
  async refusals, 24 cage failures shared with the JIT). Switch off: t/ 142 and examples 263 byte-identical to
  release/066, micro check failures the same set. Micro A/B, JIT path (okkama-dev, toolchain.sh builds of
  release/066 39a627b67 and the candidate at seeds 1 and 2, n=10⁵, 5 runs, A B B A per seed, plus a 25k/100k
  slope round on seed 1): 12 cells (map-index/-replace/-plus/-miss/-literal, string-concat/-length/-split,
  byte, byte-search, closure-call, recursion), geomean −0.2%, every cell within ±4% (string-length +5.5% on
  seed 1, +0.3% on seed 2: layout). Interpreter/JIT, marginal ns per iteration (slope 20k→100k, seed 1):
  baseline ×8.4, int-small ×8.5, float ×6.2, recursion ×19.2, method-call ×16.9, closure-call ×12.7, role-call
  ×16.4, array-index ×8.9, map-index ×2.0, string-concat ×2.1, string-length ×6.3; geomean ×7.9 (design target
  ≤10×). Toolchains okkama-work/micro-tc/1120-{base,cand}{,2}, results okkama-work/micro-tc/1120-results.
- [x] Playground follow-ups #1115–#1119 (feature/pg2 from release/066 342cc7322, not committed; worktree
  okkama-work/hf-pg2, target t-pg2): `std.…` completion over `ide::StdTree` (DiskStd for the LSP, BundledStd in
  okkama-wasm), parity with `okkama lsp` in tests/playground.rs (#1115); `compiler/src/host.rs` (Clock,
  dev_output) and `ModuleLoader::identity`, devtrace inert on wasm32, grep test `host::tests` (#1116); one caret
  in a successor's completion detail (#1117); `lastPanic()` and `version().passes` (#1118); imported files named
  relative to the current directory (`source::display_name`), LSP relay from the importer's directory, parity
  test on root-relative paths with imported diagnostics (#1119). No expected outputs changed (Bible, t/,
  conformance); SPB unchanged by the naming (checked on 19-shop from two directories).
- [ ] The playground page is built on the website (repo okkama-site, `playground/`), committed locally as
  e913d3f, not yet published; rebuilt per release with `playground/tools/build.sh CHECKOUT` (wasm-bindgen
  0.2.130 in okkama-work/tools-wasm). Uncommitted there: worker.js reads `lastPanic` after a trap, playground.js
  takes the passes from `version().passes` and maps the `folder` kind; `pkg/` rebuilt from hf-pg2.

- [x] #1078, Rust side (feature/1078, not committed; worktree okkama-work/hf-1078, target t-1078): the compiler
  builds for `wasm32-unknown-unknown` (`cargo check -p okkama-compiler --target wasm32-unknown-unknown`).
  okkama-runtime-core feature `native` (default) gates `native`, `host`, `data` and their dependencies; the
  compiler depends on it without default features. `okkama_compiler::commands` renders what check, fmt,
  tokens, ast, ir and build report (`Finding`, `Report`), used by okkama-cli (main.rs, doctest.rs gate, ocs.rs)
  and by the new crate `okkama-wasm` (cdylib + rlib; `Workspace` = loader over the embedded std and the page's
  files; JSON API, decisions.md #1078). Parity: `okkama-cli/tests/playground.rs` (130 files: t/ 51, Bible
  rejected 69, std 6, fixtures `tests/playground/` 4): check, fmt, ir (all passes and `--after fold`) identical,
  spa = disassembly of the CLI's SPB; eleven mutations of the wasm side (loader order for std and non-std
  files, import dirs, self-import, test-mode imports, profiles, stderr trim, fmt newline, warning code, `after`
  ignored, build profile) each fail it; two of commands.rs (merge dedup, errors-only) fail its unit tests. Corpus before/after (release builds, release/066 994aa8603 vs the candidate): SPB of 1549 built
  programs byte-identical (std -t 499, t/ 51, examples 264, okkama-rs/examples 13, Bible 181, conformance 541),
  check and fmt output identical on all 2220 files, tokens/ast/ir (8 variants) identical on 420 files. Release
  wasm 10.1 MB; after `wasm-bindgen --target web --remove-name-section`: 9.6 MB, gzip 2.40 MB, brotli 1.74 MB
  (std text 5.97 MB of it, code 3.5 MB). Node smoke test of the nodejs build: every export answers; check of
  std/http/server 0.33 s. wasm-bindgen-cli 0.2.130 installed into okkama-work/tools-wasm (not on PATH). Not yet:
  the site page, the CI job (proposed in the report), `std.…` path completion in the playground.

- [x] Release commit 0.6.5 (2026-11-27): version 0.6.5, CHANGELOG [0.6.5] with summary and compare links, Bible
  rebuilt (md/HTML/PDF, EN/RU), micro report `okkama-docs/benchmarks/reports/2026-11-27-v0.6.5/micro.html`
  (rc1 fa572a909 vs v0.6.4, −1.0% over 75, both built by toolchain.sh at seeds 1 and 2; the final A/B on
  026f0ea13 was cancelled by the owner so the performance audit could use the machine). First release through
  the trunk-based flow: release/065 → develop (nightly gate) → pull request into main → tag on the merge commit.
  Performance audit (Fable) in `okkama-docs/runtime/perf-audit-2026-11-27/` — ten tickets proposed for after 0.6.5.
- [x] #1102 (feature/1099 rebased on release/065 6e13e1d1e, not committed): a discarded Future of an ordinary async
  call runs nothing (lazy, Bible §20.1) and its scope releases the fresh arguments it owns (#587). A bound async
  action's (`call.fn`) Future was never tracked, so its argument leaked (`destroy 12`/`13` never ran). `emit`
  now tracks it, and `futures::awaited_temporary` takes `call.fn` (driver unless its `fn.closure` is in the function
  and names a non-driver). Corpus SPB vs #1099: 34 of 2279 differ (std net/mail/http/web/fs, their examples, 9 web
  micro programs). Docker std -t of the 12 changed modules: same pass/fail on both (web/routing and fs/root have
  1 failure each on both). Micro A/B (n=10⁴, 5 runs, quiet round A3 B3 B4 A4): web cells within −2.7…+2.6%
  (session-lifecycle +2.6% the largest); the first round's A2 was under host load (Spotlight). Toolchains:
  okkama-work/micro-tc/1102-cand against 1099-cand (= release/065 code).
- [x] #1100/#1101 (feature/1100, not committed): `wave.yml` part `debug` and `ci.yml` job `debug` ("Tests
  (debug)"): `CARGO_PROFILE_DEV_DEBUG=line-tables-only cargo test --locked --no-fail-fast -p okkama-compiler -p
  okkama-cli`, caches `wave-debug`/`tests-debug`; not yet run on GitHub (first run: time, disk, the linearity
  check's refusals). `okkama-cli/tests/tree/mod.rs` (`okkama()`, `OKKAMA`, `std_dir()`, `root()`) is the one way
  tests start okkama; `cli.rs` `tests_run_okkama_with_the_std_of_this_tree` guards it. Bible §19 lock section
  (EN/RU) has the `in blade.lock` line.

- [x] #1099 (feature/1099, not committed): `BodyLowerer::emit` tracks `call.fn`/`call.cap` results (not Futures);
  `lowering::untrack_borrowed_results` drops the track where the census reports no creation; the census is
  computed once and passed to `statics::make_static(module, census)`; skipped for `okkama check`. Release
  compile of std/http/server.ok -t: 460 ms on both (a second census cost +80 ms before sharing). Corpus SPB vs
  release/065 (2279 programs that build): 14 differ, all HTTP/web, 34 new tracks, every one after
  `ClientResponse::Exchange.history` (an `@ExchangeHop` field wrapped in a new `Sequencing` adapter per read).
  bench/micro check.py on 99 closure/cap programs: same as release/065 (10 cage-only fs/process failures).
  Micro A/B (okkama-dev, toolchain.sh builds of 57da2e6c2 and the candidate, n=10⁴, 5 runs, A1 B1 B2 A2), the
  two programs whose SPB changed: http-cache-response 37018/37369 → 36883/36732 ns, http-connection-policies
  98698/98955 → 98735/99769 ns: within noise. Toolchains in okkama-work/micro-tc/1099-{base,cand}. Tests: tweed_ownership (4, sync+async), statics
  `closure_and_cap_results_are_tracked_only_when_they_are_new`; #1093's census test now also drops the new track.
- [x] #1098 (feature/1098, not committed): `lowering/natives.rs::check_abi`, called from `lower_native`, refuses
  a native whose canonical symbol is in the ABI table but whose parameters, result or asynchrony differ
  (semantic error at the declaration); unknown symbols stay the runtime's. `okkama-runtime-abi`
  `Native::signature_text` is public for the message. Sweeps: 16656 std/runtime native mutants (14751 codegen
  failures without the check, 0 with it); fuzz run 45896662080's exec + analyze corpora (5581) linked against
  std: 0 codegen failures.
- [x] #1094/#1095/#1096/#1097 (feature/book, not committed): `okkama-devtrace/src/env_switch.rs` is the one
  switch implementation (pub; re-exported as `okkama_compiler::env_switch`, `sparrow_core::env_switch`; a `use` in
  both CLIs; a dev-dependency of okkama-runtime-core); the five copies are gone. devtrace `requested`: a blank
  `OKKAMA_DEV` category list is off. Default-on pins: `okkama-cli/tests/env_switches.rs` (`OKKAMA_TRACE` under
  run/exec), `sparrow-cli/tests/cli.rs`, `sparrow-core/src/program.rs` `switch_tests` (POINTER_FREE, INT_RANGE).
  Blade `report(root, installed, locked, new)` adds `… in blade.lock` lines for lock changes `pkg/` already has.
  SPB verifier: "a rotation needs a count"; `analysis_bytes` prints the computed bytes. `run_executable` returns a
  failed `configured_runtime` as `ExecutionError::Load`, `core_described` prefixes run_described's load error
  with `okkama:`.

- [x] #1093 (feature/dbg, not committed): `ir/linearity.rs` takes a call result as a resource only where the
  census reports a creation site (`Calls::of` runs `ownership::analyze` once per module, only when some function
  has a resource-typed candidate; resolution shared through `ownership::resolved_call`); a call whose callee
  adopts the parameter owns the fresh argument, also on its unwind edge (`Calls::adopted`); a branch moves an
  argument's ownership state into a resource-typed block parameter (`flow`); the dead `await.take` owner branch
  is gone. `ir/statics.rs` removes the regions it empties (`regions::elide_among`): with `OKKAMA_IR_PASSES=statics`
  37 corpus programs were refused "may still be open" before (a `resource.leave` before `region.leave R` failed
  to the outer handler; empty region, no leak; since #1058 ran the pass alone). `LoweringError::Internal`
  messages are bare, Display adds the prefix (CLI, `okkama check`, doctests print the kind once). #1073's two
  refusal tests now also make `Res.read` borrow its receiver (an adopting callee owns the argument). Corpus with
  `OKKAMA_VERIFY_OWNERSHIP=1`, release build, passes `all`/`none`/`statics`: std -t 499, t/ 49 + t/gen 93,
  examples 264 (69 intentional rejects), conformance 601 compiling cases (474 expected rejects): 0 refusals, 0
  ICE; SPB under `all` byte-identical to release/065 on 1382 files. Found: #1099 (a discarded `call.fn`/`call.cap`
  result that is a new resource is never destroyed; the check refuses it). Not run: the debug workspace suite.
- [x] #1090 + #1091 + #1092 (feature/fuzz2, not committed): `contracts.rs::thrown` checks that an error case's
  fields are exactly the raised payload (the legacy `$tag` layout, unemitted since #290, used to load; a
  crafted one read `x` as the tag, 0); an intrinsic's contract errors name the intrinsic; `intrinsics::raised`
  and runtime-core `raised_fields` removed. Fuzz `exec` links against the repository's std
  (`support/linking.rs`, `StdTree`, one parse per module and process, plain names only) and shares `run`
  with `tests/fuzz_lowering.rs`. `tools/test-python.sh` (9 test_*.py, ~17 s) in CI job "Tool tests" and the
  Wave's maps job. Tests: okkama-cli `--test intrinsic_contracts`, okkama-compiler `--test fuzz_lowering`.
  Not yet seen on Linux: the Python tests and the exec target with std (Fuzz dispatch).
- [x] #1088 + #1089 + #1050 (feature/fuzz, not committed; fuzz run 45890980218 on 08a63b30b):
  `lowering/intrinsics.rs` `Site::refuse` makes every shape the runtime needs a semantic error at the intrinsic
  (error enum and its first case, result object with the receiver's type-parameter count, helper field, cap field
  and action); `core::ArraySequence` missing stays internal. Swept 653 mutants of the eleven intrinsic modules
  (production and test mode): no internal error. Fuzz `exec` lowers through `support/linking.rs`
  (`lower_linked`, a loader with no modules) instead of unlinked `lower_program`. `tools/fuzz/coverage.sh`
  replays coverage with `detect_odr_violation=0` (cargo-fuzz run's default; SQLite FTS3/FTS5 `aiOff` false
  positive). Crash inputs in `okkama-rs/fuzz/regressions/<target>/`, copied into the corpus by `run.sh`,
  replayed by `tests/fuzz_lowering.rs`. Not verified on CI yet: a Fuzz dispatch on the pushed branch must
  show `coverage/spb.txt` and `coverage/exec.txt` with TOTAL.
- [x] #1086: `bench/micro/toolchain.sh WORKTREE OUT [LAYOUT_SEED]` (release cfg, rust-lld `--shuffle-sections=*=SEED`
  via rustc's gcc-ld wrapper; refuses seed 0 = random and a devtrace binary); `report.py` `binary_spread` per cell
  (per-binary geometric medians by `toolchain.binary_sha256`), band = 2 × max(series spreads, binary spreads),
  devtrace campaigns incompatible. Seeds 1 and 2 of 6d84de2fd: different binaries and symbol order, same checksums.
- [x] #1085: `bench/micro/support/harness.ok` — `Measurement.elapsed_since` holds the closing clock read; `start()`
  runs it once before the start instant. Constant in the interval (slope over N=25k/100k, 3 interleaved rounds,
  rc 6d84de2fd): baseline no-inline 1.25 → 0.38 ms, default 0.025 → 0.002; async-await default 1.40 → 0.51,
  no-inline 1.36 → 0.46. A quiet warm call of `finish` itself measured worse (0.76/0.87 ms) and was dropped.
  The async rest (~0.5 ms with inlining) is outside the harness.
- [x] #933 (feature/933, not committed): `code_memory` places every function on a page of its own at
  `shift` bytes (`CodeMemory::new(shift)`, `Region::written`, skipped pages untouched); `Jit::new` reads
  `SPARROW_CORE_CODE_SHIFT` through `env_switch::bytes` (refuses a malformed value), `Jit::with_code_shift`;
  devtrace event `jit` "code placed". `bench/micro/run.py --placements` (every placement in every round,
  `layout`/`layout_spread` per cell, placements part of compatibility), report.py shows the layout spread.
  Numbers (okkama-dev, n=10⁶, 5 runs): release/065 — moving JIT code (base +4/8/12/16/20/36 KiB, shift
  64/128/1024/2048, 64 KiB granule) keeps array-plus 58–59, float 8.8, map-replace 376–385 ns; v0.6.1 —
  array-plus 75.7–79.1 ns on every JIT placement vs 60 with `NO_INLINE=main`, unchanged by heap page
  alignment, malloc padding and stack shifts, gone after an unrelated Rust edit (62.9/63.8): the AOT binary's
  layout. `NO_INLINE=main` adds ~1.4 ms of lazy compile (`Measurement.finish`) to the timed interval. No PMU
  in the Docker VM. Proposed tickets: harness pre-compile of the finish path; link-order perturbation
  (lld `--shuffle-sections`) for the AOT layout lottery.
- [x] #1072 (feature/1072): `Emitter::instruction` (sparrow-core/src/jit.rs) compiles `unreachable` as a trap
  (`jit::UNREACHABLE`, "Unreachable code reached", a program error a handler catches); SparrowBook table text.
  No corpus SPB holds opcode 145 (1245 programs of std -t, examples, bench/micro; 552 of t/ and conformance).
- [x] #1074 (feature/1074): `Jit::spread` (sparrow-core/src/jit.rs), one Cranelift adapter per arity over 8,
  called by `jit::invoke`; `rt_call_closure` takes a vector past 8 words; `Invocation::capture_count` has no
  width limit; `closure_call` calls wide closures directly. No corpus program has a closure over more than 8
  parameters or a `call.fn` with 7+ arguments, so no emitted code changes; the closure helper's path for
  async and 3+ captures runs as before: std `run -t` 395 modules, examples 75, bench/micro check 773, t/ 142
  files (50972 checks) identical to release/065 (0269ef0e7) in the cage.
- [x] #1076 (feature/1076): `Program::stub_fields` (okkama-sparrow/src/verify.rs), `Loaded::may_hold_stub`
  (sparrow-core/src/program.rs), `Emitter::bound_field` for `obj.get`/`variant.get` (a #541 accessor of such a
  field stays a call); a `bool` stub reads `true` (`$pending`, #271), any other stub fails the program; map keys
  and the debug natives refuse or read the stub as unbound; a session runtime checks every field. Checked
  reads: 55 of 180696 field reads in bench/micro (2 of 774 programs), 407/58854 in examples, 203/97604 in std
  tests; load cost 10 ms over 1245 programs (0.7% of their verification). Blast radius vs release/065
  (0269ef0e7): conformance full-release 1075/1075 on both; std `run -t` 395 modules, examples 75 identical
  (cage and Docker); Bible examples, bench/micro check, t/ identical.
- [x] #1077 (feature/1077): closure captures in first-use order. `Checker::outer_view` gives a nested
  anonymous action the enclosing body's locals plus the names it has not captured yet (`Outer::inherited`);
  a use records a pending capture, which `Checker::resolve_captures` turns into a capture of the enclosing
  body after the nested one is checked. Before, `visible()` captured every outer name in HashMap order, so
  nested closures over-captured and their SPB varied run to run. Compile sweep (2382 files, std -t, t/ with
  t/gen, examples, conformance, Bible examples): exit codes as release/065; SPB differs in 22 files, all with
  nested closures (16 were already nondeterministic on release/065), their runs print the same; three branch
  sweeps byte-identical.
- [x] #1025 (no code): the 0.6.4 async slowdown is not a regression. The rc2 micro toolchain
  (`okkama-work/micro-tc/v0.6.4`, okkama b80691b5…, measured in r064c/d) was built without
  `--cfg okkama_release`, so devtrace is compiled in (`OKKAMA_DEV=runtime` writes `counters.json`; a
  release build writes nothing): its gates in `Runtime::future_new`/`run_body` (span + count),
  `rt_future_new`/`rt_await_take`/`rt_complete` and `Heap::allocate`/`allocate_class` run on every
  iteration. Same source 29c3dc84a, okkama-dev, marginal ns/iteration (slope between N=25 000 and 10⁵,
  5 interleaved rounds, two seeds): release cfg vs devtrace in — async-await 42.07/42.23 vs 44.09/44.31
  (+4.8%), spawn +2.5/+1.4%, event-wake +2.7/+2.0%, cancel +2.8/+2.2%; the rc2 binary itself +3.0…+4.1%
  on async-await, also when it runs SPB built by 7fb98e01f. 7fb98e01f → 29c3dc84a, both release cfg:
  async-await −0.6…+1.0%, spawn −1.3…+3.2% over six runs; #1009/#1011/#1013 points (44a4b151b, d1d2b17c5,
  486af1b02, 94eba7fb9) within −0.4…+1.6% on async-await. The hot loop takes no `rt_exec` (stats: helpers
  future_new, await_take, complete only), so #1009's `catch_unwind` is not on it. JIT placement spread on
  release/065 (`SPARROW_CORE_CODE_SHIFT` 0/64/1024): 1.1% async-await, 1.0% spawn. At N ≤ 10⁵ the timed
  interval carries a fixed 1.2–1.5 ms (#1085), which follows the SPB, so medians at one N are biased; compare
  slopes. Shipped 0.6.4 (packages.yml, ~/.local) has devtrace out.
- [x] #1071 (feature/1071): `ir::verify` checks cap declarations (`check_cap`: owner exists, distinct field
  names, each field a synchronous `[method Owner]` function of the owner alone returning a value),
  `worker.bind` (entry `fn(field types…, action params…)` with the action's result) and `worker.spawn` (the
  entry does not return a Future). Not reachable from lowering; compile sweep as release/065.
- [x] #1073 (feature/1073): `ir/linearity.rs` refuses a resource (object with its own destroy made by `obj.new`,
  a call or `await.take`) that may be in no region (track, adopt, transfer, pin; `keep` frees) when the function
  leaves, other than the value returned or thrown, or made again by a loop while the one before is free; and a
  `region.enter` while the region may be open, at that enter. Header: debug builds and `OKKAMA_VERIFY_OWNERSHIP=1`
  in any build but a packaged release. Its find: `exit_scopes` left nested regions with `keep` and no track in
  between, so a failing outer defer or close lost a returned resource; each next region now tracks it
  (`lowering/body/scopes.rs`). Compile sweep (2382 files) with `OKKAMA_VERIFY_OWNERSHIP=1`, passes on and off:
  exit codes as release/065; SPB differs in 78 files beyond #1077's nondeterminism (std http/db/net/web/mail,
  conformance L07/L11/L12/L13, examples), all from the added tracks.
- [x] #1075 + #1070 (feature/1075-1070): the hoist driver comment names the nearest outside dominator (#239);
  IR docs: `char` compare takes every operator, `float`/`rat` `%` keeps the dividend's sign, `rat.part` is
  `int`, `Move` lists `future.handoff`; verifier: a rotation without a count gets its own message; the
  linearity check names plain OPEN "open"; dead `IntBinaryOp::traps()` and IR `TrapCode::Unreachable`
  removed (SPB's `TrapCode::Unreachable` stays). The `map.keys` operand already prints once ("of non-map
  type", since #1043/#1044).
- [x] #1064 (feature/1064): `ir::Role::slot_name` returns `Option`; the printer prints `<invalid>` for a slot
  the role lacks (`call.role`, `does`), the verifier's messages fall back to `#N`.
- [x] #1063 (feature/1063): `ir::verify` `check_target_with` relaxes `^C`/`C` only on `unwind` targets
  (catch handler and lookup `found` edges are normal paths). Compile sweep (3170 files, passes on; 2122 with
  OKKAMA_IR_PASSES=none): SPB identical to release/065 but the nondeterministic `L03.anonymous.lexical-scope`.
- [x] #1039 (feature/1039): `blade new` (blade/src/lib.rs `new_project`) refuses an existing NAME, a missing or
  extra argument and an invalid package name; creates with `create_dir`/`File::create_new`; output from
  `project::default_output` (shared with `Project::parse`); no `bin/`.
- [x] #1060 (feature/1060): okkama-cli tests describe one engine: docs of sparrow_scalars/variants/strings/
  objects/native/providers, traces, budgets, signals, strings, terminal_pty, jit_accessors; one-element engine
  loops and `{ let engine = "sparrow"; … }` blocks collapsed (signals `engines()`, budgets `run(engine, …)`,
  terminal_pty, cli.rs); `both()` → `expect()`; the pty driver takes no engine; cli.rs no longer sets
  `OCS_RUST_ENGINE` (engine_selection.rs keeps the test that stale engine variables are ignored).
- [x] #1040 (feature/1040): `blade run` rebuilds by `OUTPUT.blade-stamp` (blade/src/project.rs `inputs`,
  `fingerprint`, `stamp`, `up_to_date`; SHA-256 through `install::checksum_of`), never by mtime; lock spells
  `path` sources from the project (`Source::Path { dir, spelled }`, `install::relative`); one `report` for
  sync/update/add/remove against `pkg/.blade-installed` (files changed, source moved); sync reports
  "no longer required" only after a complete walk; `settled` names a busy blade; `blade install`,
  `add_source`, `Cli::execute` and the commented-out code gone. Not covered by the stamp: the okkama binary and
  its std (a new okkama with the same SPB version reuses the output) — covered since #1080.
- [x] #1080 (feature/1080, not committed): the stamp records the toolchain (`blade-stamp 2` header, then the
  `okkama env` version line, `binary sha256:…`, `std sha256:…`, inputs, output; blade/src/toolchain.rs
  `Probe::start`/`finish`, `Digests`, `Key`, `list`; project.rs `stamp`, `up_to_date`, `STAMP_FORMAT`, `CACHE`).
  Per-file digest cache `OUTPUT.blade-cache` (size, mtime, dev, inode, ctime; entries younger than 2 s not
  remembered). No-op `blade run` 8.4 → 12.3 ms (gate build, ~/.local okkama 0.6.4, 22.6 MB binary + 499 std
  files), ~3.7 ms of it `okkama env` start; uncached 41 ms. Not covered: `OKKAMA_IMPORT_DIRS` trees and
  compile-affecting environment (`OKKAMA_IR_PASSES` …) — covered since #1087.
- [x] #1087 (feature/1087, not committed): `okkama env` names `import    DIR` (okkama-cli `import_dirs`, shared
  with `FileLoader::from_env`) and `build     NAME="VALUE"` for set `lowering::BUILD_ENVIRONMENT`
  (`OKKAMA_IR_PASSES`, `OKKAMA_OWNERSHIP_PROTOTYPE`); guard `build_environment_tests` classifies every
  `"OKKAMA_…"` literal of okkama-compiler (build vs `NOT_BUILD`). Blade toolchain.rs: `Toolchain.imports/build`
  (stamp lines `import sha256:…`, `build …` after `std`), `Located`, `parse_env`, `Probe::start(okkama, root,
  cache)` (env runs in the root; relative paths joined to it), cache `blade-cache 2` with `tree` lines (every
  tree listed speculatively). No-op `blade run` without imports unchanged (14.4 vs 14.4 ms under load 10); with a
  499-file import tree +1.6 ms. Not covered (runtime-only, by decision): `OKKAMA_ARRAYS`, `OKKAMA_MAPS`,
  `OKKAMA_ICU_LIBDIR`, `OKKAMA_TRACE`, devtrace.
- [x] #1032 (feature/1032): `Name<` trial parse rejects a type closed by the first half of a shift
  (`Parser::at_split_shift`) and undoes its token splits on backtracking (`splits`, `unsplit_since`). Compile
  sweep over std, t/, examples, conformance, Bible examples, bench/micro (3170 files): SPB byte-identical to
  release/065 except `L03.anonymous.lexical-scope`, whose closure capture order differs run to run on both
  binaries (codegen nondeterminism, ticket to file).
- [x] #1069 (feature/1069): the SPB verifier tracks `undef` stubs (`State` in okkama-sparrow/src/verify.rs):
  carried by moves, edge moves and `obj.new`/`obj.init` fields, read only on the `true` side of a `br` on a
  guard that is false where the stub may remain. Compile sweep over std, t/, examples, conformance, Bible
  examples, bench/micro (3170 files): SPB identical to release/065 but the nondeterministic
  `L03.anonymous.lexical-scope` (closure capture order varies run to run). Open: a stub stored in a field and read by
  `obj.get` (heap) is not tracked (ticket to file).
- [x] #1043 (feature/065-ir): `codegen::sparrow::check` refuses a result or an edge value in an operand's
  register (`early_write`); `TermKind` targets/operands from the macros `terminator_targets`/
  `terminator_operands`; IR text `oir 2 high`, OIR-2 naming; tests for #1007 (`FutureGroup` not plain in
  `param_adopts`, the linearity check's refusal of region block parameters, a catch value's register).
- [x] #1044 (feature/065-ir): `FnBuilder::adopt_tracked_await` (lowering/builder.rs, called from
  `BodyLowerer::adopt`) and `take_unique` (futures.rs): one adopt for an awaited result; `okkama ir --passes`
  refuses unknown names (`lowering::unknown_passes`); the warning names its origin; the conversion gap message
  is "`char` to `float` conversion". Compile sweep of 2382 files (std -t, t/ with t/gen, examples,
  conformance, Bible examples) against release/065: exit codes identical; SPB differs in 90 files with the passes
  on (1106 `region.track` fewer, no other opcode) and 102 with them off (1230); the rest are run-to-run closure
  order (`L03.anonymous.lexical-scope`, t/lang/closures, t/gen nesting), same opcodes. Not done: #1043's
  `codegen::Backend::from_name` without a caller; call results bound by `let` keep track then adopt.
- [x] #1033 (feature/1033): `heap::passes_length_limit` is the one pre-check of a header length;
  `builder_finish` and `int_text` return `Outcome`, so `rt_builder_finish`/`rt_int_text` fail the
  program (Fails effect; JIT checks the status after `int_text` too). Direct helpers with
  bounded sizes (`rt_array`, `rt_closure`: operand counts) need none; natives and `rt_exec`
  catch panics.

## Formatter, IDE, CLI and IDNA audit (2026-11-26, feature/065-ide)

- [x] #1036 point 1: only a bare lsp/repl starts the interactive command.
  `--help` alone uses the existing help page and exits 0; every other argument
  (including additional help flags) is named in a usage error, exit 2.
  Points 2–4 were already fixed in the documentation lane.
- [x] #1037: bodiless signatures retain their post-semicolon comment when
  header comments are pending; brackets inside comments do not delimit lists;
  object/enum/const name comments and destroy header comments keep their place.
  Trailing comments cannot be stolen across another construct on the same line.
  The #1006 block-comment/header and line-comment/body rules remain covered.
- [x] #1041: action result types in IDE completion/signatures use the same
  root-module-qualified names as member-table keys, including role actions.
  Tests cover both same-named objects, role receivers and repeated calls.
- [x] #1042: self is completed once in object scope and never in main;
  constant-use spans cover only the identifier; misplaced/stale doc comments
  are corrected. Explicit and implicit synopsis extraction skips runnable
  doctests (comma or whitespace metadata) and output fences, preserves examples,
  and removes an indented block's indentation. Std overlays read and parse once
  for their deep-index overview and declaration inventory.
- [x] #1029: both CLIs print the runtime's existing bare entry-range message
  for every integer outside 0..255, exit 1. The i64 runtime API is unchanged.
  Exact stdout/stderr/status tests cover run/exec and standalone Sparrow,
  0/42/255, 256/300/-1, both i64 boundaries and positive/negative 2^70.
- [x] #1031: regenerated idna.dat with gen-idna.pl, Perl 5.42.2 and
  Net::IDN::UTS46 2.591, entirely offline. The decompressed diff removes only
  `B L 110000 10FFFF` and `J U 110000 10FFFF`; all B/J ranges are ordered and
  end at or below 0x10FFFF. No manual data edit.

Validation: 88 distinct selected tests pass: compiler ide::tests (43),
syntax::format::tests (25; idempotence and token/comment preservation),
ide::std_paths::tests (4), eight documentation rendering/publishing tests,
runtime-core native::idna::tests (5), and three CLI regressions in the two
cli.rs integration files. New regression tests fail against the original
implementations; a separate renderer mutation confirms the synopsis failures,
and the restored renderer passes. `cargo check --offline -j 4` passes.
Generated maps refreshed with `python3 tools/map/gen.py`; `git diff --check`
passes. No remaining work in this six-ticket scope. No commits, CHANGELOG,
std source, parser, IR verifier/printer or Sparrow verification/typing changes;
no full test suites, Docker, cargo fmt or clippy.

- [x] #1034 (feature/1034): `Failure::record`/`Failure::sites` (runtime.rs): the head of
  `TRACE_LIMIT − TRACE_TAIL` innermost activations, then a ring of the `TRACE_TAIL` = 4096
  outermost; `Uncaught::cause_traces` carries each cause's omitted count; the count line
  says "in the middle" under the root and under causes.
- [x] #1026 (feature/1026): okkama-native `argon2_into` (zeroed `Vec<Block>` through
  `hash_password_into_with_memory`), `argon2_hash` mirrors `hash_password_with_salt`,
  `argon2-verify` mirrors `verify_password` over it; direct dependency `ed25519` with
  `zeroize` (Cargo.lock and fuzz/Cargo.lock).
- [x] #1062 (feature/1062): `typing::non_finite` walks `GlobalDecl.data` after `fits`;
  the global check refuses the first non-finite float; unit test `typing::data_tests`.
- [x] #1066 (feature/1066): `jit::compile_limit_text` (MiB / KiB / bytes) in the compile-cost
  refusal; unit test `compile_limit_tests`, integration `compile_cost.rs` at 256 KiB.
- [x] #1056 (feature/1056): `asm::Parser::error_after` (line of the consumed token) at the 14
  consume-then-fail sites of asm.rs, operand.rs and `instructions!`; `unknown_escape` prints an
  invisible escape by code point; unit tests `asm::line_tests`.
- [x] #1057 (feature/1057): `session::place` names a changed item by (fresh position, item);
  constants by their init's symbol (`fresh_globals`); test `tests/session.rs`.

- [x] #1061 (feature/1061): `codec::VERSION` = 18, `sparrow 19` in every `.spa` and test
  source (51 files); `codec::tests::the_instruction_set_is_pinned_to_the_version` hashes
  `Instruction::SIGNATURES` (test-only) and the `op_enum!` codes. SparrowBook rebuilt
  (build.py gained the six missing mnemonics 157–162). Branches still writing `sparrow 16`
  in new tests need the same rename when they land.

## Test/tool audit (2026-11-26, feature/065-tools)

Scope: #1048, #1058, #1059, #1053, #1051, #1052, #1067, #1050, #1055.
No commits or CHANGELOG edits; no Docker, fuzz campaign, full Rust suite,
clippy or cargo fmt. Only bounded, selected tests and dry tooling checks.

- [x] #1048: all seven listed compiler test files pin their observed pipeline
  with `with_passes("all", ...)`; all 107 tests pass with `OKKAMA_IR_PASSES=none`.
- [x] #1058: CLI differential tests enumerate `lowering::PASSES` plus all/none.
  Pin the std path and require the arithmetic oracle, so missing imports cannot
  count as equivalent execution. Arithmetic across every selection and the
  deliberate wrong-pass test pass. The existing failures fixture still checks
  cleanup, errors and 100000 tail calls; it was not executed locally because
  the task prohibits long recursion on the host.
- [x] #1059: the scope fixture contains FutureScope.outcome; absence fails, and
  both original SPB acceptance and crafted rejection are checked. Both tests pass.
- [x] #1053: setup-free group 0 splits every 40 checks; shared setup stays intact.
  Three Python regressions pass. Generated six affected families (31375 checks);
  the five setup-free families have no action exceeding 40 checks.
- [x] #1051: in-repo HTML template, geometric aggregation of every engine round,
  every cell required VALID, missing/invalid/incompatible rounds excluded,
  duplicate files and mixed version labels rejected. Seven tiny-fixture tests pass,
  including standalone HTML generation. Archived c/d rounds reproduce 55 reliable
  non-control pairs and +0.5631095% gross time, rather than keeping round d alone.
- [x] #1052: record actual --version, compare to the local revision's workspace
  package version, refuse mismatches before workloads; an explicit override stays
  visibly flagged and cannot be compared as release evidence. Missing local
  revisions are UNVERIFIED with a warning. Runner tests: 18 pass; --plan passes.
- [x] #1067: one boolean helper per consuming Rust crate, used by runtime,
  compiler, CLI and test switches; NO_COLOR remains nonempty presence. Document
  unset-OFF defaults, including POINTER_FREE, INT_RANGE and TRACE. Trace tests
  explicitly request tracing. Boolean matrices, stats subprocesses, prototype
  selection, and std terminal inline tests pass; std formatted with built okkama.
- [x] #1055: typed LoweringError::Internal for invariant failures, including OIR
  verification and linearity; analyze/exec share a rejection policy which panics
  on that kind, and exec expects successful codegen/encoding. Two compiler
  mutation tests (undefined return operand in sum.ok and missing resource close)
  reach the shared fuzz policy and panic; two rejection-policy tests pass.
- [x] #1050 diagnostics: coverage build/replay/report logs retained per target;
  stale reports removed, TOTAL required, failure tail printed, final run exits 3
  after checking all targets. Three dry regression tests pass, including the full
  driver with fake tools and failure of every coverage target. Explicit coverage
  build path and bounded build jobs;
  preserve the frame pointers required by Sparrow when cargo-fuzz sets RUSTFLAGS.
- [ ] #1050 historical spb/exec failure cause and real coverage replay: the cited
  job's stderr was discarded, so its cause cannot be recovered from the job log.
  Instrumented offline `cargo check` of all six targets passes, but does not link
  or replay them. The permitted dry checks cover failure handling; a real nightly
  coverage run is required to establish whether another build/replay fix is needed.

Historical #1052 evidence: all four `v0.6.3-...-r064{a,b,c,d}.json` files in
`okkama-docs/benchmarks/micro/results` declare `7d2b3403e` (Cargo.toml: 0.6.3),
but record `okkama 0.6.2` and SHA-256
`8b5484fec30729c3a9f22a1867b9083dbd261f01c1e90922faaed7d86ce7a440`.
No other archived micro campaign has that hash. The retained micro-tc directory
contains only v0.6.4; the baseline binary is unavailable. Thus the historical
0.6.3 → 0.6.4 identity is unverified, even though its numerical aggregation is
reproducible. No archive was rewritten and no replacement campaign was run.

Final validation: `cargo check --offline -j 4`, all selected Rust tests and 31
Python tests pass. `okkama fmt --check std/terminal/capability.ok` passes.
Generated maps are refreshed with `python3 tools/map/gen.py`; `git diff --check`
is clean. No full suites, campaigns or host long-recursion checks were run.

Mutation checks reject the old unpinned lowering, inactive scope fixture,
swallowed Internal errors, presence-only stats, oversized group 0, last-round
aggregation and unchecked binary version. Mutated sources are restored.

## Documentation review (2026-11-26, feature/065-docs)

- [x] #1027, #1028, #1030: source line docs, OIR-2 help and the IR-pass warning.
- [x] #1035: remaining Russian host comments translated after checking their code.
- [x] #1036 points 2–4: REPL declarations, Sparrow help spacing, OIR-2 bytecode docs.
- [ ] #1036 point 1: `main()` still dispatches lsp/repl before parsing trailing
  arguments. Fixing `--help` and rejecting extra arguments changes program behavior,
  which this documentation-only task explicitly forbids. Use `okkama help lsp`
  or `okkama help repl` for now; a behavioral patch is outside this task's authorization.
- [x] #1038, #1045: pruning/format-width descriptions and reserved-name docs.
- [x] #1065: string comparison, capability field syntax, complete map-key types,
  accurately named map test, OIR type spelling in array.remove errors; also remove
  the repeated map operand in map.keys/map.values errors as explicitly permitted.
- [x] #1068: remove obsolete JIT/PostgreSQL settings, correct the Rust OCS endpoint
  description, document worker output limits and developer switches with readers/defaults.
  The Python conformance adapter still reads OCS_RUST_ENGINE; its invocation stays valid.
- [x] #1054: generated index documents non-rule exclusions without changing extraction;
  current release branch, benchmark references/engine, rc2 numbers, gate steps/triggers,
  and debug conformance versus fat-LTO std/t binaries. Remove stale test-binary counts.
- [x] #1049: stale JSON/corpus/recovery comments corrected; corpus inventory verified
  as 499 + 13 files; parser rejection assertions compare complete intended messages.
  The unused corpus metadata fallback stays unchanged under the no-behavior-change rule.
- [x] Targeted integration files: parser_expressions 39/39, ir_verify 16/16.
- [x] `cargo check --offline -j 4`, `python3 tools/map/gen.py --check` and
  `git diff --check` pass; maps regenerated with `python3 tools/map/gen.py`.

No commits or CHANGELOG edits. No full suites, application binaries, Docker, fmt or clippy run.

## Release 0.6.4 (2026-11-23, release/064)

- [x] Hotfixes from reading 0.6.3 end to end (milestone "Hotfixes TBD", board project 1): #973–#1004
  fixed, each with a unit test and a mutation check, blast radius measured over std, t/, examples and
  conformance; CI waves 1–7 on release/064.
- [x] Deferred: #1000 (macOS TLS flake, not reproducible), #1005 (owner decision: overload names,
  object named Maybe), #1006 (refactors, Unicode version contract, formatter width and std fmt-clean).
- [x] wave/rel064 green (it caught t/gen against #984 and a clippy lint, fixed in b09f9dfa8); release CI
  green; initial rc1 micro A/B 0.6.3 → 0.6.4 interleaved: −0.4% over 51 reliable pairs, all within noise
  (candidate 7fb98e01f); superseded by rc2 29c3dc84a, +0.6% over 55 reliable pairs
  in the final release report (okkama-docs reports/2026-11-23-v0.6.4/micro.html).
- [ ] Tag v0.6.4 (owner pushes), Packages and GitHub Release, install-pgo, man site, cleanup.
- [x] #1016 (feature/1016-twins): runtime-core native twins removed (network, tls, sqlite, db, postgres,
  host_crypto, process, input, system, stdio, buffer, encoding, numbers, bytes, jre; regex, fs, json, idna,
  net, text, misc, formats, host cut to their live parts), ~14.9k lines; `native::execute` refuses
  unrouted natives; a sparrow-core test keeps the ORIGIN routes and runtime-core providers equal.

## Release 0.6.4 (2026-11-23)

- [x] Released from release/064: hotfixes #973–#1024 (milestone "Hotfixes TBD" stays open,
  findings after it carry no release, owner 2026-11-23); micro A/B +0.6% (55 reliable pairs),
  async 4–6% slower → #1025; Bible editions rebuilt (249 examples checked).

## #1005 one overload identity, reserved system type names (2026-11-23, release/064)

- [x] `analysis/registry.rs`: `same_overload` (name, count, resolved types, variadic; a pair
  with an error type is skipped) for object actions, fakes and role signatures;
  `check_ctor_overloads` after `infer_field_types` for full and shorthand constructors;
  one error at the later declaration, one note at the first (`first_declared`).
- [x] `reserved_type_name`: Error, Maybe, Presence, Future, NativeFailure, Cancelled for
  objects, roles, enums, native objects (`register_names`) and type parameters
  (`new_params`); `Future` always resolves to the system type.
- [x] Corpus audit: only Duration's unit constructors broke the rule (#1018).

## #1006 compiler leftovers (2026-11-23, release/064)

- [x] One dominator implementation (`cfg::dominators_by`); `operands`/`operands_mut`
  from one macro; unread AST fields dropped; constant uses recorded in
  `Registry::const_uses` for IDE hover/definition; codegen errors placed through
  `DebugInfo`; a `dce` pass drops unread constants after fold/hoist.
- [x] Runtime part (SQLite text and kind, Unicode versions, async natives, blocking,
  dead natives) with an agent; formatter header comments, width, std fmt-clean + gate.

- [ ] Runtime part (SQLite text and kind, Unicode versions, async natives, blocking,
  dead natives) with an agent.
- [x] Formatter (feature/1006-fmt): header comments stay on the header line (`//` opens the
  body); lines over WIDTH break at the outermost list/operator chain/call chain (`fit` in
  `syntax/format.rs`), roles after `does` and case patterns fill; generators of plurals, iana,
  hpack (and gregorian drift from #943) emit fmt-clean text; `fmt --check` over std in gate.sh,
  CI and wave. Blast radius over std, t/, examples, conformance, Bible examples (2291 files):
  no Internal, all idempotent; code lines over 100 columns not made of one long literal
  712 → 7, none with a break point (a string, 3 test names, 3 long `let … is Type`).
- [ ] `okkama fmt -w std` (lead; 251 std files change under the new formatter), then the gate step passes.

## #1018 one Duration constructor (2026-11-23, feature/1018-duration, part of #1005)

- [x] `std/time/duration.ok`: only `Duration(seconds is rat)` (whole nanoseconds or
  `InvalidDuration`, no rounding, no int → rat); `Duration(value:, unit:)`, the seven
  unit constructors and `DurationUnit` removed; module docs around the one constructor
  with an `okkama,run` example; inline tests: whole/fractional/1 ns, negative and zero,
  arithmetic and order, scaling, `DurationString` round trip, sub-nanosecond rejected.
- [x] Every call migrated (units written out: `(5 * 60).rat()`, `rat(250, 1000)`):
  std 63 files, examples, conformance (time.durations rewritten; two new reject
  cases `L09.time.duration-unit-constructor`, `L09.time.duration-int-seconds`),
  bench/micro (86 programs), Bible chapters and examples (EN, RU), OkkamaBook,
  okkama-cli/okkama-compiler test fixtures. Inventory, STD-ACTIONS, coverage regenerated.
- Blast radius, base `release/064` vs branch (debug): std `run -t` 499 modules, only
  time/duration differs (new tests); t/ 142 files 50972 checks pass on both; examples
  75/75 on both; conformance full-release 1071/1071 → 1073/1073, only
  `L09.time.durations` stdout differs (rewritten case); micro check 773 programs match
  oracles on both; Bible `--check` 249 examples.
- [ ] Next: #1005 enforcement (lead) finds no name-only constructor overloads in std.

## #1006 runtime leftovers (2026-11-23, feature/1006-runtime)

- [x] SQLite refusals carry `sqlite3_errmsg`; plain SQLITE_ERROR classified by
  message (syntax / resource / data / unexpected, as PostgreSQL's classes);
  extended codes FULL, IOERR_NOMEM, NOLFS, MISSING_COLLSEQ mapped.
- [x] Unicode versions documented per surface (properties 16.0.0,
  normalization 18.0.0, clusters 17.0.0, widths from 16.0.0 properties), std
  tests pin them; Bible 6 and the Book follow.
- [x] Async process natives refuse with a failed Future by
  `signature().is_async`; `blocking()` dropped (Tokio 1.54.1 `into_owned_fd`
  clears O_NONBLOCK, pinned by a test).
- [x] Dead natives removed: `random_sample_accepted`,
  `random_integer_from_sample`, `random_float_from_sample`, `signal_wait`
  (IDs 386–388, 632 retired; 569 natives).
- [x] #1019: `unicode.dat` regenerated at Unicode 17.0.0 from ICU4C 78
  (`gen-unicode.c`); widths, clusters, character properties and regex
  categories are all 17.0.0, normalization 18.0.0. U+1ADD alone is 0 columns,
  ORCA U+1FACD 2.
- [x] #1020: the natives without a std caller removed (555 natives).
- [x] #1022: fs `chdir`, `read`, `seek`, `truncate` removed (IDs 161, 163,
  165, 211 retired; 551 natives); the #40 test now shows a run reads the
  process cwd and has no `chdir`. `tools/engines/native-callers.py` (gate step
  "natives" with gen-abi --check, Wave `maps`) fails on a native without a
  caller; 13 legacy SQLite/db_capture natives are kept by name.
- [x] #1000, #1021: an HTTPS drain no longer exits 1 when a handshake fails
  just as the drain cancels it (`HttpServerHandshake` in http/server).
- [x] #1023: a peer the server cancels (close, drain) settles quietly
  (`HttpServerPeerWork` in http/server): a read, write, handler or cleanup of
  its connection that fails as the cancellation comes no longer fails `listen`.
- [x] #1024: a TLS record header that cannot be one (content type outside
  20..=24, major version not 3, body over 2^14 + 2048) goes to rustls at once,
  client and server: plain HTTP to an HTTPS port gets an alert at once
  instead of waiting out the headers timeout.
- [ ] Open: IDNA's UTS #46
  table (Net::IDN::UTS46) is older than 17.0; its X status keeps refusing
  17.0 characters.

## #1011, #1012 Sparrow host net, test reports and data (2026-11-23, feature/1011-host-net)

- [x] #1011: TLS `abort` wakes pending operations (no hang after a cancelled
  write); TCP `listen(backlog)` at `tcp_start_listening`, nothing queued before;
  `IPV6_V6ONLY = !dual_stack` for TCP and UDP; IPv4 `IP_MULTICAST_IF` by index;
  DNS `unavailable` for `EAI_AGAIN`, IPv6 literals before the name check, the
  five dropped resolver tests back; zone names by `if_nametoindex`; JUnit
  `errors` counts crashes; Busy/interruptible shared by TCP and TLS.
- [x] #1012: legacy SQLite floating text refused (`SQLITE_FLOAT_RANGE`);
  `Regex.all` linear (queries share the text's scalars: 16000 matches 44.3 s →
  0.54 s, debug); `Json.text(name)` and friends through the name index
  (20000 members 1310 → 62 ms, debug); JSON hard depth limit reports a real
  line/column; postgres page restored on any exit; `needs_tokio` skips
  Postgres; stale headers and SAFETY comments.
- [ ] Parked: stdout of a worker killed by `--test-timeout` — `stdout::write_through`
  is in runtime-core, the one-line call in `okkama-cli/src/main.rs` (worker
  side) waits for the lead (CLI was another fixer's area). SQLITE_ERROR kinds and
  `sqlite3_errmsg` text (std refusal texts, owner decision).
- Blast radius, base `release/064` vs branch (debug): conformance run/test 873
  cases 0 differences; std `run -t` 212 modules same (132 with tests, all pass);
  t/ 142 files 50972 checks pass on both; examples 75/75 on both.

## Release 0.6.3 (2026-11-22, release/063)

- [x] Bible findings #952–#971, #954, #956, #967; #957 (Cell stays synchronous, local rule); security
  #960–#963; #946 (parallel/map worker reuse); #951; #972 (linearity bound); version 0.6.3.
- [x] Micro A/B 0.6.2 → 0.6.3: within noise (−4.1% over 47 pairs; campaign order shifts a few percent);
  the map-literal regression of the first candidate fixed (790fd2c51, #[cold] error text).
- [x] v0.6.3 published (Packages on the tag, GitHub Release with 14 assets), install-pgo, man site on
  0.6.3, Bible PDF/HTML rebuilt (fb8c20446), worktrees and micro toolchains cleaned (baseline
  micro-tc/v0.6.3 kept).

## #946 run-local ParallelMapped worker reuse (2026-11-22, feature/946-pool)

- [x] Extend spawn's Tokio Request/ProcessGroup transport with reusable Unix
  sessions; keep the OKW2 codec and separate ordinary output from control frames.
- [x] Scope the hidden pool to one results() call; keep batching, ordering,
  FutureScope cancellation and awaited process cleanup. No public std/spawn API
  changes, no automatic process executor in embedding, no cross-call reuse.
- [x] Reconstruct each receiver in a fresh Runtime/heap/JIT/thread/host context;
  exclude synthetic once slots from worker binding/entry inputs. Retain one-shot
  spawn for programs with native process launches, preserving descendant cleanup.
- [x] Docker targeted runtime tests: 18 with filter `worker` plus the new intrinsic
  contract test; 2 CLI integration tests; 7 inline map tests via build --tests /
  sparrow --test. Targeted compiler lowering test passes. Reuse and once-slot
  mutation checks both fail as intended, then the restored sources pass.
- [x] Release benchmark, macOS arm64, N=100 / warmup=10, five samples each:
  median **9.494705 → 5.693915 ms/call**, **1.6675×**, **40.03% less**.
  Timed/warm checksums: 303/33 in all ten runs. Fresh VM/JIT per item remains.
- [x] Document process-global isolation limits, update maps and external design /
  report. No commits or CHANGELOG edits. Public declarations unchanged; std
  inventory regeneration does not apply.

The pool shares PID, native statics/caches and allocator/foreign process-global
state within one run; it is not fresh-process isolation or an untrusted-item
boundary. Non-Unix transport retains one-shot behavior. Implementation is left
uncommitted for the lead session; no unresolved implementation blocker.

## #957 local Cell rule implemented (2026-11-22)

- Local checker-only frame classification reuses closure capture pairs and
  covers bound object/role receivers, nested captures, branch/block tails,
  synchronous calls versus spawn/async entry, and every consuming operand.
- Coercion and resolved generic substitutions refuse Cell erasure; enum
  payloads mirror the field rule. Further audit amendment: hidden `once let`
  fields cannot hold a Cell returned through an action field.
- Focused tests: 82 pass. Base mutation: all 72 new-restriction assertions fail;
  10 positive controls pass. Old patch's 27 boundary cases are preserved.
- All 1,914 existing std/corpus files checked before/after: no changed
  diagnostics. 21 pre-existing ownership-linearity failures and intentional
  rejection fixtures remain; t/ passes 51/51 with its support import root.
- Five debug-check runs per binary/program: median 24-postgres-wiring
  2.1528 → 2.1826 s (+1.38%); 24-notes-tests
  4.0065 → 4.0279 s (+0.53%).
- Ten new conformance cases pass their check outcomes and schema validation.
  Bible §18.6 EN/RU updated; accepted/rejected examples pass in bounded Docker.
- No whole-program Cell pass, public action effects, runtime/VM changes,
  std API changes, commits or CHANGELOG edits. External spec proposal is in
  the task report because that repository is outside writable roots.

## Security release 0.6.3 (#960, #963, #962; 2026-11-22)

- [x] #960: fuzz lockfile regenerated from the current manifests; both
  lockfiles pass `cargo audit --deny warnings`. Audit CI checks both graphs;
  tools/fuzz/locked-cargo puts `--locked` on cargo-fuzz's child
  build/check/metadata calls (cargo-fuzz has no such option).
- [x] #963: the Security audit kit (outside the repo) is Sparrow-only; #382/#399
  point at okkama-cli; structural check 64/64; runs record source and binary
  revisions separately.
- [x] #962: docs/security-model.md checked against implementation and tests:
  exact channel payload scope, permissive native default, explicit
  restrictions, memory scopes, cooperative native cancellation.

## #965 data_dump diagnostics (2026-11-22, feature/965-data-dump)

- [x] Preserve primitive formatting; unsupported values raise the existing
  NativeFailure with core.debug / unsupported_type, kind/type and Dumper guidance.
- [x] Reuse inspection metadata. Sparrow's dump-only bridge preserves future and
  failure categories and does not traverse object fields; other inspection calls
  keep their existing conversion. Existing native-failure reporting retains the message.
- [x] Core regressions cover supported scalars/enums/collections, unsupported
  categories, nested arrays/maps and object keys. Sparrow regressions cover the
  displayed error, uncaught metadata, category bridging and supported arrays.
- [x] Targeted `data_dump` lib tests: runtime-core 2/2, sparrow-core 3/3.
  Restoring the old failure branch makes the negative test fail while the positive
  test passes. `cargo check -p sparrow-core --offline -j 4` passes (including core).
- [x] Update runtime/debug doc comments and code maps. Bible §19.2 already uses
  Order.less (an enum); §21.2 needs no correction for this diagnostic change.
- Scope limits: no full std/conformance suites or Bible builds under the owner's
  command restrictions; no commits, remote edits or CHANGELOG changes.

## The Okkama Bible (2026-11-22)

`docs/OkkamaBible` is on develop (fast-forward of feature/okkama-bible, owner 2026-11-22). Every chapter was
checked against the 0.6.2 source; appendices A–E and the PDFs (662 pages EN, 703 RU) are built. 246 examples
pass with `build.py --check` on the installed 0.6.2. Findings: milestone "Bible findings" (#952–#959,
#964–#968), not yet assigned to releases. The PDF toolchain is the `okkama-bible-pdf` image from
`docs/OkkamaBible/pdf/Dockerfile`.

Last update: 2026-11-20, after wave/78. The working branch of 0.6.0 is `release/0.6.0`; develop is behind it.

## #133 URL construction and transformation (2026-11-22, l-codex)

Scope: the supplied #133 review (2026-11-21), authorized for implementation by
the owner on 2026-11-22. Work stays in `l-codex`; no git or remote issue edits.

- [x] Inspect the existing component constructor, canonicalizer, query/percent
  encoding, HTTP client call sites, std principles and RFC resolution cases.
- [x] Add inline tests before implementation; the initial check fails for the
  missing transformation API. The original three `url/value` tests pass.
- [x] Add immutable `path_replaced(path:)`, `joined(segments...)`,
  `query_replaced(parameters:)`, `query_removed()` and `port_replaced(port:)`.
  Return ordinary validated `UrlParts`, using the canonical constructor; no
  successor bypass of validation, whole-URL reparse, builder or duplicate accessor.
  Add safe defaults to the existing structured constructor.
- [x] Verify raw paths versus plain segments, escaping, empty segments, relative
  forms, immutability, preservation, IPv4/IPv6/named hosts and userinfo, explicit
  ports and removal, query identity/order/duplicates, and length/segment bounds.
- [x] Verify round trips and preservation properties over 144 generated URLs;
  retain all 42 normal/abnormal RFC 3986 section 5.4 resolution examples inline.
- [x] Convert the three HTTP client examples to structural URL construction;
  GET demonstrates query replacement. Add a server-free `build_url` example
  with an embedded slash and repeated query names, and its expected output.
- [x] Update English/Russian Book documentation and `//` CommonMark API comments;
  format the touched Okkama files with the supplied binary.
- [x] Local verification: `url/value` 15 tests, `url/query` 3 tests,
  `url/percent` 5 tests pass; `check` passes for all touched modules/examples
  and `std/http/client.ok`. The construction example and existing
  `examples/url/parts.ok` run and match their `.expected` text.

Validation boundary: only the supplied Sparrow binary is available/authorized;
there is no second current backend (see decisions). Full conformance suites,
Docker, network runs and builds are excluded by the task. The server-backed
client examples are statically checked, not run. No language/runtime changes.

Ownership/priority: URL is a foundation area in `docs/std-principles.md` §8 and
stays in std; an external `ok-package` move is inappropriate. Recommend P2:
current client examples expose manual-construction ergonomics, but this review
found no concrete exploit requiring P1. No release version changes are needed;
CHANGELOG is excluded explicitly. Semantics are recorded in
[decisions.md](decisions.md) and the Book's URL section.

## Branches and worktrees (`../okkama-work`)

| Worktree | Branch | What | Status |
|---|---|---|---|
| w4 | release/0.6.0 | merge point (902eb0ef7 = wave/79) | merges only after a green Wave CI |
| dev | feature/911-ci (was feature/devtrace, merged as wave/79 = 902eb0ef7) | Tweed work | — |
| sch | feature/847-schedule | **parked** fix for SPB_SCHEDULE: an offered binding with service entries makes its owner dynamic (4a6c0faee) | no test; frozen pending the ownership decision |
| cp | feature/754-cancel-docs | old | unknown: check before use |
| r060 | wave/18 | old | unknown: check before use |

## Champ removed (#911, 2026-11-20)

The following are gone (branch feature/911-remove-champ, about 355k lines):
- the OIR-2 pipeline: the okkama-oir crate, `lowering/oir2` and `codegen/sparrow_oir2`;
- SPB 17: `okkama-sparrow/src/spb17`, whose shared `Repr`, `TraceSlot` and `OBJECT_KIND` moved to
  `okkama_sparrow::layout`;
- the Champ runtime and JIT (`sparrow-core/src/champ`, `jit/champ`) and every `champ-abi` cfg (feature removed);
- the Champ tests, the conformance adapter's champ engine with its blockers ranking, the verifier differential,
  the P1 two-toolchain oracle and the OIR-2 reference model.

The parked branch feature/847-schedule (worktree sch) is obsolete: remove it.

## Tweed (decided 2026-11-20): phase 0 measurements

Setup: Sparrow 0.5 v0.5.8 (Linux toolchain `okkama-work/micro-tc/v0.5.8`, `--engine sparrow`, which that old CLI still
takes: its default was IR) and CPython 3.13 in the same `okkama-dev` container, 1 CPU. Micro-v2 protocol, oracles checked.
Scripts: scratchpad `tweed0/` (session 36c16e3b).

- **Micro, ns/iteration, Sparrow 0.5 / Python.**

  | Bench | Sparrow 0.5 | Python |
  |---|---|---|
  | baseline | 4.2 | 22.8 |
  | constructor | 8.3 | 102 |
  | successor | 13.5 | 184 |
  | destroy | 95 | 208 |
  | destroy-observed | 84 | 184 |
  | defer | 11.7 | 97 |

  Sparrow 0.5 is faster everywhere. A resource still costs about 87 ns over a plain object, 11× the object itself.
- **11-ownership: Sparrow 0.5 84 ms, Python 30 ms (2.8× slower).** The same program without `Vault.destroy` takes
  4.6 ms. **The ownership tax is about 95% of the run.**
- **Why.** devtrace counters, per run of 11-ownership:

  | Counter | Count |
  |---|---|
  | `rt_created` | ~100k |
  | `rt_region_add` | ~600k |
  | `rt_region_leave` | ~100k |
  | graph walks | 2.9k |
  | walk steps | 2.9M |

  Only about 400 objects have a destroy. Sparrow 0.5 decides "managed" **per type**: every `Record` has a
  `Ledger`-role field, and `Vault` is one implementation of that role. The decision should be **per
  instance**: 99.9% of the records hold a plain `Account`.
- **Tweed runtime, phase 1.**
  - A per-instance "reaches managed" bit computed at construction from the field values. Objects are immutable,
    so it never changes: O(fields).
  - Region add and transfer of a value without the bit cost one branch.
  - Walks descend only into fields with the bit set.
  - Late edges (Atomic, Future outcomes, builders, `obj.init`) keep a conservative path.
  - Expected on 11-ownership: about plain (≈5 ms) against Python's 30 ms.

## Board (2026-11-20, after the cleanup)

- **Milestone 21: "0.6.0 — Tweed".** 30 Sparrow 0.5 tickets are open, and the Tweed epic is **#903**.
- **#903's sub-issues:**

  | Ticket | Item | State |
  |---|---|---|
  | #904 | phase 0 | done |
  | #905 | per-instance managed bit | open |
  | #906 | walks follow managed fields only | open |
  | #907 | late edges | open |
  | #908 | ownership benchmark gate against Python | open |
  | #909 | phase 2 elaboration pass | open |
  | #910 | debug-only checker | open |
  | #911 | retire Champ | open |
  | #912 | devtrace for Sparrow 0.5's pipeline | open |
  | #913 | naming | open |

  Also linked: #523 (the OH-* roadmap), and the Sparrow 0.5 async fixes #587, #769, #797, #817, #845 and #846.
- **Closed as not planned:** 95 Champ/OIR-2 tickets, among them the corpora buckets #895–#902.

## Next

1. #911 is done: step 1 (CI) in wave/80, step 2 (code) in wave/81.
2. #908 is done: in the container 11-ownership takes 100.5 ms on Sparrow 0.5, 23.0 ms on Tweed and 28.2 ms on CPython.
   Command and table: bench/ownership/README.md.
3. #909, phase 2: elide region tracking of values that do not escape (a reduce accumulator's versions), plus
   the remaining region-add calls.
4. #914: a temporary child in a group reads a lent resource after its destroy (Sparrow 0.5 bug).
5. #909 step 2a merged (044ce1979 = release/0.6.0): the IDENTITY header bit; small closes sort on the stack.
6. #528 (OH-04), in-object identity: **+16 chosen by the owner (2026-11-20)**, the packed variant removed.
   Numbers: okkama-docs/runtime/identity-layout-528.md (merged: 0e29d87d0).
7. #909 2b: the `statics` pass (feature/909-phase2). micro destroy 80 → ~50 ns on the host; first cut takes one
   resource per region. Merged (90aa8d63b). Container gate with CPython and Go: bench/ownership/README.md.
8. #529: JIT fast paths for region adds and per-instance identities, inherited summaries. ownership.ok on the host
   21.7 → 9.5 ms (plain twin 4.0). Owner 2026-11-20: ownership is solved; continue 0.6.0 in my own order.
   Merged (bdf7cb4a0); #526 closed as not needed.
9. #817: the root region and root closer for Futures that outlive their owners (wave/90).
10. #845 and #797 merged (74f704764). #769 and #846 wait for the owner (std contract); #587 needs a channel and
   group handoff on the region runtime (large).
11. #907 (late edges), #912 (devtrace by site), #910 (linearity checker + an exit_scopes fix it found): wave/92.
12. #552: big async bodies keep their registers in their frame (fixture 2.8 s → 0.22 s).
13. Night of 2026-11-20/21: statics reach factories, async bodies and shared regions (oldest member); JIT
    numbers inline identities and destroys static resources directly; lazy regions (#530). 11-ownership on the
    host: 9.5 → 7.5 ms. Closed as checked or done: #482, #523–#529, #531–#533, #537, #540, #552, #797, #817,
    #845, #907, #910, #912, #913.
14. Waiting for the owner: #769 and #846 (std contracts), #790 (language), #538 (GC floor numbers). Big designs
    still open: #453, #457, #541. #588 (REPL) moved to 0.6.1 by the owner (2026-11-21).
15. #587 (owner's approval of 2026-11-21): Future INPUTS, completion-time release for async bodies, drivers keep
    theirs, channel packets owned by the channel's capabilities (feature/587-inputs).
