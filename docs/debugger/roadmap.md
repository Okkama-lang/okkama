# Debugger Implementation Roadmap

## Accepted plan (the owner, 2027-01-01)

The research is accepted with the amendments below; where a later section of these five documents differs, this section holds. The owner started the
work on the same day: the tickets move to the milestone v0.13 one at a time. P0 is done: 0.14.0 announces the debugger.

**Order.** A debugger that stops on a line and shows variables comes first, then the editor, then the rest of P0:

1. Stop on a line and see variables: #1862, #1863, #1864, #1865, #1866, #1868. Lines before expressions, plain values and fields before the rest.
2. In the editor: #1870, #1871. Neither waits for #1867 or #1869.
3. Ready for a release: #1867, #1869, #1872.
4. After P0: #1873, #1874, #1875.
5. Then #1876, #1877, #1878, #1879: in v0.13 too, to a sensible implementation (the owner, 2027-01-02). Each ticket says what is built before the code.

**Amendments.**

- *Registers (#1863, #1864).* `codegen/sparrow/registers.rs` gives one register to values that never live at the same time. It is no pass of
  `OKKAMA_IR_PASSES`, so `none` leaves it on, and a variable is gone after its last use. The debug profile turns it off: each value has a register of
  its own, and a variable can be shown from its definition to the end of its scope. A resource that was destroyed is still marked as such.
- *Metadata (#1864).* P0 launches from source and keeps the metadata in memory, as `okkama run` does with the places of a failure. The companion file,
  its digests, its validation and its fuzzing wait for the debugging of a built `.spb`, which is not in P0.
- *Errors (#1869).* A handler that releases resources and a handler of a `catch` look the same in SPB, so a catch table cannot tell at the
  `throw` whether the error will be caught. P0 has the filter "every `throw`", which stops with live variables, and for an uncaught error a stop
  at the end with the trace and without variables. To stop at the `throw` of an uncaught error the compiler has to mark the cleanup handlers; that is later work.
- *Closures of collection actions (#1866).* The body of a `map`, `filter` or `reduce` may be lowered into a loop of the calling function. A breakpoint
  in it works; it has no frame of its own.
- *Code that is not in the build (#1866).* `run` and `build` leave out what the program does not reach (#1933). A breakpoint there is reported as unverified, with that reason.
- *Tests and projects (#1870, #1871).* F5 also starts the tests of a file and a Blade project with its packages.

**Done.** #1862, the programs and their stops. #1863, the build for a debugger: an instruction before each statement says where to stop. #1864, the
variables: for each instruction the names it sees, their types and their registers. #1865, the session: a run
stops at a statement, answers questions there, goes on and ends. #1866: breakpoints on lines, and steps into, over and out.
#1868: the variables of each action on the stack, and the parts of their values. #1870: `okkama debug --dap`, which an editor starts; `okkama help debug`
lists what a launch takes. #1871: F5 in VS Code, for a program, the tests of a file and a Blade project. #1867: a program
that only waits can be paused, a web server of one process too. #1869: a stop where an error arises, and one when the program ends with it.
#1874: breakpoints with a condition, a hit count or a message, breakpoints on actions, and filters for some types of errors. #1873: expressions in
watches, hovers and the console. The two came together: a condition is such an expression. #1875: `okkama debug FILE`, the debugger in a terminal. #1876:
each task is a thread with the stack of its awaits, and steps stay in their task. #1877: `okkama debug --listen`, a program that debuggers attach to and leave.
#1878: what the debugger cannot show is compiled; why the rest is not is in [Debugging compiled code](optimized.md). #1879: steps back,
through the last statements the run remembers; why nothing is replayed is in [Looking back](history.md).

**Acceptance (#1872, 2027-01-02; Apple M2 Max, plain release builds, `okkama-work/bin/debugger-gate.sh`).** Ordinary runs against the build before the
first change, 7e5387a01: the 17 kernels of `bench/loops` retire the same instructions per step on the interpreter, and by default within 1% but for `alloc`, which
varies from run to run in both builds; in random order its median is 9.64 ns before and 9.67 after. A start costs 0.1–0.4% more instructions.
Fifteen programs of `bench/micro/lang` are within 0.4% on the interpreter and, with the compiler on one thread, within 0.2% in the four that were repeated.
A debugged run: loops and calls are 20 to 190 times slower than `okkama run`; a stop with its stack and variables takes 0.13 ms, and 8000 stops leave the memory
where it was. All 380 examples print and exit under the debugger as they do without it, with a stop at each of 177 errors. The debugger's tests pass
with a collection at every safepoint. F5 is checked in VS Code 1.91.1 on Linux x86-64 in CI and 1.147.0 on macOS by hand; Remote SSH, Dev Containers and
Linux ARM64 were not tried in an editor.

**Answers to the questions of [Architecture](architecture.md) §8.** Two specialized interpreter paths and a debug profile. Source launch only. All tasks of
one runtime stop together. Private fields are shown; a computed projection is not run and shows "not evaluated". Input comes from a file or is
empty; no interactive input in P0. A normal run may lose at most 1%.

## The roadmap as researched

Planning, not implementation authorization. Parent [#1859](https://github.com/Okkama-lang/okkama/issues/1859); architecture/research acceptance [#1860](https://github.com/Okkama-lang/okkama/issues/1860). Read [Research](research.md), [Architecture](architecture.md), [Semantics](semantics.md), [Test Strategy](test-strategy.md). Planning milestone: [Okkama Debugger #56](https://github.com/Okkama-lang/okkama/milestone/56), created on owner request; no release date or target release implied. P0–P3 indicate product phases, not existing security/severity labels. All tasks are proposals blocked (directly or transitively) by research acceptance; neither implementation nor a release has been approved.

Complexity S = bounded local change; M = one component with integration; L = cross-component and safety-critical; XL = design/prototype uncertainty, split only after research. Estimates are relative, not calendar commitments.

## Dependency order

| Key / phase | Scope | Depends on | Size / risk | Acceptance |
|---|---|---|---|---|
| D01 P0 [#1862](https://github.com/Okkama-lang/okkama/issues/1862) | Baseline and golden semantic corpus | #1860 | M / noisy baselines | Pin compiler/stdlib and existing engine outcomes; marker manifest + independent DBG01–13 oracles; record no-debug benchmark baseline. |
| D02 P0 [#1863](https://github.com/Okkama-lang/okkama/issues/1863) | Compiler debug profile and source sequence points | #1860 | L / source and semantic fidelity | Explicit profile, mandatory verifier/ownership, disable destructive passes; validated point IDs/PC and source hash across files/lowering; normal bytecode profile unaffected; parity. |
| D03 P0 [#1864](https://github.com/Okkama-lang/okkama/issues/1864) | Binding/scope location and debug metadata format | D02 | L / stale unsafe locations | Bind THIR declaration→SSA→final register/capture/availability by path; digest, bounds, cross refs, source mappings; invalid/stale maps rejected; no normal runtime parsing. |
| D04 P0 [#1865](https://github.com/Okkama-lang/okkama/issues/1865) | Sparrow independent debug session and safe points | D02 | L / aliasing, GC, dispatch cost | VM thread command/event API; separate selected interpreter path, accurate PC, stop/resume epochs, terminate/reentry, no raw pointers; normal dispatch no extra test. |
| D05 P0 [#1866](https://github.com/Okkama-lang/okkama/issues/1866) | Breakpoints and source stepping | D03, D04 | L / duplicates and recursion | Set/replace/remove while running, pause, continue, in/over/out, dynamic occurrence, relocation and verified response; correct recursion, same line operations, generated points. |
| D06 P0 [#1867](https://github.com/Okkama-lang/okkama/issues/1867) | Basic scheduler and native boundary safety | D04 | L / deadlock, external effects | One-runtime all-stop, safe wake while idle, pending native pause, cancel/disconnect, cold futures and physical task IDs; no false claims about workers. |
| D07 P0 [#1868](https://github.com/Okkama-lang/okkama/issues/1868) | Stack and read-only value inspection | D03, D04 | L / stale/destroyed values, ownership | Named scopes, params/captures, frame/current PC, typed stored state, roles/generics/ADT, paged persistent collections, Views computed marker; invalid epoch and memory bound; zero user-code execution. |
| D08 P0 [#1869](https://github.com/Okkama-lang/okkama/issues/1869) | Uncaught error stop and diagnostics | D04, D06, D07 | L / unwind, async catch | Exactly one classified terminal exception, safe pre-unwind where provable or labelled terminal snapshot; cause/secondary, no false stop on handled errors, correct cleanup/exit. |
| D09 P0 [#1870](https://github.com/Okkama-lang/okkama/issues/1870) | CLI debug host and DAP launch/control adapter | D05, D07 | L / lifecycle, mixed stdout, malformed input | Rust stdio framing and minimum requests/capabilities, launch options, event ordering, cancellation, output separation, disconnect/process failure; headless tests. |
| D10 P0 [#1871](https://github.com/Okkama-lang/okkama/issues/1871) | VS Code F5 and package / workspace hosts | D09 | M / version/paths | Contributes debugger, uses workspace toolchain/std/imports, actual local F5 + remote workspace smoke; no server listener; supported stdin policy, real installed VSIX/package, docs. |
| D11 P0 [#1872](https://github.com/Okkama-lang/okkama/issues/1872) | P0 release acceptance and performance gate | D01, D05, D06, D07, D08, D09, D10 | L / native variability | CI/semantic/ownership/GC/corpus/DAP/VS Code, native A/B and normal dispatch audit; explicit owner approval of results, no marketing before evidence. |
| D12 P1 [#1873](https://github.com/Okkama-lang/okkama/issues/1873) | Restricted evaluate/watch/debug console | D11 | L / effect or ownership leakage | Typed read-only evaluation, budgets, denial of arbitrary calls/native/mutation, no target effects; explicit error cases and test oracle. |
| D13 P1 [#1874](https://github.com/Okkama-lang/okkama/issues/1874) | Extended breakpoints and step filtering | D12 | M / filter ordering | Function, hit count, conditional, logpoints, configurable exception filter and step skip std; same evaluator restrictions, independent breakpoint tests. |
| D14 P2 [#1875](https://github.com/Okkama-lang/okkama/issues/1875) | CLI debugger | D11 | M / UI consistency | Terminal uses same independent session API; stack/step/break/inspect parity with DAP, process I/O policy; no DAP embedding required. |
| D15 P2 [#1876](https://github.com/Okkama-lang/okkama/issues/1876) | Advanced async and worker debugging | D06, D11 | XL / logical causality | Honest logical await/spawn stacks, parked task IDs, selected task control, worker lifecycle; scheduler nondeterminism tests, no invented physical frames; explicit supported domains. |
| D16 P2 [#1877](https://github.com/Okkama-lang/okkama/issues/1877) | Attach and remote sessions | D11 | XL / unauthorized access, transport | Threat model and design go/no-go before implementation; auth, same-user private endpoint, disconnect, source hashes/path mapping and process state. No default network server or arbitrary JIT attach. |
| D17 P2 [#1878](https://github.com/Okkama-lang/okkama/issues/1878) | Optimized/JIT source debugging research | D02, D03, D11 | XL / rematerialization, roots | Analyze machine PC maps, inline chains, spills, deopt/OSR, safe breakpoint installation and future optimization constraints; bounded prototype proposal, no requirement to implement every mode. |
| D18 P3 [#1879](https://github.com/Okkama-lang/okkama/issues/1879) | Recording, snapshots, reverse stepping research | D11, D15 | XL / irreversible effects | Inventory nondeterministic/external effects; record/replay model and quantified history costs, immutable sharing only when valid; stop boundaries, no duplicate external effects; separate go/no-go. |

Critical path D02→D03 and D04→D05 and D07→D09→D10, then D06→D08→D11. D01 can proceed in parallel after owner accepts research. D03 and D04 may proceed separately once interfaces are reviewed; they converge on source stepping and inspection. D12–D18 intentionally do not gate P0. D17 should use stable provenance from D02/03; full JIT support not a dependency on DAP launch. P2 attach to pure interpreter first if approved; optimized attach separate after D17 evidence. D18 is a research ticket, not commitment to time travel.

## Pre-optimization prerequisites

Prioritize D01 baseline before VM changes; D02 source semantic anchors independent of current bytecode numbering, explicit transform contract and debug profile; D03 declaration identity/location availability and final PC mapping, source/metadata verification; D04 runtime active PC publication and logical frame handle/epoch contract; D06 scheduler/native safe boundaries and D07 typed observation contract. These should be agreed before further superinstruction fusion, register reuse, scalar replacement, inlining, tail-call elimination, OSR enhancements or frame representation changes. Do not freeze optimization work unnecessarily: define invariants and preserve anchor/identity information or explicitly mark unavailable, without imposing a normal-path debugger branch. Require each later optimizer change to show both semantic parity and metadata contract compliance where debug profile is supported.

## Review gates

- R0 (research): five documents, exact source evidence and alternatives, owner decisions (see architecture §8); keep #1860 open until decision. No starting implementation. Planning milestone #56 is not implementation approval.
- R1 (foundation): D01–D04 accepted; compiler debug profile validated, independent interface, no normal-path regressions; metadata parser bounded and verified.
- R2 (core MVP): D05–D08 accepted; all deterministic golden behavior and read-only safety, async single-runtime and exception limitations documented.
- R3 (delivery): D09–D11 accepted; packaged F5, headless DAP, release test gates, normal performance evidence; user reviews before feature publication.
- R4 (extended): P1/P2/P3 independent design and safety review; future release scope decided separately.

Risks: debug profile semantic divergence (mandatory verifier + engine matrix), misleading source points (provenance), lifetime/GC access (epoch/path validation, unavailable labels), current PC stale inside loop (publish at chosen boundary), unsafe pause during Rust helper (cooperative and pending), async unhandled classification (terminal snapshot fallback), normal overhead (compiled dispatch isolation + native measurements), version/stdlib mismatch (digest/capability checks), remote exposure (out-of-scope default). No new language syntax, no attach server by default, no implementation until R0.
