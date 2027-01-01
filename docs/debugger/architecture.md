# Debugger Architecture

**Accepted by the owner on 2027-01-01 with the amendments of the [roadmap](roadmap.md).** Audited develop: b74645a8f83cc199dc38d8e2e492f0e2f19f6b46. See [research](research.md), [semantics](semantics.md), [roadmap](roadmap.md), [tests](test-strategy.md). Parent #1859, research #1860. Component and API names below are candidates, not existing Rust interfaces.

## 1. Recommended structure

```mermaid
flowchart TD
    IDE["VS Code, Neovim, other DAP clients"] <-->|"DAP stdio"| Adapter["Okkama Debug Adapter (Rust CLI / protocol)"]
    UI["Future console debugger"] --> Session
    Adapter <-->|"typed session commands / events"| Session["Debug session host (launch, compile, lifecycle, I/O)"]
    Compiler["Compiler: debug profile + sequence points + binding locations"] --> Artifacts["Verified SPB + optional versioned debug metadata"]
    Artifacts --> Session
    Session <-->|"bounded messages; no raw heap pointers"| VM["Sparrow debug interface; VM thread"]
    VM --> Debug["Selected debug interpreter dispatch"]
    Debug --> Existing["Existing instructions, GC, ownership, scheduler, native helpers"]
    VM --> Inspect["Read-only structured inspection"]
    VM -. "future, not MVP" .-> JIT["JIT: source/value/deopt maps"]
```

Rust fits existing crates, serde/CLI, in-process Runtime and typed metadata. VS Code JavaScript remains thin: configuration, path resolution, factory, optional UX. Avoid separate executable installation by shipping an `okkama debug --dap` entry point in standard CLI, gated by capability/version handshake. Separate crate/module for DAP parsing and JSON, no DAP or VS Code types below session host. Internal control surface is Rust types, not a premature public ABI/network protocol.

Session creates/owns a verified debug runtime on existing VM thread mechanism; adapter reads requests and serializes events on control thread. No runtime reference crosses threads. Same process is simplest MVP; front-end process and debuggee process are separate from IDE. Isolation is equivalent to launching user code as local user: no privileged daemon. Child-process transport can be added if interactive terminal/worker or crash containment warrants it, without coupling VM to JSON. Native abort may still kill adapter; extension must present exit, rather than promise an exception event.

## 2. Compiler and artifacts

Explicit opt-in `DebugProfile` selected at compile/load, included in build/cache fingerprint; normal run/build/exec behavior and SPB decoder unchanged. Disable transformation passes that eliminate calls/values or relocate points for debug profile at first, using typed profile with compiler-owned allowlist, not global environment-dependent behavior. Mandatory semantic lowering, checks, ownership/region cleanup, verifiers and type specialization remain. Review all remaining transforms and diagnostic costs. Existing `with_passes` / `OKKAMA_IR_PASSES=none` are useful feasibility controls, not a public debugger contract.

Do not overload the existing v1 diagnostic .map. Option: companion app.spb.debug (name provisional), or equivalent in-memory shared structure for source launch. Existing `Locations` digest/path/source logic reused; design a separate schema and serializer. Normal artifacts omit it by default and do not pay parse/validation cost. Prefer preserving SPB v24; changing ABI/codec only after measured need. Pair debug metadata with actual SPB digest, compiler profile/schema ID and source content digests. Source table resolves project-relative, std-relative and explicitly permitted other roots; do not serialize absolute home paths/source text by default. Check path traversal/symlink policy, bounded input sizes/counts, integer overflow, cross references, type IDs and PC ranges. Reject stale/damaged map atomically. Debug launch fails clearly for missing required metadata (no blind source matching).

Suggested abstract records:

| Record | Fields / invariants |
|---|---|
| Artifact | schema/version, SPB digest, debug profile, source identities and digests, exact compiler/stdlib identity |
| Source | source ID, path class/canonical relative path, hash; line offsets + canonical UTF-8 byte positions |
| Function | FuncRef, logical function identity, source owner, name, optional source-declared receiver/param signatures, specialization, synthetic provenance |
| SequencePoint | point ID unique in artifact, function, executable pre-instruction PC, span (file+byte range), category (entry, observable expression/call, return/throw, branch, generated), per-frame occurrence; multiple PCs may share a line but not necessarily point ID |
| Binding | declaration ID from THIR including name/span/module, lexical scope, declared type, param/local/capture/receiver, flags |
| Location | binding ID, control-flow/sequence-point availability plus storage expression (register, valid constant, capture or unavailable); type, initialization and semantic liveness independently established; no raw pointers |
| Projection | owner specialization + view ID and field names/types; stored-field proof only when compiler can establish exact passive read; computed marker otherwise |
| Provenance | source owner, source anchor and synthetic class, future inline chain + callsite/transform provenance independent of GC maps |

