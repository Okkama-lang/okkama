# Independent verification B — Okkama 0.8.0

Status: REVIEW COMPLETE for the assigned original-release snapshot. Four findings remain reported below (one compiler defect, one example-code defect, two classification questions); neither code nor intended rules were changed to hide them.

Scope: remaining prose of 04, 11, 23 and A; all prose of 17–22, 24–27 and D; section-by-section EN/RU comparison. Existing rows in VERIFY-0.8.0.md, example executions and the first pass's cross-reference scan are excluded.

Reference: immutable original 0.8.0 snapshot; checkout `9b3f57585010fc5ecc65932f2b8a5cb74e215cb7`, branch `verify/bible-080b`; workspace version 0.8.0. Own release target `/Volumes/SamsungSSD/stuff/okkama-work/t-080-vbibleB`. Every probe sets `OKKAMA_STDLIB_DIR=/Volumes/SamsungSSD/stuff/okkama-work/p-080-vbible2/std`. No installed executable is used.

Authority: observed release behaviour > deciding source > conformance > documents. Owner rulings in docs/map/decisions.md, especially 2026-12-12: documents state intent; strict generic bounds; checked role narrowing; project-wide package visibility. No code changes or commits.

Evidence paths are repository-relative. `C/` abbreviates `okkama-rs/crates/okkama-compiler/src/`; `S/` abbreviates `okkama-rs/crates/sparrow-core/src/`; `R/` abbreviates `okkama-rs/crates/okkama-runtime-core/src/`; `CLI/` abbreviates `okkama-rs/crates/okkama-cli/src/`. A row applies to both translations unless it says otherwise. Semantic claims and translation parity are tracked separately. History/motivation is excluded.

## Findings

### B-F1 - untyped bound-action alias bypasses the required boundary (code defect)

Section 18.5 and the diagnostic require an exact action-type boundary before a bound action can be called. A fresh untyped alias drops the check:

```typescript
module probe;
object O { O(); x(n is int) is int { n; } }
main() is int {
    let f = O().x;
    let g = f;
    g(0);
}
```

`OKKAMA_STDLIB_DIR=<worktree>/std <target>/release/okkama check <target>/probes/bound-alias.ok`: exit 0, no output. Control, replacing the last two statements by `f(0);`: exit 1, `semantic error: Bound action requires an exact action-type boundary before it can be called`.

Deciding code: C/analysis/check/stmt.rs:285 records only an initializer whose immediate THIR kind is BoundAction; C/analysis/check/call.rs:937 checks that list, so it loses the property at an untyped alias. Intended rule is also pinned by okkama-rs/crates/okkama-compiler/tests/analysis.rs:1111. No rule or code was changed.

### B-F2 - std inline-test/example coverage does not meet the written rule (classification open)

Sections 22.5 and 22.8 require a short checked example and an inline test for every public object; docs/std-principles.md sections 3 and 7 state those as review requirements. The release has 39 source modules declaring public objects but no inline test declarations. Minimal witness: std/db/acquisition.ok declares public DbAcquisition (line 18) and PortableDbAcquiring (line 78), with no test and no code example in the module.

Reproduction: `OKKAMA_STDLIB_DIR=<worktree>/std <target>/release/okkama ast --format json std/db/acquisition.ok` exits 0. Counting root items gives `ObjectDecl: 2, RoleDecl: 1`, no TestDecl. Source reading confirms that its comments contain descriptions but no example. Complete static inventory is in `<target>/std-static-inventory.json`; this count is not a claim about indirect test coverage elsewhere.

Reading A: the stated review requirement is intended; missing inline tests/examples are a code/test coverage gap. Reading B: “has” overstates an aspirational rule; the factual wording should become normative. Since the owner rule forbids documenting a defect, the requirement and code are left unchanged pending classification.

### B-F3 - empty standard input escapes the tally example (example-code defect)

Chapter 23 promises to count standard input when no file is supplied. `docs/OkkamaBible/examples/tally/tool.ok:34` calls `input.content()` before its empty-text branch; `std/io/stdin.ok:277` explicitly throws `EndOfInput.reached` for an empty source. Tool.outcome catches only CliFailure, TallyError and FileError (example lines 133-139). Thus empty stdin escapes rather than producing zero counts. This is a defect of the book's Disk adapter, not a request to change the intentional Utf8Input EOF contract.

Minimal source-equivalent repro (own release `check`: exit 0; runtime outcome established from the deciding source, not claimed observed):

```typescript
module probe;
import "io/stdin" take Utf8Input;
import "io/buffer" take ByteBuffer;
main() is int {
    let input = Utf8Input(ByteBuffer().reading());
    defer input.close();
    input.content();
    0;
}
```

Expected under the tool's stated counting contract: an empty line array and zero counts. Actual source path: Utf8Input.read_more (stdin.ok:310) gets [], sets EOF, then content throws EndOfInput. The minimal program therefore throws EndOfInput. The example file is outside this task's edit allowlist; neither it nor the prose contract was changed. A coordinator fix should catch EndOfInput in Disk.input or consume lines through a protocol whose empty input is an empty collection.

### B-F4 - cap-name casing differs from Appendix A (classification open)

A.1 places caps in TYPE_NAME; A.2 requires TYPE_NAME in both cap declarations. docs/agents/language.md:1636,1644 also uses upper-case Name. The release accepts:

```typescript
module probe;
object A { A(); cap card { x is int { 1; } } }
main() is int { let v = A()::card; v::x; }
```

`OKKAMA_STDLIB_DIR=<worktree>/std <target>/release/okkama check <target>/probes/lower-cap.ok`: exit 0, no output. C/syntax/parser/decl.rs:729 uses consume_name rather than consume_type_name; C/analysis/registry.rs:1412 stores the name without a casing check. Reading A: the documented uppercase type-name rule is intended, so the parser/checker misses it. Reading B: cap names intentionally use unrestricted member names, so the two EBNFs are too narrow. No unambiguous owner ruling or conformance case settles this; text and code remain unchanged.

### Execution infrastructure

Own offline release build of okkama-cli, sparrow-cli and blade-cli passed (`Finished release profile [optimized] ... in 5m 54s`). Own executable reports `okkama 0.8.0`. Compiler-only probes work.

A caged run fails before launching user code: `PermissionError: [Errno 1] Operation not permitted: /bin/ps`. Required escalation retry returned `Rejected("approval request failed")`. Runtime observations are not claimed for that run; deciding code remains an allowed evidence source. The coordinator owns `build.py --check`; it is not rerun here.

## Snapshot and final checks

