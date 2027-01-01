# Debugger Semantics

Proposal for source-level observation in debug profile; changes to language semantics are explicitly out of scope. See [research](research.md), [architecture](architecture.md), [roadmap](roadmap.md), [test strategy](test-strategy.md). Examples are adapted from the audited revision's language documentation and fixtures, not executed in this research. Expected debugger behavior is proposed, not an assertion that this debugger exists.

## 1. Execution and positions

A stop describes a state at one safe point **before** execution of the next language operation. A source point is a real executable event, not every IR instruction or the span attached to an error. Stable key within artifact: (function, sequence point ID, execution occurrence, frame ID). Byte offsets identify half-open regions; adapter converts to client line/column bases, for VS Code UTF-16 columns. Tab is a code unit, not rendered width; CRLF and emoji test cases mandatory. Every point maps to exactly one source identity or explicitly synthetic origin. Current source mismatching digest cannot be used for verified line breakpoints.

Source breakpoint covers all legal points starting at requested line in the same source/function; choose earliest reachable point on that line for default line breakpoint (multiple dynamic nodes can be hit depending on branch/loop). If requested line has no point, relocate forward within same lexical function/source region only; return actual line/column and reason; never shift to another action, file or unexecuted branch silently. Comments/closing braces with only generated cleanup return unverified or relocation as defined. Column breakpoint resolves first point at/after column within line/region where supported. A single source line can contain multiple distinct sequence points; deduplicate same semantic occurrence, do not suppress new loop iterations or recursion. Initial P0 policy: line break stops once each dynamic encounter of line, unless distinct requested column breakpoint; stepping can expose additional points on same line by column; explicit breakpoints override step filters. Event contains all hit IDs. A breakpoint removed at applied boundary cannot fire again from later work.

- Continue resumes from current stopped point; skip *that occurrence once*, not permanent skip by PC. If breakpoint set while paused at current point, no immediate restop without progress. Pause is cooperative; success response means request accepted; stopped event means actual safe suspension. A pause at waiting scheduler can have no source frame. While blocked in native, pending, not stopped.
- Step Into: next executed visible point along current logical execution; if next operation invokes Okkama action/closure, first executable point in callee; if no callee or callee not taken, next point in current frame. Step Over: run until next distinct point in same frame or nearest surviving caller, ignoring deeper routine points unless explicit breakpoint, exception or pause. Step Out: finish current activation, stop at next visible point in caller; if no surviving frame, exit or terminal failure. Frame ID/depth identity, not function name, distinguishes recursion. Step plans use dynamic occurrence not line inequality.
- At branch only chosen path stops. Return/throw points before effect, then after return in caller next executable point. No duplicate stop for synthetic copying or implicit cleanup; visible user `destroy`/defer actions genuinely executed may be entered or break at their source, while compiler-only machinery hidden.
- Continue/step do not change outputs, order of user actions, method selection, exception category, ownership, allocation lifetime contract, or resource shutdown. Debug rebuild may allocate more and pause affects wall time/external observers; semantic equivalence for deterministic inputs is observable result, not identical timings or GC schedule. No retries implicit.
- Running state requests for stack/variables fail (or require explicit pause); no background inspection. Every stopped state has new epoch; stale frame/reference rejected. Same handle may alias same object during one epoch, never after continue.

## 2. Worked source examples

### Actions, delegation and constructors

Excerpt of [12-delegation.ok](../OkkamaBible/examples/12-delegation.ok):

```okkama
object Counter {
    has start is int;
    Counter(:start);
    total(step is int = 1) is int {
        start + step;
    }
}
object Wallet {
    has counter is Counter;
    Wallet(:counter);
    total(step is int = 10) is int by counter;
}
```

Calling `Wallet(counter: Counter(start: 5)).total()` binds step 10 to Wallet's delegated action and forwards it to Counter; stepping into reveals real delegated boundary (show wrapper at `by counter`, then Counter action) and result 15. On step over, stop after action with return stored; don't re-evaluate either. Where lowering omits a wrapper, represent a source synthetic delegate point and callee, not fabricate a physical frame; debug profile should preserve explicit wrapper where possible. Default param expression evaluated at call with declaration provenance and call-site association; no new evaluation to show its value.