Collect local provenance when BodyLowerer still has LocalId↔Var↔ValueId; keep stable symbolic identity through control-flow joins and assignments, finalize location ranges after bytecode mapping. A range alone is insufficient if branches initialize different values; explicit join state or mark unavailable. Build inverse source→sequence-point table; generated steps and duplicate span from lowering not automatically breakable. Preserve distinction between span-for-diagnostic and sequence-point-for-stop. Metadata self-check cross-validates SPB verifier outputs, not the reverse. No method/constructor invocation merely to obtain a displayed value.

## 3. Execution control and lifecycle

States: Created → Configuring → Running ⇄ Stopped(epoch) → Terminating → Exited; failure during launch → Exited. Commands are serial within session; request IDs managed by adapter; VM commands stamped with epoch and sequence. A stop commits when VM reaches safe boundary and publishes immutable frame descriptions. Arbitrary DAP requests while running must not read memory. Breakpoint changes accepted while running can be queued and atomically applied at next VM safe point, then response/verified event reflects actual state. Clearly distinguish queued pause from stopped event.

Representative internal messages (conceptual):

- Launch(artifact, settings, output/input route), SetBreakpoints(source ID, points), Pause, Continue(epoch), Step(epoch, frame ID, kind), Terminate.
- Threads/Stack(epoch, task/filter/page), Scopes(epoch, frame ID), Children(epoch, value ID, range), Exception(epoch); all return serializable copies, no Word, Ctx or references.
- Ready, BreakpointsApplied, Stopped(epoch, reason, active task/frame, hit IDs), Continued, Output(category, bytes/text), Terminating, Exited(code/failure info), Failed(command/error).

Normal interpreter and JIT must not execute a new per-instruction debug test. First candidate: compile one shared dispatch body into two statically specialized paths (e.g. const generic mode or macro with no duplicated opcode semantics). Select once at entry, with debug-only per-instruction/safe-point polling. Pure interpreter, no tier/OSR/JIT; explicitly call Engine::Interpreter before run. Forbid debugger reentry into runtime or language. At pre-op safe boundary, capture precise local PC and current activation, not stale Activation.pc. All owner/heap reads only VM thread while paused at consistent point (no partially executed op, no active mutable Rust borrow). Block there, service bounded read/control messages, then release to same PC; do not re-enter or unwind Rust call stack merely to suspend. Native callbacks may reenter interpreter, use logical activation IDs and current safe-boundary proof. Release lock before opaque native call.

Existing budget interruption stops execution, unsuitable for resumable Pause. Use independent debug control signal and scheduler wakeup while awaiting external I/O; co-operatively handle at safe points, preserve pending completion queues. In external blocking native operation report pause pending, do **not** emit stopped until acknowledged. Define termination: cooperative budget interrupt / cleanup with bounded timeout; fallback OS termination of adapter/debuggee only if no response, warn that cleanup may not run. No forceful pause or arbitrary signal-based heap inspection.

Thread/task model P0: one Sparrow runtime, all its user-code execution stops together. Present one DAP logical thread ("Sparrow VM") plus current task identity and real physical frames; do not equate Future with OS thread. On task resumption, later same frame ID can be associated only with explicit live task activation, never use heap address as public ID. When scheduler idle, can stop with no source frame and indicate waiting; live task lists and suspended async frames P2. External effects may continue even while VM stopped; other worker processes not controlled, advertise allThreadsStopped for the represented runtime only and document workers opaque or disallow debug-worker launch in P0.

## 4. Inspections

Use existing Program type/object/enum/role descriptors and factor safe structured reader from dump.Values, without invoking Dumper or native I/O. Validate availability before reading register, typed Word decoding by representation, descriptor and bounds, heap liveness/ownership and initialization (including partial constructor and successor stage). Low-level source liveness is distinct from GC roots. A value legitimately destroyed by language cleanup is unavailable; never extend lifetime to preserve debugger visibility. No user actions, role dispatch, computed projections, hashing/equality/toString, foreign getters, async waits, or once-let cache initialization.

