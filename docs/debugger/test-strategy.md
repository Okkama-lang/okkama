# Debugger Test Strategy

Proposal, no debugger tests executed in this research. Audit basis b74645a8f83cc199dc38d8e2e492f0e2f19f6b46. This document specifies independent test oracles and release gates, not implementation or measurement results. See [architecture](architecture.md), [semantics](semantics.md), [roadmap](roadmap.md).

## 1. Layers and entry points

| Layer | Required checks and oracle |
|---|---|
| Compiler debug metadata | Unit tests THIR local identity, generated provenance, source offsets, scope locations, OIR→final PC, function and projection IDs. Independent lexed source marker manifest of expected stop spans, not self-generated from candidate metadata. Decode→verify→reencode, mismatched SHA, versions, file hash, out-of-bounds PC/type/register/cross refs, duplicate IDs, truncated data, oversized counts and path traversal; fuzz parser/validation. Normal SPB verify, no schema embedded when disabled. |
| Runtime debug interfaces | Rust unit tests with verified bytecode and synthetic control endpoint. Stop before op, one effect once, no unwinding/reentry, correct top PC and caller suspended PC, stable frame epoch, step in/over/out including same method recursive and helper nested callbacks. Pause running tight loops, straight-line code, scheduler waits, pending opaque blocking native, terminate while running/stopped, concurrent request ordering and idempotent shutdown. Inject disconnect, dropped output/command channel, timeout. Check actual state and event order; no wall-clock sleeps as proof (barrier/command acknowledgments). |
| Inspection | Known typed values/expected tree: scalars including raw and special sentinels, partial init, destructed/moved values, shadowing, branch-specific unavailable, captures, closure parameters, object fields/roles/generic specialization, views, successor staged values, arrays/maps/ADT payload. Traverse cycles, nested role/any, large collections, paging, malformed metadata, stale handles. Assert no user-code call or extra lifetime/GC root; compare call/effect counter and destroy journal. Miri/sanitizers as appropriate for raw-pointer paths, stress GC. |
| Exception | Typed throw caught/uncaught, rethrow, cleanup/cause/secondary, panic/cancel/native failure, async awaited and unobserved failures. Stopped reason, one event at proven uncaught, no false stop on recovered, exceptionInfo and honest postmortem availability, continue exits exactly once. Verify diagnostic type/exit equals normal run, no duplicate destroy. |
| DAP wire | Headless stdio harness sends actual framed JSON to packaged `okkama debug --dap`, with split messages, mixed concatenated frames, malformed lengths/JSON, oversized payload, stale references, unsupported requests, duplicate requests, setBreakpoints replacements, out-of-order/cancel/EOF. Validate against upstream JSON schema where applicable (pin schema version at implementation). Assert exact request seq/response request_seq, event order, capability feature truth, output isolated from protocol. Launch command returns after expected handshake and configurationDone; no hidden gap before breakpoint config. |
| CLI / VS Code | Start same shipped toolchain and stdlib, extension discovery/workspace config, launch active file and explicit launch.json through F5; verify stopped source highlight, locals/objects, step over/into/out, exception stop, termination and second run. Test VS Code extension host using @vscode/test-electron (new dependency requires review), real installed packaged VSIX on chosen host, Remote SSH / Dev Containers workspace path and executable resolution, no remote listener. Existing grammar/tokenization tests are not debug integration. Verify using independent UI harness or manual transcript/screenshots if CI display unavailable. |
| Differential / conformance | Reuse existing `sparrow_core::observe` and `interp_tests` engine matrix. For deterministic fixture compare default JIT, interpreter, tiered (where supported), interpreter without optimization passes, new debug profile with no stop, with breakpoints/step sequence, with inspection. Same stdout/stderr bytes, exit, uncaught error category/type/payload/cause and visible operation journal; normalize intentional debug/provenance diagnostics only. Compare final run to independent known output/oracle, not just engine agreement. Existing conformance and ownership corpus green; no debugger bypass of verifier or resource budget. |