The moving release/080 branch advanced during this review to 794bf64bb (including first-pass fixes #1470-1472). This pass deliberately targets the original 0.8.0 release snapshot stated above, whose language/runtime/std source matches tag v0.7.10: `git diff --stat v0.7.10 -- okkama-rs std` lists only Cargo.toml/Cargo.lock release-version metadata. All file:line evidence refers to this worktree snapshot, not the later moving branch.

Static validation: own release build passed; minimal semantic probes include the rejected/accepted bound-action control pair, unsupported worker enum, SortedBy with unordered elements, any restrictions, lowercase cap, empty-input adapter and corrected interruption sketch. Example programs were not re-executed. Full std formatter check passed. EN/RU example placeholder multisets and all fenced Okkama blocks (ignoring comments/whitespace) agree for every assigned chapter. All cited repository paths/line bounds were checked; `git diff --check` passed. No source code or unassigned documents were edited, and no commit was made.

## Ledger

| Chapter/section | Claim | Evidence | Verdict |
|---|---|---|---|
| 17-generics 17.1 | Objects accept type parameters. | C/syntax/parser/decl.rs:235 | ok |
| 17-generics 17.1 | Roles accept type parameters. | C/syntax/parser/decl.rs:780 | ok |
| 17-generics 17.1 | Enums accept type parameters. | C/syntax/parser/decl.rs:873 | ok |
| 17-generics 17.1 | Parameter names must be type names. | C/syntax/parser/types.rs:172 | ok |
| 17-generics 17.1 | Parameter names cannot shadow the declaration. | C/syntax/parser/types.rs:177 | ok |
| 17-generics 17.1 | Parameter names must be unique. | C/syntax/parser/types.rs:186 | ok |
| 17-generics 17.1 | A written specialization supplies exactly the declared arity. | C/analysis/registry.rs:1865 | ok |
| 17-generics 17.1 | A non-generic type refuses type arguments. | C/analysis/registry.rs:1857 | ok |
| 17-generics 17.1 | A parameter cannot itself take type arguments. | C/analysis/registry.rs:1775 | ok |
| 17-generics 17.1 | Generic actions have no source syntax. | C/syntax/parser/decl.rs:506,514 | ok |
| 17-generics 17.1 | Generic defaults are checked with substituted arguments. | C/analysis/check/call.rs:1033,1433,2192 | ok |
| 17-generics 17.2 | Numeric categories do not unify through promotion. | C/analysis/check/generics.rs:434 | ok |
| 17-generics 17.2 | Generic inference never invents a common union or any. | C/analysis/check/generics.rs:413 | ok |
| 17-generics 17.3 | Expected object type binds its parameters first. | C/analysis/check/generics.rs:49,170 | ok |
| 17-generics 17.3 | Expected role type binds the object's matching implemented role. | C/analysis/check/generics.rs:56 | ok |
| 17-generics 17.3 | Array elements provide equations, except untyped empty arrays. | C/analysis/check/generics.rs:330 | ok |
| 17-generics 17.3 | Map key and value provide equations. | C/analysis/check/generics.rs:334 | ok |
| 17-generics 17.3 | Nested object specializations provide equations. | C/analysis/check/generics.rs:373 | ok |
| 17-generics 17.3 | Each variadic argument provides evidence. | C/analysis/check/generics.rs:244 | ok |
| 17-generics 17.3 | Spread variadic elements provide evidence. | C/analysis/check/generics.rs:177 | ok |
| 17-generics 17.3 | Conflicting equations name both types. | C/analysis/check/generics.rs:434 | ok |
| 17-generics 17.3 | Missing evidence names the unresolved parameter. | C/analysis/check/generics.rs:193 | ok |
| 17-generics 17.3 | Empty untagged collections give no parameter evidence. | C/analysis/check/generics.rs:415 | ok |
| 17-generics 17.3 | A role and an implementing object retain the role. | C/analysis/check/generics.rs:426 | ok |
| 17-generics 17.3 | Two unrelated concrete objects do not infer a common role. | C/analysis/check/generics.rs:434 | ok |
| 17-generics 17.3 | Constructors fitting the call participate in inference. | C/analysis/check/generics.rs:78,125 | text fixed |
| 17-generics 17.3 | Fixed and shorthand constructors precede variadic constructors. | C/analysis/check/generics.rs:87,101 | ok |
| 17-generics 17.3 | Differing successful specializations are ambiguous. | C/analysis/check/generics.rs:149 | ok |
| 17-generics 17.3 | Action signatures give parameter and result evidence. | C/analysis/check/generics.rs:351 | ok |
| 17-generics 17.3 | Future<void> infers a result parameter as void. | C/analysis/check/generics.rs:350 | ok |
| 17-generics 17.3 | A void action infers its result parameter as void. | C/analysis/check/generics.rs:358 | ok |
| 17-generics 17.3 | Void cannot be explicitly written as a type argument. | C/syntax/parser/types.rs:46 | ok |
| 17-generics 17.3 | Value uses of an inferred void parameter are refused. | C/analysis/registry.rs:707,722 | ok |
| 17-generics 17.3 | Result-only uses are distinguished from value uses. | C/analysis/registry.rs:722 | ok |
| 17-generics 17.3 | Result-only validity propagates through other objects. | C/analysis/registry.rs:797,808 | ok |
| 17-generics 17.3 | Explicit object specialization in a call is not a value. | C/analysis/check/expr.rs:132 | ok |
| 17-generics 17.4 | A bound must resolve to a role. | C/analysis/registry.rs:1946 | ok |
| 17-generics 17.4 | Bounds are checked after inference. | C/analysis/check/generics.rs:202 | ok |
| 17-generics 17.4 | Bounds do not provide missing inference evidence. | C/analysis/check/generics.rs:192,202 | ok |
| 17-generics 17.4 | Role arguments satisfy a bound only by being that role. | C/analysis/registry.rs:3597 | ok |
| 17-generics 17.4 | A different role is rejected even if an implementer does both. | C/analysis/registry.rs:3617 | ok |
| 17-generics 17.4 | Bounds on role parameters are refused. | C/syntax/parser/decl.rs:781 | ok |
| 17-generics 17.4 | There is one optional bound per parameter. | C/syntax/parser/types.rs:195 | ok |
| 17-generics 17.4 | Default type arguments have no grammar. | C/syntax/parser/types.rs:195 | ok |
| 17-generics 17.5 | Key constraints are checked on each specialization. | C/analysis/registry.rs:682 | ok |
| 17-generics 17.5 | A key constraint propagates through a generic object. | C/analysis/registry.rs:667 | ok |
| 17-generics 17.5 | Arrays cannot be map keys. | C/analysis/registry.rs:619 | ok |
| 17-generics 17.6 | Concrete object specializations are invariant. | C/analysis/registry.rs:3554 | ok |
| 17-generics 17.6 | Generic role arguments are substituted in actions. | C/analysis/registry.rs:3626 | ok |
| 17-generics 17.6 | Equality obligations are recorded for inferred specializations. | C/analysis/check/generics.rs:212 | ok |
| 17-generics 17.6 | Equality obligations are recorded for written specializations. | C/analysis/registry.rs:1887 | ok |
| 17-generics 17.6 | Actions and futures compare by identity. | C/analysis/check/comparable.rs:80 | ok |
| 17-generics 17.8 | Top's empty start requires target evidence. | C/analysis/check/generics.rs:415; docs/OkkamaBible/examples/17-top.ok:7,12 (inspection only) | ok |
| 17-generics 17.8 | offered constructs a new Top with the same specialization. | docs/OkkamaBible/examples/17-top.ok:12,15 (inspection only) | ok |
| 17-generics 17.9 | Std has 189 generic objects including hidden declarations. | Full std declaration scan: regex (?:hidden )?object NAME<; 189 matches | ok |
| 17-generics 17.9 | Std has 18 generic roles. | Full std declaration scan: regex (?:hidden )?role NAME<; 18 matches | ok |
| 17-generics 17.9 | Taken and Sliced implement Iterating, not Sequencing. | std/collections/views.ok:262,696 | text fixed |
| 17-generics 17.9 | Zipped implements Iterating<Pair<A,B>>. | std/collections/combining.ok:58 | text fixed |
| 17-generics 17.9 | Cursors implement Cursor, rather than both collection roles. | std/collections/ordering.ok:59; std/collections/iteration.ok:24 | text fixed |
| 17-generics 17.9 | Sorted requires Comparing on T. | std/collections/ordering.ok:49 | ok |
| 17-generics 17.9 | SortedBy requires Comparing only on K, not T. | std/collections/ordering.ok:99 | text fixed |
| 17-generics 17.11 | Generic enum bounds are also refused. | C/syntax/parser/decl.rs:874 | ok |
| 17-generics 17.11 | Specialization chain depth is limited to 256. | C/lowering/ctx.rs:189,823 | ok |
| 17-generics 17.12 | Empty literals need boundary or neighbouring type evidence. | C/analysis/check/generics.rs:415; C/analysis/registry.rs:3565 | text fixed |
| 17-generics 17.6 | A generic fake conforms symbolically to its role. | C/analysis/registry.rs:3105,3145 | ok |
| 17-generics 17.6 | A fake takes no constructor arguments. | C/analysis/registry.rs:2890 | ok |
| 17-generics 17.6 | Exact action parameters are required for role conformance. | C/analysis/registry.rs:3145 | ok |
| 17-generics 17.6 | No target means no evidence for a generic fake. | C/analysis/check/generics.rs:193 | ok |
| 17-generics EN/RU | Sections 17.1 through 17.12 agree in rules, diagnostics, names and examples after paired edits. | Full EN/RU section reading; placeholders and inline signatures compared; corrected 17.3,17.9,17.12 together | ok |
| 04-types intro | Value types are determined statically. | C/analysis/check/expr.rs:115 | ok |
| 04-types 4.2 | int is an exact integer type with values beyond signed 64-bit. | C/analysis/ty.rs:16; R/integer.rs:5 | ok |
| 04-types 4.2 | byte, rat, float, bool, string and char are distinct types. | C/analysis/ty.rs:16 | ok |
| 04-types 4.2 | Arrays are written @T. | C/syntax/parser/types.rs:47 | ok |
| 04-types 4.2 | Maps are written %K:V. | C/syntax/parser/types.rs:55 | ok |
| 04-types 4.2 | Nominal names may have type arguments. | C/syntax/parser/types.rs:119 | ok |
| 04-types 4.2 | Action types omit parameter names. | C/syntax/parser/types.rs:80 | ok |
| 04-types 4.2 | void marks a result and cannot be stored as a type. | C/syntax/parser/types.rs:14,40 | ok |
| 04-types 4.2 | No pointer or nullable type syntax exists. | C/syntax/parser/types.rs:38 | ok |
| 04-types 4.3 | Binding annotations use is T. | C/analysis/check/stmt.rs:224 | ok |
| 04-types 4.3 | Integer division has rat result. | C/analysis/check/expr.rs:587 | ok |
| 04-types 4.3 | A declared array of roles permits calls from that role. | C/analysis/registry.rs:3554; C/analysis/check/collections.rs:47 | ok |
| 04-types 4.4 | Object-to-role compatibility requires declared does. | C/analysis/registry.rs:3584 | ok |
| 04-types 4.4 | Matching actions alone do not make an object implement a role. | C/analysis/registry.rs:3584 | ok |
| 04-types 4.4 | Different object declarations have no subtype relation. | C/analysis/registry.rs:3554 | ok |
| 04-types 4.5 | Inferred local bindings keep their initializer's type. | C/analysis/check/stmt.rs:224 | ok |
| 04-types 4.5 | Mixed int/string literals need a declared common boundary. | C/analysis/check/expr.rs:1484 | ok |
| 04-types 4.5 | Generic type arguments are inferred from call evidence. | C/analysis/check/generics.rs:160 | ok |
| 04-types 4.5 | Untagged empty collections can receive neighbour or boundary evidence. | C/analysis/registry.rs:3565; C/analysis/check/expr.rs:1484 | ok |
| 04-types 4.6 | any excludes action values, futures, caps and opaque handles. | C/analysis/registry.rs:3585 | text fixed |
| 04-types 4.6 | Cells cannot be hidden in any or a role. | C/analysis/check/mod.rs:916 | text fixed |
| 04-types 4.6 | any is an opaque type with no source narrowing conversion. | C/analysis/check/builtin.rs:930; C/analysis/check/comparable.rs:74 | ok |
| 04-types 4.7 | Ordinary object equality inspects fields, not reference identity. | S/ops.rs:1051; C/analysis/check/comparable.rs:64 | ok |
| 04-types 4.7 | Array equality compares length and ordered elements. | S/ops.rs:1051 | ok |
| 04-types 4.7 | Map equality compares matching keys and values. | S/ops.rs:1051 | ok |
| 04-types 4.7 | Different concrete types cannot be compared for equality. | C/analysis/check/expr.rs:652 | ok |
| 04-types 4.7 | Explicit enum constructors direct payload equality. | C/analysis/check/expr.rs:157,547 | ok |
| 04-types 4.7 | Numeric order operators and Comparing objects are accepted. | C/analysis/check/expr.rs:640,730 | ok |
| 04-types 4.7 | String order is by code point and has no order operators. | C/analysis/check/builtin.rs:269; C/analysis/check/expr.rs:730 | ok |
| 04-types 4.7 | bool, arrays and maps have no builtin order action. | C/analysis/check/builtin.rs:268 | ok |
| 04-types 4.8 | int.rat is exact. | C/analysis/check/builtin.rs:282; R/rat.rs:112 | ok |
| 04-types 4.8 | int.float converts to binary64. | C/analysis/check/builtin.rs:282; R/float.rs:78 | ok |
| 04-types 4.8 | int.byte refuses values outside 0 through 255. | C/analysis/check/builtin.rs:282; R/integer.rs:5 | ok |
| 04-types 4.8 | byte.int is exact. | C/analysis/check/builtin.rs:282 | ok |
| 04-types 4.8 | float.int truncates into signed 64-bit range. | R/float.rs:83 | ok |
| 04-types 4.8 | rat.int truncates toward zero. | R/rat.rs:252 | ok |
| 04-types 4.8 | rat.float rounds to binary64. | R/rat.rs:258 | ok |
| 04-types 4.8 | char conversion refuses surrogates and out-of-range values. | S/ops.rs:2376 | ok |
| 04-types 4.8 | char.code returns the scalar code point. | C/analysis/check/builtin.rs:260 | ok |
| 04-types 4.9 | Role conformance is checked before execution. | C/analysis/registry.rs:3145,3164 | ok |
| 04-types 4.9 | Explicit role narrowing is dynamically checked too. | C/analysis/registry.rs:3648; docs/map/decisions.md:9 | text fixed |
| 04-types 4.9 | Runtime checks include bounds, divisors and finite floats. | R/float.rs:9,29; S/ops.rs:974 | ok |
| 04-types 4.10 | Distinct unit objects cannot be substituted for each other. | C/analysis/registry.rs:3554; docs/OkkamaBible/examples/04-units.ok:6,15,19,20 (inspection only) | ok |
| 04-types 4.10 | Unit conversion uses the exact rational product. | docs/OkkamaBible/examples/04-units.ok:6,15,19,20 (inspection only) | ok |
| 04-types 4.10 | Objects get operators through declared operator roles. | C/analysis/check/expr.rs:730 | ok |
| 04-types 4.12 | No union, intersection or dependent-type grammar exists. | C/syntax/parser/types.rs:38 | ok |
| 04-types 4.12 | There is no associated-type declaration syntax. | C/syntax/parser/decl.rs:38,506 | ok |
| 04-types EN/RU | Every section 4.1 through 4.12 read against EN; rules, table rows, diagnostics and examples agree. | Full section comparison; 4.6,4.7,4.9 edited together | ok |
| 18-closures 18.1 | Anonymous parameters require explicit types. | C/syntax/parser/expr.rs:966 | ok |
| 18-closures 18.1 | Anonymous results require is T or is void. | C/syntax/parser/expr.rs:996 | ok |
| 18-closures 18.1 | Action types contain types without names. | C/syntax/parser/types.rs:80 | ok |
| 18-closures 18.1 | Action calls accept positional arguments only. | C/analysis/check/call.rs:965 | ok |
| 18-closures 18.1 | Action calls require exactly the declared arity. | C/analysis/check/call.rs:981 | ok |
| 18-closures 18.1 | Closures have a distinct control-flow boundary. | C/analysis/check/call.rs:2191; C/analysis/check/mod.rs:576 | ok |
| 18-closures 18.2 | A closure captures only used outer names. | C/analysis/check/mod.rs:786,838 | ok |
| 18-closures 18.2 | A closure keeps captured values rather than outer variables. | C/analysis/check/call.rs:2221; C/analysis/check/stmt.rs:351 | ok |
| 18-closures 18.2 | Reading an object's field uses captured self. | C/analysis/check/call.rs:2179; C/analysis/check/expr.rs:326 | ok |
| 18-closures 18.2 | Captured Atomic/resources can observe changing state. | std/async/atomic.ok:22,27; S/ops.rs:1174 | text fixed |
| 18-closures 18.2 | Rebinding a captured name is refused. | C/analysis/check/stmt.rs:355 | ok |
| 18-closures 18.2 | A shadowing local or own parameter remains independently rebindable. | C/analysis/check/stmt.rs:351 | ok |
| 18-closures 18.2 | Captured successors carry obligations used on all normal paths. | C/analysis/flow.rs:305 | ok |
| 18-closures 18.2 | A bound action carries receiver obligations. | C/analysis/flow.rs:1221 | ok |
| 18-closures 18.3 | Action type parameters and results have no variance. | C/analysis/registry.rs:3554 | ok |
| 18-closures 18.3 | An action value cannot become any. | C/analysis/registry.rs:3585 | ok |
| 18-closures 18.3 | An action does not automatically implement a role. | C/analysis/registry.rs:3584 | ok |
| 18-closures 18.3 | Action equality compares identity. | S/ops.rs:1204; C/analysis/check/comparable.rs:80 | ok |
| 18-closures 18.3 | Object action fields also compare identity. | S/ops.rs:1198,1204 | ok |
| 18-closures 18.3 | Future equality compares identity. | S/ops.rs:1204 | ok |
| 18-closures 18.3 | Action values are not map keys. | C/analysis/registry.rs:619 | ok |
| 18-closures 18.4 | Action signatures can be nested in collection or nominal type arguments. | C/syntax/parser/types.rs:47,55,80,123 | ok |
| 18-closures 18.4 | An action value can take and return action values. | C/syntax/parser/types.rs:80 | ok |
| 18-closures 18.5 | A bound action holds its receiver and signature. | C/analysis/check/call.rs:2139 | ok |
| 18-closures 18.5 | Calling an untyped bound-action local is refused. | C/analysis/check/stmt.rs:285; C/analysis/check/call.rs:937 | ok |
| 18-closures 18.5 | An exact expected type selects a bound overload. | C/analysis/check/call.rs:2108 | ok |
| 18-closures 18.5 | Bound async actions have an async action type. | C/analysis/check/call.rs:2097 | ok |
| 18-closures 18.6 | SortedBy keeps equal-key order and evaluates a key once per item. | std/collections/ordering.ok:98,148 | ok |
| 18-closures 18.6 | Cell-retaining closures may be locally called repeatedly. | C/analysis/check/frame.rs:41,194 | ok |
| 18-closures 18.6 | Capturing another Cell-retaining action propagates restriction. | C/analysis/check/frame.rs:129 | ok |
| 18-closures 18.6 | Bound Cell actions have the restriction too. | C/analysis/check/frame.rs:155 | ok |
| 18-closures 18.6 | Frame-bound actions cannot be returned. | C/analysis/check/frame.rs:34,88 | ok |
| 18-closures 18.6 | Frame-bound actions cannot be passed to callbacks. | C/analysis/check/frame.rs:194 | ok |
| 18-closures 18.6 | Frame-bound actions cannot be stored in fields. | C/analysis/check/frame.rs:92 | ok |
| 18-closures 18.6 | Frame-bound actions cannot be cached by once let. | C/analysis/check/frame.rs:63 | ok |
| 18-closures 18.6 | Frame-bound actions cannot be awaited. | C/analysis/check/frame.rs:265 | ok |
| 18-closures 18.6 | Cells cannot bind ordinary generic parameters. | C/analysis/check/generics.rs:232 | ok |
| 18-closures 18.7 | Closures can originate in main and initializers too. | C/analysis/check/call.rs:2154,2179 | text fixed |
| 18-closures 18.7 | Anonymous actions cannot be async. | C/syntax/parser/expr.rs:761 | ok |
| 18-closures 18.7 | await in an anonymous action is refused. | C/analysis/check/call.rs:2220; C/analysis/check/expr.rs:1779 | ok |
| 18-closures 18.7 | A captured immutable string stays unchanged across await. | C/analysis/check/call.rs:2221; R/strings.rs:1 | ok |
| 18-closures 18.7 | Capturing Atomic requires reasoning about other tasks' changes. | std/async/atomic.ok:5,22,27 | text fixed |
| 18-closures 18.11 | A let name is introduced after its initializer. | C/analysis/check/stmt.rs:238,284 | ok |
| 18-closures 18.11 | Anonymous parameters cannot be variadic. | C/syntax/parser/expr.rs:969 | ok |
| 18-closures 18.11 | Anonymous parameters cannot have defaults. | C/syntax/parser/expr.rs:977 | ok |
| 18-closures 18.11 | No implicit currying or partial application exists. | C/analysis/check/call.rs:981 | ok |
| 18-closures 18.12 | Outer rebinding cannot replace a closure's captured value. | C/analysis/check/stmt.rs:351 | text fixed |
| 18-closures EN/RU | All sections 18.1 through 18.12 read side by side; rules, signatures and diagnostics agree after paired edits. | Full section reading; 18.2,18.7,18.12 edited together | ok |
| 18-closures 18.5 | Untyped aliases must preserve the bound-action boundary obligation. | Probes bound-direct: check exit 1 with required-boundary diagnostic; bound-alias: check exit 0; B-F1 above | finding |
| 04-types 4.6 | Boxing an action value into any is refused. | Probe any-action: check exit 1, Cannot initialize variable "x" of type any with () is int | text fixed |
| 04-types 4.6 | Boxing a Future into any is refused. | Probe any-future: check exit 1, Cannot initialize variable "x" of type any with Future<int> | text fixed |
| 17-generics 17.9 | SortedBy accepts an unordered element object when its key compares. | Probe sortedby-unordered: own release check exit 0, no output | text fixed |
| 19-modules 19.1 | A source starts with a module declaration. | C/syntax/parser/mod.rs:282,306 | ok |
| 19-modules 19.1 | Module paths are lower-case components separated by slash. | C/syntax/parser/mod.rs:310,656 | ok |
| 19-modules 19.1 | Version syntax is optional vMAJOR.MINOR.PATCH. | C/syntax/parser/mod.rs:314,335 | ok |
| 19-modules 19.1 | Imports must precede other declarations. | C/syntax/parser/mod.rs:285; C/syntax/parser/decl.rs:114 | ok |
| 19-modules 19.1 | An imported main is not an entry. | C/analysis/registry.rs:897; C/lowering/modules.rs:340 | ok |
| 19-modules 19.1 | Package module sources cannot declare versions. | C/lowering/modules.rs:198 | ok |
| 19-modules 19.1 | Root files must agree on module name and full version. | C/analysis/registry.rs:904,921 | ok |
| 19-modules 19.2 | Plain import binds the last path component as namespace. | C/analysis/registry.rs:1497 | ok |
| 19-modules 19.2 | as replaces the namespace name. | C/analysis/registry.rs:1497 | ok |
| 19-modules 19.2 | take without as introduces bare names and no namespace. | C/analysis/registry.rs:1490 | ok |
| 19-modules 19.2 | as with take creates a restricted namespace. | C/analysis/registry.rs:1500 | ok |
| 19-modules 19.2 | Wildcard take has no grammar. | C/syntax/parser/mod.rs:375 | ok |
| 19-modules 19.2 | Imported type collisions identify both source modules. | C/analysis/registry.rs:1526,1537 | ok |
| 19-modules 19.2 | A namespace collision between different modules is refused. | C/analysis/registry.rs:1501 | ok |
| 19-modules 19.2 | Repeated imports share one loaded module. | C/lowering/modules.rs:274,302; CLI/main.rs:1238 | ok |
| 19-modules 19.2 | std paths resolve through the standard library loader. | CLI/main.rs:1201,1233; C/lowering/std_paths.rs:1 | ok |
| 19-modules 19.3 | An omitted .ok extension is added. | CLI/main.rs:1276 | ok |
| 19-modules 19.3 | Search first uses the importing file's directory. | CLI/main.rs:1314 | ok |
| 19-modules 19.3 | Package root precedes import directories. | CLI/main.rs:1315 | ok |
| 19-modules 19.3 | OKKAMA_IMPORT_DIRS precedes std. | CLI/main.rs:1316 | ok |
| 19-modules 19.3 | Std imports stay within std. | CLI/main.rs:1307 | ok |
| 19-modules 19.3 | Package dependency paths resolve from project root only. | CLI/main.rs:1310 | ok |
| 19-modules 19.3 | Import nesting limit is 1024. | C/lowering/modules.rs:131,308 | ok |
| 19-modules 19.3 | Imported module count limit is 16384. | C/lowering/modules.rs:133,316 | ok |
| 19-modules 19.3 | Module source budget is 256 MiB. | C/lowering/modules.rs:135,316 | ok |
| 19-modules 19.3 | Import cycles are rejected with their chain. | C/lowering/modules.rs:190,274 | ok |
| 19-modules 19.3 | compare declares Order and Comparing with no imports. | std/compare.ok:1 | ok |
| 19-modules 19.3 | 84 std modules import compare. | Full std scan of import "compare": 84 distinct source files | ok |
| 19-modules 19.3 | collections/iteration declares Cursor and Iterating with no imports. | std/collections/iteration.ok:24,35 | ok |
| 19-modules 19.3 | 42 std modules import collections/iteration. | Full std scan of import "collections/iteration": 42 distinct source files | ok |
| 19-modules 19.4 | Only declarations owned by the imported module can be taken. | C/analysis/registry.rs:1476 | ok |
| 19-modules 19.4 | Imported names are not re-exported. | C/analysis/registry.rs:1476 | ok |
| 19-modules 19.5 | hidden declarations cannot be taken. | C/analysis/registry.rs:1466 | ok |
| 19-modules 19.5 | hidden declarations cannot be named through a namespace. | C/analysis/registry.rs:1589,1603 | ok |
| 19-modules 19.5 | Public objects cannot implement hidden roles. | C/analysis/registry.rs:2200 | ok |
| 19-modules 19.5 | Public object bounds cannot expose hidden types. | C/analysis/registry.rs:2220 | ok |
| 19-modules 19.5 | Public method signatures cannot expose hidden types. | C/analysis/registry.rs:2231 | ok |
| 19-modules 19.5 | Public constructors cannot expose hidden types. | C/analysis/registry.rs:2260 | ok |
| 19-modules 19.5 | Public constants cannot expose hidden types even by inference. | C/analysis/check/consts.rs:82 | ok |
| 19-modules 19.5 | Payments example exposes two declarations and four role actions. | docs/OkkamaBible/examples/billing/payments.ok:3,10 | text fixed |
| 19-modules 19.6 | Const initializers are computed by the compiler. | C/analysis/check/consts.rs:49 | ok |
| 19-modules 19.6 | Const dependencies may refer forward and are evaluated on demand. | C/analysis/check/consts.rs:27,52 | ok |
| 19-modules 19.6 | A const dependency cycle is refused. | C/analysis/check/consts.rs:58 | ok |
| 19-modules 19.6 | Constants allow scalar literals and payload-free enum cases. | C/analysis/check/consts.rs:159 | ok |
| 19-modules 19.6 | Constants allow rational construction. | C/analysis/check/consts.rs:169 | ok |
| 19-modules 19.6 | Constants allow ordinary scalar operators and casts. | C/analysis/check/consts.rs:173,194 | ok |
| 19-modules 19.6 | Constant failure is reported at compile time. | C/analysis/check/consts.rs:104 | ok |
| 19-modules 19.7 | blade new refuses existing paths. | okkama-rs/crates/blade/src/lib.rs:147 | ok |
| 19-modules 19.7 | Package names use identifier segments and refuse hyphens. | okkama-rs/crates/blade/src/manifest.rs:34 | ok |
| 19-modules 19.7 | blade new writes the shown main and manifest. | okkama-rs/crates/blade/src/lib.rs:164,179 | ok |
| 19-modules 19.7 | Installed dependencies live in pkg. | okkama-rs/crates/blade/src/manifest.rs:26 | ok |
| 19-modules 19.7 | App selection is exact and requires a choice for multiple apps. | okkama-rs/crates/blade/src/project.rs:136 | ok |
| 19-modules 19.7 | App names are project-relative paths. | okkama-rs/crates/blade/src/project.rs:159 | ok |
| 19-modules 19.7 | Source fingerprints use content rather than timestamps. | okkama-rs/crates/blade/src/project.rs:379 | ok |
| 19-modules 19.7 | The stamp is OUTPUT.blade-stamp. | okkama-rs/crates/blade/src/project.rs:234,258 | ok |
| 19-modules 19.7 | A change in source file names invalidates the project tree. | okkama-rs/crates/blade/src/project.rs:396 | ok |
| 19-modules 19.7 | A mapped source edit invalidates apps that read it. | okkama-rs/crates/blade/src/project.rs:413 | ok |
| 19-modules 19.7 | run --all is supported on Unix. | okkama-rs/crates/blade/src/supervise.rs:18,27 | text fixed |
| 19-modules 19.7 | All apps build before any start in run --all. | okkama-rs/crates/blade/src/lib.rs:351; okkama-rs/crates/blade/src/project.rs:578 | ok |
| 19-modules 19.7 | App output lines have [APP] prefixes. | okkama-rs/crates/blade/src/supervise.rs:4,87 | ok |
| 19-modules 19.7 | A successful app ends alone. | okkama-rs/crates/blade/src/supervise.rs:6 | ok |
| 19-modules 19.7 | A failed app stops the others and supplies status. | okkama-rs/crates/blade/src/supervise.rs:6,100 | ok |
| 19-modules 19.7 | Ctrl-C stops and reaps all apps. | okkama-rs/crates/blade/src/supervise.rs:10,100 | ok |
| 19-modules 19.7 | Every app sees every dependency declared in the project. | okkama-rs/crates/blade/src/manifest.rs:79; CLI/main.rs:1217; owner ruling docs/map/decisions.md:11 | ok |
| 19-modules 19.7 | A package must contain src. | okkama-rs/crates/blade/src/install.rs:1058 | ok |
| 19-modules 19.7 | Only src/**/*.ok is parsed as package modules. | okkama-rs/crates/blade/src/install.rs:1073 | ok |
| 19-modules 19.7 | Package module names must be name or name/.... | okkama-rs/crates/blade/src/install.rs:1094 | ok |
| 19-modules 19.7 | Native extension packages are an exception to native refusal. | okkama-rs/crates/blade/src/install.rs:1099 | text fixed |
| 19-modules 19.7 | Native extensions require root consent. | okkama-rs/crates/blade/src/native.rs:42 | text fixed |
| 19-modules 19.7 | Installation does not run Cargo. | okkama-rs/crates/blade/src/native.rs:1 | ok |
| 19-modules 19.7 | Package symbolic links are refused. | okkama-rs/crates/blade/src/install.rs:1002 | ok |
| 19-modules 19.7 | A missing manifest is generated reproducibly. | okkama-rs/crates/blade/src/install.rs:1047 | ok |
| 19-modules 19.7 | add accepts an optional minimum. | okkama-rs/crates/blade/src/install.rs:365 | ok |
| 19-modules 19.7 | Major zero is treated as one major, admitting later minors. | okkama-rs/crates/blade/src/version.rs:78,108; install.rs:515 | text fixed |
| 19-modules 19.7 | Resolution selects the lowest available tag satisfying the minimum. | okkama-rs/crates/blade/src/install.rs:515 | text fixed |
| 19-modules 19.7 | Locked retained versions count as additional minima on a partial update. | okkama-rs/crates/blade/src/install.rs:532,657 | text fixed |
| 19-modules 19.7 | Only selected-version reachable dependencies are installed. | okkama-rs/crates/blade/src/install.rs:540 | ok |
| 19-modules 19.7 | Two selected majors or sources conflict. | okkama-rs/crates/blade/src/install.rs:543 | ok |
| 19-modules 19.7 | A native build may fetch Cargo dependencies separately. | okkama-rs/crates/blade/src/native.rs:68 | text fixed |
| 19-modules 19.11 | A module outside a package may omit its version. | C/syntax/parser/mod.rs:314 | text fixed |
| 19-modules EN/RU | Sections 19.1 through 19.12 read in full; same rules, diagnostics, examples and numbers after paired edits. | Section-by-section comparison; both versions fixed for package/native/version rules | ok |
| 20-async intro | Async calls produce futures rather than executing the body. | C/analysis/check/call.rs:704; S/tasks.rs:321 | ok |
| 20-async intro | spawn can execute another task before any await. | S/tasks.rs:1338 | text fixed |
| 20-async intro | Scope exit can suspend for async destroy without a written await at that exit. | S/tasks.rs:1702,1758 | text fixed |
| 20-async 20.1 | Future has done, cancel and cancelled builtin actions. | C/analysis/check/builtin.rs:352 | ok |
| 20-async 20.1 | done means settled, including completed cancellation cleanup. | S/tasks.rs:1867 | ok |
| 20-async 20.1 | await of a value future has its result type. | C/analysis/check/expr.rs:1786 | ok |
| 20-async 20.1 | await is refused in synchronous actions. | C/analysis/check/expr.rs:1780 | ok |
| 20-async 20.1 | A nonfuture await operand is refused. | C/analysis/check/expr.rs:1799 | ok |
| 20-async 20.1 | Await of a void future cannot produce a value. | C/analysis/check/expr.rs:1787 | ok |
| 20-async 20.1 | Dropping a lazy call as an expression statement is refused. | C/analysis/flow.rs:481 | ok |
| 20-async 20.1 | A future binding may remain unused; dropped spawn is exempt. | C/analysis/flow.rs:481 | ok |
| 20-async 20.1 | A cold future retains receiver and arguments; returning it is not cost-free. | S/tasks.rs:321; S/failures.rs:610 | text fixed |
| 20-async 20.3 | Waking queues a task rather than running it. | S/tasks.rs:305,313 | ok |
| 20-async 20.3 | Ready tasks use FIFO order. | S/tasks.rs:313,1158 | ok |
| 20-async 20.3 | Spawn starts a cold future's body immediately. | S/tasks.rs:1338 | ok |
| 20-async 20.3 | An already-settled future does not rerun its body. | S/tasks.rs:390,403 | ok |
| 20-async 20.3 | No-intervention reasoning must exclude spawn and suspending cleanup. | S/tasks.rs:1338,1758 | text fixed |
| 20-async 20.3 | Kotlin concurrency depends on the dispatcher. | Existing comparison table 20.14 already states this; obvious feature correction | text fixed |
| 20-async 20.4 | Synchronous spawn also yields a Future of its result. | C/analysis/check/expr.rs:1842 | text fixed |
| 20-async 20.4 | Async spawn reuses the ordinary future, without double wrapping. | C/analysis/check/expr.rs:1842 | ok |
| 20-async 20.4 | Direct spawn requires a receiver constructed in the call expression. | C/analysis/check/expr.rs:1816 | ok |
| 20-async 20.4 | A typed bound-action call can be spawned. | C/analysis/check/expr.rs:1825 | ok |
| 20-async 20.4 | A local receiver's direct method spawn is refused. | C/analysis/check/expr.rs:1834 | ok |
| 20-async 20.4 | Sync worker transfer accepts int, float, string, char, byte and bool. | C/analysis/check/expr.rs:2077 | ok |
| 20-async 20.4 | Transfer recursively permits arrays and maps of transferable types. | C/analysis/check/expr.rs:2090 | ok |
| 20-async 20.4 | Rat, objects, futures, closures and handles cannot cross worker boundaries. | C/analysis/check/expr.rs:2093 | ok |
| 20-async 20.4 | Shutdown cancels and drains unfinished spawned tasks. | S/tasks.rs:1493 | ok |
| 20-async 20.4 | An undelivered spawned failure fails the run. | S/tasks.rs:1518 | ok |
| 20-async 20.5 | Cancelling a cold future never executes its body. | S/tasks.rs:1534 | ok |
| 20-async 20.5 | Running cancellation is requested cooperatively. | S/tasks.rs:1544 | ok |
| 20-async 20.5 | Structured cancellation follows an unshared awaited child. | S/tasks.rs:765,785 | ok |
| 20-async 20.5 | Other waiters keep a shared awaited future running. | S/tasks.rs:765 | ok |
| 20-async 20.5 | A committed taking operation publishes before cancellation is recorded. | S/tasks.rs:1550 | ok |
| 20-async 20.5 | Shielded cleanup does not receive ordinary cancellation. | S/tasks.rs:778,1578 | ok |
| 20-async 20.6 | Sending cannot receive but can close. | std/async/channel.ok:97,108 | text fixed |
| 20-async 20.6 | Receiving cannot send but can close. | std/async/channel.ok:115,140 | text fixed |
| 20-async 20.6 | A full bounded channel parks senders. | S/drivers.rs:431,438 | ok |
| 20-async 20.6 | Capacity zero makes send wait for a receiver. | S/drivers.rs:421,431 | ok |
| 20-async 20.6 | Buffered messages are received FIFO. | S/drivers.rs:444 | ok |
| 20-async 20.6 | Parked senders and receivers are selected FIFO. | S/primitives.rs:407; S/drivers.rs:422,446 | ok |
| 20-async 20.6 | Closed channels refuse sends. | S/drivers.rs:418 | ok |
| 20-async 20.6 | Close is idempotent. | S/primitives.rs:378,381 | ok |
| 20-async 20.6 | Buffered values remain readable after close. | S/drivers.rs:444,465 | ok |
| 20-async 20.6 | A drained closed channel refuses item with ChannelClosed. | S/drivers.rs:465; std/async/channel.ok:146 | ok |
| 20-async 20.6 | A blocked cancellation removes its waiter. | S/drivers.rs:394 | ok |
| 20-async 20.6 | Committed handoff is delivered rather than undone. | S/drivers.rs:390; S/tasks.rs:1550 | ok |
| 20-async 20.6 | SelectedReceiving commits exactly one receive. | S/drivers.rs:569,582 | ok |
| 20-async 20.6 | Selection rotates the next ready-source tie. | S/drivers.rs:488,492,561 | ok |
| 20-async 20.6 | Selection continues draining closed buffered sources. | S/drivers.rs:569,588 | ok |
| 20-async 20.6 | Selection ends only when every source is closed and empty. | S/drivers.rs:591 | ok |
| 20-async 20.6 | SelectedItem exposes zero-based source and value. | std/async/channel.ok:193,198 | ok |
| 20-async 20.6 | Empty selection uses EmptyChannelSelection. | std/async/channel.ok:204 | ok |
| 20-async 20.6 | Duplicate sources use DuplicateChannelReceiver. | std/async/channel.ok:207 | ok |
| 20-async 20.6 | Concurrent item requests use ConcurrentChannelSelection. | S/drivers.rs:552; std/async/channel.ok:210 | ok |
| 20-async 20.6 | Cancelling a selector unregisters all alternatives. | S/drivers.rs:479,539 | ok |
| 20-async 20.7 | AllFutures returns results in input order. | S/drivers.rs:1448 | ok |
| 20-async 20.7 | A collecting failure cancels and settles remaining inputs. | S/drivers.rs:1195,1210,1416 | ok |
| 20-async 20.7 | Raced chooses the first settled outcome, failure included. | S/drivers.rs:983,1210 | ok |
| 20-async 20.7 | FirstSuccessful passes failures while success remains possible. | S/drivers.rs:1210 | ok |
| 20-async 20.7 | Already-settled collection inputs are processed in input order. | S/drivers.rs:1031 | ok |
| 20-async 20.7 | Collector calls create new races over the same origin futures. | S/drivers.rs:983; std/async/collect.ok:82,95,108 | ok |
| 20-async 20.7 | A timeout may preserve an origin's eventual value or own failure. | S/drivers.rs:1338 | ok |
| 20-async 20.7 | A prior independent cancellation is not turned into timeout. | S/drivers.rs:1344,1361 | ok |
| 20-async 20.7 | External cancellation of the timeout remains cancellation. | S/drivers.rs:1421 | ok |
| 20-async 20.7 | The two-frame cancellation rule is intentional, not a defect workaround. | docs/map/decisions.md:1423; S/tasks.rs:467,765 | ok |
| 20-async 20.7 | Before takes a MonotonicInstant deadline. | std/async/timeout.ok:92,96 | ok |
| 20-async 20.7 | Within accepts only nonnegative duration limits. | std/async/timeout.ok:75 | ok |
| 20-async 20.7 | Completion streams return settled futures. | S/drivers.rs:1481; std/async/collect.ok:122 | ok |
| 20-async 20.7 | Cancelled completion requests drain unfinished inputs. | S/drivers.rs:1481,1568 | ok |
| 20-async 20.7 | FutureGroup wait seals before waiting. | S/drivers.rs:699,758 | ok |
| 20-async 20.7 | Scope body result waits for all registered children. | S/drivers.rs:669,724,773 | ok |
| 20-async 20.7 | Scope body failure cancels the children. | S/drivers.rs:751 | ok |
| 20-async 20.7 | FutureGroup and FutureScope children must have a value result. | C/analysis/registry.rs:707,741; std/async/scope.ok:7 | ok |
| 20-async 20.7 | A scope body may return void. | C/analysis/check/generics.rs:358; std/async/scope.ok:103,104,110 | ok |
| 20-async 20.8 | Event.wait returns immediately when set. | S/drivers.rs:270 | ok |
| 20-async 20.8 | Event waiters are queued until set. | S/primitives.rs:243,280 | ok |
| 20-async 20.8 | Lock and semaphore acquisition is FIFO. | S/drivers.rs:281; S/primitives.rs:322 | ok |
| 20-async 20.8 | A LockGuard is a resource destroyed by closing. | std/async/lock.ok:53,55; S/drivers.rs:307 | text fixed |
| 20-async 20.8 | A Permit is a resource destroyed by closing. | std/async/semaphore.ok:52,54; S/drivers.rs:307 | text fixed |
| 20-async 20.8 | Explicit close is idempotent and can release a grant earlier. | S/intrinsics.rs:407,413 | ok |
| 20-async 20.8 | Semaphore.permits reports free capacity, not configured total. | S/primitives.rs:342 | ok |
| 20-async 20.8 | Barrier wait returns arrival index. | S/drivers.rs:322,334 | ok |
| 20-async 20.8 | Last barrier arrival is parties minus one and does not suspend. | S/drivers.rs:324,337 | ok |
| 20-async 20.8 | Barrier release starts a new generation. | S/drivers.rs:325 | ok |
| 20-async 20.8 | Cancellation token check throws Cancelled after request. | S/intrinsics.rs:356; std/async/cancellation.ok:62; S/intrinsics.rs:381 | ok |
| 20-async 20.8 | Atomic reads and replaces the whole value synchronously. | S/intrinsics.rs:324,330,334 | ok |
| 20-async 20.8 | Atomic CAS compares its payload type. | S/intrinsics.rs:341 | ok |
| 20-async 20.9 | Async destruction is awaited at owning scope exit. | S/tasks.rs:1702,1758 | ok |
| 20-async 20.9 | Async destruction is shielded. | S/tasks.rs:1758 | ok |
| 20-async 20.9 | Program-end destruction also awaits async cleanup. | S/failures.rs:2802; S/tasks.rs:1212,1221 | ok |
| 20-async 20.9 | Program-end stalls have their own diagnostic. | S/tasks.rs:1171 | ok |
| 20-async 20.9 | A borrowed running child can keep its owner's values past scope exit. | S/failures.rs:2953,3103; S/lent.rs:66,89 | ok |
| 20-async 20.9 | A borrowed group moves with a child that outlives the block. | S/failures.rs:2953 | ok |
| 20-async 20.9 | A successful finished future given to a child need not retain arguments. | S/lent.rs:645,648,653; docs/map/decisions.md:1235 | ok |
| 20-async 20.9 | A finished result keeps values it borrows through destruction. | S/lent.rs:151; S/failures.rs:3166,3344 | ok |
| 20-async 20.9 | Futures taken with a child keep result borrows too. | S/failures.rs:3170 | ok |
| 20-async 20.9 | An unfinished returned future keeps fresh input resources. | S/lent.rs:355; S/tasks.rs:574 | ok |
| 20-async 20.10 | for await repeatedly calls async next and matches Maybe. | C/analysis/check/collections.rs:216,237,241 | ok |
| 20-async 20.10 | for await has no prefetch or automatic source close. | C/analysis/check/collections.rs:246,273 | ok |
| 20-async 20.10 | Receiving.next returns none after close and drain. | std/async/channel.ok:130 | ok |
| 20-async 20.10 | More than 100 std modules declare async actions. | Full std scan: 134 source files with async declarations | ok |
| 20-async 20.10 | About 50 http modules declare async actions. | Full std/http scan: 52 of 105 source files | ok |
| 20-async 20.11 | Async shape is checked in role conformance. | C/analysis/registry.rs:3156 | ok |
| 20-async 20.11 | Future types are invariant. | C/analysis/registry.rs:3554 | ok |
| 20-async 20.11 | Bound async calls produce futures. | C/analysis/check/call.rs:991 | ok |
| 20-async 20.11 | Async anonymous actions are refused. | C/syntax/parser/expr.rs:761 | ok |
| 20-async 20.11 | ManualClock advances on explicit advance calls. | std/testing/time.ok:85 | ok |
| 20-async 20.11 | ManualClock.pending reports pending waits. | std/testing/time.ok:73 | ok |
| 20-async 20.12 | Pipeline buffering includes values in active stages. | S/drivers.rs:431,438,444; docs/OkkamaBible/examples/20-pipeline.ok:36 | text fixed |
| 20-async 20.13 | Failures become observed on delivery, not merely waiting. | S/tasks.rs:130,1518 | ok |
| 20-async 20.13 | Shutdown reports the first undelivered failure in spawn order. | S/tasks.rs:1518 | ok |
| 20-async 20.13 | Cancellation-only shutdown outcomes are not undelivered failures. | S/tasks.rs:1526 | ok |
| 20-async 20.13 | No ready task and no external wake source yields a stuck-main failure. | S/tasks.rs:1158,1173 | ok |
| 20-async 20.13 | Pending external timers or I/O postpone the global stuck check. | S/tasks.rs:1163 | ok |
| 20-async 20.14 | Cancellation propagates only to own unshared futures. | S/tasks.rs:765,785 | text fixed |
| 20-async 20.15 | HTTP and TCP cleanup includes async-destroy guards. | std/http/server.ok:504,1505; std/net/tcp.ok:825 | text fixed |
| 20-async 20.16 | Wake order is deterministic; external readiness need not be. | S/tasks.rs:1149,1158 | text fixed |
| 20-async EN/RU | Every section 20.1 through 20.16 read; cancellation exceptions, API names, numbers, examples and errors agree after paired edits. | Full section comparison; fixes in intro,20.1,20.3,20.4,20.6,20.8,20.12,20.14-16 | ok |
| 18-closures 18.8 | Anonymous action debug names use lambda#N. | C/lowering/body/mod.rs:2789 | ok |
| 18-closures 18.8 | Returning a resource-retaining closure preserves its reachable resources. | S/failures.rs:3000,3070; C/analysis/check/call.rs:2221 | ok |
| 21-processes 21.1 | Native declarations have signatures and no bodies. | C/syntax/parser/decl.rs:169,190 | ok |
| 21-processes 21.1 | Native symbols include module, major, name and arity. | C/analysis/registry.rs:2414; S/ext.rs:111 | ok |
| 21-processes 21.1 | An unprovided native fails when invoked, not merely declared. | S/natives.rs:398,403 | ok |
| 21-processes 21.2 | Native declarations may use native async. | C/syntax/parser/decl.rs:174 | ok |
| 21-processes 21.2 | Native parameters cannot be variadic. | C/syntax/parser/decl.rs:576 | ok |
| 21-processes 21.2 | Native parameters cannot have defaults. | C/syntax/parser/decl.rs:583 | ok |
| 21-processes 21.2 | A native cannot accept an action value at any depth. | C/analysis/registry.rs:2467 | ok |
| 21-processes 21.2 | A native cannot return an action value. | C/analysis/registry.rs:2478 | ok |
| 21-processes 21.2 | runtime/network declares 13 async natives. | std/runtime/network.ok:28,31,61,75,85,91,94,135,138,147,172,185,194 | ok |
| 21-processes 21.2 | Async native operations begin when their futures are awaited or spawned. | C/analysis/check/call.rs:704; S/drivers.rs:135 | text fixed |
| 21-processes 21.3 | A native object has no source constructor, fields or actions. | C/syntax/parser/decl.rs:208 | ok |
| 21-processes 21.3 | Opaque handles cannot be compared. | C/analysis/check/comparable.rs:76 | ok |
| 21-processes 21.3 | Opaque handles cannot enter any. | C/analysis/registry.rs:3587 | ok |
| 21-processes 21.3 | Opaque handles cannot be map keys. | C/analysis/registry.rs:619 | ok |
| 21-processes 21.3 | A native can accept an imported handle type from another module. | std/runtime/tls_transport.ok:7,14,24 | text fixed |
| 21-processes 21.3 | Closing a FileHandle is idempotent. | S/host/native_file.rs:63,146 | ok |
| 21-processes 21.3 | Access to a closed file yields already_closed. | S/host/native_file.rs:72,79 | ok |
| 21-processes 21.3 | A raw file is also closed by its host destructor. | S/host/native_file.rs:177 | ok |
| 21-processes 21.3 | Not every std wrapper has destroy: Process and Port need explicit close before run end. | std/os/process.ok:79,204; std/os/port.ok:176; complete member scans show no destroy | text fixed |
| 21-processes 21.4 | Rooted opens prohibit symlink traversal. | S/host/native_root.rs:235 | ok |
| 21-processes 21.4 | Rooted paths reject parent-directory traversal. | S/host/native_root.rs:343 | ok |
| 21-processes 21.4.1 | Environment construction copies the run's host environment. | std/os/environment.ok:50; S/host/native_environment.rs:111; R/host.rs:117 | text fixed |
| 21-processes 21.4.1 | The run environment omits non-UTF-8 names or values. | R/host.rs:26,44 | ok |
| 21-processes 21.4.1 | Explicit Environment values avoid a host snapshot. | std/os/environment.ok:60 | ok |
| 21-processes 21.4.1 | Environment.text throws for an absent variable. | std/os/environment.ok:67 | ok |
| 21-processes 21.4.1 | Environment.int reads an integer or throws for absence. | std/os/environment.ok:79 | ok |
| 21-processes 21.4.1 | Environment.boolean reads a boolean or throws for absence. | std/os/environment.ok:92 | ok |
| 21-processes 21.4.1 | Environment.list uses the platform path separator. | std/os/environment.ok:108; S/host/native_environment.rs:164 | ok |
| 21-processes 21.4.1 | Environment distinguishes absence from an empty text value. | std/os/environment.ok:67,121 | ok |
| 21-processes 21.4.1 | Empty names, equals and NUL are refused. | S/host/native_environment.rs:24 | ok |
| 21-processes 21.4.1 | Environment values containing NUL are refused. | S/host/native_environment.rs:51 | ok |
| 21-processes 21.4.1 | Timing declares instant, monotonic_instant and async wait. | std/time/clock.ok:126 | ok |
| 21-processes 21.4.1 | Direct MonotonicInstant construction uses explicit domain. | std/time/clock.ok:80 | ok |
| 21-processes 21.4.1 | Incompatible clock domains throw IncompatibleClock on subtraction or order. | std/time/clock.ok:114,120 | ok |
| 21-processes 21.5 | Command retains explicit program, arguments, environment and directory. | std/os/command.ok:55 | ok |
| 21-processes 21.5 | Arguments are not interpreted by a shell. | std/os/command.ok:9; S/host/process_host.rs:190,202 | ok |
| 21-processes 21.5 | Merely obtaining synchronous stream views does not start Process. | std/os/process.ok:90,95,100 | text fixed |
| 21-processes 21.5 | streams starts Process. | std/os/process.ok:117 | text fixed |
| 21-processes 21.5 | id, running, exit and signal start Process if needed. | std/os/process.ok:123,134,145,176 | text fixed |
| 21-processes 21.5 | Process.close never starts an unstarted command. | std/os/process.ok:203,204 | text fixed |
| 21-processes 21.5 | Run captures each stream with a 1 MiB default limit. | std/os/run.ok:31 | ok |
| 21-processes 21.5 | Run.text and bytes require successful exit. | std/os/run.ok:53 | ok |
| 21-processes 21.5 | A nonzero child exit produces CommandFailed.exited. | std/os/run.ok:62 | ok |
| 21-processes 21.5 | A signal end produces CommandFailed.stopped. | std/os/run.ok:64 | text fixed |
| 21-processes 21.5 | Run.completion accepts any child exit status. | std/os/run.ok:48 | ok |
| 21-processes 21.5 | Async process streams do not block other tasks. | std/os/process.ok:117; S/host/process_host.rs:59,88 | ok |
| 21-processes 21.5.1 | Worker entry arguments are serialized by static type. | S/worker.rs:158,167; S/worker_wire.rs:37 | ok |
| 21-processes 21.5.1 | Worker results cannot be Okkama enums. | Probe worker-enum: release check exit 1, spawn cannot transfer value of type Outcome; C/analysis/check/expr.rs:2093 | text fixed |
| 21-processes 21.5.1 | Worker failures return as text, without a transferable error object. | S/worker.rs:258; S/worker_wire.rs:18 | ok |
| 21-processes 21.5.1 | Worker cancellation kills and reaps the process. | S/worker_process.rs:237,243; S/worker.rs:196 | ok |
| 21-processes 21.5.1 | Successful worker output is forwarded together before the result. | S/worker.rs:228,256 | ok |
| 21-processes 21.5.2 | Nonterminal stdout uses 64 KiB blocks. | R/stdout.rs:173,203 | ok |
| 21-processes 21.5.2 | Stdout.flush flushes pending bytes. | R/stdout.rs:242 | ok |
| 21-processes 21.5.2 | stderr flushes pending stdout first. | R/stdout.rs:159,163 | ok |
| 21-processes 21.5.2 | Terminal input flushes pending stdout first. | R/stdout.rs:263 | ok |
| 21-processes 21.5.2 | Stdin defaults to strict UTF-8. | std/io/stdin.ok:97 | ok |
| 21-processes 21.5.2 | Lenient input replaces malformed sequences with U+FFFD. | std/io/stdin.ok:97 | ok |
| 21-processes 21.5.2 | Stdin.chunks returns byte batches. | std/io/stdin.ok:91,101 | ok |
| 21-processes 21.5.3 | Port call accepts JSON and CBOR overloads. | std/os/port.ok:138,158 | ok |
| 21-processes 21.5.3 | Port defaults to one helper. | std/os/port.ok:119 | ok |
| 21-processes 21.5.3 | Port defaults to a 16 MiB frame limit. | std/os/port.ok:120 | ok |
| 21-processes 21.5.3 | Port takes a defaulted clock and passes it to helpers. | std/os/port.ok:121,129 | ok |
| 21-processes 21.5.3 | Port call timeout defaults to 30 seconds. | std/os/port.ok:142,162 | ok |
| 21-processes 21.5.3 | A negative timeout raises InvalidArgument rather than PortFailure. | std/os/port.ok:187 | text fixed |
| 21-processes 21.5.3 | The least-loaded helper is selected for a call. | std/os/port.ok:190 | ok |
| 21-processes 21.5.3 | Reply access through the wrong codec raises wrong_codec. | std/os/port.ok:235,242 | ok |
| 21-processes 21.5.3 | Port failures have the listed named cases. | std/os/port.ok:81 | ok |
| 21-processes 21.5.3 | Process isolation leaves Okkama-side budgets and host deadlines in force; they do not meter helper allocations. | S/budget.rs:35,43,53,55; CLI/main.rs:428 | ok |
| 21-processes 21.5.3 | Port protocol version is 1. | okkama-rs/crates/okkama-port/src/lib.rs:50 | ok |
| 21-processes 21.5.3 | Port helper serve dispatches calls to a handler. | okkama-rs/crates/okkama-port/src/lib.rs:244 | ok |
| 21-processes 21.5.4 | CLI extensions are explicit and --ext is repeatable. | CLI/main.rs:166 | ok |
| 21-processes 21.5.4 | --no-native disables extensions, not std natives. | CLI/main.rs:167; S/budget.rs:230 | ok |
| 21-processes 21.5.4 | A versionless extension module has major zero. | S/ext.rs:36,42 | ok |
| 21-processes 21.5.4 | ext declare prints declarations without invoking callbacks. | CLI/ext.rs:11,18; S/ext.rs:28 | ok |
| 21-processes 21.5.4 | ext declare preserves a nonzero module major. | S/ext.rs:42 | ok |
| 21-processes 21.5.4 | SDK i64 maps to int, str/String to string. | okkama-rs/crates/okkama-ext-macros/src/lib.rs:48,49 | ok |
| 21-processes 21.5.4 | SDK Result<T,Failure> keeps the success signature T. | okkama-rs/crates/okkama-ext-macros/src/lib.rs:61 | ok |
| 21-processes 21.5.4 | SDK shims catch Rust unwinding panics. | okkama-rs/crates/okkama-ext/src/__private.rs:9 | ok |
| 21-processes 21.5.4 | Extension NativeFailure domain and operation are host-assigned. | S/host/native_ext.rs:148,151 | ok |
| 21-processes 21.5.4 | Blade builds extension crates with --release --locked. | okkama-rs/crates/blade/src/native.rs:135 | ok |
| 21-processes 21.5.4 | Native dependencies require explicit root allow consent. | okkama-rs/crates/blade/src/native.rs:38 | ok |
| 21-processes 21.5.4 | Extension signature mismatches are refused during binding. | S/ext.rs:322,328 | ok |
| 21-processes 21.5.4 | Restricted native groups refuse external extensions. | S/budget.rs:230 | ok |
| 21-processes 21.5.4 | Playground profile refuses external extensions. | S/budget.rs:232 | ok |
| 21-processes 21.6 | Native groups are Fs, Net, Process, Env, Clock, Random and Terminal. | S/budget.rs:132 | ok |
| 21-processes 21.6 | Group membership covers the listed effects. | S/budget.rs:133,195 | ok |
| 21-processes 21.6 | Pure natives remain allowed under group restrictions. | S/budget.rs:261 | ok |
| 21-processes 21.6 | A refused native names its missing permission. | S/budget.rs:255 | ok |
| 21-processes 21.6 | Unclassified external natives are refused under group restrictions. | S/budget.rs:235 | ok |
| 21-processes 21.6 | Passing FileRoot does not restrict other allowed Fs natives. | CLI/main.rs:1206; S/budget.rs:255 | text fixed |
| 21-processes 21.8 | Worker processes require the Process group. | S/budget.rs:288 | ok |
| 21-processes EN/RU | Every section of chapter 21 read against EN, including helper/extension listings and all diagnostic names. | Full section comparison; paired edits to native laziness, handle types, environment, processes, worker transport, port failures and permissions | ok |
| 22-stdlib 22.2 | Json reads preserve an immutable typed JSON value. | std/json.ok:71,209,332 | ok |
| 22-stdlib 22.2 | Json.int reads only signed-64 integer values. | std/json.ok:241; release man json Json.int: signed-64 range | text fixed |
| 22-stdlib 22.2 | Json.integer returns builtin int, not a BigInt object. | std/json.ok:235 | text fixed |
| 22-stdlib 22.2 | Json.number returns Decimal. | std/json.ok:220 | text fixed |
| 22-stdlib 22.2 | Json read errors carry RFC 6901 pointers. | std/json.ok:1066,1070 | ok |
| 22-stdlib 22.2 | Json parse errors carry coordinates rather than a value pointer. | std/json.ok:1071,1078 | text fixed |
| 22-stdlib 22.2 | Invalid indentation is its own JsonError without a pointer. | std/json.ok:431,1084 | text fixed |
| 22-stdlib 22.2 | ParsedJson defaults to depth 128. | std/json.ok:550,551 | ok |
| 22-stdlib 22.2 | Parsing is deferred and cached on the first question. | S/host/native_json/mod.rs:267,622 | ok |
| 22-stdlib 22.2 | Duplicate parsed members are refused. | std/json.ok:582 | ok |
| 22-stdlib 22.3 | Constructor exceptions include runtime state, validation and canonical equality forms. | docs/std-principles.md:62; std/http/content_coding.ok:13 | text fixed |
| 22-stdlib 22.3 | StderrLogs establishes an explicit host-buffer policy during construction. | std/logging/stream.ok:126,130; docs/map/decisions.md:2646 | text fixed |
| 22-stdlib 22.3 | AcceptedContentCodings chooses the best offered coding. | std/http/negotiation.ok:275 | ok |
| 22-stdlib 22.4 | HttpClient defaults to public endpoints. | std/http/client.ok:112,139 | ok |
| 22-stdlib 22.4 | HttpClient defaults to zero followed redirects. | std/http/client.ok:118,145 | ok |
| 22-stdlib 22.4 | Status numbers range from 100 to 599. | std/http/status.ok:89,293 | ok |
| 22-stdlib 22.4 | Status.other of a named code is refused. | std/http/status.ok:293 | ok |
| 22-stdlib 22.4 | 418 has the other spelling in the pinned registry. | std/http/status.ok:7,492 | ok |
| 22-stdlib 22.5 | All std source files are formatted by the release formatter. | Own release fmt --check over all std/*.ok recursively: exit 0, no output | ok |
| 22-stdlib 22.5 | Every public object should have a checked example. | B-F2: std/db/acquisition.ok:18,78 have no code examples; requirement in docs/std-principles.md:163 | finding |
| 22-stdlib 22.5 | Cached parsing should occur on the first question, not necessarily construction. | S/host/native_json/mod.rs:267; std/collections/ordering.ok:86 | text fixed |
| 22-stdlib 22.6 | Process-wide logging state is an explicit exception to application-state discipline. | std/logging/stream.ok:117,125; docs/map/decisions.md:2646 | text fixed |
| 22-stdlib 22.6 | More than 30 signatures take a defaulted Timing clock. | Full std scan: 36 occurrences of clock is Timing = SystemClock() | ok |
| 22-stdlib 22.6 | JWT token expiry can use an injected clock. | std/crypto/jwt.ok:691 | ok |
| 22-stdlib 22.6 | Mail timestamps can use an injected clock. | std/mail/message.ok:76 | ok |
| 22-stdlib 22.6 | HTTP client deadlines can use an injected clock. | std/http/client.ok:117 | ok |
| 22-stdlib 22.7 | File.lock maps would_block to Maybe.none. | std/fs/file.ok:168,175,179 | ok |
| 22-stdlib 22.7 | Standard streams intentionally expose core.stdio NativeFailure. | S/natives.rs:326; std/io/stdout.ok:31; owner decision docs/map/decisions.md:2637 | text fixed |
| 22-stdlib 22.8 | Every public object should have an inline test. | B-F2: own release ast std/db/acquisition.ok gives 2 ObjectDecl, 1 RoleDecl, zero TestDecl | finding |
| 22-stdlib 22.9 | encoding/utf is imported by 149 std modules. | Full std import scan: 149 distinct source files | ok |
| 22-stdlib 22.9 | collections/sequence is imported by 116 std modules. | Full std import scan: 116 distinct source files | ok |
| 22-stdlib 22.10 | JSON required int and optional text use the advertised reader API. | std/json.ok:394,856 | ok |
| 22-stdlib 22.10 | URL query required int and optional int use the advertised reader API. | std/url/query.ok:103,138,227 | ok |
| 22-stdlib 22.10 | TOML required nested int and optional boolean use the advertised API. | std/toml/value.ok:398,413 | ok |
| 22-stdlib 22.10 | plist missing required keys raise MissingPlistMember. | std/plist/value.ok:376,387,439 | ok |
| 22-stdlib 22.10 | CSV numeric missing/empty values raise MissingCsvValue. | std/csv.ok:192,198 | ok |
| 22-stdlib 22.10 | CSV unknown column names raise MissingCsvColumn. | std/csv.ok:217 | text fixed |
| 22-stdlib 22.10 | CSV text returns an empty string for empty/short fields. | std/csv.ok:187 | text fixed |
| 22-stdlib 22.10 | list/get are not operations universally supplied by all six source families. | std/os/environment.ok:67,108,121; std/toml/value.ok:413,418 | text fixed |
| 22-stdlib 22.10 | CSV optional reading treats empty/short fields as absent. | std/csv.ok:218 | ok |
| 22-stdlib 22.11 | ReadUntilEnd refuses beyond its supplied limit. | std/io/transfer.ok:41,44,61 | ok |
| 22-stdlib 22.11 | ReadUntilEnd accepts synchronous and asynchronous sources. | std/io/transfer.ok:26,33 | ok |
| 22-stdlib 22.11 | Copy accepts all four sync/async source/destination combinations. | std/io/transfer.ok:89,96,102,108 | ok |
| 22-stdlib 22.11 | Copy transfers in 64 KiB pieces and reports bytes carried. | std/io/transfer.ok:115,118 | ok |
| 22-stdlib 22.11 | Copy does not flush or close the endpoints. | std/io/transfer.ok:115 | ok |
| 22-stdlib 22.11 | JsonItems consumes an AsyncReading incrementally. | std/json.ok:613,620,627 | ok |
| 22-stdlib 22.11 | JsonLines writes one JSON value per line. | std/json.ok:663 | ok |
| 22-stdlib 22.11 | Stream JSON errors identify the stream byte offset. | std/json.ok:648 | ok |
| 22-stdlib 22.11 | Stream-write accepts nominal ByteSource objects, not every object with bytes(). | C/analysis/check/expr.rs:1886; std/encoding/utf.ok:36 | text fixed |
| 22-stdlib 22.12 | man prints selected Json.int signatures and their docs. | Own release man --format markdown --no-pager json Json.int: exit 0, both int overloads and signed-64 docs | ok |
| 22-stdlib 22.12 | man string slice prints the compiler builtin signature. | Own release man --format markdown --no-pager string slice: exit 0, slice(from is int,to is int) is string | ok |
| 22-stdlib 22.12 | man accepts program source paths. | CLI/man.rs:37,154 | ok |
| 22-stdlib 22.12 | man supports markdown output. | CLI/man.rs:44,109 | ok |
| 22-stdlib 22.15 | UTF-16 requires an explicit byte order. | std/encoding/utf.ok:73 | text fixed |
| 22-stdlib 22.15 | UTF-32 requires an explicit byte order. | std/encoding/utf.ok:128 | text fixed |
| 22-stdlib 22.15 | Base85 requires an explicit alphabet. | std/encoding/base85.ok:34,60 | text fixed |
| 22-stdlib 22.15 | Base64 has a default standard alphabet. | std/encoding/base64.ok:65 | ok |
| 22-stdlib 22.15 | Invalid Base64 reports Unicode-scalar offsets. | std/encoding/base64.ok:21,79 | ok |
| 22-stdlib 22.15 | Invalid UTF-8 reports byte offsets. | std/encoding/utf.ok:61,62 | ok |
| 22-stdlib 22.15 | Codecs reject malformed input rather than repairing it. | std/encoding/base64.ok:79; std/encoding/utf.ok:62 | ok |
| 22-stdlib 22.16 | Time zones use bundled IANA tzdata 2026c. | R/native/time.rs:12; std/time/zone.ok:266,345 | ok |
| 22-stdlib 22.17 CSV | Text-backed CsvRecords validates before exposing rows. | std/csv.ok:428,706,712 | ok |
| 22-stdlib 22.17 CSV | Streamed CsvRecords can expose earlier rows before a later error. | std/csv.ok:385,489 | text fixed |
| 22-stdlib 22.17 CSV | The default dialect requires CRLF rather than bare LF. | std/csv.ok:644,1236; test at 1677 | ok |
| 22-stdlib 22.17 numbers | float.round takes no scale and returns float. | C/analysis/check/builtin.rs:316; R/float.rs:395 | text fixed |
| 22-stdlib 22.17 secrets | PasswordHash retains SecretBytes while preparing a hash, rather than promising no password storage at all. | std/crypto/password.ok:67,72 | text fixed |
| 22-stdlib 22.17 packing | Lexical ArchivePath validation alone does not secure extraction destinations. | std/archive/path.ok:19,26 | text fixed |
| 22-stdlib 22.17 logs | Logger arguments are evaluated before its level check. | C/analysis/check/call.rs:120; std/logging/logger.ok:57 | text fixed |
| 22-stdlib 22.17 logs | Logger.enabled can guard costly field construction. | std/logging/logger.ok:146 | text fixed |
| 22-stdlib 22.17 logs | RedactedLogs replaces configured fields, not arbitrary message text. | std/logging/redact.ok:50,139 | text fixed |
| 22-stdlib 22.17 logs | StderrLogs uses a default process-wide 1 MiB buffer limit. | std/logging/stream.ok:117,125 | ok |
| 22-stdlib 22.17 logs | StderrLogs drain is bounded to two seconds. | std/logging/stream.ok:179 | ok |
| 22-stdlib 22.17 logs | EPIPE in the host logging sink is silent. | std/logging/stream.ok:178; R/log.rs:266,272 | ok |
| 22-stdlib 22.17 logs | Stderr remains synchronous. | std/io/stdout.ok:130 | ok |
| 22-stdlib 22.11 | Batching is one supported source shape rather than the only non-array source protocol. | std/collections/iteration.ok:24,35; std/io/stream.ok:18 | text fixed |
| 22-stdlib 22.17 URL | URL parts expose optional host through Parts cap. | std/url/value.ok:1187 | ok |
| 22-stdlib 22.17 URL | resolved combines relative references with the base URL. | std/url/value.ok:1424 | ok |
| 22-stdlib 22.17 bytes | Digest state returns a new digest over concatenated bytes. | std/crypto/hmac.ok:96 | ok |
| 22-stdlib 22.17 bytes | Digest text input is UTF-8. | std/crypto/hmac.ok:102 | ok |
| 22-stdlib 22.17 TOML | ParsedToml constructor defers parsing to root. | std/toml/parse.ok:42,68 | ok |
| 22-stdlib 22.17 TOML | TOML arrays of tables are read with tables. | std/toml/value.ok:418 | ok |
| 22-stdlib 22.17 TOML | TOML has separate infinity and NaN values. | std/toml/value.ok:185,210 | ok |
| 22-stdlib 22.17 XML | Element xml supplies namespace declarations for independent serialization. | std/xml/node.ok:391,393,433 | ok |
| 22-stdlib 22.17 XML | XML parse depth and event limits are explicit constructor parameters. | std/xml/parse.ok:29,41 | ok |
| 22-stdlib 22.17 UUID | UuidText emits canonical lowercase text and exposes version/variant. | std/uuid/value.ok:56,67,72 | ok |
| 22-stdlib 22.17 UUID | Uuid5 hashes namespace bytes and UTF-8 name deterministically. | std/uuid/generation.ok:78,85 | ok |
| 22-stdlib 22.17 UUID | Uuid4s requires an explicit SecureRandom source. | std/uuid/generation.ok:176,182 | ok |
| 22-stdlib 22.17 MIME | StandardMediaTypes uses builtin mappings. | std/mime/types.ok:133,139 | ok |
| 22-stdlib 22.17 MIME | SystemMediaTypes reads host files over an explicit fallback. | std/mime/types.ok:156,160 | ok |
| 22-stdlib 22.17 decimal | Addition subtraction and multiplication preserve exact decimal arithmetic. | std/math/decimal.ok:80,92,103 | ok |
| 22-stdlib 22.17 decimal | divided requires explicit scale and rounding. | std/math/decimal.ok:114 | ok |
| 22-stdlib 22.17 decimal | rounded requires explicit scale and rounding. | std/math/decimal.ok:133 | ok |
| 22-stdlib 22.17 decimal | string uses canonical coefficient/exponent spelling. | std/math/decimal.ok:73 | ok |
| 22-stdlib 22.17 statistics | Sample exposes summary statistics and quantiles. | std/statistics.ok:53,73,93,112,133 | ok |
| 22-stdlib 22.17 statistics | Pairs constructs a fitted least-squares line. | std/statistics.ok:301,345 | ok |
| 22-stdlib 22.17 statistics | accurate_sum preserves the lost term in 1e16+1-1e16. | std/math/aggregate.ok:84,229 | ok |
| 22-stdlib 22.17 crypto | Argon2id checks compare computed and expected hash outputs in constant time. | okkama-rs/crates/okkama-native/src/ops.rs:619,629 | ok |
| 22-stdlib 22.17 crypto | SecretBytes hides bytes and overwrites storage on close; explicit exported copies can remain. | std/crypto/secret.ok:49,53,71 | ok |
| 22-stdlib 22.17 crypto | Constant-time byte equality is used for matching tags. | okkama-rs/crates/okkama-native/src/ops.rs:328 | ok |
| 22-stdlib 22.17 crypto | AEAD releases plaintext only on successful authentication. | okkama-rs/crates/okkama-native/src/ops.rs:636,658 | ok |
| 22-stdlib 22.17 plurals | Plural numbers preserve visible fractional digits. | std/i18n/plural.ok:28,95 | ok |
| 22-stdlib 22.17 plurals | Catalog chooses a CLDR category from PluralNumber. | std/i18n/catalog.ok:326,329 | ok |
| 22-stdlib 22.17 plurals | Locale data is pinned rather than read from the host. | std/locale/data.ok:22; std/locale/internal/plurals.ok:1 | ok |
| 22-stdlib 22.17 plurals | Collation needs pinned ICU and reports UnavailableCollation if unavailable. | std/locale/collation.ok:137,179,240 | ok |
| 22-stdlib 22.17 settings | Later settings layers replace earlier entries. | std/config/source.ok:277,284 | ok |
| 22-stdlib 22.17 settings | Entries retain source information. | std/config/source.ok:83,186 | ok |
| 22-stdlib 22.17 settings | Only environment variables explicitly bound to keys are read. | std/config/environment.ok:65,66,70 | ok |
| 22-stdlib 22.17 settings | Environment copies the host-session snapshot. | R/host.rs:26,117; std/os/environment.ok:50 | text fixed |
| 22-stdlib 22.17 settings | Scalar name reads return Maybe; texts returns an array and entry requires presence. | std/config/source.ok:313,325,822 | text fixed |
| 22-stdlib 22.17 logs | Logger defaults to StderrLogs. | std/logging/logger.ok:39,41 | ok |
| 22-stdlib 22.17 logs | WebApplication.listen drains the logger after serving settles. | std/web/app.ok:125,393,394 | ok |
| 22-stdlib 22.17 logs | Custom LogWriting destinations implement async drain. | std/logging/write.ok:20,22 | ok |
| 22-stdlib 22.17 network | MailMessage accepts clock and randomness and stamps Date and Message-ID. | std/mail/message.ok:76,77,115,121 | ok |
| 22-stdlib 22.17 network | IpNetwork provides address membership. | std/net/ip.ok:182,210 | ok |
| 22-stdlib 22.17 network | Public suffix list distinguishes ICANN and PRIVATE suffixes. | std/net/public_suffix.ok:18,29,35 | ok |
| 24-web 24.1 | Duplicate route shapes are refused only for the same method. | std/http/routing.ok:456,460,461 | text fixed |
| 24-web 24.1 | A known path with wrong method returns 405 with Allow. | std/http/routing.ok:422,423; std/web/routing.ok:1067 | ok |
| 24-web 24.1 | HEAD falls back to GET rather than replacing an explicit HEAD route. | std/http/routing.ok:846,852 | text fixed |
| 24-web 24.1 | Endpoints use async (WebRequest) is Responding. | std/web/routing.ok:82; std/web/request.ok:46 | ok |
| 24-web 24.1 | Replies implement Responding and produce HTTP responses. | std/web/reply.ok:44,60,96 | ok |
| 24-web 24.1 | WebApplication binds routes to a network listener. | std/web/app.ok:104,125,139 | ok |
| 24-web 24.2 | Note is the id/title JSON value. | docs/OkkamaBible/examples/notes/api.ok:13 | ok |
| 24-web 24.2 | NoteStore is an async role independent of HTTP. | docs/OkkamaBible/examples/notes/api.ok:31 | ok |
| 24-web 24.2 | StoreRefusal represents duplicate titles. | docs/OkkamaBible/examples/notes/api.ok:28 | ok |
| 24-web 24.2 | MemoryStore holds Shelf in Atomic. | docs/OkkamaBible/examples/notes/api.ok:51,52 | ok |
| 24-web 24.2 | NotesApi keeps the storage role as a dependency. | docs/OkkamaBible/examples/notes/api.ok:95 | ok |
| 24-web 24.2 | StoreRefusals translates the storage refusal. | docs/OkkamaBible/examples/notes/api.ok:140 | ok |
| 24-web 24.2 | Scope and Resource supply route prefixes. | docs/OkkamaBible/examples/notes/api.ok:155; std/web/routing.ok:713 | ok |
| 24-web 24.3 | Invalid path integers become 400 during the read. | std/web/request.ok:341 | ok |
| 24-web 24.3 | Query maybe returns absence only when missing; malformed integer still fails. | std/web/request.ok:341,369 | ok |
| 24-web 24.3 | Body JSON requires explicit byte limit. | std/web/request.ok:203 | ok |
| 24-web 24.3 | Body exceeding the limit becomes 413. | std/web/request.ok:170,181 | ok |
| 24-web 24.3 | Wrong JSON Content-Type becomes 415. | std/web/request.ok:229,234,246 | ok |
| 24-web 24.3 | Invalid JSON syntax becomes 400 eagerly. | std/web/request.ok:206,208,209 | ok |
| 24-web 24.3 | RequestJson missing/wrong-kind reads become 422 with location. | std/web/request.ok:926,928,931 | ok |
| 24-web 24.3 | JsonReply defaults to 200 and application/json. | std/web/reply.ok:100,109 | ok |
| 24-web 24.3 | CreatedReply returns 201 with Location and JSON. | std/web/reply.ok:124,134,136 | ok |
| 24-web 24.3 | NoContentReply returns 204 without a body. | std/web/reply.ok:180,186 | ok |
| 24-web 24.3 | TextReply refuses body-forbidden status even for empty text. | std/web/reply.ok:54; std/web/internal/reply.ok:177,184 | ok |
| 24-web 24.4 | Notes list defaults after=0 and limit=20. | docs/OkkamaBible/examples/notes/api.ok:101 | ok |
| 24-web 24.4 | Notes list bounds limit to 1..100. | docs/OkkamaBible/examples/notes/api.ok:104 | ok |
| 24-web 24.4 | List requests limit+1 items to decide next-page presence. | docs/OkkamaBible/examples/notes/api.ok:105 | ok |
| 24-web 24.4 | List emits next only when an extra item exists. | docs/OkkamaBible/examples/notes/api.ok:107 | ok |
| 24-web 24.4 | MemoryStore.after filters sorted map values by identifier. | docs/OkkamaBible/examples/notes/api.ok:58,59 | ok |
| 24-web 24.5 | Thrown Exception.status is translated to ProblemReply. | std/web/routing.ok:1278; std/web/exception.ok:1 | ok |
| 24-web 24.5 | Unknown handler error becomes empty HTTP/1 500 with Connection close. | std/web/testing.ok:581,594,596,598; std/http/internal/failure_response.ok:26 | ok |
| 24-web 24.5 | Endpoint TimedOut becomes 503 at the server. | std/http/internal/failure_response.ok:67,68,103,104 | ok |
| 24-web 24.6 | ExceptionScope receives request and endpoint. | std/web/routing.ok:80,82 | ok |
| 24-web 24.6 | Scope exceptions wrap every endpoint of that scope. | std/web/routing.ok:687,713 | ok |
| 24-web 24.6 | ScopedEndpoint traverses outer to inner and unwinds errors outward. | std/web/routing.ok:1301,1306 | ok |
| 24-web 24.6 | Unhandled Exception gets the framework problem reply after scopes. | std/web/routing.ok:1278 | ok |
| 24-web 24.7 | Around delegates to Surrounding. | std/web/routing.ok:516,519,1029,1033 | ok |
| 24-web 24.7 | Around inner converts Exception to problem reply but propagates other errors. | std/web/routing.ok:1033,1048 | ok |
| 24-web 24.7 | Application request logging uses completion reported by server. | std/web/app.ok:168,175,183 | ok |
| 24-web 24.7 | No supplied logger defaults to DiscardingLogs. | std/web/app.ok:93 | ok |
| 24-web 24.7 | BearerAuth missing token returns 401 WWW-Authenticate Bearer. | std/web/around.ok:108,110 | ok |
| 24-web 24.7 | BearerAuth compares tokens in constant time. | std/web/around.ok:114 | ok |
| 24-web 24.7 | Route metadata is full template or fallback. | std/web/request.ok:87 | ok |
| 24-web 24.7 | Routing rejections before chain bypass Around. | std/web/routing.ok:96 | ok |
| 24-web 24.8 | Atomic compare-and-replace tests structural equality, not publication history. | S/intrinsics.rs:341; std/async/atomic.ok:32 | text fixed |
| 24-web 24.8 | MemoryStore checks uniqueness inside the publication loop. | docs/OkkamaBible/examples/notes/api.ok:68,71,72,76 | ok |
| 24-web 24.8 | Deletion publishes another complete Shelf. | docs/OkkamaBible/examples/notes/api.ok:82,89 | ok |
| 24-web 24.8 | No await/spawn inside added means no task interleaving there. | docs/OkkamaBible/examples/notes/api.ok:68; S/tasks.rs:1133,1338 | ok |
| 24-web 24.8 | General no-interleaving statement needs spawn exception. | S/tasks.rs:1338 | text fixed |
| 24-web 24.9 | PostgreSQL store implements NoteStore over DbPool. | docs/OkkamaBible/examples/notes/postgres.ok:12 | ok |
| 24-web 24.9 | Each store operation closes its pooled lease on exit. | docs/OkkamaBible/examples/notes/postgres.ok:18,19 | ok |
| 24-web 24.9 | SQL parameters travel separately as DbValue objects. | docs/OkkamaBible/examples/notes/postgres.ok:21,37 | ok |
| 24-web 24.9 | SQLSTATE 23505 maps to duplicate-title refusal; other failures rethrow. | docs/OkkamaBible/examples/notes/postgres.ok:40,42 | ok |
| 24-web 24.9 | Pagination query uses id bound ORDER BY and LIMIT. | docs/OkkamaBible/examples/notes/postgres.ok:20 | ok |
| 24-web 24.9 | all(max_rows) throws when result exceeds the bound instead of truncating arbitrary queries. | std/db/query.ok:53,65 | text fixed |
| 24-web 24.9 | maybe accepts at most one row; one requires exactly one. | std/db/query.ok:75,81,96 | ok |
| 24-web 24.9 | Deletion tests RETURNING id row presence. | docs/OkkamaBible/examples/notes/postgres.ok:51 | ok |
| 24-web 24.9 | Pool construction is lazy. | std/db/pool.ok:149,159 | ok |
| 24-web 24.9 | Pool maximum is enforced by a semaphore. | std/db/pool.ok:341 | ok |
| 24-web 24.9 | Idle/lifetime expiration is checked on acquisition/return, not an interruption timer. | std/db/pool.ok:463,579 | text fixed |
| 24-web 24.9 | Acquisition is bounded by injected-clock Before deadline. | std/db/pool.ok:391,392 | ok |
| 24-web 24.10 | WebTestClient runs the pipeline without sockets. | std/web/testing.ok:83,125 | ok |
| 24-web 24.10 | Client response exposes normal response head/body. | std/web/testing.ok:182,188 | ok |
| 24-web 24.10 | Five connection-state errors are rethrown to the test. | std/web/testing.ok:153,157,163,167,173 | ok |
| 24-web 24.10 | Concurrency test starts four Poster tasks and collects their results. | docs/OkkamaBible/examples/24-notes-tests.ok:80,86 | ok |
| 24-web 24.11 | listen catches SIGTERM and SIGINT and allows ten seconds for draining. | std/web/app.ok:411,428,429 | ok |
| 24-web 24.11 | Logger is drained after server settlement. | std/web/app.ok:393,394,421 | ok |
| 24-web 24.11 | Address is passed as an IP literal without DNS lookup. | std/web/app.ok:104; std/net/ip.ok:63 | ok |
| 24-web 24.11 | TLS listen accepts TlsIdentity. | std/web/app.ok:132,139 | ok |
| 24-web 24.11 | PostgresDatabase accepts password separately as SecretBytes. | std/db/postgres.ok:706 | ok |
| 24-web 24.12 | Route/method validation precedes endpoint; typed/body validation happens at reads. | std/web/request.ok:166,203,341; std/http/routing.ok:456 | text fixed |
| 24-web 24.12 | Notes page length is bounded by endpoint limit. | docs/OkkamaBible/examples/notes/api.ok:104,105 | ok |
| 24-web 24.12 | Atomic publication replaces a whole value synchronously. | S/intrinsics.rs:330,334,341 | ok |
| 24-web 24.12 | Memory store changes rebuild Shelf and scan titles. | docs/OkkamaBible/examples/notes/api.ok:71,75 | ok |
| 24-web EN/RU | Compared every section 24.1-24.12, API/SQL snippets, diagnostic names, statuses and numeric bounds in both languages; paired corrections applied. | docs/OkkamaBible/chapters/en/24-web.md; docs/OkkamaBible/chapters/ru/24-web.md | ok |
| 25-patterns 25.1 | No implementation inheritance, null literal, mutable ordinary fields or module variables. | C/syntax/parser/decl.rs:30; C/analysis/check/stmt.rs:342; C/syntax/token.rs:204 | ok |
| 25-patterns 25.2 | Decorators explicitly declare a role and retain another implementation. | docs/OkkamaBible/examples/25-flags.ok:18,28,35; C/analysis/registry.rs:3584 | ok |
| 25-patterns 25.2 composite | Bundle sums parts locally with Cell and supports a default discount constructor. | docs/OkkamaBible/examples/25-composite.ok:21,28 | ok |
| 25-patterns 25.2 strategy | Board keeps Ranking; strict better preserves earlier tied player. | docs/OkkamaBible/examples/25-strategy.ok:25,36,43 | ok |
| 25-patterns 25.2 strategy | first accepts a caller-provided predicate action. | C/analysis/check/collections.rs:529; docs/OkkamaBible/examples/25-strategy.ok:25,36,43 | ok |
| 25-patterns 25.3 | Fields bind during construction, including field initializers. | C/analysis/check/stmt.rs:342; C/analysis/registry.rs:2730 | text fixed |
| 25-patterns 25.3 | Successor stages only changed fields and preserves the receiver. | C/analysis/check/stmt.rs:160,168; docs/OkkamaBible/examples/25-pipeline.ok:16,22,27 | ok |
| 25-patterns 25.3 | Ordinary field mutation diagnostic includes is ^Counter and ^count. | C/analysis/check/stmt.rs:342 | ok |
| 25-patterns 25.3 | Cell cannot be an object field; quoted diagnostic matches. | C/analysis/registry.rs:3286 | ok |
| 25-patterns 25.3 builder | Named/defaulted constructor options can be supplied in any order. | C/analysis/check/call.rs:120,637; docs/OkkamaBible/examples/25-options.ok:8,12 | ok |
| 25-patterns 25.3 typestate | A role reference exposes only that state's actions. | C/analysis/registry.rs:3621; docs/OkkamaBible/examples/25-typestate-rejected.ok:3,7,14 | ok |
| 25-patterns 25.3 typestate | Successor cannot change its concrete object type. | C/analysis/registry.rs:2929 | ok |
| 25-patterns 25.3 memento | Draft history keeps earlier values and undone refuses an empty history. | docs/OkkamaBible/examples/25-undo.ok:29,34 | ok |
| 25-patterns 25.4 | Sentinel values are permitted despite the typed-error recommendation. | C/analysis/check/stmt.rs:491; C/analysis/check/expr.rs:115 | text fixed |
| 25-patterns 25.4 | Only enums may implement Error; exact object refusal matches. | C/analysis/registry.rs:3087 | ok |
| 25-patterns 25.4 | Catch can select one error variant and bind payload. | C/analysis/check/expr.rs:1094; docs/OkkamaBible/examples/25-refusals.ok:13,26 | ok |
| 25-patterns 25.4 | Panic and runtime faults bypass typed catches. | C/analysis/check/expr.rs:1198 | ok |
| 25-patterns 25.5 | Role.fake is available only in test mode. | C/analysis/check/call.rs:835,842 | ok |
| 25-patterns 25.5 | Role fake fields use successors in signup example. | docs/OkkamaBible/examples/25-signup-tests.ok:7,10,37 | ok |
| 25-patterns 25.5 | Successor implementation must return its concrete own type; quoted diagnostic matches. | C/analysis/registry.rs:2929 | ok |
| 25-patterns 25.5 | SystemClock and Stdout can be constructed inside an object, so injection is discipline. | std/time/clock.ok:126; std/io/stdout.ok:1 | ok |
| 25-patterns 25.5 decide | Checkout.effects reads fields and returns enum decisions without effects. | docs/OkkamaBible/examples/25-decide.ok:41,55 | ok |
| 25-patterns 25.5 decide | Exhaustiveness finds new enum alternatives absent a remainder. | C/analysis/check/variants.rs:734,755 | ok |
| 25-patterns 25.6 | test.is compares object/enum contents structurally. | S/ops.rs:1051; R/testing.rs:64 | ok |
| 25-patterns 25.6 | Assertion failure accumulates rather than stopping the loop. | R/testing.rs:42 | ok |
| 25-patterns 25.6 | Illustrated failure must identify the 500g row whose expected price is 450. | docs/OkkamaBible/examples/25-postage-tests.ok:16,53 | text fixed |
| 25-patterns 25.6 | Boundary cases include 0,1,20,21,100,101,500,501,2000,2001. | docs/OkkamaBible/examples/25-postage-tests.ok:46 | ok |
| 25-patterns 25.6 | Named test.case subcases have parent/name identities and can be filtered. | S/test_report.rs:59,97,108,259 | ok |
| 25-patterns 25.7 | Resources are destroyed by owning scope after defers in reverse creation order. | C/lowering/body/scopes.rs:454,496; S/failures.rs:2248 | ok |
| 25-patterns 25.7 | Early close remains possible; scope end is the guaranteed fallback rather than only cleanup point. | std/fs/file.ok:195,203 | text fixed |
| 25-patterns 25.7 | Each loop iteration scopes its Section; error unwinds inner before outer. | docs/OkkamaBible/examples/25-section.ok:9,24; C/lowering/body/scopes.rs:106 | ok |
| 25-patterns 25.7 | Deferred expressions read bindings at exit. | C/lowering/body/scopes.rs:411,454 | ok |
| 25-patterns 25.8 | Maybe encodes optional value and else or match handles absence. | C/analysis/check/variants.rs:1126; docs/OkkamaBible/examples/25-edge.ok:24,27 | ok |
| 25-patterns 25.8 | Settings constructor resolves host default and refuses missing user. | docs/OkkamaBible/examples/25-edge.ok:24,27 | ok |
| 25-patterns 25.9 | Owner task serializes Tally successors through Visit messages. | docs/OkkamaBible/examples/25-owner.ok:37,41,47 | ok |
| 25-patterns 25.9 | Sending and Receiving provide separate channel endpoints. | std/async/channel.ok:97,115 | ok |
| 25-patterns 25.9 | Cancellation propagates only into an awaited future still owned unshared. | S/tasks.rs:765 | text fixed |
| 25-patterns 25.9 | Run shutdown cancels remaining tasks and waits for settlement. | S/tasks.rs:1457,1493 | ok |
| 25-patterns 25.10 | Staging outside successor diagnostic matches. | C/analysis/check/stmt.rs:168 | ok |
| 25-patterns 25.10 | Private-field access diagnostic matches. | C/analysis/check/call.rs:1958 | ok |
| 25-patterns 25.10 | Calling self before construction completes is refused. | C/analysis/check/call.rs:1561 | ok |
| 25-patterns 25.10 | Role-to-concrete initialization is refused. | C/analysis/registry.rs:3554 | ok |
| 25-patterns 25.10 | Rebinding a type without successor actions is refused. | C/analysis/check/stmt.rs:374 | ok |
| 25-patterns 25.10 | Presence cannot use optional fallback; exact diagnostic matches. | C/analysis/check/variants.rs:1133 | ok |
| 25-patterns 25.10 | Dropped successor obligations are checked. | C/analysis/flow.rs:305,481 | ok |
| 25-patterns 25.11 | Unobserved spawned failures are still reported at run settlement. | S/tasks.rs:1518,1526 | text fixed |
| 25-patterns 25.12 | Before/after refactoring preserves its line output through Maybe and Queued. | docs/OkkamaBible/examples/25-before.ok:12,17; docs/OkkamaBible/examples/25-after.ok:17,28,33 | ok |
| 25-patterns 25.12 | String typo compiles whereas missing enum case is caught. | C/analysis/check/variants.rs:734,755 | ok |
| 25-patterns 25.13 strategy | Role contracts or action values implement strategy. | C/analysis/registry.rs:3584; C/analysis/check/call.rs:2154 | ok |
| 25-patterns 25.13 decorator | Holding another role implementation is composition. | docs/OkkamaBible/examples/25-flags.ok:18,28,35 | ok |
| 25-patterns 25.13 composite | Containers can declare the role of their elements. | docs/OkkamaBible/examples/25-composite.ok:21,28 | ok |
| 25-patterns 25.13 builder | Successors and defaulted constructors cover the two builder shapes. | C/analysis/check/call.rs:637; C/analysis/registry.rs:2929 | ok |
| 25-patterns 25.13 prototype | Sharing immutable ordinary state preserves its value. | C/analysis/check/stmt.rs:342 | ok |
| 25-patterns 25.13 singleton | No language-level static/module variable declaration exists. | C/syntax/parser/decl.rs:30 | ok |
| 25-patterns 25.13 factory | Multiple constructors and role-valued results are accepted. | C/analysis/registry.rs:2965; C/analysis/check/call.rs:120 | ok |
| 25-patterns 25.13 template | No inheritance/default role bodies; varying behavior must be supplied. | C/syntax/parser/decl.rs:780 | ok |
| 25-patterns 25.13 observer | Channel and Event support task notifications. | std/async/channel.ok:97; std/async/event.ok:1 | ok |
| 25-patterns 25.13 memento | Earlier successors remain available as values. | docs/OkkamaBible/examples/25-undo.ok:29,34 | ok |
| 25-patterns 25.13 iterator | for supports arrays/ranges/Iterating/Batching; for await calls async next. | C/analysis/check/collections.rs:157,237 | ok |
| 25-patterns 25.13 state | Roles express state-specific action sets. | docs/OkkamaBible/examples/25-typestate.ok:7,12,17,23 | ok |
| 25-patterns 25.13 command | Enum variants and action values carry commands. | docs/OkkamaBible/examples/25-owner.ok:37,41,47; C/analysis/check/call.rs:2154 | ok |
| 25-patterns 25.13 visitor | Enum matching is exhaustive; role dispatch uses declared actions. | C/analysis/check/variants.rs:734; C/analysis/registry.rs:3621 | ok |
| 25-patterns 25.13 null object | Maybe is built-in absence; no-op role implementations are allowed. | C/analysis/registry.rs:3584; std/logging/write.ok:31 | ok |
| 25-patterns 25.14 | once let is the implicit lazy cache; explicit mutable caches can use Atomic/owner task. | C/analysis/check/stmt.rs:824; std/async/atomic.ok:22 | text fixed |
| 25-patterns EN/RU | Compared every section 25.1-25.14 including all table rows and diagnostic spellings; paired corrections applied. | docs/OkkamaBible/chapters/en/25-patterns.md; docs/OkkamaBible/chapters/ru/25-patterns.md | ok |
| 26-among-languages 26.1 absence | Okkama uses Maybe rather than null. | C/syntax/token.rs:204; C/analysis/check/variants.rs:1126 | ok |
| 26-among-languages 26.1 change | Ordinary object fields are immutable and successors replace values; Cell is synchronous. | C/analysis/check/stmt.rs:342; std/cell.ok:1 | ok |
| 26-among-languages 26.1 inheritance | Okkama has no implementation inheritance. | C/syntax/parser/decl.rs:235 | ok |
| 26-among-languages 26.1 contracts | Roles have nominal signatures without bodies. | C/syntax/parser/decl.rs:780; C/analysis/registry.rs:3584 | ok |
| 26-among-languages 26.1 state | Caps expose computed state granted by an object. | C/syntax/parser/decl.rs:698; C/analysis/registry.rs:1412 | ok |
| 26-among-languages 26.1 failures | Typed errors and uncaught panics use separate failure paths. | C/analysis/check/expr.rs:1198 | ok |
| 26-among-languages 26.1 resources | Okkama supports destroy and defer. | C/syntax/parser/decl.rs:492; C/syntax/parser/stmt.rs:137 | ok |
| 26-among-languages 26.1 integers | Okkama int is unbounded exact arithmetic. | R/integer.rs:5 | ok |
| 26-among-languages 26.1 concurrency | Okkama supports structured async and process workers. | S/tasks.rs:1457; S/worker.rs:188 | ok |
| 26-among-languages 26.2 | Java records have final components but only shallow immutability. | JLS record components; Java snippet can hold mutable referenced fields; [JEP 395](https://openjdk.org/jeps/395) | text fixed |
| 26-among-languages 26.2 | Okkama enforces private immutable fields and nominal role conformance. | C/analysis/check/stmt.rs:342; C/analysis/check/call.rs:1958; C/analysis/registry.rs:3584 | ok |
| 26-among-languages 26.3 | Kotlin coroutine scheduling is not Okkama's one-thread guarantee; this section promises structured parent scope only. | C/analysis/check/expr.rs:1780; S/tasks.rs:1457; cited kotlincoroutines reference | ok |
| 26-among-languages 26.4 | Okkama throws typed error values through callers, unlike Go's explicit error results. | C/analysis/check/stmt.rs:624; C/analysis/check/expr.rs:1198 | text fixed |
| 26-among-languages 26.4 | Okkama roles require declared conformance rather than matching shape. | C/analysis/registry.rs:3584 | ok |
| 26-among-languages 26.5 | Okkama manages memory automatically and scopes resource cleanup dynamically. | S/failures.rs:2248,3069 | ok |
| 26-among-languages 26.5 | Okkama integer arithmetic grows instead of fixed-width wrapping. | R/integer.rs:5 | ok |
| 26-among-languages 26.6 | Okkama action parameters/results require annotations; inference is local. | C/syntax/parser/decl.rs:643; C/analysis/check/stmt.rs:224 | ok |
| 26-among-languages 26.6 | Okkama is eager, with call arguments evaluated in order. | C/analysis/check/call.rs:120 | ok |
| 26-among-languages 26.6 | Field immutability rather than absence of all assignment is enforced. | C/analysis/check/stmt.rs:342,374 | text fixed |
| 26-among-languages 26.7 | Recursive variants and nested patterns are implemented. | C/analysis/registry.rs:645; C/analysis/check/variants.rs:681 | ok |
| 26-among-languages 26.7 | Literal patterns and guards are implemented. | C/analysis/check/variants.rs:507,681 | ok |
| 26-among-languages 26.8 | Okkama rat is a distinct exact rational category. | C/analysis/ty.rs:16; R/rat.rs:112 | ok |
| 26-among-languages 26.8 | Okkama float values must be finite. | R/float.rs:78 | ok |
| 26-among-languages 26.8 | Okkama panics bypass typed catches. | C/analysis/check/expr.rs:1198 | ok |
| 26-among-languages 26.9 | Okkama signatures do not declare their thrown errors. | C/syntax/parser/decl.rs:643 | ok |
| 26-among-languages 26.9 | Okkama deterministic cleanup is tied to resource ownership rather than memory reclamation. | S/failures.rs:2248,3069 | ok |
| 26-among-languages 26.10 | Shared Atomic state is available; immutable ordinary values do not imply no shared mutable state at all. | std/async/atomic.ok:22,27 | text fixed |
| 26-among-languages 26.10 | Await propagates task failure and does not restart it. | S/tasks.rs:390,467 | ok |
| 26-among-languages 26.10 | Synchronous spawn uses a separate worker process. | S/worker.rs:188; S/worker_process.rs:237 | ok |
| 26-among-languages 26.11 | Arrays/maps use persistent sharing without claiming identical Clojure HAMT representation. | S/ops.rs:1117,1139; okkama-rs/crates/okkama-persistent/src/lib.rs:3 | text fixed |
| 26-among-languages 26.11 | Atomic/Cell operations use runtime intrinsics. | S/intrinsics.rs:317; std/cell.ok:1 | text fixed |
| 26-among-languages 26.11 | Retroactive role conformance has no syntax. | C/syntax/parser/decl.rs:235; C/analysis/registry.rs:3584 | ok |
| 26-among-languages 26.12 | C# 15 adds union types and closed hierarchies. | [Microsoft C# 15 release notes](https://learn.microsoft.com/en-us/dotnet/csharp/whats-new/csharp-15); checked 2026-12-12 | ok |
| 26-among-languages 26.12 | Records in C# can have mutable members; positional init-only properties are shallowly immutable. | [Microsoft record reference](https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/builtin-types/record) | text fixed |
| 26-among-languages 26.12 | Okkama async body starts at await or spawn rather than call construction. | S/tasks.rs:321,1338 | text fixed |
| 26-among-languages 26.13 | any has no language narrowing operation. | C/analysis/registry.rs:3585; C/analysis/check/builtin.rs:930 | ok |
| 26-among-languages 26.13 | A role cannot downcast to its concrete object. | C/analysis/registry.rs:3554 | ok |
| 26-among-languages 26.14 | Java and Okkama constructors reject negative initial balance; no universal post-construction invariant is proved. | Inline Java constructor; docs/OkkamaBible/examples/26-port.ok:7,13,20 | text fixed |
| 26-among-languages 26.14 | Okkama successor leaves the account held in the old map unchanged. | docs/OkkamaBible/examples/26-port.ok:7,13,20; C/analysis/check/stmt.rs:342 | ok |
| 26-among-languages 26.14 | Map addition with the same key replaces that key's value. | C/analysis/check/expr.rs:869; S/ops.rs:2031; S/maps.rs:256 | ok |
| 26-among-languages 26.14 | Missing map key can be handled by has or indexed else. | C/analysis/check/builtin.rs:219; C/analysis/check/variants.rs:1126 | ok |
| 26-among-languages 26.14 | Error enums expose cases with typed payloads. | C/analysis/check/variants.rs:681; C/analysis/registry.rs:3087 | ok |
| 26-among-languages 26.15 | Cell, Atomic and natives are explicit state/authority mechanisms. | std/cell.ok:1; std/async/atomic.ok:22; C/syntax/parser/decl.rs:169 | ok |
| 26-among-languages EN/RU | Compared all sections 26.1-26.15, comparison matrix, Java listing and release numbers; paired fixes applied. | docs/OkkamaBible/chapters/en/26-among-languages.md; docs/OkkamaBible/chapters/ru/26-among-languages.md | ok |
| 27-road-ahead 27 intro | Release scope is 0.8.0 and code is 0.7.10. | okkama-rs/Cargo.toml:1; docs/map/state.md:3,5 | ok |
| 27-road-ahead 27.1 #210 | Strings provide search trim and case operations. | C/analysis/check/builtin.rs:249,252,258 | ok |
| 27-road-ahead 27.1 #211 | Arrays provide contains index_of reversed take drop. | C/analysis/check/builtin.rs:202,211,212,213 | ok |
| 27-road-ahead 27.1 #231 | char.code() returns the scalar code point, char(n) constructs it, and string() returns text. | C/analysis/check/builtin.rs:260; C/analysis/check/call.rs:752 | ok |
| 27-road-ahead 27.1 #145 | Collection operators append/remove immutable array/map contents. | C/analysis/check/expr.rs:587 | ok |
| 27-road-ahead 27.1 #150 | any/all/find stop at their decisive element. | C/analysis/check/collections.rs:529; C/lowering/body/collections.rs:1 | ok |
| 27-road-ahead 27.1 #149 | Defaults are trailing parameters. | C/analysis/registry.rs:2559; C/analysis/check/call.rs:637 | ok |
| 27-road-ahead 27.1 #152 | Cell supplies synchronous mutable state. | std/cell.ok:1 | ok |
| 27-road-ahead 27.1 #153 | const supplies compile-time values. | C/syntax/parser/decl.rs:849; C/analysis/check/consts.rs:49 | ok |
| 27-road-ahead 27.1 #154 | async destroy permits awaited cleanup. | S/tasks.rs:1758 | ok |
| 27-road-ahead 27.1 #147 | Structured await propagates cancellation into owned unshared work. | S/tasks.rs:765 | ok |
| 27-road-ahead 27.1 #214 | Anonymous actions require explicit result type. | C/syntax/parser/expr.rs:996 | ok |
| 27-road-ahead 27.1 #215 | Operator roles dispatch user number operations. | C/analysis/check/expr.rs:730 | ok |
| 27-road-ahead 27.1 #216 | test.throws checks and returns a typed throw. | C/syntax/parser/expr.rs:540 | ok |
| 27-road-ahead 27.1 #233 | Missing builtin std contracts have import guidance. | C/analysis/check/builtin.rs:723,873 | ok |
| 27-road-ahead 27.1 #256-258 | Foreign loops/compound assignment/break receive explanatory errors. | C/syntax/parser/stmt.rs:261,644; C/syntax/parser/expr.rs:823 | ok |
| 27-road-ahead 27.1 #743 | Rational numerator and denominator return int. | C/analysis/check/builtin.rs:337,338; CHANGELOG.md:3322 | ok |
| 27-road-ahead 27.1 #754 | Async successor obligation must be discharged; cancel is a discharge. | C/analysis/flow.rs:481,1217; CHANGELOG.md:4036 | ok |
| 27-road-ahead 27.1 #756 | Failed assertions render object values rather than heap identities. | R/testing.rs:64; CHANGELOG.md:4051 | ok |
| 27-road-ahead 27.2 | Recursive enum variants and nested patterns are available from 0.7.1. | C/analysis/registry.rs:645; C/analysis/check/variants.rs:681; CHANGELOG.md:1276,1286,1293 | ok |
| 27-road-ahead 27.2 | Literal subpatterns and guards are available from 0.7.9. | C/analysis/check/variants.rs:507,681; CHANGELOG.md:242,279,283 | ok |
| 27-road-ahead 27.3 | LocalizedCase supports Turkish Azeri Lithuanian. | std/locale/case.ok:1 | ok |
| 27-road-ahead 27.3 | I/O decorators have async counterparts. | std/io/transfer.ok:89,96,102,108 | ok |
| 27-road-ahead 27.3 | Cleanup guards and runner formats/workers/deadlines shipped in 0.6.2. | CHANGELOG.md:2681,2689,2694 | ok |
| 27-road-ahead 27.3 | Absence APIs differ among std domains. | std/csv.ok:218; std/db/query.ok:75,81; std/json.ok:856 | ok |
| 27-road-ahead 27.3 | Set.addition/difference return Set without Iterating.cursor. | std/collections/set.ok:50,58,60 | ok |
| 27-road-ahead 27.3 | Blade resolves one installed package version and has no registry/workspace syntax. | okkama-rs/crates/blade/src/manifest.rs:34; okkama-rs/crates/blade/src/install.rs:515 | ok |
| 27-road-ahead 27.3 | Host permissions group natives rather than per-object authorities. | S/budget.rs:132,255,261 | ok |
| 27-road-ahead 27.4 any | any cannot be narrowed in source. | C/analysis/registry.rs:3585; C/analysis/check/builtin.rs:930 | ok |
| 27-road-ahead 27.4 numbers | float rejects nonfinite results. | R/float.rs:78 | ok |
| 27-road-ahead 27.4 Maybe | Maybe has no map/and_then/filter member actions. | C/analysis/check/builtin.rs:178; C/analysis/check/variants.rs:1126 | ok |
| 27-road-ahead 27.4 errors | Signatures have no throws list. | C/syntax/parser/decl.rs:506 | ok |
| 27-road-ahead 27.4 handlers | Catch has inline blocks, not named-handler syntax. | C/syntax/parser/stmt.rs:333 | ok |
| 27-road-ahead 27.4 generics | Generic actions have no syntax; generic objects do. | C/syntax/parser/decl.rs:232,506 | ok |
| 27-road-ahead 27.4 async roles | Role conformance requires matching async shape. | C/analysis/registry.rs:3164 | ok |
| 27-road-ahead 27.5 defaults | Roles have no default action bodies. | C/syntax/parser/decl.rs:534 | ok |
| 27-road-ahead 27.5 operators | Operator dispatch looks to left operand role. | C/analysis/check/expr.rs:730 | ok |
| 27-road-ahead 27.5 downcasts | Role-to-concrete downcast is forbidden; role narrowing remains possible. | C/analysis/registry.rs:3554,3648 | text fixed |
| 27-road-ahead 27.5 errors | catch Error is broad typed catch; panic/fault is separate. | C/analysis/check/expr.rs:1112,1198 | ok |
| 27-road-ahead 27.5 payload | Error payloads cannot contain objects. | C/analysis/registry.rs:2169 | ok |
| 27-road-ahead 27.5 reports | Human JSON JUnit formats exist, TAP does not. | CLI/main.rs:380,381,387,388 | ok |
| 27-road-ahead 27.5 deadline | Per-test timeout requires process workers. | CLI/main.rs:1525,1527 | ok |
| 27-road-ahead 27.5 enum order | Enum keys follow declaration order; no builtin cases-list action. | S/ops.rs:1051; C/analysis/check/builtin.rs:178 | ok |
| 27-road-ahead 27.5 module | Module state consists of compile-time const declarations. | C/syntax/parser/decl.rs:38,849 | ok |
| 27-road-ahead 27.5 cleanup | Cleanup order is creation-reverse and owner-before-fields. | S/failures.rs:2248,2313 | ok |
| 27-road-ahead 27.5 unbound | Fields missing on a constructor path are diagnosed when read at runtime. | S/failures.rs:2649 | ok |
| 27-road-ahead 27.5 regex | Regex dialect refuses backreferences/lookaround. | R/regex_dialect.rs:707 | ok |
| 27-road-ahead EN/RU | Compared every paragraph and all issue-table rows in 27.1-27.6, release numbers, current API spellings and diagnostics. | docs/OkkamaBible/chapters/en/27-road-ahead.md; docs/OkkamaBible/chapters/ru/27-road-ahead.md | ok |
| d-glossary action | Object actions have annotated parameters and results; only main is a free entry action. | C/syntax/parser/decl.rs:121,506 | ok |
| d-glossary act-type | Action type syntax omits parameter names and supports async. | C/syntax/parser/types.rs:80 | ok |
| d-glossary adopt | Called action adopts fresh unowned reference arguments. | C/lowering/body/scopes.rs:161,184 | ok |
| d-glossary anonymous | Anonymous actions capture values and cannot be async. | C/analysis/check/call.rs:2154,2220; C/syntax/parser/expr.rs:757 | ok |
| d-glossary any | any is opaque but is not a top type for direct action/future/cap/handle values. | C/analysis/registry.rs:3585 | text fixed |
| d-glossary async | Calling async returns Future; await requires async context. | C/analysis/check/call.rs:704; C/analysis/check/expr.rs:1780 | ok |
| d-glossary async-destroy | Scope settlement awaits shielded async destroys. | S/tasks.rs:1758 | ok |
| d-glossary Atomic | Atomic replaces a whole shared value and has compare_and_replace. | S/intrinsics.rs:330,334,341 | ok |
| d-glossary authority | Library wrappers carry clocks locators and environment values. | std/time/clock.ok:126; std/os/environment.ok:50 | ok |
| d-glossary await | Await observes the future result or propagates its failure. | S/tasks.rs:467 | ok |
| d-glossary blade | Blade manages git dependencies and selects lowest satisfying available versions. | okkama-rs/crates/blade/src/install.rs:515,657 | ok |
| d-glossary borrow | Aliases do not create second resource ownership. | S/failures.rs:2313,3069 | ok |
| d-glossary bound-action | Receiver is captured and a typed boundary is required before call or passage. | C/analysis/check/call.rs:937,2139; B-F1 bypass reported | text fixed |
| d-glossary budget | Budgets and CLI deadline interrupt separately from typed failures. | S/budget.rs:392; CLI/main.rs:428 | ok |
| d-glossary builtin | Builtins include size and length; some require standard contracts imported. | C/analysis/check/builtin.rs:178,723,873 | text fixed |
| d-glossary Cancelled | Cancelled is delivered after awaited cancellation settles. | S/tasks.rs:765,1493 | ok |
| d-glossary cap | Cap acquisition retains its owner and fields are computed read-only. | C/syntax/parser/decl.rs:715,749; S/failures.rs:3069 | ok |
| d-glossary Cell | Cell is confined to synchronous code, but Atomic can also be used synchronously. | C/analysis/registry.rs:3286; std/async/atomic.ok:22 | text fixed |
| d-glossary channel | Channel has bounded FIFO sending and receiving ends. | std/async/channel.ok:97,115; S/drivers.rs:422 | ok |
| d-glossary compact-case | Compact cases use case pattern: value;. | C/syntax/parser/stmt.rs:534 | ok |
| d-glossary compact-if | Compact if has two expression branches. | C/syntax/parser/expr.rs:1116,1150 | ok |
| d-glossary confirm | False confirm panics unless an explicit throw/panic fallback is supplied. | C/syntax/parser/stmt.rs:392; C/analysis/check/stmt.rs:570 | ok |
| d-glossary const | Module constants are evaluated at compile time and can be hidden. | C/syntax/parser/decl.rs:849; C/analysis/check/consts.rs:49 | ok |
| d-glossary constructor | Objects need a constructor; full and shorthand forms exist. | C/syntax/parser/decl.rs:420,461; C/analysis/registry.rs:2730 | ok |
| d-glossary defer | Defer is block-exit work, registration-reverse, before resources. | C/lowering/body/scopes.rs:454,496 | ok |
| d-glossary destroy | Destroy runs on the owning scope's exit. | S/failures.rs:2313 | ok |
| d-glossary doc-example | run -t checks fenced docs and runs okkama,run examples. | CLI/doctest.rs:1 | ok |
| d-glossary does | does declares object role implementation. | C/syntax/parser/decl.rs:235 | ok |
| d-glossary fallback | else can handle Maybe none and missing index/key. | C/analysis/check/variants.rs:1126; C/syntax/parser/expr.rs:422 | ok |
| d-glossary enum | Enums declare named closed cases with optional payloads. | C/syntax/parser/decl.rs:870,891 | ok |
| d-glossary error-enum | Only enums implement Error; typed throw/catch operates on them. | C/analysis/registry.rs:3087; C/analysis/check/expr.rs:1112 | ok |
| d-glossary fake | Role.fake is a test-only implementation. | C/analysis/check/call.rs:842 | ok |
| d-glossary field | has fields are private and not mutable after construction. | C/analysis/check/stmt.rs:342; C/analysis/check/call.rs:1958 | ok |
| d-glossary for-await | for await expands to repeated await next and Maybe matching. | C/analysis/check/collections.rs:237 | ok |
| d-glossary functional | map filter reduce any all find accept a trailing block. | C/syntax/parser/expr.rs:145 | ok |
| d-glossary Future | Async future is cold, memoized and observed through await. | S/tasks.rs:321,390,467 | ok |
| d-glossary generic | Objects roles and enums accept type parameters; Box construction can infer T. | C/syntax/parser/decl.rs:235,780,873; C/analysis/check/generics.rs:160 | ok |
| d-glossary guard | Match guard is a condition and does not count for exhaustiveness. | C/analysis/check/variants.rs:681 | ok |
| d-glossary has | has declares one or multiple named fields. | C/syntax/parser/decl.rs:393 | ok |
| d-glossary hidden | Module declarations and object actions can be hidden. | C/syntax/parser/decl.rs:38,288 | ok |
| d-glossary key-parameter | Specialization checks each generic map-key constraint. | C/analysis/registry.rs:682 | ok |
| d-glossary match | Match selects cases and checks coverage. | C/analysis/check/variants.rs:681,734 | ok |
| d-glossary Maybe | Maybe.some/value and none express absence. | C/analysis/check/variants.rs:1126 | ok |
| d-glossary module | Module version is optional; CLI can combine several root files. | C/syntax/parser/mod.rs:302; CLI/main.rs:240 | text fixed |
| d-glossary module-path | Imports use slash-separated paths. | C/syntax/parser/mod.rs:365; CLI/main.rs:1276 | ok |
| d-glossary must-use | Successor obligations require a consuming use. | C/analysis/flow.rs:305,481 | ok |
| d-glossary native | Native declaration is bodyless and provided by the host. | C/syntax/parser/decl.rs:169,190; S/natives.rs:398 | ok |
| d-glossary native-group | Fs Net Process Env Clock Random Terminal groups may be denied. | S/budget.rs:132,255 | ok |
| d-glossary native-object | Only native calls create handles; code can retain/pass them. | C/syntax/parser/decl.rs:208; C/analysis/registry.rs:3554 | ok |
| d-glossary nominal | Role conformance requires a declared does rather than shape. | C/analysis/registry.rs:3584 | ok |
| d-glossary object | Objects supply fields constructors and actions without inheritance. | C/syntax/parser/decl.rs:232,312 | ok |
| d-glossary once | once let computes and stores a receiver-local cached value. | C/analysis/check/stmt.rs:797; C/lowering/body/mod.rs:1 | ok |
| d-glossary operator-role | Adding maps the + operator to plus on the left object. | C/analysis/check/expr.rs:730 | ok |
| d-glossary owner | Fresh bound resource belongs to its owning region; return moves reachable resources. | C/lowering/body/scopes.rs:473,496 | ok |
| d-glossary package | Git version tags and src modules install through Blade into pkg. | okkama-rs/crates/blade/src/install.rs:1002,1058 | ok |
| d-glossary panic | Panic bypasses typed catches and unwinds normal cleanup. | C/analysis/check/expr.rs:1198; C/lowering/body/scopes.rs:548 | ok |
| d-glossary Presence | Presence has some none missing variants. | C/analysis/check/variants.rs:1133 | ok |
| d-glossary process-worker | Worker wire admits six scalars and recursive arrays/maps, excluding rat/enums. | C/analysis/check/expr.rs:2077,2093 | text fixed |
| d-glossary rebind | Local rebinding requires successor-capable type. | C/analysis/check/stmt.rs:374 | ok |
| d-glossary role | Roles contain action signatures, not ordinary fields or bodies. | C/syntax/parser/decl.rs:780,802 | ok |
| d-glossary role-reference | Role reference cannot downcast to concrete object; restricted role narrowing is possible. | C/analysis/registry.rs:3554,3648 | text fixed |
| d-glossary runtime-error | Program defects bypass typed catches and unwind cleanup. | C/analysis/check/expr.rs:1198; C/lowering/body/scopes.rs:548 | ok |
| d-glossary scope | Blocks branches and loop steps provide cleanup scopes. | C/lowering/body/scopes.rs:106,454 | ok |
| d-glossary spawn | Async spawn starts a task now; sync spawn starts process worker. | S/tasks.rs:1338; S/worker.rs:188 | ok |
| d-glossary specialization | Generic object specializations are invariant. | C/analysis/registry.rs:3554 | ok |
| d-glossary state-owner | Channel requests serialize state transitions in one task. | std/async/channel.ok:97,115; docs/OkkamaBible/examples/25-owner.ok:37,41,47 | ok |
| d-glossary std-path | std-qualified path resolves standard declaration without explicit import. | CLI/main.rs:1307; C/lowering/modules.rs:274 | ok |
| d-glossary structured-await | Await cancellation propagates only to work still owned unshared. | S/tasks.rs:765 | text fixed |
| d-glossary stub | Stub warns before launch and panics when reached. | CLI/main.rs:1357; C/syntax/parser/stmt.rs:128 | ok |
| d-glossary successor | Successor returns a new object and stages changed fields. | C/analysis/check/stmt.rs:168; C/analysis/registry.rs:2929 | ok |
| d-glossary task | Task switches also include immediate spawn and implicit scope settlement. | S/tasks.rs:1338,1702 | text fixed |
| d-glossary test | Inline tests expose the test assertion binding and run with -t. | C/syntax/parser/decl.rs:933; CLI/main.rs:1407 | ok |
| d-glossary test.case | Named subcases report individually and support filtering. | S/test_report.rs:59,97 | ok |
| d-glossary test.throws | test.throws requires the requested typed failure and returns it. | C/syntax/parser/expr.rs:540 | ok |
| d-glossary throw | Bare throw inside catch rethrows the primary typed error. | C/analysis/check/stmt.rs:624 | ok |
| d-glossary try-marks | try? converts typed throw to Maybe; try! converts it to panic. | C/syntax/parser/expr.rs:881; C/analysis/check/expr.rs:1198 | ok |
| d-glossary typestate | Roles expose state-specific sets of actions. | docs/OkkamaBible/examples/25-typestate.ok:7,12,17,23 | ok |
| d-glossary value-object | Map key objects require key-compatible fields and no destroy/caps. | C/analysis/registry.rs:619,868 | ok |
| d-glossary variadic | Last ...T parameter accepts zero or more positional values and unpacks with postfix ellipsis. | C/syntax/parser/decl.rs:561,677; C/analysis/check/call.rs:120 | ok |
| d-glossary void | void is result marker rather than a storable type. | C/syntax/parser/types.rs:40 | ok |
| d-glossary EN/RU | Compared every glossary entry by term (RU reorders entries), signatures, diagnostics and numeric restrictions; paired fixes applied. | docs/OkkamaBible/chapters/en/d-glossary.md; docs/OkkamaBible/chapters/ru/d-glossary.md | ok |
| 11-resources intro | Normal exit return last next typed failure panic and task cancellation unwind scopes. | C/lowering/body/scopes.rs:454,548; S/tasks.rs:1493 | ok |
| 11-resources 11.1 | Resource cleanup uses scopes/ownership rather than memory pressure. | S/failures.rs:2248,2313 | ok |
| 11-resources 11.2 | Ownership follows runtime object identity rather than a static borrow checker. | S/failures.rs:2313,3069 | ok |
| 11-resources 11.3 | Only reached defers register work. | C/lowering/body/scopes.rs:411 | ok |
| 11-resources 11.3 | Deferred successor results remain subject to must-use. | C/analysis/flow.rs:305,481 | ok |
| 11-resources 11.4 | Destroy is not a callable member action. | C/syntax/parser/decl.rs:312; C/analysis/check/call.rs:1620 | ok |
| 11-resources 11.4 | Owner destroy sees its intact fields before their cleanup. | S/failures.rs:2313,3277 | ok |
| 11-resources 11.5 | A let binding owns a fresh returned resource. | C/lowering/body/scopes.rs:473,496 | ok |
| 11-resources 11.5 | Freshness excludes a value retained by running task input. | S/lent.rs:645,648,653; S/failures.rs:3103 | ok |
| 11-resources 11.5 | Finished task retention depends on result borrowing and group/program retention. | S/failures.rs:3166,3170; docs/map/decisions.md:1235 | ok |
| 11-resources 11.5 | Arrays maps objects and any boxes carry contained resource identities. | S/failures.rs:3069 | ok |
| 11-resources 11.5 | Caps carry their original owner object for return/borrowing. | C/analysis/check/call.rs:1863; S/failures.rs:3069 | ok |
| 11-resources 11.5 | Successors have a distinct resource identity/lifetime. | C/analysis/registry.rs:2929; S/failures.rs:2248 | ok |
| 11-resources 11.5 | Temporary functional-source resources not kept by result close with operation scope. | C/lowering/body/scopes.rs:294,473 | ok |
| 11-resources 11.5 | Branches scope their last let; only used branch result moves out. | C/lowering/body/scopes.rs:473,496 | ok |
| 11-resources 11.5 | Inline branch-file construction uses File(path:), not nonexistent File.create. | std/fs/file.ok:139 | text fixed |
| 11-resources 11.5 role | Role-hidden resource cleanup follows concrete retained values. | S/failures.rs:3069; docs/OkkamaBible/examples/11-role-resource.ok:18,28,41 | ok |
| 11-resources 11.5 role | Account-backed Record has no resources to release, not literally no owned object. | docs/OkkamaBible/examples/11-role-resource.ok:18,28,41 | text fixed |
| 11-resources 11.5 role | Example has three vaults and twenty-two plain accounts. | docs/OkkamaBible/examples/11-role-resource.ok:18,28,41 | ok |
| 11-resources 11.6 | Returning a closure carries its captured resource into caller ownership. | C/analysis/check/call.rs:2221; S/failures.rs:3069 | ok |
| 11-resources 11.6 | Removing collection entries does not end the owning scope. | C/lowering/body/scopes.rs:454; S/failures.rs:3069 | ok |
| 11-resources 11.7 | Try body scopes close before dispatching catch. | C/lowering/body/scopes.rs:548; C/analysis/check/expr.rs:1198 | ok |
| 11-resources 11.7 | Error payload survives primary failure propagation and cannot contain a resource object. | C/analysis/registry.rs:2169; S/failures.rs:3783 | ok |
| 11-resources 11.8 | Static async-destroy ownership is rejected in non-awaiting contexts. | C/analysis/check/call.rs:1278,1308 | ok |
| 11-resources 11.8 | Role-hidden async resource released synchronously is refused at runtime. | S/failures.rs:2663,2672 | text fixed |
| 11-resources 11.8 | Synchronous borrowing without keeping a resource is allowed. | C/analysis/check/call.rs:246,1278 | ok |
| 11-resources 11.8 | A resource parent with async destroy can construct async-cleanup children in its constructor. | C/analysis/check/call.rs:1283,1288 | ok |
| 11-resources 11.9 | Await receives result resources after task-owned cleanup. | S/tasks.rs:560,626; S/failures.rs:3069 | ok |
| 11-resources 11.9 | Unawaited completed task releases task-owned temporary resources. | S/tasks.rs:560,626 | ok |
| 11-resources 11.10 | Temporary directory repeated close is idempotent and removes contents. | std/fs/temp.ok:1; docs/OkkamaBible/examples/11-closing.ok:14,22 | ok |
| 11-resources 11.11 | Rebinding keeps old resource identities until declaring scope closes. | C/analysis/check/stmt.rs:374; C/lowering/body/scopes.rs:454 | ok |
| 11-resources 11.11 | Reduce hands accumulator ownership across traversal scopes and releases replaced identities. | C/lowering/body/scopes.rs:274,294,314 | ok |
| 11-resources 11.12 | Pool example constructor gathers fresh Connections into its field. | docs/OkkamaBible/examples/11-pool.ok:13,18,25 | ok |
| 11-resources 11.12 | Pool.lend returns a borrowed connection without moving its owner. | docs/OkkamaBible/examples/11-pool.ok:13,18,25; S/failures.rs:3069 | ok |
| 11-resources 11.12 | Worker uses same scoped pool; no resource reference-count release protocol exists. | docs/OkkamaBible/examples/11-pool.ok:13,18,25 | ok |
| 11-resources 11.13 | Transaction destroy rolls back unless commit changes the explicit Atomic flag. | docs/OkkamaBible/examples/11-transaction.ok:9,16,20 | ok |
| 11-resources 11.13 | Successor commit would create a second identity and leave original uncommitted. | C/analysis/registry.rs:2929; S/failures.rs:2248 | ok |
| 11-resources 11.14 | First cleanup failure becomes primary on normal exit, later ones secondary. | C/lowering/body/scopes.rs:548,600; S/failures.rs:3790 | ok |
| 11-resources 11.14 | Catch receives primary rather than a list of secondary cleanup errors. | C/analysis/check/expr.rs:1198; S/failures.rs:3446 | ok |
| 11-resources 11.14 | Uncaught report labels Secondary cleanup failure and keeps root stack last. | S/failures.rs:3622,3625 | ok |
| 11-resources 11.15 | Infinite scope retains its resources. | C/lowering/body/scopes.rs:454 | ok |
| 11-resources 11.15 | CLI timeout interrupts through the budget stop path without cleanup. | CLI/main.rs:428; S/runtime.rs:1460 | ok |
| 11-resources 11.16 | Closed-resource errors use each domain's vocabulary rather than one universal already_closed case. | std/fs/file.ok:195; std/async/channel.ok:146 | text fixed |
| 11-resources EN/RU | Compared every paragraph in 11.1-11.16 and opening summary; first-pass verified rows were not repeated as new checks. | docs/OkkamaBible/chapters/en/11-resources.md; docs/OkkamaBible/chapters/ru/11-resources.md | ok |
| 23-cli 23.1 | tally separates stdout data stderr messages and statuses 0/1/2. | docs/OkkamaBible/examples/tally/tool.ok:89,133,136,139; docs/OkkamaBible/examples/23-tally.ok:10 | ok |
| 23-cli 23.1 | No operands selects Sources.input. | docs/OkkamaBible/examples/tally/tool.ok:126 | ok |
| 23-cli 23.1 | tally help returns usage in successful Outcome. | docs/OkkamaBible/examples/tally/tool.ok:120,121 | ok |
| 23-cli 23.2 | CliCommand declaration stores options flags operands and subcommands. | std/cli/command.ok:684,692,728 | ok |
| 23-cli 23.2 | Invocation parsing uses only supplied argument values and can be repeated. | std/cli/command.ok:763,806,1031 | ok |
| 23-cli 23.2 | Generated usage reads the command declaration and wraps lines. | std/cli/command.ok:773,1539 | ok |
| 23-cli 23.2 | Completion supports bash zsh fish. | std/cli/command.ok:1502,1639,1668 | ok |
| 23-cli 23.2 | Invocation.text returns Maybe<string>. | std/cli/command.ok:858 | ok |
| 23-cli 23.2 | Flags read as bool and repeated options as array. | std/cli/command.ok:920,982 | ok |
| 23-cli 23.3 | Disk reads files and stdin through the Sources role with deferred close. | docs/OkkamaBible/examples/tally/tool.ok:16,25,31,33 | ok |
| 23-cli 23.3 | WordCount orders descending frequency then alphabetically. | docs/OkkamaBible/examples/tally/tool.ok:41,50 | ok |
| 23-cli 23.3 | Tally.read returns successor over line/word map counts. | docs/OkkamaBible/examples/tally/tool.ok:62,69 | ok |
| 23-cli 23.3 | Tally.top builds sorts and truncates count output. | docs/OkkamaBible/examples/tally/tool.ok:82 | ok |
| 23-cli 23.3 | Outcome contains stdout lines stderr lines and exit status. | docs/OkkamaBible/examples/tally/tool.ok:89 | ok |
| 23-cli 23.3 | Tool.outcome catches exactly the three documented typed error categories. | docs/OkkamaBible/examples/tally/tool.ok:117,133,136,139 | ok |
| 23-cli 23.4 | Tool returns outcomes rather than writing output. | docs/OkkamaBible/examples/tally/tool.ok:117 | ok |
| 23-cli 23.4 | Shell writes output/error streams and returns the Outcome code. | docs/OkkamaBible/examples/23-tally.ok:10 | ok |
| 23-cli 23.4 | Ignore-case merges The/the and changes distinct count 8 to 7. | docs/OkkamaBible/examples/tally/sample.txt:1; docs/OkkamaBible/examples/tally/tool.ok:69; docs/OkkamaBible/examples/23-tally.expected:1 | ok |
| 23-cli 23.5 | Negative top is TallyError.negative_top. | docs/OkkamaBible/examples/tally/tool.ok:13,124 | ok |
| 23-cli 23.5 | CliFailure has index token message payload. | std/cli/command.ok:1357 | ok |
| 23-cli 23.5 | Misspelled options may get unique near-name suggestions after removing dashes. | std/cli/command.ok:1184,1365,1377,1401 | ok |
| 23-cli 23.5 | Suggestion threshold is length-dependent: two edits for >=6, one for >=3, zero for shorter. | std/cli/command.ok:1381,1384 | ok |
| 23-cli 23.5 | Suggestions do not make the unknown option valid. | std/cli/command.ok:1174,1177 | ok |
| 23-cli 23.5 | FileError is caught as status 1, with its domain text. | docs/OkkamaBible/examples/tally/tool.ok:139 | ok |
| 23-cli 23.5 | Panic/fault/UndeclaredCliName is not caught by Tool's selected catches. | docs/OkkamaBible/examples/tally/tool.ok:133,136,139; C/analysis/check/expr.rs:1198 | ok |
| 23-cli 23.6 | Prepared Sources implementation isolates file/input data in tests. | docs/OkkamaBible/examples/23-tally-tests.ok:7,13,18 | ok |
| 23-cli 23.6 | ProcessArguments can accept explicit byte arguments for tests. | std/cli/arguments.ok:32 | ok |
| 23-cli 23.7 | Utf8Input.content refuses initially empty input before Disk.empty branch. | std/io/stdin.ok:273,277; docs/OkkamaBible/examples/tally/tool.ok:34 | finding |
| 23-cli 23.7 | Whole reads have no automatic input-size bound; strict decoding and closing do not bound memory. | std/fs/file.ok:102; std/io/stdin.ok:273,303 | text fixed |
| 23-cli 23.7 | Utf8Input stays strict even if its Stdin byte source has lenient line decoding. | std/io/stdin.ok:244,278,63,150 | text fixed |
| 23-cli 23.7 | Lenient Stdin line reading replaces bad bytes with U+FFFD. | std/io/stdin.ok:150,400 | ok |
| 23-cli 23.7 | File and Stdin text views support Batching<string> iteration. | std/io/stdin.ok:53,81; std/fs/file.ok:108 | ok |
| 23-cli 23.7 | Matcher is immutable decision state; Filter prints and rebinds its successor. | docs/OkkamaBible/examples/23-filter.ok:19,24,29,40 | ok |
| 23-cli 23.7 | Filter status is 0 for a match and 1 otherwise. | docs/OkkamaBible/examples/23-filter.ok:19,24,29,40 | ok |
| 23-cli 23.8 | Automatic policy disables color for pipe/nonempty NO_COLOR; always can override. | std/terminal/capability.ok:109,110,113 | text fixed |
| 23-cli 23.8 | TERM COLORTERM native depth and policy select color depth. | std/terminal/capability.ok:103,119,120 | ok |
| 23-cli 23.8 | Json/JsonField produce escaped JSON rather than manual string concatenation. | std/json.ok:71,113 | ok |
| 23-cli 23.9 | planned reads before/after lines without modifying the file. | docs/OkkamaBible/examples/23-rewrite.ok:32,36 | ok |
| 23-cli 23.9 | applied writes sibling then atomically moves over original. | docs/OkkamaBible/examples/23-rewrite.ok:41,46; std/fs/entry.ok:84,87 | ok |
| 23-cli 23.9 | TemporaryFile close removes the unpreserved temporary. | std/fs/temp.ok:70,126 | ok |
| 23-cli 23.9 | TemporaryDirectory is created under the explicit parent and close removes contents. | docs/OkkamaBible/examples/23-rewrite.ok:53,54; std/fs/temp.ok:1 | ok |
| 23-cli 23.9 | File.text.replace uses temporary sync rename and directory sync. | std/fs/file.ok:491,497,498; std/fs/temp.ok:202,213,214,220 | ok |
| 23-cli 23.9 | Interruption takes INT/TERM and check throws Interrupted at chosen safe points. | std/os/signal.ok:117,132,135 | ok |
| 23-cli 23.9 | Inline interruption sketch must use Tidy's actual zero-arg constructor and planned/applied signatures. | Own release check interruption-sketch.ok: exit 0, no output; docs/OkkamaBible/examples/23-rewrite.ok:29,32,41 | text fixed |
| 23-cli 23.9 | Signal status is 128+signal number, 130 for SIGINT. | std/os/signal.ok:150,156 | ok |
| 23-cli 23.9 | First taken signal restores previous signal actions for a second signal. | std/os/signal.ok:28; R/native/signal.rs:1 | ok |
| 23-cli 23.10 | Environment() copies a run host-session snapshot, not a fresh OS environment query at each construction. | R/host.rs:26,117; std/os/environment.ok:50 | text fixed |
| 23-cli 23.10 | Explicit Environment values omit host variables. | std/os/environment.ok:60 | ok |
| 23-cli 23.10 | Settings example checks command line then environment then default. | docs/OkkamaBible/examples/23-settings.ok:17,19 | ok |
| 23-cli 23.10 | Malformed environment int throws InvalidEnvironmentValue. | std/os/environment.ok:79 | ok |
| 23-cli 23.10 | Invocation.settings exposes values keyed by explicit/default SettingKey. | std/cli/command.ok:79,849 | ok |
| 23-cli 23.10 | LayeredSettings overlays later layers over earlier. | std/config/source.ok:277,284 | ok |
| 23-cli 23.11 | Parent commands contain child CliCommands and share declared root options. | std/cli/command.ok:692,926 | ok |
| 23-cli 23.11 | call.command returns the selected declared object. | std/cli/command.ok:837 | ok |
| 23-cli 23.11 | Empty branch without a flag requires child command. | std/cli/command.ok:1071,1072 | ok |
| 23-cli 23.11 | Unknown child command is CliFailure. | std/cli/command.ok:1270,1282 | ok |
| 23-cli 23.11 | call.path includes root and selected child names. | std/cli/command.ok:842,1040 | ok |
| 23-cli 23.12 | run passes arguments after source to the program; build emits bytecode and exec runs it. | CLI/main.rs:87,257,1407 | ok |
| 23-cli 23.13 | Tally successor rebuilds its line/count state each line; whole input remains held for current example. | docs/OkkamaBible/examples/tally/tool.ok:69,126,128 | ok |
| 23-cli EN/RU | Compared every section 23.1-23.13, inline sketches, errors, flags and numbers; first-pass argument/sidecar/width checks excluded. | docs/OkkamaBible/chapters/en/23-cli.md; docs/OkkamaBible/chapters/ru/23-cli.md | ok |
| a-grammar A.1 whitespace | Outside literals/comments, whitespace is space tab CR LF and non-ASCII is rejected. | C/syntax/lexer/mod.rs:218,221,368 | ok |
| a-grammar A.1 comments | Line comments end at LF. | C/syntax/lexer/mod.rs:387 | ok |
| a-grammar A.1 comments | Block comments close at first */ and do not nest. | C/syntax/lexer/mod.rs:395,396 | ok |
| a-grammar A.1 words | Identifier characters are ASCII letters digits underscore, with a nondigit start. | C/syntax/lexer/mod.rs:774,775 | ok |
| a-grammar A.1 words | Objects roles enums type parameters and constructor names start uppercase. | C/syntax/parser/mod.rs:646; C/syntax/parser/types.rs:172 | ok |
| a-grammar A.1 words | Fields parameters aliases module parts and enum cases use lower-case/underscore names. | C/syntax/parser/mod.rs:633,656; first-pass F2 remains an exception finding | ok |
| a-grammar A.1 caps | Grammar's uppercase cap-name restriction is not enforced by release. | Own release check lower-cap.ok: exit 0; C/syntax/parser/decl.rs:729; B-F4 | finding |
| a-grammar A.1 binding | Let/for/catch/const/cap-field names use unrestricted identifier case. | C/syntax/parser/mod.rs:623; C/syntax/parser/decl.rs:749; first-pass F1 concerns rebind separately | ok |
| a-grammar A.1 keywords | Member/action names accept active keyword-shaped words. | C/syntax/parser/mod.rs:585,667,678 | ok |
| a-grammar A.1 withers | with and with_* action names are refused at declarations and member uses. | C/syntax/parser/mod.rs:571,573,669,680 | ok |
| a-grammar A.1 generic-lookahead | Generic expression names must contain lowercase and be type-shaped. | C/syntax/parser/expr.rs:1257 | ok |
| a-grammar A.1 generic-lookahead | A closing shift fragment does not turn comparison into a generic expression. | C/syntax/parser/expr.rs:763; C/syntax/parser/mod.rs:505 | ok |
| a-grammar A.1 keywords | Listed active keyword spellings match TokenKind.keyword. | C/syntax/token.rs:160 | ok |
| a-grammar A.1 contextual hidden | hidden modifies module declarations or object actions. | C/syntax/parser/decl.rs:38,283 | ok |
| a-grammar A.1 contextual cap | cap is contextual when followed by another identifier. | C/syntax/parser/decl.rs:143 | ok |
| a-grammar A.1 contextual once | once directly precedes let. | C/syntax/parser/stmt.rs:63 | ok |
| a-grammar A.1 contextual void | void is a result marker. | C/syntax/parser/types.rs:14,40 | ok |
| a-grammar A.1 contextual main | Only main is permitted at module action scope. | C/syntax/parser/decl.rs:121 | ok |
| a-grammar A.1 contextual remainder | _ denotes match remainder except when guarded. | C/syntax/parser/stmt.rs:465,479 | ok |
| a-grammar A.1 foreign types | class struct interface trait protocol receive dedicated type-declaration errors. | C/syntax/parser/decl.rs:38 | ok |
| a-grammar A.1 foreign inheritance | extends inherits implements after object header receive dedicated errors. | C/syntax/parser/decl.rs:232 | ok |
| a-grammar A.1 foreign members | static/view object forms receive dedicated errors. | C/syntax/parser/decl.rs:312 | ok |
| a-grammar A.1 foreign statements | while until do and compound assignment/increment receive guidance. | C/syntax/parser/stmt.rs:261,644; C/syntax/parser/expr.rs:823 | ok |
| a-grammar A.1 null | null/nil/none reserved value diagnostic matches. | C/syntax/parser/mod.rs:542; C/syntax/token.rs:204; first-pass F2 not repeated | ok |
| a-grammar A.1 inheritance words | isa/super diagnostic matches. | C/syntax/parser/mod.rs:542 | ok |
| a-grammar A.1 reserved words | abstract/protected/with/finally reserved diagnostic matches. | C/syntax/parser/mod.rs:542; C/syntax/parser/stmt.rs:320 | ok |
| a-grammar A.1 question | Single ? optional marker diagnostic matches. | C/syntax/parser/mod.rs:542 | ok |
| a-grammar A.1 choice | ??/!! removed-selection diagnostic matches. | C/syntax/parser/mod.rs:548 | ok |
| a-grammar A.1 chaining | ?. optional-chain diagnostic matches. | C/syntax/parser/mod.rs:542 | ok |
| a-grammar A.1 exponent | ** exponent diagnostic matches. | C/syntax/parser/mod.rs:542 | ok |
| a-grammar A.1 none-member | Maybe.none uses an allowed member-name exception. | C/syntax/parser/mod.rs:678 | ok |
| a-grammar A.1 integers | Decimal binary and hexadecimal digits retain exact unbounded integer representation. | C/syntax/lexer/mod.rs:409,499; C/syntax/token.rs:1 | ok |
| a-grammar A.1 underscores | Numeric separators occur only between valid digits. | C/syntax/lexer/mod.rs:484,490,499 | ok |
| a-grammar A.1 floats | Fraction requires a digit after dot; exponent admits optional sign and digit sequence. | C/syntax/lexer/mod.rs:423,435 | ok |
| a-grammar A.1 strings | Quoted strings permit newlines and preserve them. | C/syntax/lexer/mod.rs:571 | ok |
| a-grammar A.1 raw | Triple-backtick strings do not decode escapes and close at first triple fence. | C/syntax/lexer/mod.rs:743 | ok |
| a-grammar A.1 endl | endl token is exactly the newline string. | C/syntax/lexer/mod.rs:779 | ok |
| a-grammar A.1 chars | Char literal must hold one scalar and cannot contain literal newline. | C/syntax/lexer/mod.rs:649 | ok |
| a-grammar A.1 escapes | Escapes n r t backslash and own quote are supported, opposite quote is not an escape. | C/syntax/lexer/mod.rs:797,798 | ok |
| a-grammar A.1 unicode | Unicode escape accepts 1..6 hex digits and requires a Unicode scalar. | C/syntax/lexer/mod.rs:725,726,740 | ok |
| a-grammar A.1 octal | 0o17 is refused with octal-not-supported explanation. | C/syntax/lexer/mod.rs:537,555 | ok |
| a-grammar A.1 zero | There is no backslash-zero escape. | C/syntax/lexer/mod.rs:797 | ok |
| a-grammar A.1 punctuation | Operator/token inventory and longest matches agree with lexer. | C/syntax/lexer/mod.rs:218; C/syntax/token.rs:28 | ok |
| a-grammar A.1 greater | Type parser splits >> >>> >= while closing generic arguments. | C/syntax/parser/mod.rs:469 | ok |
| a-grammar A.1 hash | # survives for removed action-directive diagnostics. | C/syntax/parser/decl.rs:506 | ok |
| a-grammar A.2 module | Program begins with module name and optional version. | C/syntax/parser/mod.rs:302,312 | ok |
| a-grammar A.2 version | Version spelling is vMAJOR.MINOR.PATCH. | C/syntax/parser/mod.rs:332 | ok |
| a-grammar A.2 imports | Imports have string path optional alias and take names, followed by semicolon. | C/syntax/parser/mod.rs:365,369,373,378 | ok |
| a-grammar A.2 ordering | Imports follow module declaration and precede module items. | C/syntax/parser/mod.rs:282 | ok |
| a-grammar A.2 module-segment | Module segments may be lower-case keyword-shaped words. | C/syntax/parser/mod.rs:654,656 | ok |
| a-grammar A.2 module-items | Public/hidden object role enum const, external cap, test, native and main are module items. | C/syntax/parser/decl.rs:38 | ok |
| a-grammar A.2 const | Const allows optional annotation and expression initializer. | C/syntax/parser/decl.rs:849 | ok |
| a-grammar A.2 main | Module action other than main or main with parameters is refused. | C/syntax/parser/decl.rs:121,125 | ok |
| a-grammar A.2 main-result | Checker requires main result int. | C/analysis/registry.rs:2494 | ok |
| a-grammar A.2 no-main | Library check allows no main; run rejects before launch. | CLI/main.rs:1357; C/analysis/registry.rs:2494 | ok |
| a-grammar A.2 object | Object header supports generics/does and no constructor parameters. | C/syntax/parser/decl.rs:232,235 | ok |
| a-grammar A.2 members | Object members include fields constructors actions hidden actions caps destroy and tests. | C/syntax/parser/decl.rs:312 | ok |
| a-grammar A.2 hidden | Hidden modifier cannot apply to constructor/field/cap/destroy/test. | C/syntax/parser/decl.rs:288 | ok |
| a-grammar A.2 keyword-action | hidden( and has( are action names rather than modifiers/field declarations. | C/syntax/parser/decl.rs:283,312 | ok |
| a-grammar A.2 constructor | Constructor full/empty/shorthand forms and trailing shorthand comma are parsed. | C/syntax/parser/decl.rs:420,461,481 | ok |
| a-grammar A.2 constructor-name | Constructor name must match enclosing object. | C/syntax/parser/decl.rs:420 | ok |
| a-grammar A.2 shorthand | Typed parameters cannot mix with :field shorthand. | C/syntax/parser/decl.rs:461,472 | ok |
| a-grammar A.2 overload | Overload identity ignores parameter names/result but includes parameter types/arity/variadic shape. | C/analysis/registry.rs:2965,3867 | ok |
| a-grammar A.2 reserved-types | Six system names are unavailable to user type declarations/parameters. | C/analysis/registry.rs:1123,3943,3948,3949 | ok |
| a-grammar A.2 action | Action declaration requires explicit result after is. | C/syntax/parser/decl.rs:506 | ok |
| a-grammar A.2 successor | ^T is an action-result form. | C/syntax/parser/types.rs:14 | ok |
| a-grammar A.2 parameters | Multiple grouped names share one type; only final name gets default. | C/syntax/parser/decl.rs:625,644,652 | ok |
| a-grammar A.2 variadic | At most one variadic parameter, last, without a default. | C/syntax/parser/decl.rs:561,677; C/analysis/registry.rs:2590 | ok |
| a-grammar A.2 grouped-variadic | A grouped-name parameter cannot be variadic. | C/syntax/parser/decl.rs:635 | ok |
| a-grammar A.2 defaults | Role and enum payload defaults are refused by checker. | C/analysis/registry.rs:2558,2571 | ok |
| a-grammar A.2 defaults | Native parameter defaults are refused by parser. | C/syntax/parser/decl.rs:561 | ok |
| a-grammar A.2 defaults | Variadic action cannot have defaults on any parameter. | C/analysis/registry.rs:2574,2575 | ok |
| a-grammar A.2 cap-fields | Computed cap fields take a type and body without parameters or successor marker. | C/syntax/parser/decl.rs:749,761 | ok |
| a-grammar A.2 external-cap | External cap syntax names owner and cap; Owner::field reads the owner's private field. | C/syntax/parser/decl.rs:715; C/syntax/parser/expr.rs:422 | ok |
| a-grammar A.2 cap-casing | Both cap productions demand TYPE_NAME while parser accepts general names. | C/syntax/parser/decl.rs:729; B-F4 | finding |
| a-grammar A.2 roles | Roles admit signatures fake and tests. | C/syntax/parser/decl.rs:777,802,812 | ok |
| a-grammar A.2 role-bounds | Bounds on role parameters are refused with documented message. | C/syntax/parser/decl.rs:781 | ok |
| a-grammar A.2 fake | Fake uses object-member parser without constructor name check; caps are refused. | C/syntax/parser/decl.rs:830; C/analysis/registry.rs:2817 | ok |
| a-grammar A.2 enums | Enum syntax permits optional generic params and is Error marker. | C/syntax/parser/decl.rs:870,880 | ok |
| a-grammar A.2 enum-bounds | Bounds on enum parameters are syntax errors. | C/syntax/parser/decl.rs:874 | ok |
| a-grammar A.2 enum-case | Uppercase case name is a syntax error; payload uses parameter-list syntax. | C/syntax/parser/decl.rs:891 | ok |
| a-grammar A.2 empty-enum | Empty enum parses then checker refuses it with quoted diagnostic. | C/analysis/registry.rs:1255 | ok |
| a-grammar A.2 error-enum | Error enum cannot be generic or implement another role. | C/analysis/registry.rs:1240,2169 | ok |
| a-grammar A.2 tests | Tests may occur at module/object/role scope. | C/syntax/parser/decl.rs:38,312,802 | ok |
| a-grammar A.2 production | Production parsing skips test and fake bodies by balanced braces. | C/syntax/parser/decl.rs:830,954,957 | ok |
| a-grammar A.2 native | Natives occur only at module scope, with no body/default/variadic parameters. | C/syntax/parser/decl.rs:157,169,190,561 | ok |
| a-grammar A.2 native-object | Native object is bodyless and nongeneric. | C/syntax/parser/decl.rs:208,212 | ok |
| a-grammar A.2 generic | Generic parameter lists allow a trailing comma and one optional bound. | C/syntax/parser/types.rs:158,195 | ok |
| a-grammar A.2 generic-name | Parameter may not repeat or shadow the declared type name. | C/syntax/parser/types.rs:177,186 | ok |
| a-grammar A.3 block | Block syntax is a list of statements; nested blocks are statements. | C/syntax/parser/stmt.rs:13,63 | ok |
| a-grammar A.3 semicolons | Final expression/compact-if/stub may omit semicolon; compound statements permit one optional semicolon. | C/syntax/parser/stmt.rs:63,94,128,261 | ok |
| a-grammar A.3 let | Let declaration uses binding name optional type initializer and mandatory semicolon. | C/syntax/parser/stmt.rs:294 | ok |
| a-grammar A.3 once | Once let is allowed only directly in an object action body. | C/analysis/check/stmt.rs:827,831 | ok |
| a-grammar A.3 binds | Field/local bind, self field bind and successor bind have distinct syntax. | C/syntax/parser/stmt.rs:194,229,252 | ok |
| a-grammar A.3 member-bind | Assignment to other.field is refused with the documented message. | C/syntax/parser/stmt.rs:282 | ok |
| a-grammar A.3 if | Block and compact if forms cannot mix; compact branches are expressions. | C/syntax/parser/expr.rs:1116,1150,1168 | ok |
| a-grammar A.3 fallback | Fallback inside compact branch requires grouping. | C/syntax/parser/expr.rs:1116,1150 | ok |
| a-grammar A.3 remainder | Match has at most one final remainder, and else takes a block. | C/syntax/parser/stmt.rs:465,479,512 | ok |
| a-grammar A.3 guards | One guard applies to all patterns of the arm; guarded _ is not remainder. | C/syntax/parser/stmt.rs:465; C/analysis/check/variants.rs:681 | ok |
| a-grammar A.3 guard-await | Match guard cannot await. | C/analysis/check/variants.rs:314,318 | ok |
| a-grammar A.3 payload | Payload patterns allow int/string/char/bool literals, nested cases or bindings, but not float/range. | C/analysis/check/variants.rs:507,520 | ok |
| a-grammar A.3 for | Source-top arrow belongs to for; functional source needs grouping. | C/syntax/parser/stmt.rs:555; C/syntax/parser/mod.rs:109 | ok |
| a-grammar A.3 source | Source-less for is rejected with use-loop guidance. | C/syntax/parser/stmt.rs:562 | ok |
| a-grammar A.3 batch-binding | Bracketed for binding x[64] is syntax error. | C/syntax/parser/stmt.rs:585 | ok |
| a-grammar A.3 loop | loop has a block and last may carry its result. | C/syntax/parser/stmt.rs:618,629 | ok |
| a-grammar A.3 next | next can have postfix condition but never a result. | C/syntax/parser/stmt.rs:598 | ok |
| a-grammar A.3 exits | Return/throw/last allow optional value and postfix condition. | C/syntax/parser/stmt.rs:145,153,168,618 | ok |
| a-grammar A.3 confirm | confirm accepts only throw or panic after else. | C/syntax/parser/stmt.rs:392,406 | ok |
| a-grammar A.3 confirm-index | Ungrouped index else belongs to confirm; grouping permits indexed fallback. | C/syntax/parser/expr.rs:422; C/syntax/parser/stmt.rs:392 | ok |
| a-grammar A.3 panic | Bare panic; is refused with rethrow guidance. | C/syntax/parser/expr.rs:374 | ok |
| a-grammar A.3 stub | Ellipsis is a standalone stub statement, not an expression value. | C/syntax/parser/stmt.rs:128; C/syntax/parser/expr.rs:723 | ok |
| a-grammar A.3 catches | try needs at least one catch; catch binding needs is and accepts a type list. | C/syntax/parser/stmt.rs:310,313,333,340 | ok |
| a-grammar A.3 catch-pattern | Catch alternatives are patterns without guards. | C/syntax/parser/stmt.rs:333,379 | ok |
| a-grammar A.3 finally | finally is refused with its dedicated message. | C/syntax/parser/stmt.rs:320 | ok |
| a-grammar A.4 fallback | Fallback is loosest and right side is a whole expression; else before brace/colon is excluded. | C/syntax/parser/expr.rs:45,74 | ok |
| a-grammar A.4 associativity | Binary levels are left-associative, ranges do not chain. | C/syntax/parser/expr.rs:239,276 | ok |
| a-grammar A.4 precedence-or | Logical or is weaker than and. | C/syntax/parser/expr.rs:1210,1211 | ok |
| a-grammar A.4 precedence-write | Stream write is weaker than equality and stronger than logical and. | C/syntax/parser/expr.rs:1211,1212,1213 | ok |
| a-grammar A.4 precedence-range | Range is between equality and comparison. | C/syntax/parser/expr.rs:1213,1215,1222 | ok |
| a-grammar A.4 precedence-bits | Comparison is weaker than bit-or xor and bit-and. | C/syntax/parser/expr.rs:1222,1231,1232,1233 | ok |
| a-grammar A.4 precedence-math | Shifts are weaker than addition, which is weaker than multiplication. | C/syntax/parser/expr.rs:1234,1242,1245 | ok |
| a-grammar A.4 prefix | Await/not/minus/bit-not bind more tightly than binary operations. | C/syntax/parser/expr.rs:286 | ok |
| a-grammar A.4 panic | panic consumes an expression as stated by its unary production. | C/syntax/parser/expr.rs:374 | ok |
| a-grammar A.4 postfix | Call/member/cap/index/unpack/functional suffixes bind tightly. | C/syntax/parser/expr.rs:422 | ok |
| a-grammar A.4 arguments | Calls allow optional named arguments and a trailing comma. | C/syntax/parser/expr.rs:660,675 | ok |
| a-grammar A.4 try-marks | try? and try! require adjacency and stop before fallback. | C/syntax/parser/expr.rs:875,881 | ok |
| a-grammar A.4 primary | Literal self name grouping anonymous action collections casts and compound expressions are primary forms. | C/syntax/parser/expr.rs:723 | ok |
| a-grammar A.4 specialization | Generic type expression cannot itself be called as an object constructor value. | C/analysis/check/expr.rs:132 | ok |
| a-grammar A.4 anonymous | Anonymous parameter groups have no defaults/variadic or trailing comma. | C/syntax/parser/expr.rs:951,968,980,990 | ok |
| a-grammar A.4 async-anonymous | Async anonymous actions are syntax errors. | C/syntax/parser/expr.rs:757 | ok |
| a-grammar A.4 successor-anonymous | Anonymous successor result is a syntax error. | C/syntax/parser/expr.rs:1002 | ok |
| a-grammar A.4 literals | Array/map literals distinguish first comma/colon and allow a trailing comma. | C/syntax/parser/expr.rs:1021 | ok |
| a-grammar A.4 range-spread | Range values in array literals expand into their integers. | C/analysis/check/expr.rs:1484 | ok |
| a-grammar A.4 casts | Scalar casts parse as calls; array casts use @int/@float/@byte/@string. | C/syntax/parser/expr.rs:933; C/analysis/check/call.rs:752 | ok |
| a-grammar A.4 if-value | If expression needs an else branch. | C/syntax/parser/expr.rs:1083 | ok |
| a-grammar A.4 functional | Only map filter any all find reduce accept functional suffix. | C/syntax/parser/expr.rs:103,145 | ok |
| a-grammar A.4 functional-args | First five functional operations take no call arguments; reduce takes exactly one. | C/syntax/parser/expr.rs:174,189 | ok |
| a-grammar A.4 functional-named | Functional call named arguments are refused. | C/syntax/parser/expr.rs:164 | ok |
| a-grammar A.4 unpack | Unpack is allowed in let/field/for/call-vararg/array-cast contexts, not array literal. | C/analysis/check/expr.rs:246 | ok |
| a-grammar A.4 spawn | Spawn operand must be a call; spawn( is a call-shaped action name. | C/syntax/parser/expr.rs:331,341 | ok |
| a-grammar A.4 test-helpers | test.throws(type) block and test.case(expression) block have special parser forms. | C/syntax/parser/expr.rs:540,586 | ok |
| a-grammar A.5 collections | Array/map type prefixes recursively take element/key/value types. | C/syntax/parser/types.rs:47,55 | ok |
| a-grammar A.5 action-type | Sync/async action type parameters have no names or trailing comma and explicit result. | C/syntax/parser/types.rs:80,88 | ok |
| a-grammar A.5 named | Named types admit namespace/generic/cap selection. | C/syntax/parser/types.rs:119 | ok |
| a-grammar A.5 successor | ^T belongs only to declaration result syntax. | C/syntax/parser/types.rs:14,38 | ok |
| a-grammar A.5 void | void is not a standalone storable type. | C/syntax/parser/types.rs:40 | ok |
| a-grammar A.5 arguments | Type argument list has no trailing comma. | C/syntax/parser/types.rs:119 | ok |
| a-grammar A.5 builtin | Builtin scalar names and Future/Maybe/Presence resolve in checker. | C/analysis/registry.rs:1684,1775 | ok |
| a-grammar A.5 bounds | Bounds belong to generic parameter declarations. | C/syntax/parser/types.rs:158,195 | ok |
| a-grammar EN/RU | Compared every paragraph and every EBNF/table row in A.1-A.5; first-pass eight claims excluded; cap casing remains B-F4. | docs/OkkamaBible/chapters/en/a-grammar.md; docs/OkkamaBible/chapters/ru/a-grammar.md | ok |
| 19-modules 19.7 manifest | Optional package manifest name must agree with dependency key. | okkama-rs/crates/blade/src/install.rs:847,849 | ok |
| 19-modules 19.7 manifest | Optional package manifest version must agree with selected tag version. | okkama-rs/crates/blade/src/install.rs:855,857 | ok |
| 19-modules 19.7 add | Omitting minimum selects newest available vX.Y.Z tag. | okkama-rs/crates/blade/src/install.rs:370,374 | ok |
| 19-modules 19.7 local | Local dependency version comes from its manifest. | okkama-rs/crates/blade/src/install.rs:714,717 | ok |
| 19-modules 19.7 local | Local source lock identifier is path+ with project-relative path. | okkama-rs/crates/blade/src/install.rs:50,88,103 | ok |
| 19-modules 19.7 local | Sync recopies changed local files but refuses changed local version until update. | okkama-rs/crates/blade/src/install.rs:235,238,268 | ok |
| 19-modules 19.7 local | Local-file refresh reports files changed. | okkama-rs/crates/blade/src/install.rs:1718 | ok |
| 19-modules 19.7 imports | Package imports require a dependency of the importing package, not a merely transitive dependency. | CLI/main.rs:1206,1217 | ok |
| 19-modules 19.7 lock | Lock stores source version commit and checksum. | okkama-rs/crates/blade/src/lock.rs:29,33,107 | ok |
| 19-modules 19.7 lock | Manifest minima alone do not pin selected commits and file bytes; lock provides reproducibility. | okkama-rs/crates/blade/src/install.rs:515,774,874 | text fixed |
| 19-modules 19.7 sync | Existing locked correct package files are retained without fetching. | okkama-rs/crates/blade/src/install.rs:249,252 | ok |
| 19-modules 19.7 sync | Missing git package is fetched by locked commit. | okkama-rs/crates/blade/src/install.rs:774,793,797 | ok |
| 19-modules 19.7 sync | Locked git checksum is verified after fetching. | okkama-rs/crates/blade/src/install.rs:870,874 | ok |
| 19-modules 19.7 sync | Existing manifest/lock disagreement aborts before commit and names update command. | okkama-rs/crates/blade/src/install.rs:199,210,212,335 | ok |
| 19-modules 19.7 sync | Sync without a lock resolves the initial installation and writes a lock. | okkama-rs/crates/blade/src/install.rs:190,191 | text fixed |
| 19-modules 19.7 update | Named update retains other versions as floors unless forced upward by requirements. | okkama-rs/crates/blade/src/install.rs:406,657 | ok |
| 19-modules 19.7 tag | Locked packages stop on a moved tag unless explicitly unlocked by update. | okkama-rs/crates/blade/src/install.rs:668,678,746 | ok |
| 19-modules 19.7 reports | Moved tag reports both abbreviated commits. | okkama-rs/crates/blade/src/install.rs:1694,1713 | ok |
| 19-modules 19.7 reports | A lock-only change adds in blade.lock. | okkama-rs/crates/blade/src/install.rs:1680 | ok |
| 19-modules 19.7 reports | Up-to-date means no installed or lock entries changed. | okkama-rs/crates/blade/src/install.rs:1646,1652 | ok |
| 19-modules 19.7 local edits | Installed baseline is pkg/.blade-installed. | okkama-rs/crates/blade/src/install.rs:1195,1273 | ok |
| 19-modules 19.7 local edits | Replacing/removing a modified package stops before changing files. | okkama-rs/crates/blade/src/install.rs:1340,1353,1412 | ok |
| 19-modules 19.7 local edits | Unknown pkg entries are refused rather than deleted. | okkama-rs/crates/blade/src/install.rs:1304,1313 | ok |
| 19-modules 19.7 local edits | OS metadata such as .DS_Store and Thumbs.db is excluded. | okkama-rs/crates/blade/src/install.rs:1151,1153 | ok |
| 19-modules 19.7 transaction | Packages stage in pkg.blade-new before commit; interrupted transactions recover on next operation. | okkama-rs/crates/blade/src/install.rs:1183,1191,1450,1515,1570 | ok |
| 19-modules 19.7 limits | Blade has no registry/workspace/tree/why/profile/feature/conditional-dependency commands or manifest fields. | okkama-rs/crates/blade/src/lib.rs:34; okkama-rs/crates/blade/src/manifest.rs:98 | ok |
| 19-modules 19.8 | Imports and semantic constraints resolve before program execution. | CLI/main.rs:1357; C/lowering/modules.rs:190 | ok |
| 19-modules 19.7 supervisor | All app builds/prepare operations precede starting supervisor commands. | okkama-rs/crates/blade/src/project.rs:578,581 | ok |
| 19-modules 19.7 diagnostics | Local edit and manifest mismatch report vocabulary matches the book. | okkama-rs/crates/blade/src/install.rs:335,1412 | ok |
| 22-stdlib 22.2 | Json.get and list return nested Json and @Json. | std/json.ok:332,394 | ok |
| 22-stdlib 22.2 | Constructed Json preserves member order and string/pretty choose compact/indented text. | std/json.ok:71,431 | ok |
| 22-stdlib 22.3 process | Captured output exposes strict text and exact byte caps. | std/os/command_capture.ok:157,168 | ok |
| 22-stdlib 22.3 time | Instant.string emits RFC3339 UTC text. | std/time/clock.ok:42 | ok |
| 22-stdlib 22.3 date | Date.days_until computes signed day difference. | std/time/date.ok:142 | ok |
| 22-stdlib 22.3 sorted | Sorted orders on first question via once. | std/collections/ordering.ok:86 | ok |
| 22-stdlib 22.4 shortcut | HttpClient.get delegates to response with Request(url:). | std/http/client.ok:178,179 | ok |
| 22-stdlib 22.4 command | Invocation.int returns Maybe<int>. | std/cli/command.ok:869 | ok |
| 22-stdlib 22.4 iteration | JSON member names are iterable; each is not a functional operation. | std/json.ok:332; C/syntax/parser/expr.rs:114 | ok |
| 22-stdlib 22.4 answer-names | DaysBetween.count names signed day count. | std/time/date.ok:203 | ok |
| 22-stdlib 22.4 answer-names | Crc32.checksum names CRC32 output. | std/checksum/crc.ok:52 | ok |
| 22-stdlib 22.4 answer-names | FileEncoding.supported is an internal predicate over canonical encodings. | std/fs/file.ok:548,555 | ok |
| 22-stdlib 22.5 names | No public object name includes Manager Helper or Util. | Full anchored public-object name scan over std: zero matches | ok |
| 22-stdlib 22.6 clocks | Logger delegates timestamps to defaulted NamedLogging; injected alternative is NamedLogging(clock:). | std/logging/logger.ok:47; std/logging/named.ok:67; owner decision docs/map/decisions.md:114 | ok |
| 22-stdlib 22.7 file-error | Non-would_block lock failure maps through FileFailure with path. | std/fs/file.ok:175,179 | ok |
| 22-stdlib 22.8 examples | Task examples and expected-output checker paths exist. | examples/check.py:1; examples/README.md:1 | ok |
| 22-stdlib 22.9 count | Release std contains 506 .ok modules. | Full recursive std/*.ok inventory: 506 | ok |
| 22-stdlib 22.11 write | Stream write chain calls sequential writes and propagates first failure. | C/analysis/check/expr.rs:1886; std/io/stream.ok:12,18 | ok |
| 22-stdlib 22.11 read | File text content/lines/batch and ClientResponse text/bytes/json/reading offer whole/piece reads. | std/fs/file.ok:102,108; std/http/exchange.ok:140,216,221,232,248 | ok |
| 22-stdlib 22.12 comments | Source comments are collected and rendered into name version synopsis API and errors. | C/doc/mod.rs:658; C/doc/render.rs:169,180,183,209 | ok |
| 22-stdlib 22.12 defaults | Signature rendering retains default expressions. | C/doc/render.rs:341; C/doc/mod.rs:1 | ok |
| 22-stdlib 22.17 MIME | Parameter values preserve their case while names/type/subtype normalize. | std/mime/media_type.ok:25,34,39 | ok |
| 22-stdlib 22.17 host | HostName exposes Unicode and ASCII IDNA forms. | std/net/endpoint.ok:16 | ok |
| 22-stdlib 22.17 logs | LogWriting requires async drain and synchronous write/enabled. | std/logging/write.ok:20,22,24,27 | ok |
| 22-stdlib EN/RU | Compared all sections 22.1-22.17 including reader matrix and all family subsections, names errors limits and examples; B-F2 remains open. | docs/OkkamaBible/chapters/en/22-stdlib.md; docs/OkkamaBible/chapters/ru/22-stdlib.md | ok |
| 04-types 4.7 | Ordinary object structural equality has runtime-held state exceptions such as Atomic. | S/ops.rs:1174,1185; std/async/atomic.ok:10 | text fixed |
| 04-types 4.7 | Action and Future equality is identity rather than universal structural equality. | C/analysis/check/comparable.rs:80; S/ops.rs:1204 | text fixed |
| 04-types 4.6 | any also admits enums and inferred range values. | Own release check any-enum-range.ok: exit 0, no output; C/analysis/registry.rs:3585 | ok |
| 04-types 4.12 | Field annotations may infer but action parameters/results stay explicit. | C/syntax/parser/decl.rs:393,506 | ok |
| 18-closures 18.7 | Waiting behavior can be passed as a bound named async action as well as through a role. | C/analysis/check/call.rs:2097,991 | text fixed |
| 18-closures 18.7 | Suspension also includes declared async destroy and implicit scope settlement. | S/tasks.rs:1702,1758 | text fixed |
| 20-async 20.16 | Await settlement guarantee concerns work still owned unshared. | S/tasks.rs:765,785 | text fixed |

## Chapter totals

Counts are claim occurrences in their chapter/section, not unique propositions across the book. The separate parity row covers the complete EN/RU section reading. `text fixed` counts corrected claim rows, not edit hunks. Findings may occupy more than one row. First-pass rows and historical/motivational prose are excluded.

| Chapter | Claims | ok | text fixed | finding | EN/RU |
|---|---:|---:|---:|---:|---:|
| 04-types | 53 | 46 | 7 | 0 | 1 |
| 11-resources | 43 | 39 | 4 | 0 | 1 |
| 17-generics | 69 | 62 | 7 | 0 | 1 |
| 18-closures | 52 | 45 | 6 | 1 | 1 |
| 19-modules | 109 | 98 | 11 | 0 | 1 |
| 20-async | 118 | 103 | 15 | 0 | 1 |
| 21-processes | 91 | 79 | 12 | 0 | 1 |
| 22-stdlib | 139 | 110 | 27 | 2 | 1 |
| 23-cli | 59 | 53 | 5 | 1 | 1 |
| 24-web | 74 | 67 | 7 | 0 | 1 |
| 25-patterns | 64 | 57 | 7 | 0 | 1 |
| 26-among-languages | 43 | 34 | 9 | 0 | 1 |
| 27-road-ahead | 47 | 46 | 1 | 0 | 1 |
| a-grammar | 149 | 147 | 0 | 2 | 1 |
| d-glossary | 80 | 71 | 9 | 0 | 1 |
| **Total** | **1190** | **1057** | **127** | **6** | **15** |

All assigned chapters are accounted for. Unresolved findings are B-F1 through B-F4 above; the runtime sandbox limitation remains explicit. `build.py --check` belongs to the coordinator and is not claimed passed by this pass.
