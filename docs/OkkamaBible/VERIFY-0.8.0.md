# Independent verification of the Okkama Bible, 0.8.0

Status: BLOCKED / INCOMPLETE. This is a partial independent verification, not the requested exhaustive verification of all EN claims and all RU sections. Only Appendix C has complete coverage of its source prose and generated index. Every other chapter remains open; the counts below must not be read as its acceptance.

Reference checkout: `6fc8babae`, branch `verify/bible-080`. Own release target: `/Volumes/SamsungSSD/stuff/okkama-work/t-080-vbible`. All probes use this checkout's `std/`, never an installed executable.

Authority: observed release behaviour > deciding code > conformance > documents. Text fixes are paired EN/RU; code defects are findings, never incorporated into the intended rule. Existing example outputs are not independently rerun as probes.

## Verification counts

Counts below are ledger claims, not a claim of complete chapter coverage. Explicit section references found by the reference scan are counted separately from language/API claims, one occurrence per language. This scan does not establish semantic correctness of the surrounding prose, and is not a complete inventory of all book references. Public module existence and summary equality are two separate Appendix C claims.

| Chapter | Rules/APIs checked | Cross-references checked | Text fixes | Findings | Exhaustive prose + RU |
|---|---:|---:|---:|---:|---|
| 01-razor | 0 | 6 | 0 | 0 | pending |
| 02-objects-history | 0 | 23 | 0 | 0 | pending |
| 03-manifesto | 0 | 18 | 0 | 0 | pending |
| 04-types | 7 | 15 | 7 | 0 | pending |
| 05-numbers | 3 | 24 | 3 | 0 | pending |
| 06-text | 0 | 10 | 0 | 0 | pending |
| 07-absence | 0 | 16 | 0 | 0 | pending |
| 08-collections | 1 | 24 | 1 | 0 | pending |
| 09-expressions | 3 | 16 | 3 | 0 | pending |
| 10-failure | 3 | 19 | 3 | 0 | pending |
| 11-resources | 32 | 32 | 2 | 0 | pending |
| 12-objects | 0 | 29 | 0 | 0 | pending |
| 13-actions | 0 | 26 | 0 | 0 | pending |
| 14-roles | 0 | 27 | 0 | 0 | pending |
| 15-testing | 0 | 20 | 0 | 0 | pending |
| 16-enums | 1 | 4 | 1 | 0 | pending |
| 17-generics | 0 | 19 | 0 | 0 | pending |
| 18-closures | 0 | 22 | 0 | 0 | pending |
| 19-modules | 0 | 6 | 0 | 0 | pending |
| 20-async | 0 | 61 | 0 | 0 | pending |
| 21-processes | 0 | 26 | 0 | 0 | pending |
| 22-stdlib | 0 | 27 | 0 | 0 | pending |
| 23-cli | 12 | 14 | 3 | 0 | pending |
| 24-web | 0 | 42 | 0 | 0 | pending |
| 25-patterns | 0 | 34 | 0 | 0 | pending |
| 26-among-languages | 0 | 44 | 0 | 0 | pending |
| 27-road-ahead | 0 | 89 | 0 | 0 | pending |
| a-grammar | 8 | 10 | 6 | 2 | pending |
| b-builtins | 159 | 8 | 6 | 0 | pending |
| c-stdlib | 934 | 2 | 0 | 0 | verified |
| d-glossary | 0 | 173 | 0 | 0 | pending |

## Findings (no code changes; intended rules retained)

### F1 — uppercase successor local cannot be rebound (unresolved classification)

Locations: §9.2, §13.7; Appendix A.1/A.3. Evidence: `syntax/parser/stmt.rs:252-257` calls
`consume_identifier`, whose lower-case check is `syntax/parser/mod.rs:633-642`.

```typescript
module probe;
object Counter {
    has n is int = 0;
    Counter();
    next() is ^Counter { ^n = n + 1; }
}
main() is int {
    let Value = Counter();
    Value = Value.next();
    0;
}
```

Run the own release binary: `OKKAMA_STDLIB_DIR=<worktree>/std <target>/release/okkama check repro.ok`.
Observed: exit 1, `syntax error at "Value": Expect field name.` Changing both local occurrences
and the declaration from `Value` to `value` gives exit 0.

Reading A (code defect): §13.7 permits an existing local of a successor-capable object type to be
rebound, while A.1 explicitly permits binding names of either case. Case should not affect rebinding.
Reading B (intentional restriction/text omission): A.3 spells `rebind = LOWER_NAME ...`; then §13.7
omits that restriction. There is no owner ruling located that chooses between them. Neither rule text
nor code was changed for this finding.

### F2 — reserved `none` accepted as a parameter name (code contradicts stated rule)

Locations: §1.6, §3.4, §7.2 and A.1. The text reserves `none` except enum/member spelling.
`syntax/parser/mod.rs:633-637` special-cases the None token in the lower-case identifier helper,
which is also called for action parameters (`syntax/parser/decl.rs:678`).

```typescript
module probe;
object O {
    O();
    value(none is int) is int { 0; }
}
main() is int { O().value(1); }
```

`OKKAMA_STDLIB_DIR=<worktree>/std <target>/release/okkama check repro.ok` exits 0 with no output.
Control: `module probe; main() is int { let none = 1; 0; }` exits 1 with
`Null/none/nil values are not part of Okkama v1.0 syntax.` The `Maybe.none` member exception
is not a parameter-name exception. The text and code were left unchanged for this finding.

## Build, checks, blockers and remaining work

- Release build succeeded in the requested own target with the requested packages and `--offline -j 4 --release`;
  Cargo reported `Finished release profile [optimized] ... in 3m 52s`. Own binary: `okkama 0.8.0`.
- The initial Cargo target creation failed because Cargo tried to create a sibling temporary directory. Creating
  the authorized target directory first resolved this without extra permissions.
- Static `okkama check` probes (sources and exact compiler output below) ran directly; they execute no Okkama
  user code. No installed `okkama` was used. `OKKAMA_STDLIB_DIR` always names this worktree's std.
- `build.py --check` ran with the requested own release binary and std: exit 1, 258 example labels, 257 mismatches.
  These are not 257 language failures: the caged runner fails before launching the release program because
  `/bin/ps` is denied (`PermissionError: [Errno 1] Operation not permitted: '/bin/ps'`). The uncaged
  `15-doc-examples-tests` example matched. The checker's `checked` label does not mean success.
- The same denial blocked a new minimal caged runtime probe. Docker fallback was also blocked:
  `permission denied while trying to connect to the docker API at unix:///Users/shootnix/.docker/run/docker.sock`.
  Escalation requests for cage, Docker, and the required book checker were unavailable: the execution tool
  returned `Rejected("approval request failed")`. No safeguard was bypassed.
- The final `build.py --check`, after all current text edits, also exited 1 for the same cage infrastructure reason (257 mismatches; the uncaged documentation test matched). It still must pass in an environment where the required isolation works.
  The exhaustive claim extraction, semantic verification for all remaining prose, and complete RU section
  comparison also remain unfinished. Structural reference scans are explicitly not substitutes for them.
- Modified scope: paired chapter files and this ledger only. Generated OkkamaBible*.md files were restored
  byte-for-byte after invoking the required builder. No implementation, conformance, examples, map documents,
  generated std index, commit, or issue was changed/created.
- `git diff --check`: passed. Appendix C: own `okkama man --format markdown --no-pager` returned exit 0;
  506 listed modules = 464 public + 42 internal, with all 464 names and summaries exactly matching the stored
  generated std index. EN/RU intro prose read in full and agrees by section.

Scratch evidence (not committed): `<target>/claims.json`, `<target>/probes/*.ok` and `*.json`,
`<target>/build-check.log`, `<target>/man-index.md`. The durable essential evidence is included here.

## Ledger

Paths are repository-relative. Each row states one claim; repeated references retain their source line.

| Chapter/section | Claim | Evidence | Verdict |
|---|---|---|---|
| 04-types 4.1 | Chapter 3 has accepted programs as well as rejected programs. | docs/OkkamaBible/examples/03-invariant.ok:1; 03-absence.ok:1; 03-together.ok:1 (source inspection; not rerun) | text fixed |
| 04-types 4.2 | Cap is a writable kind of type, omitted from the supposedly complete inventory. | okkama-rs/crates/okkama-compiler/src/syntax/parser/types.rs:119; analysis/ty.rs:63 | text fixed |
| 04-types 4.5 | A field and a module constant can infer their type from an initializer. | okkama-rs/crates/okkama-compiler/src/syntax/parser/decl.rs:393,849; probe inferred-field-module: check exit 0 | text fixed |
| 04-types 4.7 | char has order(char), despite the statement that characters have no order. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269; probe character-order-module: check exit 0 | text fixed |
| 04-types 4.8 | float.rat converts the shortest decimal spelling, not the exact stored binary fraction. | okkama-rs/crates/okkama-runtime-core/src/rat.rs:119-144; from_float uses float::text | text fixed |
| 04-types 4.8 | Builtin .string is available on numbers, bool, char and string, not any value. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:268,282-304; probe any-string-module: check exit 1, Can only call actions on objects | text fixed |
| 04-types 4.8 | Byte arithmetic + - * % gives int; byte / byte gives rat. | okkama-rs/crates/okkama-compiler/src/analysis/check/expr.rs:587-588; probe byte-types: check exit 0 with q is rat | text fixed |
| 05-numbers 5.1 | C signed overflow is undefined behaviour, unlike Java and Go signed integer wrapping. | Stable C/Java/Go feature correction; consistent with the existing table in §5.9. No external source newly consulted. | text fixed |
| 05-numbers 5.6 | Byte division produces rat; the other binary arithmetic operations produce int. | okkama-rs/crates/okkama-compiler/src/analysis/check/expr.rs:587-588; probe byte-types | text fixed |
| 05-numbers 5.7 | byte(x) accepts numeric categories, not any value. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:950-953; probe numeric-byte-cast: check exit 1, Cannot convert bool to byte | text fixed |
| 08-collections 8.2 | reduce produces the final accumulator, not necessarily an array. | okkama-rs/crates/okkama-compiler/src/analysis/check/collections.rs:562-600; result is accumulator; map result at 487-491 is Ty::array(output) | text fixed |
| 09-expressions 9.1 | A void call produces no value. | okkama-rs/crates/okkama-compiler/src/analysis/ty.rs:79-82; check/builtin.rs:168 (Option<Ty> result) | text fixed |
| 09-expressions 9.4 | Statement if chains may omit the final else and have differently typed branch results. | okkama-rs/crates/okkama-compiler/src/syntax/parser/stmt.rs:86-95; probe if-statement-types: check exit 0 | text fixed |
| 09-expressions 9.10 | Go has if statements but has no conditional expression. | Stable language feature correction: the original sentence “Go has neither” accidentally denied if statements. | text fixed |
| 10-failure 10.4 | There is no source-language narrowing operation for any. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:930-965 (accepted scalar sources); §4.6 and §27.4 intended rule; any is not accepted by casts | text fixed |
| 10-failure 10.4 | A task cannot contain a bug so that the rest of the same run survives. | okkama-rs/crates/sparrow-core/src/failures.rs:3873 (only Thrown enters typed matching; Program/Panic do not); tasks.rs:1456-1469 (undelivered spawned failure returned at shutdown); intended rule §10.14. Runtime probe blocked by cage. | text fixed |
| 10-failure 10.19 | Surviving a bug requires a separate process, not just a task. | okkama-rs/crates/sparrow-core/src/failures.rs:3873 (only Thrown enters typed matching; Program/Panic do not); tasks.rs:1456-1469 (undelivered spawned failure returned at shutdown); intended rule §10.14. Runtime probe blocked by cage. | text fixed |
| 16-enums 16.3 | The enumeration immediately below “two kinds” lists three forms. | chapters/en/16-enums.md §16.3: three list items; RU has the same three items | text fixed |
| 23-cli 23.12 | Project source paths in a sidecar are relative to build directory; std paths are relative to std directory. | okkama-rs/crates/okkama-compiler/src/commands/locations.rs:236-249 | text fixed |
| 23-cli 23.12 | exec requires the sidecar artifact digest to match. | okkama-rs/crates/okkama-cli/src/stack_map.rs:54-58 | text fixed |
| 23-cli 23.12 | A source snippet requires a readable source file with its build-time digest. | okkama-rs/crates/okkama-compiler/src/commands/locations.rs:208-225 | text fixed |
| a-grammar A.2 | The parser accepts has n; and the checker then refuses its missing type. | okkama-rs/crates/okkama-compiler/src/syntax/parser/decl.rs:393-416; probe field-without-type: semantic error, not syntax error | text fixed |
| a-grammar A.3 | Batching<T> returns @T batches, but for binds T per iteration. | okkama-rs/crates/okkama-compiler/src/analysis/check/collections.rs:164-175,313-322; probe batch-binding: check exit 0 for item is int | text fixed |
| a-grammar A.3 | A top-level scalar pattern may name a constant. | okkama-rs/crates/okkama-compiler/src/analysis/check/variants.rs:385-397 applies the refusal only within payload binding; probe constant-value-pattern: check exit 0 | text fixed |
| a-grammar A.3 | A range may be a same-category value pattern; it is not membership syntax. | probe range-value-pattern: check exit 0; okkama-rs/crates/okkama-compiler/src/analysis/check/expr.rs:648; §9.4 | text fixed |
| a-grammar A.4 | A value match accepts an else arm. | okkama-rs/crates/okkama-compiler/src/syntax/parser/stmt.rs:465-526; probe match-else-value: check exit 0 | text fixed |
| b-builtins intro | Order is an enum, whereas Cursor<T> is a role. | std/compare.ok: enum Order; std/collections/iteration.ok: role Cursor<T>; result lookup okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:176,269 | text fixed |
| b-builtins B.1 | The listed extra float-returning math actions number twelve, including atan2. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 (eleven unary actions and atan2) | text fixed |
| b-builtins B.1 | Division of two bytes gives rat. | okkama-rs/crates/okkama-compiler/src/analysis/check/expr.rs:587; probe byte-types | text fixed |
| b-builtins B.1 | A byte shift takes an int count; this is permitted category mixing. | okkama-rs/crates/okkama-compiler/src/analysis/check/expr.rs:624-632; conformance/cases/L02-values-and-operators/shift.byte/main.ok:1; probe byte-types | text fixed |
| b-builtins B.7 | Scalar conversion functions do not dispatch to same-named custom object actions. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:930-965; probe object-string-cast: check exit 1, Cannot convert Text to string | text fixed |
| b-builtins B.7 | string.string() exists; char.char() does not, although char(char) is accepted. | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:268,288-294,965 | text fixed |
| b-builtins B.1 | int.abs: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:306; signature default refusal :355 | ok |
| b-builtins B.1 | byte.abs: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:306; signature default refusal :355 | ok |
| b-builtins B.1 | rat.abs: returns rat | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:306; signature default refusal :355 | ok |
| b-builtins B.1 | float.abs: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:306; signature default refusal :355 | ok |
| b-builtins B.1 | int.sign: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:308; signature default refusal :355 | ok |
| b-builtins B.1 | byte.sign: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:308; signature default refusal :355 | ok |
| b-builtins B.1 | rat.sign: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:308; signature default refusal :355 | ok |
| b-builtins B.1 | float.sign: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:308; signature default refusal :355 | ok |
| b-builtins B.1 | int.pow: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:310; signature default refusal :355 | ok |
| b-builtins B.1 | byte.pow: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:310; signature default refusal :355 | ok |
| b-builtins B.1 | rat.pow: returns rat | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:310; signature default refusal :355 | ok |
| b-builtins B.1 | float.pow: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:310; signature default refusal :355 | ok |
| b-builtins B.1 | int.sqrt: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:313; signature default refusal :355 | ok |
| b-builtins B.1 | byte.sqrt: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:313; signature default refusal :355 | ok |
| b-builtins B.1 | rat.sqrt: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:313; signature default refusal :355 | ok |
| b-builtins B.1 | float.sqrt: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:313; signature default refusal :355 | ok |
| b-builtins B.1 | int.min: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | byte.min: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | rat.min: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | float.min: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | int.max: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | byte.max: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | rat.max: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | float.max: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:327; signature default refusal :355 | ok |
| b-builtins B.1 | int.clamp: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:332; signature default refusal :355 | ok |
| b-builtins B.1 | byte.clamp: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:332; signature default refusal :355 | ok |
| b-builtins B.1 | rat.clamp: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:332; signature default refusal :355 | ok |
| b-builtins B.1 | float.clamp: returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:332; signature default refusal :355 | ok |
| b-builtins B.1 | int.order: returns Order | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269; signature default refusal :355 | ok |
| b-builtins B.1 | byte.order: returns Order | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269; signature default refusal :355 | ok |
| b-builtins B.1 | rat.order: returns Order | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269; signature default refusal :355 | ok |
| b-builtins B.1 | float.order: returns Order | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269; signature default refusal :355 | ok |
| b-builtins B.1 | int.numerator: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:338; signature default refusal :355 | ok |
| b-builtins B.1 | byte.numerator: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:338; signature default refusal :355 | ok |
| b-builtins B.1 | rat.numerator: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:338; signature default refusal :355 | ok |
| b-builtins B.1 | float.numerator: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:338; signature default refusal :355 | ok |
| b-builtins B.1 | int.denominator: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:339; signature default refusal :355 | ok |
| b-builtins B.1 | byte.denominator: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:339; signature default refusal :355 | ok |
| b-builtins B.1 | rat.denominator: returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:339; signature default refusal :355 | ok |
| b-builtins B.1 | float.denominator: not a builtin action | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:339; signature default refusal :355 | ok |
| b-builtins B.1 | int.less(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | byte.less(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | rat.less(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | float.less(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | int.less_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | byte.less_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | rat.less_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | float.less_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | int.greater(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | byte.greater(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | rat.greater(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | float.greater(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | int.greater_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | byte.greater_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | rat.greater_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | float.greater_or_equal(same) returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:274-280 | ok |
| b-builtins B.1 | int.int() has scalar result int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | int.byte() has scalar result byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | int.float() has scalar result float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | int.rat() has scalar result rat | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | int.string() has scalar result string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | byte.int() has scalar result int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | byte.byte() has scalar result byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | byte.float() has scalar result float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | byte.rat() has scalar result rat | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | byte.string() has scalar result string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | rat.int() has scalar result int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | rat.byte() has scalar result byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | rat.float() has scalar result float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | rat.rat() has scalar result rat | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | rat.string() has scalar result string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | float.int() has scalar result int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | float.byte() has scalar result byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | float.float() has scalar result float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | float.rat() has scalar result rat | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | float.string() has scalar result string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.1 | float.floor returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.ceil returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.round returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.trunc returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.exp returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.ln returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.log2 returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.log10 returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.sin returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.cos returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.tan returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.atan2 returns float | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:316-323 | ok |
| b-builtins B.1 | float.finite returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:324-326 | ok |
| b-builtins B.1 | float.nan returns bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:324-326 | ok |
| b-builtins B.1 | int.bit_count returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | int.leading_zeros returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | int.trailing_zeros returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | int.rotate_left returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | int.rotate_right returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | int.reverse_bits returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | int.swap_bytes returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.bit_count returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.leading_zeros returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.trailing_zeros returns int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.rotate_left returns byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.rotate_right returns byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.reverse_bits returns byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.1 | byte.swap_bytes returns byte | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:340-350 | ok |
| b-builtins B.2 | char.code result is int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:260 | ok |
| b-builtins B.2 | char.order result is Order | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269 | ok |
| b-builtins B.2 | char.string result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282 | ok |
| b-builtins B.2 | bool.string() returns string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:282-304 | ok |
| b-builtins B.3 | string.length result is int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:228 | ok |
| b-builtins B.3 | string.empty result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:229 | ok |
| b-builtins B.3 | string.slice result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:230 | ok |
| b-builtins B.3 | string.split result is @string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:231 | ok |
| b-builtins B.3 | string.replace result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:236 | ok |
| b-builtins B.3 | string.replace_first result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:241 | ok |
| b-builtins B.3 | string.trim result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:246 | ok |
| b-builtins B.3 | string.chomp result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:247 | ok |
| b-builtins B.3 | string.contains result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:249 | ok |
| b-builtins B.3 | string.starts_with result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:250 | ok |
| b-builtins B.3 | string.ends_with result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:251 | ok |
| b-builtins B.3 | string.find result is Maybe<int> | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:252 | ok |
| b-builtins B.3 | string.find_last result is Maybe<int> | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:253 | ok |
| b-builtins B.3 | string.trim_start result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:254 | ok |
| b-builtins B.3 | string.trim_end result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:255 | ok |
| b-builtins B.3 | string.lower result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:256 | ok |
| b-builtins B.3 | string.upper result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:257 | ok |
| b-builtins B.3 | string.repeat result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:258 | ok |
| b-builtins B.3 | string.characters result is @char | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:259 | ok |
| b-builtins B.3 | string.less result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:263 | ok |
| b-builtins B.3 | string.less_or_equal result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:263 | ok |
| b-builtins B.3 | string.order result is Order | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:269 | ok |
| b-builtins B.3 | string.string result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:268 | ok |
| b-builtins B.4 | @T.size result is int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:178 | ok |
| b-builtins B.4 | @T.slice result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:179 | ok |
| b-builtins B.4 | @T.join result is string | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:184 | ok |
| b-builtins B.4 | @T.item result is T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:185 | ok |
| b-builtins B.4 | @T.first result is T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:188 | ok |
| b-builtins B.4 | @T.last result is T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:191 | ok |
| b-builtins B.4 | @T.cursor result is Cursor<T> | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:192 | ok |
| b-builtins B.4 | @T.ordering result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:200 | ok |
| b-builtins B.4 | @T.contains result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:202 | ok |
| b-builtins B.4 | @T.index_of result is Maybe<int> | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:202 | ok |
| b-builtins B.4 | @T.reversed result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:211 | ok |
| b-builtins B.4 | @T.take result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:212 | ok |
| b-builtins B.4 | @T.drop result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:213 | ok |
| b-builtins B.4 | @T.replaced result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:214 | ok |
| b-builtins B.4 | @T.removed_at result is @T | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:217 | ok |
| b-builtins B.5 | %K:V.size result is int | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:218 | ok |
| b-builtins B.5 | %K:V.has result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:219 | ok |
| b-builtins B.5 | %K:V.keys result is @K | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:220 | ok |
| b-builtins B.5 | %K:V.values result is @V | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:223 | ok |
| b-builtins B.6 | Future<T>.cancel result is Future<T> | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:352 | ok |
| b-builtins B.6 | Future<T>.done result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:353 | ok |
| b-builtins B.6 | Future<T>.cancelled result is bool | okkama-rs/crates/okkama-compiler/src/analysis/check/builtin.rs:354 | ok |
| 23-cli 23.2 | ProcessArguments.strings omits argv[0] and strictly decodes UTF-8. | std/cli/arguments.ok:81-90; process_arguments native is the program argument vector | ok |
| 23-cli 23.7 | ProcessArguments defaults to 4096 arguments and 1048576 bytes. | std/cli/arguments.ok:23-28 | ok |
| 23-cli 23.7 | A constructor can set different argument count and byte limits. | std/cli/arguments.ok:40-50 | ok |
| 23-cli 23.7 | Exceeded argument limits throw ArgumentLimitExceeded. | std/cli/arguments.ok:103-109,128 | ok |
| 23-cli 23.2 | Invalid argument UTF-8 reports index and offset. | std/cli/arguments.ok:84-90 | ok |
| 23-cli 23.2 | call.int uses Maybe and malformed text throws CliFailure.detailed. | std/cli/command.ok:865-880 | ok |
| 23-cli 23.2 | Undeclared argument names throw UndeclaredCliName. | std/cli/command.ok:937,960,977 | ok |
| 23-cli 23.12 | usage defaults to width 80. | std/cli/command.ok:773-774 | ok |
| 23-cli 23.12 | completion takes program and CompletionShell. | std/cli/command.ok:778 | ok |
| a-grammar A.1 / F1 | Successor local rebinding accepts lowercase value but refuses uppercase Value. | probes rebind-value (check exit 0), rebind-Value (check exit 1: syntax error at Value: Expect field name); okkama-rs/crates/okkama-compiler/src/syntax/parser/stmt.rs:252-257; parser/mod.rs:633-642 | finding |
| a-grammar A.1 / F2 | A parameter named none is accepted despite the reserved-name rule. | probes none-parameter (check exit 0), none-binding (check exit 1: Null/none/nil values are not part of Okkama v1.0 syntax.); okkama-rs/crates/okkama-compiler/src/syntax/parser/mod.rs:633-637 special-cases None; syntax/token.rs:204-220 reserves it | finding |
| a-grammar A.3 | A float literal can be a top-level value pattern (the refusal is specific to payload subpatterns). | probe float-value-pattern: check exit 0; okkama-rs/crates/okkama-compiler/src/analysis/check/variants.rs:507-520 is the payload literal checker | text fixed |
| c-stdlib index | Public module archive/entry exists. | std/archive/entry.ok:1; own release `okkama man --format markdown --no-pager`, output line 5: - `archive/entry`: Immutable archive member values, with already-bound paths and metadata. | ok |
| c-stdlib index | archive/entry: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 5: - `archive/entry`: Immutable archive member values, with already-bound paths and metadata.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module archive/limits exists. | std/archive/limits.ok:1; own release `okkama man --format markdown --no-pager`, output line 6: - `archive/limits`: Immutable archive admission policy. | ok |
| c-stdlib index | archive/limits: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 6: - `archive/limits`: Immutable archive admission policy.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module archive/metadata exists. | std/archive/metadata.ok:1; own release `okkama man --format markdown --no-pager`, output line 7: - `archive/metadata`: What an archive records about a member besides its bytes: permissions, the time it was changed, its owner and a comment. | ok |
| c-stdlib index | archive/metadata: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 7: - `archive/metadata`: What an archive records about a member besides its bytes: permissions, the time it was changed, its owner and a comment.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module archive/path exists. | std/archive/path.ok:1; own release `okkama man --format markdown --no-pager`, output line 8: - `archive/path`: Immutable relative archive member name, independent of fs/Path and the host. | ok |
| c-stdlib index | archive/path: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 8: - `archive/path`: Immutable relative archive member name, independent of fs/Path and the host.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module archive/stream exists. | std/archive/stream.ok:1; own release `okkama man --format markdown --no-pager`, output line 9: - `archive/stream`: Archives read or written one member at a time. | ok |
| c-stdlib index | archive/stream: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 9: - `archive/stream`: Archives read or written one member at a time.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module archive/tar exists. | std/archive/tar.ok:1; own release `okkama man --format markdown --no-pager`, output line 10: - `archive/tar`: Complete uncompressed TAR writing: default PAX, or explicitly strict USTAR. | ok |
| c-stdlib index | archive/tar: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 10: - `archive/tar`: Complete uncompressed TAR writing: default PAX, or explicitly strict USTAR.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module archive/zip exists. | std/archive/zip.ok:1; own release `okkama man --format markdown --no-pager`, output line 11: - `archive/zip`: ZIP archives (#185): ZipArchive reads one from bytes, ZipWriting writes one to a Writing; members are stored or deflated, and ZIP64 is read and written. | ok |
| c-stdlib index | archive/zip: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 11: - `archive/zip`: ZIP archives (#185): ZipArchive reads one from bytes, ZipWriting writes one to a Writing; members are stored or deflated, and ZIP64 is read and written.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/atomic exists. | std/async/atomic.ok:1; own release `okkama man --format markdown --no-pager`, output line 15: - `async/atomic`: One value that tasks share and replace whole. | ok |
| c-stdlib index | async/atomic: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 15: - `async/atomic`: One value that tasks share and replace whole.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/barrier exists. | std/async/barrier.ok:1; own release `okkama man --format markdown --no-pager`, output line 16: - `async/barrier`: Cyclic cooperative rendezvous for a fixed number of parties. | ok |
| c-stdlib index | async/barrier: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 16: - `async/barrier`: Cyclic cooperative rendezvous for a fixed number of parties.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/cancellation exists. | std/async/cancellation.ok:1; own release `okkama man --format markdown --no-pager`, output line 17: - `async/cancellation`: Explicit cooperative cancellation capabilities. | ok |
| c-stdlib index | async/cancellation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 17: - `async/cancellation`: Explicit cooperative cancellation capabilities.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/channel exists. | std/async/channel.ok:1; own release `okkama man --format markdown --no-pager`, output line 18: - `async/channel`: Bounded typed channels for cooperative async work. | ok |
| c-stdlib index | async/channel: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 18: - `async/channel`: Bounded typed channels for cooperative async work.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/collect exists. | std/async/collect.ok:1; own release `okkama man --format markdown --no-pager`, output line 19: - `async/collect`: Structured collection of futures. | ok |
| c-stdlib index | async/collect: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 19: - `async/collect`: Structured collection of futures.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/event exists. | std/async/event.ok:1; own release `okkama man --format markdown --no-pager`, output line 20: - `async/event`: One-way cooperative readiness signalling. | ok |
| c-stdlib index | async/event: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 20: - `async/event`: One-way cooperative readiness signalling.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/lock exists. | std/async/lock.ok:1; own release `okkama man --format markdown --no-pager`, output line 22: - `async/lock`: Cancellation-safe cooperative mutual exclusion. | ok |
| c-stdlib index | async/lock: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 22: - `async/lock`: Cancellation-safe cooperative mutual exclusion.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/scope exists. | std/async/scope.ok:1; own release `okkama man --format markdown --no-pager`, output line 23: - `async/scope`: Structured lifetime for language futures. | ok |
| c-stdlib index | async/scope: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 23: - `async/scope`: Structured lifetime for language futures.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/semaphore exists. | std/async/semaphore.ok:1; own release `okkama man --format markdown --no-pager`, output line 24: - `async/semaphore`: Bounded cooperative access to a shared resource. | ok |
| c-stdlib index | async/semaphore: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 24: - `async/semaphore`: Bounded cooperative access to a shared resource.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module async/timeout exists. | std/async/timeout.ok:1; own release `okkama man --format markdown --no-pager`, output line 25: - `async/timeout`: Structured monotonic deadlines for futures. | ok |
| c-stdlib index | async/timeout: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 25: - `async/timeout`: Structured monotonic deadlines for futures.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module calendar exists. | std/calendar.ok:1; own release `okkama man --format markdown --no-pager`, output line 29: - `calendar`: Immutable Gregorian calendar views. | ok |
| c-stdlib index | calendar: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 29: - `calendar`: Immutable Gregorian calendar views.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module cbor exists. | std/cbor.ok:1; own release `okkama man --format markdown --no-pager`, output line 30: - `cbor`: CBOR (RFC 8949) values: one immutable Cbor, decoded or built in code, read without casts and encoded by the runtime in one call. | ok |
| c-stdlib index | cbor: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 30: - `cbor`: CBOR (RFC 8949) values: one immutable Cbor, decoded or built in code, read without casts and encoded by the runtime in one call.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module cell exists. | std/cell.ok:1; own release `okkama man --format markdown --no-pager`, output line 31: - `cell`: A mutable value for synchronous code. | ok |
| c-stdlib index | cell: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 31: - `cell`: A mutable value for synchronous code.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module checksum/adler32 exists. | std/checksum/adler32.ok:1; own release `okkama man --format markdown --no-pager`, output line 35: - `checksum/adler32`: Adler-32 of an immutable byte chunk continued from an unsigned 32-bit seed. | ok |
| c-stdlib index | checksum/adler32: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 35: - `checksum/adler32`: Adler-32 of an immutable byte chunk continued from an unsigned 32-bit seed.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module checksum/crc exists. | std/checksum/crc.ok:1; own release `okkama man --format markdown --no-pager`, output line 36: - `checksum/crc`: Immutable CRC values over byte chunks. | ok |
| c-stdlib index | checksum/crc: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 36: - `checksum/crc`: Immutable CRC values over byte chunks.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module checksum/state exists. | std/checksum/state.ok:1; own release `okkama man --format markdown --no-pager`, output line 37: - `checksum/state`: A non-cryptographic checksum over an ordered history of bytes. | ok |
| c-stdlib index | checksum/state: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 37: - `checksum/state`: A non-cryptographic checksum over an ordered history of bytes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module cli/arguments exists. | std/cli/arguments.ok:1; own release `okkama man --format markdown --no-pager`, output line 41: - `cli/arguments`: The process's arguments, as bytes or text. | ok |
| c-stdlib index | cli/arguments: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 41: - `cli/arguments`: The process's arguments, as bytes or text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module cli/command exists. | std/cli/command.ok:1; own release `okkama man --format markdown --no-pager`, output line 42: - `cli/command`: Command lines: options, flags, operands and subcommands declared as data, read into an Invocation. | ok |
| c-stdlib index | cli/command: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 42: - `cli/command`: Command lines: options, flags, operands and subcommands declared as data, read into an Invocation.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/combinatorics exists. | std/collections/combinatorics.ok:1; own release `okkama man --format markdown --no-pager`, output line 46: - `collections/combinatorics`: Lazy combinatorial iterators over finite indexed sources. | ok |
| c-stdlib index | collections/combinatorics: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 46: - `collections/combinatorics`: Lazy combinatorial iterators over finite indexed sources.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/combining exists. | std/collections/combining.ok:1; own release `okkama man --format markdown --no-pager`, output line 47: - `collections/combining`: Combines Iterating values without materializing them. | ok |
| c-stdlib index | collections/combining: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 47: - `collections/combining`: Combines Iterating values without materializing them.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/deque exists. | std/collections/deque.ok:1; own release `okkama man --format markdown --no-pager`, output line 48: - `collections/deque`: An immutable persistent double-ended queue. | ok |
| c-stdlib index | collections/deque: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 48: - `collections/deque`: An immutable persistent double-ended queue.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/enumeration exists. | std/collections/enumeration.ok:1; own release `okkama man --format markdown --no-pager`, output line 49: - `collections/enumeration`: Adds a stable integer index to every item of an Iterating object. | ok |
| c-stdlib index | collections/enumeration: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 49: - `collections/enumeration`: Adds a stable integer index to every item of an Iterating object.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/frequencies exists. | std/collections/frequencies.ok:1; own release `okkama man --format markdown --no-pager`, output line 50: - `collections/frequencies`: Immutable frequency counts in first-occurrence order. | ok |
| c-stdlib index | collections/frequencies: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 50: - `collections/frequencies`: Immutable frequency counts in first-occurrence order.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/heap exists. | std/collections/heap.ok:1; own release `okkama man --format markdown --no-pager`, output line 51: - `collections/heap`: An immutable persistent min-heap. | ok |
| c-stdlib index | collections/heap: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 51: - `collections/heap`: An immutable persistent min-heap.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/iteration exists. | std/collections/iteration.ok:1; own release `okkama man --format markdown --no-pager`, output line 52: - `collections/iteration`: How `for` walks a collection: an Iterating gives a Cursor, and a Batching gives batches. | ok |
| c-stdlib index | collections/iteration: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 52: - `collections/iteration`: How `for` walks a collection: an Iterating gives a Cursor, and a Batching gives batches.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/list exists. | std/collections/list.ok:1; own release `okkama man --format markdown --no-pager`, output line 53: - `collections/list`: An immutable persistent linked list. | ok |
| c-stdlib index | collections/list: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 53: - `collections/list`: An immutable persistent linked list.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/ordering exists. | std/collections/ordering.ok:1; own release `okkama man --format markdown --no-pager`, output line 54: - `collections/ordering`: Stable ordered sequences and binary-search projections. | ok |
| c-stdlib index | collections/ordering: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 54: - `collections/ordering`: Stable ordered sequences and binary-search projections.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/repetition exists. | std/collections/repetition.ok:1; own release `okkama man --format markdown --no-pager`, output line 55: - `collections/repetition`: Repeats values lazily or as a finite sequence. | ok |
| c-stdlib index | collections/repetition: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 55: - `collections/repetition`: Repeats values lazily or as a finite sequence.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/sequence exists. | std/collections/sequence.ok:1; own release `okkama man --format markdown --no-pager`, output line 56: - `collections/sequence`: A role for collections with a size and items by index. | ok |
| c-stdlib index | collections/sequence: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 56: - `collections/sequence`: A role for collections with a size and items by index.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/set exists. | std/collections/set.ok:1; own release `okkama man --format markdown --no-pager`, output line 57: - `collections/set`: Immutable sets with deterministic traversal order. | ok |
| c-stdlib index | collections/set: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 57: - `collections/set`: Immutable sets with deterministic traversal order.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module collections/views exists. | std/collections/views.ok:1; own release `okkama man --format markdown --no-pager`, output line 58: - `collections/views`: Lazy views transform cursor traversal without changing their origins. | ok |
| c-stdlib index | collections/views: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 58: - `collections/views`: Lazy views transform cursor traversal without changing their origins.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compare exists. | std/compare.ok:1; own release `okkama man --format markdown --no-pager`, output line 62: - `compare`: A three-way intrinsic ordering contract. | ok |
| c-stdlib index | compare: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 62: - `compare`: A three-way intrinsic ordering contract.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/brotli exists. | std/compression/brotli.ok:1; own release `okkama man --format markdown --no-pager`, output line 66: - `compression/brotli`: Brotli (RFC 7932): what browsers ask for as Content-Encoding: br (#184). | ok |
| c-stdlib index | compression/brotli: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 66: - `compression/brotli`: Brotli (RFC 7932): what browsers ask for as Content-Encoding: br (#184).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/deflate exists. | std/compression/deflate.ok:1; own release `okkama man --format markdown --no-pager`, output line 67: - `compression/deflate`: raw DEFLATE (RFC 1951) without a header or checksum, as inside ZIP entries (#183). | ok |
| c-stdlib index | compression/deflate: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 67: - `compression/deflate`: raw DEFLATE (RFC 1951) without a header or checksum, as inside ZIP entries (#183).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/gzip exists. | std/compression/gzip.ok:1; own release `okkama man --format markdown --no-pager`, output line 68: - `compression/gzip`: gzip (RFC 1952): DEFLATE with a header, a CRC-32 and the length; what .gz files and Content-Encoding: gzip hold (#183). | ok |
| c-stdlib index | compression/gzip: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 68: - `compression/gzip`: gzip (RFC 1952): DEFLATE with a header, a CRC-32 and the length; what .gz files and Content-Encoding: gzip hold (#183).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/read exists. | std/compression/read.ok:1; own release `okkama man --format markdown --no-pager`, output line 70: - `compression/read`: Consuming byte streams over caller-owned input and codecs. | ok |
| c-stdlib index | compression/read: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 70: - `compression/read`: Consuming byte streams over caller-owned input and codecs.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/state exists. | std/compression/state.ok:1; own release `okkama man --format markdown --no-pager`, output line 71: - `compression/state`: Stateful streaming codecs: writes may produce no output until a later write or finish(). | ok |
| c-stdlib index | compression/state: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 71: - `compression/state`: Stateful streaming codecs: writes may produce no output until a later write or finish().; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/zlib exists. | std/compression/zlib.ok:1; own release `okkama man --format markdown --no-pager`, output line 72: - `compression/zlib`: zlib (RFC 1950): DEFLATE with a two-byte header and an Adler-32; what Content-Encoding: deflate holds (#183). | ok |
| c-stdlib index | compression/zlib: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 72: - `compression/zlib`: zlib (RFC 1950): DEFLATE with a two-byte header and an Adler-32; what Content-Encoding: deflate holds (#183).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module compression/zstd exists. | std/compression/zstd.ok:1; own release `okkama man --format markdown --no-pager`, output line 73: - `compression/zstd`: zstd (RFC 8878): fast compression with ratios near gzip's best, or better, as in .zst files and Content-Encoding: zstd (#184). | ok |
| c-stdlib index | compression/zstd: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 73: - `compression/zstd`: zstd (RFC 8878): fast compression with ratios near gzip's best, or better, as in .zst files and Content-Encoding: zstd (#184).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module config/document exists. | std/config/document.ok:1; own release `okkama man --format markdown --no-pager`, output line 77: - `config/document`: Settings read from a parsed JSON, TOML or INI document. | ok |
| c-stdlib index | config/document: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 77: - `config/document`: Settings read from a parsed JSON, TOML or INI document.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module config/environment exists. | std/config/environment.ok:1; own release `okkama man --format markdown --no-pager`, output line 78: - `config/environment`: Settings read from environment variables, each bound to a key. | ok |
| c-stdlib index | config/environment: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 78: - `config/environment`: Settings read from environment variables, each bound to a key.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module config/ini exists. | std/config/ini.ok:1; own release `okkama man --format markdown --no-pager`, output line 79: - `config/ini`: Immutable INI bindings, sections and documents with a bounded text codec. | ok |
| c-stdlib index | config/ini: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 79: - `config/ini`: Immutable INI bindings, sections and documents with a bounded text codec.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module config/key exists. | std/config/key.ok:1; own release `okkama man --format markdown --no-pager`, output line 80: - `config/key`: Setting keys: names made of parts, written `server.port`. | ok |
| c-stdlib index | config/key: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 80: - `config/key`: Setting keys: names made of parts, written `server.port`.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module config/source exists. | std/config/source.ok:1; own release `okkama man --format markdown --no-pager`, output line 81: - `config/source`: Settings from several sources, later ones winning. | ok |
| c-stdlib index | config/source: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 81: - `config/source`: Settings from several sources, later ones winning.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module config/value exists. | std/config/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 82: - `config/value`: One setting read from a SettingReading, with its source. | ok |
| c-stdlib index | config/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 82: - `config/value`: One setting read from a SettingReading, with its source.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/aead exists. | std/crypto/aead.ok:1; own release `okkama man --format markdown --no-pager`, output line 86: - `crypto/aead`: The role of authenticated encryption with associated data, played by AES-GCM, ChaCha20-Poly1305 and XChaCha20-Poly1305. | ok |
| c-stdlib index | crypto/aead: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 86: - `crypto/aead`: The role of authenticated encryption with associated data, played by AES-GCM, ChaCha20-Poly1305 and XChaCha20-Poly1305.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/aes_gcm exists. | std/crypto/aes_gcm.ok:1; own release `okkama man --format markdown --no-pager`, output line 87: - `crypto/aes_gcm`: AES-GCM (NIST SP 800-38D): a 16- or 32-byte key, a 12-byte nonce and a 16-byte tag. | ok |
| c-stdlib index | crypto/aes_gcm: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 87: - `crypto/aes_gcm`: AES-GCM (NIST SP 800-38D): a 16- or 32-byte key, a 12-byte nonce and a 16-byte tag.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/chacha20_poly1305 exists. | std/crypto/chacha20_poly1305.ok:1; own release `okkama man --format markdown --no-pager`, output line 88: - `crypto/chacha20_poly1305`: ChaCha20-Poly1305 (RFC 8439) with a 12-byte nonce, and XChaCha20-Poly1305 with a 24-byte nonce, long enough to pick at random for every message. | ok |
| c-stdlib index | crypto/chacha20_poly1305: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 88: - `crypto/chacha20_poly1305`: ChaCha20-Poly1305 (RFC 8439) with a 12-byte nonce, and XChaCha20-Poly1305 with a 24-byte nonce, long enough to pick at random for every message.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/constant_time exists. | std/crypto/constant_time.ok:1; own release `okkama man --format markdown --no-pager`, output line 89: - `crypto/constant_time`: Equality of two byte strings whose running time does not depend on where they differ (host `subtle`). | ok |
| c-stdlib index | crypto/constant_time: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 89: - `crypto/constant_time`: Equality of two byte strings whose running time does not depend on where they differ (host `subtle`).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/ecdsa exists. | std/crypto/ecdsa.ok:1; own release `okkama man --format markdown --no-pager`, output line 90: - `crypto/ecdsa`: ECDSA signatures on P-256 with SHA-256 and P-384 with SHA-384 (FIPS 186-5), with deterministic nonces. | ok |
| c-stdlib index | crypto/ecdsa: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 90: - `crypto/ecdsa`: ECDSA signatures on P-256 with SHA-256 and P-384 with SHA-384 (FIPS 186-5), with deterministic nonces.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/ed25519 exists. | std/crypto/ed25519.ok:1; own release `okkama man --format markdown --no-pager`, output line 91: - `crypto/ed25519`: Ed25519 signatures (RFC 8032, pure, deterministic). | ok |
| c-stdlib index | crypto/ed25519: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 91: - `crypto/ed25519`: Ed25519 signatures (RFC 8032, pure, deterministic).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/error exists. | std/crypto/error.ok:1; own release `okkama man --format markdown --no-pager`, output line 92: - `crypto/error`: The failures of digest and crypto modules. | ok |
| c-stdlib index | crypto/error: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 92: - `crypto/error`: The failures of digest and crypto modules.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/hmac exists. | std/crypto/hmac.ok:1; own release `okkama man --format markdown --no-pager`, output line 93: - `crypto/hmac`: HMAC (RFC 2104) with an explicit hash. | ok |
| c-stdlib index | crypto/hmac: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 93: - `crypto/hmac`: HMAC (RFC 2104) with an explicit hash.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/jwt exists. | std/crypto/jwt.ok:1; own release `okkama man --format markdown --no-pager`, output line 94: - `crypto/jwt`: JSON Web Tokens (RFC 7519) signed as JWS compact serialization (RFC 7515): HS256/384/512, RS256/384/512, ES256/384 and EdDSA (Ed25519, RFC 8037). | ok |
| c-stdlib index | crypto/jwt: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 94: - `crypto/jwt`: JSON Web Tokens (RFC 7519) signed as JWS compact serialization (RFC 7515): HS256/384/512, RS256/384/512, ES256/384 and EdDSA (Ed25519, RFC 8037).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/kdf exists. | std/crypto/kdf.ok:1; own release `okkama man --format markdown --no-pager`, output line 95: - `crypto/kdf`: Key derivation. | ok |
| c-stdlib index | crypto/kdf: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 95: - `crypto/kdf`: Key derivation.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/key exists. | std/crypto/key.ok:1; own release `okkama man --format markdown --no-pager`, output line 96: - `crypto/key`: The roles keys play across crypto: PublicKey, VerifyingKey and SigningKey. | ok |
| c-stdlib index | crypto/key: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 96: - `crypto/key`: The roles keys play across crypto: PublicKey, VerifyingKey and SigningKey.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/key_format exists. | std/crypto/key_format.ok:1; own release `okkama man --format markdown --no-pager`, output line 97: - `crypto/key_format`: Keys in PEM files: PKCS#8 `PRIVATE KEY`, PKCS#1 `RSA PRIVATE KEY` (the form GitHub and older OpenSSL give RSA keys in, read as its PKCS#8 equivalent) and SubjectPublicKeyInfo `PUBLIC KEY`. | ok |
| c-stdlib index | crypto/key_format: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 97: - `crypto/key_format`: Keys in PEM files: PKCS#8 `PRIVATE KEY`, PKCS#1 `RSA PRIVATE KEY` (the form GitHub and older OpenSSL give RSA keys in, read as its PKCS#8 equivalent) and SubjectPublicKeyInfo `PUBLIC KEY`.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/nonce exists. | std/crypto/nonce.ok:1; own release `okkama man --format markdown --no-pager`, output line 98: - `crypto/nonce`: Entropy is the explicit randomness capability of crypto/*: keys, salts, nonces and randomized signatures draw from the Entropy they are given and never from ambient state. | ok |
| c-stdlib index | crypto/nonce: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 98: - `crypto/nonce`: Entropy is the explicit randomness capability of crypto/*: keys, salts, nonces and randomized signatures draw from the Entropy they are given and never from ambient state.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/password exists. | std/crypto/password.ok:1; own release `okkama man --format markdown --no-pager`, output line 99: - `crypto/password`: Password storage with Argon2id (RFC 9106) in PHC string format. | ok |
| c-stdlib index | crypto/password: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 99: - `crypto/password`: Password storage with Argon2id (RFC 9106) in PHC string format.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/rsa exists. | std/crypto/rsa.ok:1; own release `okkama man --format markdown --no-pager`, output line 100: - `crypto/rsa`: RSA (RFC 8017) over the host provider (aws-lc: constant-time, blinded private operations). | ok |
| c-stdlib index | crypto/rsa: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 100: - `crypto/rsa`: RSA (RFC 8017) over the host provider (aws-lc: constant-time, blinded private operations).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/secret exists. | std/crypto/secret.ok:1; own release `okkama man --format markdown --no-pager`, output line 101: - `crypto/secret`: Secret bytes kept out of sight: keys, passwords and shared secrets. | ok |
| c-stdlib index | crypto/secret: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 101: - `crypto/secret`: Secret bytes kept out of sight: keys, passwords and shared secrets.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/x25519 exists. | std/crypto/x25519.ok:1; own release `okkama man --format markdown --no-pager`, output line 102: - `crypto/x25519`: X25519 key agreement (RFC 7748): two parties reach the same shared secret. | ok |
| c-stdlib index | crypto/x25519: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 102: - `crypto/x25519`: X25519 key agreement (RFC 7748): two parties reach the same shared secret.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/x509/certificate exists. | std/crypto/x509/certificate.ok:1; own release `okkama man --format markdown --no-pager`, output line 103: - `crypto/x509/certificate`: X.509 certificates read from DER: subject, issuer, validity, key, names and extensions. | ok |
| c-stdlib index | crypto/x509/certificate: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 103: - `crypto/x509/certificate`: X.509 certificates read from DER: subject, issuer, validity, key, names and extensions.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/x509/name exists. | std/crypto/x509/name.ok:1; own release `okkama man --format markdown --no-pager`, output line 104: - `crypto/x509/name`: Distinguished names: the subject and issuer of a certificate, kept as their RDN groups in DER order. | ok |
| c-stdlib index | crypto/x509/name: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 104: - `crypto/x509/name`: Distinguished names: the subject and issuer of a certificate, kept as their RDN groups in DER order.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/x509/trust exists. | std/crypto/x509/trust.ok:1; own release `okkama man --format markdown --no-pager`, output line 105: - `crypto/x509/trust`: Verifying certificate chains against trusted roots. | ok |
| c-stdlib index | crypto/x509/trust: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 105: - `crypto/x509/trust`: Verifying certificate chains against trusted roots.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module crypto/x509/value exists. | std/crypto/x509/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 106: - `crypto/x509/value`: Values of certificates: validity periods and basic constraints. | ok |
| c-stdlib index | crypto/x509/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 106: - `crypto/x509/value`: Values of certificates: validity periods and basic constraints.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module csv exists. | std/csv.ok:1; own release `okkama man --format markdown --no-pager`, output line 110: - `csv`: In-memory Unicode CSV representations; defaults are comma / double quote / CRLF. | ok |
| c-stdlib index | csv: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 110: - `csv`: In-memory Unicode CSV representations; defaults are comma / double quote / CRLF.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module csv/input exists. | std/csv/input.ok:1; own release `okkama man --format markdown --no-pager`, output line 114: - `csv/input`: A borrowed, bounded UTF-8 CSV document reader. | ok |
| c-stdlib index | csv/input: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 114: - `csv/input`: A borrowed, bounded UTF-8 CSV document reader.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module csv/stream exists. | std/csv/stream.ok:1; own release `okkama man --format markdown --no-pager`, output line 115: - `csv/stream`: Explicit synchronous record consumption, default comma/quote/CRLF grammar. | ok |
| c-stdlib index | csv/stream: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 115: - `csv/stream`: Explicit synchronous record consumption, default comma/quote/CRLF grammar.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/acquisition exists. | std/db/acquisition.ok:1; own release `okkama man --format markdown --no-pager`, output line 119: - `db/acquisition`: What a pool gets from a connector: the connection and, when the driver has them, its preparing and transaction capabilities. | ok |
| c-stdlib index | db/acquisition: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 119: - `db/acquisition`: What a pool gets from a connector: the connection and, when the driver has them, its preparing and transaction capabilities.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/connection exists. | std/db/connection.ok:1; own release `okkama man --format markdown --no-pager`, output line 120: - `db/connection`: Database connections, whatever the database. | ok |
| c-stdlib index | db/connection: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 120: - `db/connection`: Database connections, whatever the database.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/error exists. | std/db/error.ok:1; own release `okkama man --format markdown --no-pager`, output line 121: - `db/error`: Database errors. | ok |
| c-stdlib index | db/error: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 121: - `db/error`: Database errors.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/pool exists. | std/db/pool.ok:1; own release `okkama man --format markdown --no-pager`, output line 122: - `db/pool`: A pool of database connections. | ok |
| c-stdlib index | db/pool: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 122: - `db/pool`: A pool of database connections.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/postgres exists. | std/db/postgres.ok:1; own release `okkama man --format markdown --no-pager`, output line 123: - `db/postgres`: PostgreSQL driver over the frontend/backend protocol 3.0, written in Okkama: framing (db/postgres/wire), SCRAM-SHA-256 and MD5 (db/postgres/auth) and the conversation below. | ok |
| c-stdlib index | db/postgres: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 123: - `db/postgres`: PostgreSQL driver over the frontend/backend protocol 3.0, written in Okkama: framing (db/postgres/wire), SCRAM-SHA-256 and MD5 (db/postgres/auth) and the conversation below.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/postgres/auth exists. | std/db/postgres/auth.ok:1; own release `okkama man --format markdown --no-pager`, output line 124: - `db/postgres/auth`: PostgreSQL password authentication, written in Okkama over crypto/*. | ok |
| c-stdlib index | db/postgres/auth: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 124: - `db/postgres/auth`: PostgreSQL password authentication, written in Okkama over crypto/*.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/postgres/wire exists. | std/db/postgres/wire.ok:1; own release `okkama man --format markdown --no-pager`, output line 125: - `db/postgres/wire`: PostgreSQL frontend/backend protocol 3.0 framing, written in Okkama. | ok |
| c-stdlib index | db/postgres/wire: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 125: - `db/postgres/wire`: PostgreSQL frontend/backend protocol 3.0 framing, written in Okkama.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/prepared exists. | std/db/prepared.ok:1; own release `okkama man --format markdown --no-pager`, output line 126: - `db/prepared`: Prepared statements: SQL parsed once, run many times with new values. | ok |
| c-stdlib index | db/prepared: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 126: - `db/prepared`: Prepared statements: SQL parsed once, run many times with new values.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/query exists. | std/db/query.ok:1; own release `okkama man --format markdown --no-pager`, output line 127: - `db/query`: Queries: run a statement and take its rows. | ok |
| c-stdlib index | db/query: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 127: - `db/query`: Queries: run a statement and take its rows.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/read exists. | std/db/read.ok:1; own release `okkama man --format markdown --no-pager`, output line 128: - `db/read`: Reading values out of rows: one reader per column, with the conversions db/row offers, and Maybe and Presence for NULL and missing columns. | ok |
| c-stdlib index | db/read: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 128: - `db/read`: Reading values out of rows: one reader per column, with the conversions db/row offers, and Maybe and Presence for NULL and missing columns.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/row exists. | std/db/row.ok:1; own release `okkama man --format markdown --no-pager`, output line 129: - `db/row`: Rows and columns, read by column name. | ok |
| c-stdlib index | db/row: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 129: - `db/row`: Rows and columns, read by column name.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/sqlite exists. | std/db/sqlite.ok:1; own release `okkama man --format markdown --no-pager`, output line 130: - `db/sqlite`: SQLite databases, in a file or in memory. | ok |
| c-stdlib index | db/sqlite: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 130: - `db/sqlite`: SQLite databases, in a file or in memory.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/sqlite/backup exists. | std/db/sqlite/backup.ok:1; own release `okkama man --format markdown --no-pager`, output line 131: - `db/sqlite/backup`: Online backups of a SQLite database to a file. | ok |
| c-stdlib index | db/sqlite/backup: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 131: - `db/sqlite/backup`: Online backups of a SQLite database to a file.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/sqlite/blob exists. | std/db/sqlite/blob.ok:1; own release `okkama man --format markdown --no-pager`, output line 132: - `db/sqlite/blob`: SQLite BLOBs read and written in pieces, without loading them whole. | ok |
| c-stdlib index | db/sqlite/blob: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 132: - `db/sqlite/blob`: SQLite BLOBs read and written in pieces, without loading them whole.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/sqlite/script exists. | std/db/sqlite/script.ok:1; own release `okkama man --format markdown --no-pager`, output line 133: - `db/sqlite/script`: Running a SQL script: several statements separated by semicolons, without bound values. | ok |
| c-stdlib index | db/sqlite/script: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 133: - `db/sqlite/script`: Running a SQL script: several statements separated by semicolons, without bound values.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/statement exists. | std/db/statement.ok:1; own release `okkama man --format markdown --no-pager`, output line 134: - `db/statement`: Statements: SQL text with bound values, and what running one did. | ok |
| c-stdlib index | db/statement: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 134: - `db/statement`: Statements: SQL text with bound values, and what running one did.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/transaction exists. | std/db/transaction.ok:1; own release `okkama man --format markdown --no-pager`, output line 135: - `db/transaction`: Transactions. | ok |
| c-stdlib index | db/transaction: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 135: - `db/transaction`: Transactions.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module db/value exists. | std/db/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 136: - `db/value`: Database values: what is bound to a statement and what a row holds. | ok |
| c-stdlib index | db/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 136: - `db/value`: Database values: what is bound to a statement and what a row holds.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module debug/dumper exists. | std/debug/dumper.ok:1; own release `okkama man --format markdown --no-pager`, output line 140: - `debug/dumper`: Detailed dump of any value for debugging, after Perl's Data::Printer: its type, size and everything inside — object fields (private ones too), array elements, map pairs — indented by nesting. | ok |
| c-stdlib index | debug/dumper: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 140: - `debug/dumper`: Detailed dump of any value for debugging, after Perl's Data::Printer: its type, size and everything inside — object fields (private ones too), array elements, map pairs — indented by nesting.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module diff exists. | std/diff.ok:1; own release `okkama man --format markdown --no-pager`, output line 144: - `diff`: The differences between two lists of lines, as unified or context diffs. | ok |
| c-stdlib index | diff: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 144: - `diff`: The differences between two lists of lines, as unified or context diffs.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/blake2 exists. | std/digest/blake2.ok:1; own release `okkama man --format markdown --no-pager`, output line 148: - `digest/blake2`: BLAKE2 digests (RFC 7693), plain and keyed. | ok |
| c-stdlib index | digest/blake2: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 148: - `digest/blake2`: BLAKE2 digests (RFC 7693), plain and keyed.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/blocks exists. | std/digest/blocks.ok:1; own release `okkama man --format markdown --no-pager`, output line 149: - `digest/blocks`: Infrastructure for digests of 64-byte blocks with a 64-bit length trailer, as MD5 and SHA-1 are built. | ok |
| c-stdlib index | digest/blocks: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 149: - `digest/blocks`: Infrastructure for digests of 64-byte blocks with a 64-bit length trailer, as MD5 and SHA-1 are built.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/host exists. | std/digest/host.ok:1; own release `okkama man --format markdown --no-pager`, output line 150: - `digest/host`: Infrastructure: the runtime digest state behind digest/sha2, sha3, shake, blake2 and legacy. | ok |
| c-stdlib index | digest/host: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 150: - `digest/host`: Infrastructure: the runtime digest state behind digest/sha2, sha3, shake, blake2 and legacy.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/legacy exists. | std/digest/legacy.ok:1; own release `okkama man --format markdown --no-pager`, output line 151: - `digest/legacy`: MD5 (RFC 1321) and SHA-1 (RFC 3174), for legacy interoperability only. | ok |
| c-stdlib index | digest/legacy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 151: - `digest/legacy`: MD5 (RFC 1321) and SHA-1 (RFC 3174), for legacy interoperability only.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/read exists. | std/digest/read.ok:1; own release `okkama man --format markdown --no-pager`, output line 152: - `digest/read`: Digests of byte streams. | ok |
| c-stdlib index | digest/read: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 152: - `digest/read`: Digests of byte streams.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/sha2 exists. | std/digest/sha2.ok:1; own release `okkama man --format markdown --no-pager`, output line 153: - `digest/sha2`: SHA-2 (FIPS 180-4) over the host provider. | ok |
| c-stdlib index | digest/sha2: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 153: - `digest/sha2`: SHA-2 (FIPS 180-4) over the host provider.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/sha3 exists. | std/digest/sha3.ok:1; own release `okkama man --format markdown --no-pager`, output line 154: - `digest/sha3`: SHA-3 digests (FIPS 202) of 28, 32, 48 or 64 bytes. | ok |
| c-stdlib index | digest/sha3: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 154: - `digest/sha3`: SHA-3 digests (FIPS 202) of 28, 32, 48 or 64 bytes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/shake exists. | std/digest/shake.ok:1; own release `okkama man --format markdown --no-pager`, output line 155: - `digest/shake`: SHAKE128 and SHAKE256 extendable-output functions (FIPS 202) over the host provider. | ok |
| c-stdlib index | digest/shake: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 155: - `digest/shake`: SHAKE128 and SHAKE256 extendable-output functions (FIPS 202) over the host provider.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module digest/state exists. | std/digest/state.ok:1; own release `okkama man --format markdown --no-pager`, output line 156: - `digest/state`: An immutable digest of an ordered byte history. | ok |
| c-stdlib index | digest/state: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 156: - `digest/state`: An immutable digest of an ordered byte history.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/base32 exists. | std/encoding/base32.ok:1; own release `okkama man --format markdown --no-pager`, output line 160: - `encoding/base32`: Strict RFC 4648 Base32. | ok |
| c-stdlib index | encoding/base32: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 160: - `encoding/base32`: Strict RFC 4648 Base32.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/base64 exists. | std/encoding/base64.ok:1; own release `okkama man --format markdown --no-pager`, output line 161: - `encoding/base64`: Strict RFC 4648 Base64 with explicit standard and URL-safe alphabets. | ok |
| c-stdlib index | encoding/base64: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 161: - `encoding/base64`: Strict RFC 4648 Base64 with explicit standard and URL-safe alphabets.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/base85 exists. | std/encoding/base85.ok:1; own release `okkama man --format markdown --no-pager`, output line 162: - `encoding/base85`: Strict Base85 codecs with two genuinely implemented variants. | ok |
| c-stdlib index | encoding/base85: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 162: - `encoding/base85`: Strict Base85 codecs with two genuinely implemented variants.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/binary exists. | std/encoding/binary.ok:1; own release `okkama man --format markdown --no-pager`, output line 163: - `encoding/binary`: Explicit fixed-width numeric binary representations. | ok |
| c-stdlib index | encoding/binary: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 163: - `encoding/binary`: Explicit fixed-width numeric binary representations.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/bytes exists. | std/encoding/bytes.ok:1; own release `okkama man --format markdown --no-pager`, output line 164: - `encoding/bytes`: Parsing primitives over byte values: search and range views that read the bytes in place, without slicing them into new arrays first. | ok |
| c-stdlib index | encoding/bytes: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 164: - `encoding/bytes`: Parsing primitives over byte values: search and range views that read the bytes in place, without slicing them into new arrays first.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/hex exists. | std/encoding/hex.ok:1; own release `okkama man --format markdown --no-pager`, output line 165: - `encoding/hex`: Strict hexadecimal encoding. | ok |
| c-stdlib index | encoding/hex: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 165: - `encoding/hex`: Strict hexadecimal encoding.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/pem exists. | std/encoding/pem.ok:1; own release `okkama man --format markdown --no-pager`, output line 166: - `encoding/pem`: Strict textual PEM containers. | ok |
| c-stdlib index | encoding/pem: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 166: - `encoding/pem`: Strict textual PEM containers.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/quoted_printable exists. | std/encoding/quoted_printable.ok:1; own release `okkama man --format markdown --no-pager`, output line 167: - `encoding/quoted_printable`: Strict RFC 2045 quoted-printable over bytes. | ok |
| c-stdlib index | encoding/quoted_printable: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 167: - `encoding/quoted_printable`: Strict RFC 2045 quoted-printable over bytes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/single_byte exists. | std/encoding/single_byte.ok:1; own release `okkama man --format markdown --no-pager`, output line 168: - `encoding/single_byte`: Immutable ASCII and ISO-8859-1 codecs. | ok |
| c-stdlib index | encoding/single_byte: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 168: - `encoding/single_byte`: Immutable ASCII and ISO-8859-1 codecs.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module encoding/utf exists. | std/encoding/utf.ok:1; own release `okkama man --format markdown --no-pager`, output line 169: - `encoding/utf`: Explicit, immutable UTF codecs. | ok |
| c-stdlib index | encoding/utf: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 169: - `encoding/utf`: Explicit, immutable UTF codecs.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module error exists. | std/error.ok:1; own release `okkama man --format markdown --no-pager`, output line 173: - `error`: Common argument and state failures. | ok |
| c-stdlib index | error: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 173: - `error`: Common argument and state failures.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/directory exists. | std/fs/directory.ok:1; own release `okkama man --format markdown --no-pager`, output line 177: - `fs/directory`: Directory is a narrow path command object. | ok |
| c-stdlib index | fs/directory: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 177: - `fs/directory`: Directory is a narrow path command object.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/entry exists. | std/fs/entry.ok:1; own release `okkama man --format markdown --no-pager`, output line 178: - `fs/entry`: A path on disk, opened or not: whether something is there, what it is, and removing, moving or copying it. | ok |
| c-stdlib index | fs/entry: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 178: - `fs/entry`: A path on disk, opened or not: whether something is there, what it is, and removing, moving or copying it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/error exists. | std/fs/error.ok:1; own release `okkama man --format markdown --no-pager`, output line 179: - `fs/error`: Everything that goes wrong with a file, a directory or a path is a FileError; the cases about one path carry it. | ok |
| c-stdlib index | fs/error: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 179: - `fs/error`: Everything that goes wrong with a file, a directory or a path is a FileError; the cases about one path carry it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/file exists. | std/fs/file.ok:1; own release `okkama man --format markdown --no-pager`, output line 180: - `fs/file`: A file is a resource: File opens it lazily, owns the handle and closes it once (close() is idempotent; destroy closes too). | ok |
| c-stdlib index | fs/file: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 180: - `fs/file`: A file is a resource: File opens it lazily, owns the handle and closes it once (close() is idempotent; destroy closes too).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/glob exists. | std/fs/glob.ok:1; own release `okkama man --format markdown --no-pager`, output line 181: - `fs/glob`: MatchingPaths snapshots every path below root that matches a relative glob pattern. | ok |
| c-stdlib index | fs/glob: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 181: - `fs/glob`: MatchingPaths snapshots every path below root that matches a relative glob pattern.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/link exists. | std/fs/link.ok:1; own release `okkama man --format markdown --no-pager`, output line 182: - `fs/link`: SymbolicLink is a path command object. | ok |
| c-stdlib index | fs/link: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 182: - `fs/link`: SymbolicLink is a path command object.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/lock exists. | std/fs/lock.ok:1; own release `okkama man --format markdown --no-pager`, output line 183: - `fs/lock`: Whole-file advisory locks. | ok |
| c-stdlib index | fs/lock: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 183: - `fs/lock`: Whole-file advisory locks.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/path exists. | std/fs/path.ok:1; own release `okkama man --format markdown --no-pager`, output line 184: - `fs/path`: Purely lexical paths for native and foreign path grammars. | ok |
| c-stdlib index | fs/path: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 184: - `fs/path`: Purely lexical paths for native and foreign path grammars.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/root exists. | std/fs/root.ok:1; own release `okkama man --format markdown --no-pager`, output line 185: - `fs/root`: Reads below one directory that cannot be led out of it: entries are reached by names, one at a time, and links are never followed. | ok |
| c-stdlib index | fs/root: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 185: - `fs/root`: Reads below one directory that cannot be led out of it: entries are reached by names, one at a time, and links are never followed.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/stat exists. | std/fs/stat.ok:1; own release `okkama man --format markdown --no-pager`, output line 186: - `fs/stat`: What the disk knows about an entry: its kind, size, permissions, times and identity. | ok |
| c-stdlib index | fs/stat: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 186: - `fs/stat`: What the disk knows about an entry: its kind, size, permissions, times and identity.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/temp exists. | std/fs/temp.ok:1; own release `okkama man --format markdown --no-pager`, output line 187: - `fs/temp`: Temporary resources are created eagerly with unpredictable names inside an explicitly supplied directory. | ok |
| c-stdlib index | fs/temp: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 187: - `fs/temp`: Temporary resources are created eagerly with unpredictable names inside an explicitly supplied directory.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module fs/watch exists. | std/fs/watch.ok:1; own release `okkama man --format markdown --no-pager`, output line 188: - `fs/watch`: FileWatch observes an existing file or directory without exposing blocking operating-system events through Cursor. | ok |
| c-stdlib index | fs/watch: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 188: - `fs/watch`: FileWatch observes an existing file or directory without exposing blocking operating-system events through Cursor.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module html/entities exists. | std/html/entities.ok:1; own release `okkama man --format markdown --no-pager`, output line 192: - `html/entities`: HTML escaping and unescaping of text. | ok |
| c-stdlib index | html/entities: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 192: - `html/entities`: HTML escaping and unescaping of text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module html/events exists. | std/html/events.ok:1; own release `okkama man --format markdown --no-pager`, output line 193: - `html/events`: A deterministic event tokenizer for one already available string. | ok |
| c-stdlib index | html/events: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 193: - `html/events`: A deterministic event tokenizer for one already available string.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/auth exists. | std/http/auth.ok:1; own release `okkama man --format markdown --no-pager`, output line 197: - `http/auth`: Client authentication: Basic (RFC 7617) and Bearer (RFC 6750) credentials, sent only inside a scope. | ok |
| c-stdlib index | http/auth: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 197: - `http/auth`: Client authentication: Basic (RFC 7617) and Bearer (RFC 6750) credentials, sent only inside a scope.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/auth_challenge exists. | std/http/auth_challenge.ok:1; own release `okkama man --format markdown --no-pager`, output line 198: - `http/auth_challenge`: WWW-Authenticate challenges (RFC 9110 §11): the schemes a server offers. | ok |
| c-stdlib index | http/auth_challenge: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 198: - `http/auth_challenge`: WWW-Authenticate challenges (RFC 9110 §11): the schemes a server offers.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/body exists. | std/http/body.ok:1; own release `okkama man --format markdown --no-pager`, output line 199: - `http/body`: Message bodies: what a request or response carries, read once or many times. | ok |
| c-stdlib index | http/body: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 199: - `http/body`: Message bodies: what a request or response carries, read once or many times.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/body_coding exists. | std/http/body_coding.ok:1; own release `okkama man --format markdown --no-pager`, output line 200: - `http/body_coding`: Bodies with a content coding applied as they are read (#186, #184): what a server sends as Content-Encoding: gzip or br, and what a client gets back from it. | ok |
| c-stdlib index | http/body_coding: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 200: - `http/body_coding`: Bodies with a content coding applied as they are read (#186, #184): what a server sends as Content-Encoding: gzip or br, and what a client gets back from it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cache exists. | std/http/cache.ok:1; own release `okkama man --format markdown --no-pager`, output line 201: - `http/cache`: A private HTTP cache around a client (RFC 9111). | ok |
| c-stdlib index | http/cache: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 201: - `http/cache`: A private HTTP cache around a client (RFC 9111).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cache_admission exists. | std/http/cache_admission.ok:1; own release `okkama man --format markdown --no-pager`, output line 202: - `http/cache_admission`: One request at a time per cache key: concurrent misses for one URL wait for the first to fill the cache. | ok |
| c-stdlib index | http/cache_admission: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 202: - `http/cache_admission`: One request at a time per cache key: concurrent misses for one URL wait for the first to fill the cache.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cache_control exists. | std/http/cache_control.ok:1; own release `okkama man --format markdown --no-pager`, output line 203: - `http/cache_control`: Cache-Control directives (RFC 9111 §5.2). | ok |
| c-stdlib index | http/cache_control: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 203: - `http/cache_control`: Cache-Control directives (RFC 9111 §5.2).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cache_freshness exists. | std/http/cache_freshness.ok:1; own release `okkama man --format markdown --no-pager`, output line 204: - `http/cache_freshness`: How old a cached response is and how long it stays fresh (RFC 9111 §4.2). | ok |
| c-stdlib index | http/cache_freshness: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 204: - `http/cache_freshness`: How old a cached response is and how long it stays fresh (RFC 9111 §4.2).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cache_memory exists. | std/http/cache_memory.ok:1; own release `okkama man --format markdown --no-pager`, output line 205: - `http/cache_memory`: Cached responses and a cache in memory. | ok |
| c-stdlib index | http/cache_memory: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 205: - `http/cache_memory`: Cached responses and a cache in memory.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cache_validation exists. | std/http/cache_validation.ok:1; own release `okkama man --format markdown --no-pager`, output line 206: - `http/cache_validation`: Revalidating a stale cached response (RFC 9111 §4.3): the conditional request, and the entry a 304 refreshes. | ok |
| c-stdlib index | http/cache_validation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 206: - `http/cache_validation`: Revalidating a stale cached response (RFC 9111 §4.3): the conditional request, and the entry a 304 refreshes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/client exists. | std/http/client.ok:1; own release `okkama man --format markdown --no-pager`, output line 207: - `http/client`: An HTTP client. | ok |
| c-stdlib index | http/client: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 207: - `http/client`: An HTTP client.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/client_policy exists. | std/http/client_policy.ok:1; own release `okkama man --format markdown --no-pager`, output line 208: - `http/client_policy`: What a client allows itself: limits, timeouts, protocols, connections and endpoints. | ok |
| c-stdlib index | http/client_policy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 208: - `http/client_policy`: What a client allows itself: limits, timeouts, protocols, connections and endpoints.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/client_protocols exists. | std/http/client_protocols.ok:1; own release `okkama man --format markdown --no-pager`, output line 209: - `http/client_protocols`: Which HTTP version a client speaks on a connection: what ALPN selected on TLS, or the configured one on cleartext. | ok |
| c-stdlib index | http/client_protocols: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 209: - `http/client_protocols`: Which HTTP version a client speaks on a connection: what ALPN selected on TLS, or the configured one on cleartext.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/client_request exists. | std/http/client_request.ok:1; own release `okkama man --format markdown --no-pager`, output line 210: - `http/client_request`: A request checked before it leaves: an absolute http or https URL and at most one Host, matching it. | ok |
| c-stdlib index | http/client_request: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 210: - `http/client_request`: A request checked before it leaves: an absolute http or https URL and at most one Host, matching it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/conditional exists. | std/http/conditional.ok:1; own release `okkama man --format markdown --no-pager`, output line 211: - `http/conditional`: Conditional and range requests (RFC 9110 §13, §14): entity tags and byte ranges. | ok |
| c-stdlib index | http/conditional: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 211: - `http/conditional`: Conditional and range requests (RFC 9110 §13, §14): entity tags and byte ranges.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/connection exists. | std/http/connection.ok:1; own release `okkama man --format markdown --no-pager`, output line 212: - `http/connection`: HTTP/1 connections for a client: TCP to an address already checked, racing the candidates a little apart, then TLS when the URL is https. | ok |
| c-stdlib index | http/connection: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 212: - `http/connection`: HTTP/1 connections for a client: TCP to an address already checked, racing the candidates a little apart, then TLS when the URL is https.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/content_coding exists. | std/http/content_coding.ok:1; own release `okkama man --format markdown --no-pager`, output line 213: - `http/content_coding`: Content codings (RFC 9110 §8.4): the names in Content-Encoding and Accept-Encoding. | ok |
| c-stdlib index | http/content_coding: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 213: - `http/content_coding`: Content codings (RFC 9110 §8.4): the names in Content-Encoding and Accept-Encoding.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/conversation exists. | std/http/conversation.ok:1; own release `okkama man --format markdown --no-pager`, output line 214: - `http/conversation`: Conversations: one connection speaking HTTP/1.1 or HTTP/2, as a client pool holds them. | ok |
| c-stdlib index | http/conversation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 214: - `http/conversation`: Conversations: one connection speaking HTTP/1.1 or HTTP/2, as a client pool holds them.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cookie exists. | std/http/cookie.ok:1; own release `okkama man --format markdown --no-pager`, output line 215: - `http/cookie`: Cookies (RFC 6265bis): Set-Cookie on the way out, Cookie on the way in. | ok |
| c-stdlib index | http/cookie: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 215: - `http/cookie`: Cookies (RFC 6265bis): Set-Cookie on the way out, Cookie on the way in.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cookie_client exists. | std/http/cookie_client.ok:1; own release `okkama man --format markdown --no-pager`, output line 216: - `http/cookie_client`: Sending and keeping cookies around a client. | ok |
| c-stdlib index | http/cookie_client: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 216: - `http/cookie_client`: Sending and keeping cookies around a client.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cookie_date exists. | std/http/cookie_date.ok:1; own release `okkama man --format markdown --no-pager`, output line 217: - `http/cookie_date`: Cookie dates: the forgiving Expires grammar of RFC 6265bis. | ok |
| c-stdlib index | http/cookie_date: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 217: - `http/cookie_date`: Cookie dates: the forgiving Expires grammar of RFC 6265bis.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cookie_jar exists. | std/http/cookie_jar.ok:1; own release `okkama man --format markdown --no-pager`, output line 218: - `http/cookie_jar`: Cookie jars: where a client keeps cookies between requests. | ok |
| c-stdlib index | http/cookie_jar: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 218: - `http/cookie_jar`: Cookie jars: where a client keeps cookies between requests.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/cookie_policy exists. | std/http/cookie_policy.ok:1; own release `okkama man --format markdown --no-pager`, output line 219: - `http/cookie_policy`: Which cookies go where: domain and path matching (RFC 6265bis) and the context of a request. | ok |
| c-stdlib index | http/cookie_policy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 219: - `http/cookie_policy`: Which cookies go where: domain and path matching (RFC 6265bis) and the context of a request.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/date exists. | std/http/date.ok:1; own release `okkama man --format markdown --no-pager`, output line 220: - `http/date`: HTTP dates (RFC 9110 §5.6.7): `Thu, 01 Jan 1970 00:00:00 GMT`. | ok |
| c-stdlib index | http/date: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 220: - `http/date`: HTTP dates (RFC 9110 §5.6.7): `Thu, 01 Jan 1970 00:00:00 GMT`.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/digest exists. | std/http/digest.ok:1; own release `okkama man --format markdown --no-pager`, output line 221: - `http/digest`: Digest authentication (RFC 7616) with SHA-256 and SHA-512-256, qop=auth. | ok |
| c-stdlib index | http/digest: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 221: - `http/digest`: Digest authentication (RFC 7616) with SHA-256 and SHA-512-256, qop=auth.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/endpoint exists. | std/http/endpoint.ok:1; own release `okkama man --format markdown --no-pager`, output line 222: - `http/endpoint`: Which addresses a client may connect to, checked after DNS and before the socket. | ok |
| c-stdlib index | http/endpoint: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 222: - `http/endpoint`: Which addresses a client may connect to, checked after DNS and before the socket.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/environment_proxy exists. | std/http/environment_proxy.ok:1; own release `okkama man --format markdown --no-pager`, output line 223: - `http/environment_proxy`: The proxy the environment names: http_proxy, https_proxy (or HTTPS_PROXY), all_proxy (or ALL_PROXY) and no_proxy (or NO_PROXY). | ok |
| c-stdlib index | http/environment_proxy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 223: - `http/environment_proxy`: The proxy the environment names: http_proxy, https_proxy (or HTTPS_PROXY), all_proxy (or ALL_PROXY) and no_proxy (or NO_PROXY).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/exchange exists. | std/http/exchange.ok:1; own release `okkama man --format markdown --no-pager`, output line 224: - `http/exchange`: What a client sends and gets back. | ok |
| c-stdlib index | http/exchange: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 224: - `http/exchange`: What a client sends and gets back.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/form exists. | std/http/form.ok:1; own release `okkama man --format markdown --no-pager`, output line 225: - `http/form`: Form bodies: `application/x-www-form-urlencoded` and `multipart/form-data` (RFC 7578). | ok |
| c-stdlib index | http/form: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 225: - `http/form`: Form bodies: `application/x-www-form-urlencoded` and `multipart/form-data` (RFC 7578).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/handler exists. | std/http/handler.ok:1; own release `okkama man --format markdown --no-pager`, output line 226: - `http/handler`: Handlers: what answers a request. | ok |
| c-stdlib index | http/handler: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 226: - `http/handler`: Handlers: what answers a request.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/header exists. | std/http/header.ok:1; own release `okkama man --format markdown --no-pager`, output line 227: - `http/header`: Header fields: names, values and the set of fields of a message. | ok |
| c-stdlib index | http/header: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 227: - `http/header`: Header fields: names, values and the set of fields of a message.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_body exists. | std/http/http1_body.ok:1; own release `okkama man --format markdown --no-pager`, output line 228: - `http/http1_body`: Reading an HTTP/1.1 body by its plan: fixed length, chunked with trailers, or until close. | ok |
| c-stdlib index | http/http1_body: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 228: - `http/http1_body`: Reading an HTTP/1.1 body by its plan: fixed length, chunked with trailers, or until close.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_body_check exists. | std/http/http1_body_check.ok:1; own release `okkama man --format markdown --no-pager`, output line 229: - `http/http1_body_check`: Checks a body against its framing plan before the head is written: a fixed length must match, a body must be within the limits. | ok |
| c-stdlib index | http/http1_body_check: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 229: - `http/http1_body_check`: Checks a body against its framing plan before the head is written: a fixed length must match, a body must be within the limits.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_body_writing exists. | std/http/http1_body_writing.ok:1; own release `okkama man --format markdown --no-pager`, output line 230: - `http/http1_body_writing`: Writing an HTTP/1.1 body by its plan: as is for a fixed length, in chunks with trailers for chunked. | ok |
| c-stdlib index | http/http1_body_writing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 230: - `http/http1_body_writing`: Writing an HTTP/1.1 body by its plan: as is for a fixed length, in chunks with trailers for chunked.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_chunk exists. | std/http/http1_chunk.ok:1; own release `okkama man --format markdown --no-pager`, output line 231: - `http/http1_chunk`: The pieces of chunked transfer coding (RFC 9112 §7.1): chunk size lines and trailer fields. | ok |
| c-stdlib index | http/http1_chunk: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 231: - `http/http1_chunk`: The pieces of chunked transfer coding (RFC 9112 §7.1): chunk size lines and trailer fields.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_continue exists. | std/http/http1_continue.ok:1; own release `okkama man --format markdown --no-pager`, output line 232: - `http/http1_continue`: `Expect: 100-continue` on the client side: the head goes first, the body after a 100; with no response within the wait, TimedOut and no body. | ok |
| c-stdlib index | http/http1_continue: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 232: - `http/http1_continue`: `Expect: 100-continue` on the client side: the head goes first, the body after a 100; with no response within the wait, TimedOut and no body.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_framing exists. | std/http/http1_framing.ok:1; own release `okkama man --format markdown --no-pager`, output line 233: - `http/http1_framing`: How long an HTTP/1.1 body is (RFC 9112 §6): none, Content-Length, chunked, until the connection closes, or a tunnel or upgrade after the head. | ok |
| c-stdlib index | http/http1_framing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 233: - `http/http1_framing`: How long an HTTP/1.1 body is (RFC 9112 §6): none, Content-Length, chunked, until the connection closes, or a tunnel or upgrade after the head.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_head exists. | std/http/http1_head.ok:1; own release `okkama man --format markdown --no-pager`, output line 234: - `http/http1_head`: HTTP/1.1 message heads (RFC 9112): the start line and the fields, read from text and checked. | ok |
| c-stdlib index | http/http1_head: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 234: - `http/http1_head`: HTTP/1.1 message heads (RFC 9112): the start line and the fields, read from text and checked.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_message_writing exists. | std/http/http1_message_writing.ok:1; own release `okkama man --format markdown --no-pager`, output line 235: - `http/http1_message_writing`: Writing whole HTTP/1.1 messages: head and body, in one write when the body is in memory. | ok |
| c-stdlib index | http/http1_message_writing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 235: - `http/http1_message_writing`: Writing whole HTTP/1.1 messages: head and body, in one write when the body is in memory.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_reading exists. | std/http/http1_reading.ok:1; own release `okkama man --format markdown --no-pager`, output line 236: - `http/http1_reading`: Reading HTTP/1.1 heads from a stream, keeping whatever was read past them. | ok |
| c-stdlib index | http/http1_reading: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 236: - `http/http1_reading`: Reading HTTP/1.1 heads from a stream, keeping whatever was read past them.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_session exists. | std/http/http1_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 237: - `http/http1_session`: One HTTP/1.1 client connection: one request at a time, no pipelining. | ok |
| c-stdlib index | http/http1_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 237: - `http/http1_session`: One HTTP/1.1 client connection: one request at a time, no pipelining.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http1_writing exists. | std/http/http1_writing.ok:1; own release `okkama man --format markdown --no-pager`, output line 238: - `http/http1_writing`: Writing HTTP/1.1 heads: checked and bounded before a single write. | ok |
| c-stdlib index | http/http1_writing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 238: - `http/http1_writing`: Writing HTTP/1.1 heads: checked and bounded before a single write.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http2_connection exists. | std/http/http2_connection.ok:1; own release `okkama man --format markdown --no-pager`, output line 239: - `http/http2_connection`: Opening HTTP/2 client connections (RFC 9113): prior knowledge over cleartext, or h2 selected by ALPN over TLS. | ok |
| c-stdlib index | http/http2_connection: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 239: - `http/http2_connection`: Opening HTTP/2 client connections (RFC 9113): prior knowledge over cleartext, or h2 selected by ALPN over TLS.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http2_server exists. | std/http/http2_server.ok:1; own release `okkama man --format markdown --no-pager`, output line 240: - `http/http2_server`: The server side of one HTTP/2 connection. | ok |
| c-stdlib index | http/http2_server: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 240: - `http/http2_server`: The server side of one HTTP/2 connection.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http2_session exists. | std/http/http2_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 241: - `http/http2_session`: The client side of one HTTP/2 connection: many requests at once on one socket, after the preface and settings. | ok |
| c-stdlib index | http/http2_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 241: - `http/http2_session`: The client side of one HTTP/2 connection: many requests at once on one socket, after the preface and settings.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http2_settings exists. | std/http/http2_settings.ok:1; own release `okkama man --format markdown --no-pager`, output line 242: - `http/http2_settings`: The SETTINGS this side advertises on an HTTP/2 connection. | ok |
| c-stdlib index | http/http2_settings: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 242: - `http/http2_settings`: The SETTINGS this side advertises on an HTTP/2 connection.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/http2_tls exists. | std/http/http2_tls.ok:1; own release `okkama man --format markdown --no-pager`, output line 243: - `http/http2_tls`: HTTP/2 over TLS needs `h2` selected by ALPN; the list offered is not enough. | ok |
| c-stdlib index | http/http2_tls: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 243: - `http/http2_tls`: HTTP/2 over TLS needs `h2` selected by ALPN; the list offered is not enough.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/media_type exists. | std/http/media_type.ok:1; own release `okkama man --format markdown --no-pager`, output line 270: - `http/media_type`: Media types as HTTP uses them (RFC 9110 §8.3.1): Content-Type and the like. | ok |
| c-stdlib index | http/media_type: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 270: - `http/media_type`: Media types as HTTP uses them (RFC 9110 §8.3.1): Content-Type and the like.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/message exists. | std/http/message.ok:1; own release `okkama man --format markdown --no-pager`, output line 271: - `http/message`: Requests and responses: a head (method, target, status, fields, version) and a body. | ok |
| c-stdlib index | http/message: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 271: - `http/message`: Requests and responses: a head (method, target, status, fields, version) and a body.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/method exists. | std/http/method.ok:1; own release `okkama man --format markdown --no-pager`, output line 272: - `http/method`: HTTP methods: those of RFC 9110 and PATCH (RFC 5789), and `other(name)` for an extension token. | ok |
| c-stdlib index | http/method: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 272: - `http/method`: HTTP methods: those of RFC 9110 and PATCH (RFC 5789), and `other(name)` for an extension token.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/negotiation exists. | std/http/negotiation.ok:1; own release `okkama man --format markdown --no-pager`, output line 273: - `http/negotiation`: Content negotiation (RFC 9110 §12): Accept, Accept-Encoding, Accept-Charset and Accept-Language. | ok |
| c-stdlib index | http/negotiation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 273: - `http/negotiation`: Content negotiation (RFC 9110 §12): Accept, Accept-Encoding, Accept-Charset and Accept-Language.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/proxy exists. | std/http/proxy.ok:1; own release `okkama man --format markdown --no-pager`, output line 274: - `http/proxy`: A client that goes through an HTTP proxy: http requests are forwarded, https ones tunnelled with CONNECT and verified end to end. | ok |
| c-stdlib index | http/proxy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 274: - `http/proxy`: A client that goes through an HTTP proxy: http requests are forwarded, https ones tunnelled with CONNECT and verified end to end.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/proxy_connection exists. | std/http/proxy_connection.ok:1; own release `okkama man --format markdown --no-pager`, output line 275: - `http/proxy_connection`: Connections through a proxy for one client pool. | ok |
| c-stdlib index | http/proxy_connection: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 275: - `http/proxy_connection`: Connections through a proxy for one client pool.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/proxy_policy exists. | std/http/proxy_policy.ok:1; own release `okkama man --format markdown --no-pager`, output line 276: - `http/proxy_policy`: An HTTP proxy and its credentials. | ok |
| c-stdlib index | http/proxy_policy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 276: - `http/proxy_policy`: An HTTP proxy and its credentials.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/proxy_request exists. | std/http/proxy_request.ok:1; own release `okkama man --format markdown --no-pager`, output line 277: - `http/proxy_request`: The requests a client sends to a proxy: a forwarded request in absolute form, or CONNECT for a tunnel. | ok |
| c-stdlib index | http/proxy_request: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 277: - `http/proxy_request`: The requests a client sends to a proxy: a forwarded request in absolute form, or CONNECT for a tunnel.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/proxy_tunnel exists. | std/http/proxy_tunnel.ok:1; own release `okkama man --format markdown --no-pager`, output line 278: - `http/proxy_tunnel`: A CONNECT tunnel on a proxy connection: the request, and the proxy's answer read byte by byte so that TLS can follow on the same stream. | ok |
| c-stdlib index | http/proxy_tunnel: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 278: - `http/proxy_tunnel`: A CONNECT tunnel on a proxy connection: the request, and the proxy's answer read byte by byte so that TLS can follow on the same stream.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/redirect exists. | std/http/redirect.ok:1; own release `okkama man --format markdown --no-pager`, output line 279: - `http/redirect`: Following redirects (RFC 9110 §15.4). | ok |
| c-stdlib index | http/redirect: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 279: - `http/redirect`: Following redirects (RFC 9110 §15.4).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/request_context exists. | std/http/request_context.ok:1; own release `okkama man --format markdown --no-pager`, output line 280: - `http/request_context`: What a handler knows about a request besides the request itself. | ok |
| c-stdlib index | http/request_context: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 280: - `http/request_context`: What a handler knows about a request besides the request itself.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/retry exists. | std/http/retry.ok:1; own release `okkama man --format markdown --no-pager`, output line 281: - `http/retry`: Sending a request once more when a reused connection closed before it answered. | ok |
| c-stdlib index | http/retry: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 281: - `http/retry`: Sending a request once more when a reused connection closed before it answered.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/robots exists. | std/http/robots.ok:1; own release `okkama man --format markdown --no-pager`, output line 282: - `http/robots`: robots.txt (RFC 9309): what a crawler may fetch. | ok |
| c-stdlib index | http/robots: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 282: - `http/robots`: robots.txt (RFC 9309): what a crawler may fetch.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/routing exists. | std/http/routing.ok:1; own release `okkama man --format markdown --no-pager`, output line 283: - `http/routing`: Routing: patterns, routes and a table that picks the handler. | ok |
| c-stdlib index | http/routing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 283: - `http/routing`: Routing: patterns, routes and a table that picks the handler.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/selected_connection exists. | std/http/selected_connection.ok:1; own release `okkama man --format markdown --no-pager`, output line 284: - `http/selected_connection`: Select an enabled conversation from actual ALPN, or explicit cleartext policy. | ok |
| c-stdlib index | http/selected_connection: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 284: - `http/selected_connection`: Select an enabled conversation from actual ALPN, or explicit cleartext policy.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/server exists. | std/http/server.ok:1; own release `okkama man --format markdown --no-pager`, output line 285: - `http/server`: An HTTP server: a listener, a handler and a policy. | ok |
| c-stdlib index | http/server: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 285: - `http/server`: An HTTP server: a listener, a handler and a policy.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/server_policy exists. | std/http/server_policy.ok:1; own release `okkama man --format markdown --no-pager`, output line 286: - `http/server_policy`: What a server allows itself: protocols, limits, timeouts, connections and ranges per request. | ok |
| c-stdlib index | http/server_policy: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 286: - `http/server_policy`: What a server allows itself: protocols, limits, timeouts, connections and ranges per request.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/sse exists. | std/http/sse.ok:1; own release `okkama man --format markdown --no-pager`, output line 287: - `http/sse`: Server-sent events (HTML Living Standard §9.2): `text/event-stream`. | ok |
| c-stdlib index | http/sse: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 287: - `http/sse`: Server-sent events (HTML Living Standard §9.2): `text/event-stream`.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/static exists. | std/http/static.ok:1; own release `okkama man --format markdown --no-pager`, output line 288: - `http/static`: Files from a directory, with validators, ranges and precompressed variants. | ok |
| c-stdlib index | http/static: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 288: - `http/static`: Files from a directory, with validators, ranges and precompressed variants.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/status exists. | std/http/status.ok:1; own release `okkama man --format markdown --no-pager`, output line 289: - `http/status`: HTTP status codes: a case for each code of the IANA registry, and `other(code)` for the rest of 100-599. | ok |
| c-stdlib index | http/status: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 289: - `http/status`: HTTP status codes: a case for each code of the IANA registry, and `other(code)` for the rest of 100-599.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/target exists. | std/http/target.ok:1; own release `okkama man --format markdown --no-pager`, output line 290: - `http/target`: Request targets (RFC 9112 §3.2): the four forms of the second word of a request line. | ok |
| c-stdlib index | http/target: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 290: - `http/target`: Request targets (RFC 9112 §3.2): the four forms of the second word of a request line.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/tls_session exists. | std/http/tls_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 291: - `http/tls_session`: HTTP/1.1 over a verified TLS connection, once ALPN agrees: `http/1.1`, or no ALPN at all. | ok |
| c-stdlib index | http/tls_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 291: - `http/tls_session`: HTTP/1.1 over a verified TLS connection, once ALPN agrees: `http/1.1`, or no ALPN at all.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/token exists. | std/http/token.ok:1; own release `okkama man --format markdown --no-pager`, output line 292: - `http/token`: Tokens (RFC 9110 §5.6.2): the words of HTTP. | ok |
| c-stdlib index | http/token: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 292: - `http/token`: Tokens (RFC 9110 §5.6.2): the words of HTTP.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/transport_observation exists. | std/http/transport_observation.ok:1; own release `okkama man --format markdown --no-pager`, output line 293: - `http/transport_observation`: Whether a response started to arrive on an HTTP/1 connection. | ok |
| c-stdlib index | http/transport_observation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 293: - `http/transport_observation`: Whether a response started to arrive on an HTTP/1 connection.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/version exists. | std/http/version.ok:1; own release `okkama man --format markdown --no-pager`, output line 294: - `http/version`: HTTP versions, and the `HTTP/1.x` text of HTTP/1 message lines. | ok |
| c-stdlib index | http/version: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 294: - `http/version`: HTTP versions, and the `HTTP/1.x` text of HTTP/1 message lines.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/websocket exists. | std/http/websocket.ok:1; own release `okkama man --format markdown --no-pager`, output line 295: - `http/websocket`: WebSocket connections (RFC 6455): messages, limits and close codes. | ok |
| c-stdlib index | http/websocket: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 295: - `http/websocket`: WebSocket connections (RFC 6455): messages, limits and close codes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/websocket_client exists. | std/http/websocket_client.ok:1; own release `okkama man --format markdown --no-pager`, output line 296: - `http/websocket_client`: Opening a WebSocket connection as a client. | ok |
| c-stdlib index | http/websocket_client: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 296: - `http/websocket_client`: Opening a WebSocket connection as a client.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/websocket_handshake exists. | std/http/websocket_handshake.ok:1; own release `okkama man --format markdown --no-pager`, output line 297: - `http/websocket_handshake`: The WebSocket opening handshake (RFC 6455 §4): the client's Upgrade request, the server's 101, and subprotocols. | ok |
| c-stdlib index | http/websocket_handshake: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 297: - `http/websocket_handshake`: The WebSocket opening handshake (RFC 6455 §4): the client's Upgrade request, the server's 101, and subprotocols.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/websocket_origin exists. | std/http/websocket_origin.ok:1; own release `okkama man --format markdown --no-pager`, output line 298: - `http/websocket_origin`: Whether a WebSocket upgrade may come from its Origin. | ok |
| c-stdlib index | http/websocket_origin: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 298: - `http/websocket_origin`: Whether a WebSocket upgrade may come from its Origin.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/websocket_server exists. | std/http/websocket_server.ok:1; own release `okkama man --format markdown --no-pager`, output line 299: - `http/websocket_server`: Accepting WebSocket upgrades on a server. | ok |
| c-stdlib index | http/websocket_server: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 299: - `http/websocket_server`: Accepting WebSocket upgrades on a server.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/websocket_session exists. | std/http/websocket_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 300: - `http/websocket_session`: Dedicated upgraded transport owner. | ok |
| c-stdlib index | http/websocket_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 300: - `http/websocket_session`: Dedicated upgraded transport owner.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module http/xmlrpc exists. | std/http/xmlrpc.ok:1; own release `okkama man --format markdown --no-pager`, output line 301: - `http/xmlrpc`: XML-RPC over HTTP: values, calls, a client and a handler. | ok |
| c-stdlib index | http/xmlrpc: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 301: - `http/xmlrpc`: XML-RPC over HTTP: values, calls, a client and a handler.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module i18n/catalog exists. | std/i18n/catalog.ok:1; own release `okkama man --format markdown --no-pager`, output line 305: - `i18n/catalog`: Message catalogs: translated text looked up by key, with plural forms. | ok |
| c-stdlib index | i18n/catalog: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 305: - `i18n/catalog`: Message catalogs: translated text looked up by key, with plural forms.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module i18n/gettext exists. | std/i18n/gettext.ok:1; own release `okkama man --format markdown --no-pager`, output line 306: - `i18n/gettext`: GNU gettext catalogs: PO text and compiled MO files. | ok |
| c-stdlib index | i18n/gettext: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 306: - `i18n/gettext`: GNU gettext catalogs: PO text and compiled MO files.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module i18n/operands exists. | std/i18n/operands.ok:1; own release `okkama man --format markdown --no-pager`, output line 307: - `i18n/operands`: The operands CLDR plural rules ask about a number (n, i, v, w, f, t, e). | ok |
| c-stdlib index | i18n/operands: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 307: - `i18n/operands`: The operands CLDR plural rules ask about a number (n, i, v, w, f, t, e).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module i18n/plural exists. | std/i18n/plural.ok:1; own release `okkama man --format markdown --no-pager`, output line 308: - `i18n/plural`: Plural categories CLDR: which form of a word a number takes in a language. | ok |
| c-stdlib index | i18n/plural: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 308: - `i18n/plural`: Plural categories CLDR: which form of a word a number takes in a language.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/buffer exists. | std/io/buffer.ok:1; own release `okkama man --format markdown --no-pager`, output line 312: - `io/buffer`: Bytes in memory, read, written and observed through separate views. | ok |
| c-stdlib index | io/buffer: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 312: - `io/buffer`: Bytes in memory, read, written and observed through separate views.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/decorators exists. | std/io/decorators.ok:1; own release `okkama man --format markdown --no-pager`, output line 313: - `io/decorators`: Readers and writers that wrap others: read ahead, stop at a limit, read one source after another, write to several outputs, or write nowhere. | ok |
| c-stdlib index | io/decorators: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 313: - `io/decorators`: Readers and writers that wrap others: read ahead, stop at a limit, read one source after another, write to several outputs, or write nowhere.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/input exists. | std/io/input.ok:1; own release `okkama man --format markdown --no-pager`, output line 314: - `io/input`: Buffered reading of an asynchronous byte stream, for protocol parsers. | ok |
| c-stdlib index | io/input: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 314: - `io/input`: Buffered reading of an asynchronous byte stream, for protocol parsers.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/stdin exists. | std/io/stdin.ok:1; own release `okkama man --format markdown --no-pager`, output line 315: - `io/stdin`: The process input, as lines of text or as bytes (#221). | ok |
| c-stdlib index | io/stdin: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 315: - `io/stdin`: The process input, as lines of text or as bytes (#221).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/stdout exists. | std/io/stdout.ok:1; own release `okkama man --format markdown --no-pager`, output line 316: - `io/stdout`: The process's standard output and standard error. | ok |
| c-stdlib index | io/stdout: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 316: - `io/stdout`: The process's standard output and standard error.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/stream exists. | std/io/stream.ok:1; own release `okkama man --format markdown --no-pager`, output line 317: - `io/stream`: The roles every byte and text stream of std plays: Reading and Writing for bytes, AsyncReading and AsyncWriting for streams that wait, ReadingText and WritingText for text, ByteSource for something that has bytes, and Closing. | ok |
| c-stdlib index | io/stream: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 317: - `io/stream`: The roles every byte and text stream of std plays: Reading and Writing for bytes, AsyncReading and AsyncWriting for streams that wait, ReadingText and WritingText for text, ByteSource for something that has bytes, and Closing.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/text exists. | std/io/text.ok:1; own release `okkama man --format markdown --no-pager`, output line 318: - `io/text`: Text written to any byte output as UTF-8. | ok |
| c-stdlib index | io/text: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 318: - `io/text`: Text written to any byte output as UTF-8.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module io/transfer exists. | std/io/transfer.ok:1; own release `okkama man --format markdown --no-pager`, output line 319: - `io/transfer`: A source read to its end, and bytes carried from a source to a destination (#130), so that modules stop repeating the read loop: | ok |
| c-stdlib index | io/transfer: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 319: - `io/transfer`: A source read to its end, and bytes carried from a source to a destination (#130), so that modules stop repeating the read loop:; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module json exists. | std/json.ok:1; own release `okkama man --format markdown --no-pager`, output line 323: - `json`: JSON values: one immutable Json, parsed or built in code, read without casts and written by the runtime in one call. | ok |
| c-stdlib index | json: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 323: - `json`: JSON values: one immutable Json, parsed or built in code, read without casts and written by the runtime in one call.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/case exists. | std/locale/case.ok:1; own release `okkama man --format markdown --no-pager`, output line 327: - `locale/case`: Text in the case a language writes it. | ok |
| c-stdlib index | locale/case: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 327: - `locale/case`: Text in the case a language writes it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/collation exists. | std/locale/collation.ok:1; own release `okkama man --format markdown --no-pager`, output line 328: - `locale/collation`: Sorting text as a language does (Unicode Collation Algorithm, CLDR tailorings). | ok |
| c-stdlib index | locale/collation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 328: - `locale/collation`: Sorting text as a language does (Unicode Collation Algorithm, CLDR tailorings).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/currency exists. | std/locale/currency.ok:1; own release `okkama man --format markdown --no-pager`, output line 329: - `locale/currency`: Money in a locale's way: symbol, digits, accounting brackets. | ok |
| c-stdlib index | locale/currency: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 329: - `locale/currency`: Money in a locale's way: symbol, digits, accounting brackets.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/data exists. | std/locale/data.ok:1; own release `okkama man --format markdown --no-pager`, output line 330: - `locale/data`: The locale data shipped with std: its versions, and the fallback chain of a locale. | ok |
| c-stdlib index | locale/data: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 330: - `locale/data`: The locale data shipped with std: its versions, and the fallback chain of a locale.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/date_time exists. | std/locale/date_time.ok:1; own release `okkama man --format markdown --no-pager`, output line 331: - `locale/date_time`: Dates and times as a locale writes them (CLDR Gregorian styles). | ok |
| c-stdlib index | locale/date_time: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 331: - `locale/date_time`: Dates and times as a locale writes them (CLDR Gregorian styles).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/likely exists. | std/locale/likely.ok:1; own release `okkama man --format markdown --no-pager`, output line 343: - `locale/likely`: Likely subtags (CLDR): the script and region a language most likely means. | ok |
| c-stdlib index | locale/likely: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 343: - `locale/likely`: Likely subtags (CLDR): the script and region a language most likely means.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/list exists. | std/locale/list.ok:1; own release `okkama man --format markdown --no-pager`, output line 344: - `locale/list`: Lists in words: "tea, milk and bread", "tea, milk ou bread". | ok |
| c-stdlib index | locale/list: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 344: - `locale/list`: Lists in words: "tea, milk and bread", "tea, milk ou bread".; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/match exists. | std/locale/match.ok:1; own release `okkama man --format markdown --no-pager`, output line 345: - `locale/match`: Choosing a locale from what a user asks for (RFC 4647). | ok |
| c-stdlib index | locale/match: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 345: - `locale/match`: Choosing a locale from what a user asks for (RFC 4647).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/number exists. | std/locale/number.ok:1; own release `okkama man --format markdown --no-pager`, output line 346: - `locale/number`: Numbers as a locale writes them, and read back (CLDR 46.1). | ok |
| c-stdlib index | locale/number: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 346: - `locale/number`: Numbers as a locale writes them, and read back (CLDR 46.1).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/system exists. | std/locale/system.ok:1; own release `okkama man --format markdown --no-pager`, output line 347: - `locale/system`: The locales a user prefers, from the operating system and the environment. | ok |
| c-stdlib index | locale/system: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 347: - `locale/system`: The locales a user prefers, from the operating system and the environment.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module locale/tag exists. | std/locale/tag.ok:1; own release `okkama man --format markdown --no-pager`, output line 348: - `locale/tag`: Locales: BCP 47 language tags (RFC 5646), checked and canonical. | ok |
| c-stdlib index | locale/tag: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 348: - `locale/tag`: Locales: BCP 47 language tags (RFC 5646), checked and canonical.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging exists. | std/logging.ok:1; own release `okkama man --format markdown --no-pager`, output line 352: - `logging`: Application logging. | ok |
| c-stdlib index | logging: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 352: - `logging`: Application logging.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/enrichment exists. | std/logging/enrichment.ok:1; own release `okkama man --format markdown --no-pager`, output line 356: - `logging/enrichment`: Loggers that add fields to every record, or log under a child name. | ok |
| c-stdlib index | logging/enrichment: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 356: - `logging/enrichment`: Loggers that add fields to every record, or log under a child name.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/field exists. | std/logging/field.ok:1; own release `okkama man --format markdown --no-pager`, output line 357: - `logging/field`: Structured fields of log records: JSON members. | ok |
| c-stdlib index | logging/field: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 357: - `logging/field`: Structured fields of log records: JSON members.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/file exists. | std/logging/file.ok:1; own release `okkama man --format markdown --no-pager`, output line 358: - `logging/file`: Log files: appended to, flushed or synced as told, reopened after outside rotation. | ok |
| c-stdlib index | logging/file: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 358: - `logging/file`: Log files: appended to, flushed or synced as told, reopened after outside rotation.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/filter exists. | std/logging/filter.ok:1; own release `okkama man --format markdown --no-pager`, output line 359: - `logging/filter`: Which records pass: a level per logger name, the longest name winning. | ok |
| c-stdlib index | logging/filter: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 359: - `logging/filter`: Which records pass: a level per logger name, the longest name winning.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/level exists. | std/logging/level.ok:1; own release `okkama man --format markdown --no-pager`, output line 360: - `logging/level`: Log levels, from debug to critical. | ok |
| c-stdlib index | logging/level: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 360: - `logging/level`: Log levels, from debug to critical.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/line exists. | std/logging/line.ok:1; own release `okkama man --format markdown --no-pager`, output line 361: - `logging/line`: Log records as lines: text for people, JSON for machines. | ok |
| c-stdlib index | logging/line: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 361: - `logging/line`: Log records as lines: text for people, JSON for machines.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/logger exists. | std/logging/logger.ok:1; own release `okkama man --format markdown --no-pager`, output line 362: - `logging/logger`: A logger for an application (#181): text lines to standard error, info and above, without waiting for the sink, unless told otherwise. | ok |
| c-stdlib index | logging/logger: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 362: - `logging/logger`: A logger for an application (#181): text lines to standard error, info and above, without waiting for the sink, unless told otherwise.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/name exists. | std/logging/name.ok:1; own release `okkama man --format markdown --no-pager`, output line 363: - `logging/name`: Logger names: dotted segments, `shop.db.pool`. | ok |
| c-stdlib index | logging/name: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 363: - `logging/name`: Logger names: dotted segments, `shop.db.pool`.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/named exists. | std/logging/named.ok:1; own release `okkama man --format markdown --no-pager`, output line 364: - `logging/named`: Named loggers with their clock, fixed fields and process id; Logger is the short form. | ok |
| c-stdlib index | logging/named: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 364: - `logging/named`: Named loggers with their clock, fixed fields and process id; Logger is the short form.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/queue exists. | std/logging/queue.ok:1; own release `okkama man --format markdown --no-pager`, output line 365: - `logging/queue`: Writing records in the background through a bounded queue. | ok |
| c-stdlib index | logging/queue: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 365: - `logging/queue`: Writing records in the background through a bounded queue.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/record exists. | std/logging/record.ok:1; own release `okkama man --format markdown --no-pager`, output line 366: - `logging/record`: Log records: when, how important, the message, the logger's context and an optional cause. | ok |
| c-stdlib index | logging/record: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 366: - `logging/record`: Log records: when, how important, the message, the logger's context and an optional cause.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/redact exists. | std/logging/redact.ok:1; own release `okkama man --format markdown --no-pager`, output line 367: - `logging/redact`: Hiding secrets in log records before they are written. | ok |
| c-stdlib index | logging/redact: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 367: - `logging/redact`: Hiding secrets in log records before they are written.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/rotation exists. | std/logging/rotation.ok:1; own release `okkama man --format markdown --no-pager`, output line 368: - `logging/rotation`: Log files that rotate by size or by time, keeping some backups. | ok |
| c-stdlib index | logging/rotation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 368: - `logging/rotation`: Log files that rotate by size or by time, keeping some backups.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/stream exists. | std/logging/stream.ok:1; own release `okkama man --format markdown --no-pager`, output line 369: - `logging/stream`: Writing records as lines to a stream or a terminal. | ok |
| c-stdlib index | logging/stream: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 369: - `logging/stream`: Writing records as lines to a stream or a terminal.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/syslog exists. | std/logging/syslog.ok:1; own release `okkama man --format markdown --no-pager`, output line 370: - `logging/syslog`: Syslog over UDP (RFC 5424). | ok |
| c-stdlib index | logging/syslog: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 370: - `logging/syslog`: Syslog over UDP (RFC 5424).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module logging/write exists. | std/logging/write.ok:1; own release `okkama man --format markdown --no-pager`, output line 371: - `logging/write`: Destinations of log records, and ways to combine them. | ok |
| c-stdlib index | logging/write: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 371: - `logging/write`: Destinations of log records, and ways to combine them.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap exists. | std/mail/imap.ok:1; own release `okkama man --format markdown --no-pager`, output line 375: - `mail/imap`: IMAP capabilities (RFC 3501, RFC 9051): what a CAPABILITY response advertises. | ok |
| c-stdlib index | mail/imap: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 375: - `mail/imap`: IMAP capabilities (RFC 3501, RFC 9051): what a CAPABILITY response advertises.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_command exists. | std/mail/imap_command.ok:1; own release `okkama man --format markdown --no-pager`, output line 376: - `mail/imap_command`: IMAP commands as values: a closed set, built from typed arguments and never from raw text. | ok |
| c-stdlib index | mail/imap_command: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 376: - `mail/imap_command`: IMAP commands as values: a closed set, built from typed arguments and never from raw text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_command_reading exists. | std/mail/imap_command_reading.ok:1; own release `okkama man --format markdown --no-pager`, output line 377: - `mail/imap_command_reading`: Reading every response of one command up to its tagged completion. | ok |
| c-stdlib index | mail/imap_command_reading: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 377: - `mail/imap_command_reading`: Reading every response of one command up to its tagged completion.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_data exists. | std/mail/imap_data.ok:1; own release `okkama man --format markdown --no-pager`, output line 378: - `mail/imap_data`: The structure of an untagged response: atoms, quoted strings, literals and parenthesized lists. | ok |
| c-stdlib index | mail/imap_data: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 378: - `mail/imap_data`: The structure of an untagged response: atoms, quoted strings, literals and parenthesized lists.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_exchange exists. | std/mail/imap_exchange.ok:1; own release `okkama man --format markdown --no-pager`, output line 379: - `mail/imap_exchange`: The command channel of an IMAP connection: tags, literals, responses in order. | ok |
| c-stdlib index | mail/imap_exchange: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 379: - `mail/imap_exchange`: The command channel of an IMAP connection: tags, literals, responses in order.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_message exists. | std/mail/imap_message.ok:1; own release `okkama man --format markdown --no-pager`, output line 380: - `mail/imap_message`: What a FETCH brought back about a message. | ok |
| c-stdlib index | mail/imap_message: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 380: - `mail/imap_message`: What a FETCH brought back about a message.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_metadata exists. | std/mail/imap_metadata.ok:1; own release `okkama man --format markdown --no-pager`, output line 381: - `mail/imap_metadata`: Values read out of IMAP responses: response codes, LIST entries, flags, UID ranges and SEARCH results. | ok |
| c-stdlib index | mail/imap_metadata: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 381: - `mail/imap_metadata`: Values read out of IMAP responses: response codes, LIST entries, flags, UID ranges and SEARCH results.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_name exists. | std/mail/imap_name.ok:1; own release `okkama man --format markdown --no-pager`, output line 382: - `mail/imap_name`: IMAP mailbox names and their modified UTF-7 (RFC 3501 §5.1.3). | ok |
| c-stdlib index | mail/imap_name: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 382: - `mail/imap_name`: IMAP mailbox names and their modified UTF-7 (RFC 3501 §5.1.3).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_reading exists. | std/mail/imap_reading.ok:1; own release `okkama man --format markdown --no-pager`, output line 383: - `mail/imap_reading`: Reading one IMAP response from a stream, literals included, keeping the bytes read past it. | ok |
| c-stdlib index | mail/imap_reading: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 383: - `mail/imap_reading`: Reading one IMAP response from a stream, literals included, keeping the bytes read past it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_response exists. | std/mail/imap_response.ok:1; own release `okkama man --format markdown --no-pager`, output line 384: - `mail/imap_response`: IMAP server responses: tagged, untagged or continuation, with their literals framed (RFC 9051 §7). | ok |
| c-stdlib index | mail/imap_response: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 384: - `mail/imap_response`: IMAP server responses: tagged, untagged or continuation, with their literals framed (RFC 9051 §7).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_search exists. | std/mail/imap_search.ok:1; own release `okkama man --format markdown --no-pager`, output line 385: - `mail/imap_search`: What to search for, as values: never as raw SEARCH text. | ok |
| c-stdlib index | mail/imap_search: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 385: - `mail/imap_search`: What to search for, as values: never as raw SEARCH text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_session exists. | std/mail/imap_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 386: - `mail/imap_session`: An IMAP session after login: mailboxes, searching, fetching, flags, copies and moves, IDLE. | ok |
| c-stdlib index | mail/imap_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 386: - `mail/imap_session`: An IMAP session after login: mailboxes, searching, fetching, flags, copies and moves, IDLE.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_state exists. | std/mail/imap_state.ok:1; own release `okkama man --format markdown --no-pager`, output line 387: - `mail/imap_state`: What SELECT or EXAMINE reports about a mailbox, kept up to date by later responses. | ok |
| c-stdlib index | mail/imap_state: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 387: - `mail/imap_state`: What SELECT or EXAMINE reports about a mailbox, kept up to date by later responses.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/imap_uid exists. | std/mail/imap_uid.ok:1; own release `okkama man --format markdown --no-pager`, output line 388: - `mail/imap_uid`: IMAP message numbers and UIDs: different types, so they cannot be mixed. | ok |
| c-stdlib index | mail/imap_uid: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 388: - `mail/imap_uid`: IMAP message numbers and UIDs: different types, so they cannot be mixed.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/mailbox exists. | std/mail/mailbox.ok:1; own release `okkama man --format markdown --no-pager`, output line 389: - `mail/mailbox`: Message flags, stored messages and Maildir folders. | ok |
| c-stdlib index | mail/mailbox: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 389: - `mail/mailbox`: Message flags, stored messages and Maildir folders.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/mbox exists. | std/mail/mbox.ok:1; own release `okkama man --format markdown --no-pager`, output line 390: - `mail/mbox`: mbox archives in the mboxrd flavour: messages one after another, each behind a `From ` line. | ok |
| c-stdlib index | mail/mbox: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 390: - `mail/mbox`: mbox archives in the mboxrd flavour: messages one after another, each behind a `From ` line.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/mbox_store exists. | std/mail/mbox_store.ok:1; own release `okkama man --format markdown --no-pager`, output line 391: - `mail/mbox_store`: An mbox file changed in place, under a lock. | ok |
| c-stdlib index | mail/mbox_store: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 391: - `mail/mbox_store`: An mbox file changed in place, under a lock.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/message exists. | std/mail/message.ok:1; own release `okkama man --format markdown --no-pager`, output line 392: - `mail/message`: E-mail messages (RFC 5322 with MIME): built, rendered, parsed. | ok |
| c-stdlib index | mail/message: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 392: - `mail/message`: E-mail messages (RFC 5322 with MIME): built, rendered, parsed.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/pop3 exists. | std/mail/pop3.ok:1; own release `okkama man --format markdown --no-pager`, output line 393: - `mail/pop3`: POP3 values (RFC 1939, RFC 2449): message numbers, unique ids, listings and capabilities. | ok |
| c-stdlib index | mail/pop3: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 393: - `mail/pop3`: POP3 values (RFC 1939, RFC 2449): message numbers, unique ids, listings and capabilities.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/pop3_reading exists. | std/mail/pop3_reading.ok:1; own release `okkama man --format markdown --no-pager`, output line 394: - `mail/pop3_reading`: Reading one POP3 reply from a stream, keeping the bytes read past it. | ok |
| c-stdlib index | mail/pop3_reading: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 394: - `mail/pop3_reading`: Reading one POP3 reply from a stream, keeping the bytes read past it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/pop3_reply exists. | std/mail/pop3_reply.ok:1; own release `okkama man --format markdown --no-pager`, output line 395: - `mail/pop3_reply`: POP3 replies: `+OK` or `-ERR`, and for some commands a multiline body ended by a lone dot. | ok |
| c-stdlib index | mail/pop3_reply: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 395: - `mail/pop3_reply`: POP3 replies: `+OK` or `-ERR`, and for some commands a multiline body ended by a lone dot.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/pop3_session exists. | std/mail/pop3_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 396: - `mail/pop3_session`: A POP3 session in the TRANSACTION state: listing, fetching and deleting messages. | ok |
| c-stdlib index | mail/pop3_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 396: - `mail/pop3_session`: A POP3 session in the TRANSACTION state: listing, fetching and deleting messages.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/smtp exists. | std/mail/smtp.ok:1; own release `okkama man --format markdown --no-pager`, output line 397: - `mail/smtp`: SMTP server capabilities: what an EHLO reply advertises (RFC 5321 §4.1.1.1). | ok |
| c-stdlib index | mail/smtp: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 397: - `mail/smtp`: SMTP server capabilities: what an EHLO reply advertises (RFC 5321 §4.1.1.1).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/smtp_data exists. | std/mail/smtp_data.ok:1; own release `okkama man --format markdown --no-pager`, output line 398: - `mail/smtp_data`: The DATA content of an SMTP transaction: a message made ready to send. | ok |
| c-stdlib index | mail/smtp_data: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 398: - `mail/smtp_data`: The DATA content of an SMTP transaction: a message made ready to send.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/smtp_reading exists. | std/mail/smtp_reading.ok:1; own release `okkama man --format markdown --no-pager`, output line 399: - `mail/smtp_reading`: Reading one SMTP reply from a stream, keeping the bytes read past it. | ok |
| c-stdlib index | mail/smtp_reading: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 399: - `mail/smtp_reading`: Reading one SMTP reply from a stream, keeping the bytes read past it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/smtp_reply exists. | std/mail/smtp_reply.ok:1; own release `okkama man --format markdown --no-pager`, output line 400: - `mail/smtp_reply`: SMTP replies (RFC 5321 §4.2): a code and lines of text. | ok |
| c-stdlib index | mail/smtp_reply: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 400: - `mail/smtp_reply`: SMTP replies (RFC 5321 §4.2): a code and lines of text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mail/smtp_session exists. | std/mail/smtp_session.ok:1; own release `okkama man --format markdown --no-pager`, output line 401: - `mail/smtp_session`: Sending e-mail: an SMTP submission client (RFC 5321, RFC 6409). | ok |
| c-stdlib index | mail/smtp_session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 401: - `mail/smtp_session`: Sending e-mail: an SMTP submission client (RFC 5321, RFC 6409).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module math/aggregate exists. | std/math/aggregate.ok:1; own release `okkama man --format markdown --no-pager`, output line 405: - `math/aggregate`: One-pass aggregates over Iterating values. | ok |
| c-stdlib index | math/aggregate: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 405: - `math/aggregate`: One-pass aggregates over Iterating values.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module math/constants exists. | std/math/constants.ok:1; own release `okkama man --format markdown --no-pager`, output line 406: - `math/constants`: Finite mathematical constants, as module constants (#153): | ok |
| c-stdlib index | math/constants: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 406: - `math/constants`: Finite mathematical constants, as module constants (#153):; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module math/decimal exists. | std/math/decimal.ok:1; own release `okkama man --format markdown --no-pager`, output line 407: - `math/decimal`: Exact immutable decimal value. | ok |
| c-stdlib index | math/decimal: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 407: - `math/decimal`: Exact immutable decimal value.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module math/rounding exists. | std/math/rounding.ok:1; own release `okkama man --format markdown --no-pager`, output line 408: - `math/rounding`: How a number is rounded to fewer digits. | ok |
| c-stdlib index | math/rounding: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 408: - `math/rounding`: How a number is rounded to fewer digits.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module message/header exists. | std/message/header.ok:1; own release `okkama man --format markdown --no-pager`, output line 412: - `message/header`: Header fields of Internet messages (RFC 5322): mail and MIME parts use them. | ok |
| c-stdlib index | message/header: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 412: - `message/header`: Header fields of Internet messages (RFC 5322): mail and MIME parts use them.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mime/disposition exists. | std/mime/disposition.ok:1; own release `okkama man --format markdown --no-pager`, output line 416: - `mime/disposition`: Content-Disposition (RFC 6266, RFC 2183): inline or attachment, and a file name. | ok |
| c-stdlib index | mime/disposition: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 416: - `mime/disposition`: Content-Disposition (RFC 6266, RFC 2183): inline or attachment, and a file name.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mime/media_type exists. | std/mime/media_type.ok:1; own release `okkama man --format markdown --no-pager`, output line 417: - `mime/media_type`: Media types (RFC 2045, RFC 6838) and their parameters. | ok |
| c-stdlib index | mime/media_type: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 417: - `mime/media_type`: Media types (RFC 2045, RFC 6838) and their parameters.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mime/part exists. | std/mime/part.ok:1; own release `okkama man --format markdown --no-pager`, output line 418: - `mime/part`: MIME messages and parts (RFC 2045, RFC 2046): bodies, multipart bodies, parsing and writing. | ok |
| c-stdlib index | mime/part: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 418: - `mime/part`: MIME messages and parts (RFC 2045, RFC 2046): bodies, multipart bodies, parsing and writing.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mime/transfer exists. | std/mime/transfer.ok:1; own release `okkama man --format markdown --no-pager`, output line 419: - `mime/transfer`: Content-Transfer-Encoding (RFC 2045): base64 and quoted-printable for 7-bit transports. | ok |
| c-stdlib index | mime/transfer: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 419: - `mime/transfer`: Content-Transfer-Encoding (RFC 2045): base64 and quoted-printable for 7-bit transports.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mime/types exists. | std/mime/types.ok:1; own release `okkama man --format markdown --no-pager`, output line 420: - `mime/types`: Media types guessed from file name extensions. | ok |
| c-stdlib index | mime/types: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 420: - `mime/types`: Media types guessed from file name extensions.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module mime/word exists. | std/mime/word.ok:1; own release `okkama man --format markdown --no-pager`, output line 421: - `mime/word`: RFC 2047 encoded words, for non-ASCII text in mail header fields. | ok |
| c-stdlib index | mime/word: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 421: - `mime/word`: RFC 2047 encoded words, for non-ASCII text in mail header fields.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/dns exists. | std/net/dns.ok:1; own release `okkama man --format markdown --no-pager`, output line 425: - `net/dns`: Names to addresses and back. | ok |
| c-stdlib index | net/dns: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 425: - `net/dns`: Names to addresses and back.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/endpoint exists. | std/net/endpoint.ok:1; own release `okkama man --format markdown --no-pager`, output line 426: - `net/endpoint`: Where to connect: a host name or an address, and a port. | ok |
| c-stdlib index | net/endpoint: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 426: - `net/endpoint`: Where to connect: a host name or an address, and a port.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/failure exists. | std/net/failure.ok:1; own release `okkama man --format markdown --no-pager`, output line 427: - `net/failure`: What went wrong with a connection, as one kind code takes it apart by. | ok |
| c-stdlib index | net/failure: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 427: - `net/failure`: What went wrong with a connection, as one kind code takes it apart by.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/interface exists. | std/net/interface.ok:1; own release `okkama man --format markdown --no-pager`, output line 428: - `net/interface`: Immutable observation of one interface, supplied by a provider or a fixture. | ok |
| c-stdlib index | net/interface: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 428: - `net/interface`: Immutable observation of one interface, supplied by a provider or a fixture.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/ip exists. | std/net/ip.ok:1; own release `okkama man --format markdown --no-pager`, output line 429: - `net/ip`: IP addresses and networks, IPv4 and IPv6. | ok |
| c-stdlib index | net/ip: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 429: - `net/ip`: IP addresses and networks, IPv4 and IPv6.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/ip_registry exists. | std/net/ip_registry.ok:1; own release `okkama man --format markdown --no-pager`, output line 430: - `net/ip_registry`: The IANA special-purpose address registries, built in; IpAddress.properties() reads them. | ok |
| c-stdlib index | net/ip_registry: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 430: - `net/ip_registry`: The IANA special-purpose address registries, built in; IpAddress.properties() reads them.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/multicast exists. | std/net/multicast.ok:1; own release `okkama man --format markdown --no-pager`, output line 431: - `net/multicast`: Immutable multicast send-option request. | ok |
| c-stdlib index | net/multicast: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 431: - `net/multicast`: Immutable multicast send-option request.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/public_suffix exists. | std/net/public_suffix.ok:1; own release `okkama man --format markdown --no-pager`, output line 432: - `net/public_suffix`: The Public Suffix List, built in: which part of a host name is a public suffix and which is the registrable domain. | ok |
| c-stdlib index | net/public_suffix: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 432: - `net/public_suffix`: The Public Suffix List, built in: which part of a host name is a public suffix and which is the registrable domain.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/stream exists. | std/net/stream.ok:1; own release `okkama man --format markdown --no-pager`, output line 433: - `net/stream`: Immutable observations of the two ends of a connection. | ok |
| c-stdlib index | net/stream: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 433: - `net/stream`: Immutable observations of the two ends of a connection.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/tcp exists. | std/net/tcp.ok:1; own release `okkama man --format markdown --no-pager`, output line 434: - `net/tcp`: TCP connections and listeners. | ok |
| c-stdlib index | net/tcp: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 434: - `net/tcp`: TCP connections and listeners.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/tcp_racing exists. | std/net/tcp_racing.ok:1; own release `okkama man --format markdown --no-pager`, output line 435: - `net/tcp_racing`: Happy Eyeballs over numeric candidates (RFC 8305): attempts start a stagger apart, families interleave, and the first connection wins while the others are cancelled and closed. | ok |
| c-stdlib index | net/tcp_racing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 435: - `net/tcp_racing`: Happy Eyeballs over numeric candidates (RFC 8305): attempts start a stagger apart, families interleave, and the first connection wins while the others are cancelled and closed.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/tls exists. | std/net/tls.ok:1; own release `okkama man --format markdown --no-pager`, output line 436: - `net/tls`: TLS 1.2 and 1.3 over a TCP connection, client and server. | ok |
| c-stdlib index | net/tls: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 436: - `net/tls`: TLS 1.2 and 1.3 over a TCP connection, client and server.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/udp exists. | std/net/udp.ok:1; own release `okkama man --format markdown --no-pager`, output line 437: - `net/udp`: Immutable observation of one received packet: sender, retained payload and explicit truncation flag. | ok |
| c-stdlib index | net/udp: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 437: - `net/udp`: Immutable observation of one received packet: sender, retained payload and explicit truncation flag.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module net/unix exists. | std/net/unix.ok:1; own release `okkama man --format markdown --no-pager`, output line 438: - `net/unix`: Exact filesystem address for the current host. | ok |
| c-stdlib index | net/unix: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 438: - `net/unix`: Exact filesystem address for the current host.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module numbers/bigint exists. | std/numbers/bigint.ok:1; own release `okkama man --format markdown --no-pager`, output line 442: - `numbers/bigint`: An explicit integer wrapper with validated decimal parsing and numeric algorithms. | ok |
| c-stdlib index | numbers/bigint: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 442: - `numbers/bigint`: An explicit integer wrapper with validated decimal parsing and numeric algorithms.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module numbers/bigrational exists. | std/numbers/bigrational.ok:1; own release `okkama man --format markdown --no-pager`, output line 443: - `numbers/bigrational`: Canonical exact ratio: positive denominator, gcd=1, unique zero 0/1. | ok |
| c-stdlib index | numbers/bigrational: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 443: - `numbers/bigrational`: Canonical exact ratio: positive denominator, gcd=1, unique zero 0/1.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module numbers/float exists. | std/numbers/float.ok:1; own release `okkama man --format markdown --no-pager`, output line 444: - `numbers/float`: The shortest decimal that reads back as exactly a float. | ok |
| c-stdlib index | numbers/float: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 444: - `numbers/float`: The shortest decimal that reads back as exactly a float.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module operators exists. | std/operators.ok:1; own release `okkama man --format markdown --no-pager`, output line 448: - `operators`: Operator roles (#215). | ok |
| c-stdlib index | operators: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 448: - `operators`: Operator roles (#215).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/account exists. | std/os/account.ok:1; own release `okkama man --format markdown --no-pager`, output line 452: - `os/account`: User() denotes the effective security identity of the current process. | ok |
| c-stdlib index | os/account: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 452: - `os/account`: User() denotes the effective security identity of the current process.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/command exists. | std/os/command.ok:1; own release `okkama man --format markdown --no-pager`, output line 453: - `os/command`: Commanding is the immutable description accepted by process consumers. | ok |
| c-stdlib index | os/command: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 453: - `os/command`: Commanding is the immutable description accepted by process consumers.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/command_capture exists. | std/os/command_capture.ok:1; own release `okkama man --format markdown --no-pager`, output line 454: - `os/command_capture`: CommandCapture is the safe bounded alternative to manually coordinating ProcessInput, ProcessOutput and ProcessErrors. | ok |
| c-stdlib index | os/command_capture: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 454: - `os/command_capture`: CommandCapture is the safe bounded alternative to manually coordinating ProcessInput, ProcessOutput and ProcessErrors.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/directory exists. | std/os/directory.ok:1; own release `okkama man --format markdown --no-pager`, output line 455: - `os/directory`: WorkingDirectory denotes the process working directory without changing it. | ok |
| c-stdlib index | os/directory: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 455: - `os/directory`: WorkingDirectory denotes the process working directory without changing it.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/environment exists. | std/os/environment.ok:1; own release `okkama man --format markdown --no-pager`, output line 456: - `os/environment`: Environment is an immutable snapshot. | ok |
| c-stdlib index | os/environment: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 456: - `os/environment`: Environment is an immutable snapshot.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/pipeline_capture exists. | std/os/pipeline_capture.ok:1; own release `okkama man --format markdown --no-pager`, output line 457: - `os/pipeline_capture`: PipelineCapture connects commands directly without a shell. | ok |
| c-stdlib index | os/pipeline_capture: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 457: - `os/pipeline_capture`: PipelineCapture connects commands directly without a shell.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/platform exists. | std/os/platform.ok:1; own release `okkama man --format markdown --no-pager`, output line 458: - `os/platform`: Platform answers the portable runtime identity when asked. | ok |
| c-stdlib index | os/platform: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 458: - `os/platform`: Platform answers the portable runtime identity when asked.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/port exists. | std/os/port.ok:1; own release `okkama man --format markdown --no-pager`, output line 459: - `os/port`: Code in any language, called from Okkama through a helper process (#1081): the Erlang "ports" model. | ok |
| c-stdlib index | os/port: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 459: - `os/port`: Code in any language, called from Okkama through a helper process (#1081): the Erlang "ports" model.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/process exists. | std/os/process.ok:1; own release `okkama man --format markdown --no-pager`, output line 460: - `os/process`: Process owns one shared lazy runtime state. | ok |
| c-stdlib index | os/process: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 460: - `os/process`: Process owns one shared lazy runtime state.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/run exists. | std/os/run.ok:1; own release `okkama man --format markdown --no-pager`, output line 461: - `os/run`: Run a tool and read what it printed (#197): | ok |
| c-stdlib index | os/run: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 461: - `os/run`: Run a tool and read what it printed (#197):; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/signal exists. | std/os/signal.ok:1; own release `okkama man --format markdown --no-pager`, output line 462: - `os/signal`: Stopping cleanly on Ctrl-C (SIGINT), SIGTERM or SIGHUP. | ok |
| c-stdlib index | os/signal: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 462: - `os/signal`: Stopping cleanly on Ctrl-C (SIGINT), SIGTERM or SIGHUP.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module os/storage exists. | std/os/storage.ok:1; own release `okkama man --format markdown --no-pager`, output line 463: - `os/storage`: Storage denotes the mounted filesystem or volume containing a path, not a physical disk. | ok |
| c-stdlib index | os/storage: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 463: - `os/storage`: Storage denotes the mounted filesystem or volume containing a path, not a physical disk.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module parallel/map exists. | std/parallel/map.ok:1; own release `okkama man --format markdown --no-pager`, output line 467: - `parallel/map`: An ordered mapping performed by bounded batches of process workers. | ok |
| c-stdlib index | parallel/map: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 467: - `parallel/map`: An ordered mapping performed by bounded batches of process workers.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module plist/parse exists. | std/plist/parse.ok:1; own release `okkama man --format markdown --no-pager`, output line 471: - `plist/parse`: Property lists read from XML or binary bytes. | ok |
| c-stdlib index | plist/parse: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 471: - `plist/parse`: Property lists read from XML or binary bytes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module plist/value exists. | std/plist/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 472: - `plist/value`: Immutable property-list values, independent from JSON and any wire format. | ok |
| c-stdlib index | plist/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 472: - `plist/value`: Immutable property-list values, independent from JSON and any wire format.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module plist/write exists. | std/plist/write.ok:1; own release `okkama man --format markdown --no-pager`, output line 473: - `plist/write`: Property lists written as XML or binary. | ok |
| c-stdlib index | plist/write: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 473: - `plist/write`: Property lists written as XML or binary.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module random/distribution exists. | std/random/distribution.ok:1; own release `okkama man --format markdown --no-pager`, output line 477: - `random/distribution`: Stateful distribution views over an injected Randomizing capability. | ok |
| c-stdlib index | random/distribution: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 477: - `random/distribution`: Stateful distribution views over an injected Randomizing capability.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module random/source exists. | std/random/source.ok:1; own release `okkama man --format markdown --no-pager`, output line 478: - `random/source`: Stateful random sources with one compact capability. | ok |
| c-stdlib index | random/source: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 478: - `random/source`: Stateful random sources with one compact capability.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/escape exists. | std/regex/escape.ok:1; own release `okkama man --format markdown --no-pager`, output line 482: - `regex/escape`: EscapedRegex converts arbitrary text into one literal Dialect 1 expression. | ok |
| c-stdlib index | regex/escape: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 482: - `regex/escape`: EscapedRegex converts arbitrary text into one literal Dialect 1 expression.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/match exists. | std/regex/match.ok:1; own release `okkama man --format markdown --no-pager`, output line 483: - `regex/match`: RegexMatching is the observable surface shared by mandatory search results and matches yielded by RegexMatches. | ok |
| c-stdlib index | regex/match: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 483: - `regex/match`: RegexMatching is the observable surface shared by mandatory search results and matches yielded by RegexMatches.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/pattern exists. | std/regex/pattern.ok:1; own release `okkama man --format markdown --no-pager`, output line 484: - `regex/pattern`: Okkama Regex Dialect 1 is a locale-independent regular-language dialect implemented by a bounded Thompson NFA. | ok |
| c-stdlib index | regex/pattern: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 484: - `regex/pattern`: Okkama Regex Dialect 1 is a locale-independent regular-language dialect implemented by a bounded Thompson NFA.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/range exists. | std/regex/range.ok:1; own release `okkama man --format markdown --no-pager`, output line 485: - `regex/range`: RegexRange describes a half-open interval [start, end) inside regex input. | ok |
| c-stdlib index | regex/range: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 485: - `regex/range`: RegexRange describes a half-open interval [start, end) inside regex input.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/replace exists. | std/regex/replace.ok:1; own release `okkama man --format markdown --no-pager`, output line 486: - `regex/replace`: Matches of a pattern replaced in a text. | ok |
| c-stdlib index | regex/replace: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 486: - `regex/replace`: Matches of a pattern replaced in a text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/search exists. | std/regex/search.ok:1; own release `okkama man --format markdown --no-pager`, output line 487: - `regex/search`: Mandatory searches are matches themselves: read them directly. | ok |
| c-stdlib index | regex/search: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 487: - `regex/search`: Mandatory searches are matches themselves: read them directly.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module regex/split exists. | std/regex/split.ok:1; own release `okkama man --format markdown --no-pager`, output line 488: - `regex/split`: RegexParts is the collection itself. | ok |
| c-stdlib index | regex/split: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 488: - `regex/split`: RegexParts is the collection itself.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/account exists. | std/runtime/account.ok:1; own release `okkama man --format markdown --no-pager`, output line 492: - `runtime/account`: The native layer under os/account: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/account: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 492: - `runtime/account`: The native layer under os/account: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/application exists. | std/runtime/application.ok:1; own release `okkama man --format markdown --no-pager`, output line 493: - `runtime/application`: The native layer under terminal/mode, terminal/screen, terminal/session: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/application: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 493: - `runtime/application`: The native layer under terminal/mode, terminal/screen, terminal/session: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/base32 exists. | std/runtime/base32.ok:1; own release `okkama man --format markdown --no-pager`, output line 494: - `runtime/base32`: The native layer under encoding/base32: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/base32: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 494: - `runtime/base32`: The native layer under encoding/base32: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/base64 exists. | std/runtime/base64.ok:1; own release `okkama man --format markdown --no-pager`, output line 495: - `runtime/base64`: The native layer under encoding/base64: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/base64: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 495: - `runtime/base64`: The native layer under encoding/base64: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/base85 exists. | std/runtime/base85.ok:1; own release `okkama man --format markdown --no-pager`, output line 496: - `runtime/base85`: The native layer under encoding/base85: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/base85: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 496: - `runtime/base85`: The native layer under encoding/base85: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/bigint exists. | std/runtime/bigint.ok:1; own release `okkama man --format markdown --no-pager`, output line 497: - `runtime/bigint`: The native layer under numbers/bigint: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/bigint: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 497: - `runtime/bigint`: The native layer under numbers/bigint: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/binary exists. | std/runtime/binary.ok:1; own release `okkama man --format markdown --no-pager`, output line 498: - `runtime/binary`: The native layer under encoding/binary, http/internal/websocket_frame: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/binary: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 498: - `runtime/binary`: The native layer under encoding/binary, http/internal/websocket_frame: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/buffer exists. | std/runtime/buffer.ok:1; own release `okkama man --format markdown --no-pager`, output line 499: - `runtime/buffer`: The native layer under http/internal/http2_body, http/internal/wire_bytes, io/buffer, io/decorators: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/buffer: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 499: - `runtime/buffer`: The native layer under http/internal/http2_body, http/internal/wire_bytes, io/buffer, io/decorators: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/bytes exists. | std/runtime/bytes.ok:1; own release `okkama man --format markdown --no-pager`, output line 500: - `runtime/bytes`: The native layer under encoding/bytes, io/input: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/bytes: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 500: - `runtime/bytes`: The native layer under encoding/bytes, io/input: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/cbor exists. | std/runtime/cbor.ok:1; own release `okkama man --format markdown --no-pager`, output line 501: - `runtime/cbor`: The native layer under cbor (#1082): the calls that module makes into the host runtime. | ok |
| c-stdlib index | runtime/cbor: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 501: - `runtime/cbor`: The native layer under cbor (#1082): the calls that module makes into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/checksum exists. | std/runtime/checksum.ok:1; own release `okkama man --format markdown --no-pager`, output line 502: - `runtime/checksum`: The native layer under checksum/adler32, checksum/crc: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/checksum: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 502: - `runtime/checksum`: The native layer under checksum/adler32, checksum/crc: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/cldr exists. | std/runtime/cldr.ok:1; own release `okkama man --format markdown --no-pager`, output line 503: - `runtime/cldr`: The native layer under locale/internal/currencies, locale/internal/day_periods, locale/internal/gregorian, locale/internal/likely: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/cldr: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 503: - `runtime/cldr`: The native layer under locale/internal/currencies, locale/internal/day_periods, locale/internal/gregorian, locale/internal/likely: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/collation exists. | std/runtime/collation.ok:1; own release `okkama man --format markdown --no-pager`, output line 504: - `runtime/collation`: The native layer under locale/collation: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/collation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 504: - `runtime/collation`: The native layer under locale/collation: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/collections exists. | std/runtime/collections.ok:1; own release `okkama man --format markdown --no-pager`, output line 505: - `runtime/collections`: The native layer under http/robots, http/routing: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/collections: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 505: - `runtime/collections`: The native layer under http/robots, http/routing: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/compression exists. | std/runtime/compression.ok:1; own release `okkama man --format markdown --no-pager`, output line 506: - `runtime/compression`: The native layer under compression/internal/codec: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/compression: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 506: - `runtime/compression`: The native layer under compression/internal/codec: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/crypto exists. | std/runtime/crypto.ok:1; own release `okkama man --format markdown --no-pager`, output line 507: - `runtime/crypto`: The native layer under http/cache_admission, http/digest: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/crypto: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 507: - `runtime/crypto`: The native layer under http/cache_admission, http/digest: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/database exists. | std/runtime/database.ok:1; own release `okkama man --format markdown --no-pager`, output line 508: - `runtime/database`: The native layer under db/sqlite: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/database: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 508: - `runtime/database`: The native layer under db/sqlite: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/db exists. | std/runtime/db.ok:1; own release `okkama man --format markdown --no-pager`, output line 509: - `runtime/db`: The native layer under db/postgres, db/read, db/row, db/sqlite: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/db: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 509: - `runtime/db`: The native layer under db/postgres, db/read, db/row, db/sqlite: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/debug exists. | std/runtime/debug.ok:1; own release `okkama man --format markdown --no-pager`, output line 510: - `runtime/debug`: The native layer under debug/dumper, testing/check: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/debug: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 510: - `runtime/debug`: The native layer under debug/dumper, testing/check: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/decimal exists. | std/runtime/decimal.ok:1; own release `okkama man --format markdown --no-pager`, output line 511: - `runtime/decimal`: The native layer under i18n/gettext, math/decimal: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/decimal: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 511: - `runtime/decimal`: The native layer under i18n/gettext, math/decimal: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/diff exists. | std/runtime/diff.ok:1; own release `okkama man --format markdown --no-pager`, output line 512: - `runtime/diff`: The native layer under diff: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/diff: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 512: - `runtime/diff`: The native layer under diff: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/environment exists. | std/runtime/environment.ok:1; own release `okkama man --format markdown --no-pager`, output line 513: - `runtime/environment`: The native layer under os/environment: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/environment: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 513: - `runtime/environment`: The native layer under os/environment: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/format exists. | std/runtime/format.ok:1; own release `okkama man --format markdown --no-pager`, output line 514: - `runtime/format`: The native layer under numbers/float: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/format: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 514: - `runtime/format`: The native layer under numbers/float: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/fs exists. | std/runtime/fs.ok:1; own release `okkama man --format markdown --no-pager`, output line 515: - `runtime/fs`: The native layer under db/sqlite, fs/directory, fs/entry, fs/file: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/fs: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 515: - `runtime/fs`: The native layer under db/sqlite, fs/directory, fs/entry, fs/file: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/fs_root exists. | std/runtime/fs_root.ok:1; own release `okkama man --format markdown --no-pager`, output line 516: - `runtime/fs_root`: The native layer under fs/root: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/fs_root: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 516: - `runtime/fs_root`: The native layer under fs/root: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/hex exists. | std/runtime/hex.ok:1; own release `okkama man --format markdown --no-pager`, output line 517: - `runtime/hex`: The native layer under encoding/hex: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/hex: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 517: - `runtime/hex`: The native layer under encoding/hex: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/host_crypto exists. | std/runtime/host_crypto.ok:1; own release `okkama man --format markdown --no-pager`, output line 518: - `runtime/host_crypto`: The native layer under crypto/error, digest/host: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/host_crypto: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 518: - `runtime/host_crypto`: The native layer under crypto/error, digest/host: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/hpack exists. | std/runtime/hpack.ok:1; own release `okkama man --format markdown --no-pager`, output line 519: - `runtime/hpack`: The native layer under http/internal/hpack_primitives: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/hpack: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 519: - `runtime/hpack`: The native layer under http/internal/hpack_primitives: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/idna exists. | std/runtime/idna.ok:1; own release `okkama man --format markdown --no-pager`, output line 520: - `runtime/idna`: The native layer under net/endpoint: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/idna: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 520: - `runtime/idna`: The native layer under net/endpoint: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/input_state exists. | std/runtime/input_state.ok:1; own release `okkama man --format markdown --no-pager`, output line 521: - `runtime/input_state`: The native layer under io/stdin: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/input_state: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 521: - `runtime/input_state`: The native layer under io/stdin: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/io_decorators exists. | std/runtime/io_decorators.ok:1; own release `okkama man --format markdown --no-pager`, output line 522: - `runtime/io_decorators`: The native layer under io/decorators: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/io_decorators: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 522: - `runtime/io_decorators`: The native layer under io/decorators: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/json exists. | std/runtime/json.ok:1; own release `okkama man --format markdown --no-pager`, output line 523: - `runtime/json`: The native layer under json: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/json: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 523: - `runtime/json`: The native layer under json: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/layout exists. | std/runtime/layout.ok:1; own release `okkama man --format markdown --no-pager`, output line 524: - `runtime/layout`: The native layer under text/layout: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/layout: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 524: - `runtime/layout`: The native layer under text/layout: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/locale exists. | std/runtime/locale.ok:1; own release `okkama man --format markdown --no-pager`, output line 525: - `runtime/locale`: The native layer under locale/system: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/locale: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 525: - `runtime/locale`: The native layer under locale/system: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/math_aggregate exists. | std/runtime/math_aggregate.ok:1; own release `okkama man --format markdown --no-pager`, output line 526: - `runtime/math_aggregate`: The native layer under math/aggregate, statistics: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/math_aggregate: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 526: - `runtime/math_aggregate`: The native layer under math/aggregate, statistics: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/net exists. | std/runtime/net.ok:1; own release `okkama man --format markdown --no-pager`, output line 527: - `runtime/net`: The native layer under net/ip, net/multicast, net/tcp, net/udp: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/net: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 527: - `runtime/net`: The native layer under net/ip, net/multicast, net/tcp, net/udp: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/network exists. | std/runtime/network.ok:1; own release `okkama man --format markdown --no-pager`, output line 528: - `runtime/network`: The native layer under net/dns, net/multicast, net/stream, net/tcp: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/network: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 528: - `runtime/network`: The native layer under net/dns, net/multicast, net/stream, net/tcp: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/number_text exists. | std/runtime/number_text.ok:1; own release `okkama man --format markdown --no-pager`, output line 529: - `runtime/number_text`: The native layer under json, math/decimal, numbers/bigint, strings/parse: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/number_text: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 529: - `runtime/number_text`: The native layer under json, math/decimal, numbers/bigint, strings/parse: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/ordering exists. | std/runtime/ordering.ok:1; own release `okkama man --format markdown --no-pager`, output line 530: - `runtime/ordering`: The low-level bulk ordering boundary used by collections/ordering. | ok |
| c-stdlib index | runtime/ordering: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 530: - `runtime/ordering`: The low-level bulk ordering boundary used by collections/ordering.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/pem exists. | std/runtime/pem.ok:1; own release `okkama man --format markdown --no-pager`, output line 531: - `runtime/pem`: The native layer under crypto/x509/trust, encoding/pem: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/pem: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 531: - `runtime/pem`: The native layer under crypto/x509/trust, encoding/pem: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/postgres exists. | std/runtime/postgres.ok:1; own release `okkama man --format markdown --no-pager`, output line 532: - `runtime/postgres`: The native layer under db/postgres: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/postgres: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 532: - `runtime/postgres`: The native layer under db/postgres: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/process exists. | std/runtime/process.ok:1; own release `okkama man --format markdown --no-pager`, output line 533: - `runtime/process`: The native layer under cli/arguments, logging/named, os/command_capture, os/pipeline_capture: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/process: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 533: - `runtime/process`: The native layer under cli/arguments, logging/named, os/command_capture, os/pipeline_capture: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/public_suffix exists. | std/runtime/public_suffix.ok:1; own release `okkama man --format markdown --no-pager`, output line 534: - `runtime/public_suffix`: The native layer under net/public_suffix: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/public_suffix: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 534: - `runtime/public_suffix`: The native layer under net/public_suffix: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/quoted_printable exists. | std/runtime/quoted_printable.ok:1; own release `okkama man --format markdown --no-pager`, output line 535: - `runtime/quoted_printable`: The native layer under encoding/quoted_printable: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/quoted_printable: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 535: - `runtime/quoted_printable`: The native layer under encoding/quoted_printable: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/random exists. | std/runtime/random.ok:1; own release `okkama man --format markdown --no-pager`, output line 536: - `runtime/random`: The native layer under random/source: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/random: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 536: - `runtime/random`: The native layer under random/source: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/random_distribution exists. | std/runtime/random_distribution.ok:1; own release `okkama man --format markdown --no-pager`, output line 537: - `runtime/random_distribution`: The native layer under random/distribution: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/random_distribution: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 537: - `runtime/random_distribution`: The native layer under random/distribution: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/regex exists. | std/runtime/regex.ok:1; own release `okkama man --format markdown --no-pager`, output line 538: - `runtime/regex`: The native layer under regex/escape, regex/match, regex/pattern, regex/replace: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/regex: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 538: - `runtime/regex`: The native layer under regex/escape, regex/match, regex/pattern, regex/replace: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/secret exists. | std/runtime/secret.ok:1; own release `okkama man --format markdown --no-pager`, output line 539: - `runtime/secret`: The native layer under crypto/secret: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/secret: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 539: - `runtime/secret`: The native layer under crypto/secret: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/signal exists. | std/runtime/signal.ok:1; own release `okkama man --format markdown --no-pager`, output line 540: - `runtime/signal`: The native layer under os/signal and web/app: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/signal: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 540: - `runtime/signal`: The native layer under os/signal and web/app: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/single_byte exists. | std/runtime/single_byte.ok:1; own release `okkama man --format markdown --no-pager`, output line 541: - `runtime/single_byte`: The native layer under encoding/single_byte, http/http1_chunk, http/http1_head: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/single_byte: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 541: - `runtime/single_byte`: The native layer under encoding/single_byte, http/http1_chunk, http/http1_head: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/snapshot exists. | std/runtime/snapshot.ok:1; own release `okkama man --format markdown --no-pager`, output line 542: - `runtime/snapshot`: The native layer under testing/snapshot: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/snapshot: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 542: - `runtime/snapshot`: The native layer under testing/snapshot: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/statistics exists. | std/runtime/statistics.ok:1; own release `okkama man --format markdown --no-pager`, output line 543: - `runtime/statistics`: The native layer under statistics: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/statistics: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 543: - `runtime/statistics`: The native layer under statistics: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/stdio exists. | std/runtime/stdio.ok:1; own release `okkama man --format markdown --no-pager`, output line 544: - `runtime/stdio`: The native layer under io/stdin, io/stdout: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/stdio: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 544: - `runtime/stdio`: The native layer under io/stdin, io/stdout: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/system exists. | std/runtime/system.ok:1; own release `okkama man --format markdown --no-pager`, output line 545: - `runtime/system`: The native layer under fs/path, locale/system, os/platform, os/storage: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/system: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 545: - `runtime/system`: The native layer under fs/path, locale/system, os/platform, os/storage: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/template exists. | std/runtime/template.ok:1; own release `okkama man --format markdown --no-pager`, output line 546: - `runtime/template`: The native layer under the template modules: the calls they make into the host runtime. | ok |
| c-stdlib index | runtime/template: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 546: - `runtime/template`: The native layer under the template modules: the calls they make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/testing exists. | std/runtime/testing.ok:1; own release `okkama man --format markdown --no-pager`, output line 547: - `runtime/testing`: The native layer under testing/context, testing/double: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/testing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 547: - `runtime/testing`: The native layer under testing/context, testing/double: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/time exists. | std/runtime/time.ok:1; own release `okkama man --format markdown --no-pager`, output line 548: - `runtime/time`: The native layer under testing/time, time/clock: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/time: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 548: - `runtime/time`: The native layer under testing/time, time/clock: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/time_zone exists. | std/runtime/time_zone.ok:1; own release `okkama man --format markdown --no-pager`, output line 549: - `runtime/time_zone`: The native layer under time/zone, time/rfc3339: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/time_zone: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 549: - `runtime/time_zone`: The native layer under time/zone, time/rfc3339: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/tls_transport exists. | std/runtime/tls_transport.ok:1; own release `okkama man --format markdown --no-pager`, output line 550: - `runtime/tls_transport`: The native layer under net/stream, net/tls: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/tls_transport: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 550: - `runtime/tls_transport`: The native layer under net/stream, net/tls: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/unicode_character exists. | std/runtime/unicode_character.ok:1; own release `okkama man --format markdown --no-pager`, output line 551: - `runtime/unicode_character`: The native layer under logging/line, terminal/width, unicode/character: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/unicode_character: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 551: - `runtime/unicode_character`: The native layer under logging/line, terminal/width, unicode/character: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/unicode_normalization exists. | std/runtime/unicode_normalization.ok:1; own release `okkama man --format markdown --no-pager`, output line 552: - `runtime/unicode_normalization`: The native layer under unicode/normalization: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/unicode_normalization: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 552: - `runtime/unicode_normalization`: The native layer under unicode/normalization: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/utf exists. | std/runtime/utf.ok:1; own release `okkama man --format markdown --no-pager`, output line 553: - `runtime/utf`: The native layer under encoding/utf, http/sse, io/stdin, json: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/utf: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 553: - `runtime/utf`: The native layer under encoding/utf, http/sse, io/stdin, json: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/uuid exists. | std/runtime/uuid.ok:1; own release `okkama man --format markdown --no-pager`, output line 554: - `runtime/uuid`: The native layer under uuid/generation: the calls that module makes into the host runtime. | ok |
| c-stdlib index | runtime/uuid: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 554: - `runtime/uuid`: The native layer under uuid/generation: the calls that module makes into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module runtime/x509 exists. | std/runtime/x509.ok:1; own release `okkama man --format markdown --no-pager`, output line 555: - `runtime/x509`: The native layer under crypto/x509/certificate, crypto/x509/trust: the calls those modules make into the host runtime. | ok |
| c-stdlib index | runtime/x509: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 555: - `runtime/x509`: The native layer under crypto/x509/certificate, crypto/x509/trust: the calls those modules make into the host runtime.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module size exists. | std/size.ok:1; own release `okkama man --format markdown --no-pager`, output line 559: - `size`: A role for things that know how many elements they hold. | ok |
| c-stdlib index | size: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 559: - `size`: A role for things that know how many elements they hold.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module statistics exists. | std/statistics.ok:1; own release `okkama man --format markdown --no-pager`, output line 560: - `statistics`: Descriptive statistics over finite builtin floats. | ok |
| c-stdlib index | statistics: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 560: - `statistics`: Descriptive statistics over finite builtin floats.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module strings/buffer exists. | std/strings/buffer.ok:1; own release `okkama man --format markdown --no-pager`, output line 564: - `strings/buffer`: Text built up piece by piece and kept by the runtime: a write does not copy what is already there, and string() gives the text so far. | ok |
| c-stdlib index | strings/buffer: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 564: - `strings/buffer`: Text built up piece by piece and kept by the runtime: a write does not copy what is already there, and string() gives the text so far.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module strings/format exists. | std/strings/format.ok:1; own release `okkama man --format markdown --no-pager`, output line 565: - `strings/format`: Exact, typed interpolation: only {} denotes a slot; other braces are literal. | ok |
| c-stdlib index | strings/format: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 565: - `strings/format`: Exact, typed interpolation: only {} denotes a slot; other braces are literal.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module strings/join exists. | std/strings/join.ok:1; own release `okkama man --format markdown --no-pager`, output line 566: - `strings/join`: Strings joined with a separator, within limits. | ok |
| c-stdlib index | strings/join: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 566: - `strings/join`: Strings joined with a separator, within limits.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module strings/parse exists. | std/strings/parse.ok:1; own release `okkama man --format markdown --no-pager`, output line 567: - `strings/parse`: Strict readings of numbers and truth values written as text. | ok |
| c-stdlib index | strings/parse: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 567: - `strings/parse`: Strict readings of numbers and truth values written as text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/compile exists. | std/template/compile.ok:1; own release `okkama man --format markdown --no-pager`, output line 571: - `template/compile`: Text templates: `{{name}}` filled from strings. | ok |
| c-stdlib index | template/compile: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 571: - `template/compile`: Text templates: `{{name}}` filled from strings.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/engine exists. | std/template/engine.ok:1; own release `okkama man --format markdown --no-pager`, output line 572: - `template/engine`: Templates over JSON: one small language, compiled once, rendered as text. | ok |
| c-stdlib index | template/engine: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 572: - `template/engine`: Templates over JSON: one small language, compiled once, rendered as text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/html exists. | std/template/html.ok:1; own release `okkama man --format markdown --no-pager`, output line 573: - `template/html`: HTML templates that escape each value for where it lands. | ok |
| c-stdlib index | template/html: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 573: - `template/html`: HTML templates that escape each value for where it lands.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/html_library exists. | std/template/html_library.ok:1; own release `okkama man --format markdown --no-pager`, output line 574: - `template/html_library`: Named HTML templates, for partials. | ok |
| c-stdlib index | template/html_library: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 574: - `template/html_library`: Named HTML templates, for partials.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/json exists. | std/template/json.ok:1; own release `okkama man --format markdown --no-pager`, output line 575: - `template/json`: A Json as the strings of a text template: `{{user.name}}` reads member name of member user. | ok |
| c-stdlib index | template/json: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 575: - `template/json`: A Json as the strings of a text template: `{{user.name}}` reads member name of member user.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/library exists. | std/template/library.ok:1; own release `okkama man --format markdown --no-pager`, output line 576: - `template/library`: Named text templates, for partials of section templates. | ok |
| c-stdlib index | template/library: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 576: - `template/library`: Named text templates, for partials of section templates.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/model exists. | std/template/model.ok:1; own release `okkama man --format markdown --no-pager`, output line 577: - `template/model`: The strings a text template is filled with. | ok |
| c-stdlib index | template/model: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 577: - `template/model`: The strings a text template is filled with.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/path exists. | std/template/path.ok:1; own release `okkama man --format markdown --no-pager`, output line 578: - `template/path`: Template paths: `user.name` as its parts. | ok |
| c-stdlib index | template/path: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 578: - `template/path`: Template paths: `user.name` as its parts.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/render exists. | std/template/render.ok:1; own release `okkama man --format markdown --no-pager`, output line 579: - `template/render`: Writing a filled text template piece by piece to a destination, without building the whole text. | ok |
| c-stdlib index | template/render: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 579: - `template/render`: Writing a filled text template piece by piece to a destination, without building the whole text.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/sections exists. | std/template/sections.ok:1; own release `okkama man --format markdown --no-pager`, output line 580: - `template/sections`: Section templates over JSON, in the Mustache style. | ok |
| c-stdlib index | template/sections: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 580: - `template/sections`: Section templates over JSON, in the Mustache style.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module template/tree exists. | std/template/tree.ok:1; own release `okkama man --format markdown --no-pager`, output line 581: - `template/tree`: The syntax tree of a section template: literals, variables, sections, inverted sections and partials. | ok |
| c-stdlib index | template/tree: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 581: - `template/tree`: The syntax tree of a section template: literals, variables, sections, inverted sections and partials.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/capability exists. | std/terminal/capability.ok:1; own release `okkama man --format markdown --no-pager`, output line 585: - `terminal/capability`: What a terminal can do: whether input and output are interactive, how many colors it shows and its size. | ok |
| c-stdlib index | terminal/capability: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 585: - `terminal/capability`: What a terminal can do: whether input and output are interactive, how many colors it shows and its size.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/error exists. | std/terminal/error.ok:1; own release `okkama man --format markdown --no-pager`, output line 586: - `terminal/error`: Terminal errors. | ok |
| c-stdlib index | terminal/error: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 586: - `terminal/error`: Terminal errors.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/mode exists. | std/terminal/mode.ok:1; own release `okkama man --format markdown --no-pager`, output line 587: - `terminal/mode`: Terminal input modes, applied for a while and then restored. | ok |
| c-stdlib index | terminal/mode: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 587: - `terminal/mode`: Terminal input modes, applied for a while and then restored.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/prompt exists. | std/terminal/prompt.ok:1; own release `okkama man --format markdown --no-pager`, output line 588: - `terminal/prompt`: Asking for a line or a secret. | ok |
| c-stdlib index | terminal/prompt: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 588: - `terminal/prompt`: Asking for a line or a secret.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/screen exists. | std/terminal/screen.ok:1; own release `okkama man --format markdown --no-pager`, output line 589: - `terminal/screen`: Moving the cursor, clearing and the alternate screen; following resizes. | ok |
| c-stdlib index | terminal/screen: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 589: - `terminal/screen`: Moving the cursor, clearing and the alternate screen; following resizes.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/session exists. | std/terminal/session.ok:1; own release `okkama man --format markdown --no-pager`, output line 590: - `terminal/session`: A terminal session: input, output, modes, screen and capabilities. | ok |
| c-stdlib index | terminal/session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 590: - `terminal/session`: A terminal session: input, output, modes, screen and capabilities.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/style exists. | std/terminal/style.ok:1; own release `okkama man --format markdown --no-pager`, output line 591: - `terminal/style`: Colors and text attributes, rendered for the terminal's color depth. | ok |
| c-stdlib index | terminal/style: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 591: - `terminal/style`: Colors and text attributes, rendered for the terminal's color depth.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module terminal/width exists. | std/terminal/width.ok:1; own release `okkama man --format markdown --no-pager`, output line 592: - `terminal/width`: How many columns text takes on a terminal, by grapheme cluster: wide East Asian characters and emoji take two, combining marks none. | ok |
| c-stdlib index | terminal/width: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 592: - `terminal/width`: How many columns text takes on a terminal, by grapheme cluster: wide East Asian characters and emoji take two, combining marks none.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/check exists. | std/testing/check.ok:1; own release `okkama man --format markdown --no-pager`, output line 596: - `testing/check`: Checks for tests beyond test.is and test.ok: floats, text and sequence diffs, regexes, and conditions that become true later. | ok |
| c-stdlib index | testing/check: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 596: - `testing/check`: Checks for tests beyond test.is and test.ok: floats, text and sequence diffs, regexes, and conditions that become true later.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/context exists. | std/testing/context.ok:1; own release `okkama man --format markdown --no-pager`, output line 597: - `testing/context`: Whether code runs inside a test. | ok |
| c-stdlib index | testing/context: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 597: - `testing/context`: Whether code runs inside a test.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/double exists. | std/testing/double.ok:1; own release `okkama man --format markdown --no-pager`, output line 598: - `testing/double`: Test doubles: record the calls a fake receives, and stub answers. | ok |
| c-stdlib index | testing/double: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 598: - `testing/double`: Test doubles: record the calls a fake receives, and stub answers.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/error exists. | std/testing/error.ok:1; own release `okkama man --format markdown --no-pager`, output line 599: - `testing/error`: Checking that code throws, and what. | ok |
| c-stdlib index | testing/error: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 599: - `testing/error`: Checking that code throws, and what.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/generation exists. | std/testing/generation.ok:1; own release `okkama man --format markdown --no-pager`, output line 600: - `testing/generation`: Generators of test values for property tests, with shrinking. | ok |
| c-stdlib index | testing/generation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 600: - `testing/generation`: Generators of test values for property tests, with shrinking.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/property exists. | std/testing/property.ok:1; own release `okkama man --format markdown --no-pager`, output line 601: - `testing/property`: Property tests: a condition checked on many generated values, the failing one shrunk to a small example. | ok |
| c-stdlib index | testing/property: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 601: - `testing/property`: Property tests: a condition checked on many generated values, the failing one shrunk to a small example.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/report exists. | std/testing/report.ok:1; own release `okkama man --format markdown --no-pager`, output line 602: - `testing/report`: Test reports as text: for people, TAP, JSON or JUnit XML. | ok |
| c-stdlib index | testing/report: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 602: - `testing/report`: Test reports as text: for people, TAP, JSON or JUnit XML.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/result exists. | std/testing/result.ok:1; own release `okkama man --format markdown --no-pager`, output line 603: - `testing/result`: Test results: what each test did and the report of a run. | ok |
| c-stdlib index | testing/result: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 603: - `testing/result`: Test results: what each test did and the report of a run.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/runner exists. | std/testing/runner.ok:1; own release `okkama man --format markdown --no-pager`, output line 604: - `testing/runner`: Test reports read back from the test runner's recorded form. | ok |
| c-stdlib index | testing/runner: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 604: - `testing/runner`: Test reports read back from the test runner's recorded form.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/signal exists. | std/testing/signal.ok:1; own release `okkama man --format markdown --no-pager`, output line 605: - `testing/signal`: Signals for tests: nothing comes until the test raises one. | ok |
| c-stdlib index | testing/signal: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 605: - `testing/signal`: Signals for tests: nothing comes until the test raises one.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/snapshot exists. | std/testing/snapshot.ok:1; own release `okkama man --format markdown --no-pager`, output line 606: - `testing/snapshot`: Snapshot tests: output compared with a file kept next to the tests. | ok |
| c-stdlib index | testing/snapshot: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 606: - `testing/snapshot`: Snapshot tests: output compared with a file kept next to the tests.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module testing/time exists. | std/testing/time.ok:1; own release `okkama man --format markdown --no-pager`, output line 607: - `testing/time`: A clock for tests that moves only when told. | ok |
| c-stdlib index | testing/time: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 607: - `testing/time`: A clock for tests that moves only when told.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module text/layout exists. | std/text/layout.ok:1; own release `okkama man --format markdown --no-pager`, output line 611: - `text/layout`: Immutable text-layout values. | ok |
| c-stdlib index | text/layout: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 611: - `text/layout`: Immutable text-layout values.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/clock exists. | std/time/clock.ok:1; own release `okkama man --format markdown --no-pager`, output line 615: - `time/clock`: Wall-clock and monotonic time are deliberately different nominal values. | ok |
| c-stdlib index | time/clock: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 615: - `time/clock`: Wall-clock and monotonic time are deliberately different nominal values.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/date exists. | std/time/date.ok:1; own release `okkama man --format markdown --no-pager`, output line 616: - `time/date`: Immutable dates in the proleptic Gregorian calendar. | ok |
| c-stdlib index | time/date: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 616: - `time/date`: Immutable dates in the proleptic Gregorian calendar.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/day exists. | std/time/day.ok:1; own release `okkama man --format markdown --no-pager`, output line 617: - `time/day`: Immutable civil time within one nominal day. | ok |
| c-stdlib index | time/day: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 617: - `time/day`: Immutable civil time within one nominal day.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/duration exists. | std/time/duration.ok:1; own release `okkama man --format markdown --no-pager`, output line 618: - `time/duration`: Exact immutable durations with nanosecond resolution. | ok |
| c-stdlib index | time/duration: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 618: - `time/duration`: Exact immutable durations with nanosecond resolution.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/format exists. | std/time/format.ok:1; own release `okkama man --format markdown --no-pager`, output line 619: - `time/format`: Explicit, locale-free formatting and parsing. | ok |
| c-stdlib index | time/format: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 619: - `time/format`: Explicit, locale-free formatting and parsing.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/iso exists. | std/time/iso.ok:1; own release `okkama man --format markdown --no-pager`, output line 620: - `time/iso`: Strict ISO 8601 calendar and local-date-time representations. | ok |
| c-stdlib index | time/iso: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 620: - `time/iso`: Strict ISO 8601 calendar and local-date-time representations.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/local_datetime exists. | std/time/local_datetime.ok:1; own release `okkama man --format markdown --no-pager`, output line 621: - `time/local_datetime`: A local calendar date and wall-clock time without an offset or time zone. | ok |
| c-stdlib index | time/local_datetime: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 621: - `time/local_datetime`: A local calendar date and wall-clock time without an offset or time zone.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/rfc3339 exists. | std/time/rfc3339.ok:1; own release `okkama man --format markdown --no-pager`, output line 622: - `time/rfc3339`: Strict nanosecond-resolution RFC 3339 timestamps. | ok |
| c-stdlib index | time/rfc3339: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 622: - `time/rfc3339`: Strict nanosecond-resolution RFC 3339 timestamps.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module time/zone exists. | std/time/zone.ok:1; own release `okkama man --format markdown --no-pager`, output line 623: - `time/zone`: Deterministic time-zone values backed only by bundled IANA tzdata 2026c. | ok |
| c-stdlib index | time/zone: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 623: - `time/zone`: Deterministic time-zone values backed only by bundled IANA tzdata 2026c.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module toml/parse exists. | std/toml/parse.ok:1; own release `okkama man --format markdown --no-pager`, output line 627: - `toml/parse`: Immutable TOML 1.0 document representation; parsing occurs on value(). | ok |
| c-stdlib index | toml/parse: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 627: - `toml/parse`: Immutable TOML 1.0 document representation; parsing occurs on value().; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module toml/value exists. | std/toml/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 628: - `toml/value`: Immutable TOML values; not a TOML document parser or printer. | ok |
| c-stdlib index | toml/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 628: - `toml/value`: Immutable TOML values; not a TOML document parser or printer.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module unicode/character exists. | std/unicode/character.ok:1; own release `okkama man --format markdown --no-pager`, output line 632: - `unicode/character`: Unicode Character Database properties for one Unicode scalar value. | ok |
| c-stdlib index | unicode/character: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 632: - `unicode/character`: Unicode Character Database properties for one Unicode scalar value.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module unicode/normalization exists. | std/unicode/normalization.ok:1; own release `okkama man --format markdown --no-pager`, output line 633: - `unicode/normalization`: Immutable Unicode 18.0.0 normalization. | ok |
| c-stdlib index | unicode/normalization: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 633: - `unicode/normalization`: Immutable Unicode 18.0.0 normalization.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module url/form exists. | std/url/form.ok:1; own release `okkama man --format markdown --no-pager`, output line 637: - `url/form`: HTML forms as `application/x-www-form-urlencoded`. | ok |
| c-stdlib index | url/form: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 637: - `url/form`: HTML forms as `application/x-www-form-urlencoded`.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module url/percent exists. | std/url/percent.ok:1; own release `okkama man --format markdown --no-pager`, output line 638: - `url/percent`: Percent-encoding of URL parts (RFC 3986). | ok |
| c-stdlib index | url/percent: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 638: - `url/percent`: Percent-encoding of URL parts (RFC 3986).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module url/query exists. | std/url/query.ok:1; own release `okkama man --format markdown --no-pager`, output line 639: - `url/query`: The query of a URL as parameters, read like json. | ok |
| c-stdlib index | url/query: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 639: - `url/query`: The query of a URL as parameters, read like json.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module url/value exists. | std/url/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 640: - `url/value`: URLs constructed, transformed and taken apart (RFC 3986). | ok |
| c-stdlib index | url/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 640: - `url/value`: URLs constructed, transformed and taken apart (RFC 3986).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module uuid/generation exists. | std/uuid/generation.ok:1; own release `okkama man --format markdown --no-pager`, output line 644: - `uuid/generation`: RFC-compatible UUID generation that does not depend on host UUID libraries. | ok |
| c-stdlib index | uuid/generation: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 644: - `uuid/generation`: RFC-compatible UUID generation that does not depend on host UUID libraries.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module uuid/value exists. | std/uuid/value.ok:1; own release `okkama man --format markdown --no-pager`, output line 645: - `uuid/value`: A UUID is a role: whatever makes one, it answers the same questions. | ok |
| c-stdlib index | uuid/value: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 645: - `uuid/value`: A UUID is a role: whatever makes one, it answers the same questions.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/app exists. | std/web/app.ok:1; own release `okkama man --format markdown --no-pager`, output line 649: - `web/app`: Binds a route table to a listener: HTTP/1.1 in cleartext, or HTTPS with HTTP/2 and HTTP/1.1 offered by ALPN (#80). | ok |
| c-stdlib index | web/app: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 649: - `web/app`: Binds a route table to a listener: HTTP/1.1 in cleartext, or HTTPS with HTTP/2 and HTTP/1.1 offered by ALPN (#80).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/around exists. | std/web/around.ok:1; own release `okkama man --format markdown --no-pager`, output line 650: - `web/around`: Code that goes around endpoints with web/routing's Around (#77): | ok |
| c-stdlib index | web/around: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 650: - `web/around`: Code that goes around endpoints with web/routing's Around (#77):; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/exception exists. | std/web/exception.ok:1; own release `okkama man --format markdown --no-pager`, output line 651: - `web/exception`: An HTTP failure. | ok |
| c-stdlib index | web/exception: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 651: - `web/exception`: An HTTP failure.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/reply exists. | std/web/reply.ok:1; own release `okkama man --format markdown --no-pager`, output line 654: - `web/reply`: Endpoint replies. | ok |
| c-stdlib index | web/reply: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 654: - `web/reply`: Endpoint replies.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/request exists. | std/web/request.ok:1; own release `okkama man --format markdown --no-pager`, output line 655: - `web/request`: The request as an endpoint sees it: route parameters, query, header fields, cookies and a body read under a byte limit. | ok |
| c-stdlib index | web/request: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 655: - `web/request`: The request as an endpoint sees it: route parameters, query, header fields, cookies and a body read under a byte limit.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/routing exists. | std/web/routing.ok:1; own release `okkama man --format markdown --no-pager`, output line 656: - `web/routing`: Route tables built from controller actions. | ok |
| c-stdlib index | web/routing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 656: - `web/routing`: Route tables built from controller actions.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/session exists. | std/web/session.ok:1; own release `okkama man --format markdown --no-pager`, output line 657: - `web/session`: Sessions kept on the server, found by a signed cookie (#208): | ok |
| c-stdlib index | web/session: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 657: - `web/session`: Sessions kept on the server, found by a signed cookie (#208):; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module web/testing exists. | std/web/testing.ok:1; own release `okkama man --format markdown --no-pager`, output line 658: - `web/testing`: Calls a route table the way HttpClient calls a server, without a network (#85). | ok |
| c-stdlib index | web/testing: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 658: - `web/testing`: Calls a route table the way HttpClient calls a server, without a network (#85).; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module xml/name exists. | std/xml/name.ok:1; own release `okkama man --format markdown --no-pager`, output line 663: - `xml/name`: XML names with namespaces. | ok |
| c-stdlib index | xml/name: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 663: - `xml/name`: XML names with namespaces.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module xml/node exists. | std/xml/node.ok:1; own release `okkama man --format markdown --no-pager`, output line 664: - `xml/node`: XML trees: elements, text, comments and processing instructions. | ok |
| c-stdlib index | xml/node: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 664: - `xml/node`: XML trees: elements, text, comments and processing instructions.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module xml/parse exists. | std/xml/parse.ok:1; own release `okkama man --format markdown --no-pager`, output line 665: - `xml/parse`: XML text read into a tree (#144): | ok |
| c-stdlib index | xml/parse: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 665: - `xml/parse`: XML text read into a tree (#144):; exact comparison with data/std-index.json: equal | ok |
| c-stdlib index | Public module xml/write exists. | std/xml/write.ok:1; own release `okkama man --format markdown --no-pager`, output line 666: - `xml/write`: Text escaped for XML. | ok |
| c-stdlib index | xml/write: generated summary matches release std documentation. | `okkama man --format markdown --no-pager` line 666: - `xml/write`: Text escaped for XML.; exact comparison with data/std-index.json: equal | ok |
| c-stdlib intro | Public module count is 464. | Own release man index: 506 total, 464 paths without internal; generated data/std-index.json: exactly the same 464 paths. | ok |
| c-stdlib intro | Internal-path module count is 42. | Own release man index: exactly 42 paths containing an internal segment. | ok |
| c-stdlib intro | Edition version is 0.8.0. | Own target/release/okkama --version → okkama 0.8.0; okkama-rs/Cargo.toml workspace version 0.8.0. | ok |
| c-stdlib intro | The index is generated by build.py from module documentation. | docs/OkkamaBible/build.py:104-132 std_index_refresh and std_index_table; both chapters use {{table:stdlib}}. | ok |
| c-stdlib intro | man MODULE renders the full module documentation page. | okkama-rs/crates/okkama-cli/src/man.rs:412-426 module_page; :486-490 load_document. | ok |
| c-stdlib intro | RU intentionally uses the same English std summaries as EN. | Both c-stdlib.md intros explicitly say summaries are in English; both use the identical {{table:stdlib}} placeholder in build.py:122-132. | ok |
| 11-resources 11.3 | defer takes an expression, not a bare block. | okkama-rs/crates/okkama-compiler/src/syntax/parser/stmt.rs:137-144; expression primary has no bare block. | ok |
| 11-resources 11.3 | defer registration does not evaluate the receiver or arguments. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:411-418 stores the THIR expression; :454-466 lowers it at exit. | ok |
| 11-resources 11.3 | Reached defers execute in reverse registration order. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:455-466 iterates 1..=defers.len() in reverse. | ok |
| 11-resources 11.3 | Defers run before their scope's resource region closes. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:454-496 emits defers before RegionLeave/RegionSettle. | ok |
| 11-resources 11.3 | A failing defer links a secondary to an existing primary failure and continues the chain. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:548-600 FailSecondary then branch to the preceding failure block. | ok |
| 11-resources 11.3 | return cannot exit the surrounding action from deferred code. | okkama-rs/crates/okkama-compiler/src/analysis/check/stmt.rs:491-498 emits the quoted diagnostic. | ok |
| 11-resources 11.3 | next/last cannot leave deferred code for an outer loop. | okkama-rs/crates/okkama-compiler/src/analysis/check/stmt.rs:658-666 checks the loop's deferred depth. | ok |
| 11-resources 11.3 | Loops contained inside a defer retain their own exits. | okkama-rs/crates/okkama-compiler/src/analysis/check/stmt.rs:661-666 only refuses loops with smaller deferred depth. | ok |
| 11-resources 11.3 | An async defer uses ordinary await, whereas async destroy is shielded. | okkama-rs/crates/sparrow-core/src/tasks.rs:1697-1758 explicitly sets SHIELDED for the destroy future; lowering/body/scopes.rs:lower_defer uses ordinary expr lowering. | ok |
| 11-resources 11.4 | An object cannot declare more than one destroy block. | okkama-rs/crates/okkama-compiler/src/analysis/registry.rs:2777-2780 emits Object cannot declare more than one destroy block. | ok |
| 11-resources 11.4 | destroy cannot assign a successor field. | okkama-rs/crates/okkama-compiler/src/analysis/check/stmt.rs:160-161 emits Successor assignment is not allowed inside destroy. | ok |
| 11-resources 11.4 | Resource entries close in reverse creation-serial order. | okkama-rs/crates/sparrow-core/src/failures.rs:2248-2281 sorts by serial; :3277-3291 starts the close at region_len and uses region_next_action. | ok |
| 11-resources 11.4 | Destroy selection marks the identity dead before running its body. | okkama-rs/crates/sparrow-core/src/failures.rs:2313-2337 sets Owner::Dead, preventing another selection. | ok |
| 11-resources 11.4 | A failed destroy cannot make its identity eligible for a retry. | okkama-rs/crates/sparrow-core/src/failures.rs:2335 sets Owner::Dead before returning Destroy; ownership selection refuses other owners. | ok |
| 11-resources 11.4 | File has destroy, closed(), and close(). | std/fs/file.ok:139,153-155,195-205; its declared role is Closing. | ok |
| 11-resources 11.4 | TlsConnection performs Closing. | std/net/tls.ok:421. | ok |
| 11-resources 11.5 | A function root adopts fresh reference arguments. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:161-174; :184-200 emits RegionAdopt. | ok |
| 11-resources 11.5 | A return keeps its reachable result while closing inner regions. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:473-496 keeps payload and tracks it in the next outer region. | ok |
| 11-resources 11.5 | A traversal step is a cleanup scope. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:106-124 open_traversal/close_traversal. | ok |
| 11-resources 11.5 | reduce transfers the new accumulator across traversal scopes. | okkama-rs/crates/okkama-compiler/src/lowering/body/scopes.rs:294-314 take_from_traversals and :274-291 hand_to. | ok |
| 11-resources 11.5 | Atomic naming a resource does not make Atomic its owner. | okkama-rs/crates/sparrow-core/src/intrinsics.rs:313-335 stores the Atomic value in a heap cell; heap.rs:118-146 excludes cells from ownership-interesting kinds; failures.rs:1690-1702 skips non-interesting cells. | ok |
| 11-resources 11.6 | Region retention follows the result's reachable graph, including contained references. | okkama-rs/crates/sparrow-core/src/failures.rs:3069-3090 walks keep and forms its kept set. | ok |
| 11-resources 11.7 | An unfinished object does not run its destroy block. | okkama-rs/crates/okkama-compiler/src/lowering/ctx.rs:25-27 pending-construction contract; okkama-rs/crates/sparrow-core/src/failures.rs:3051-3058 handles a destroy-less incomplete object. | ok |
| 11-resources 11.8 | async destroy is awaited by scope settlement. | okkama-rs/crates/sparrow-core/src/tasks.rs:1697-1764 rt_region_settle loops over async destroys and waits on their futures. | ok |
| 11-resources 11.8 | An async destroy future is shielded from cancellation. | okkama-rs/crates/sparrow-core/src/tasks.rs:1758 sets SHIELDED \| OBSERVED before running it. | ok |
| 11-resources 11.8 | The concrete async-destroy ownership restriction propagates through arrays, maps, and object fields. | okkama-rs/crates/okkama-compiler/src/analysis/registry.rs:819-844 async_destroy_in recursively visits those types. | ok |
| 11-resources 11.9 | An async body reserves its result/failure while settling its owned scope. | okkama-rs/crates/sparrow-core/src/tasks.rs:560-626 complete_action settles owned regions before publishing outcome. | ok |
| 11-resources 11.10 | Closing includes both closed() and idempotent close(). | std/io/stream.ok:93-98; File implementation std/fs/file.ok:195-205. | ok |
| 11-resources 11.14 | Async cleanup keeps an existing primary and links later cleanup failures as secondaries. | okkama-rs/crates/sparrow-core/src/tasks.rs:1715-1735 link returns failure_link(primary, cleanup, true). | ok |
| 11-resources 11.15 | Budget exhaustion is reported through the separate EXHAUSTED status. | okkama-rs/crates/sparrow-core/src/runtime.rs:1460-1467 returns exhausted_report rather than ordinary FAILED description. | ok |
| 11-resources 11.4 / 11.10 | The Closing protocol is common among std resources, not universal: PgTransaction instead uses active/commit/rollback and destroy. | std/db/postgres.ok:2645-2718; PgTransaction declares Transaction, DbExecuting, DbPreparing and its destroy calls owner.abandon rather than close. | text fixed |
| 11-resources 11.10 | Only operations needing the released resource should fail; a state query remains useful. | std/io/stream.ok:93-98 closed() remains the state query; std/fs/file.ok:195-205 distinguishes query and idempotent close. | text fixed |
| 01-razor 1.9 | en:308: explicit section cross-reference 2.12 | docs/OkkamaBible/chapters/en/02-objects-history.md:328 — ## 2.12 What was lost | ok |
| 01-razor 1.9 | en:318: explicit section cross-reference 13.13 | docs/OkkamaBible/chapters/en/13-actions.md:444 — ## 13.13 A value computed once: `once let` | ok |
| 01-razor 1.9 | en:326: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/en/19-modules.md:441 — ## 19.6 Module constants | ok |
| 02-objects-history 2.9 | en:220: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/en/13-actions.md:199 — ## 13.5 Successors | ok |
| 02-objects-history 2.9 | en:236: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 02-objects-history 2.9 | en:255: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/en/14-roles.md:281 — ## 14.7 Operators are roles | ok |
| 02-objects-history 2.9 | en:256: explicit section cross-reference 16.5 | docs/OkkamaBible/chapters/en/16-enums.md:341 — ## 16.5 Closed or open: enums and roles | ok |
| 02-objects-history 2.9 | en:258: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 02-objects-history 2.9 | en:261: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/en/01-razor.md:293 — ## 1.9 The razor at work: three decisions | ok |
| 02-objects-history 2.11 | en:298: explicit section cross-reference 2.7 | docs/OkkamaBible/chapters/en/02-objects-history.md:146 — ## 2.7 Elegant Objects: the discipline | ok |
| 02-objects-history 2.11 | en:318: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/en/13-actions.md:199 — ## 13.5 Successors | ok |
| 02-objects-history 2.11 | en:319: explicit section cross-reference 12.9 | docs/OkkamaBible/chapters/en/12-objects.md:415 — ## 12.9 Objects are values | ok |
| 02-objects-history 2.11 | en:322: explicit section cross-reference 3.1 | docs/OkkamaBible/chapters/en/03-manifesto.md:14 — ## 3.1 Rule one: objects expose behaviour, not state | ok |
| 02-objects-history 2.11 | en:323: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/en/27-road-ahead.md:119 — ## 27.4 Open questions | ok |
| 02-objects-history 2.11 | en:326: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 03-manifesto 3.12 | en:316: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 03-manifesto 3.13 | en:329: explicit section cross-reference 12.10 | docs/OkkamaBible/chapters/en/12-objects.md:443 — ## 12.10 Handing `self` out of a constructor | ok |
| 03-manifesto 3.13 | en:330: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/en/13-actions.md:392 — ## 13.11 When a value must change: `Cell` | ok |
| 03-manifesto 3.13 | en:331: explicit section cross-reference 13.6 | docs/OkkamaBible/chapters/en/13-actions.md:246 — ## 13.6 The result must be used | ok |
| 03-manifesto 3.13 | en:333: explicit section cross-reference 5.2 | docs/OkkamaBible/chapters/en/05-numbers.md:45 — ## 5.2 Exact integers | ok |
| 03-manifesto 3.13 | en:335: explicit section cross-reference 5.12 | docs/OkkamaBible/chapters/en/05-numbers.md:332 — ## 5.12 Floating point in practice: cancellation and compensated sums | ok |
| 03-manifesto 3.13 | en:339: explicit section cross-reference 11.10 | docs/OkkamaBible/chapters/en/11-resources.md:369 — ## 11.10 Close early, destroy anyway | ok |
| 03-manifesto 3.13 | en:340: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/en/21-processes.md:645 — ## 21.6 What an embedder can deny | ok |
| 03-manifesto 3.13 | en:340: explicit section cross-reference 21.7 | docs/OkkamaBible/chapters/en/21-processes.md:674 — ## 21.7 The command line keeps the user's authority | ok |
| 04-types 4.5 | en:135: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/en/08-collections.md:9 — ## 8.1 Arrays | ok |
| 04-types 4.7 | en:213: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/en/08-collections.md:9 — ## 8.1 Arrays | ok |
| 04-types 4.8 | en:228: explicit section cross-reference 5.7 | docs/OkkamaBible/chapters/en/05-numbers.md:195 — ## 5.7 Conversions | ok |
| 04-types 4.9 | en:276: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/en/14-roles.md:96 — ## 14.3 A role reference limits what its holder can do | ok |
| 04-types 4.10 | en:307: explicit section cross-reference 4.4 | docs/OkkamaBible/chapters/en/04-types.md:84 — ## 4.4 Nominal, not structural | ok |
| 04-types 4.11 | en:360: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/en/04-types.md:140 — ## 4.6 The top type `any` | ok |
| 04-types 4.12 | en:375: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/en/27-road-ahead.md:119 — ## 27.4 Open questions | ok |
| 05-numbers 5.3 | en:74: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/en/10-failure.md:178 — ## 10.4 Bugs are not values: panic and runtime errors | ok |
| 05-numbers 5.3 | en:79: explicit section cross-reference 5.4 | docs/OkkamaBible/chapters/en/05-numbers.md:112 — ## 5.4 Exact rationals | ok |
| 05-numbers 5.3 | en:110: explicit section cross-reference 5.7 | docs/OkkamaBible/chapters/en/05-numbers.md:195 — ## 5.7 Conversions | ok |
| 05-numbers 5.9 | en:263: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/en/05-numbers.md:142 — ## 5.5 Floating point, kept finite | ok |
| 05-numbers 5.10 | en:288: explicit section cross-reference 5.2 | docs/OkkamaBible/chapters/en/05-numbers.md:45 — ## 5.2 Exact integers | ok |
| 05-numbers 5.11 | en:298: explicit section cross-reference 5.4 | docs/OkkamaBible/chapters/en/05-numbers.md:112 — ## 5.4 Exact rationals | ok |
| 05-numbers 5.11 | en:325: explicit section cross-reference 5.4 | docs/OkkamaBible/chapters/en/05-numbers.md:112 — ## 5.4 Exact rationals | ok |
| 05-numbers 5.12 | en:334: explicit section cross-reference 5.10 | docs/OkkamaBible/chapters/en/05-numbers.md:267 — ## 5.10 A worked example: drift and exact money | ok |
| 05-numbers 5.12 | en:362: explicit section cross-reference 5.11 | docs/OkkamaBible/chapters/en/05-numbers.md:296 — ## 5.11 What exactness costs, in digits | ok |
| 05-numbers 5.13 | en:413: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/en/19-modules.md:441 — ## 19.6 Module constants | ok |
| 05-numbers 5.14 | en:424: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/en/05-numbers.md:142 — ## 5.5 Floating point, kept finite | ok |
| 05-numbers 5.14 | en:437: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/en/05-numbers.md:142 — ## 5.5 Floating point, kept finite | ok |
| 06-text 6.2 | en:67: explicit section cross-reference 6.8 | docs/OkkamaBible/chapters/en/06-text.md:225 — ## 6.8 What text costs | ok |
| 06-text 6.10 | en:283: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/en/06-text.md:110 — ## 6.4 What a string can do | ok |
| 06-text 6.10 | en:291: explicit section cross-reference 6.5 | docs/OkkamaBible/chapters/en/06-text.md:155 — ## 6.5 Equality and normalisation | ok |
| 06-text 6.10 | en:297: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/en/06-text.md:110 — ## 6.4 What a string can do | ok |
| 06-text 6.11 | en:311: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/en/06-text.md:110 — ## 6.4 What a string can do | ok |
| 07-absence 7.4 | en:118: explicit section cross-reference 7.5 | docs/OkkamaBible/chapters/en/07-absence.md:139 — ## 7.5 `else` in detail | ok |
| 07-absence 7.4 | en:128: explicit section cross-reference 7.3 | docs/OkkamaBible/chapters/en/07-absence.md:57 — ## 7.3 `Maybe<T>` | ok |
| 07-absence 7.6 | en:171: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 07-absence 7.6 | en:178: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/en/08-collections.md:107 — ## 8.3 Maps | ok |
| 07-absence 7.10 | en:279: explicit section cross-reference 7.3 | docs/OkkamaBible/chapters/en/07-absence.md:57 — ## 7.3 `Maybe<T>` | ok |
| 07-absence 7.10 | en:286: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/en/08-collections.md:107 — ## 8.3 Maps | ok |
| 07-absence 7.14 | en:368: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/en/27-road-ahead.md:119 — ## 27.4 Open questions | ok |
| 07-absence 7.14 | en:373: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/en/27-road-ahead.md:92 — ## 27.3 The library and the tools | ok |
| 08-collections 8.1 | en:75: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 08-collections 8.3 | en:150: explicit section cross-reference 10.6 | docs/OkkamaBible/chapters/en/10-failure.md:354 — ## 10.6 throw | ok |
| 08-collections 8.10 | en:357: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/en/08-collections.md:107 — ## 8.3 Maps | ok |
| 08-collections 8.10 | en:359: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 08-collections 8.11 | en:382: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/en/13-actions.md:199 — ## 13.5 Successors | ok |
| 08-collections 8.11 | en:394: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/en/08-collections.md:173 — ## 8.5 Building and changing collections | ok |
| 08-collections 8.11 | en:402: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/en/08-collections.md:77 — ## 8.2 Functional operations | ok |
| 08-collections 8.11 | en:407: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/en/27-road-ahead.md:92 — ## 27.3 The library and the tools | ok |
| 08-collections 8.12 | en:427: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/en/08-collections.md:107 — ## 8.3 Maps | ok |
| 08-collections 8.12 | en:433: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/en/08-collections.md:77 — ## 8.2 Functional operations | ok |
| 08-collections 8.12 | en:437: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/en/08-collections.md:173 — ## 8.5 Building and changing collections | ok |
| 08-collections 8.13 | en:442: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/en/08-collections.md:173 — ## 8.5 Building and changing collections | ok |
| 09-expressions 9.2 | en:73: explicit section cross-reference 9.5 | docs/OkkamaBible/chapters/en/09-expressions.md:221 — ## 9.5 Loops | ok |
| 09-expressions 9.3 | en:125: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/en/14-roles.md:281 — ## 14.7 Operators are roles | ok |
| 09-expressions 9.8 | en:333: explicit section cross-reference 9.2 | docs/OkkamaBible/chapters/en/09-expressions.md:49 — ## 9.2 Names are bound once | ok |
| 09-expressions 9.9 | en:368: explicit section cross-reference 9.5 | docs/OkkamaBible/chapters/en/09-expressions.md:221 — ## 9.5 Loops | ok |
| 09-expressions 9.9 | en:373: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/en/13-actions.md:279 — ## 13.7 Rebinding a name | ok |
| 09-expressions 9.10 | en:408: explicit section cross-reference 9.1 | docs/OkkamaBible/chapters/en/09-expressions.md:22 — ## 9.1 Blocks have values | ok |
| 09-expressions 9.10 | en:410: explicit section cross-reference 9.5 | docs/OkkamaBible/chapters/en/09-expressions.md:221 — ## 9.5 Loops | ok |
| 09-expressions 9.10 | en:411: explicit section cross-reference 9.2 | docs/OkkamaBible/chapters/en/09-expressions.md:49 — ## 9.2 Names are bound once | ok |
| 10-failure intro | en:40: explicit section cross-reference 10.13 | docs/OkkamaBible/chapters/en/10-failure.md:641 — ## 10.13 Budgets are not failures | ok |
| 10-failure 10.4 | en:185: explicit section cross-reference 10.9 | docs/OkkamaBible/chapters/en/10-failure.md:512 — ## 10.9 confirm: the contract inside the code | ok |
| 10-failure 10.4 | en:188: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/en/04-types.md:140 — ## 4.6 The top type `any` | ok |
| 10-failure 10.5 | en:332: explicit section cross-reference 10.11 | docs/OkkamaBible/chapters/en/10-failure.md:579 — ## 10.11 Failures from the host | ok |
| 10-failure 10.6 | en:384: explicit section cross-reference 10.9 | docs/OkkamaBible/chapters/en/10-failure.md:512 — ## 10.9 confirm: the contract inside the code | ok |
| 10-failure 10.6 | en:398: explicit section cross-reference 9.7 | docs/OkkamaBible/chapters/en/09-expressions.md:302 — ## 9.7 Order of evaluation | ok |
| 10-failure 10.7 | en:449: explicit section cross-reference 10.8 | docs/OkkamaBible/chapters/en/10-failure.md:471 — ## 10.8 Causes | ok |
| 10-failure 10.7 | en:467: explicit section cross-reference 9.4 | docs/OkkamaBible/chapters/en/09-expressions.md:128 — ## 9.4 Choosing | ok |
| 10-failure 10.8 | en:494: explicit section cross-reference 10.15 | docs/OkkamaBible/chapters/en/10-failure.md:685 — ## 10.15 What reaches the top | ok |
| 10-failure 10.8 | en:510: explicit section cross-reference 11.14 | docs/OkkamaBible/chapters/en/11-resources.md:480 — ## 11.14 When cleanup itself fails | ok |
| 11-resources 11.2 | en:65: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| 11-resources 11.3 | en:107: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/en/20-async.md:658 — ## 20.9 Resources across suspension | ok |
| 11-resources 11.4 | en:137: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/en/11-resources.md:292 — ## 11.7 Cleanup on the failure path | ok |
| 11-resources 11.5 | en:169: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/en/20-async.md:658 — ## 20.9 Resources across suspension | ok |
| 11-resources 11.5 | en:175: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/en/20-async.md:658 — ## 20.9 Resources across suspension | ok |
| 11-resources 11.5 | en:186: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 11-resources 11.5 | en:247: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/en/13-actions.md:392 — ## 13.11 When a value must change: `Cell` | ok |
| 11-resources 11.5 | en:259: explicit section cross-reference 11.10 | docs/OkkamaBible/chapters/en/11-resources.md:369 — ## 11.10 Close early, destroy anyway | ok |
| 11-resources 11.5 | en:264: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 11-resources 11.8 | en:329: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/en/20-async.md:658 — ## 20.9 Resources across suspension | ok |
| 11-resources 11.11 | en:406: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/en/13-actions.md:279 — ## 13.7 Rebinding a name | ok |
| 11-resources 11.11 | en:412: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| 11-resources 11.11 | en:421: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 11-resources 11.12 | en:434: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| 11-resources 11.13 | en:461: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/en/11-resources.md:292 — ## 11.7 Cleanup on the failure path | ok |
| 11-resources 11.13 | en:470: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| 11-resources 11.14 | en:484: explicit section cross-reference 11.4 | docs/OkkamaBible/chapters/en/11-resources.md:115 — ## 11.4 destroy | ok |
| 12-objects 12.1 | en:44: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 12-objects 12.3 | en:146: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/en/13-actions.md:279 — ## 13.7 Rebinding a name | ok |
| 12-objects 12.3 | en:150: explicit section cross-reference 13.2 | docs/OkkamaBible/chapters/en/13-actions.md:97 — ## 13.2 Parameters and calls | ok |
| 12-objects 12.5 | en:187: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/en/13-actions.md:126 — ## 13.3 Overloads | ok |
| 12-objects 12.6 | en:230: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/en/11-resources.md:292 — ## 11.7 Cleanup on the failure path | ok |
| 12-objects 12.8 | en:326: explicit section cross-reference 13.13 | docs/OkkamaBible/chapters/en/13-actions.md:444 — ## 13.13 A value computed once: `once let` | ok |
| 12-objects 12.8 | en:331: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| 12-objects 12.9 | en:425: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 12-objects 12.9 | en:429: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 12-objects 12.11 | en:486: explicit section cross-reference 12.6 | docs/OkkamaBible/chapters/en/12-objects.md:210 — ## 12.6 Validation belongs in the constructor | ok |
| 12-objects 12.11 | en:521: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/en/11-resources.md:292 — ## 11.7 Cleanup on the failure path | ok |
| 12-objects 12.11 | en:535: explicit section cross-reference 11.4 | docs/OkkamaBible/chapters/en/11-resources.md:115 — ## 11.4 destroy | ok |
| 12-objects 12.11 | en:541: explicit section cross-reference 12.10 | docs/OkkamaBible/chapters/en/12-objects.md:443 — ## 12.10 Handing `self` out of a constructor | ok |
| 12-objects 12.11 | en:548: explicit section cross-reference 12.10 | docs/OkkamaBible/chapters/en/12-objects.md:443 — ## 12.10 Handing `self` out of a constructor | ok |
| 12-objects 12.12 | en:599: explicit section cross-reference 12.6 | docs/OkkamaBible/chapters/en/12-objects.md:210 — ## 12.6 Validation belongs in the constructor | ok |
| 13-actions 13.1 | en:66: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/en/17-generics.md:139 — ## 17.3 Inference at construction | ok |
| 13-actions 13.1 | en:67: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 13-actions 13.1 | en:77: explicit section cross-reference 10.13 | docs/OkkamaBible/chapters/en/10-failure.md:641 — ## 10.13 Budgets are not failures | ok |
| 13-actions 13.1 | en:94: explicit section cross-reference 18.11 | docs/OkkamaBible/chapters/en/18-closures.md:511 — ## 18.11 Limits | ok |
| 13-actions 13.3 | en:135: explicit section cross-reference 12.5 | docs/OkkamaBible/chapters/en/12-objects.md:184 — ## 12.5 Several constructors | ok |
| 13-actions 13.3 | en:136: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/en/14-roles.md:21 — ## 14.1 Declaring a role | ok |
| 13-actions 13.3 | en:154: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/en/14-roles.md:281 — ## 14.7 Operators are roles | ok |
| 13-actions 13.6 | en:262: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/en/13-actions.md:279 — ## 13.7 Rebinding a name | ok |
| 13-actions 13.6 | en:269: explicit section cross-reference 13.14 | docs/OkkamaBible/chapters/en/13-actions.md:471 — ## 13.14 Async successors | ok |
| 13-actions 13.14 | en:483: explicit section cross-reference 13.8 | docs/OkkamaBible/chapters/en/13-actions.md:314 — ## 13.8 Successors and failure | ok |
| 13-actions 13.14 | en:491: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/en/20-async.md:26 — ## 20.1 A future is a value that is not computed yet | ok |
| 13-actions 13.15 | en:517: explicit section cross-reference 13.6 | docs/OkkamaBible/chapters/en/13-actions.md:246 — ## 13.6 The result must be used | ok |
| 13-actions 13.17 | en:548: explicit section cross-reference 13.12 | docs/OkkamaBible/chapters/en/13-actions.md:427 — ## 13.12 What a successor costs | ok |
| 14-roles 14.1 | en:36: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/en/13-actions.md:126 — ## 13.3 Overloads | ok |
| 14-roles 14.2 | en:94: explicit section cross-reference 14.6 | docs/OkkamaBible/chapters/en/14-roles.md:250 — ## 14.6 Composition instead of inheritance | ok |
| 14-roles 14.3 | en:113: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 14-roles 14.3 | en:124: explicit section cross-reference 16.5 | docs/OkkamaBible/chapters/en/16-enums.md:341 — ## 16.5 Closed or open: enums and roles | ok |
| 14-roles 14.3 | en:153: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 14-roles 14.4 | en:197: explicit section cross-reference 17.4 | docs/OkkamaBible/chapters/en/17-generics.md:280 — ## 17.4 Bounds | ok |
| 14-roles 14.7 | en:300: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 14-roles 14.7 | en:309: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/en/13-actions.md:126 — ## 13.3 Overloads | ok |
| 14-roles 14.8 | en:349: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 14-roles 14.9 | en:380: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/en/14-roles.md:21 — ## 14.1 Declaring a role | ok |
| 14-roles 14.9 | en:408: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/en/20-async.md:829 — ## 20.11 Async in roles, generics and tests | ok |
| 14-roles 14.10 | en:425: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 14-roles 14.10 | en:444: explicit section cross-reference 14.6 | docs/OkkamaBible/chapters/en/14-roles.md:250 — ## 14.6 Composition instead of inheritance | ok |
| 14-roles 14.12 | en:469: explicit section cross-reference 14.6 | docs/OkkamaBible/chapters/en/14-roles.md:250 — ## 14.6 Composition instead of inheritance | ok |
| 15-testing 15.1 | en:49: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/en/15-testing.md:334 — ## 15.9 The rest of the toolbox | ok |
| 15-testing 15.1 | en:56: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/en/15-testing.md:334 — ## 15.9 The rest of the toolbox | ok |
| 15-testing 15.2 | en:67: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 15-testing 15.2 | en:112: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/en/15-testing.md:334 — ## 15.9 The rest of the toolbox | ok |
| 15-testing 15.4 | en:164: explicit section cross-reference 15.5 | docs/OkkamaBible/chapters/en/15-testing.md:184 — ## 15.5 State in a fake | ok |
| 15-testing 15.5 | en:222: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/en/25-patterns.md:121 — ## 25.3 Change as a value: successor pipelines | ok |
| 15-testing 15.8 | en:298: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/en/20-async.md:829 — ## 20.11 Async in roles, generics and tests | ok |
| 15-testing 15.8 | en:318: explicit section cross-reference 15.7 | docs/OkkamaBible/chapters/en/15-testing.md:265 — ## 15.7 A worked suite: a service with a clock and a store | ok |
| 15-testing 15.8 | en:328: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/en/20-async.md:829 — ## 20.11 Async in roles, generics and tests | ok |
| 15-testing 15.9 | en:394: explicit section cross-reference 22.12 | docs/OkkamaBible/chapters/en/22-stdlib.md:376 — ## 22.12 `okkama man`: the reference lives in the source | ok |
| 15-testing 15.10 | en:427: explicit section cross-reference 15.1 | docs/OkkamaBible/chapters/en/15-testing.md:17 — ## 15.1 Tests live next to the code | ok |
| 16-enums 16.6 | en:409: explicit section cross-reference 16.5 | docs/OkkamaBible/chapters/en/16-enums.md:341 — ## 16.5 Closed or open: enums and roles | ok |
| 16-enums 16.7 | en:432: explicit section cross-reference 16.1 | docs/OkkamaBible/chapters/en/16-enums.md:24 — ## 16.1 A closed set of names | ok |
| 17-generics 17.3 | en:196: explicit section cross-reference 17.9 | docs/OkkamaBible/chapters/en/17-generics.md:493 — ## 17.9 Generics in the standard library | ok |
| 17-generics 17.3 | en:230: explicit section cross-reference 13.1 | docs/OkkamaBible/chapters/en/13-actions.md:20 — ## 13.1 An action is a typed request | ok |
| 17-generics 17.3 | en:253: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 17-generics 17.3 | en:271: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 17-generics 17.4 | en:332: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/en/14-roles.md:281 — ## 14.7 Operators are roles | ok |
| 17-generics 17.6 | en:374: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 17-generics 17.6 | en:390: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| 17-generics 17.6 | en:391: explicit section cross-reference 20.8 | docs/OkkamaBible/chapters/en/20-async.md:581 — ## 20.8 Waiting for each other: events, locks, semaphores, barriers | ok |
| 17-generics 17.11 | en:541: explicit section cross-reference 17.1 | docs/OkkamaBible/chapters/en/17-generics.md:25 — ## 17.1 Parameters on objects, roles and enums | ok |
| 17-generics 17.11 | en:550: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/en/17-generics.md:139 — ## 17.3 Inference at construction | ok |
| 18-closures 18.3 | en:181: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/en/17-generics.md:139 — ## 17.3 Inference at construction | ok |
| 18-closures 18.5 | en:271: explicit section cross-reference 18.3 | docs/OkkamaBible/chapters/en/18-closures.md:168 — ## 18.3 Types are exact | ok |
| 18-closures 18.5 | en:274: explicit section cross-reference 18.2 | docs/OkkamaBible/chapters/en/18-closures.md:69 — ## 18.2 What a closure remembers | ok |
| 18-closures 18.5 | en:275: explicit section cross-reference 18.2 | docs/OkkamaBible/chapters/en/18-closures.md:69 — ## 18.2 What a closure remembers | ok |
| 18-closures 18.5 | en:279: explicit section cross-reference 18.3 | docs/OkkamaBible/chapters/en/18-closures.md:168 — ## 18.3 Types are exact | ok |
| 18-closures 18.5 | en:281: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/en/20-async.md:829 — ## 20.11 Async in roles, generics and tests | ok |
| 18-closures 18.6 | en:313: explicit section cross-reference 18.2 | docs/OkkamaBible/chapters/en/18-closures.md:69 — ## 18.2 What a closure remembers | ok |
| 18-closures 18.6 | en:318: explicit section cross-reference 18.5 | docs/OkkamaBible/chapters/en/18-closures.md:252 — ## 18.5 Bound actions: an object's action as a value | ok |
| 18-closures 18.6 | en:351: explicit section cross-reference 18.7 | docs/OkkamaBible/chapters/en/18-closures.md:354 — ## 18.7 Closures or objects | ok |
| 18-closures 18.9 | en:489: explicit section cross-reference 18.1 | docs/OkkamaBible/chapters/en/18-closures.md:23 — ## 18.1 Writing an anonymous action | ok |
| 18-closures 18.11 | en:528: explicit section cross-reference 18.5 | docs/OkkamaBible/chapters/en/18-closures.md:252 — ## 18.5 Bound actions: an object's action as a value | ok |
| 19-modules 19.5 | en:430: explicit section cross-reference 12.7 | docs/OkkamaBible/chapters/en/12-objects.md:242 — ## 12.7 Actions and hidden actions | ok |
| 19-modules 19.7 | en:760: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/en/27-road-ahead.md:92 — ## 27.3 The library and the tools | ok |
| 20-async 20.1 | en:40: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| 20-async 20.1 | en:75: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/en/20-async.md:183 — ## 20.4 `spawn`: work that runs beside its starter | ok |
| 20-async 20.2 | en:113: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| 20-async 20.3 | en:166: explicit section cross-reference 20.15 | docs/OkkamaBible/chapters/en/20-async.md:1041 — ## 20.15 Limits | ok |
| 20-async 20.5 | en:289: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 20-async 20.5 | en:303: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 20-async 20.5 | en:340: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 20-async 20.6 | en:346: explicit section cross-reference 20.8 | docs/OkkamaBible/chapters/en/20-async.md:581 — ## 20.8 Waiting for each other: events, locks, semaphores, barriers | ok |
| 20-async 20.6 | en:392: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/en/20-async.md:658 — ## 20.9 Resources across suspension | ok |
| 20-async 20.6 | en:428: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/en/20-async.md:434 — ## 20.7 Fan-out, races and deadlines | ok |
| 20-async 20.7 | en:453: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| 20-async 20.7 | en:469: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| 20-async 20.7 | en:477: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/en/17-generics.md:139 — ## 17.3 Inference at construction | ok |
| 20-async 20.7 | en:505: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/en/20-async.md:960 — ## 20.13 Failures across tasks | ok |
| 20-async 20.7 | en:511: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 20-async 20.7 | en:516: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 20-async 20.7 | en:570: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| 20-async 20.7 | en:574: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| 20-async 20.8 | en:599: explicit section cross-reference 18.6 | docs/OkkamaBible/chapters/en/18-closures.md:300 — ## 18.6 Closures in the standard library | ok |
| 20-async 20.8 | en:602: explicit section cross-reference 17.6 | docs/OkkamaBible/chapters/en/17-generics.md:349 — ## 17.6 A specialization is a type | ok |
| 20-async 20.8 | en:645: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| 20-async 20.8 | en:654: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 20-async 20.9 | en:680: explicit section cross-reference 11.3 | docs/OkkamaBible/chapters/en/11-resources.md:67 — ## 11.3 defer | ok |
| 20-async 20.9 | en:726: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/en/20-async.md:960 — ## 20.13 Failures across tasks | ok |
| 20-async 20.9 | en:755: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/en/20-async.md:960 — ## 20.13 Failures across tasks | ok |
| 20-async 20.11 | en:855: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/en/20-async.md:183 — ## 20.4 `spawn`: work that runs beside its starter | ok |
| 20-async 20.12 | en:915: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| 20-async 20.12 | en:954: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| 20-async 20.13 | en:979: explicit section cross-reference 11.14 | docs/OkkamaBible/chapters/en/11-resources.md:480 — ## 11.14 When cleanup itself fails | ok |
| 20-async 20.13 | en:999: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/en/20-async.md:658 — ## 20.9 Resources across suspension | ok |
| 20-async 20.16 | en:1062: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/en/20-async.md:26 — ## 20.1 A future is a value that is not computed yet | ok |
| 21-processes 21.1 | en:35: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/en/21-processes.md:645 — ## 21.6 What an embedder can deny | ok |
| 21-processes 21.1 | en:41: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/en/21-processes.md:645 — ## 21.6 What an embedder can deny | ok |
| 21-processes 21.4 | en:108: explicit section cross-reference 21.7 | docs/OkkamaBible/chapters/en/21-processes.md:674 — ## 21.7 The command line keeps the user's authority | ok |
| 21-processes 21.4 | en:142: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/en/21-processes.md:72 — ## 21.3 Native objects: handles | ok |
| 21-processes 21.4 | en:156: explicit section cross-reference 21.5 | docs/OkkamaBible/chapters/en/21-processes.md:199 — ## 21.5 Running other programs | ok |
| 21-processes 21.5 | en:228: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/en/21-processes.md:72 — ## 21.3 Native objects: handles | ok |
| 21-processes 21.5 | en:270: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/en/20-async.md:183 — ## 20.4 `spawn`: work that runs beside its starter | ok |
| 21-processes 21.5 | en:402: explicit section cross-reference 21.5 | docs/OkkamaBible/chapters/en/21-processes.md:199 — ## 21.5 Running other programs | ok |
| 21-processes 21.5 | en:404: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/en/21-processes.md:645 — ## 21.6 What an embedder can deny | ok |
| 21-processes 21.5 | en:446: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/en/21-processes.md:13 — ## 21.1 One door to the host | ok |
| 21-processes 21.5 | en:453: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/en/21-processes.md:72 — ## 21.3 Native objects: handles | ok |
| 21-processes 21.6 | en:665: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/en/21-processes.md:13 — ## 21.1 One door to the host | ok |
| 21-processes 21.7 | en:690: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/en/21-processes.md:104 — ## 21.4 Authority is a value | ok |
| 21-processes 21.8 | en:708: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/en/21-processes.md:13 — ## 21.1 One door to the host | ok |
| 22-stdlib 22.3 | en:89: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 22-stdlib 22.5 | en:190: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/en/08-collections.md:173 — ## 8.5 Building and changing collections | ok |
| 22-stdlib 22.6 | en:224: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/en/21-processes.md:104 — ## 21.4 Authority is a value | ok |
| 22-stdlib 22.10 | en:308: explicit section cross-reference 22.2 | docs/OkkamaBible/chapters/en/22-stdlib.md:40 — ## 22.2 The reference: `json` | ok |
| 22-stdlib 22.10 | en:332: explicit section cross-reference 22.4 | docs/OkkamaBible/chapters/en/22-stdlib.md:113 — ## 22.4 Flat, short, one way | ok |
| 22-stdlib 22.11 | en:364: explicit section cross-reference 22.10 | docs/OkkamaBible/chapters/en/22-stdlib.md:306 — ## 22.10 Reading like json, everywhere | ok |
| 22-stdlib 22.12 | en:416: explicit section cross-reference 22.5 | docs/OkkamaBible/chapters/en/22-stdlib.md:172 — ## 22.5 Readable and efficient | ok |
| 22-stdlib 22.13 | en:438: explicit section cross-reference 22.4 | docs/OkkamaBible/chapters/en/22-stdlib.md:113 — ## 22.4 Flat, short, one way | ok |
| 22-stdlib 22.13 | en:443: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/en/22-stdlib.md:195 — ## 22.6 Explicit authority, no global state | ok |
| 22-stdlib 22.13 | en:456: explicit section cross-reference 22.3 | docs/OkkamaBible/chapters/en/22-stdlib.md:67 — ## 22.3 Objects are mechanisms, not records | ok |
| 22-stdlib 22.16 | en:538: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/en/22-stdlib.md:195 — ## 22.6 Explicit authority, no global state | ok |
| 22-stdlib 22.17 | en:588: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 22-stdlib 22.17 | en:601: explicit section cross-reference 22.15 | docs/OkkamaBible/chapters/en/22-stdlib.md:490 — ## 22.15 Codecs: one object per direction | ok |
| 22-stdlib 22.17 | en:644: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/en/22-stdlib.md:195 — ## 22.6 Explicit authority, no global state | ok |
| 23-cli 23.3 | en:128: explicit section cross-reference 23.6 | docs/OkkamaBible/chapters/en/23-cli.md:230 — ## 23.6 Testing a tool without a terminal | ok |
| 23-cli 23.3 | en:151: explicit section cross-reference 23.5 | docs/OkkamaBible/chapters/en/23-cli.md:189 — ## 23.5 Failures at the edge | ok |
| 23-cli 23.4 | en:157: explicit section cross-reference 25.5 | docs/OkkamaBible/chapters/en/25-patterns.md:275 — ## 25.5 Every dependency is a role, every role has a fake | ok |
| 23-cli 23.5 | en:215: explicit section cross-reference 10.11 | docs/OkkamaBible/chapters/en/10-failure.md:579 — ## 10.11 Failures from the host | ok |
| 23-cli 23.5 | en:221: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/en/10-failure.md:178 — ## 10.4 Bugs are not values: panic and runtime errors | ok |
| 23-cli 23.10 | en:383: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/en/21-processes.md:104 — ## 21.4 Authority is a value | ok |
| 23-cli 23.13 | en:476: explicit section cross-reference 23.7 | docs/OkkamaBible/chapters/en/23-cli.md:255 — ## 23.7 Input: whole or streamed | ok |
| 24-web intro | en:18: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/en/25-patterns.md:476 — ## 25.9 Shared state has one owner | ok |
| 24-web 24.2 | en:60: explicit section cross-reference 25.5 | docs/OkkamaBible/chapters/en/25-patterns.md:275 — ## 25.5 Every dependency is a role, every role has a fake | ok |
| 24-web 24.2 | en:61: explicit section cross-reference 24.9 | docs/OkkamaBible/chapters/en/24-web.md:354 — ## 24.9 A database behind the role | ok |
| 24-web 24.2 | en:65: explicit section cross-reference 24.8 | docs/OkkamaBible/chapters/en/24-web.md:314 — ## 24.8 State shared between requests | ok |
| 24-web 24.2 | en:69: explicit section cross-reference 24.6 | docs/OkkamaBible/chapters/en/24-web.md:189 — ## 24.6 Exception scopes | ok |
| 24-web 24.4 | en:143: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/en/08-collections.md:107 — ## 8.3 Maps | ok |
| 24-web 24.5 | en:156: explicit section cross-reference 23.5 | docs/OkkamaBible/chapters/en/23-cli.md:189 — ## 23.5 Failures at the edge | ok |
| 24-web 24.6 | en:221: explicit section cross-reference 10.12 | docs/OkkamaBible/chapters/en/10-failure.md:615 — ## 10.12 A boundary in practice | ok |
| 24-web 24.6 | en:240: explicit section cross-reference 24.9 | docs/OkkamaBible/chapters/en/24-web.md:354 — ## 24.9 A database behind the role | ok |
| 24-web 24.7 | en:312: explicit section cross-reference 25.7 | docs/OkkamaBible/chapters/en/25-patterns.md:410 — ## 25.7 Resources belong to scopes | ok |
| 24-web 24.8 | en:318: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/en/25-patterns.md:476 — ## 25.9 Shared state has one owner | ok |
| 24-web 24.8 | en:338: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| 24-web 24.8 | en:349: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/en/25-patterns.md:476 — ## 25.9 Shared state has one owner | ok |
| 24-web 24.9 | en:375: explicit section cross-reference 10.6 | docs/OkkamaBible/chapters/en/10-failure.md:354 — ## 10.6 throw | ok |
| 24-web 24.9 | en:378: explicit section cross-reference 24.4 | docs/OkkamaBible/chapters/en/24-web.md:109 — ## 24.4 Lists come in pages | ok |
| 24-web 24.9 | en:387: explicit section cross-reference 24.10 | docs/OkkamaBible/chapters/en/24-web.md:423 — ## 24.10 Testing without a network | ok |
| 24-web 24.9 | en:392: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| 24-web 24.9 | en:394: explicit section cross-reference 24.11 | docs/OkkamaBible/chapters/en/24-web.md:466 — ## 24.11 Running it | ok |
| 24-web 24.10 | en:452: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/en/20-async.md:183 — ## 20.4 `spawn`: work that runs beside its starter | ok |
| 24-web 24.10 | en:458: explicit section cross-reference 24.8 | docs/OkkamaBible/chapters/en/24-web.md:314 — ## 24.8 State shared between requests | ok |
| 24-web 24.11 | en:478: explicit section cross-reference 24.9 | docs/OkkamaBible/chapters/en/24-web.md:354 — ## 24.9 A database behind the role | ok |
| 24-web 24.11 | en:491: explicit section cross-reference 23.10 | docs/OkkamaBible/chapters/en/23-cli.md:374 — ## 23.10 Configuration and the environment | ok |
| 25-patterns 25.3 | en:178: explicit section cross-reference 12.4 | docs/OkkamaBible/chapters/en/12-objects.md:156 — ## 12.4 Shorthand constructors | ok |
| 25-patterns 25.3 | en:213: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/en/25-patterns.md:121 — ## 25.3 Change as a value: successor pipelines | ok |
| 25-patterns 25.4 | en:268: explicit section cross-reference 25.8 | docs/OkkamaBible/chapters/en/25-patterns.md:445 — ## 25.8 Absence is a type | ok |
| 25-patterns 25.4 | en:273: explicit section cross-reference 10.12 | docs/OkkamaBible/chapters/en/10-failure.md:615 — ## 10.12 A boundary in practice | ok |
| 25-patterns 25.5 | en:313: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/en/22-stdlib.md:195 — ## 22.6 Explicit authority, no global state | ok |
| 25-patterns 25.5 | en:338: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/en/25-patterns.md:476 — ## 25.9 Shared state has one owner | ok |
| 25-patterns 25.6 | en:359: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/en/15-testing.md:58 — ## 15.2 The `test` binding | ok |
| 25-patterns 25.6 | en:396: explicit section cross-reference 15.6 | docs/OkkamaBible/chapters/en/15-testing.md:232 — ## 15.6 Properties | ok |
| 25-patterns 25.6 | en:406: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/en/15-testing.md:334 — ## 15.9 The rest of the toolbox | ok |
| 25-patterns 25.9 | en:485: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 25-patterns 25.11 | en:546: explicit section cross-reference 25.2 | docs/OkkamaBible/chapters/en/25-patterns.md:46 — ## 25.2 Behaviour by composition, not by flags | ok |
| 25-patterns 25.13 | en:625: explicit section cross-reference 25.2 | docs/OkkamaBible/chapters/en/25-patterns.md:46 — ## 25.2 Behaviour by composition, not by flags | ok |
| 25-patterns 25.13 | en:626: explicit section cross-reference 25.2 | docs/OkkamaBible/chapters/en/25-patterns.md:46 — ## 25.2 Behaviour by composition, not by flags | ok |
| 25-patterns 25.13 | en:628: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/en/25-patterns.md:121 — ## 25.3 Change as a value: successor pipelines | ok |
| 25-patterns 25.13 | en:633: explicit section cross-reference 25.5 | docs/OkkamaBible/chapters/en/25-patterns.md:275 — ## 25.5 Every dependency is a role, every role has a fake | ok |
| 25-patterns 25.13 | en:634: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/en/25-patterns.md:121 — ## 25.3 Change as a value: successor pipelines | ok |
| 25-patterns 25.13 | en:636: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/en/25-patterns.md:121 — ## 25.3 Change as a value: successor pipelines | ok |
| 25-patterns 25.13 | en:636: explicit section cross-reference 14.5 | docs/OkkamaBible/chapters/en/14-roles.md:202 — ## 14.5 Successors through a role | ok |
| 26-among-languages 26.1 | en:28: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 26-among-languages 26.1 | en:39: explicit section cross-reference 1.10 | docs/OkkamaBible/chapters/en/01-razor.md:333 — ## 1.10 How to read this book | ok |
| 26-among-languages 26.2 | en:45: explicit section cross-reference 2.7 | docs/OkkamaBible/chapters/en/02-objects-history.md:146 — ## 2.7 Elegant Objects: the discipline | ok |
| 26-among-languages 26.2 | en:52: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/en/27-road-ahead.md:119 — ## 27.4 Open questions | ok |
| 26-among-languages 26.5 | en:106: explicit section cross-reference 11.1 | docs/OkkamaBible/chapters/en/11-resources.md:29 — ## 11.1 Memory and resources are different problems | ok |
| 26-among-languages 26.6 | en:119: explicit section cross-reference 14.10 | docs/OkkamaBible/chapters/en/14-roles.md:412 — ## 14.10 Where roles came from | ok |
| 26-among-languages 26.6 | en:123: explicit section cross-reference 4.5 | docs/OkkamaBible/chapters/en/04-types.md:106 — ## 4.5 Inference: local and exact | ok |
| 26-among-languages 26.6 | en:126: explicit section cross-reference 9.7 | docs/OkkamaBible/chapters/en/09-expressions.md:302 — ## 9.7 Order of evaluation | ok |
| 26-among-languages 26.7 | en:146: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/en/16-enums.md:152 — ## 16.3 `match` | ok |
| 26-among-languages 26.8 | en:165: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 26-among-languages 26.8 | en:168: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/en/05-numbers.md:142 — ## 5.5 Floating point, kept finite | ok |
| 26-among-languages 26.9 | en:192: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/en/01-razor.md:293 — ## 1.9 The razor at work: three decisions | ok |
| 26-among-languages 26.9 | en:197: explicit section cross-reference 10.19 | docs/OkkamaBible/chapters/en/10-failure.md:790 — ## 10.19 What this design costs | ok |
| 26-among-languages 26.10 | en:212: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 26-among-languages 26.11 | en:241: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| 26-among-languages 26.11 | en:255: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 26-among-languages 26.12 | en:279: explicit section cross-reference 20.2 | docs/OkkamaBible/chapters/en/20-async.md:77 — ## 20.2 Where futures came from | ok |
| 26-among-languages 26.12 | en:286: explicit section cross-reference 7.12 | docs/OkkamaBible/chapters/en/07-absence.md:322 — ## 7.12 How other languages handle absence | ok |
| 26-among-languages 26.12 | en:294: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/en/20-async.md:26 — ## 20.1 A future is a value that is not computed yet | ok |
| 26-among-languages 26.13 | en:307: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| 26-among-languages 26.13 | en:326: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/en/14-roles.md:96 — ## 14.3 A role reference limits what its holder can do | ok |
| 26-among-languages 26.14 | en:408: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| 27-road-ahead 27.1 | en:28: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/en/06-text.md:110 — ## 6.4 What a string can do | ok |
| 27-road-ahead 27.1 | en:29: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/en/08-collections.md:9 — ## 8.1 Arrays | ok |
| 27-road-ahead 27.1 | en:30: explicit section cross-reference 6.7 | docs/OkkamaBible/chapters/en/06-text.md:203 — ## 6.7 Characters | ok |
| 27-road-ahead 27.1 | en:31: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/en/08-collections.md:173 — ## 8.5 Building and changing collections | ok |
| 27-road-ahead 27.1 | en:32: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/en/08-collections.md:77 — ## 8.2 Functional operations | ok |
| 27-road-ahead 27.1 | en:33: explicit section cross-reference 13.2 | docs/OkkamaBible/chapters/en/13-actions.md:97 — ## 13.2 Parameters and calls | ok |
| 27-road-ahead 27.1 | en:34: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/en/13-actions.md:392 — ## 13.11 When a value must change: `Cell` | ok |
| 27-road-ahead 27.1 | en:35: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/en/19-modules.md:441 — ## 19.6 Module constants | ok |
| 27-road-ahead 27.1 | en:36: explicit section cross-reference 11.8 | docs/OkkamaBible/chapters/en/11-resources.md:317 — ## 11.8 async destroy | ok |
| 27-road-ahead 27.1 | en:37: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| 27-road-ahead 27.1 | en:38: explicit section cross-reference 4.5 | docs/OkkamaBible/chapters/en/04-types.md:106 — ## 4.5 Inference: local and exact | ok |
| 27-road-ahead 27.1 | en:39: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/en/14-roles.md:281 — ## 14.7 Operators are roles | ok |
| 27-road-ahead 27.1 | en:40: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/en/15-testing.md:58 — ## 15.2 The `test` binding | ok |
| 27-road-ahead 27.1 | en:41: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/en/08-collections.md:9 — ## 8.1 Arrays | ok |
| 27-road-ahead 27.1 | en:42: explicit section cross-reference 9.11 | docs/OkkamaBible/chapters/en/09-expressions.md:415 — ## 9.11 What is not there | ok |
| 27-road-ahead 27.1 | en:45: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/en/01-razor.md:293 — ## 1.9 The razor at work: three decisions | ok |
| 27-road-ahead 27.1 | en:58: explicit section cross-reference 5.11 | docs/OkkamaBible/chapters/en/05-numbers.md:296 — ## 5.11 What exactness costs, in digits | ok |
| 27-road-ahead 27.1 | en:64: explicit section cross-reference 13.14 | docs/OkkamaBible/chapters/en/13-actions.md:471 — ## 13.14 Async successors | ok |
| 27-road-ahead 27.1 | en:71: explicit section cross-reference 15.8 | docs/OkkamaBible/chapters/en/15-testing.md:295 — ## 15.8 Waiting without waiting: a retry policy | ok |
| 27-road-ahead 27.2 | en:83: explicit section cross-reference 16.7 | docs/OkkamaBible/chapters/en/16-enums.md:412 — ## 16.7 Where enums came from | ok |
| 27-road-ahead 27.2 | en:88: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/en/16-enums.md:152 — ## 16.3 `match` | ok |
| 27-road-ahead 27.3 | en:107: explicit section cross-reference 7.14 | docs/OkkamaBible/chapters/en/07-absence.md:363 — ## 7.14 Limits | ok |
| 27-road-ahead 27.3 | en:109: explicit section cross-reference 8.11 | docs/OkkamaBible/chapters/en/08-collections.md:370 — ## 8.11 Beyond arrays and maps: the library's collections | ok |
| 27-road-ahead 27.3 | en:113: explicit section cross-reference 19.11 | docs/OkkamaBible/chapters/en/19-modules.md:822 — ## 19.11 Limits | ok |
| 27-road-ahead 27.3 | en:115: explicit section cross-reference 21.8 | docs/OkkamaBible/chapters/en/21-processes.md:696 — ## 21.8 Limits | ok |
| 27-road-ahead 27.4 | en:138: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/en/04-types.md:140 — ## 4.6 The top type `any` | ok |
| 27-road-ahead 27.4 | en:141: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/en/14-roles.md:96 — ## 14.3 A role reference limits what its holder can do | ok |
| 27-road-ahead 27.4 | en:157: explicit section cross-reference 7.14 | docs/OkkamaBible/chapters/en/07-absence.md:363 — ## 7.14 Limits | ok |
| 27-road-ahead 27.4 | en:160: explicit section cross-reference 10.19 | docs/OkkamaBible/chapters/en/10-failure.md:790 — ## 10.19 What this design costs | ok |
| 27-road-ahead 27.4 | en:170: explicit section cross-reference 17.11 | docs/OkkamaBible/chapters/en/17-generics.md:538 — ## 17.11 Limits | ok |
| 27-road-ahead 27.4 | en:174: explicit section cross-reference 14.9 | docs/OkkamaBible/chapters/en/14-roles.md:354 — ## 14.9 Async actions in a role | ok |
| 27-road-ahead 27.5 | en:189: explicit section cross-reference 2.12 | docs/OkkamaBible/chapters/en/02-objects-history.md:328 — ## 2.12 What was lost | ok |
| 27-road-ahead 27.5 | en:191: explicit section cross-reference 14.12 | docs/OkkamaBible/chapters/en/14-roles.md:466 — ## 14.12 What this design costs | ok |
| 27-road-ahead 27.5 | en:192: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/en/14-roles.md:96 — ## 14.3 A role reference limits what its holder can do | ok |
| 27-road-ahead 27.5 | en:194: explicit section cross-reference 12.14 | docs/OkkamaBible/chapters/en/12-objects.md:642 — ## 12.14 What this design costs | ok |
| 27-road-ahead 27.5 | en:195: explicit section cross-reference 7.13 | docs/OkkamaBible/chapters/en/07-absence.md:347 — ## 7.13 What it costs | ok |
| 27-road-ahead 27.5 | en:197: explicit section cross-reference 10.19 | docs/OkkamaBible/chapters/en/10-failure.md:790 — ## 10.19 What this design costs | ok |
| 27-road-ahead 27.5 | en:198: explicit section cross-reference 15.12 | docs/OkkamaBible/chapters/en/15-testing.md:448 — ## 15.12 What this design costs | ok |
| 27-road-ahead 27.5 | en:200: explicit section cross-reference 15.11 | docs/OkkamaBible/chapters/en/15-testing.md:438 — ## 15.11 Limits of the runner | ok |
| 27-road-ahead 27.5 | en:202: explicit section cross-reference 16.1 | docs/OkkamaBible/chapters/en/16-enums.md:24 — ## 16.1 A closed set of names | ok |
| 27-road-ahead 27.5 | en:203: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/en/19-modules.md:441 — ## 19.6 Module constants | ok |
| 27-road-ahead 27.5 | en:204: explicit section cross-reference 11.16 | docs/OkkamaBible/chapters/en/11-resources.md:563 — ## 11.16 What this design costs | ok |
| 27-road-ahead 27.5 | en:206: explicit section cross-reference 12.11 | docs/OkkamaBible/chapters/en/12-objects.md:484 — ## 12.11 When construction fails | ok |
| 27-road-ahead 27.5 | en:208: explicit section cross-reference 6.11 | docs/OkkamaBible/chapters/en/06-text.md:309 — ## 6.11 Patterns without catastrophe | ok |
| 27-road-ahead 27.6 | en:218: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/en/27-road-ahead.md:92 — ## 27.3 The library and the tools | ok |
| 27-road-ahead 27.6 | en:219: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/en/27-road-ahead.md:119 — ## 27.4 Open questions | ok |
| 27-road-ahead 27.6 | en:219: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/en/01-razor.md:293 — ## 1.9 The razor at work: three decisions | ok |
| a-grammar A.2 | en:183: explicit section cross-reference 12.5 | docs/OkkamaBible/chapters/en/12-objects.md:184 — ## 12.5 Several constructors | ok |
| a-grammar A.2 | en:183: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/en/13-actions.md:126 — ## 13.3 Overloads | ok |
| a-grammar A.3 | en:318: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/en/16-enums.md:152 — ## 16.3 `match` | ok |
| a-grammar A.3 | en:328: explicit section cross-reference 9.4 | docs/OkkamaBible/chapters/en/09-expressions.md:128 — ## 9.4 Choosing | ok |
| a-grammar A.3 | en:350: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/en/10-failure.md:178 — ## 10.4 Bugs are not values: panic and runtime errors | ok |
| b-builtins B.1 | en:37: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/en/05-numbers.md:142 — ## 5.5 Floating point, kept finite | ok |
| b-builtins B.1 | en:41: explicit section cross-reference 5.3 | docs/OkkamaBible/chapters/en/05-numbers.md:63 — ## 5.3 Integer operations | ok |
| b-builtins B.4 | en:105: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/en/08-collections.md:77 — ## 8.2 Functional operations | ok |
| b-builtins B.4 | en:117: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| c-stdlib intro | en:5: explicit section cross-reference 22.12 | docs/OkkamaBible/chapters/en/22-stdlib.md:376 — ## 22.12 `okkama man`: the reference lives in the source | ok |
| d-glossary intro | en:8: explicit section cross-reference 13.1 | docs/OkkamaBible/chapters/en/13-actions.md:20 — ## 13.1 An action is a typed request | ok |
| d-glossary intro | en:12: explicit section cross-reference 18.1 | docs/OkkamaBible/chapters/en/18-closures.md:23 — ## 18.1 Writing an anonymous action | ok |
| d-glossary intro | en:16: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| d-glossary intro | en:20: explicit section cross-reference 18.1 | docs/OkkamaBible/chapters/en/18-closures.md:23 — ## 18.1 Writing an anonymous action | ok |
| d-glossary intro | en:24: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/en/04-types.md:140 — ## 4.6 The top type `any` | ok |
| d-glossary intro | en:24: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| d-glossary intro | en:27: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/en/20-async.md:26 — ## 20.1 A future is a value that is not computed yet | ok |
| d-glossary intro | en:31: explicit section cross-reference 11.8 | docs/OkkamaBible/chapters/en/11-resources.md:317 — ## 11.8 async destroy | ok |
| d-glossary intro | en:34: explicit section cross-reference 20.8 | docs/OkkamaBible/chapters/en/20-async.md:581 — ## 20.8 Waiting for each other: events, locks, semaphores, barriers | ok |
| d-glossary intro | en:39: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/en/21-processes.md:104 — ## 21.4 Authority is a value | ok |
| d-glossary intro | en:42: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/en/20-async.md:26 — ## 20.1 A future is a value that is not computed yet | ok |
| d-glossary intro | en:45: explicit section cross-reference 19.7 | docs/OkkamaBible/chapters/en/19-modules.md:468 — ## 19.7 Packages and blade | ok |
| d-glossary intro | en:48: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| d-glossary intro | en:52: explicit section cross-reference 18.5 | docs/OkkamaBible/chapters/en/18-closures.md:252 — ## 18.5 Bound actions: an object's action as a value | ok |
| d-glossary intro | en:56: explicit section cross-reference 10.13 | docs/OkkamaBible/chapters/en/10-failure.md:641 — ## 10.13 Budgets are not failures | ok |
| d-glossary intro | en:63: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| d-glossary intro | en:67: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/en/12-objects.md:259 — ## 12.8 Caps: a read-only view of an object | ok |
| d-glossary intro | en:70: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/en/13-actions.md:392 — ## 13.11 When a value must change: `Cell` | ok |
| d-glossary intro | en:73: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| d-glossary intro | en:76: explicit section cross-reference 16.4 | docs/OkkamaBible/chapters/en/16-enums.md:316 — ## 16.4 Compact cases | ok |
| d-glossary intro | en:79: explicit section cross-reference 9.4 | docs/OkkamaBible/chapters/en/09-expressions.md:128 — ## 9.4 Choosing | ok |
| d-glossary intro | en:82: explicit section cross-reference 10.9 | docs/OkkamaBible/chapters/en/10-failure.md:512 — ## 10.9 confirm: the contract inside the code | ok |
| d-glossary intro | en:85: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/en/19-modules.md:441 — ## 19.6 Module constants | ok |
| d-glossary intro | en:89: explicit section cross-reference 12.3 | docs/OkkamaBible/chapters/en/12-objects.md:114 — ## 12.3 Constructors are explicit | ok |
| d-glossary intro | en:89: explicit section cross-reference 12.4 | docs/OkkamaBible/chapters/en/12-objects.md:156 — ## 12.4 Shorthand constructors | ok |
| d-glossary intro | en:92: explicit section cross-reference 11.3 | docs/OkkamaBible/chapters/en/11-resources.md:67 — ## 11.3 defer | ok |
| d-glossary intro | en:95: explicit section cross-reference 11.4 | docs/OkkamaBible/chapters/en/11-resources.md:115 — ## 11.4 destroy | ok |
| d-glossary intro | en:98: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/en/15-testing.md:334 — ## 15.9 The rest of the toolbox | ok |
| d-glossary intro | en:101: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/en/14-roles.md:21 — ## 14.1 Declaring a role | ok |
| d-glossary intro | en:104: explicit section cross-reference 7.5 | docs/OkkamaBible/chapters/en/07-absence.md:139 — ## 7.5 `else` in detail | ok |
| d-glossary intro | en:107: explicit section cross-reference 16.1 | docs/OkkamaBible/chapters/en/16-enums.md:24 — ## 16.1 A closed set of names | ok |
| d-glossary intro | en:107: explicit section cross-reference 16.2 | docs/OkkamaBible/chapters/en/16-enums.md:92 — ## 16.2 Cases that carry data | ok |
| d-glossary intro | en:110: explicit section cross-reference 10.5 | docs/OkkamaBible/chapters/en/10-failure.md:293 — ## 10.5 Error enums | ok |
| d-glossary intro | en:113: explicit section cross-reference 15.3 | docs/OkkamaBible/chapters/en/15-testing.md:114 — ## 15.3 Why a fake and not a mock | ok |
| d-glossary intro | en:116: explicit section cross-reference 12.2 | docs/OkkamaBible/chapters/en/12-objects.md:60 — ## 12.2 Fields are private and permanent | ok |
| d-glossary intro | en:119: explicit section cross-reference 20.10 | docs/OkkamaBible/chapters/en/20-async.md:787 — ## 20.10 Streams: `for await` | ok |
| d-glossary intro | en:122: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/en/08-collections.md:77 — ## 8.2 Functional operations | ok |
| d-glossary intro | en:126: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/en/20-async.md:26 — ## 20.1 A future is a value that is not computed yet | ok |
| d-glossary intro | en:129: explicit section cross-reference 17.1 | docs/OkkamaBible/chapters/en/17-generics.md:25 — ## 17.1 Parameters on objects, roles and enums | ok |
| d-glossary intro | en:133: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/en/16-enums.md:152 — ## 16.3 `match` | ok |
| d-glossary intro | en:136: explicit section cross-reference 12.2 | docs/OkkamaBible/chapters/en/12-objects.md:60 — ## 12.2 Fields are private and permanent | ok |
| d-glossary intro | en:139: explicit section cross-reference 19.5 | docs/OkkamaBible/chapters/en/19-modules.md:365 — ## 19.5 Hidden declarations | ok |
| d-glossary intro | en:140: explicit section cross-reference 12.7 | docs/OkkamaBible/chapters/en/12-objects.md:242 — ## 12.7 Actions and hidden actions | ok |
| d-glossary intro | en:143: explicit section cross-reference 17.5 | docs/OkkamaBible/chapters/en/17-generics.md:337 — ## 17.5 Parameters used as map keys | ok |
| d-glossary intro | en:146: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/en/16-enums.md:152 — ## 16.3 `match` | ok |
| d-glossary intro | en:149: explicit section cross-reference 7.3 | docs/OkkamaBible/chapters/en/07-absence.md:57 — ## 7.3 `Maybe<T>` | ok |
| d-glossary intro | en:152: explicit section cross-reference 19.1 | docs/OkkamaBible/chapters/en/19-modules.md:50 — ## 19.1 A module is a file | ok |
| d-glossary intro | en:155: explicit section cross-reference 19.1 | docs/OkkamaBible/chapters/en/19-modules.md:50 — ## 19.1 A module is a file | ok |
| d-glossary intro | en:155: explicit section cross-reference 19.3 | docs/OkkamaBible/chapters/en/19-modules.md:216 — ## 19.3 Where an import is found | ok |
| d-glossary intro | en:158: explicit section cross-reference 13.6 | docs/OkkamaBible/chapters/en/13-actions.md:246 — ## 13.6 The result must be used | ok |
| d-glossary intro | en:162: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/en/21-processes.md:13 — ## 21.1 One door to the host | ok |
| d-glossary intro | en:166: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/en/21-processes.md:645 — ## 21.6 What an embedder can deny | ok |
| d-glossary intro | en:170: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/en/21-processes.md:72 — ## 21.3 Native objects: handles | ok |
| d-glossary intro | en:173: explicit section cross-reference 4.4 | docs/OkkamaBible/chapters/en/04-types.md:84 — ## 4.4 Nominal, not structural | ok |
| d-glossary intro | en:174: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/en/14-roles.md:65 — ## 14.2 Nominal, not structural | ok |
| d-glossary intro | en:177: explicit section cross-reference 12.1 | docs/OkkamaBible/chapters/en/12-objects.md:22 — ## 12.1 Declaring an object | ok |
| d-glossary intro | en:180: explicit section cross-reference 13.13 | docs/OkkamaBible/chapters/en/13-actions.md:444 — ## 13.13 A value computed once: `once let` | ok |
| d-glossary intro | en:183: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/en/14-roles.md:281 — ## 14.7 Operators are roles | ok |
| d-glossary intro | en:187: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| d-glossary intro | en:190: explicit section cross-reference 19.7 | docs/OkkamaBible/chapters/en/19-modules.md:468 — ## 19.7 Packages and blade | ok |
| d-glossary intro | en:193: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/en/10-failure.md:178 — ## 10.4 Bugs are not values: panic and runtime errors | ok |
| d-glossary intro | en:196: explicit section cross-reference 7.7 | docs/OkkamaBible/chapters/en/07-absence.md:186 — ## 7.7 `Presence<T>`: three states for updates | ok |
| d-glossary intro | en:200: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/en/20-async.md:183 — ## 20.4 `spawn`: work that runs beside its starter | ok |
| d-glossary intro | en:203: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/en/13-actions.md:279 — ## 13.7 Rebinding a name | ok |
| d-glossary intro | en:206: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/en/14-roles.md:21 — ## 14.1 Declaring a role | ok |
| d-glossary intro | en:210: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/en/14-roles.md:96 — ## 14.3 A role reference limits what its holder can do | ok |
| d-glossary intro | en:210: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/en/04-types.md:159 — ## 4.7 Equality and order | ok |
| d-glossary intro | en:214: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/en/10-failure.md:178 — ## 10.4 Bugs are not values: panic and runtime errors | ok |
| d-glossary intro | en:217: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/en/11-resources.md:153 — ## 11.5 Who owns what | ok |
| d-glossary intro | en:220: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/en/20-async.md:183 — ## 20.4 `spawn`: work that runs beside its starter | ok |
| d-glossary intro | en:223: explicit section cross-reference 17.6 | docs/OkkamaBible/chapters/en/17-generics.md:349 — ## 17.6 A specialization is a type | ok |
| d-glossary intro | en:226: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/en/20-async.md:343 — ## 20.6 Channels and the state owner | ok |
| d-glossary intro | en:229: explicit section cross-reference 19.2 | docs/OkkamaBible/chapters/en/19-modules.md:114 — ## 19.2 Three forms of import | ok |
| d-glossary intro | en:232: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/en/20-async.md:239 — ## 20.5 Structured await and cancellation | ok |
| d-glossary intro | en:236: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/en/10-failure.md:178 — ## 10.4 Bugs are not values: panic and runtime errors | ok |
| d-glossary intro | en:240: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/en/13-actions.md:199 — ## 13.5 Successors | ok |
| d-glossary intro | en:243: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/en/20-async.md:116 — ## 20.3 One scheduler, one task at a time | ok |
| d-glossary intro | en:246: explicit section cross-reference 15.1 | docs/OkkamaBible/chapters/en/15-testing.md:17 — ## 15.1 Tests live next to the code | ok |
| d-glossary intro | en:247: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/en/15-testing.md:58 — ## 15.2 The `test` binding | ok |
| d-glossary intro | en:250: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/en/15-testing.md:334 — ## 15.9 The rest of the toolbox | ok |
| d-glossary intro | en:253: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/en/15-testing.md:58 — ## 15.2 The `test` binding | ok |
| d-glossary intro | en:256: explicit section cross-reference 10.6 | docs/OkkamaBible/chapters/en/10-failure.md:354 — ## 10.6 throw | ok |
| d-glossary intro | en:259: explicit section cross-reference 10.10 | docs/OkkamaBible/chapters/en/10-failure.md:546 — ## 10.10 try? and try! | ok |
| d-glossary intro | en:262: explicit section cross-reference 14.5 | docs/OkkamaBible/chapters/en/14-roles.md:202 — ## 14.5 Successors through a role | ok |
| d-glossary intro | en:266: explicit section cross-reference 12.9 | docs/OkkamaBible/chapters/en/12-objects.md:415 — ## 12.9 Objects are values | ok |
| d-glossary intro | en:269: explicit section cross-reference 13.4 | docs/OkkamaBible/chapters/en/13-actions.md:168 — ## 13.4 Variadic actions | ok |
| d-glossary intro | en:272: explicit section cross-reference 13.1 | docs/OkkamaBible/chapters/en/13-actions.md:20 — ## 13.1 An action is a typed request | ok |
| 01-razor 1.9 | ru:313: explicit section cross-reference 2.12 | docs/OkkamaBible/chapters/ru/02-objects-history.md:335 — ## 2.12 Что потеряно | ok |
| 01-razor 1.9 | ru:323: explicit section cross-reference 13.13 | docs/OkkamaBible/chapters/ru/13-actions.md:449 — ## 13.13 Значение, вычисленное один раз: `once let` | ok |
| 01-razor 1.9 | ru:331: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/ru/19-modules.md:441 — ## 19.6 Константы модуля | ok |
| 02-objects-history 2.9 | ru:226: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/ru/13-actions.md:202 — ## 13.5 Преемники | ok |
| 02-objects-history 2.9 | ru:244: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 02-objects-history 2.9 | ru:262: explicit section cross-reference 16.5 | docs/OkkamaBible/chapters/ru/16-enums.md:352 — ## 16.5 Закрытое или открытое: перечисления и роли | ok |
| 02-objects-history 2.9 | ru:264: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 02-objects-history 2.9 | ru:266: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/ru/01-razor.md:297 — ## 1.9 Бритва в работе: три решения | ok |
| 02-objects-history 2.11 | ru:304: explicit section cross-reference 2.7 | docs/OkkamaBible/chapters/ru/02-objects-history.md:151 — ## 2.7 Elegant Objects: дисциплина | ok |
| 02-objects-history 2.11 | ru:324: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/ru/13-actions.md:202 — ## 13.5 Преемники | ok |
| 02-objects-history 2.11 | ru:325: explicit section cross-reference 12.9 | docs/OkkamaBible/chapters/ru/12-objects.md:414 — ## 12.9 Объекты — значения | ok |
| 02-objects-history 2.11 | ru:328: explicit section cross-reference 3.1 | docs/OkkamaBible/chapters/ru/03-manifesto.md:15 — ## 3.1 Правило первое: объекты дают поведение, а не состояние | ok |
| 02-objects-history 2.11 | ru:329: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:120 — ## 27.4 Открытые вопросы | ok |
| 02-objects-history 2.11 | ru:333: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 03-manifesto 3.12 | ru:331: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 03-manifesto 3.13 | ru:344: explicit section cross-reference 12.10 | docs/OkkamaBible/chapters/ru/12-objects.md:442 — ## 12.10 Отдать `self` из конструктора | ok |
| 03-manifesto 3.13 | ru:345: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/ru/13-actions.md:398 — ## 13.11 Когда значение должно меняться: `Cell` | ok |
| 03-manifesto 3.13 | ru:346: explicit section cross-reference 13.6 | docs/OkkamaBible/chapters/ru/13-actions.md:249 — ## 13.6 Результат нужно использовать | ok |
| 03-manifesto 3.13 | ru:348: explicit section cross-reference 5.2 | docs/OkkamaBible/chapters/ru/05-numbers.md:44 — ## 5.2 Точные целые | ok |
| 03-manifesto 3.13 | ru:350: explicit section cross-reference 5.12 | docs/OkkamaBible/chapters/ru/05-numbers.md:341 — ## 5.12 Плавающая точка на практике: потеря цифр и компенсированные суммы | ok |
| 03-manifesto 3.13 | ru:354: explicit section cross-reference 11.10 | docs/OkkamaBible/chapters/ru/11-resources.md:388 — ## 11.10 Закройте раньше, destroy подстрахует | ok |
| 03-manifesto 3.13 | ru:355: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/ru/21-processes.md:657 — ## 21.6 Что может запретить встраивающее приложение | ok |
| 03-manifesto 3.13 | ru:355: explicit section cross-reference 21.7 | docs/OkkamaBible/chapters/ru/21-processes.md:685 — ## 21.7 Командная строка сохраняет полномочия пользователя | ok |
| 04-types 4.5 | ru:135: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/ru/08-collections.md:9 — ## 8.1 Массивы | ok |
| 04-types 4.7 | ru:181: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 04-types 4.7 | ru:215: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/ru/08-collections.md:9 — ## 8.1 Массивы | ok |
| 04-types 4.8 | ru:230: explicit section cross-reference 5.7 | docs/OkkamaBible/chapters/ru/05-numbers.md:200 — ## 5.7 Преобразования | ok |
| 04-types 4.9 | ru:277: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/ru/14-roles.md:96 — ## 14.3 Ссылка через роль ограничивает держателя | ok |
| 04-types 4.10 | ru:310: explicit section cross-reference 4.4 | docs/OkkamaBible/chapters/ru/04-types.md:85 — ## 4.4 Номинальная, а не структурная | ok |
| 04-types 4.11 | ru:363: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/ru/04-types.md:141 — ## 4.6 Верхний тип `any` | ok |
| 04-types 4.12 | ru:380: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:120 — ## 27.4 Открытые вопросы | ok |
| 05-numbers 5.3 | ru:75: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/ru/10-failure.md:185 — ## 10.4 Ошибки программы — не значения: panic и ошибки исполнения | ok |
| 05-numbers 5.3 | ru:80: explicit section cross-reference 5.4 | docs/OkkamaBible/chapters/ru/05-numbers.md:115 — ## 5.4 Точные рациональные | ok |
| 05-numbers 5.3 | ru:113: explicit section cross-reference 5.7 | docs/OkkamaBible/chapters/ru/05-numbers.md:200 — ## 5.7 Преобразования | ok |
| 05-numbers 5.9 | ru:271: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/ru/05-numbers.md:147 — ## 5.5 Плавающая точка, всегда конечная | ok |
| 05-numbers 5.10 | ru:296: explicit section cross-reference 5.2 | docs/OkkamaBible/chapters/ru/05-numbers.md:44 — ## 5.2 Точные целые | ok |
| 05-numbers 5.11 | ru:306: explicit section cross-reference 5.4 | docs/OkkamaBible/chapters/ru/05-numbers.md:115 — ## 5.4 Точные рациональные | ok |
| 05-numbers 5.11 | ru:333: explicit section cross-reference 5.4 | docs/OkkamaBible/chapters/ru/05-numbers.md:115 — ## 5.4 Точные рациональные | ok |
| 05-numbers 5.12 | ru:343: explicit section cross-reference 5.10 | docs/OkkamaBible/chapters/ru/05-numbers.md:275 — ## 5.10 Разобранный пример: дрейф и точные деньги | ok |
| 05-numbers 5.12 | ru:369: explicit section cross-reference 5.11 | docs/OkkamaBible/chapters/ru/05-numbers.md:304 — ## 5.11 Чего стоит точность, в цифрах | ok |
| 05-numbers 5.13 | ru:419: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/ru/19-modules.md:441 — ## 19.6 Константы модуля | ok |
| 05-numbers 5.14 | ru:430: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/ru/05-numbers.md:147 — ## 5.5 Плавающая точка, всегда конечная | ok |
| 05-numbers 5.14 | ru:443: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/ru/05-numbers.md:147 — ## 5.5 Плавающая точка, всегда конечная | ok |
| 06-text 6.2 | ru:67: explicit section cross-reference 6.8 | docs/OkkamaBible/chapters/ru/06-text.md:229 — ## 6.8 Чего стоит текст | ok |
| 06-text 6.10 | ru:289: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/ru/06-text.md:112 — ## 6.4 Что умеет строка | ok |
| 06-text 6.10 | ru:296: explicit section cross-reference 6.5 | docs/OkkamaBible/chapters/ru/06-text.md:159 — ## 6.5 Равенство и нормализация | ok |
| 06-text 6.10 | ru:302: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/ru/06-text.md:112 — ## 6.4 Что умеет строка | ok |
| 06-text 6.11 | ru:316: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/ru/06-text.md:112 — ## 6.4 Что умеет строка | ok |
| 07-absence 7.4 | ru:119: explicit section cross-reference 7.5 | docs/OkkamaBible/chapters/ru/07-absence.md:141 — ## 7.5 `else` подробно | ok |
| 07-absence 7.4 | ru:130: explicit section cross-reference 7.3 | docs/OkkamaBible/chapters/ru/07-absence.md:58 — ## 7.3 `Maybe<T>` | ok |
| 07-absence 7.6 | ru:175: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 07-absence 7.6 | ru:182: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/ru/08-collections.md:107 — ## 8.3 Словари | ok |
| 07-absence 7.10 | ru:286: explicit section cross-reference 7.3 | docs/OkkamaBible/chapters/ru/07-absence.md:58 — ## 7.3 `Maybe<T>` | ok |
| 07-absence 7.10 | ru:293: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/ru/08-collections.md:107 — ## 8.3 Словари | ok |
| 07-absence 7.14 | ru:376: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:120 — ## 27.4 Открытые вопросы | ok |
| 07-absence 7.14 | ru:381: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:92 — ## 27.3 Библиотека и инструменты | ok |
| 08-collections 8.1 | ru:76: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 08-collections 8.3 | ru:150: explicit section cross-reference 10.6 | docs/OkkamaBible/chapters/ru/10-failure.md:366 — ## 10.6 throw | ok |
| 08-collections 8.10 | ru:360: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/ru/08-collections.md:107 — ## 8.3 Словари | ok |
| 08-collections 8.10 | ru:363: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 08-collections 8.11 | ru:386: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/ru/13-actions.md:202 — ## 13.5 Преемники | ok |
| 08-collections 8.11 | ru:398: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/ru/08-collections.md:173 — ## 8.5 Построение и изменение коллекций | ok |
| 08-collections 8.11 | ru:406: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/ru/08-collections.md:78 — ## 8.2 Функциональные операции | ok |
| 08-collections 8.11 | ru:411: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:92 — ## 27.3 Библиотека и инструменты | ok |
| 08-collections 8.12 | ru:432: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/ru/08-collections.md:107 — ## 8.3 Словари | ok |
| 08-collections 8.12 | ru:438: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/ru/08-collections.md:78 — ## 8.2 Функциональные операции | ok |
| 08-collections 8.12 | ru:442: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/ru/08-collections.md:173 — ## 8.5 Построение и изменение коллекций | ok |
| 08-collections 8.13 | ru:447: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/ru/08-collections.md:173 — ## 8.5 Построение и изменение коллекций | ok |
| 09-expressions 9.2 | ru:73: explicit section cross-reference 9.5 | docs/OkkamaBible/chapters/ru/09-expressions.md:221 — ## 9.5 Циклы | ok |
| 09-expressions 9.3 | ru:125: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/ru/14-roles.md:282 — ## 14.7 Операторы — это роли | ok |
| 09-expressions 9.8 | ru:333: explicit section cross-reference 9.2 | docs/OkkamaBible/chapters/ru/09-expressions.md:49 — ## 9.2 Имя связывается один раз | ok |
| 09-expressions 9.9 | ru:370: explicit section cross-reference 9.5 | docs/OkkamaBible/chapters/ru/09-expressions.md:221 — ## 9.5 Циклы | ok |
| 09-expressions 9.9 | ru:375: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/ru/13-actions.md:283 — ## 13.7 Перепривязка имени | ok |
| 09-expressions 9.10 | ru:409: explicit section cross-reference 9.1 | docs/OkkamaBible/chapters/ru/09-expressions.md:22 — ## 9.1 У блоков есть значения | ok |
| 09-expressions 9.10 | ru:410: explicit section cross-reference 9.5 | docs/OkkamaBible/chapters/ru/09-expressions.md:221 — ## 9.5 Циклы | ok |
| 09-expressions 9.10 | ru:411: explicit section cross-reference 9.2 | docs/OkkamaBible/chapters/ru/09-expressions.md:49 — ## 9.2 Имя связывается один раз | ok |
| 10-failure intro | ru:40: explicit section cross-reference 10.13 | docs/OkkamaBible/chapters/ru/10-failure.md:654 — ## 10.13 Бюджеты — не отказы | ok |
| 10-failure 10.4 | ru:192: explicit section cross-reference 10.9 | docs/OkkamaBible/chapters/ru/10-failure.md:524 — ## 10.9 confirm: контракт внутри кода | ok |
| 10-failure 10.4 | ru:195: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/ru/04-types.md:141 — ## 4.6 Верхний тип `any` | ok |
| 10-failure 10.5 | ru:345: explicit section cross-reference 10.11 | docs/OkkamaBible/chapters/ru/10-failure.md:589 — ## 10.11 Отказы хоста | ok |
| 10-failure 10.6 | ru:397: explicit section cross-reference 10.9 | docs/OkkamaBible/chapters/ru/10-failure.md:524 — ## 10.9 confirm: контракт внутри кода | ok |
| 10-failure 10.6 | ru:411: explicit section cross-reference 9.7 | docs/OkkamaBible/chapters/ru/09-expressions.md:302 — ## 9.7 Порядок вычисления | ok |
| 10-failure 10.7 | ru:462: explicit section cross-reference 10.8 | docs/OkkamaBible/chapters/ru/10-failure.md:484 — ## 10.8 Причины | ok |
| 10-failure 10.7 | ru:481: explicit section cross-reference 9.4 | docs/OkkamaBible/chapters/ru/09-expressions.md:128 — ## 9.4 Выбор | ok |
| 10-failure 10.8 | ru:506: explicit section cross-reference 10.15 | docs/OkkamaBible/chapters/ru/10-failure.md:700 — ## 10.15 Что доходит до верха | ok |
| 11-resources 11.2 | ru:69: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| 11-resources 11.3 | ru:111: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/ru/20-async.md:671 — ## 20.9 Ресурсы через приостановку | ok |
| 11-resources 11.4 | ru:143: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/ru/11-resources.md:307 — ## 11.7 Уборка на пути отказа | ok |
| 11-resources 11.5 | ru:176: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/ru/20-async.md:671 — ## 20.9 Ресурсы через приостановку | ok |
| 11-resources 11.5 | ru:194: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 11-resources 11.5 | ru:258: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/ru/13-actions.md:398 — ## 13.11 Когда значение должно меняться: `Cell` | ok |
| 11-resources 11.5 | ru:270: explicit section cross-reference 11.10 | docs/OkkamaBible/chapters/ru/11-resources.md:388 — ## 11.10 Закройте раньше, destroy подстрахует | ok |
| 11-resources 11.5 | ru:276: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 11-resources 11.8 | ru:344: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/ru/20-async.md:671 — ## 20.9 Ресурсы через приостановку | ok |
| 11-resources 11.11 | ru:427: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/ru/13-actions.md:283 — ## 13.7 Перепривязка имени | ok |
| 11-resources 11.11 | ru:444: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 11-resources 11.12 | ru:458: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| 11-resources 11.13 | ru:488: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/ru/11-resources.md:307 — ## 11.7 Уборка на пути отказа | ok |
| 11-resources 11.13 | ru:498: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| 11-resources 11.14 | ru:513: explicit section cross-reference 11.4 | docs/OkkamaBible/chapters/ru/11-resources.md:120 — ## 11.4 destroy | ok |
| 12-objects 12.1 | ru:44: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 12-objects 12.3 | ru:146: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/ru/13-actions.md:283 — ## 13.7 Перепривязка имени | ok |
| 12-objects 12.5 | ru:187: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/ru/13-actions.md:126 — ## 13.3 Перегрузки | ok |
| 12-objects 12.6 | ru:230: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/ru/11-resources.md:307 — ## 11.7 Уборка на пути отказа | ok |
| 12-objects 12.8 | ru:325: explicit section cross-reference 13.13 | docs/OkkamaBible/chapters/ru/13-actions.md:449 — ## 13.13 Значение, вычисленное один раз: `once let` | ok |
| 12-objects 12.8 | ru:330: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| 12-objects 12.9 | ru:423: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 12-objects 12.9 | ru:427: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 12-objects 12.11 | ru:487: explicit section cross-reference 12.6 | docs/OkkamaBible/chapters/ru/12-objects.md:210 — ## 12.6 Проверке место в конструкторе | ok |
| 12-objects 12.11 | ru:523: explicit section cross-reference 11.7 | docs/OkkamaBible/chapters/ru/11-resources.md:307 — ## 11.7 Уборка на пути отказа | ok |
| 12-objects 12.11 | ru:536: explicit section cross-reference 11.4 | docs/OkkamaBible/chapters/ru/11-resources.md:120 — ## 11.4 destroy | ok |
| 12-objects 12.11 | ru:543: explicit section cross-reference 12.10 | docs/OkkamaBible/chapters/ru/12-objects.md:442 — ## 12.10 Отдать `self` из конструктора | ok |
| 12-objects 12.11 | ru:549: explicit section cross-reference 12.10 | docs/OkkamaBible/chapters/ru/12-objects.md:442 — ## 12.10 Отдать `self` из конструктора | ok |
| 12-objects 12.12 | ru:600: explicit section cross-reference 12.6 | docs/OkkamaBible/chapters/ru/12-objects.md:210 — ## 12.6 Проверке место в конструкторе | ok |
| 13-actions 13.1 | ru:66: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/ru/17-generics.md:142 — ## 17.3 Вывод при конструировании | ok |
| 13-actions 13.1 | ru:67: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/ru/20-async.md:443 — ## 20.7 Fan-out, гонки и дедлайны | ok |
| 13-actions 13.1 | ru:77: explicit section cross-reference 10.13 | docs/OkkamaBible/chapters/ru/10-failure.md:654 — ## 10.13 Бюджеты — не отказы | ok |
| 13-actions 13.1 | ru:94: explicit section cross-reference 18.11 | docs/OkkamaBible/chapters/ru/18-closures.md:518 — ## 18.11 Ограничения | ok |
| 13-actions 13.3 | ru:135: explicit section cross-reference 12.5 | docs/OkkamaBible/chapters/ru/12-objects.md:184 — ## 12.5 Несколько конструкторов | ok |
| 13-actions 13.3 | ru:136: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/ru/14-roles.md:20 — ## 14.1 Объявление роли | ok |
| 13-actions 13.3 | ru:155: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/ru/14-roles.md:282 — ## 14.7 Операторы — это роли | ok |
| 13-actions 13.6 | ru:265: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/ru/13-actions.md:283 — ## 13.7 Перепривязка имени | ok |
| 13-actions 13.6 | ru:272: explicit section cross-reference 13.14 | docs/OkkamaBible/chapters/ru/13-actions.md:476 — ## 13.14 Асинхронные преемники | ok |
| 13-actions 13.14 | ru:488: explicit section cross-reference 13.8 | docs/OkkamaBible/chapters/ru/13-actions.md:320 — ## 13.8 Преемники и провал | ok |
| 13-actions 13.14 | ru:496: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/ru/20-async.md:26 — ## 20.1 Future — значение, которое ещё не вычислено | ok |
| 13-actions 13.15 | ru:523: explicit section cross-reference 13.6 | docs/OkkamaBible/chapters/ru/13-actions.md:249 — ## 13.6 Результат нужно использовать | ok |
| 13-actions 13.17 | ru:554: explicit section cross-reference 13.12 | docs/OkkamaBible/chapters/ru/13-actions.md:433 — ## 13.12 Чего стоит преемник | ok |
| 14-roles 14.2 | ru:94: explicit section cross-reference 14.6 | docs/OkkamaBible/chapters/ru/14-roles.md:250 — ## 14.6 Композиция вместо наследования | ok |
| 14-roles 14.3 | ru:113: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 14-roles 14.3 | ru:124: explicit section cross-reference 16.5 | docs/OkkamaBible/chapters/ru/16-enums.md:352 — ## 16.5 Закрытое или открытое: перечисления и роли | ok |
| 14-roles 14.3 | ru:154: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 14-roles 14.4 | ru:196: explicit section cross-reference 17.4 | docs/OkkamaBible/chapters/ru/17-generics.md:282 — ## 17.4 Ограничения | ok |
| 14-roles 14.7 | ru:301: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 14-roles 14.7 | ru:309: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/ru/13-actions.md:126 — ## 13.3 Перегрузки | ok |
| 14-roles 14.8 | ru:351: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 14-roles 14.9 | ru:381: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/ru/14-roles.md:20 — ## 14.1 Объявление роли | ok |
| 14-roles 14.9 | ru:407: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/ru/20-async.md:852 — ## 20.11 Async в ролях, обобщениях и тестах | ok |
| 14-roles 14.10 | ru:423: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 14-roles 14.10 | ru:442: explicit section cross-reference 14.6 | docs/OkkamaBible/chapters/ru/14-roles.md:250 — ## 14.6 Композиция вместо наследования | ok |
| 14-roles 14.12 | ru:467: explicit section cross-reference 14.6 | docs/OkkamaBible/chapters/ru/14-roles.md:250 — ## 14.6 Композиция вместо наследования | ok |
| 15-testing 15.1 | ru:59: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/ru/15-testing.md:346 — ## 15.9 Остальной инструментарий | ok |
| 15-testing 15.2 | ru:70: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 15-testing 15.2 | ru:116: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/ru/15-testing.md:346 — ## 15.9 Остальной инструментарий | ok |
| 15-testing 15.4 | ru:170: explicit section cross-reference 15.5 | docs/OkkamaBible/chapters/ru/15-testing.md:191 — ## 15.5 Состояние в фейке | ok |
| 15-testing 15.5 | ru:230: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/ru/25-patterns.md:122 — ## 25.3 Изменение как значение: цепочки successor | ok |
| 15-testing 15.8 | ru:307: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/ru/20-async.md:852 — ## 20.11 Async в ролях, обобщениях и тестах | ok |
| 15-testing 15.8 | ru:328: explicit section cross-reference 15.7 | docs/OkkamaBible/chapters/ru/15-testing.md:274 — ## 15.7 Разобранный набор: сервис с часами и хранилищем | ok |
| 15-testing 15.9 | ru:407: explicit section cross-reference 22.12 | docs/OkkamaBible/chapters/ru/22-stdlib.md:391 — ## 22.12 `okkama man`: справочник живёт в исходнике | ok |
| 15-testing 15.10 | ru:441: explicit section cross-reference 15.1 | docs/OkkamaBible/chapters/ru/15-testing.md:19 — ## 15.1 Тесты живут рядом с кодом | ok |
| 16-enums 16.6 | ru:420: explicit section cross-reference 16.5 | docs/OkkamaBible/chapters/ru/16-enums.md:352 — ## 16.5 Закрытое или открытое: перечисления и роли | ok |
| 16-enums 16.7 | ru:444: explicit section cross-reference 16.1 | docs/OkkamaBible/chapters/ru/16-enums.md:27 — ## 16.1 Закрытый набор имён | ok |
| 17-generics 17.3 | ru:199: explicit section cross-reference 17.9 | docs/OkkamaBible/chapters/ru/17-generics.md:499 — ## 17.9 Обобщённые типы в стандартной библиотеке | ok |
| 17-generics 17.3 | ru:233: explicit section cross-reference 13.1 | docs/OkkamaBible/chapters/ru/13-actions.md:20 — ## 13.1 Действие — типизированный запрос | ok |
| 17-generics 17.3 | ru:256: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/ru/20-async.md:443 — ## 20.7 Fan-out, гонки и дедлайны | ok |
| 17-generics 17.3 | ru:273: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/ru/20-async.md:443 — ## 20.7 Fan-out, гонки и дедлайны | ok |
| 17-generics 17.4 | ru:335: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/ru/14-roles.md:282 — ## 14.7 Операторы — это роли | ok |
| 17-generics 17.6 | ru:378: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 17-generics 17.6 | ru:394: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| 17-generics 17.11 | ru:548: explicit section cross-reference 17.1 | docs/OkkamaBible/chapters/ru/17-generics.md:26 — ## 17.1 Параметры у объектов, ролей и перечислений | ok |
| 17-generics 17.11 | ru:558: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/ru/17-generics.md:142 — ## 17.3 Вывод при конструировании | ok |
| 18-closures 18.3 | ru:186: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/ru/17-generics.md:142 — ## 17.3 Вывод при конструировании | ok |
| 18-closures 18.5 | ru:275: explicit section cross-reference 18.3 | docs/OkkamaBible/chapters/ru/18-closures.md:172 — ## 18.3 Типы точны | ok |
| 18-closures 18.5 | ru:278: explicit section cross-reference 18.2 | docs/OkkamaBible/chapters/ru/18-closures.md:70 — ## 18.2 Что помнит замыкание | ok |
| 18-closures 18.5 | ru:279: explicit section cross-reference 18.2 | docs/OkkamaBible/chapters/ru/18-closures.md:70 — ## 18.2 Что помнит замыкание | ok |
| 18-closures 18.5 | ru:282: explicit section cross-reference 18.3 | docs/OkkamaBible/chapters/ru/18-closures.md:172 — ## 18.3 Типы точны | ok |
| 18-closures 18.5 | ru:284: explicit section cross-reference 20.11 | docs/OkkamaBible/chapters/ru/20-async.md:852 — ## 20.11 Async в ролях, обобщениях и тестах | ok |
| 18-closures 18.6 | ru:316: explicit section cross-reference 18.2 | docs/OkkamaBible/chapters/ru/18-closures.md:70 — ## 18.2 Что помнит замыкание | ok |
| 18-closures 18.6 | ru:322: explicit section cross-reference 18.5 | docs/OkkamaBible/chapters/ru/18-closures.md:257 — ## 18.5 Связанные действия: действие объекта как значение | ok |
| 18-closures 18.6 | ru:356: explicit section cross-reference 18.7 | docs/OkkamaBible/chapters/ru/18-closures.md:358 — ## 18.7 Замыкания или объекты | ok |
| 18-closures 18.9 | ru:495: explicit section cross-reference 18.1 | docs/OkkamaBible/chapters/ru/18-closures.md:24 — ## 18.1 Как пишется анонимное действие | ok |
| 18-closures 18.11 | ru:536: explicit section cross-reference 18.5 | docs/OkkamaBible/chapters/ru/18-closures.md:257 — ## 18.5 Связанные действия: действие объекта как значение | ok |
| 19-modules 19.5 | ru:430: explicit section cross-reference 12.7 | docs/OkkamaBible/chapters/ru/12-objects.md:242 — ## 12.7 Действия и скрытые действия | ok |
| 19-modules 19.7 | ru:516: explicit section cross-reference 19.3 | docs/OkkamaBible/chapters/ru/19-modules.md:215 — ## 19.3 Где ищется импорт | ok |
| 19-modules 19.7 | ru:640: explicit section cross-reference 19.4 | docs/OkkamaBible/chapters/ru/19-modules.md:308 — ## 19.4 Что пересекает границу | ok |
| 19-modules 19.7 | ru:763: explicit section cross-reference 27.3 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:92 — ## 27.3 Библиотека и инструменты | ok |
| 20-async 20.1 | ru:40: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| 20-async 20.1 | ru:76: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/ru/20-async.md:186 — ## 20.4 `spawn`: работа рядом с тем, кто её начал | ok |
| 20-async 20.2 | ru:115: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/ru/20-async.md:118 — ## 20.3 Один планировщик, одна задача за раз | ok |
| 20-async 20.3 | ru:169: explicit section cross-reference 20.15 | docs/OkkamaBible/chapters/ru/20-async.md:1068 — ## 20.15 Ограничения | ok |
| 20-async 20.4 | ru:243: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/ru/20-async.md:985 — ## 20.13 Отказы между задачами | ok |
| 20-async 20.5 | ru:294: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/ru/20-async.md:443 — ## 20.7 Fan-out, гонки и дедлайны | ok |
| 20-async 20.5 | ru:347: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/ru/20-async.md:443 — ## 20.7 Fan-out, гонки и дедлайны | ok |
| 20-async 20.6 | ru:352: explicit section cross-reference 20.8 | docs/OkkamaBible/chapters/ru/20-async.md:593 — ## 20.8 Ожидание друг друга: события, блокировки, семафоры, барьеры | ok |
| 20-async 20.6 | ru:401: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/ru/20-async.md:671 — ## 20.9 Ресурсы через приостановку | ok |
| 20-async 20.6 | ru:437: explicit section cross-reference 20.7 | docs/OkkamaBible/chapters/ru/20-async.md:443 — ## 20.7 Fan-out, гонки и дедлайны | ok |
| 20-async 20.7 | ru:462: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| 20-async 20.7 | ru:479: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| 20-async 20.7 | ru:487: explicit section cross-reference 17.3 | docs/OkkamaBible/chapters/ru/17-generics.md:142 — ## 17.3 Вывод при конструировании | ok |
| 20-async 20.7 | ru:514: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/ru/20-async.md:985 — ## 20.13 Отказы между задачами | ok |
| 20-async 20.7 | ru:521: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 20-async 20.7 | ru:526: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 20-async 20.7 | ru:584: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| 20-async 20.8 | ru:612: explicit section cross-reference 18.6 | docs/OkkamaBible/chapters/ru/18-closures.md:303 — ## 18.6 Замыкания в стандартной библиотеке | ok |
| 20-async 20.8 | ru:615: explicit section cross-reference 17.6 | docs/OkkamaBible/chapters/ru/17-generics.md:353 — ## 17.6 Специализация — это тип | ok |
| 20-async 20.8 | ru:668: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 20-async 20.9 | ru:695: explicit section cross-reference 11.3 | docs/OkkamaBible/chapters/ru/11-resources.md:71 — ## 11.3 defer | ok |
| 20-async 20.9 | ru:739: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/ru/20-async.md:985 — ## 20.13 Отказы между задачами | ok |
| 20-async 20.9 | ru:744: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/ru/20-async.md:985 — ## 20.13 Отказы между задачами | ok |
| 20-async 20.9 | ru:774: explicit section cross-reference 20.13 | docs/OkkamaBible/chapters/ru/20-async.md:985 — ## 20.13 Отказы между задачами | ok |
| 20-async 20.11 | ru:878: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/ru/20-async.md:186 — ## 20.4 `spawn`: работа рядом с тем, кто её начал | ok |
| 20-async 20.12 | ru:938: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/ru/20-async.md:118 — ## 20.3 Один планировщик, одна задача за раз | ok |
| 20-async 20.12 | ru:979: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/ru/20-async.md:118 — ## 20.3 Один планировщик, одна задача за раз | ok |
| 20-async 20.13 | ru:1004: explicit section cross-reference 11.14 | docs/OkkamaBible/chapters/ru/11-resources.md:509 — ## 11.14 Когда отказывает сама очистка | ok |
| 20-async 20.13 | ru:1025: explicit section cross-reference 20.9 | docs/OkkamaBible/chapters/ru/20-async.md:671 — ## 20.9 Ресурсы через приостановку | ok |
| 20-async 20.16 | ru:1090: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/ru/20-async.md:26 — ## 20.1 Future — значение, которое ещё не вычислено | ok |
| 21-processes 21.1 | ru:36: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/ru/21-processes.md:657 — ## 21.6 Что может запретить встраивающее приложение | ok |
| 21-processes 21.4 | ru:113: explicit section cross-reference 21.7 | docs/OkkamaBible/chapters/ru/21-processes.md:685 — ## 21.7 Командная строка сохраняет полномочия пользователя | ok |
| 21-processes 21.4 | ru:163: explicit section cross-reference 21.5 | docs/OkkamaBible/chapters/ru/21-processes.md:206 — ## 21.5 Запуск других программ | ok |
| 21-processes 21.5 | ru:235: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/ru/21-processes.md:77 — ## 21.3 Нативные объекты: handle | ok |
| 21-processes 21.5 | ru:279: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/ru/20-async.md:186 — ## 20.4 `spawn`: работа рядом с тем, кто её начал | ok |
| 21-processes 21.5 | ru:412: explicit section cross-reference 21.5 | docs/OkkamaBible/chapters/ru/21-processes.md:206 — ## 21.5 Запуск других программ | ok |
| 21-processes 21.5 | ru:414: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/ru/21-processes.md:657 — ## 21.6 Что может запретить встраивающее приложение | ok |
| 21-processes 21.5 | ru:454: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/ru/21-processes.md:13 — ## 21.1 Одна дверь к хосту | ok |
| 21-processes 21.5 | ru:462: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/ru/21-processes.md:77 — ## 21.3 Нативные объекты: handle | ok |
| 21-processes 21.6 | ru:676: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/ru/21-processes.md:13 — ## 21.1 Одна дверь к хосту | ok |
| 21-processes 21.7 | ru:701: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/ru/21-processes.md:109 — ## 21.4 Полномочия — это значение | ok |
| 21-processes 21.8 | ru:718: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/ru/21-processes.md:13 — ## 21.1 Одна дверь к хосту | ok |
| 22-stdlib 22.3 | ru:93: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 22-stdlib 22.5 | ru:198: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/ru/08-collections.md:173 — ## 8.5 Построение и изменение коллекций | ok |
| 22-stdlib 22.6 | ru:233: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/ru/21-processes.md:109 — ## 21.4 Полномочия — это значение | ok |
| 22-stdlib 22.10 | ru:319: explicit section cross-reference 22.2 | docs/OkkamaBible/chapters/ru/22-stdlib.md:41 — ## 22.2 Эталон: `json` | ok |
| 22-stdlib 22.11 | ru:378: explicit section cross-reference 22.10 | docs/OkkamaBible/chapters/ru/22-stdlib.md:317 — ## 22.10 Читать как json — везде | ok |
| 22-stdlib 22.12 | ru:432: explicit section cross-reference 22.5 | docs/OkkamaBible/chapters/ru/22-stdlib.md:179 — ## 22.5 Читаемо и эффективно | ok |
| 22-stdlib 22.13 | ru:456: explicit section cross-reference 22.4 | docs/OkkamaBible/chapters/ru/22-stdlib.md:118 — ## 22.4 Плоско, коротко, одним способом | ok |
| 22-stdlib 22.13 | ru:461: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/ru/22-stdlib.md:203 — ## 22.6 Явные полномочия, без глобального состояния | ok |
| 22-stdlib 22.13 | ru:472: explicit section cross-reference 22.3 | docs/OkkamaBible/chapters/ru/22-stdlib.md:70 — ## 22.3 Объекты — механизмы, а не записи | ok |
| 22-stdlib 22.16 | ru:556: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/ru/22-stdlib.md:203 — ## 22.6 Явные полномочия, без глобального состояния | ok |
| 22-stdlib 22.17 | ru:605: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 22-stdlib 22.17 | ru:618: explicit section cross-reference 22.15 | docs/OkkamaBible/chapters/ru/22-stdlib.md:506 — ## 22.15 Кодеки: по объекту на направление | ok |
| 22-stdlib 22.17 | ru:662: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/ru/22-stdlib.md:203 — ## 22.6 Явные полномочия, без глобального состояния | ok |
| 23-cli 23.3 | ru:125: explicit section cross-reference 23.6 | docs/OkkamaBible/chapters/ru/23-cli.md:228 — ## 23.6 Тесты без терминала | ok |
| 23-cli 23.3 | ru:148: explicit section cross-reference 23.5 | docs/OkkamaBible/chapters/ru/23-cli.md:187 — ## 23.5 Отказы на границе | ok |
| 23-cli 23.4 | ru:154: explicit section cross-reference 25.5 | docs/OkkamaBible/chapters/ru/25-patterns.md:278 — ## 25.5 Каждая зависимость — роль, у каждой роли есть fake | ok |
| 23-cli 23.5 | ru:212: explicit section cross-reference 10.11 | docs/OkkamaBible/chapters/ru/10-failure.md:589 — ## 10.11 Отказы хоста | ok |
| 23-cli 23.5 | ru:218: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/ru/10-failure.md:185 — ## 10.4 Ошибки программы — не значения: panic и ошибки исполнения | ok |
| 23-cli 23.10 | ru:384: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/ru/21-processes.md:109 — ## 21.4 Полномочия — это значение | ok |
| 23-cli 23.13 | ru:478: explicit section cross-reference 23.7 | docs/OkkamaBible/chapters/ru/23-cli.md:253 — ## 23.7 Ввод: целиком или потоком | ok |
| 24-web intro | ru:19: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/ru/25-patterns.md:482 — ## 25.9 У общего состояния один владелец | ok |
| 24-web 24.2 | ru:60: explicit section cross-reference 25.5 | docs/OkkamaBible/chapters/ru/25-patterns.md:278 — ## 25.5 Каждая зависимость — роль, у каждой роли есть fake | ok |
| 24-web 24.2 | ru:69: explicit section cross-reference 24.6 | docs/OkkamaBible/chapters/ru/24-web.md:188 — ## 24.6 Области исключений | ok |
| 24-web 24.4 | ru:142: explicit section cross-reference 8.3 | docs/OkkamaBible/chapters/ru/08-collections.md:107 — ## 8.3 Словари | ok |
| 24-web 24.5 | ru:156: explicit section cross-reference 23.5 | docs/OkkamaBible/chapters/ru/23-cli.md:187 — ## 23.5 Отказы на границе | ok |
| 24-web 24.6 | ru:220: explicit section cross-reference 10.12 | docs/OkkamaBible/chapters/ru/10-failure.md:626 — ## 10.12 Граница на практике | ok |
| 24-web 24.6 | ru:239: explicit section cross-reference 24.9 | docs/OkkamaBible/chapters/ru/24-web.md:357 — ## 24.9 База данных за ролью | ok |
| 24-web 24.7 | ru:313: explicit section cross-reference 25.7 | docs/OkkamaBible/chapters/ru/25-patterns.md:415 — ## 25.7 Ресурсы принадлежат областям | ok |
| 24-web 24.8 | ru:319: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/ru/25-patterns.md:482 — ## 25.9 У общего состояния один владелец | ok |
| 24-web 24.8 | ru:341: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/ru/20-async.md:118 — ## 20.3 Один планировщик, одна задача за раз | ok |
| 24-web 24.8 | ru:352: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/ru/25-patterns.md:482 — ## 25.9 У общего состояния один владелец | ok |
| 24-web 24.9 | ru:378: explicit section cross-reference 10.6 | docs/OkkamaBible/chapters/ru/10-failure.md:366 — ## 10.6 throw | ok |
| 24-web 24.9 | ru:381: explicit section cross-reference 24.4 | docs/OkkamaBible/chapters/ru/24-web.md:108 — ## 24.4 Списки приходят страницами | ok |
| 24-web 24.9 | ru:390: explicit section cross-reference 24.10 | docs/OkkamaBible/chapters/ru/24-web.md:425 — ## 24.10 Тесты без сети | ok |
| 24-web 24.9 | ru:394: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/ru/20-async.md:118 — ## 20.3 Один планировщик, одна задача за раз | ok |
| 24-web 24.9 | ru:396: explicit section cross-reference 24.11 | docs/OkkamaBible/chapters/ru/24-web.md:469 — ## 24.11 Запуск | ok |
| 24-web 24.10 | ru:454: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/ru/20-async.md:186 — ## 20.4 `spawn`: работа рядом с тем, кто её начал | ok |
| 24-web 24.10 | ru:460: explicit section cross-reference 24.8 | docs/OkkamaBible/chapters/ru/24-web.md:315 — ## 24.8 Состояние, общее для запросов | ok |
| 24-web 24.11 | ru:482: explicit section cross-reference 24.9 | docs/OkkamaBible/chapters/ru/24-web.md:357 — ## 24.9 База данных за ролью | ok |
| 24-web 24.11 | ru:494: explicit section cross-reference 23.10 | docs/OkkamaBible/chapters/ru/23-cli.md:375 — ## 23.10 Конфигурация и окружение | ok |
| 25-patterns 25.3 | ru:179: explicit section cross-reference 12.4 | docs/OkkamaBible/chapters/ru/12-objects.md:156 — ## 12.4 Сокращённые конструкторы | ok |
| 25-patterns 25.4 | ru:271: explicit section cross-reference 25.8 | docs/OkkamaBible/chapters/ru/25-patterns.md:450 — ## 25.8 Отсутствие — это тип | ok |
| 25-patterns 25.4 | ru:276: explicit section cross-reference 10.12 | docs/OkkamaBible/chapters/ru/10-failure.md:626 — ## 10.12 Граница на практике | ok |
| 25-patterns 25.5 | ru:317: explicit section cross-reference 22.6 | docs/OkkamaBible/chapters/ru/22-stdlib.md:203 — ## 22.6 Явные полномочия, без глобального состояния | ok |
| 25-patterns 25.5 | ru:342: explicit section cross-reference 25.9 | docs/OkkamaBible/chapters/ru/25-patterns.md:482 — ## 25.9 У общего состояния один владелец | ok |
| 25-patterns 25.6 | ru:364: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/ru/15-testing.md:61 — ## 15.2 Привязка `test` | ok |
| 25-patterns 25.6 | ru:401: explicit section cross-reference 15.6 | docs/OkkamaBible/chapters/ru/15-testing.md:241 — ## 15.6 Свойства | ok |
| 25-patterns 25.9 | ru:491: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 25-patterns 25.11 | ru:554: explicit section cross-reference 25.2 | docs/OkkamaBible/chapters/ru/25-patterns.md:46 — ## 25.2 Поведение через композицию, а не через флаги | ok |
| 25-patterns 25.13 | ru:632: explicit section cross-reference 25.2 | docs/OkkamaBible/chapters/ru/25-patterns.md:46 — ## 25.2 Поведение через композицию, а не через флаги | ok |
| 25-patterns 25.13 | ru:633: explicit section cross-reference 25.2 | docs/OkkamaBible/chapters/ru/25-patterns.md:46 — ## 25.2 Поведение через композицию, а не через флаги | ok |
| 25-patterns 25.13 | ru:635: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/ru/25-patterns.md:122 — ## 25.3 Изменение как значение: цепочки successor | ok |
| 25-patterns 25.13 | ru:640: explicit section cross-reference 25.5 | docs/OkkamaBible/chapters/ru/25-patterns.md:278 — ## 25.5 Каждая зависимость — роль, у каждой роли есть fake | ok |
| 25-patterns 25.13 | ru:641: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/ru/25-patterns.md:122 — ## 25.3 Изменение как значение: цепочки successor | ok |
| 25-patterns 25.13 | ru:643: explicit section cross-reference 25.3 | docs/OkkamaBible/chapters/ru/25-patterns.md:122 — ## 25.3 Изменение как значение: цепочки successor | ok |
| 25-patterns 25.13 | ru:643: explicit section cross-reference 14.5 | docs/OkkamaBible/chapters/ru/14-roles.md:202 — ## 14.5 Преемники через роль | ok |
| 26-among-languages 26.1 | ru:27: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 26-among-languages 26.1 | ru:38: explicit section cross-reference 1.10 | docs/OkkamaBible/chapters/ru/01-razor.md:338 — ## 1.10 Как читать эту книгу | ok |
| 26-among-languages 26.2 | ru:44: explicit section cross-reference 2.7 | docs/OkkamaBible/chapters/ru/02-objects-history.md:151 — ## 2.7 Elegant Objects: дисциплина | ok |
| 26-among-languages 26.2 | ru:51: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:120 — ## 27.4 Открытые вопросы | ok |
| 26-among-languages 26.4 | ru:82: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 26-among-languages 26.5 | ru:104: explicit section cross-reference 11.1 | docs/OkkamaBible/chapters/ru/11-resources.md:30 — ## 11.1 Память и ресурсы — разные задачи | ok |
| 26-among-languages 26.6 | ru:117: explicit section cross-reference 14.10 | docs/OkkamaBible/chapters/ru/14-roles.md:411 — ## 14.10 Откуда пришли роли | ok |
| 26-among-languages 26.6 | ru:121: explicit section cross-reference 4.5 | docs/OkkamaBible/chapters/ru/04-types.md:107 — ## 4.5 Вывод типов: локальный и точный | ok |
| 26-among-languages 26.6 | ru:125: explicit section cross-reference 9.7 | docs/OkkamaBible/chapters/ru/09-expressions.md:302 — ## 9.7 Порядок вычисления | ok |
| 26-among-languages 26.7 | ru:145: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/ru/16-enums.md:156 — ## 16.3 `match` | ok |
| 26-among-languages 26.8 | ru:167: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/ru/05-numbers.md:147 — ## 5.5 Плавающая точка, всегда конечная | ok |
| 26-among-languages 26.9 | ru:191: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/ru/01-razor.md:297 — ## 1.9 Бритва в работе: три решения | ok |
| 26-among-languages 26.9 | ru:197: explicit section cross-reference 10.19 | docs/OkkamaBible/chapters/ru/10-failure.md:809 — ## 10.19 Чего стоит такой замысел | ok |
| 26-among-languages 26.10 | ru:213: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 26-among-languages 26.11 | ru:242: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| 26-among-languages 26.11 | ru:257: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 26-among-languages 26.12 | ru:281: explicit section cross-reference 20.2 | docs/OkkamaBible/chapters/ru/20-async.md:78 — ## 20.2 Откуда взялись Future | ok |
| 26-among-languages 26.12 | ru:288: explicit section cross-reference 7.12 | docs/OkkamaBible/chapters/ru/07-absence.md:330 — ## 7.12 Как отсутствие устроено в других языках | ok |
| 26-among-languages 26.12 | ru:295: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/ru/20-async.md:26 — ## 20.1 Future — значение, которое ещё не вычислено | ok |
| 26-among-languages 26.13 | ru:308: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| 26-among-languages 26.13 | ru:328: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/ru/14-roles.md:96 — ## 14.3 Ссылка через роль ограничивает держателя | ok |
| 26-among-languages 26.14 | ru:412: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| 27-road-ahead 27.1 | ru:28: explicit section cross-reference 6.4 | docs/OkkamaBible/chapters/ru/06-text.md:112 — ## 6.4 Что умеет строка | ok |
| 27-road-ahead 27.1 | ru:29: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/ru/08-collections.md:9 — ## 8.1 Массивы | ok |
| 27-road-ahead 27.1 | ru:30: explicit section cross-reference 6.7 | docs/OkkamaBible/chapters/ru/06-text.md:207 — ## 6.7 Символы | ok |
| 27-road-ahead 27.1 | ru:31: explicit section cross-reference 8.5 | docs/OkkamaBible/chapters/ru/08-collections.md:173 — ## 8.5 Построение и изменение коллекций | ok |
| 27-road-ahead 27.1 | ru:32: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/ru/08-collections.md:78 — ## 8.2 Функциональные операции | ok |
| 27-road-ahead 27.1 | ru:33: explicit section cross-reference 13.2 | docs/OkkamaBible/chapters/ru/13-actions.md:97 — ## 13.2 Параметры и вызовы | ok |
| 27-road-ahead 27.1 | ru:34: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/ru/13-actions.md:398 — ## 13.11 Когда значение должно меняться: `Cell` | ok |
| 27-road-ahead 27.1 | ru:35: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/ru/19-modules.md:441 — ## 19.6 Константы модуля | ok |
| 27-road-ahead 27.1 | ru:36: explicit section cross-reference 11.8 | docs/OkkamaBible/chapters/ru/11-resources.md:332 — ## 11.8 async destroy | ok |
| 27-road-ahead 27.1 | ru:37: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| 27-road-ahead 27.1 | ru:38: explicit section cross-reference 4.5 | docs/OkkamaBible/chapters/ru/04-types.md:107 — ## 4.5 Вывод типов: локальный и точный | ok |
| 27-road-ahead 27.1 | ru:39: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/ru/14-roles.md:282 — ## 14.7 Операторы — это роли | ok |
| 27-road-ahead 27.1 | ru:40: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/ru/15-testing.md:61 — ## 15.2 Привязка `test` | ok |
| 27-road-ahead 27.1 | ru:41: explicit section cross-reference 8.1 | docs/OkkamaBible/chapters/ru/08-collections.md:9 — ## 8.1 Массивы | ok |
| 27-road-ahead 27.1 | ru:42: explicit section cross-reference 9.11 | docs/OkkamaBible/chapters/ru/09-expressions.md:415 — ## 9.11 Чего нет | ok |
| 27-road-ahead 27.1 | ru:45: explicit section cross-reference 1.9 | docs/OkkamaBible/chapters/ru/01-razor.md:297 — ## 1.9 Бритва в работе: три решения | ok |
| 27-road-ahead 27.1 | ru:59: explicit section cross-reference 5.11 | docs/OkkamaBible/chapters/ru/05-numbers.md:304 — ## 5.11 Чего стоит точность, в цифрах | ok |
| 27-road-ahead 27.1 | ru:65: explicit section cross-reference 13.14 | docs/OkkamaBible/chapters/ru/13-actions.md:476 — ## 13.14 Асинхронные преемники | ok |
| 27-road-ahead 27.1 | ru:71: explicit section cross-reference 15.8 | docs/OkkamaBible/chapters/ru/15-testing.md:304 — ## 15.8 Ждать, не дожидаясь: политика повторов | ok |
| 27-road-ahead 27.2 | ru:83: explicit section cross-reference 16.7 | docs/OkkamaBible/chapters/ru/16-enums.md:423 — ## 16.7 Откуда пришли перечисления | ok |
| 27-road-ahead 27.2 | ru:88: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/ru/16-enums.md:156 — ## 16.3 `match` | ok |
| 27-road-ahead 27.3 | ru:108: explicit section cross-reference 7.14 | docs/OkkamaBible/chapters/ru/07-absence.md:371 — ## 7.14 Ограничения | ok |
| 27-road-ahead 27.3 | ru:110: explicit section cross-reference 8.11 | docs/OkkamaBible/chapters/ru/08-collections.md:373 — ## 8.11 Не только массивы и словари: коллекции библиотеки | ok |
| 27-road-ahead 27.3 | ru:114: explicit section cross-reference 19.11 | docs/OkkamaBible/chapters/ru/19-modules.md:825 — ## 19.11 Ограничения | ok |
| 27-road-ahead 27.3 | ru:116: explicit section cross-reference 21.8 | docs/OkkamaBible/chapters/ru/21-processes.md:706 — ## 21.8 Ограничения | ok |
| 27-road-ahead 27.4 | ru:140: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/ru/04-types.md:141 — ## 4.6 Верхний тип `any` | ok |
| 27-road-ahead 27.4 | ru:144: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/ru/14-roles.md:96 — ## 14.3 Ссылка через роль ограничивает держателя | ok |
| 27-road-ahead 27.4 | ru:160: explicit section cross-reference 7.14 | docs/OkkamaBible/chapters/ru/07-absence.md:371 — ## 7.14 Ограничения | ok |
| 27-road-ahead 27.4 | ru:163: explicit section cross-reference 10.19 | docs/OkkamaBible/chapters/ru/10-failure.md:809 — ## 10.19 Чего стоит такой замысел | ok |
| 27-road-ahead 27.4 | ru:174: explicit section cross-reference 17.11 | docs/OkkamaBible/chapters/ru/17-generics.md:545 — ## 17.11 Ограничения | ok |
| 27-road-ahead 27.4 | ru:178: explicit section cross-reference 14.9 | docs/OkkamaBible/chapters/ru/14-roles.md:356 — ## 14.9 Асинхронные действия в роли | ok |
| 27-road-ahead 27.5 | ru:192: explicit section cross-reference 2.12 | docs/OkkamaBible/chapters/ru/02-objects-history.md:335 — ## 2.12 Что потеряно | ok |
| 27-road-ahead 27.5 | ru:194: explicit section cross-reference 14.12 | docs/OkkamaBible/chapters/ru/14-roles.md:464 — ## 14.12 Чего стоит такой замысел | ok |
| 27-road-ahead 27.5 | ru:195: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/ru/14-roles.md:96 — ## 14.3 Ссылка через роль ограничивает держателя | ok |
| 27-road-ahead 27.5 | ru:198: explicit section cross-reference 7.13 | docs/OkkamaBible/chapters/ru/07-absence.md:354 — ## 7.13 Чего это стоит | ok |
| 27-road-ahead 27.5 | ru:200: explicit section cross-reference 10.19 | docs/OkkamaBible/chapters/ru/10-failure.md:809 — ## 10.19 Чего стоит такой замысел | ok |
| 27-road-ahead 27.5 | ru:203: explicit section cross-reference 15.11 | docs/OkkamaBible/chapters/ru/15-testing.md:452 — ## 15.11 Пределы запускающего | ok |
| 27-road-ahead 27.5 | ru:205: explicit section cross-reference 16.1 | docs/OkkamaBible/chapters/ru/16-enums.md:27 — ## 16.1 Закрытый набор имён | ok |
| 27-road-ahead 27.5 | ru:209: explicit section cross-reference 11.16 | docs/OkkamaBible/chapters/ru/11-resources.md:593 — ## 11.16 Чего стоит такой замысел | ok |
| 27-road-ahead 27.5 | ru:211: explicit section cross-reference 12.11 | docs/OkkamaBible/chapters/ru/12-objects.md:485 — ## 12.11 Когда создание не удалось | ok |
| 27-road-ahead 27.5 | ru:213: explicit section cross-reference 6.11 | docs/OkkamaBible/chapters/ru/06-text.md:314 — ## 6.11 Шаблоны без катастроф | ok |
| 27-road-ahead 27.6 | ru:223: explicit section cross-reference 27.4 | docs/OkkamaBible/chapters/ru/27-road-ahead.md:120 — ## 27.4 Открытые вопросы | ok |
| a-grammar A.2 | ru:185: explicit section cross-reference 12.5 | docs/OkkamaBible/chapters/ru/12-objects.md:184 — ## 12.5 Несколько конструкторов | ok |
| a-grammar A.2 | ru:185: explicit section cross-reference 13.3 | docs/OkkamaBible/chapters/ru/13-actions.md:126 — ## 13.3 Перегрузки | ok |
| a-grammar A.3 | ru:321: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/ru/16-enums.md:156 — ## 16.3 `match` | ok |
| a-grammar A.3 | ru:332: explicit section cross-reference 9.4 | docs/OkkamaBible/chapters/ru/09-expressions.md:128 — ## 9.4 Выбор | ok |
| a-grammar A.3 | ru:354: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/ru/10-failure.md:185 — ## 10.4 Ошибки программы — не значения: panic и ошибки исполнения | ok |
| b-builtins B.1 | ru:38: explicit section cross-reference 5.5 | docs/OkkamaBible/chapters/ru/05-numbers.md:147 — ## 5.5 Плавающая точка, всегда конечная | ok |
| b-builtins B.1 | ru:42: explicit section cross-reference 5.3 | docs/OkkamaBible/chapters/ru/05-numbers.md:63 — ## 5.3 Операции над целыми | ok |
| b-builtins B.4 | ru:103: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/ru/08-collections.md:78 — ## 8.2 Функциональные операции | ok |
| b-builtins B.4 | ru:115: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| c-stdlib intro | ru:5: explicit section cross-reference 22.12 | docs/OkkamaBible/chapters/ru/22-stdlib.md:391 — ## 22.12 `okkama man`: справочник живёт в исходнике | ok |
| d-glossary intro | ru:9: explicit section cross-reference 18.1 | docs/OkkamaBible/chapters/ru/18-closures.md:24 — ## 18.1 Как пишется анонимное действие | ok |
| d-glossary intro | ru:13: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/ru/20-async.md:26 — ## 20.1 Future — значение, которое ещё не вычислено | ok |
| d-glossary intro | ru:17: explicit section cross-reference 11.8 | docs/OkkamaBible/chapters/ru/11-resources.md:332 — ## 11.8 async destroy | ok |
| d-glossary intro | ru:21: explicit section cross-reference 13.4 | docs/OkkamaBible/chapters/ru/13-actions.md:170 — ## 13.4 Вариадические действия | ok |
| d-glossary intro | ru:25: explicit section cross-reference 4.6 | docs/OkkamaBible/chapters/ru/04-types.md:141 — ## 4.6 Верхний тип `any` | ok |
| d-glossary intro | ru:25: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| d-glossary intro | ru:29: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| d-glossary intro | ru:33: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| d-glossary intro | ru:41: explicit section cross-reference 21.6 | docs/OkkamaBible/chapters/ru/21-processes.md:657 — ## 21.6 Что может запретить встраивающее приложение | ok |
| d-glossary intro | ru:46: explicit section cross-reference 13.1 | docs/OkkamaBible/chapters/ru/13-actions.md:20 — ## 13.1 Действие — типизированный запрос | ok |
| d-glossary intro | ru:50: explicit section cross-reference 20.3 | docs/OkkamaBible/chapters/ru/20-async.md:118 — ## 20.3 Один планировщик, одна задача за раз | ok |
| d-glossary intro | ru:54: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| d-glossary intro | ru:59: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/ru/10-failure.md:185 — ## 10.4 Ошибки программы — не значения: panic и ошибки исполнения | ok |
| d-glossary intro | ru:62: explicit section cross-reference 7.5 | docs/OkkamaBible/chapters/ru/07-absence.md:141 — ## 7.5 `else` подробно | ok |
| d-glossary intro | ru:66: explicit section cross-reference 20.6 | docs/OkkamaBible/chapters/ru/20-async.md:349 — ## 20.6 Каналы и владелец состояния | ok |
| d-glossary intro | ru:70: explicit section cross-reference 9.4 | docs/OkkamaBible/chapters/ru/09-expressions.md:128 — ## 9.4 Выбор | ok |
| d-glossary intro | ru:74: explicit section cross-reference 19.6 | docs/OkkamaBible/chapters/ru/19-modules.md:441 — ## 19.6 Константы модуля | ok |
| d-glossary intro | ru:78: explicit section cross-reference 12.3 | docs/OkkamaBible/chapters/ru/12-objects.md:113 — ## 12.3 Конструкторы явные | ok |
| d-glossary intro | ru:78: explicit section cross-reference 12.4 | docs/OkkamaBible/chapters/ru/12-objects.md:156 — ## 12.4 Сокращённые конструкторы | ok |
| d-glossary intro | ru:81: explicit section cross-reference 16.4 | docs/OkkamaBible/chapters/ru/16-enums.md:327 — ## 16.4 Короткие ветки | ok |
| d-glossary intro | ru:85: explicit section cross-reference 19.1 | docs/OkkamaBible/chapters/ru/19-modules.md:49 — ## 19.1 Модуль — это файл | ok |
| d-glossary intro | ru:88: explicit section cross-reference 21.1 | docs/OkkamaBible/chapters/ru/21-processes.md:13 — ## 21.1 Одна дверь к хосту | ok |
| d-glossary intro | ru:92: explicit section cross-reference 21.3 | docs/OkkamaBible/chapters/ru/21-processes.md:77 — ## 21.3 Нативные объекты: handle | ok |
| d-glossary intro | ru:95: explicit section cross-reference 4.4 | docs/OkkamaBible/chapters/ru/04-types.md:85 — ## 4.4 Номинальная, а не структурная | ok |
| d-glossary intro | ru:96: explicit section cross-reference 14.2 | docs/OkkamaBible/chapters/ru/14-roles.md:65 — ## 14.2 Номинальность, а не структура | ok |
| d-glossary intro | ru:99: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| d-glossary intro | ru:102: explicit section cross-reference 17.1 | docs/OkkamaBible/chapters/ru/17-generics.md:26 — ## 17.1 Параметры у объектов, ролей и перечислений | ok |
| d-glossary intro | ru:105: explicit section cross-reference 12.1 | docs/OkkamaBible/chapters/ru/12-objects.md:22 — ## 12.1 Объявление объекта | ok |
| d-glossary intro | ru:109: explicit section cross-reference 12.9 | docs/OkkamaBible/chapters/ru/12-objects.md:414 — ## 12.9 Объекты — значения | ok |
| d-glossary intro | ru:113: explicit section cross-reference 10.13 | docs/OkkamaBible/chapters/ru/10-failure.md:654 — ## 10.13 Бюджеты — не отказы | ok |
| d-glossary intro | ru:118: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/ru/16-enums.md:156 — ## 16.3 `match` | ok |
| d-glossary intro | ru:122: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/ru/10-failure.md:185 — ## 10.4 Ошибки программы — не значения: panic и ошибки исполнения | ok |
| d-glossary intro | ru:125: explicit section cross-reference 19.7 | docs/OkkamaBible/chapters/ru/19-modules.md:468 — ## 19.7 Пакеты и blade | ok |
| d-glossary intro | ru:129: explicit section cross-reference 17.5 | docs/OkkamaBible/chapters/ru/17-generics.md:341 — ## 17.5 Параметры-ключи словарей | ok |
| d-glossary intro | ru:133: explicit section cross-reference 13.7 | docs/OkkamaBible/chapters/ru/13-actions.md:283 — ## 13.7 Перепривязка имени | ok |
| d-glossary intro | ru:137: explicit section cross-reference 16.1 | docs/OkkamaBible/chapters/ru/16-enums.md:27 — ## 16.1 Закрытый набор имён | ok |
| d-glossary intro | ru:137: explicit section cross-reference 16.2 | docs/OkkamaBible/chapters/ru/16-enums.md:96 — ## 16.2 Варианты с данными | ok |
| d-glossary intro | ru:141: explicit section cross-reference 10.5 | docs/OkkamaBible/chapters/ru/10-failure.md:303 — ## 10.5 Перечисления ошибок | ok |
| d-glossary intro | ru:145: explicit section cross-reference 12.2 | docs/OkkamaBible/chapters/ru/12-objects.md:59 — ## 12.2 Поля частные и постоянные | ok |
| d-glossary intro | ru:150: explicit section cross-reference 21.4 | docs/OkkamaBible/chapters/ru/21-processes.md:109 — ## 21.4 Полномочия — это значение | ok |
| d-glossary intro | ru:154: explicit section cross-reference 13.6 | docs/OkkamaBible/chapters/ru/13-actions.md:249 — ## 13.6 Результат нужно использовать | ok |
| d-glossary intro | ru:158: explicit section cross-reference 13.5 | docs/OkkamaBible/chapters/ru/13-actions.md:202 — ## 13.5 Преемники | ok |
| d-glossary intro | ru:162: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/ru/15-testing.md:346 — ## 15.9 Остальной инструментарий | ok |
| d-glossary intro | ru:166: explicit section cross-reference 11.5 | docs/OkkamaBible/chapters/ru/11-resources.md:160 — ## 11.5 Кто чем владеет | ok |
| d-glossary intro | ru:170: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/ru/20-async.md:186 — ## 20.4 `spawn`: работа рядом с тем, кто её начал | ok |
| d-glossary intro | ru:173: explicit section cross-reference 19.1 | docs/OkkamaBible/chapters/ru/19-modules.md:49 — ## 19.1 Модуль — это файл | ok |
| d-glossary intro | ru:173: explicit section cross-reference 19.3 | docs/OkkamaBible/chapters/ru/19-modules.md:215 — ## 19.3 Где ищется импорт | ok |
| d-glossary intro | ru:176: explicit section cross-reference 19.2 | docs/OkkamaBible/chapters/ru/19-modules.md:111 — ## 19.2 Три формы импорта | ok |
| d-glossary intro | ru:179: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/ru/14-roles.md:20 — ## 14.1 Объявление роли | ok |
| d-glossary intro | ru:183: explicit section cross-reference 14.7 | docs/OkkamaBible/chapters/ru/14-roles.md:282 — ## 14.7 Операторы — это роли | ok |
| d-glossary intro | ru:187: explicit section cross-reference 18.5 | docs/OkkamaBible/chapters/ru/18-closures.md:257 — ## 18.5 Связанные действия: действие объекта как значение | ok |
| d-glossary intro | ru:190: explicit section cross-reference 19.5 | docs/OkkamaBible/chapters/ru/19-modules.md:363 — ## 19.5 Скрытые объявления | ok |
| d-glossary intro | ru:191: explicit section cross-reference 12.7 | docs/OkkamaBible/chapters/ru/12-objects.md:242 — ## 12.7 Действия и скрытые действия | ok |
| d-glossary intro | ru:194: explicit section cross-reference 17.6 | docs/OkkamaBible/chapters/ru/17-generics.md:353 — ## 17.6 Специализация — это тип | ok |
| d-glossary intro | ru:198: explicit section cross-reference 14.3 | docs/OkkamaBible/chapters/ru/14-roles.md:96 — ## 14.3 Ссылка через роль ограничивает держателя | ok |
| d-glossary intro | ru:198: explicit section cross-reference 4.7 | docs/OkkamaBible/chapters/ru/04-types.md:160 — ## 4.7 Равенство и порядок | ok |
| d-glossary intro | ru:202: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| d-glossary intro | ru:206: explicit section cross-reference 15.1 | docs/OkkamaBible/chapters/ru/15-testing.md:19 — ## 15.1 Тесты живут рядом с кодом | ok |
| d-glossary intro | ru:206: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/ru/15-testing.md:61 — ## 15.2 Привязка `test` | ok |
| d-glossary intro | ru:210: explicit section cross-reference 18.1 | docs/OkkamaBible/chapters/ru/18-closures.md:24 — ## 18.1 Как пишется анонимное действие | ok |
| d-glossary intro | ru:213: explicit section cross-reference 15.3 | docs/OkkamaBible/chapters/ru/15-testing.md:118 — ## 15.3 Почему фейк, а не мок | ok |
| d-glossary intro | ru:216: explicit section cross-reference 8.2 | docs/OkkamaBible/chapters/ru/08-collections.md:78 — ## 8.2 Функциональные операции | ok |
| d-glossary intro | ru:220: explicit section cross-reference 13.11 | docs/OkkamaBible/chapters/ru/13-actions.md:398 — ## 13.11 Когда значение должно меняться: `Cell` | ok |
| d-glossary intro | ru:226: explicit section cross-reference 20.8 | docs/OkkamaBible/chapters/ru/20-async.md:593 — ## 20.8 Ожидание друг друга: события, блокировки, семафоры, барьеры | ok |
| d-glossary intro | ru:229: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/ru/20-async.md:26 — ## 20.1 Future — значение, которое ещё не вычислено | ok |
| d-glossary intro | ru:233: explicit section cross-reference 19.7 | docs/OkkamaBible/chapters/ru/19-modules.md:468 — ## 19.7 Пакеты и blade | ok |
| d-glossary intro | ru:236: explicit section cross-reference 20.5 | docs/OkkamaBible/chapters/ru/20-async.md:245 — ## 20.5 Структурный await и отмена | ok |
| d-glossary intro | ru:240: explicit section cross-reference 12.8 | docs/OkkamaBible/chapters/ru/12-objects.md:259 — ## 12.8 cap: вид объекта только для чтения | ok |
| d-glossary intro | ru:243: explicit section cross-reference 10.9 | docs/OkkamaBible/chapters/ru/10-failure.md:524 — ## 10.9 confirm: контракт внутри кода | ok |
| d-glossary intro | ru:246: explicit section cross-reference 11.3 | docs/OkkamaBible/chapters/ru/11-resources.md:71 — ## 11.3 defer | ok |
| d-glossary intro | ru:249: explicit section cross-reference 11.4 | docs/OkkamaBible/chapters/ru/11-resources.md:120 — ## 11.4 destroy | ok |
| d-glossary intro | ru:252: explicit section cross-reference 14.1 | docs/OkkamaBible/chapters/ru/14-roles.md:20 — ## 14.1 Объявление роли | ok |
| d-glossary intro | ru:255: explicit section cross-reference 20.10 | docs/OkkamaBible/chapters/ru/20-async.md:808 — ## 20.10 Потоки значений: `for await` | ok |
| d-glossary intro | ru:259: explicit section cross-reference 20.1 | docs/OkkamaBible/chapters/ru/20-async.md:26 — ## 20.1 Future — значение, которое ещё не вычислено | ok |
| d-glossary intro | ru:262: explicit section cross-reference 16.3 | docs/OkkamaBible/chapters/ru/16-enums.md:156 — ## 16.3 `match` | ok |
| d-glossary intro | ru:265: explicit section cross-reference 7.3 | docs/OkkamaBible/chapters/ru/07-absence.md:58 — ## 7.3 `Maybe<T>` | ok |
| d-glossary intro | ru:268: explicit section cross-reference 13.13 | docs/OkkamaBible/chapters/ru/13-actions.md:449 — ## 13.13 Значение, вычисленное один раз: `once let` | ok |
| d-glossary intro | ru:271: explicit section cross-reference 10.4 | docs/OkkamaBible/chapters/ru/10-failure.md:185 — ## 10.4 Ошибки программы — не значения: panic и ошибки исполнения | ok |
| d-glossary intro | ru:274: explicit section cross-reference 7.7 | docs/OkkamaBible/chapters/ru/07-absence.md:191 — ## 7.7 `Presence<T>`: три состояния для обновлений | ok |
| d-glossary intro | ru:277: explicit section cross-reference 20.4 | docs/OkkamaBible/chapters/ru/20-async.md:186 — ## 20.4 `spawn`: работа рядом с тем, кто её начал | ok |
| d-glossary intro | ru:281: explicit section cross-reference 15.9 | docs/OkkamaBible/chapters/ru/15-testing.md:346 — ## 15.9 Остальной инструментарий | ok |
| d-glossary intro | ru:284: explicit section cross-reference 15.2 | docs/OkkamaBible/chapters/ru/15-testing.md:61 — ## 15.2 Привязка `test` | ok |
| d-glossary intro | ru:287: explicit section cross-reference 10.6 | docs/OkkamaBible/chapters/ru/10-failure.md:366 — ## 10.6 throw | ok |
| d-glossary intro | ru:290: explicit section cross-reference 10.10 | docs/OkkamaBible/chapters/ru/10-failure.md:557 — ## 10.10 try? и try! | ok |
| d-glossary intro | ru:293: explicit section cross-reference 14.5 | docs/OkkamaBible/chapters/ru/14-roles.md:202 — ## 14.5 Преемники через роль | ok |
| d-glossary intro | ru:296: explicit section cross-reference 13.1 | docs/OkkamaBible/chapters/ru/13-actions.md:20 — ## 13.1 Действие — типизированный запрос | ok |

## Minimal static probes

Common command: `OKKAMA_STDLIB_DIR=<worktree>/std <target>/release/okkama check <target>/probes/NAME.ok`.

Each is a new minimal probe for prose, not a rerun of a book example.

### inferred-field-module

```typescript
module probe;
const ANSWER = 42;
object Box { has value = ANSWER; Box(); read() is int { value; } }
main() is int { Box().read(); }
```

Exit 0. No stdout or stderr.

### character-order-module

```typescript
module probe;
import "compare" take Order;
main() is int { let order is Order = 'a'.order('b'); 0; }
```

Exit 0. No stdout or stderr.

### any-string-module

```typescript
module probe;
main() is int { let opaque is any = 1; opaque.string(); 0; }
```

Exit 1.

```text
<target>/probes/any-string-module.ok:2:47: semantic error: Can only call actions on objects
```

### byte-types

```typescript
module probe;
main() is int { let q is rat = byte(7) / byte(2); let shifted is byte = byte(1) << 2; 0; }
```

Exit 0. No stdout or stderr.

### numeric-byte-cast

```typescript
module probe;
main() is int { let b = byte(true); 0; }
```

Exit 1.

```text
<target>/probes/numeric-byte-cast.ok:2:30: semantic error: Cannot convert bool to byte
```

### object-string-cast

```typescript
module probe;
object Text { Text(); string() is string { "text"; } }
main() is int { let s = string(Text()); 0; }
```

Exit 1.

```text
<target>/probes/object-string-cast.ok:3:32: semantic error: Cannot convert Text to string
```

### if-statement-types

```typescript
module probe;
main() is int { if true { 1; } else if false { "s"; } 0; }
```

Exit 0. No stdout or stderr.

### batch-binding

```typescript
module probe;
import "collections/iteration" take Batching;
object Source does Batching<int> { Source(); batch() is @int { []; } }
main() is int { for Source() -> item { let n is int = item; } 0; }
```

Exit 0. No stdout or stderr.

### match-else-value

```typescript
module probe;
main() is int { let n = match 1 { case 0: 4; else { 5; } }; n; }
```

Exit 0. No stdout or stderr.

### field-without-type

```typescript
module probe;
object Holder { has n; Holder() { n = 1; } }
main() is int { 0; }
```

Exit 1.

```text
<target>/probes/field-without-type.ok:2:21: semantic error: Field "n" of object "Holder" needs a type: write "has n is T;", or give it an initializer to infer the type from
```

### constant-value-pattern

```typescript
module probe;
const zero = 0;
main() is int { match 1 { case zero: 2; else { 0; } }; }
```

Exit 0. No stdout or stderr.

### range-value-pattern

```typescript
module probe;
main() is int { match (1..3) { case 1..3: 0; else { 1; } }; }
```

Exit 0. No stdout or stderr.

### float-value-pattern

```typescript
module probe;
main() is int { match 1.0 { case 1.0: 0; else { 1; } }; }
```

Exit 0. No stdout or stderr.

### rebind-value

```typescript
module probe;
object Counter { has n is int = 0; Counter(); next() is ^Counter { ^n = n + 1; } }
main() is int { let Value = Counter(); Value = Value.next(); 0; }
```

Exit 1.

```text
<target>/probes/rebind-Value.ok:3:40: syntax error at "Value": Expect field name.
  |
3 | main() is int { let Value = Counter(); Value = Value.next(); 0; }
  |                                        ^^^^^
```

### rebind-Value

```typescript
module probe;
object Counter { has n is int = 0; Counter(); next() is ^Counter { ^n = n + 1; } }
main() is int { let Value = Counter(); Value = Value.next(); 0; }
```

Exit 1.

```text
<target>/probes/rebind-Value.ok:3:40: syntax error at "Value": Expect field name.
  |
3 | main() is int { let Value = Counter(); Value = Value.next(); 0; }
  |                                        ^^^^^
```

### none-parameter

```typescript
module probe;
object O { O(); value(none is int) is int { 0; } }
main() is int { O().value(1); }
```

Exit 0. No stdout or stderr.

### none-binding

```typescript
module probe;
main() is int { let none = 1; 0; }
```

Exit 1.

```text
<target>/probes/none-binding.ok:2:21: syntax error at "none": Null/none/nil values are not part of Okkama v1.0 syntax.
  |
2 | main() is int { let none = 1; 0; }
  |                     ^^^^
```

## Resume notes

Chapter 11 EN and RU were both read in full, with 30 deciding-source checks and two paired corrections recorded. It remains open because not every prose assertion has its own deciding evidence yet. Other chapters without rule rows have only the explicit reference scan, not a semantic acceptance. No runtime language probe succeeded through cage; static check probes and the read-only man index are the observed release evidence.
