# Debugger Implementation Roadmap

Planning, not implementation authorization. Parent [#1859](https://github.com/Okkama-lang/okkama/issues/1859); architecture/research acceptance [#1860](https://github.com/Okkama-lang/okkama/issues/1860). Read [Research](research.md), [Architecture](architecture.md), [Semantics](semantics.md), [Test Strategy](test-strategy.md). No milestone is assigned. P0–P3 indicate product phases, not existing security/severity labels. All tasks are proposals blocked (directly or transitively) by research acceptance; neither implementation nor a release has been approved.

Complexity S = bounded local change; M = one component with integration; L = cross-component and safety-critical; XL = design/prototype uncertainty, split only after research. Estimates are relative, not calendar commitments.

## Dependency order

| Key / phase | Scope | Depends on | Size / risk | Acceptance |
|---|---|---|---|---|
| D01 P0 | Baseline and golden semantic corpus | #1860 | M / noisy baselines | Pin compiler/stdlib and existing engine outcomes; marker manifest + independent DBG01–13 oracles; record no-debug benchmark baseline. |
| D02 P0 | Compiler debug profile and source sequence points | #1860 | L / source and semantic fidelity | Explicit profile, mandatory verifier/ownership, disable destructive passes; validated point IDs/PC and source hash across files/lowering; normal bytecode profile unaffected; parity. |
| D03 P0 | Binding/scope location and debug metadata format | D02 | L / stale unsafe locations | Bind THIR declaration→SSA→final register/capture/availability by path; digest, bounds, cross refs, source mappings; invalid/stale maps rejected; no normal runtime parsing. |
| D04 P0 | Sparrow independent debug session and safe points | D02 | L / aliasing, GC, dispatch cost | VM thread command/event API; separate selected interpreter path, accurate PC, stop/resume epochs, terminate/reentry, no raw pointers; normal dispatch no extra test. |
| D05 P0 | Breakpoints and source stepping | D03, D04 | L / duplicates and recursion | Set/replace/remove while running, pause, continue, in/over/out, dynamic occurrence, relocation and verified response; correct recursion, same line operations, generated points. |
| D06 P0 | Basic scheduler and native boundary safety | D04 | L / deadlock, external effects | One-runtime all-stop, safe wake while idle, pending native pause, cancel/disconnect, cold futures and physical task IDs; no false claims about workers. |
| D07 P0 | Stack and read-only value inspection | D03, D04, D06 | L / stale/destroyed values, ownership | Named scopes, params/captures, frame/current PC, typed stored state, roles/generics/ADT, paged persistent collections, Views computed marker; invalid epoch and memory bound; zero user-code execution. |
| D08 P0 | Uncaught error stop and diagnostics | D04, D06, D07 | L / unwind, async catch | Exactly one classified terminal exception, safe pre-unwind where provable or labelled terminal snapshot; cause/secondary, no false stop on handled errors, correct cleanup/exit. |
| D09 P0 | CLI debug host and DAP launch/control adapter | D05, D07, D08 | L / lifecycle, mixed stdout, malformed input | Rust stdio framing and minimum requests/capabilities, launch options, event ordering, cancellation, output separation, disconnect/process failure; headless tests. |
| D10 P0 | VS Code F5 and package / workspace hosts | D09 | M / version/paths | Contributes debugger, uses workspace toolchain/std/imports, actual local F5 + remote workspace smoke; no server listener; supported stdin policy, real installed VSIX/package, docs. |
| D11 P0 | P0 release acceptance and performance gate | D01, D05, D06, D07, D08, D09, D10 | L / native variability | CI/semantic/ownership/GC/corpus/DAP/VS Code, native A/B and normal dispatch audit; explicit owner approval of results, no marketing before evidence. |
| D12 P1 | Restricted evaluate/watch/debug console | D11 | L / effect or ownership leakage | Typed read-only evaluation, budgets, denial of arbitrary calls/native/mutation, no target effects; explicit error cases and test oracle. |
| D13 P1 | Extended breakpoints and step filtering | D12 | M / filter ordering | Function, hit count, conditional, logpoints, configurable exception filter and step skip std; same evaluator restrictions, independent breakpoint tests. |
| D14 P2 | CLI debugger | D11 | M / UI consistency | Terminal uses same independent session API; stack/step/break/inspect parity with DAP, process I/O policy; no DAP embedding required. |
| D15 P2 | Advanced async and worker debugging | D06, D11 | XL / logical causality | Honest logical await/spawn stacks, parked task IDs, selected task control, worker lifecycle; scheduler nondeterminism tests, no invented physical frames; explicit supported domains. |
| D16 P2 | Attach and remote sessions | D11 | XL / unauthorized access, transport | Threat model and design go/no-go before implementation; auth, same-user private endpoint, disconnect, source hashes/path mapping and process state. No default network server or arbitrary JIT attach. |
| D17 P2 | Optimized/JIT source debugging research | D02, D03, D11 | XL / rematerialization, roots | Analyze machine PC maps, inline chains, spills, deopt/OSR, safe breakpoint installation and future optimization constraints; bounded prototype proposal, no requirement to implement every mode. |
| D18 P3 | Recording, snapshots, reverse stepping research | D11, D15 | XL / irreversible effects | Inventory nondeterministic/external effects; record/replay model and quantified history costs, immutable sharing only when valid; stop boundaries, no duplicate external effects; separate go/no-go. |

Critical path D02→D03 and D04→D05/D06→D07→D08→D09→D10→D11. D01 can proceed in parallel after owner accepts research. D03 and D04 may proceed separately once interfaces are reviewed; they converge on source stepping and inspection. D12–D18 intentionally do not gate P0. D17 should use stable provenance from D02/03; full JIT support not a dependency on DAP launch. P2 attach to pure interpreter first if approved; optimized attach separate after D17 evidence. D18 is a research ticket, not commitment to time travel.

## Pre-optimization prerequisites

Prioritize D01 baseline before VM changes; D02 source semantic anchors independent of current bytecode numbering, explicit transform contract and debug profile; D03 declaration identity/location availability and final PC mapping, source/metadata verification; D04 runtime active PC publication and logical frame handle/epoch contract; D06 scheduler/native safe boundaries and D07 typed observation contract. These should be agreed before further superinstruction fusion, register reuse, scalar replacement, inlining, tail-call elimination, OSR enhancements or frame representation changes. Do not freeze optimization work unnecessarily: define invariants and preserve anchor/identity information or explicitly mark unavailable, without imposing a normal-path debugger branch. Require each later optimizer change to show both semantic parity and metadata contract compliance where debug profile is supported.

## Review gates

- R0 (research): five documents, exact source evidence and alternatives, owner decisions (see architecture §8); keep #1860 open until decision. No milestone or starting implementation.
- R1 (foundation): D01–D04 accepted; compiler debug profile validated, independent interface, no normal-path regressions; metadata parser bounded and verified.
- R2 (core MVP): D05–D08 accepted; all deterministic golden behavior and read-only safety, async single-runtime and exception limitations documented.
- R3 (delivery): D09–D11 accepted; packaged F5, headless DAP, release test gates, normal performance evidence; user reviews before feature publication.
- R4 (extended): P1/P2/P3 independent design and safety review; future release scope decided separately.

Risks: debug profile semantic divergence (mandatory verifier + engine matrix), misleading source points (provenance), lifetime/GC access (epoch/path validation, unavailable labels), current PC stale inside loop (publish at chosen boundary), unsafe pause during Rust helper (cooperative and pending), async unhandled classification (terminal snapshot fallback), normal overhead (compiled dispatch isolation + native measurements), version/stdlib mismatch (digest/capability checks), remote exposure (out-of-scope default). No new language syntax, no attach server by default, no implementation until R0.