Relevant exact code and existing checks: [Interpreter differential tests](https://github.com/Okkama-lang/okkama/blob/b74645a8f83cc199dc38d8e2e492f0e2f19f6b46/okkama-rs/crates/sparrow-core/src/interp_tests.rs#L20-L96); [Locations parser tests](https://github.com/Okkama-lang/okkama/blob/b74645a8f83cc199dc38d8e2e492f0e2f19f6b46/okkama-rs/crates/okkama-compiler/src/commands/locations.rs#L293-L348); [SPB verify initialization](https://github.com/Okkama-lang/okkama/blob/b74645a8f83cc199dc38d8e2e492f0e2f19f6b46/okkama-rs/crates/okkama-sparrow/src/verify.rs#L689); [native dump tests](https://github.com/Okkama-lang/okkama/blob/b74645a8f83cc199dc38d8e2e492f0e2f19f6b46/okkama-rs/crates/sparrow-core/src/host/native_debug.rs#L110); [conformance](../../conformance/README.md); [ownership corpus](../../tests/ownership-corpus); [VS Code grammar](../../vscode-okkama/t/grammar.t).

## 2. Reference corpus (proposed golden scenarios)

The corpus lives in `okkama-rs/crates/okkama-cli/tests/debugger/` (#1862): `calls` is DBG01, `flow` DBG03, `build` DBG04, `capture` DBG07, and `tests` and
`project` are the tests of a file and a Blade project. The stops are written by line. The other scenarios come with their tickets.

Each fixture has exact source SHA, per-point marker IDs, expected event transcript (stop reason, source, byte offset and editor range, frame identity relationships, named scopes/values and unavailable reason), target output/exit oracle and deterministic inputs. Build pinned compiler/stdlib. Reuse checked excerpts where appropriate; extend with small independent fixtures instead of modifying canonical book programs. Marker comments are not special language constructs; harness reads them separately. Expected outputs of reused Bible cases exist beside each source; debugger expectations below still need implementation and validation.

| ID | Input / seed | Expected oracle and checks |
|---|---|---|
| DBG01 | Small object with two actions, explicit/default args, nested calls and recursion | Distinct frame IDs on recursive calls, arguments correct, stopped before effect; step over ignores callee, step out returns one caller; exact output counter once. |
| DBG02 | Multiple expressions same line, call chain over multiple lines, blank/comment and trailing brace | Verified executable line or unverified/relocated within same body; column points distinct; no codegen duplicate stop; breakpoint replacement while running. Unicode emoji before call, CRLF and tabs round trip. |
| DBG03 | Loop/postfix return and if expression, shadowed nested bindings, branches, successor rebind | Only active local visible, loop revisits breakpoint, value after assignment/rebind only, pre-init/destroyed unavailable, return value unduplicated. |
| DBG04 | [12-delegation.ok](../OkkamaBible/examples/12-delegation.ok); automatic and full validating constructor fixture | Default 10 forwarded to Counter; actual delegated source; generated constructor synthetic/no ghost line; pre-binding fields unavailable, invalid constructor never returns instance. |
| DBG05 | [12-cap.ok](../OkkamaBible/examples/12-cap.ok), [12-cap-snapshot.ok](../OkkamaBible/examples/12-cap-snapshot.ok), [12-cap-outside.ok](../OkkamaBible/examples/12-cap-outside.ok) | Enumerate views; computed not evaluated, actual access still executes once; old vs successor, no fake self, multiple roles/generic instance. Check expansion at stages of successor. |
| DBG06 | [17-generics.ok](../OkkamaBible/examples/17-generics.ok), [08-collections.ok](../OkkamaBible/examples/08-collections.ok), [07-maybe.ok](../OkkamaBible/examples/07-maybe.ok) | Correct specialized type, logical persistent array/map order, paging, key and payload values, active ADT case, no hashing/compare methods called in tree. |
| DBG07 | [18-capture.ok](../OkkamaBible/examples/18-capture.ok) and captured receiver/parameter scope | Early 1 and late 2, captured value and correct frame, no additional call to inspect closure; stale ID after continue rejected. |
| DBG08 | [10-failure.ok](../OkkamaBible/examples/10-failure.ok) plus targeted uncaught typed/native, try?, caught+rethrow, destroy-fails/cause and panic | Handled run no exception stop; uncaught stop exactly once and truthful stack/availability. Output and cause/secondary/destroy count independently checked. |
| DBG09 | [18-async.ok](../OkkamaBible/examples/18-async.ok); deterministic timer/channel/local tasks fixtures, tight non-await loop and I/O wait | Cold future not stepped as executed; actual await resumption, stop all VM tasks, current task stable, native pause-pending then acknowledged, no deadlocks/output reorder. Worker process opaque. |
| DBG10 | Side-effect spy (counter and file journal in temporary sandbox), resource destroy fixture, forced GC, partial values and cycles | Read-only object/role/array/map/view inspection does not call code, allocate into target, change roots/lifetimes, or read typed garbage. Output/journal unchanged; stale and over-budget requests error without killing valid target. |
| DBG11 | Imported module with same name/line as another, default-expanded source, stale source and mismatched metadata; two concurrent sessions | Per-source identity/digest; reject stale map, unsafe relative path, invalid register, unknown schema; no cross-session handle leakage. |
| DBG12 | Headless DAP sequence and actual F5 smoke | initialize/configure/setBreakpoints/configDone→stopped→stack/scopes/variables→continue/step→exit/terminated. Malformed traffic, pause/read races, disconnect, process crash, second F5. |
| DBG13 (conditional) | Single-expression body and inferred results after language feature explicitly lands | Same behavior as block equivalent; one expression point no phantom return. Not required until syntax accepted. |

Also test zero/max collection count, paging beyond end, huge strings, budget exhaustion, unsupported running command, invalid epoch, rapid breakpoint set replacement, cancellation/resume race. Repeat debug run without breakpoints (normal engine equivalence) and repeated pauses (no hidden root growth). Explicitly test success/failure/cleanup and async scopes. Compiler tests must independently check emitted point mapping; never use debug output as sole oracle.

### Concrete seed for DBG01 / DBG04

The following is a proposed new fixture. Comments mark the oracle, not language additions. The ordinary program output was checked in the limited smoke below; debugger events are not implemented or tested.

```okkama
module dbg/calls v1.0.0;
import "io/stdout" take Stdout;

object Counter {
    has start is int;
    Counter(:start);

    total(step is int) is int {
        let n = start + step; // B
        n; // C
    }
}

main() is int {
    let counter = Counter(start: 5);
    let total = counter.total(10); // A
    Stdout().writeln(total.string()); // D
    0;
}
```

Oracle: stdout exactly 15 plus newline, exit 0. Install breakpoint A, run, assert main's counter is Counter with start 5 and total is not yet available. Step into current call (arguments evaluated normally), stop at B with separate Counter.total frame, step=10 and n not yet available. Step over to C, assert n=15 if legally live. Step out, then reach D (possibly an intervening call-return point on A; test metadata explicitly defines one of these locations), assert total=15. Resume to exit with no additional user call. Alternative path A→Step Over reaches next main point; repeated inspection before each resume changes neither trace nor output. Separate nested recursion fixture gives a known depth sequence with different frame IDs for the same action.

### Concrete seed for DBG03 / DBG08

```okkama
module dbg/failure v1.0.0;
import "io/stdout" take Stdout;

enum Missing is Error = (value(id is int));
object Reader {
    has available is int;
    Reader(:available);
    require(id is int) is int {
        confirm id == available else throw Missing.value(id); // E
        id;
    }
}

main() is int {
    let reader = Reader(available: 2);
    let found = try? reader.require(1); // F: recovered
    match found {
        case Maybe.some(value): Stdout().writeln(value.string());
        case Maybe.none: Stdout().writeln("absent");
    }
    let value = reader.require(3); // G: uncaught
    value;
}
```

Oracle: absent printed once, terminal Missing.value with id=3; recovered id=1 must not cause an uncaught stop. On terminal stop, test actual active E frame if safe or a clearly labelled postmortem E/G trace with unavailable locals. Continue completes failure exit (category/status matched to normal engine). Test variant where error is caught and returns zero. Golden debugger tests must use the exact fixture and independent output; the smoke below establishes only ordinary execution outcomes.

### Preliminary ordinary-execution smoke (not debugger tests)

Both exact seed programs above were extracted into temporary files, checked using the installed macOS ARM64 Okkama 0.13.0-dev **220d70ec1ad37397b482a3b6bcbaad6a0237edc3**, clean PGO release with its bundled std (408 files; reported SHA prefix 38662f4f512f6dee), then run under three configurations. This differs from the source-audit revision b74645a8; it is limited compatibility/feasibility evidence, not proof of HEAD parity. No compiler installation, sources or runtime were changed.

| Configuration | DBG01 seed | DBG08 seed |
|---|---|---|
| Installed default, SPARROW_CORE_* and OKKAMA_IR_PASSES unset | stdout 15 + newline; exit 0; stderr empty | stdout absent + newline; exit 1; diagnostics Missing: Missing.value(3) |
| SPARROW_CORE_INTERPRET=1 (tier disabled) | same | same |
| same + OKKAMA_IR_PASSES=none | same | same |

Both check commands passed. The failed program's ordinary trace pointed to Reader.require at E and main at G. These runs validate expected program output/exit and error identity for two examples only; they neither establish debugger steps nor exercise debugger inspection, full differential conformance, pause, or performance. The debug profile still needs independent implementation and tests.

## 3. Performance and footprint experiment

No numbers from this research. Establish baseline before enabling debug code. Record exact code SHAs, Rust/profile (PGO/LTO), hardware/OS, compiler/stdlib, configs, CPU/thermal load, raw samples and confidence intervals. Define equal-output oracle first.

| Comparison | Measurements |
|---|---|
| B0 normal baseline vs B1 candidate normal (debug infrastructure compiled but disabled; metadata not loaded) | Normal startup (absolute wall-time and instructions), warmed throughput per engine, GC counts/pause, peak RSS, code size and disassembly hot loop. Same unstripped/stripped binaries profile; compare generated bytecode and hot ops where stable. |
| B1 vs debug profile no active breakpoints | Compile time, metadata creation/size, runtime load/validation time, SPB size, debug execution throughput/GC/RSS. Report separately, not normal regression claim. |
| Debug profile with sparse/dense breakpoints, repeated stop/inspect | Time until safe stop (point and scheduler, blocking native excluded with separate pending latency), p50/p95 resume and inspect first page, response byte size, bounds, steady growth over 1k epochs, costs; no eager dump. |
| Normal artifact vs debug artifact on disk | SPB, existing .map, debug sidecar separately; normal release packaging no debug maps by default; compiler/CLI footprint and dispatch text sections. |

Use existing [bench/startup](../../bench/startup/README.md) paired fresh-process run and counts, [bench/loops](../../bench/loops/README.md) same-output kernels, [bench/micro](../../bench/micro/README.md) Docker/Linux protocol independent checksums (not shared CI timing as native release proof), [bench/ownership](../../bench/ownership/README.md), [bench/gc](../../bench/gc), [bench/io](../../bench/io), scheduler/async micro cases. Same quiet machine, randomized/alternating A/B, warm cache separately from JIT; >30 paired startup samples and multiple warmed batches, median, IQR, p95 and paired bootstrap uncertainty; repeat if noise overlaps threshold. Inspect disassembly for no per-op disabled debug condition; retained but never-loaded sidecar has no runtime allocation. Provisional gate ≤1% warmed and startup median when measurable, ≤2% p95 and peak RSS (owner ratification required), report code-size growth feature-disabled build; investigate reproducible directional change. Normal no-debug overhead mandatory, debug slowdown not compared to normal release budget. No benchmark check lowering or selected best-only sample.

## 4. Release acceptance

All mandatory P0 rows in [roadmap](roadmap.md) require executable implementation/evidence on exact revision before ready. CI unit/fuzz/semantic and headless DAP; release-native performance and VS Code local integration on macOS ARM64 and Linux x86-64 minimum, other advertised platforms tested or listed unsupported; Remote SSH/Dev Containers smoke if marketed. No user-facing feature announcement until protocol and package verified. P1/P2/P3 separate go/no-go, not hidden dependencies. Failure to prove safe frame/storage inspection, terminal exception policy or semantic parity blocks debugger release, not normal Okkama releases. Owner approves bounds and product constraints before implementation.
