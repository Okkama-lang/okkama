# The pipeline (source → OIR → SPB → Sparrow)

There is one engine, Sparrow; Tweed is its next version (#903). Phase contracts are in `docs/phases.md`. Paths
are relative to `okkama-rs/crates/`. `OKKAMA_DEV=lower` covers the compiler stages and `runtime`, `jit` and
`gc` cover execution (§9 of LLM-GUIDE).

| # | Stage | Entry point (file) | Decides | Checks | devtrace |
|---|---|---|---|---|---|
| 1 | parse | `syntax::parse` (okkama-compiler/src/syntax) | AST | syntax errors | — |
| 2 | imports, analysis | `lowering::modules::load_graph`, `analysis::analyze_mode` (okkama-compiler/src/analysis) | names, types, roles, views, errors (THIR) | the language's static rules (semantic errors) | — |
| 3 | lowering | `lowering::lower_linked*` → `lower_modules` (okkama-compiler/src/lowering) | OIR-2: typed SSA with unwind targets and **cleanup regions** (`region.enter/adopt/track/transfer/leave/unwind/settle`), the ownership rules of the Bible | refuses what it cannot lower | lower (`ir lowered`) |
| 4 | IR passes | `lower_modules`: `statics`, `regions` (plainness, unused regions), `tail-calls`, `caps` (reads of local views become direct calls, #1514), `inline`, `scalars`, `fold`, `hoist`, `dce`, `undef`, `jumps` (okkama-compiler/src/ir) | the same meaning with fewer operations | `ir::verify` after them, then the ownership linearity check in debug builds or with `OKKAMA_VERIFY_OWNERSHIP=1` (#910); `OKKAMA_IR_PASSES=none` turns them off; a build for a debugger (`lower_linked_debug`, #1863) runs none | lower (`ir after passes`, pass timers) |
| 5 | Sparrow codegen | `codegen::sparrow::generate` (okkama-compiler/src/codegen/sparrow) | SPB 25: registers, instructions, handlers | register allocation check (debug, gate) | — (#912) |
| 6 | SPB load | `okkama_sparrow::decode`, `Program::verify`, `sparrow-core` contracts, `Program::stub_fields` | a verified program; the fields an `undef` stub may reach (#1076) | types, budgets, intrinsic contracts | jit (#1404 native instruction intervals: decode/verify; core contracts in runtime construction) |
| 7 | JIT | `sparrow-core/src/jit.rs` (Cranelift, whole function on first call) | machine code, stack maps, helper calls | Cranelift verifier in debug; a read of a field a stub may reach (`Emitter::bound_field`, #1076) | jit (`stub-checked field reads`; #1404 emit/codegen/install instructions, CLIF shape, separate codegen timer); jit-calls (executed/inline entries, separate diagnostic run) |
| 8 | run time | `sparrow-core`: `failures.rs` (identities, regions, resource walks, destroy), `tasks.rs` (async frames, `rt_region_settle`), `heap.rs` (GC), `drivers.rs`, `intrinsics.rs` | when each resource is destroyed (reverse serial order), cancellation and settling | at-most-once destroy, `already_closed`, budgets | runtime, gc; cleanup-count / cleanup-time (#329) |

For interpolated strings (#1811), the lexer resumes text after a balanced substitution.
`analysis/check/interpolation.rs` checks each slot and builds ordered string operations.
`okkama-runtime-core/src/interpolation.rs` provides the shared grammar and rendering
used by `str.fn format` in Sparrow.

A failure names its stage: `syntax error`, `semantic error`, a lowering error, `internal compiler error: lowering
produced invalid IR` (`LoweringError::Internal`, also used for linearity failures;
`OKKAMA_DUMP_INVALID_IR=FILE` writes rejected OIR), an SPB verify error, or a run-time failure with its
trace.

Where one ownership rule lives in several rows, rules.md lists them. The aim is lowering plus the runtime, with
one elaboration pass (#909) and one debug-only checker (#910).

Static keyed object actions (`=>`, #1629 phase A) keep each flat declaration’s key, optional binding, name and
parameter spans in the AST. Registry collection gives each variant a separate
internal method name; `analysis/check/keyed.rs` evaluates literal/const keys,
checks canonical typed duplicates and family result consistency, and indexes values per
object/name to select one method before ordinary argument binding.
Object methods have a cached name index; ordinary overload identities use a hash of
parameter types and the variadic flag, preserving declaration order and IR suffixes (#1631).
Local visibility probes never allocate closure captures. The key binding is a constant
initializer in THIR, omitted when unused. Lowering
uses the existing direct method call and adds no ABI parameter or instruction.
IDE indexing retains the chosen variant's signature and source definition;
unknown keys supply typo fixes and editable source variant stubs. Source edits and key
completion use only accessible enum spellings; incomplete signature help canonicalizes
literals and visible constants, including comments before the selector. Documentation
extracts every key and its parameter signature from each flat source declaration.

Static equality (#1349/#1350) belongs to `analysis/check/comparable.rs`: registry-cached
object/variant declaration summaries reach a finite fixpoint, recording a fixed refusal
and the parameters needed for equality. Field/payload witnesses name nested opaque leaves.
`expr.rs`, `builtin.rs` and `call.rs` share this query for binary operators, value patterns,
array membership/search, array subtraction and test.is/isnt. `variants.rs` recognizes direct
constructors from the binary AST boundary. DEC-04 selects tag-only equality for an explicit
payload-free constructor on either side; otherwise each explicit constructor owes its own
case, and matching tags compare that payload. Recursive payload fields use general deep equality. `consts.rs` checks the original AST
before evaluation. The role policy stays Allowed until #1352. #1350 records first comparison witnesses on
parameters and propagates declaration obligations over written/inferred specializations
after all bodies. An Atomic CAS call (or bound CAS extraction) checks its payload without
constraining Atomic itself. Written body annotations, enum/role signatures and inferred
constructors participate, including nested structural arguments.
Runtime ValCompare, IR opcodes and SPB do not change.

Documentation (#512/#513) is a separate read-only path: `doc::document` reuses
the module graph and declaration registry, then `doc::Documentation` resolves
public declaration links and warning spans. `doc::render` supplies man pages,
search results and IDE documentation. `ide::build` selects declarations using
analysis spans; std path completion uses the same public inventory and editor
overlays, resolving selected entries through LSP `completionItem/resolve`.
This path neither lowers bodies nor generates or executes code.

Template editor support (#1624) lives in CLI `lsp/template.rs`: the server compiles the standard
`template2/generate` once to session-local bytecode and generates buffers in a private temporary tree.
The generated text overlays `target/generated/` with project-relative `.ok` paths (#1628) for normal import resolution; scalar source-map
spans translate diagnostics and editor queries to `.tok` positions in the negotiated encoding. Generated
modules with an ownership header and v1 map redirect definition targets to the template.
Template2 registries contain one flat keyed `render` action per source template,
in sorted key order; ordinary argument checking owns errors for the selected key.
The editor offers key completion, signature help and typo fixes from that family.
“Add key” creates a new `.tok` under Blade's configured root, refuses existing
files and path escapes, then runs normal Blade generation and refreshes overlays.


Documentation checks (#514) consume that same public model. `doc::examples`
classifies CommonMark blocks with source-byte maps; CLI `doctest.rs` compiles
selected examples using the ordinary resolver/lowering/SPB path before
`run -t` runs inline tests. Only explicit runnable metadata permits the
private child: verified bytecode, denied host capabilities, a cleared
environment, disposable directory, bounded capture and wall/RSS/allocation
limits. Unavailable isolation is an explicit compile-only result. Parent-side
instruction maps recover original comment locations for runtime failures.

`doc::coverage` counts public declarations, enum cases and computed view fields
and owns the completed-wave list and resolver-based file identity policy.
IDE indexing reports `missing-docs` warnings (errors for completed std files);
`okkama lsp` leaves the warnings out of what it publishes (#1382), `okkama lint` keeps them;
CLI root check/IR/build/run gates apply the same coverage and identity rule.
Extraction, man and IDE documentation still never generate or execute code.

Channel selection (#509) follows the existing intrinsic path:
`lowering/intrinsics.rs` and `ir::INTRINSICS` register the selector constructor
and async `item`; `sparrow-core/contracts.rs` validates endpoint-array and
selected-result layouts and payload type agreement. `drivers.rs` performs one
atomic receive, queue registration and cleanup; `primitives.rs` updates parked
selectors on close. Channel carrier analysis in `ir/mod.rs` and `failures.rs`
includes endpoints used only through selection. Direct timeout composition
publishes an already committed selection before attempting cancellation and
preserves its winner while awaiting the cancelled timer's cleanup (#940).

Publishing (#515) remains on that read-only path. `doc::document_graph` exposes
all public models in one ordinary import graph for batch export.
`doc::publish` renders man(7)/3ok and standalone HTML with Phase B targets,
and serializes explicit JSON schema v1 (`doc/schema-v1.json`). CLI `man --all`
writes a sorted std catalogue. `tools/install-man.sh` stages generated man
pages for optional installation/packages, with a filename ownership manifest;
`make reference` builds the portable HTML catalogue for okkama-docs.


### Parallel map worker transport (#946)

`std/parallel/map.ok` keeps ordered batches and FutureScope; hidden
`ParallelMapWorkers.bound/close` opt a copied action into one run-local pool.
`okkama-compiler/src/lowering/intrinsics.rs` and `ir/mod.rs` register those
private intrinsics. Worker binding/entry lowering transfers declared receiver
fields, excluding synthetic once slots. `sparrow-core/contracts.rs` checks the
helper's receiver/action types; `worker.rs` retains the spawn codec and driver.
`worker_process.rs` shares Request cancellation, ProcessGroup ownership and
output bounds between one-shot and reusable Unix sessions. `lib.rs::serve_worker`
is the common CLI loop: a fresh Runtime for each request, a separate duplex
control socket, ordinary output pipes. `program.rs` conservatively disables reuse
when native process launches could leave descendants between items. The CLIs'
executable test path preserves their configured worker command; embedding tests
with no command remain process-free.