A written constructor body has entry and actual field assignment/validation points; uninitialized field before binding displays <uninitialized>. Shorthand `Counter(:start);` is one source-level entry, arguments in scope; generated field init not independently breakable. For automatic constructor:

```okkama
object Point {
    has x, y is int;
}
main() is int {
    let point = Point(x: 2, y: 3);
    0;
}
```

Automatically synthesized constructor has no body to break in. Step Into may show a synthetic frame associated with call site only in advanced view; normal step reaches next source point (no invented line). Preserve parameter values after call where live; `point` isn't visible before successful binding. Pinned grammar supports blocks, not action-body `=` yet (see research). **If** adopted, `total(step is int) is int = start + step;` has an entry/one expression point, same semantics as block, no fake line or artificial return as second step. Likewise result-type inference is display metadata after analysis, not change to language. Do not write tests assuming unlanded syntax.

### Call chains, control and postfix conditions

```okkama
let squares = (1..=5).map($ * $);
let odd = squares.filter() -> n { n % 2 == 1; };
```

As in [language guide](../agents/language.md#5-expressions-and-control-flow): distinguish call target, argument expression, functional lambda and return sites, even if formatter compacts a chain onto one line. For `first().second().third()` Step Into follows actual call order, Step Over one expression/call point (if column presentation is available, repeated steps may stay on line), or whole statement if only one sequence point. Evaluate no call twice. Multi-line expressions associate each call/subexpression with its authored range; continuations without a separate operation don't provide breakpoint. Two statements on same line have distinct statement IDs; line breakpoint first encounter, explicit column can select second. Generated `$ * $` lambda has source anchor, captures and synthetic name; no fake variable names.

From [agents language](../agents/language.md):

```okkama
first_negative() is int {
    for items -> item {
        return item if item < 0;
    }
    0;
}
```

Stop before condition, only when true enter return event; if false go to next executed loop/after point. Guard condition and effect must not get confused. On each new iteration the binding `item` is the current iteration's value. No extra conditional evaluation. For if-expression branches, result variable unavailable until selected branch completes.

### Match, local scope and ADT

Excerpt of [07-maybe.ok](../OkkamaBible/examples/07-maybe.ok):

```okkama
let greeting = match users.find(1) {
    case Maybe.some(name): "hello, " + name;
    case Maybe.none: "hello, stranger";
};
```

Step the scrutinee call once; step into active arm only. `name` is bound only in some arm and unavailable outside; never show stale register contents from a preceding arm or iteration. `greeting` available when assignment completes. Nested/shadowed variables use declaration ID and innermost visible lexical scope (outer displayed in its own scope only if meaningful). At a phi/join use active predecessor's value, not first location's register. ADT display `Maybe.some("Ada")` with tag and payload; none has no payload. Wildcard not a local. No user equality or display method calls for rendering.

### Successors and views

Excerpt of [12-cap-snapshot.ok](../OkkamaBible/examples/12-cap-snapshot.ok):

```okkama
object Order {
    has number is int;
    has paid is bool = false;
    Order(:number);
    settled() is ^Order { ^paid = true; }
    shows Status {
        line is string { "#" + number.string() + (if paid { " paid"; } else { " open"; }); }
    }
}
```

After `let before = order::Status;` and `let after = order.settled();`, if both are live, Internal State distinguishes old object (paid false) and result (paid true). Staged successor fields only while valid in successor action, never a mutation to the old instance. View object remains bound to old version; expanding "Public Views → Status → line" displays *computed, not evaluated*. Inspecting is not execution. Later explicit code `before::line` really evaluates and may be stepped into; its result can be inspected when live. A compiler-proven direct stored projection can be shown without invoking action. If no proof, mark computed, even if optimizer often inlines it. Public Views lists each view with per-specialization types; no evaluating all of them just to expand object.

Internal State expands user-declared fields, even private, with declared type and runtime concrete type. Show all implemented roles (names/typed contracts), including when held as one role; no invoking actions. For generic `Pair<K,V>` in [17-generics.ok](../OkkamaBible/examples/17-generics.ok), instance types Pair<string,int> and Pair<int,string> differ, show concrete types if metadata proves them. Show delegation metadata/target field separately, not simulate dispatch. Native handles opaque, Atomic/future/channel states only via safe approved read model; hidden implementation slots not default tree. Arrays/maps appear logically (length, paged index/entries). Non-string map keys display with typed representation, no key lookup/equality to enumerate. Distinguish <unavailable>, <uninitialized>, <destroyed>, <opaque>, <truncated>, and <computed, not evaluated>; these are debugger states, not Okkama nulls.

### Closures, async and native boundaries

Excerpt of [18-capture.ok](../OkkamaBible/examples/18-capture.ok):

```okkama
let counter = Counter(count: 1);
let early = () is int { counter.count(); };
counter = counter.bumped();
let late = () is int { counter.count(); };
```

The two closures capture different versions. When entering early, capture counter count=1 as long as live, late count=2. Closures show source anchor, capture names/type/value availability, receiver if captured, no extra invocation. No allocation to keep captures alive beyond program ownership.

From [18-async.ok](../OkkamaBible/examples/18-async.ok): `async load(id is int) is string { label(await source.fetch(id)); }`. Creating a cold future does not execute body; step into creation may stop at the creation point, not body. Await that starts the body can stop at actual executed source; if suspended, step plan follows same tracked task/activation when execution resumes, allowing other tasks to run, but explicit breakpoint in another task can interrupt. P0 shows only active physical frames plus current task annotation; if waiting, show waiting state, not fabricated caller chains. If tracked task completes/cancels, stop next available caller or report plan complete; if no known lexical caller, clear plan and continue until breakpoint/pause/exit. All VM tasks freeze at committed stop. External requests may be in flight; P2 exposes parked tasks, spawn/await causal relations, worker/process boundaries. No promise of instant pause inside blocking native code or stepping into external compiled Rust; step over as opaque, allow explicit native boundary frame and error metadata.

### Failure

[10-failure.ok](../OkkamaBible/examples/10-failure.ok) demonstrates typed error payloads/rethrow and cause. At `confirm names.has(id) else throw Missing.user(id);` in [07-maybe.ok](../OkkamaBible/examples/07-maybe.ok), stop for ordinary breakpoint before throw. With uncaught filter only, errors handled by try/catch, try? and valid recovery do not stop merely at throw. Error escaping top-level observable execution stops once, including asynchronous final uncaught classification. Use preserved qualified type/tag/payload, cause/secondary failures and source trace. For final failure whose active frame has already unwound, stop with explicit terminal snapshot and unavailable locals (not fake live frame). Continue completes process exit, no rethrow or re-execution. For panic/poisoned runtime only validated captured diagnostics, no unsafe heap inspection. Cancellation distinct from unhandled language error; user terminate never masquerades as caught program exception. P1 first-chance/filtered exception breakpoints separate.

## 3. Explicit evaluation / advanced behavior

P0 no evaluate or mutation, including editor hover/watch that calls code; safe Scopes/Variables only. Optional P1 restricted evaluator: parse using normal compiler and name/type resolution in frame context, read-only constants/local/field/collection traversal and other provably non-effecting operations; deny arbitrary calls, native, I/O, await, assignment, successor action, once let and ownership-changing operations. Not a sandbox waiver: define time/memory limits, no hidden evaluation when expansion/watch refresh would invoke user code. Any later opt-in effectful eval requires separate semantics, explicit user action, warnings, GC/ownership safety and test oracle. Conditional breakpoint predicates require same restriction, failures reported as breakpoint-error without target side effects; hit counts per installed breakpoint reset per session; logpoints emit debugger output only from approved snapshot words. Skip-library P1 filters stepping only, not explicit breakpoints or uncaught events.

P2 attach/remote/async/JIT remain not supported until specific state recovery and security contracts. P3 reverse stepping observes recorded history only where replay is deterministic; never automatically replay I/O/irreversible side effects. Language semantics remain authoritative.