At Stop, assign opaque handles scoped to epoch; stop retains only legally live references under VM-owned inspection and bounded lifetime. Prefer reconstructing paths from valid root IDs and serialize on demand. Never send raw addresses, Rust values, native handles or stale references to adapter. Invalidate all frame/value IDs on resume, terminate, runtime death; reject old epoch. Pagination and bounded string/collection/depth/node/byte ceilings; detect cycles without equality dispatch (VM identity only); no unbounded prefetch. Default proposed limits: 100 child items, 4 KiB string preview, depth 8, 1 MiB response, larger via bounded explicit paging. Treat limits as product parameters, not measured thresholds. Explicitly redact opaque native secrets/handles; local debugger is privileged and internal private fields can contain secrets, avoid telemetry/logging or automatic dumps; only user-chosen expansions.

Internal State: declaration-order source fields, concrete specialization, role contract list, active ADT tag/payload, current receiver/capture; synthesized fields and region/once cache under optional advanced node, uninitialized distinct. Public Views: enumerate all declared `shows` by owner; stored values only when metadata proves direct accessible field; computed field label "not evaluated" by default. Show role contract type + runtime concrete type, delegation target description without calling it; successors display staged values only where verified, old references separate (never infer mutation). Persistent collections show logical indices/key-value entries, not trie/HAMT, payload storage or addresses. See [semantics](semantics.md).

## 5. Adapter / editor

DAP implementation in Rust isolated module; use checked Content-Length JSON framing with max request size, error responses, no log text on protocol stdout, stderr reserved for adapter diagnostics. VM program stdout/stderr forwarded as DAP output events; don't route arbitrary target text to frames. Launch owns VM and all declared resources; session shutdown consumes queued events exactly once, emits exited then terminated, releases handles and closes pipes. Disconnect while stopped must unblock VM; explicit default terminate launch target, no detach/attach promise. DAP command sequence tests without IDE. If toolchain mismatch or stdlib absent, clear launch error. Client version handshake via supported request set or CLI capability probe; existing LSP stays independent.

Minimum DAP surface (see [overview](https://microsoft.github.io/debug-adapter-protocol/overview.html) and [spec](https://microsoft.github.io/debug-adapter-protocol/specification)):

| Client request | Adapter behavior |
|---|---|
| initialize | Respond with capabilities: supportsConfigurationDoneRequest, supportsTerminateRequest, supportsExceptionInfoRequest if implemented, exceptionBreakpointFilters (uncaught only). Do not announce unsupported features. Respect line/column conventions and path format. |
| launch | Compile supplied .ok/root through same CLI loader with debug profile, validate artifact/metadata; emit initialized when configuration accepted, reply appropriately without requiring client to deadlock waiting for launch. Hold target before start. Args/cwd/env explicit. Reject attach. |
| setBreakpoints | Replace complete per-source set; verified and actual line/column or unverified reason. While running await bounded apply at VM safe point; can return unverified/pending followed by breakpoint change event. |
| setExceptionBreakpoints | Only uncaught filter; no conditions. Configure before start or at safe boundary. |
| configurationDone | Start target only after configuration is complete; optional stopOnEntry. |
| threads, stackTrace, scopes, variables, source, exceptionInfo | Stop epoch, stable frame/value IDs, paging, source content only from authorized matching source; structured errors for invalid state. |
| continue, pause, next, stepIn, stepOut | Drive VM commands; continued and stopped events in serialized order, actual stop not optimistic. |
| terminate, disconnect | Stop/cleanup, return response once, support process death and duplicate shutdown idempotently. |
| events | initialized, output, breakpoint, stopped, continued, thread if task model exposed, exited, terminated; no thread event invented for each function. |

Do not implement setVariable, setExpression, evaluate, hitCondition, function breakpoints, logpoints, data/instruction breakpoints, restartFrame, step back or arbitrary memory reads in P0. Reject unsupported requests with explicit error. For Run without Debug, normal CLI/engine; do not send through debug profile. No implicit launch of untrusted workspace scripts, respect VS Code Workspace Trust.

Example proposed launch.json (contract to review):

```json
{
  "version": "0.2.0",
  "configurations": [{
    "name": "Debug Okkama",
    "type": "okkama",
    "request": "launch",
    "program": "${workspaceFolder}/main.ok",
    "cwd": "${workspaceFolder}",
    "args": [],
    "stopOnEntry": false,
    "console": "internalConsole"
  }]
}
```

Reuse serverPath/stdlibPath/importDirs resolution via shared helper (name may be toolchainPath alias after review). Extension contributes debuggers/type, language, configuration schema and initial config; DebugAdapterExecutable launches correct toolchain on workspace extension host. F5 from .ok file. Remote SSH/Dev Containers run the workspace extension host and adapter next to sources and compiler, DAP transported by VS Code infrastructure; **not** public remote attach. No remote socket/PID attach in P0. Verify native ARM64/macOS and Linux x64 plus advertised hosts and packaging. User code stdin: P0 can use an explicit input file for reproducible tests, default EOF for internalConsole; interactive input via runInTerminal / private child I/O transport requires explicit product choice. If interactive F5 is required, add it as P0 gate rather than pretending debug-console text feeds stdin. Proposed `okkama debug main.ok` console frontend deferred P2; only `okkama debug --dap` P0 supported, CLI error/help for other invocations.

## 6. Cost trade-offs (estimates, not measurements)

| Option | Normal runtime cost | Debug runtime / size / memory | Complexity & optimization |
|---|---|---|---|
| Separate statically specialized dispatch, opt-in sidecar (recommended) | No new branch/metadata load in normal dispatch by construction; possible binary text/code-cache footprint, measure. | Map load/index O(points+bindings+locations), debug dispatch/poll branches, slower unoptimized code; bounded handles per stop; larger CLI binary. | Shared instruction implementation avoids drift; compiler metadata profile independently evolves. |
| Shared dispatch with enabled flag/hooks | Branch/indirect read per op even disabled, instruction footprint. | Simple hook, moderate stop overhead. | Easy first implementation, violates target unless proven negligible; reject as default. |
| Instrumented bytecode | No cost for non-instrumented SPB; possible opcode table changes for all. | Larger code/maps; new probes may shift PCs, affect budget/ownership, GC and verifier. | Extra instruction semantics and transforms; use only if profile-level dispatch fails measurements. |
| Dynamic breakpoint patching | Normal binary untouched if no patch; potential hot-code checks. | Trap lookup fast for sparse breakpoints, but code mutation/invalidation, bookkeeping and thread-safety cost. | Current interpreter loads immutable code/plans; editing invalidates assumptions and requires verifier/GC review. Not MVP. |
| Safepoint-only control | Existing poll cost or none; no arbitrary new checks. | Fast but coarse: straight-line blocks/native I/O delay pause. | Reuse safety boundaries, add debug-only sequence-point checks; alone cannot stop at lines or step. |
| Debug map loaded only when asked / strip on release | Zero load/runtime cost; normal .map behavior retained. | Disk bytes and indexing measured separately; release strip keeps diagnostics unaffected. | Version/digest/path validation and build cache identity required. |

Gate proposal: compare same native normal-profile builds before/after debugger infrastructure, no debug metadata loaded, same artifact checksum/semantics except declared version changes. Goal no extra dispatch instructions, ≤1% median warmed throughput and startup when noise permits, ≤2% p95/peak RSS provisionally; no artificial absolute guarantee, repeat paired samples and investigate any stable regression before approval. Report separate binary size, compilation time, .map/.debug size, debug no-breakpoint throughput, stopped inspection latency and memory cap. Owner must ratify thresholds. [Tests](test-strategy.md) specifies methodology.

## 7. Beyond MVP

JIT: common source and binding identity survive into final bytecode, then machine PC→bytecode→source and inline chain; JIT needs logical frame states for registers/constants/spills/rematerialized object fields; annotate safepoints, reconstruct all live values and ownership before switching engines. Existing stack maps track only GC roots at return addresses, not logical source state. Current interpreter→JIT OSR path is not evidence of deoptimization. Test no tiering in P0. P2 prototype deopt at restricted safe points, disabled independently of normal JIT; refuse optimized breakpoints when value/position unavailable, don't implement machine trap insertion until W^X, instruction cache synchronization and code-lifetime review.

Remote/attach: explicit opt-in private endpoint, authentication/authorization, source mapping, same-user transport and lifecycle isolation plus test with disconnected client, no default public listener; attach to arbitrary already-running JIT is a separate design, not assumed possible. P3 recording: define replay boundary before discussing persistent snapshots; record scheduler choices/time/random/native input and model irreversible side effects without repeating external I/O. Immutability helps share immutable value graphs but not resources, live refs, frames or scheduler.

## 8. Decisions for owner

Answered on 2027-01-01, see the accepted plan in the [roadmap](roadmap.md).

1. Two specialized interpreter paths with common instruction semantics + typed debug compiler profile, or another zero-cost strategy?
2. Optional dedicated digest-bound debug sidecar vs extension of .map, and launch source-only vs explicit prebuilt debug artifacts in MVP?
3. Confirm source-level steps, all-stop one runtime and native/async boundaries; accept terminal exception snapshot with unavailable locals when safe pre-unwind cannot be proven?
4. Internal State access to private values; computed Views never evaluate implicitly; P1 explicitly constrained evaluation only?
5. InternalConsole with input-file for initial F5, or interactive terminal mandatory in P0?
6. Proposed performance gate/no regression and test platforms; planning milestone #56 is independent of release target or deadline.
