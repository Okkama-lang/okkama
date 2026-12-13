# Independent verification 0.8.0, second pass A

Status: assigned prose/code review and EN/RU comparison complete. Runtime
observations remain blocked as described below; the coordinator owns the final
example checker. Only the assigned chapters are in scope. A row checks one
claim in both EN and RU unless it explicitly names a translation difference.
History, motivation and design preferences are read but are not language claims.
References and the exact claims already recorded in VERIFY-0.8.0.md are excluded;
its F1/F2 remain findings and are not counted again here. Direct chapter rows
already covered there are excluded. Appendix B evidence is reused where the prose
repeats a builtin; those inherited checks were not rerun. Included examples are
inspected to check surrounding prose, not rerun as example tests.

Reference checkout: `9b3f57585010fc5ecc65932f2b8a5cb74e215cb7`.
Release build: `cargo build --offline -j 4 --release --manifest-path
okkama-rs/Cargo.toml --target-dir /Volumes/SamsungSSD/stuff/okkama-work/t-080-vbibleA
-p okkama-cli -p sparrow-cli -p blade-cli` succeeded: optimized release in 5m 47s.
Own binary `--version`: `okkama 0.8.0`.
All probes set `OKKAMA_STDLIB_DIR=/Volumes/SamsungSSD/stuff/okkama-work/p-080-vbible/std`.
No installed executable, code changes or commits.

Evidence abbreviations are paths, not document authorities:
`C/` = `okkama-rs/crates/okkama-compiler/src/`;
`R/` = `okkama-rs/crates/okkama-runtime-core/src/`;
`S/` = `okkama-rs/crates/sparrow-core/src/`;
`Q/` = `okkama-rs/crates/okkama-cli/src/`;
`E/` = `docs/OkkamaBible/examples/`.
Line numbers identify deciding code; ranges indicate a deciding function.
`chapters/` is relative to `docs/OkkamaBible/`. Example-specific prose was
checked by reading its source and applying the cited compiler/runtime rules.
Historical feature versions use the tag intervals and implementation commits
shown by `git log`, rather than assuming a current implementation proves a date.

## Ledger

| Chapter/section | Claim | Evidence | Verdict |
|---|---|---|---|
| 01 1.2 | No null value | C/syntax/parser/mod.rs:559; C/analysis/registry.rs:1020 | ok |
| 01 1.2 | No class inheritance | C/syntax/parser/decl.rs:240 | ok |
| 01 1.2 | Fields cannot be assigned after construction | C/analysis/check/stmt.rs:337 | ok |
| 01 1.2 | No truthiness | C/analysis/check/stmt.rs:470 | ok |
| 01 1.2 | Numeric categories are not implicitly coerced | C/analysis/registry.rs:3554; C/analysis/check/expr.rs:584 | ok |
| 01 1.2 | Bugs are not caught by a catch-all | S/failures.rs:3873 | ok |
| 01 1.3 | Written action type `(int) is int` exists | C/syntax/parser/types.rs:80 | ok |
| 01 1.3 | Written action type `(any) is any` exists | C/syntax/parser/types.rs:80 | ok |
| 01 1.4 | State is fixed after construction for ordinary fields | C/analysis/check/stmt.rs:337 | ok |
| 01 1.4 | Fields are private even to another instance | C/analysis/check/expr.rs:1954; C/analysis/check/call.rs:778 | ok |
| 01 1.4 | Roles are nominal | C/analysis/registry.rs:3554 | ok |
| 01 1.5 | Integer results expand instead of overflowing | R/integer.rs:93,100 | ok |
| 01 1.5 | Resource destruction is deterministic | S/failures.rs:2248 | ok |
| 01 1.6 | Maybe can be opened by else | C/analysis/check/variants.rs:1112 | ok |
| 01 1.6 | Presence needs explicit folding, not Maybe fallback | C/analysis/check/variants.rs:1130 | text fixed |
| 01 1.6 | Maybe and Presence can be matched | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:169 | ok |
| 01 1.6 | Successor actions use `is ^T` | C/syntax/parser/types.rs:19 | ok |
| 01 1.6 | A role may carry a fake | C/syntax/parser/decl.rs:802 | ok |
| 01 1.6 | Typed catches exist | S/failures.rs:3833 | ok |
| 01 1.6 | defer registers cleanup | C/analysis/check/stmt.rs:184 | ok |
| 01 1.6 | destroy runs at owning scope exit | S/failures.rs:2248; C/lowering/body/mod.rs:1768 | ok |
| 01 1.6 | Ordinary global functions are refused | C/syntax/parser/decl.rs:118 (main exception) | ok |
| 01 1.6 | Async work has structured cleanup | S/tasks.rs:1702 | ok |
| 01 1.6 | CPU spawn uses isolated workers | S/worker_process.rs; C/analysis/check/expr.rs:1815 | ok |
| 01 1.6 | Native authority can be restricted by group | S/natives.rs:72 | ok |
| 01 1.6 | Listed removed tokens are reserved | C/syntax/token.rs:189,204; prior F2 is the none-parameter exception | ok |
| 01 1.6 | std includes HTTP/2 | std/http/http2_connection.ok:1; std/http/http2_server.ok:1 | ok |
| 01 1.6 | std includes PostgreSQL | std/db/postgres.ok:1 | ok |
| 01 1.7 | Bottle has one field, one constructor, two actions | E/01-bottle.ok:6,9,11,16 | ok |
| 01 1.7 | open preserves original and sets successor opened=true | E/01-bottle.ok:11; C/analysis/check/stmt.rs:158 | ok |
| 01 1.7 | Discarding a successor is an error | C/analysis/flow.rs:3 | ok |
| 01 1.7 | confirm rejects a second open | E/01-bottle.ok:12; C/analysis/check/stmt.rs:551 | ok |
| 01 1.8 | BigInt division is now an action | std/numbers/bigint.ok:124 | ok |
| 01 1.8 | Repeated full map rebuilding can be quadratic | C/analysis/check/collections.rs:464 (map constructs all outputs) | ok |
| 01 1.8 | BigQuotient was replaced by a divided action in 0.5.5 | git log v0.5.4..v0.5.5: cb328da45, BigInt arithmetic uses plus/minus/times/divided/remainder | ok |
| 01 1.9 | Roles have no default action bodies | C/syntax/parser/decl.rs:534 | ok |
| 01 1.9 | once values may also read self and earlier once bindings | C/analysis/check/stmt.rs:820 | text fixed |
| 01 1.9 | once computation cannot depend on effects | C/analysis/once.rs:45 | ok |
| 01 1.9 | once cannot hold a resource | C/lowering/body/mod.rs:1519; C/lowering/mod.rs:180 | ok |
| 01 1.9 | once cache does not participate in equality | S/ops.rs:1187,1215 | ok |
| 01 1.9 | Module const is evaluated by compiler | C/analysis/check/consts.rs:48 | ok |
| 01 1.9 | Module const cannot construct an object | C/analysis/check/consts.rs:243 | ok |
| 01 1.10 | Book has six conceptual parts | docs/OkkamaBible/PLAN.md:56–90 (outline inventory) | ok |
| 01 1.10 | Named example sources live in examples directory | docs/OkkamaBible/build.py:70 | ok |
| 01 1.10 | build.py --check compares expected output | docs/OkkamaBible/build.py:208,237 | ok |
| 01 1.10 | Builtin table is generated from compiler | docs/OkkamaBible/build.py:82 | ok |
| 01 1.10 | Std index is generated by man | docs/OkkamaBible/build.py:105 | ok |
| 01 1.10 | agents prints language/style/std/workflow | Q/agents.rs:16,110 | ok |
| 01 1.10 | agents init writes AGENTS.md | Q/agents.rs:202 | ok |
| 01 1.10 | A text/code mismatch may be an implementation defect rather than automatically a book defect | docs/map/decisions.md:14,16; owner's verification rule | text fixed |
| 02 2.2 | Objects expose actions, not another instance's fields | C/analysis/check/expr.rs:1954; C/analysis/check/call.rs:778 | ok |
| 02 2.2 | Calls are checked against declared contracts | C/analysis/check/call.rs:1406 | ok |
| 02 2.5 | Successors return the next object without updating receiver | C/analysis/check/stmt.rs:158; C/lowering/body/mod.rs:3194 | ok |
| 02 2.6 | A role declares actions | C/syntax/parser/decl.rs:802 | ok |
| 02 2.6 | Declaring does requires implementation | C/analysis/registry.rs:3044,3236 | ok |
| 02 2.6 | Same-kind instances cannot read one another's fields | C/analysis/check/call.rs:778 | ok |
| 02 2.7 | null and nil do not parse as values | C/syntax/token.rs:192; C/syntax/parser/mod.rs:559 | ok |
| 02 2.7 | No public-field modifier | C/syntax/parser/decl.rs:312,393 | ok |
| 02 2.7 | No setter syntax | C/analysis/check/stmt.rs:337 | ok |
| 02 2.7 | Ordinary fields bind only at construction | C/analysis/check/stmt.rs:144 | ok |
| 02 2.7 | Successor result must be consumed | C/analysis/flow.rs:3 | ok |
| 02 2.7 | No extends/super/abstract/protected constructs | C/syntax/parser/decl.rs:240; C/syntax/token.rs:189 | ok |
| 02 2.7 | Nominal conformance uses does | C/syntax/parser/decl.rs:251; C/analysis/registry.rs:3554 | ok |
| 02 2.7 | A fake is optional on a role | C/syntax/parser/decl.rs:802 | ok |
| 02 2.7 | confirm can panic or throw typed error | C/analysis/check/stmt.rs:551 | ok |
| 02 2.8 | Decorators can wrap any Price implementation | E/02-decorators.ok:20,27; C/analysis/registry.rs:3554 | ok |
| 02 2.8 | Shorthand constructor binds named fields | C/analysis/check/call.rs:1010 | ok |
| 02 2.8 | Shorthand calls must name arguments | C/analysis/check/call.rs:1237 | ok |
| 02 2.8 | Integer division returns rat | C/analysis/check/expr.rs:587 | ok |
| 02 2.8 | Explicit int conversion truncates | R/rat.rs; R/float.rs:83 | ok |
| 02 2.9 | Object declaration fixes field/action inventory | C/syntax/parser/decl.rs:232; C/analysis/registry.rs:1156 | ok |
| 02 2.9 | Successor is a copy with staged fields replaced | C/analysis/check/stmt.rs:158; C/lowering/body/mod.rs:3194 | ok |
| 02 2.9 | Mutable shared state remains possible through Atomic | std/async/atomic.ok:1; C/analysis/check/frame.rs:280 | text fixed |
| 02 2.9 | Local state can advance by successor rebinding | C/analysis/check/stmt.rs:337 | ok |
| 02 2.9 | Channels provide task communication | std/async/channel.ok:1 | ok |
| 02 2.9 | Object operator dispatch uses left receiver | C/analysis/check/expr.rs:507; C/analysis/registry.rs:358 | ok |
| 02 2.9 | No retroactive role conformance | C/analysis/registry.rs:3044,3554 | ok |
| 02 2.9 | Variant cases form a closed declaration | C/syntax/parser/decl.rs:168; C/analysis/check/variants.rs:169 | ok |
| 02 2.10 | Harbour has one queue, one rate and one clock | E/02-harbour.ok:29 | ok |
| 02 2.10 | unloaded(3) removes at most three containers | E/02-harbour.ok:12 | ok |
| 02 2.10 | worked advances hour and unloads the head ship | E/02-harbour.ok:45 | ok |
| 02 2.10 | arrived appends a ship | E/02-harbour.ok:39 | ok |
| 02 2.10 | history has nine harbours | E/02-harbour.ok:67 (start plus eight reduce steps) | ok |
| 02 2.10 | Due ships arrive before that hour's worked call | E/02-harbour.ok:68 | ok |
| 02 2.11 | Record/data syntax alone does not guarantee deep immutability | Stable language distinction: Kotlin var properties; Java record reference fields; no current-version claim | text fixed |
| 02 2.11 | Okkama ordinary objects can compare by contents | C/analysis/check/comparable.rs:58; S/ops.rs:1040,1169 | ok |
| 02 2.11 | Identity-based mutable state is available via Cell/Atomic | std/cell.ok:1; std/async/atomic.ok:1 | ok |
| 02 2.12 | Decorator must implement every role action | C/analysis/registry.rs:3236 | ok |
| 02 2.12 | No automatic delegation or role default body syntax | C/syntax/parser/decl.rs:802 | ok |
| 03 intro | Checker runs rejected examples and compares diagnostic | docs/OkkamaBible/build.py:208,237 | ok |
| 03 3.1 | No generated getter | C/syntax/parser/decl.rs:393; C/analysis/registry.rs:2730 | ok |
| 03 3.1 | A manually written field-returning action is legal | C/analysis/check/call.rs:778; C/analysis/check/expr.rs:356 | ok |
| 03 3.2 | has declares field state | C/syntax/parser/decl.rs:393 | ok |
| 03 3.2 | Ordinary field cannot change after construction | C/analysis/check/stmt.rs:337 | ok |
| 03 3.2 | Successful construction binds fields and checks written confirms | C/lowering/body/mod.rs:2424; C/analysis/check/stmt.rs:551 | ok |
| 03 3.2 | Early self can expose unfinished construction | C/lowering/body/mod.rs:1705,1844 | text fixed |
| 03 3.2 | Successor must preserve invariant itself | C/analysis/check/stmt.rs:158; E/03-invariant.ok | text fixed |
| 03 3.2 | Bare confirm failure is an uncatchable runtime error, distinct from explicit panic | C/lowering/body/mod.rs:2299; S/failures.rs:3873 | text fixed |
| 03 3.2 | confirm else throw yields typed error | C/analysis/check/stmt.rs:560 | ok |
| 03 3.3 | Successor result is same concrete object kind | C/analysis/registry.rs:2929 | ok |
| 03 3.3 | Staged binding uses ^field | C/analysis/check/stmt.rs:158 | ok |
| 03 3.3 | Old object remains unchanged | C/lowering/body/mod.rs:3194 | ok |
| 03 3.3 | Dropped successor is compile error | C/analysis/flow.rs:3 | ok |
| 03 3.4 | Maybe has some(value) and none | C/analysis/registry.rs:1020 | ok |
| 03 3.4 | else or match extracts Maybe | C/analysis/check/variants.rs:1112,169 | ok |
| 03 3.4 | A map miss may have explicit fallback | C/analysis/check/expr.rs:1702 | ok |
| 03 3.4 | try? maps thrown errors to Maybe | C/analysis/check/expr.rs:1196; S/failures.rs:3873 | ok |
| 03 3.5 | if requires bool | C/analysis/check/stmt.rs:760; C/analysis/check/expr.rs:802 | ok |
| 03 3.5 | confirm requires bool | C/analysis/check/stmt.rs:556 | ok |
| 03 3.5 | && requires bool | C/analysis/check/expr.rs:458 | ok |
| 03 3.5 | Logical or requires bool | C/analysis/check/expr.rs:458 | ok |
| 03 3.5 | ! requires bool | C/analysis/check/expr.rs:430 | ok |
| 03 3.6 | Four numeric categories | C/analysis/check/expr.rs:575 | ok |
| 03 3.6 | int arithmetic does not overflow | R/integer.rs:15,93,100 | ok |
| 03 3.6 | Integer division is exact rat | C/analysis/check/expr.rs:587; R/rat.rs | ok |
| 03 3.6 | int/float comparison is refused | C/analysis/check/expr.rs:644 | ok |
| 03 3.6 | Scalar conversion is explicit | C/analysis/check/builtin.rs:930 | ok |
| 03 3.7 | Role implementation is nominal via does | C/analysis/registry.rs:3044,3554 | ok |
| 03 3.7 | No inherited role action bodies | C/syntax/parser/decl.rs:534 | ok |
| 03 3.8 | Catch may select error type or case | S/failures.rs:3833 | ok |
| 03 3.8 | Panic passes all typed handlers | S/failures.rs:3873 | ok |
| 03 3.8 | finally is reserved | C/syntax/token.rs:197 | ok |
| 03 3.9 | A destroy declaration makes an object a resource | S/failures.rs:347; C/lowering/body/mod.rs:1186 | ok |
| 03 3.9 | Ownership can move out of creation scope | S/failures.rs:2551 | text fixed |
| 03 3.9 | Destruction is in reverse creation order | S/failures.rs:2248 | ok |
| 03 3.9 | defer belongs to current block | C/analysis/check/stmt.rs:184; C/analysis/flow.rs:558 | ok |
| 03 3.10 | External access uses natives | S/natives.rs:56; S/budget.rs:181 | ok |
| 03 3.10 | Embedder can deny native groups | S/natives.rs:72 | ok |
| 03 3.10 | Embedder can set step budget | S/budget.rs:43 | ok |
| 03 3.10 | Embedder can set memory budget | S/budget.rs:47 | ok |
| 03 3.10 | Embedder can set output budget | S/budget.rs:51 | ok |
| 03 3.10 | Interruption is a request, not guaranteed immediate stop inside native | S/budget.rs:18,53; docs/map/decisions.md:228 | text fixed |
| 03 3.10 | CLI has full authority by default | S/budget.rs:34,55 | ok |
| 03 3.11 | Async syntax uses async/await | C/syntax/parser/decl.rs:505; C/analysis/check/expr.rs:1779 | ok |
| 03 3.11 | Owning scope settles child work | S/tasks.rs:1702 | ok |
| 03 3.11 | Worker spawn does not share parent memory | S/worker_process.rs:103,170; S/worker_wire.rs:39 | ok |
| 03 3.11 | Await propagates cancellation and waits for settlement | S/tasks.rs:1685 | ok |
| 03 3.12 | Account constructor rejects a negative starting balance | E/03-together.ok:14 | ok |
| 03 3.12 | Transfer produces new accounts without changing bank map | E/03-together.ok:20,52 | ok |
| 03 3.12 | Accounts.find returns Maybe Account | E/03-together.ok:26 | ok |
| 03 3.12 | Missing account throws Refused.unknown | E/03-together.ok:56 | ok |
| 03 3.12 | Money arithmetic yields 200/3 and 115/3, sum 105 | E/03-together.ok:72; exact arithmetic R/rat.rs | ok |
| 03 3.12 | Teller depends on Accounts role | E/03-together.ok:50 | ok |
| 03 3.12 | Overdrawn carries balance and wanted | E/03-together.ok:5 | ok |
| 03 3.12 | Session cleanup occurs before caller catch | E/03-together.ok:43,55; S/failures.rs:2248 | ok |
| 03 3.12 | Teller also constructs Session with stdout access | E/03-together.ok:43,55 | text fixed |
| 03 3.13 | Calls on an early-self receiver fail while construction is pending | C/lowering/body/mod.rs:1705,1844 | text fixed |
| 03 3.13 | Mutable state is explicitly Cell/Atomic | std/cell.ok:31; std/async/atomic.ok:48 | ok |
| 03 3.13 | Absence can be Presence as well as Maybe | C/analysis/registry.rs:1020 | text fixed |
| 03 3.13 | Narrowing scalar conversion validates range | R/float.rs:83,95; R/ops.rs:277 | ok |
| 03 3.13 | Float never holds NaN or infinity | R/float.rs:7; C/analysis/check/expr.rs:276 | ok |
| 03 3.13 | catch Error catches thrown failures only | S/failures.rs:3873 | ok |
| 03 3.13 | An empty catch can swallow an error | C/analysis/check/expr.rs:1362 | ok |
| 03 3.13 | Objects may construct host-access objects themselves | E/03-together.ok:43; S/natives.rs:72 is the authority boundary | text fixed |
| 03 3.13 | Undelivered task failure is not lost | S/tasks.rs:1456 | ok |
| 03 3.13 | Directly dropping an ordinary async call's Future is also refused | C/analysis/flow.rs:19; probe async-drop: check exit 1, Future result must be used | text fixed |
| 03 3.14 | Ordinary fields have no concurrent writers after construction | C/analysis/check/stmt.rs:337; C/analysis/check/expr.rs:1954 | ok |
| 03 3.14 | The object's state representation is private | C/analysis/check/stmt.rs:337; C/analysis/check/expr.rs:1954 | ok |
| 03 3.14 | Typed failures let constructors report refused input; they are not the only possible constructor failure | C/analysis/check/stmt.rs:551,595 | text fixed |
| 03 3.14 | The single-owner destruction rule applies to resources and supports ownership transfer | S/failures.rs:2551,2917 | text fixed |
| 03 3.14 | Authority is enforced at natives, rather than by forbidding objects to construct collaborators | S/natives.rs:72; S/budget.rs:55 | text fixed |
| 03 3.14 | Structured concurrency settles work at its owning scope boundary | S/tasks.rs:1702; S/failures.rs:2917 | ok |
| 05 5.1 | Four categories are int, byte, rat and float | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | Arithmetic operands must have the same category | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | int +, -, * and % return int | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | rat arithmetic returns rat | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | float arithmetic returns float | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | int division returns rat | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | Byte arithmetic changes result category as well as int division | C/analysis/check/expr.rs:575,587 | ok |
| 05 5.1 | The introductory rule needs the byte result-category exceptions | C/analysis/check/expr.rs:587 | text fixed |
| 05 5.1 | Mixed int/float equality is refused | C/analysis/check/expr.rs:584,644 | ok |
| 05 5.1 | Mixed float/int addition is refused | C/analysis/check/expr.rs:584,644 | ok |
| 05 5.1 | int plus rat is refused | C/analysis/check/expr.rs:584,644 | ok |
| 05 5.1 | int(-3.9) truncates toward zero | R/rat.rs:253; R/float.rs:83; R/integer.rs:51 | ok |
| 05 5.1 | Remainder has dividend sign | R/rat.rs:253; R/float.rs:83; R/integer.rs:51 | ok |
| 05 5.1 | Exact thirds sum to one | R/rat.rs:253; R/float.rs:83; R/integer.rs:51 | ok |
| 05 5.1 | Exact tenths sum to 3/10 | R/rat.rs:253; R/float.rs:83; R/integer.rs:51 | ok |
| 05 5.2 | int arithmetic preserves arbitrarily large exact results | R/integer.rs:93,100; S/runtime.rs:1090 | ok |
| 05 5.2 | A large multiplication checks estimated result bytes before multiplying | R/integer.rs:93,100; S/runtime.rs:1090 | ok |
| 05 5.2 | int pow takes nonnegative exponent | C/lowering/body/calls.rs:838,865,935 | ok |
| 05 5.2 | rat pow may invert for a negative exponent | C/lowering/body/calls.rs:838,865,935 | ok |
| 05 5.3 | 7/2 has numerator 7 | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | 7/2 has denominator 2 | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | int(7/2) is 3 | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | int(-7/2) is -3 | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | -7 % 3 is -1 | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | 7 % -3 is 1 | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | Truncated quotient and remainder reconstruct dividend | R/rat.rs:243,247,253; R/integer.rs:51 | ok |
| 05 5.3 | Division by zero is an uncatchable runtime failure | R/integer.rs:51; R/float.rs:29,37; S/runtime.rs:1097; S/failures.rs:3873 | ok |
| 05 5.3 | Modulo by zero is an uncatchable runtime failure | R/integer.rs:51; R/float.rs:29,37; S/runtime.rs:1097; S/failures.rs:3873 | ok |
| 05 5.3 | Bitwise int operations require signed-64 operands | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | Bitwise complement of 5 is -6 | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | Left shift discards bits beyond 64 | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | Signed right shift replicates sign | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | Unsigned right shift zero-fills | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | int shift count is 0 through 63 | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | 1 shifted left 63 gives signed-64 minimum | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | An operand outside signed-64 is refused rather than truncated | R/integer.rs:9,133,146,208 | ok |
| 05 5.3 | A high-bit hex literal is the positive exact integer, not a signed bit pattern | C/syntax/token.rs:369; R/integer.rs:9 | ok |
| 05 5.3 | bit_count counts set bits | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | leading_zeros counts high zero bits | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | trailing_zeros counts low zero bits | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | rotate_left rotates the fixed-width pattern | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | rotate_right rotates the fixed-width pattern | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | reverse_bits reverses the pattern | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | swap_bytes reverses byte order | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | Byte bit actions use an 8-bit window | C/analysis/check/builtin.rs:340; R/integer.rs:208,222; inherited B.1 rows | ok |
| 05 5.3 | Scalar ordering requires same numeric category | C/analysis/check/expr.rs:644; C/analysis/check/builtin.rs:330 | ok |
| 05 5.3 | int/float min selects the smaller operand | C/analysis/check/expr.rs:644; C/analysis/check/builtin.rs:330 | ok |
| 05 5.3 | int/float max selects the larger operand | C/analysis/check/expr.rs:644; C/analysis/check/builtin.rs:330 | ok |
| 05 5.3 | clamp bounds the receiver | C/analysis/check/expr.rs:644; C/analysis/check/builtin.rs:330 | ok |
| 05 5.4 | Rationals are reduced | R/rat.rs:28,243,247,253; R/rat.rs:320 | ok |
| 05 5.4 | Rational denominator is positive | R/rat.rs:28,243,247,253; R/rat.rs:320 | ok |
| 05 5.4 | Integer-to-rat conversion is exact | R/rat.rs:28,243,247,253; R/rat.rs:320 | ok |
| 05 5.4 | rat(2,6) equals 1/3 | R/rat.rs:28,243,247,253; R/rat.rs:320 | ok |
| 05 5.4 | Canonical fractional text is 1/3 | R/rat.rs:28,243,247,253; R/rat.rs:320 | ok |
| 05 5.4 | Denominator one prints without a slash | R/rat.rs:28,243,247,253; R/rat.rs:320 | ok |
| 05 5.4 | A 10000-cent bill divided by three gives 10000/3 | E/05-money.ok; R/rat.rs:253 | ok |
| 05 5.4 | Truncating each base share gives 3333 | E/05-money.ok; R/rat.rs:253 | ok |
| 05 5.4 | The first payment takes the remainder | E/05-money.ok; R/rat.rs:253 | ok |
| 05 5.5 | float arithmetic produces finite binary64 | R/float.rs:9,17,21,25 | ok |
| 05 5.5 | Nonfinite arithmetic is a runtime failure | R/float.rs:9,17,21,25 | ok |
| 05 5.5 | Quoted finite-number failure text is exact | R/float.rs:9,17,21,25 | ok |
| 05 5.5 | Fractional literal is float | C/syntax/lexer/mod.rs:471; C/analysis/check/expr.rs:276 | ok |
| 05 5.5 | Exponent literal is float | C/syntax/lexer/mod.rs:471; C/analysis/check/expr.rs:276 | ok |
| 05 5.5 | Overflowing float literal is refused | C/syntax/lexer/mod.rs:471; C/analysis/check/expr.rs:276 | ok |
| 05 5.5 | A nonzero literal rounding to zero is refused | C/syntax/lexer/mod.rs:471; C/analysis/check/expr.rs:276 | ok |
| 05 5.5 | Literal underflow rejection differs from arithmetic, which may round an underflowed result to finite zero | C/analysis/check/expr.rs:276; R/float.rs:9,25 | text fixed |
| 05 5.6 | byte conversion truncates before range check | R/float.rs:95; R/ops.rs:277 | ok |
| 05 5.6 | byte(255.9) gives 255 | R/float.rs:95; R/ops.rs:277 | ok |
| 05 5.6 | byte(256) does not wrap | R/float.rs:95; R/ops.rs:277 | ok |
| 05 5.7 | int-to-float may lose precision beyond 2^53 | R/lib.rs:157; R/float.rs:78,113; R/rat.rs:119,253 | ok |
| 05 5.7 | rat-to-int truncates at arbitrary precision | R/float.rs:78,113; R/rat.rs:119,253 | ok |
| 05 5.7 | float-to-rat uses shortest decimal spelling | R/float.rs:78,113; R/rat.rs:119,253 | ok |
| 05 5.7 | Float text round-trips its binary64 value | R/float.rs:78,113; R/rat.rs:119,253 | ok |
| 05 5.7 | float-to-int must fit signed-64 after truncation | R/float.rs:83; conformance/cases/L02-values-and-operators/cast.int-arbitrary-precision/case.json:4 | text fixed |
| 05 5.7 | rat-to-float is described as nearest binary64, but first rounds to 34 decimal digits | S/ops.rs:2368; R/rat.rs:258-305; finding A-F1 below | finding |
| 05 5.8 | Number construction retains source without parsing | std/strings/parse.ok:20,24,30 | ok |
| 05 5.8 | int parsing defaults to base 10 | std/strings/parse.ok:20,24,30 | ok |
| 05 5.8 | Explicit bases span 2 through 36 | std/strings/parse.ok:20,24,30 | ok |
| 05 5.8 | Base zero accepts 0b, 0o and 0x | std/strings/parse.ok:20,24,30 | ok |
| 05 5.8 | Integer parsing preserves arbitrary precision | std/strings/parse.ok:20,24,30 | ok |
| 05 5.8 | Number parsing does not trim whitespace | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.8 | Number parsing refuses leading plus | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.8 | Number parsing refuses digit separators | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.8 | InvalidInteger retains source | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.8 | InvalidRational retains source | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.8 | InvalidFloat retains source | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.8 | InvalidByte retains source | std/strings/parse.ok:30,41,57,84; R/native/text.rs:188 | ok |
| 05 5.9 | Okkama table row: int does not wrap | R/integer.rs:51; R/rat.rs:253; R/float.rs:9; C/analysis/check/expr.rs:584 | ok |
| 05 5.9 | Okkama table row: int division returns rat | R/integer.rs:51; R/rat.rs:253; R/float.rs:9; C/analysis/check/expr.rs:584 | ok |
| 05 5.9 | Okkama table row: remainder follows dividend | R/integer.rs:51; R/rat.rs:253; R/float.rs:9; C/analysis/check/expr.rs:584 | ok |
| 05 5.9 | Okkama table row: nonfinite float is failure | R/integer.rs:51; R/rat.rs:253; R/float.rs:9; C/analysis/check/expr.rs:584 | ok |
| 05 5.9 | Okkama table row: mixed numeric categories require conversion | R/integer.rs:51; R/rat.rs:253; R/float.rs:9; C/analysis/check/expr.rs:584 | ok |
| 05 5.10 | Ten binary64 tenths accumulate rounding | E/05-drift.ok; R/float.rs:17; R/rat.rs:28 | ok |
| 05 5.10 | Ten exact rational tenths give one | E/05-drift.ok; R/float.rs:17; R/rat.rs:28 | ok |
| 05 5.10 | Interest is rounded only at the final float conversion | E/05-drift.ok; R/float.rs:17; R/rat.rs:28 | ok |
| 05 5.10 | 2^70 is a 22-digit exact integer | E/05-drift.ok; R/float.rs:17; R/rat.rs:28 | ok |
| 05 5.11 | Harmonic sum is exact rational | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.11 | H(10) is 7381/2520 | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.11 | Harmonic denominator divides lcm(1..n) | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.11 | H(160) fraction text has 136 characters | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.11 | Daily 5-percent annual rate is 1/7300 | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.11 | Daily exact growth factor is (1+1/7300)^365 | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.11 | Daily booked rounding is half-up for nonnegative balance | E/05-growth.ok; R/rat.rs:28,253; R/integer.rs:100 | ok |
| 05 5.12 | Each binary64 addition rounds | E/05-kahan.ok; R/float.rs:17,21,25; S/ops.rs:1831 | ok |
| 05 5.12 | Compensation performs four arithmetic operations per item | E/05-kahan.ok; R/float.rs:17,21,25; S/ops.rs:1831 | ok |
| 05 5.12 | Subtracting nearby rounded values loses relative accuracy | E/05-kahan.ok; R/float.rs:17,21,25; S/ops.rs:1831 | ok |
| 05 5.12 | Stable small quadratic root can use c divided by large root | E/05-kahan.ok; R/float.rs:17,21,25; S/ops.rs:1831 | ok |
| 05 5.13 | Randomizing is a passed role | std/random/source.ok:40,51,58,89; R/native/math.rs:589,736 | ok |
| 05 5.13 | PcgRandom accepts a seed | std/random/source.ok:40,51,58,89; R/native/math.rs:589,736 | ok |
| 05 5.13 | Equal PCG seeds reproduce the stream | std/random/source.ok:40,51,58,89; R/native/math.rs:589,736 | ok |
| 05 5.13 | PCG algorithm is XSH-RR 64/32 | std/random/source.ok:40,51,58,89; R/native/math.rs:589,736 | ok |
| 05 5.13 | SecureRandom has no seed constructor | std/random/source.ok:40,51,58,89; R/native/math.rs:589,736 | ok |
| 05 5.13 | SecureRandom uses operating-system randomness | std/random/source.ok:40,51,58,89; R/native/math.rs:589,736 | ok |
| 05 5.13 | Integer random range is half-open | R/native/math.rs:758,776; std/random/source.ok:63 | ok |
| 05 5.13 | Rejection sampling avoids modulo bias | R/native/math.rs:758,776; std/random/source.ok:63 | ok |
| 05 5.13 | integer(1,7) yields 1 through 6 | R/native/math.rs:758,776; std/random/source.ok:63 | ok |
| 05 5.14 | Decimal arithmetic is a library API | std/math/decimal.ok:1; std/numbers/bigint.ok:23; R/float.rs:391 | ok |
| 05 5.14 | BigInt wraps language int | std/math/decimal.ok:1; std/numbers/bigint.ok:23; R/float.rs:391 | ok |
| 05 5.14 | Float elementary actions reject nonfinite results | std/math/decimal.ok:1; std/numbers/bigint.ok:23; R/float.rs:391 | ok |
| 05 5.14 | Float round uses half away from zero | std/math/decimal.ok:1; std/numbers/bigint.ok:23; R/float.rs:391 | ok |
| 05 5.14 | 0.5.5 closed the BigInt duplication gap | git log v0.5.4..v0.5.5: cb328da45 (BigInt int wrapper), 3761ca3d7 (float elementary functions) | ok |
| 05 5.14 | 0.5.5 supplied float elementary functions | git log v0.5.4..v0.5.5: cb328da45 (BigInt int wrapper), 3761ca3d7 (float elementary functions) | ok |
| 06 6.1 | Okkama string positions count Unicode scalar values | C/analysis/check/builtin.rs:231; R/strings.rs:124,161 | ok |
| 06 6.2 | String length counts code points | S/ops.rs:1831; R/strings.rs:124,161 | ok |
| 06 6.2 | String slice uses half-open code-point bounds | S/ops.rs:1831; R/strings.rs:124,161 | ok |
| 06 6.2 | String slice preserves valid Unicode text | S/ops.rs:1831; R/strings.rs:124,161 | ok |
| 06 6.2 | String equality compares exact contents | S/ops.rs:1831; R/strings.rs:124,161 | ok |
| 06 6.2 | TextBuffer.write appends pieces | std/strings/buffer.ok:21,30,47 | ok |
| 06 6.2 | TextBuffer.string returns current immutable text | std/strings/buffer.ok:21,30,47 | ok |
| 06 6.2 | TextBuffer performs WritingText | std/strings/buffer.ok:21,30,47 | ok |
| 06 6.3 | Double-quoted strings decode LF escape | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Double-quoted strings decode CR escape | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Double-quoted strings decode tab escape | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Double-quoted strings decode quote escape | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Double-quoted strings decode backslash escape | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Unicode escape requires 1 through 6 hex digits | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Unicode escape rejects nonscalar code points | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Unknown escape is a lexical error | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Unfinished escape is a lexical error | C/syntax/lexer/mod.rs:571,725; C/syntax/lexer/mod.rs:797 | ok |
| 06 6.3 | Raw string delimiter is three backticks | C/syntax/lexer/mod.rs (raw_string); C/analysis/check/expr.rs:594 | ok |
| 06 6.3 | Raw string contents are preserved without escape decoding | C/syntax/lexer/mod.rs (raw_string); C/analysis/check/expr.rs:594 | ok |
| 06 6.3 | Raw string ends at first closing fence | C/syntax/lexer/mod.rs (raw_string); C/analysis/check/expr.rs:594 | ok |
| 06 6.3 | String concatenation accepts strings only | C/syntax/lexer/mod.rs (raw_string); C/analysis/check/expr.rs:594 | ok |
| 06 6.3 | String interpolation is not source syntax | C/syntax/lexer/mod.rs (raw_string); C/analysis/check/expr.rs:594 | ok |
| 06 6.4 | split uses a literal separator | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | split retains empty fields | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | Empty split separator yields code points | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | replace substitutes all nonoverlapping matches | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | replace_first substitutes first match | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | trim removes Unicode whitespace at both ends | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | trim_start removes leading whitespace | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | trim_end removes trailing whitespace | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | contains is literal search | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | starts_with is literal prefix test | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | ends_with is literal suffix test | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | find returns first code-point index | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | find_last returns last code-point index | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | Failed search returns Maybe.none | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | Empty search finds start for find | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | Empty search finds end for find_last | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | repeat rejects negative counts | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | repeat output is capped at 1 GiB of bytes | R/strings.rs:6,17,21,25,31,37,47,82; inherited B.3 rows | ok |
| 06 6.4 | chomp removes one LF or CRLF and retains a lone CR | R/strings.rs:75 | text fixed |
| 06 6.4 | lower uses locale-independent Unicode mapping | S/ops.rs:2746,2770; C/analysis/check/builtin.rs:269 | ok |
| 06 6.4 | upper uses full Unicode mapping including sharp-s expansion | S/ops.rs:2746,2770; C/analysis/check/builtin.rs:269 | ok |
| 06 6.4 | characters returns code points in one walk | S/ops.rs:2746,2770; C/analysis/check/builtin.rs:269 | ok |
| 06 6.4 | string.string returns itself | S/ops.rs:2746,2770; C/analysis/check/builtin.rs:269 | ok |
| 06 6.4 | string.order requires compare.Order | S/ops.rs:2746,2770; C/analysis/check/builtin.rs:269 | ok |
| 06 6.4 | String order is lexicographic by code point | S/ops.rs:2746,2770; C/analysis/check/builtin.rs:269 | ok |
| 06 6.4 | LocalizedCase takes explicit Locale | std/locale/case.ok:29,36,41,51,56,132 | ok |
| 06 6.4 | Turkish uppercasing dotted i is locale-sensitive | std/locale/case.ok:29,36,41,51,56,132 | ok |
| 06 6.4 | LocalizedCase.title capitalizes words | std/locale/case.ok:29,36,41,51,56,132 | ok |
| 06 6.4 | Turkish, Azeri and Lithuanian rules are in library | std/locale/case.ok:29,36,41,51,56,132 | ok |
| 06 6.4 | String searching became builtin in 0.4.1 | git log v0.4.0..v0.4.1: 264c8961b Language string, array and char builtins | ok |
| 06 6.4 | String case conversion became builtin in 0.4.1 | git log v0.4.0..v0.4.1: 264c8961b Language string, array and char builtins | ok |
| 06 6.4 | String less and less_or_equal stopped comparing lengths in 0.4.2 | git log v0.4.1..v0.4.2: 23e6b5250 string less and less_or_equal follow order | ok |
| 06 6.5 | NFC performs canonical composition | R/native/value.rs:21; okkama-rs/Cargo.lock:2213; unicode-normalization-0.1.26/src/tables.rs:18 (Cargo registry) | ok |
| 06 6.5 | NFD performs canonical decomposition | R/native/value.rs:21; okkama-rs/Cargo.lock:2213; unicode-normalization-0.1.26/src/tables.rs:18 (Cargo registry) | ok |
| 06 6.5 | NFKC applies compatibility mappings then composition | R/native/value.rs:21; okkama-rs/Cargo.lock:2213; unicode-normalization-0.1.26/src/tables.rs:18 (Cargo registry) | ok |
| 06 6.5 | NFKD applies compatibility decomposition | R/native/value.rs:21; okkama-rs/Cargo.lock:2213; unicode-normalization-0.1.26/src/tables.rs:18 (Cargo registry) | ok |
| 06 6.5 | Normalization tables are Unicode 18.0.0 | R/native/value.rs:21; okkama-rs/Cargo.lock:2213; unicode-normalization-0.1.26/src/tables.rs:18 (Cargo registry) | ok |
| 06 6.5 | Normalization is an explicit operation | R/native/value.rs:21; okkama-rs/Cargo.lock:2213; unicode-normalization-0.1.26/src/tables.rs:18 (Cargo registry) | ok |
| 06 6.6 | Utf8Encoded produces bytes | std/encoding/utf.ok:36,51,73,110,139,165 | ok |
| 06 6.6 | Utf8Decoded produces text | std/encoding/utf.ok:36,51,73,110,139,165 | ok |
| 06 6.6 | UTF-16 requires explicit byte order | std/encoding/utf.ok:36,51,73,110,139,165 | ok |
| 06 6.6 | UTF-32 requires explicit byte order | std/encoding/utf.ok:36,51,73,110,139,165 | ok |
| 06 6.6 | Invalid decoding reports byte offset | std/encoding/utf.ok:36,51,73,110,139,165 | ok |
| 06 6.6 | Invalid decoding does not silently insert replacement character | std/encoding/utf.ok:36,51,73,110,139,165 | ok |
| 06 6.6 | ASCII codec exists | std/encoding/single_byte.ok:24,43,64,85; C/analysis/registry.rs:3554 | ok |
| 06 6.6 | Latin-1 codec exists | std/encoding/single_byte.ok:24,43,64,85; C/analysis/registry.rs:3554 | ok |
| 06 6.6 | Text/byte conversion is explicit | std/encoding/single_byte.ok:24,43,64,85; C/analysis/registry.rs:3554 | ok |
| 06 6.7 | char literal contains exactly one decoded scalar | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | char.code returns integer code point | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | char.string produces one-character string | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | char(int) rejects surrogates | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | char(int) rejects values above 0x10FFFF | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | char.order exists with compare.Order | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | char has no less action | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | Builtin char ordering operator < is refused | C/syntax/lexer/mod.rs:653,668; R/strings.rs:66; C/analysis/check/builtin.rs:268,269 | ok |
| 06 6.7 | Char code and string builtins were added in 0.4.1 | git log v0.4.0..v0.4.1: 264c8961b includes char.code-round-trip | ok |
| 06 6.8 | Random code-point access may need a walk | R/strings.rs:107,133,161; S/ops.rs:2768 | ok |
| 06 6.8 | characters performs a single traversal | R/strings.rs:107,133,161; S/ops.rs:2768 | ok |
| 06 6.8 | 0.6.2 migrated library membership and prefix/suffix searches to builtins | git log v0.6.1..v0.6.2 --grep=#260: 50aa0adc4, 2b6787ed8, 870f28ed2 | ok |
| 06 6.9 | Formatted consumes {} slots from left to right | std/strings/format.ok:14,22,29 | ok |
| 06 6.9 | Other braces remain literal | std/strings/format.ok:14,22,29 | ok |
| 06 6.9 | Slot/value mismatch throws InvalidFormat | std/strings/format.ok:14,22,29 | ok |
| 06 6.9 | Variadic string tail converts each supplied value to text | std/strings/format.ok:14,22,29 | ok |
| 06 6.9 | Wrapped collapses whitespace | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 | Wrapped keeps words whole, including over-width words | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 | Indented leaves whitespace-only lines unprefixed | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 | Indented preserves line endings | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 | Dedented removes common indentation | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 | Shortened retains whole-word prefix | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 | Layout widths count scalar values | R/native/misc.rs:198,233,254; std/text/layout.ok:80,113,133 | ok |
| 06 6.9 RU | RU must distinguish a nonblank line from a merely nonempty one | std/text/layout.ok:80; R/native/misc.rs:198 | text fixed |
| 06 6.10 | Normalization does not decompose sharp s; case folding is a different Unicode algorithm | R/native/value.rs:21; E/06-slug.ok | text fixed |
| 06 6.10 | Slug explicitly replaces sharp s | E/06-slug.ok; R/native/unicode.rs:1; R/native/value.rs:21 | ok |
| 06 6.10 | Slug removes nonspacing marks | E/06-slug.ok; R/native/unicode.rs:1; R/native/value.rs:21 | ok |
| 06 6.10 | Slug retains ASCII letters and digits | E/06-slug.ok; R/native/unicode.rs:1; R/native/value.rs:21 | ok |
| 06 6.10 | Slug filters empty split fields before joining | E/06-slug.ok; R/native/unicode.rs:1; R/native/value.rs:21 | ok |
| 06 6.10 | A Japanese title with no Latin decomposition gives empty slug | E/06-slug.ok; R/native/unicode.rs:1; R/native/value.rs:21 | ok |
| 06 6.11 | Importable pattern module is regex/pattern | std/regex/pattern.ok:1; no std/regex.ok | text fixed |
| 06 6.11 | Named regex group can be read as text | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Named regex group can be parsed as int | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Nonparticipating capture throws UnmatchedRegexCapture | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Regex.found searches input | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Regex.first finds leftmost match | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Regex.all returns nonoverlapping matches | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Regex.parts retains empty parts | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Regex.replaced uses literal replacement | std/regex/match.ok:41,110,212; std/regex/pattern.ok:130,136,142,164,172 | ok |
| 06 6.11 | Regex compilation is lazy | S/host/native_regex.rs:518; R/regex_dialect.rs:194,709 | ok |
| 06 6.11 | Regex remembers a successful program or typed compile failure | S/host/native_regex.rs:518; R/regex_dialect.rs:194,709 | ok |
| 06 6.11 | Regex diagnostic positions count code points from zero | S/host/native_regex.rs:518; R/regex_dialect.rs:194,709 | ok |
| 06 6.11 | Pattern length bound is 4096 scalars | R/regex_dialect.rs:13,14,16,17; S/host/native_regex.rs:375 | ok |
| 06 6.11 | Nesting bound is 256 groups | R/regex_dialect.rs:13,14,16,17; S/host/native_regex.rs:375 | ok |
| 06 6.11 | Capture bound is 1024 | R/regex_dialect.rs:13,14,16,17; S/host/native_regex.rs:375 | ok |
| 06 6.11 | NFA bound is 16384 states | R/regex_dialect.rs:13,14,16,17; S/host/native_regex.rs:375 | ok |
| 06 6.11 | Bounded NFA has linear search cost for fixed pattern | R/regex_dialect.rs:13,14,16,17; S/host/native_regex.rs:375 | ok |
| 06 6.11 | Dialect supports literals and classes | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Dialect supports groups and alternation | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Dialect supports quantifiers | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Dialect has no backreferences | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Dialect has no lookaround | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Dialect has no recursive subpatterns | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Unicode regex tables are pinned to 17.0.0 | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Unicode general-category classes are supported | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Unicode Script classes are supported | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Uppercase P negates Unicode class | R/regex_dialect.rs:248,403,481,545; R/regex_dialect/unicode.rs:9 | ok |
| 06 6.11 | Regex conditionals are not part of the supported dialect | R/regex_dialect.rs:403 | ok |
| 06 6.11 | String default-case Unicode data and regex property data are version 17.0.0 | R/regex_dialect/unicode.rs:9; R/native/unicode.rs:1; S/ops.rs:2746; rustc metadata probe asserting char::UNICODE_VERSION == (17,0,0): exit 0 | ok |
| 06 6.11 | Unicode Letter class matches runs of letters, rather than defining entire words in every script | R/regex_dialect/unicode.rs:9; R/native/unicode.rs:1 | text fixed |
| 07 7.2 | Early self can expose an object while a field remains unbound | C/lowering/body/mod.rs:1705,1844 | text fixed |
| 07 7.2 | Maybe represents optional value | C/analysis/registry.rs:1020; S/failures.rs:3873 | ok |
| 07 7.2 | Presence distinguishes none and missing | C/analysis/registry.rs:1020; S/failures.rs:3873 | ok |
| 07 7.2 | Thrown errors propagate to named typed handler | C/analysis/registry.rs:1020; S/failures.rs:3873 | ok |
| 07 7.2 | An expected error is still a value; it does not masquerade as a successful returned result | C/analysis/check/stmt.rs:595; C/analysis/registry.rs:2142 | text fixed |
| 07 7.3 | Maybe is available without import | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Maybe.some holds one value | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Maybe.none holds no value | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Else fallback is lazy | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Match extracts named payload | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Compact and block cases may mix | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Variant match must be exhaustive | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | try? returns some on success | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | try? returns none for thrown error | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | try! converts thrown error to panic | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1112,169; C/analysis/check/expr.rs:1196 | ok |
| 07 7.3 | Nesting is composition and try? constructs Maybe; they are not two further unwrapping operators | C/analysis/check/variants.rs:1112; C/analysis/check/expr.rs:1196 | text fixed |
| 07 7.3 | No implicit wrapping of a payload into Maybe | C/analysis/registry.rs:3554; C/analysis/check/variants.rs:1030 | ok |
| 07 7.3 | Nested Maybe preserves both levels | C/analysis/registry.rs:3554; C/analysis/check/variants.rs:1030 | ok |
| 07 7.3 | Maybe has no get action | C/analysis/registry.rs:3554; C/analysis/check/variants.rs:1030 | ok |
| 07 7.3 | Maybe has no implicit unwrap assignment | C/analysis/registry.rs:3554; C/analysis/check/variants.rs:1030 | ok |
| 07 7.3 | try? creates a Maybe rather than being an extraction operator | C/analysis/check/expr.rs:1196; C/analysis/check/variants.rs:1112; removed maybe-exits figure linked try? in the wrong direction | text fixed |
| 07 7.4 | The listed searches return Maybe; this is not a universal no-sentinel guarantee for all std APIs | R/strings.rs:31; C/analysis/check/builtin.rs:176; std/unicode/character.ok:19 | text fixed |
| 07 7.4 | Array index_of returns Maybe int | C/analysis/check/builtin.rs:176; C/analysis/check/collections.rs:500; C/analysis/check/expr.rs:1702 | ok |
| 07 7.4 | Functional find returns first matching item as Maybe | C/analysis/check/builtin.rs:176; C/analysis/check/collections.rs:500; C/analysis/check/expr.rs:1702 | ok |
| 07 7.4 | Index miss without fallback fails | C/analysis/check/builtin.rs:176; C/analysis/check/collections.rs:500; C/analysis/check/expr.rs:1702 | ok |
| 07 7.4 | Index fallback runs only on miss | C/analysis/check/builtin.rs:176; C/analysis/check/collections.rs:500; C/analysis/check/expr.rs:1702 | ok |
| 07 7.4 | Map has tests key membership | C/analysis/check/builtin.rs:176; C/analysis/check/collections.rs:500; C/analysis/check/expr.rs:1702 | ok |
| 07 7.4 | Environment optional reader returns Maybe | std/os/environment.ok:124,301; std/db/row.ok:326; C/analysis/check/collections.rs:215 | ok |
| 07 7.4 | Database NULL reader returns Maybe.none | std/os/environment.ok:124,301; std/db/row.ok:326; C/analysis/check/collections.rs:215 | ok |
| 07 7.4 | for await asks async next returning Maybe | std/os/environment.ok:124,301; std/db/row.ok:326; C/analysis/check/collections.rs:215 | ok |
| 07 7.4 | Maybe.none ends async iteration | std/os/environment.ok:124,301; std/db/row.ok:326; C/analysis/check/collections.rs:215 | ok |
| 07 7.4 | Bare none constructor can take expected element type | C/analysis/check/variants.rs:56 | ok |
| 07 7.4 | Unconstrained none constructor requires explicit type argument | C/analysis/check/variants.rs:56 | ok |
| 07 7.5 | Fallback must match payload type | C/analysis/check/variants.rs:1112; probe fallback-type: check exit 1, Fallback must be int, got string | ok |
| 07 7.5 | Quoted fallback type diagnostic matches binary | C/analysis/check/variants.rs:1112; probe fallback-type: check exit 1, Fallback must be int, got string | ok |
| 07 7.5 | Fallback evaluates only on absent path | C/analysis/check/variants.rs:1112; probe fallback-type: check exit 1, Fallback must be int, got string | ok |
| 07 7.5 | Immediate fallback may be value expression | C/syntax/parser/expr.rs:74,89; docs/map/decisions.md:55 | ok |
| 07 7.5 | Immediate fallback may throw | C/syntax/parser/expr.rs:74,89; docs/map/decisions.md:55 | ok |
| 07 7.5 | Immediate fallback may panic | C/syntax/parser/expr.rs:74,89; docs/map/decisions.md:55 | ok |
| 07 7.5 | Bare return/next/last cannot immediately follow else | C/syntax/parser/expr.rs:74,89; docs/map/decisions.md:55 | ok |
| 07 7.5 | Fallback chain associates to the right | C/syntax/parser/expr.rs:45; C/analysis/check/stmt.rs:551 | ok |
| 07 7.5 | Confirm fallback is lazy | C/syntax/parser/expr.rs:45; C/analysis/check/stmt.rs:551 | ok |
| 07 7.6 | Maybe equality is structural when payload comparable | C/analysis/check/variants.rs:903; S/ops.rs:1215; C/analysis/check/builtin.rs:176 | ok |
| 07 7.6 | Explicit none comparison checks only case tag | C/analysis/check/variants.rs:903; S/ops.rs:1215; C/analysis/check/builtin.rs:176 | ok |
| 07 7.6 | Bare case inference is symmetric in comparison | C/analysis/check/variants.rs:903; S/ops.rs:1215; C/analysis/check/builtin.rs:176 | ok |
| 07 7.6 | Array contains/index_of use the same equality | C/analysis/check/variants.rs:903; S/ops.rs:1215; C/analysis/check/builtin.rs:176 | ok |
| 07 7.6 | Maybe may be an object field | C/analysis/check/variants.rs:903; S/ops.rs:1215; C/analysis/check/builtin.rs:176 | ok |
| 07 7.6 | Byte is allowed inside a variant key although not as a direct map key | C/analysis/registry.rs:619,642; probes variant-byte-key and maybe-byte-key: check exit 0 | text fixed |
| 07 7.6 | Maybe int is a valid key type | C/analysis/registry.rs:642; S/ops.rs:450 | ok |
| 07 7.6 | Variant keys sort first by declared case, then payload | C/analysis/registry.rs:642; S/ops.rs:450 | ok |
| 07 7.6 | Maybe array is not a key type | C/analysis/registry.rs:642; S/ops.rs:450 | ok |
| 07 7.6 | Wrapping a borrowed resource in Maybe does not automatically take ownership | S/failures.rs:2248; docs/map/ownership.md | text fixed |
| 07 7.7 | Presence has some, none and missing | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1030,1130 | ok |
| 07 7.7 | Presence cannot use Maybe else fallback | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1030,1130 | ok |
| 07 7.7 | Presence.fold combines both absences into Maybe.none | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1030,1130 | ok |
| 07 7.7 | Maybe.as_presence preserves some/none and never creates missing | C/analysis/registry.rs:1020; C/analysis/check/variants.rs:1030,1130 | ok |
| 07 7.7 | Patch applied maps some to replacement value | E/07-presence.ok; C/analysis/check/variants.rs:683 | ok |
| 07 7.7 | Patch applied maps none to empty string | E/07-presence.ok; C/analysis/check/variants.rs:683 | ok |
| 07 7.7 | Patch applied maps missing to previous value | E/07-presence.ok; C/analysis/check/variants.rs:683 | ok |
| 07 7.7 | Omitting a Presence case is a compile error | E/07-presence.ok; C/analysis/check/variants.rs:683 | ok |
| 07 7.8 | Unset environment variable yields none | std/os/environment.ok:301,340; std/config/source.ok (optional readers) | ok |
| 07 7.8 | Valid environment integer yields some | std/os/environment.ok:301,340; std/config/source.ok (optional readers) | ok |
| 07 7.8 | Malformed environment integer throws InvalidEnvironmentValue | std/os/environment.ok:301,340; std/config/source.ok (optional readers) | ok |
| 07 7.8 | Malformed setting throws MalformedSetting | std/os/environment.ok:301,340; std/config/source.ok (optional readers) | ok |
| 07 7.8 | JSON maybe combines absent and null | std/json.ok:346,354,802,1065; std/db/row.ok:326; std/db/value.ok (DbText) | ok |
| 07 7.8 | JSON presence distinguishes missing and none | std/json.ok:346,354,802,1065; std/db/row.ok:326; std/db/value.ok (DbText) | ok |
| 07 7.8 | Wrong JSON kind throws JsonError.wrong_kind | std/json.ok:346,354,802,1065; std/db/row.ok:326; std/db/value.ok (DbText) | ok |
| 07 7.8 | DbText with Maybe.none binds SQL NULL | std/json.ok:346,354,802,1065; std/db/row.ok:326; std/db/value.ok (DbText) | ok |
| 07 7.8 | Nullable DB text reads NULL as Maybe.none | std/json.ok:346,354,802,1065; std/db/row.ok:326; std/db/value.ok (DbText) | ok |
| 07 7.9 | port defaults to 8080 | E/07-settings.ok:36; C/analysis/check/expr.rs:1196 | ok |
| 07 7.9 | Missing certificate selects plain HTTP | E/07-settings.ok:37; C/analysis/check/expr.rs:1196 | ok |
| 07 7.9 | Missing workers count throws with setting name | E/07-settings.ok:38; C/analysis/check/expr.rs:1196 | ok |
| 07 7.9 | Malformed numeric setting throws SettingError.malformed | E/07-settings.ok:24; C/analysis/check/expr.rs:1196 | ok |
| 07 7.10 | Cache find uses Maybe V rather than a sentinel | E/07-cache.ok; C/analysis/registry.rs:605,682 | ok |
| 07 7.10 | Cache accepts a zero or empty value as a hit | E/07-cache.ok; C/analysis/registry.rs:605,682 | ok |
| 07 7.10 | Cache key parameter enforces map key requirements | E/07-cache.ok; C/analysis/registry.rs:605,682 | ok |
| 07 7.10 | Cache array key specialization is refused | E/07-cache.ok; C/analysis/registry.rs:605,682 | ok |
| 07 7.10 | looked_up is successor while find does not update counters | E/07-cache.ok; C/analysis/registry.rs:605,682 | ok |
| 07 7.11 | Null object is ordinary role implementation | C/analysis/registry.rs:3044; std/logging.ok (silent role implementation) | ok |
| 07 7.11 | Sentinel avoidance is API design, not a ban on representing -1 or empty string | C/analysis/registry.rs:3044; std/logging.ok (silent role implementation) | ok |
| 07 7.14 | Maybe has no map action | C/analysis/check/variants.rs:1030; C/syntax/parser/expr.rs:74 | ok |
| 07 7.14 | Maybe has no and_then action | C/analysis/check/variants.rs:1030; C/syntax/parser/expr.rs:74 | ok |
| 07 7.14 | Maybe has no filter action | C/analysis/check/variants.rs:1030; C/syntax/parser/expr.rs:74 | ok |
| 07 7.14 | An if expression in fallback can contain control flow; only the immediate bare exit is refused | C/syntax/parser/expr.rs:74; docs/map/decisions.md:55 | text fixed |
| 08 intro | Arrays, maps and ranges are built-in collection forms | C/analysis/ty.rs:40; C/analysis/check/expr.rs:337; std/collections/list.ok:85,117; std/collections/views.ok:1 | ok |
| 08 intro | Lists, sets, deques, heaps and lazy views are library objects | C/analysis/ty.rs:40; C/analysis/check/expr.rs:337; std/collections/list.ok:85,117; std/collections/views.ok:1 | ok |
| 08 8.1 | Array notation is @T | C/syntax/parser/types.rs:34; C/analysis/check/expr.rs:1490; S/ops.rs:1850 | ok |
| 08 8.1 | An array is ordered and homogeneous | C/syntax/parser/types.rs:34; C/analysis/check/expr.rs:1490; S/ops.rs:1850 | ok |
| 08 8.1 | Array indexing starts at zero | C/syntax/parser/types.rs:34; C/analysis/check/expr.rs:1490; S/ops.rs:1850 | ok |
| 08 8.1 | Updates leave the receiver unchanged | C/syntax/parser/types.rs:34; C/analysis/check/expr.rs:1490; S/ops.rs:1850 | ok |
| 08 8.1 | size returns count | C/analysis/check/builtin.rs:176 | ok |
| 08 8.1 | first reads first element | C/analysis/check/builtin.rs:188 | ok |
| 08 8.1 | last reads last element | C/analysis/check/builtin.rs:191 | ok |
| 08 8.1 | slice takes start and exclusive end | C/analysis/check/builtin.rs:180 | ok |
| 08 8.1 | join takes a string separator on string arrays | C/analysis/check/builtin.rs:184 | ok |
| 08 8.1 | item and bracket indexing read an element | C/analysis/check/builtin.rs:185 | ok |
| 08 8.1 | ordering returns the same array element type | C/analysis/check/builtin.rs:200 | ok |
| 08 8.1 | contains returns bool | C/analysis/check/builtin.rs:202 | ok |
| 08 8.1 | index_of returns Maybe int | C/analysis/check/builtin.rs:202 | ok |
| 08 8.1 | reversed returns an array | C/analysis/check/builtin.rs:211 | ok |
| 08 8.1 | take returns an array prefix | C/analysis/check/builtin.rs:212 | ok |
| 08 8.1 | drop returns the remainder | C/analysis/check/builtin.rs:213 | ok |
| 08 8.1 | replaced returns an array with one changed element | C/analysis/check/builtin.rs:214 | ok |
| 08 8.1 | removed_at returns an array without one element | C/analysis/check/builtin.rs:217 | ok |
| 08 8.1 | contains uses language equality | C/lowering/body/builtins.rs:73; S/ops.rs:1040 | ok |
| 08 8.1 | index_of uses language equality | C/lowering/body/builtins.rs:73; S/ops.rs:1040 | ok |
| 08 8.1 | Ordinary value objects are found by fields | C/lowering/body/builtins.rs:73; S/ops.rs:1040 | ok |
| 08 8.1 | take clamps an oversized nonnegative count | C/lowering/body/builtins.rs:184; S/ops.rs:568 | ok |
| 08 8.1 | drop clamps an oversized nonnegative count | C/lowering/body/builtins.rs:184; S/ops.rs:568 | ok |
| 08 8.1 | Negative take count fails | C/lowering/body/builtins.rs:184; S/ops.rs:568 | ok |
| 08 8.1 | Negative drop count fails | C/lowering/body/builtins.rs:184; S/ops.rs:568 | ok |
| 08 8.1 | slice does not clamp bounds | C/lowering/body/builtins.rs:184; S/ops.rs:568 | ok |
| 08 8.1 | Replaced index must exist | S/ops.rs:944,984; C/analysis/check/builtin.rs:809 | ok |
| 08 8.1 | Removed index must exist | S/ops.rs:944,984; C/analysis/check/builtin.rs:809 | ok |
| 08 8.1 | Replacement value uses the declared element boundary | S/ops.rs:944,984; C/analysis/check/builtin.rs:809 | ok |
| 08 8.1 | Ranges expand inside array literals | C/analysis/check/expr.rs:1524; S/ops.rs:1696,1756 | ok |
| 08 8.1 | Exclusive range omits end | C/analysis/check/expr.rs:1524; S/ops.rs:1696,1756 | ok |
| 08 8.1 | Inclusive range includes end | C/analysis/check/expr.rs:1524; S/ops.rs:1696,1756 | ok |
| 08 8.1 | Range bounds are int | C/analysis/check/expr.rs:1524; S/ops.rs:1696,1756 | ok |
| 08 8.1 | Descending range fails | C/analysis/check/expr.rs:1524; S/ops.rs:1696,1756 | ok |
| 08 8.1 | ordering loads standard Comparing | C/analysis/check/builtin.rs:882,890 | ok |
| 08 8.1 | Missing Comparing import has the quoted diagnostic | C/analysis/check/builtin.rs:882,890 | ok |
| 08 8.1 typed identity | Declared array boundaries fix the element type | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | Empty slice retains its array type | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | Empty map keys retain the key type | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | Untyped empty literals accept an expected type | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | Nested never types unify using neighbouring evidence | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | Neighbour evidence works in either order | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | Two incompatible concrete element types still fail | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 typed identity | All-empty nesting needs a declared boundary | C/analysis/ty.rs:186; C/analysis/check/expr.rs:2113; C/lowering/body/calls.rs:43 | ok |
| 08 8.1 equality | Array equality checks length | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Array equality checks ordered elements deeply | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Map equality checks keys and values | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Range equality checks bounds and inclusive flag | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Ordinary object equality checks type and fields | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Role-bearing collections are not comparable | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | contains rejects noncomparable elements | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | index_of rejects noncomparable elements | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Array subtraction rejects noncomparable elements | S/ops.rs:1040,1100,1169,1215; C/analysis/check/comparable.rs:58 | ok |
| 08 8.1 equality | Object equality excludes once caches | S/ops.rs:1215 | text fixed |
| 08 8.2 | map accepts arrays | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | filter accepts ranges | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | reduce accepts maps | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Functional operations accept Iterating objects | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Arrow blocks declare iteration bindings | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Map map binds key and value | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Map filter binds key and value | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Map reduce binds accumulator, key and value | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | map produces an array | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | filter on an array produces an array | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | filter on a map produces a map | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Functional operations are eager | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Traversal preserves source order | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | A failing block stops traversal | C/analysis/check/collections.rs:78,429,464; C/lowering/body/collections.rs:1125,1158 | ok |
| 08 8.2 | Functional blocks read enclosing names | C/analysis/check/collections.rs:386; C/analysis/check/stmt.rs:41; std/collections/views.ok:1 | ok |
| 08 8.2 | Functional blocks are not storable action values | C/analysis/check/collections.rs:386; C/analysis/check/stmt.rs:41; std/collections/views.ok:1 | ok |
| 08 8.2 | Lazy views are in collections/views | C/analysis/check/collections.rs:386; C/analysis/check/stmt.rs:41; std/collections/views.ok:1 | ok |
| 08 8.2 | last is forbidden directly inside a functional block | C/analysis/check/collections.rs:386; C/analysis/check/stmt.rs:41; std/collections/views.ok:1 | ok |
| 08 8.2 | reduce does not short circuit | C/analysis/check/collections.rs:386; C/analysis/check/stmt.rs:41; std/collections/views.ok:1 | ok |
| 08 8.2 | any stops at the first true predicate | C/analysis/check/collections.rs:500 | ok |
| 08 8.2 | all stops at the first false predicate | C/analysis/check/collections.rs:500 | ok |
| 08 8.2 | find returns Maybe of the first match | C/analysis/check/collections.rs:500 | ok |
| 08 8.3 | Map notation is %K:V | C/syntax/parser/expr.rs:928; C/analysis/check/expr.rs:1630 | ok |
| 08 8.3 | Map literal keys are expressions | C/syntax/parser/expr.rs:928; C/analysis/check/expr.rs:1630 | ok |
| 08 8.3 | Bare apple is a variable lookup rather than implicit text | C/syntax/parser/expr.rs:928; C/analysis/check/expr.rs:1630 | ok |
| 08 8.3 | Direct byte map keys are excluded | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | Direct any map keys are excluded | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | Rational keys use their exact normalized value | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | Every case payload must be keyable | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | An array payload disqualifies the entire variant | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | A value object key may contain recursively keyable objects | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | A destroy disqualifies an object key | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | Caps disqualify an object key | C/analysis/registry.rs:591,619,642,850; S/ops.rs:450 | ok |
| 08 8.3 | Variant key components include byte | C/analysis/registry.rs:619 | text fixed |
| 08 8.3 | Map keys are sorted | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | Object key order follows declaration field order | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | Variant key order starts with declaration case order | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | Payload keys break same-case ties | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | keys returns a sorted array | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | values follows sorted-key order | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | Map traversal is independent of insertion and hashing | S/ops.rs:295,326,504; S/ops.rs:2103 | ok |
| 08 8.3 | Statically computable duplicate literal keys are rejected | C/analysis/check/expr.rs:1689; S/ops.rs:1953,2220; C/lowering/body/mod.rs:1 | ok |
| 08 8.3 | Runtime duplicate literal keys are rejected | C/analysis/check/expr.rs:1689; S/ops.rs:1953,2220; C/lowering/body/mod.rs:1 | ok |
| 08 8.3 | Map literal key and value expressions run once left to right | C/analysis/check/expr.rs:1689; S/ops.rs:1953,2220; C/lowering/body/mod.rs:1 | ok |
| 08 8.3 | Runtime duplicates report Duplicate key in map literal | C/analysis/check/expr.rs:1689; S/ops.rs:1953,2220; C/lowering/body/mod.rs:1 | ok |
| 08 8.3 | Map + replaces an existing entry | C/analysis/check/expr.rs:1689; S/ops.rs:1953,2220; C/lowering/body/mod.rs:1 | ok |
| 08 8.3 | Missing lookup fails without fallback | C/analysis/check/expr.rs:1702; C/syntax/parser/expr.rs:89; C/analysis/check/builtin.rs:207 | ok |
| 08 8.3 | Lookup fallback may throw | C/analysis/check/expr.rs:1702; C/syntax/parser/expr.rs:89; C/analysis/check/builtin.rs:207 | ok |
| 08 8.3 | Index fallback may throw | C/analysis/check/expr.rs:1702; C/syntax/parser/expr.rs:89; C/analysis/check/builtin.rs:207 | ok |
| 08 8.3 | has asks for membership without reading a value | C/analysis/check/expr.rs:1702; C/syntax/parser/expr.rs:89; C/analysis/check/builtin.rs:207 | ok |
| 08 8.3 | Map type parameters acquire a key constraint | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | The key constraint propagates through generic wrappers | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | KeyedSet uses map key order | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | KeyedFrequencies uses map keys | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | OrderedSet supports comparable array elements | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | Frequencies supports comparable array elements | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | Equality-based set membership searches linearly | C/analysis/registry.rs:682; std/collections/set.ok:68,93,98,119,138; std/collections/frequencies.ok:1 | ok |
| 08 8.3 | Rational map keys date to 0.4.2 | git log v0.4.1..v0.4.2: 81cd2ef01 rat is a map key type | ok |
| 08 8.3 | Variant map keys date to 0.7.9 | git log v0.7.8..v0.7.9: e060d66e8 Variants whose payloads are keys are map keys | ok |
| 08 8.4 | Ranges can be stored and passed | C/syntax/parser/expr.rs:220; C/analysis/check/expr.rs:644; S/ops.rs:1756 | ok |
| 08 8.4 | Ranges can be compared | C/syntax/parser/expr.rs:220; C/analysis/check/expr.rs:644; S/ops.rs:1756 | ok |
| 08 8.4 | Ranges are functional-operation sources | C/syntax/parser/expr.rs:220; C/analysis/check/expr.rs:644; S/ops.rs:1756 | ok |
| 08 8.4 | Chained ranges are refused | C/syntax/parser/expr.rs:220; C/analysis/check/expr.rs:644; S/ops.rs:1756 | ok |
| 08 8.4 | Descending ranges fail instead of becoming empty | C/syntax/parser/expr.rs:220; C/analysis/check/expr.rs:644; S/ops.rs:1756 | ok |
| 08 8.5 | List prefix shares the old list in constant time | std/collections/list.ok:85,117; std/collections/deque.ok:32; std/collections/heap.ok:34 | ok |
| 08 8.5 | Deque versions share structure | std/collections/list.ok:85,117; std/collections/deque.ok:32; std/collections/heap.ok:34 | ok |
| 08 8.5 | Heap versions share structure | std/collections/list.ok:85,117; std/collections/deque.ok:32; std/collections/heap.ok:34 | ok |
| 08 8.5 | Scalar locals cannot be rebound | C/analysis/check/stmt.rs:337,385; C/analysis/registry.rs:2929 | ok |
| 08 8.5 | Collection locals cannot be rebound | C/analysis/check/stmt.rs:337,385; C/analysis/registry.rs:2929 | ok |
| 08 8.5 | Rebinding requires successor-capable object type | C/analysis/check/stmt.rs:337,385; C/analysis/registry.rs:2929 | ok |
| 08 8.5 | Cell is barred from async actions | C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 08 8.5 | Cell is barred from ordinary object fields | C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 08 8.5 | Cell is an explicit mutable container for synchronous locals | std/cell.ok:1; std/async/atomic.ok:1 | text fixed |
| 08 8.5 | Array + concatenates | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Array - removes every element equal to an element of the right array | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Array - preserves remaining order | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Map + adds and replaces | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Map - removes right-side keys regardless of values | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Removing an absent map key changes nothing | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Collection + and - work in module constants | S/ops.rs:1978,2000; C/analysis/check/consts.rs:300,331 | ok |
| 08 8.5 | Rebuilding every prefix with map visits all prior elements and is quadratic | C/lowering/body/collections.rs:1125,1158; E/08-collections.ok:1 | ok |
| 08 8.6 | for accepts arrays and ranges | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | for accepts Iterating objects nominally | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | A map is iterated via keys or values | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | Cursor exposes available, item and successor | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | Cursor successor leaves the prior cursor usable | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | available false means exhaustion | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | Batching returns arrays | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | An empty batch ends the source | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | Batch iteration binds individual items | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | Batching takes priority when both iteration roles are implemented | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.6 | Functional operations accept Batching sources | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,154,164 | ok |
| 08 8.7 | Oversized take returns the whole array | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | Oversized drop returns an empty array | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | Slice start above end fails | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | Negative indexing uses its supplied fallback | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | Empty first fails | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | Empty last fails | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | Collection bounds errors are not typed errors | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.7 | try? cannot turn a bounds bug into none | C/lowering/body/builtins.rs:184; S/ops.rs:568,944,984; S/failures.rs:3873 | ok |
| 08 8.8 | ordering sorts ascending | S/intrinsics.rs:989,1023,1040,1105,1138 | ok |
| 08 8.8 | Sorting is stable | S/intrinsics.rs:989,1023,1040,1105,1138 | ok |
| 08 8.8 | Equal comparisons retain input order | S/intrinsics.rs:989,1023,1040,1105,1138 | ok |
| 08 8.8 | String sort follows code point order | S/intrinsics.rs:989,1023,1040,1105,1138 | ok |
| 08 8.8 | A comparison failure stops the sort | S/intrinsics.rs:989,1023,1040,1105,1138 | ok |
| 08 8.8 | A failed sort does not change the receiver | S/intrinsics.rs:989,1023,1040,1105,1138 | ok |
| 08 8.8 | Builtin ordering has no descending flag or key parameter | C/analysis/check/builtin.rs:200; std/collections/ordering.ok:99,105 | text fixed |
| 08 8.8 | Library SortedBy supplies a key function | C/analysis/check/builtin.rs:200; std/collections/ordering.ok:99,105 | text fixed |
| 08 8.8 | Stable successive sorts compose least-significant key first | E/08-sorting.ok:1; S/intrinsics.rs:1040; C/lowering/body/builtins.rs:150 | ok |
| 08 8.8 | Reversal reverses ties as well as the order | E/08-sorting.ok:1; S/intrinsics.rs:1040; C/lowering/body/builtins.rs:150 | ok |
| 08 8.8 | A descending comparator can preserve stable ties | E/08-sorting.ok:1; S/intrinsics.rs:1040; C/lowering/body/builtins.rs:150 | ok |
| 08 8.9 | The word counter replaces one map entry per reduce step | E/08-words.ok:1; S/ops.rs:2103; C/analysis/check/expr.rs:1630 | ok |
| 08 8.9 | Its empty map needs a key/value type | E/08-words.ok:1; S/ops.rs:2103; C/analysis/check/expr.rs:1630 | ok |
| 08 8.9 | Its keys print and before the independently of input order | E/08-words.ok:1; S/ops.rs:2103; C/analysis/check/expr.rs:1630 | ok |
| 08 8.10 | Grouping appends sales to arrays in arrival order | E/08-report.ok:1; S/ops.rs:295,2103 | ok |
| 08 8.10 | City lookup uses question mark for a missing city | E/08-report.ok:1; S/ops.rs:295,2103 | ok |
| 08 8.10 | Bucket equality uses city and month | E/08-report.ok:1; S/ops.rs:295,2103 | ok |
| 08 8.10 | Bucket map ordering compares city before month | E/08-report.ok:1; S/ops.rs:295,2103 | ok |
| 08 8.10 | Question mark sorts before Lima and Oslo | E/08-report.ok:1; S/ops.rs:295,2103 | ok |
| 08 8.10 | The shown aggregate reports survive shuffling sales | E/08-report.ok:1; S/ops.rs:295,2103 | ok |
| 08 8.11 | Deque first returns an element | std/collections/deque.ok:88,112,118,124,322 | text fixed |
| 08 8.11 | Deque tail and suffix return new deques | std/collections/deque.ok:88,112,118,124,322 | text fixed |
| 08 8.11 | End updates are amortized O(1) along a linear version chain | std/collections/deque.ok:88,112,118,124,322 | text fixed |
| 08 8.11 | OrderedSet traversal preserves insertion order | std/collections/set.ok:50,68,98,119,138; std/collections/heap.ok:65,76 | ok |
| 08 8.11 | KeyedSet traversal follows key order | std/collections/set.ok:50,68,98,119,138; std/collections/heap.ok:65,76 | ok |
| 08 8.11 | Heap top returns its least element | std/collections/set.ok:50,68,98,119,138; std/collections/heap.ok:65,76 | ok |
| 08 8.11 | Heap addition creates a new version | std/collections/set.ok:50,68,98,119,138; std/collections/heap.ok:65,76 | ok |
| 08 8.11 | Old heap versions retain their original top | std/collections/set.ok:50,68,98,119,138; std/collections/heap.ok:65,76 | ok |
| 08 8.11 | Frequencies preserves first occurrence order | std/collections/frequencies.ok:1; std/collections/ordering.ok:49; std/collections/views.ok:1 | ok |
| 08 8.11 | Sorted offers binary search projections | std/collections/frequencies.ok:1; std/collections/ordering.ok:49; std/collections/views.ok:1 | ok |
| 08 8.11 | Lazy views include Mapped, Filtered and Chunked | std/collections/frequencies.ok:1; std/collections/ordering.ok:49; std/collections/views.ok:1 | ok |
| 08 8.11 | A Set addition result may be iterated through runtime-checked role narrowing | C/analysis/check/collections.rs:25; std/collections/set.ok:50,68; probe set-after-add: check exit 0 | text fixed |
| 08 8.12–8.13 | The comparison table describes Okkama map order as sorted | S/ops.rs:2103; C/lowering/body/collections.rs:1125,1158; C/analysis/check/builtin.rs:890 | ok |
| 08 8.12–8.13 | The comparison table describes Okkama functional operations as eager | S/ops.rs:2103; C/lowering/body/collections.rs:1125,1158; C/analysis/check/builtin.rs:890 | ok |
| 08 8.12–8.13 | The limits repeat the required Comparing import | S/ops.rs:2103; C/lowering/body/collections.rs:1125,1158; C/analysis/check/builtin.rs:890 | ok |
| 09 intro | if and match are conditionals | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | for and loop are loop forms | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | next, last and return are exits | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | There is a postfix condition | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | while has no source construct | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | do has no source construct | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | There is no goto or labelled break | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | Compound assignment is rejected | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 intro | Increment and decrement are rejected | C/syntax/parser/stmt.rs:63; C/syntax/token.rs:189; C/syntax/parser/expr.rs:823,848 | ok |
| 09 9.1 | The last block expression supplies its value | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | Tail semicolons are optional | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | Formatter preserves the optional tail terminator | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | if can produce a value | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | match can produce a value | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | loop can produce a value | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | try can produce a value | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | A bare block is a statement | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.1 | A bare block cannot initialize a let | C/syntax/parser/stmt.rs:63; C/analysis/check/expr.rs:932; C/syntax/format.rs:1407 | ok |
| 09 9.2 | let may infer its type | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | let may declare its type | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | A scope cannot declare the same name twice | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | A child scope may shadow an outer name | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | Closing a child scope restores the outer name | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | Ordinary scalar rebinding is refused | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | reduce can accumulate a replacement value | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | An eligible object local can be rebound to its successor | C/analysis/check/stmt.rs:224; C/analysis/check/mod.rs:752; C/analysis/check/stmt.rs:337 | ok |
| 09 9.2 | Cell is an explicit mutable container for synchronous locals | std/cell.ok:1; std/async/atomic.ok:1 | text fixed |
| 09 9.3 | else has the precedence shown in the table | C/syntax/parser/expr.rs:10 | ok |
| 09 9.3 | boolean or has the precedence shown in the table | C/syntax/parser/expr.rs:11 | ok |
| 09 9.3 | boolean and has the precedence shown in the table | C/syntax/parser/expr.rs:12 | ok |
| 09 9.3 | stream write has the precedence shown in the table | C/syntax/parser/expr.rs:13 | ok |
| 09 9.3 | equality has the precedence shown in the table | C/syntax/parser/expr.rs:14 | ok |
| 09 9.3 | range has the precedence shown in the table | C/syntax/parser/expr.rs:15 | ok |
| 09 9.3 | ordering has the precedence shown in the table | C/syntax/parser/expr.rs:16 | ok |
| 09 9.3 | bitwise or has the precedence shown in the table | C/syntax/parser/expr.rs:17 | ok |
| 09 9.3 | bitwise xor has the precedence shown in the table | C/syntax/parser/expr.rs:18 | ok |
| 09 9.3 | bitwise and has the precedence shown in the table | C/syntax/parser/expr.rs:19 | ok |
| 09 9.3 | shifts has the precedence shown in the table | C/syntax/parser/expr.rs:20 | ok |
| 09 9.3 | addition/subtraction has the precedence shown in the table | C/syntax/parser/expr.rs:21 | ok |
| 09 9.3 | multiplication/division/remainder has the precedence shown in the table | C/syntax/parser/expr.rs:22 | ok |
| 09 9.3 | unary operators has the precedence shown in the table | C/syntax/parser/expr.rs:23 | ok |
| 09 9.3 | postfix forms has the precedence shown in the table | C/syntax/parser/expr.rs:24 | ok |
| 09 9.3 | Builtin scalar ordering uses matching categories | C/analysis/check/expr.rs:507,644,678; C/analysis/check/mod.rs:914 | text fixed |
| 09 9.3 | User-defined operators promise no implicit RHS conversion | A-F4; C/analysis/check/expr.rs:714,726; probe operator-boundaries: check exit 0 | finding |
| 09 9.3 | Boolean operators require bool | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | Conditions require bool | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | Equality does not implicitly mix numeric categories | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | A scalar and range cannot compare | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | Mixed numeric ordering is refused | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | String addition does not accept an int | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | Integer division returns exact rat | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | Power is an action, not a double-star operator | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | User arithmetic requires declared operator roles | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.3 | User ordering requires declared Comparing | C/analysis/check/expr.rs:575,587,624,644; C/analysis/check/stmt.rs:470 | ok |
| 09 9.4 if | if requires braces in the block form | C/syntax/parser/expr.rs:1083; C/analysis/check/expr.rs:802,932 | ok |
| 09 9.4 if | Value if requires an else | C/syntax/parser/expr.rs:1083; C/analysis/check/expr.rs:802,932 | ok |
| 09 9.4 if | Value if branches must join to one type | C/syntax/parser/expr.rs:1083; C/analysis/check/expr.rs:802,932 | ok |
| 09 9.4 if | else if chains are accepted as value expressions | C/syntax/parser/expr.rs:1083; C/analysis/check/expr.rs:802,932 | ok |
| 09 9.4 compact if | Compact if builds the ordinary block AST | C/syntax/parser/expr.rs:1116,1150 | ok |
| 09 9.4 compact if | Compact if requires both branches | C/syntax/parser/expr.rs:1116,1150 | ok |
| 09 9.4 compact if | Compact branch is one expression | C/syntax/parser/expr.rs:1116,1150 | ok |
| 09 9.4 compact if | Compact and block branches cannot be mixed | C/syntax/parser/expr.rs:1116,1150 | ok |
| 09 9.4 compact if | An else colon belongs to the nearest conditional | C/syntax/parser/expr.rs:1116,1150 | ok |
| 09 9.4 compact if | Fallback in a compact branch needs parentheses | C/syntax/parser/expr.rs:1116,1150 | ok |
| 09 9.4 match | A value pattern uses equality | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | A case can list several values | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | No match fall-through occurs | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | else receives the remainder | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | An int versus range case is a type mismatch | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | A guard is checked after its pattern | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | A false guard continues matching | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | A guard requires bool | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | A guard cannot await | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | A guarded case does not establish exhaustiveness | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | True and false exhaust bool | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 match | Value-match branches must join to one type | C/analysis/check/variants.rs:169,314,499,683; C/syntax/parser/stmt.rs:465 | ok |
| 09 9.4 compact match | Compact match requires equal branch types only when its value is used | C/syntax/parser/stmt.rs:534; C/analysis/check/variants.rs:169; probe match-statement-types: check exit 0 | text fixed |
| 09 9.4 compact match | Compact and block cases may mix | C/syntax/parser/stmt.rs:465,534; C/analysis/check/variants.rs:169; C/syntax/parser/expr.rs:823 | ok |
| 09 9.4 compact match | case underscore matches remaining values | C/syntax/parser/stmt.rs:465,534; C/analysis/check/variants.rs:169; C/syntax/parser/expr.rs:823 | ok |
| 09 9.4 compact match | Match subject is evaluated once | C/syntax/parser/stmt.rs:465,534; C/analysis/check/variants.rs:169; C/syntax/parser/expr.rs:823 | ok |
| 09 9.4 compact match | Only the chosen branch runs | C/syntax/parser/stmt.rs:465,534; C/analysis/check/variants.rs:169; C/syntax/parser/expr.rs:823 | ok |
| 09 9.4 compact match | Pattern binding exists only in its branch | C/syntax/parser/stmt.rs:465,534; C/analysis/check/variants.rs:169; C/syntax/parser/expr.rs:823 | ok |
| 09 9.4 compact match | Removed question-question choice gets a targeted syntax error | C/syntax/parser/stmt.rs:465,534; C/analysis/check/variants.rs:169; C/syntax/parser/expr.rs:823 | ok |
| 09 9.4 compact match | bool string conversion spells true and false | C/lowering/body/calls.rs:448; R/float.rs:113 | ok |
| 09 9.4 | Old question-question choices were removed in 0.6.0 | git log v0.5.8..v0.6.0: 6f9aa66b5 match gets compact cases; question-question selection removed | ok |
| 09 9.4 | Bool string conversion changed to true/false in 0.4.1 | git log v0.4.0..v0.4.1: cf24e1653 and b7245e02e bool.string true/false | ok |
| 09 9.5 for | for accepts arrays | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | for accepts ranges | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | for accepts Iterating | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | for accepts Batching | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | Map traversal uses keys or values in key order | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | A string must expose characters to be a loop source | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | for has exactly one item binding | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 for | An index loop uses an integer range | C/analysis/check/collections.rs:78,154,164,313; C/syntax/parser/stmt.rs:398 | ok |
| 09 9.5 loop | loop repeats its body | C/analysis/check/expr.rs:949; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2260 | ok |
| 09 9.5 loop | last value supplies the loop result | C/analysis/check/expr.rs:949; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2260 | ok |
| 09 9.5 loop | Loop iterations have fresh scopes | C/analysis/check/expr.rs:949; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2260 | ok |
| 09 9.5 loop | Loop body tails are discarded | C/analysis/check/expr.rs:949; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2260 | ok |
| 09 9.5 loop | A bare last cannot supply a loop value | C/analysis/check/expr.rs:949; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2260 | ok |
| 09 9.5 loop | Only an exit through last must carry the loop value; infinite loops and returns need no last | C/analysis/check/expr.rs:949; C/analysis/check/stmt.rs:490 | text fixed |
| 09 9.5 exits | next starts the next iteration | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | last exits the nearest loop | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | next accepts postfix if | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | last accepts postfix if | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | last value if evaluates the condition before its value | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | Expression statements accept postfix if | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | return accepts postfix if | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | throw accepts postfix if | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | Bare return if differs from returning an if expression | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | Loop labels are not supported | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | next outside loops is rejected statically | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 exits | last directly in a functional block is rejected statically | C/syntax/parser/stmt.rs:153,209; C/analysis/check/stmt.rs:578,643,717; C/lowering/body/mod.rs:2255 | ok |
| 09 9.5 budget | A step budget checks action entries and loop iterations | S/budget.rs:460,463; S/interp.rs:791; S/jit.rs:2325 | ok |
| 09 9.5 budget | max-steps can stop an unbounded loop | S/budget.rs:460,463; S/interp.rs:791; S/jit.rs:2325 | ok |
| 09 9.6 | Return exits the enclosing action at any block depth | C/analysis/check/stmt.rs:490; C/analysis/check/collections.rs:386 | ok |
| 09 9.6 | Functional-block return is nonlocal to the enclosing action | C/analysis/check/stmt.rs:490; C/analysis/check/collections.rs:386 | ok |
| 09 9.7 | Receiver precedes arguments | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Written arguments run left to right | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Named argument evaluation follows written order | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Omitted defaults follow supplied arguments in declaration order | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Each supplied argument is evaluated once | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Ordinary binary operands run left then right | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Boolean and can skip its right operand | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Boolean or can skip its right operand | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | if evaluates one condition and one selected branch | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | match evaluates one subject and one selected branch | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Fallback is lazy | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.7 | Postfix last if tests before evaluating its returned value | C/lowering/body/calls.rs:89,245; C/analysis/check/call.rs:578; C/lowering/body/matching.rs:119,199 | ok |
| 09 9.8 | The calculator folds its token stream with reduce | E/09-rpn.ok:1; C/analysis/check/expr.rs:1490 | ok |
| 09 9.8 | The initial empty stack needs an int element boundary | E/09-rpn.ok:1; C/analysis/check/expr.rs:1490 | ok |
| 09 9.8 | The stack appends number or result by array concatenation | E/09-rpn.ok:1; C/analysis/check/expr.rs:1490 | ok |
| 09 9.8 | Insufficient operands throw Bad.underflow | E/09-rpn.ok:1; C/analysis/check/expr.rs:1490 | ok |
| 09 9.8 | InvalidInteger is translated to Bad.token | E/09-rpn.ok:1; C/analysis/check/expr.rs:1490 | ok |
| 09 9.8 | Leftover stack entries use a separate error case | E/09-rpn.ok:1; C/analysis/check/expr.rs:1490 | ok |
| 09 9.9 | Search exits its loop from the empty-window or found condition | E/09-search.ok:1; R/integer.rs:93; R/rat.rs:253 | ok |
| 09 9.9 | Window transitions rebind a successor | E/09-search.ok:1; R/integer.rs:93; R/rat.rs:253 | ok |
| 09 9.9 | Integer midpoint addition cannot wrap | E/09-search.ok:1; R/integer.rs:93; R/rat.rs:253 | ok |
| 09 9.9 | Integer midpoint division is rational then explicitly truncated | E/09-search.ok:1; R/integer.rs:93; R/rat.rs:253 | ok |
| 09 9.9 | The root search uses an exact 10^40-scale bound | E/09-search.ok:1; R/integer.rs:93; R/rat.rs:253 | ok |
| 09 9.9 | Bracket groups the yes/no invariant in one value | E/09-search.ok:1; R/integer.rs:93; R/rat.rs:253 | ok |
| 09 9.10–9.12 | The Okkama comparison rows use last and next | C/syntax/parser/stmt.rs:63; C/syntax/parser/expr.rs:823,848; C/analysis/check/expr.rs:214 | ok |
| 09 9.10–9.12 | Unsupported while has the quoted replacement diagnostic | C/syntax/parser/stmt.rs:63; C/syntax/parser/expr.rs:823,848; C/analysis/check/expr.rs:214 | ok |
| 09 9.10–9.12 | Compound assignment has the quoted successor/reduce diagnostic | C/syntax/parser/stmt.rs:63; C/syntax/parser/expr.rs:823,848; C/analysis/check/expr.rs:214 | ok |
| 09 9.10–9.12 | Undefined break suggests last | C/syntax/parser/stmt.rs:63; C/syntax/parser/expr.rs:823,848; C/analysis/check/expr.rs:214 | ok |
| 09 9.10–9.12 | One for binding is repeated as the chapter limit | C/syntax/parser/stmt.rs:63; C/syntax/parser/expr.rs:823,848; C/analysis/check/expr.rs:214 | ok |
| 10 intro–10.1 | Expected errors are thrown values | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 intro–10.1 | Typed catch handles expected errors | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 intro–10.1 | Explicit panic is uncatchable | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 intro–10.1 | Bare confirm failure is uncatchable | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 intro–10.1 | Runtime bugs are uncatchable | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 intro–10.1 | Budget stops are uncatchable | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 intro–10.1 | Cancellation is represented by Cancelled | C/analysis/check/stmt.rs:595; S/failures.rs:3833,3873; S/budget.rs:43 | ok |
| 10 10.1 | Awaited cancellation can be handled inside the program | S/failures.rs:3833; S/tasks.rs:1685 | text fixed |
| 10 10.1 | An awaiting caller can handle Cancelled, in addition to scheduler handling | S/failures.rs:3833; S/tasks.rs:1685 | text fixed |
| 10 10.2 | Java catch Exception handles checked exceptions and RuntimeException, but not Error | Stable language facts; EN/RU table and surrounding comparison read in full | text fixed |
| 10 10.2 | Rust directly discarded Result is warned about, rather than forced to be consumed | Stable language facts; EN/RU table and surrounding comparison read in full | text fixed |
| 10 10.3 | A policy callback handles an outcome without retaining a failed-operation resumption context | E/10-policy.ok:1; C/analysis/check/expr.rs:1362 | text fixed |
| 10 10.3 | Okkama typed handlers terminate the failed operation rather than resume its instruction | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1362 | ok |
| 10 10.3 | There are no named catch handlers | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1362 | ok |
| 10 10.4 | panic takes a string message | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Failed bare confirm is a runtime bug | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Index errors bypass typed catch | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Slice errors bypass typed catch | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Zero division bypasses typed catch | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Zero modulo bypasses typed catch | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Failed role narrowing bypasses typed catch | C/analysis/check/expr.rs:150; C/analysis/check/stmt.rs:551; S/failures.rs:3873 | ok |
| 10 10.4 | Program failure unwinds owning scopes | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Reached defers run during unwinding | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Owned resources are destroyed during unwinding | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Failure report goes to stderr | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Uncaught failure exits 1 | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Runtime errors use RuntimeError prefix | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Explicit panics use Panic prefix | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Reports name source location and call stack | S/failures.rs:2248,2917,3552; R/failure.rs:102; Q/main.rs:440 | ok |
| 10 10.4 | Out-of-bounds array indexing reports Array index out of bounds | S/ops.rs:1820; R/integer.rs:51; R/failure.rs:102 | ok |
| 10 10.4 | Zero integer modulo reports Modulo by zero | S/ops.rs:1820; R/integer.rs:51; R/failure.rs:102 | ok |
| 10 10.4 stubs | Ellipsis is a standalone statement | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub statements are accepted in constructors | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub statements are accepted in destroy | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub statements are accepted in main | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub statements are accepted in anonymous actions | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub statements are accepted in tests | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub statements are accepted in fakes | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | A stub is not a value or call argument | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | defer requires a block rather than a stub statement | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Compact choice branches cannot be a stub statement | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Stub semicolon is optional before the closing brace | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | A stub before a following statement needs a terminator | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | A stub path diverges | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | A diverging stub path requires no dummy result | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Other paths still undergo result checking | C/syntax/parser/stmt.rs:128; C/analysis/check/stmt.rs:578,643,717; C/analysis/check/stmt.rs:578 | ok |
| 10 10.4 stubs | Launch warns before main about every included stub | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Warnings include imported-module stubs | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Warnings include unreachable stubs | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Test launch includes test and fake stubs | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Warnings list imports before importers | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Warnings preserve line order within a file | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Warning text names file and line | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Reaching a stub panics with its warning text | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.4 stubs | Unreached stubs do not otherwise alter exit status | S/lib.rs:582,596,732; C/analysis/registry.rs:465; E/10-stub.ok:1 | ok |
| 10 10.5 | Error enum uses is Error | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1977,2138; C/analysis/check/variants.rs:683 | ok |
| 10 10.5 | An enum cannot declare a different role | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1977,2138; C/analysis/check/variants.rs:683 | ok |
| 10 10.5 | Error enums cannot be generic | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1977,2138; C/analysis/check/variants.rs:683 | ok |
| 10 10.5 | Error enums are variant enums even without payloads | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1977,2138; C/analysis/check/variants.rs:683 | ok |
| 10 10.5 | Error-enum matches must be exhaustive | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1977,2138; C/analysis/check/variants.rs:683 | ok |
| 10 10.5 | Error payload accepts string | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload accepts int | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload accepts byte | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload accepts float | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload accepts rat | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload accepts bool | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload accepts recursively valid enum | C/analysis/registry.rs:2138,2142 | ok |
| 10 10.5 | Error payload refuses object | C/analysis/registry.rs:2142,2169 | ok |
| 10 10.5 | Error payload refuses role | C/analysis/registry.rs:2142,2169 | ok |
| 10 10.5 | Error payload refuses collection | C/analysis/registry.rs:2142,2169 | ok |
| 10 10.5 | Error payload refuses char | C/analysis/registry.rs:2142,2169 | ok |
| 10 10.5 | Error payload refuses action | C/analysis/registry.rs:2142,2169 | ok |
| 10 10.5 | Error payload refuses any | C/analysis/registry.rs:2142,2169 | ok |
| 10 10.5 | Error text spells enum and case | C/lowering/body/adapters.rs:453; S/failures.rs:3446,3552 | ok |
| 10 10.5 | Error text prints nested error payloads recursively | C/lowering/body/adapters.rs:453; S/failures.rs:3446,3552 | ok |
| 10 10.5 | Error text quotes and escapes string payloads | C/lowering/body/adapters.rs:453; S/failures.rs:3446,3552 | ok |
| 10 10.5 | Error bool text is true or false | C/lowering/body/adapters.rs:453; S/failures.rs:3446,3552 | ok |
| 10 10.5 | Uncaught report starts with error text | C/lowering/body/adapters.rs:453; S/failures.rs:3446,3552 | ok |
| 10 10.5 | Built-in Error contract requires public text returning string | C/analysis/registry.rs:1050,3087; S/failures.rs:3833 | ok |
| 10 10.5 | Error enums implement Error | C/analysis/registry.rs:1050,3087; S/failures.rs:3833 | ok |
| 10 10.5 | NativeFailure implements Error | C/analysis/registry.rs:1050,3087; S/failures.rs:3833 | ok |
| 10 10.5 | Cancelled implements Error | C/analysis/registry.rs:1050,3087; S/failures.rs:3833 | ok |
| 10 10.5 | User objects cannot implement Error | C/analysis/registry.rs:1050,3087; S/failures.rs:3833 | ok |
| 10 10.5 | The forbidden object diagnostic suggests an error enum | C/analysis/registry.rs:1050,3087; S/failures.rs:3833 | ok |
| 10 10.6 | throw accepts an error enum | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | throw accepts an Error reference | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | throw accepts NativeFailure | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Bare throw is lexical to a catch | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Calling an action from catch does not grant bare rethrow | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Bare rethrow reuses original carrier and origin | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Throw is diverging | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Throwing catch branches need no result value | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Maybe fallback can throw | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Index fallback can throw | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Map fallback can throw | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Fallback throw is lazy | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | Fallback panic is allowed | C/analysis/check/stmt.rs:595,628; C/lowering/body/matching.rs:1036; S/failures.rs:2604 | ok |
| 10 10.6 | The accepted throw inputs include Cancelled | C/analysis/check/stmt.rs:595 | text fixed |
| 10 10.6 | Index and map else-throw parsing was added in 0.7.3 | git log v0.7.2..v0.7.3: f22ff1588 index or key fallback may throw | ok |
| 10 10.7 | try may be used as a value | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | try may stand as a statement | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | try requires at least one catch clause | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Catch names an Error-guaranteeing type | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Catch can name multiple types | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | A multi-type binding is Error-typed | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | A case catch binds payloads positionally | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | A catch underscore discards a field | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | An unmatched case proceeds to the next clause | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Catch patterns are one level deep | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Catch patterns accept names and underscore only | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Nested catch patterns get the quoted binding diagnostic | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Literal catch payload patterns are refused | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Clauses are tried in source order | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | The first matching clause wins | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Unmatched failures keep their value and origin | C/syntax/parser/stmt.rs:312; C/analysis/check/expr.rs:1095,1362; S/failures.rs:3833 | ok |
| 10 10.7 | Try and catch bodies have separate scopes | C/analysis/check/expr.rs:1362; C/analysis/check/mod.rs:752; C/lowering/body/matching.rs:1036; S/failures.rs:2917 | ok |
| 10 10.7 | A try local is not visible in catch | C/analysis/check/expr.rs:1362; C/analysis/check/mod.rs:752; C/lowering/body/matching.rs:1036; S/failures.rs:2917 | ok |
| 10 10.7 | A catch binding is local to its clause | C/analysis/check/expr.rs:1362; C/analysis/check/mod.rs:752; C/lowering/body/matching.rs:1036; S/failures.rs:2917 | ok |
| 10 10.7 | Try cleanup runs before entering catch | C/analysis/check/expr.rs:1362; C/analysis/check/mod.rs:752; C/lowering/body/matching.rs:1036; S/failures.rs:2917 | ok |
| 10 10.7 | Cleanup failures attach rather than replacing the primary | C/analysis/check/expr.rs:1362; C/analysis/check/mod.rs:752; C/lowering/body/matching.rs:1036; S/failures.rs:2917 | ok |
| 10 10.7 | An untyped catch-all is rejected | C/syntax/parser/stmt.rs:312,333,374; S/failures.rs:3873 | ok |
| 10 10.7 | catch Error does not catch bugs or budgets | C/syntax/parser/stmt.rs:312,333,374; S/failures.rs:3873 | ok |
| 10 10.7 | finally is rejected | C/syntax/parser/stmt.rs:312,333,374; S/failures.rs:3873 | ok |
| 10 10.7 | defer supplies unconditional block cleanup | C/syntax/parser/stmt.rs:312,333,374; S/failures.rs:3873 | ok |
| 10 10.7 | Catch guards are rejected | C/syntax/parser/stmt.rs:312,333,374; S/failures.rs:3873 | ok |
| 10 10.8 | A nested error payload is program-readable | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | A raised error in catch retains the handled error as a diagnostic cause | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Diagnostic cause keeps origin and stack | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Cause retention survives await | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | The program cannot read the diagnostic cause chain | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Uncaught report prints Caused by | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Normal catch completion leaves no unrelated later cause | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Bare throw creates no new carrier | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Cleanup failure becomes a secondary | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.8 | Secondary failure does not hide the primary | C/analysis/registry.rs:2142; S/failures.rs:2604,3552; C/lowering/body/matching.rs:1246 | ok |
| 10 10.9 | The three confirm forms have different reports, not three failure channels | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299 | text fixed |
| 10 10.9 | Bare confirm reports RuntimeError confirm failed | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Confirm else throw raises its given typed error | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Confirm else panic uses its explicit message | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Number int validates nonempty nonminus source | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Top-level confirm else belongs to confirm | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Fallback within a confirm condition needs parentheses | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Confirm requires bool | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Confirm cannot be disabled | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Confirm condition is evaluated once | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:2299; std/strings/parse.ok:30; C/syntax/parser/stmt.rs:275 | ok |
| 10 10.9 | Confirm else after an index was corrected in 0.5.6 | git log v0.5.5..v0.5.6: ab2d69d86 top-level confirm else belongs to confirm | ok |
| 10 10.10 | try? returns Maybe of the successful value | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try? uses none on a typed error | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try? refuses a void operand | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try? refuses successor results | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try! keeps a successful result type | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try! converts an expected error to panic | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try! panic starts Unexpected error | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try! location is the prefix expression | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | Diverging branches do not erase other successful types | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | An all-diverging try? takes its type from an expected Maybe boundary | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | An all-diverging try? can take its type from fallback | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | Without a successful type or hint try? asks for a boundary | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | Code after catching a diverging operand remains reachable | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try? does not catch panics | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | try? does not catch runtime errors | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.10 | Both prefixes perform ordinary try cleanup | C/analysis/check/expr.rs:1196,1218,1231,1247,1285 | ok |
| 10 10.11 | NativeFailure exposes domain | S/host/native_origin.rs:59; S/host/mod.rs:571; C/analysis/registry.rs:1020; C/analysis/registry.rs:439,1072 | ok |
| 10 10.11 | NativeFailure exposes stable code | S/host/native_origin.rs:59; S/host/mod.rs:571; C/analysis/registry.rs:1020; C/analysis/registry.rs:439,1072 | ok |
| 10 10.11 | NativeFailure exposes canonical operation | S/host/native_origin.rs:59; S/host/mod.rs:571; C/analysis/registry.rs:1020; C/analysis/registry.rs:439,1072 | ok |
| 10 10.11 | NativeFailure exposes diagnostic message | S/host/native_origin.rs:59; S/host/mod.rs:571; C/analysis/registry.rs:1020; C/analysis/registry.rs:439,1072 | ok |
| 10 10.11 | Host errno is not the portable error category | S/host/native_origin.rs:59; S/host/mod.rs:571; C/analysis/registry.rs:1020; C/analysis/registry.rs:439,1072 | ok |
| 10 10.11 | A provider Trap/InvalidState outside NativeFailure ends as a runtime error | S/host/native_origin.rs:97–109 | ok |
| 10 10.11 | NativeFailure message may contain localized OS text | S/host/native_fs.rs:94,115 | text fixed |
| 10 10.11 | Crypto invalid_input becomes InvalidCryptoInput.because | std/crypto/error.ok:19,42,44,48 | ok |
| 10 10.11 | Crypto permission_denied becomes AuthenticationFailed.failed | std/crypto/error.ok:19,42,44,48 | ok |
| 10 10.11 | Other host crypto failures become CryptoUnavailable | std/crypto/error.ok:19,42,44,48 | ok |
| 10 10.11 | Crypto API callers use module error vocabulary | std/crypto/error.ok:19,42,44,48 | ok |
| 10 10.12 | File access translates host not_found to FileError.not_found | std/fs/file.ok:1; E/10-config.ok:1 | ok |
| 10 10.12 | The settings loader maps missing files to ConfigError.missing | std/fs/file.ok:1; E/10-config.ok:1 | ok |
| 10 10.12 | Other file failures map to ConfigError.unreadable | std/fs/file.ok:1; E/10-config.ok:1 | ok |
| 10 10.12 | The caller handles only ConfigError | std/fs/file.ok:1; E/10-config.ok:1 | ok |
| 10 10.12 | Case catch precedes the catch for the rest of FileError | std/fs/file.ok:1; E/10-config.ok:1 | ok |
| 10 10.13 | CLI exposes max-steps | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | CLI exposes max-memory | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | CLI exposes max-output | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | CLI exposes timeout | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | Budget reports identify exhausted resource | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | Timeout uses Execution interrupted | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | Budget termination exits 1 | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | Budget termination bypasses catch | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | Budget termination does not spend budget on destroy | S/budget.rs:43,47,51,53; Q/main.rs:423; S/failures.rs:2917 | ok |
| 10 10.13 | Step accounting uses entries and backedges, not every instruction | S/budget.rs:460,463; S/interp.rs:791; S/jit.rs:2325 | text fixed |
| 10 10.13 | Long sorts poll the execution budget | S/intrinsics.rs:1023; okkama-rs/crates/okkama-native/src/ops.rs:408,415; Q/main.rs:423 | ok |
| 10 10.13 | PBKDF2 polls between rounds | S/intrinsics.rs:1023; okkama-rs/crates/okkama-native/src/ops.rs:408,415; Q/main.rs:423 | ok |
| 10 10.13 | An opaque blocking native cannot be interrupted internally | S/intrinsics.rs:1023; okkama-rs/crates/okkama-native/src/ops.rs:408,415; Q/main.rs:423 | ok |
| 10 10.13 | Timeout watchdog hard-stops after an extra second | S/intrinsics.rs:1023; okkama-rs/crates/okkama-native/src/ops.rs:408,415; Q/main.rs:423 | ok |
| 10 10.14 | Await preserves expected error type and value | S/tasks.rs:1456,1685,1702; S/failures.rs:3833 | ok |
| 10 10.14 | Await preserves the failure origin | S/tasks.rs:1456,1685,1702; S/failures.rs:3833 | ok |
| 10 10.14 | An unobserved spawned failure fails the overall run | S/tasks.rs:1456,1685,1702; S/failures.rs:3833 | ok |
| 10 10.14 | Cancelled implements Error and may be caught | S/tasks.rs:1456,1685,1702; S/failures.rs:3833 | ok |
| 10 10.14 | Structured cancellation awaits cleanup before resumption | S/tasks.rs:1456,1685,1702; S/failures.rs:3833 | ok |
| 10 10.15 | Uncaught error unwinds cleanup | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | Uncaught error exits 1 | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | Uncaught report prints error type and text | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | Report includes original throw location | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | Report includes call stack | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | Each cause carries its own location and stack | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | Successful main supplies an exit status from 0 through 255 | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.15 | An out-of-range main result reports the exact runtime error | S/failures.rs:3552; R/failure.rs:102; Q/stack_map.rs:1 | ok |
| 10 10.16 | InvalidInteger is a parser error type | std/strings/parse.ok:258,261,264,270; std/crypto/error.ok:19; S/host/native_origin.rs:59 | ok |
| 10 10.16 | Crypto vocabulary distinguishes invalid input and authentication | std/strings/parse.ok:258,261,264,270; std/crypto/error.ok:19; S/host/native_origin.rs:59 | ok |
| 10 10.16 | Host message is not a stable branch discriminator | std/strings/parse.ok:258,261,264,270; std/crypto/error.ok:19; S/host/native_origin.rs:59 | ok |
| 10 10.17 | test.throws expects the specified error type | C/syntax/parser/expr.rs:540; S/lib.rs:732; S/test_report.rs:68 | ok |
| 10 10.17 | test.throws fails if no such error is thrown | C/syntax/parser/expr.rs:540; S/lib.rs:732; S/test_report.rs:68 | ok |
| 10 10.17 | A test can inspect payloads with an ordinary catch pattern | C/syntax/parser/expr.rs:540; S/lib.rs:732; S/test_report.rs:68 | ok |
| 10 10.17 | Panic fails the current test | C/syntax/parser/expr.rs:540; S/lib.rs:732; S/test_report.rs:68 | ok |
| 10 10.17 | Runtime error fails the current test | C/syntax/parser/expr.rs:540; S/lib.rs:732; S/test_report.rs:68 | ok |
| 10 10.17 | The test runner can continue with later tests | C/syntax/parser/expr.rs:540; S/lib.rs:732; S/test_report.rs:68 | ok |
| 10 10.18–10.19 | Actions do not declare checked throws lists | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.18–10.19 | Compiler does not require handling every thrown error | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.18–10.19 | There is no catch for all failure categories | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.18–10.19 | Error payloads cannot carry resources | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.18–10.19 | Nested catch decomposition requires a match | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.18–10.19 | Diagnostic cause chain is unavailable to program code | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.18–10.19 | Shared handler logic can be an ordinary action | C/syntax/parser/decl.rs:505; C/analysis/check/stmt.rs:595; S/failures.rs:3873 | ok |
| 10 10.19 | Portable branching avoids platform-specific error numbers | S/host/native_origin.rs:59 | text fixed |
| 12 intro | Only main is a module-level action | C/syntax/parser/decl.rs:118,240,505; E/12-objects.ok:1 | ok |
| 12 intro | There is no static method syntax | C/syntax/parser/decl.rs:118,240,505; E/12-objects.ok:1 | ok |
| 12 intro | There is no class inheritance | C/syntax/parser/decl.rs:118,240,505; E/12-objects.ok:1 | ok |
| 12 intro | The opening Cash has three immutable fields | C/syntax/parser/decl.rs:118,240,505; E/12-objects.ok:1 | ok |
| 12 intro | Cash exposes actions rather than field access | C/syntax/parser/decl.rs:118,240,505; E/12-objects.ok:1 | ok |
| 12 intro | Bag has empty and variadic constructors | C/syntax/parser/decl.rs:118,240,505; E/12-objects.ok:1 | ok |
| 12 intro | Objects are not the only place behaviour can appear; anonymous actions and main also contain code | C/syntax/parser/expr.rs:951; C/syntax/parser/decl.rs:118,505 | text fixed |
| 12 12.1 | Object headers can include type parameters and does roles but no constructor arguments | C/syntax/parser/decl.rs:232,251 | text fixed |
| 12 12.1 | Object names start uppercase | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Duplicate module object names are rejected | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Object bodies accept has fields | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Object bodies accept constructors | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | An object requires at least one constructor | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Actions may be public or hidden | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | An object has at most one destroy | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Object bodies accept caps | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Object bodies accept tests | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | Member order does not affect declaration lookup | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.1 | No extends, super, protected or static members exist | C/syntax/parser/decl.rs:232,312; C/analysis/registry.rs:1190,2798 | ok |
| 12 12.2 | has declares a field | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | A field may have a default | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | Grouped field names share their declared type | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | A field type can be inferred from its initializer | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | Field inference does not use constructor assignments | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | A field without type and initializer is rejected | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | An all-empty initializer needs an explicit type | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | Field inference does not widen to any | C/syntax/parser/decl.rs:393; C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730 | ok |
| 12 12.2 | External field reading is refused | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | Another instance of the same type does not gain private field access | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | Field assignment outside construction is refused | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | Inside an object bare names can read its fields | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | self.field can read the receiver field | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | A parameter may shadow the bare field name | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | A local may shadow the bare field name | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | self.field resolves a shadowed field | C/analysis/check/expr.rs:1954; C/analysis/check/stmt.rs:144,337; C/analysis/check/call.rs:778 | ok |
| 12 12.2 | Field defaults run per construction | C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730; C/lowering/body/mod.rs:1003 | ok |
| 12 12.2 | Field defaults run before constructor body | C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730; C/lowering/body/mod.rs:1003 | ok |
| 12 12.2 | Defaults use declaration scope | C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730; C/lowering/body/mod.rs:1003 | ok |
| 12 12.2 | Defaults cannot see caller locals | C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730; C/lowering/body/mod.rs:1003 | ok |
| 12 12.2 | Defaults cannot read other fields of the object being built | C/analysis/check/mod.rs:199,330; C/analysis/registry.rs:2730; C/lowering/body/mod.rs:1003 | ok |
| 12 12.3 | No constructor is generated from fields | C/analysis/registry.rs:2798; C/syntax/parser/decl.rs:420; C/analysis/check/stmt.rs:144,305 | ok |
| 12 12.3 | A fieldless object also declares a constructor | C/analysis/registry.rs:2798; C/syntax/parser/decl.rs:420; C/analysis/check/stmt.rs:144,305 | ok |
| 12 12.3 | Full constructors bind fields by bare or self-qualified assignment | C/analysis/registry.rs:2798; C/syntax/parser/decl.rs:420; C/analysis/check/stmt.rs:144,305 | ok |
| 12 12.3 | Constructor nested blocks may bind fields | C/analysis/registry.rs:2798; C/syntax/parser/decl.rs:420; C/analysis/check/stmt.rs:144,305 | ok |
| 12 12.3 | A repeated field binding replaces the prior binding | C/analysis/registry.rs:2798; C/syntax/parser/decl.rs:420; C/analysis/check/stmt.rs:144,305 | ok |
| 12 12.3 | After construction ordinary field bindings are fixed | C/analysis/registry.rs:2798; C/syntax/parser/decl.rs:420; C/analysis/check/stmt.rs:144,305 | ok |
| 12 12.3 | Constructor statements exclude direct return and once let | C/analysis/check/stmt.rs:506,820 | text fixed |
| 12 12.3 | Certain missing fields are diagnosed statically and path-dependent omissions at run time | C/analysis/flow.rs:464; C/lowering/body/mod.rs:1611,1646 | text fixed |
| 12 12.3 | Constructor parameters may have defaults | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:578,1010 | ok |
| 12 12.3 | Constructor arguments may be positional | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:578,1010 | ok |
| 12 12.3 | Constructor arguments may be named | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:578,1010 | ok |
| 12 12.3 | Positional and named arguments cannot mix | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:578,1010 | ok |
| 12 12.3 | Positional constructor values bind parameters rather than field order | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:578,1010 | ok |
| 12 12.4 | Shorthand colon names must name fields | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Shorthand parameter name is its field name | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Shorthand parameter type is its field type | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Shorthand accepts named arguments only | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Shorthand rejects positional calls before execution | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Listed fields with defaults may be omitted | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2798 | ok |
| 12 12.4 | Unlisted fields cannot be supplied | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2798 | ok |
| 12 12.4 | Unlisted fields use defaults or body bindings | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2798 | ok |
| 12 12.4 | A bodyless shorthand must initialize required fields | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Shorthand with a body first binds its listed fields | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | A shorthand body may validate inputs | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.4 | Empty Marker constructor is the zero-field shorthand | C/syntax/parser/decl.rs:461; C/analysis/check/call.rs:1237,1292; C/analysis/registry.rs:2896 | ok |
| 12 12.5 | Constructors overload by parameter types and arity | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Shorthand field order determines parameter signature | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Parameter names alone do not distinguish constructors | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Full versus shorthand syntax does not distinguish signatures | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Conflicting constructors are rejected at declaration | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Ambiguous calls do not use declaration order | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | A full constructor may end in a variadic parameter | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Variadic constructor calls are positional | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Variadic tail is unpacked with ellipsis | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Fitting fixed constructor beats a variadic candidate | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | There is no this-style constructor chaining | C/analysis/check/call.rs:411,529,1010; C/analysis/registry.rs:2808 | ok |
| 12 12.5 | Constructors cannot share logic by calling their own hidden actions | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1844 | text fixed |
| 12 12.6 | A failed validation returns no completed object | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:1705,1844,3194; E/12-objects.ok:1 | text fixed |
| 12 12.6 | Successfully completed constructor invariants are not automatically rechecked on successor staging | C/analysis/check/stmt.rs:551; C/lowering/body/mod.rs:1705,1844,3194; E/12-objects.ok:1 | text fixed |
| 12 12.6 | Failed construction runs reached defers | C/lowering/body/mod.rs:1186; S/failures.rs:2917; std/config/ini.ok:270 | ok |
| 12 12.6 | Failed construction releases owned resources | C/lowering/body/mod.rs:1186; S/failures.rs:2917; std/config/ini.ok:270 | ok |
| 12 12.6 | Failed construction skips the unfinished object's destroy | C/lowering/body/mod.rs:1186; S/failures.rs:2917; std/config/ini.ok:270 | ok |
| 12 12.6 | ParsedIni construction stores source without parsing it | C/lowering/body/mod.rs:1186; S/failures.rs:2917; std/config/ini.ok:270 | ok |
| 12 12.6 | ParsedIni document performs parsing | C/lowering/body/mod.rs:1186; S/failures.rs:2917; std/config/ini.ok:270 | ok |
| 12 12.6 | Explicit ParsedIni limits are checked by the constructor | C/lowering/body/mod.rs:1186; S/failures.rs:2917; std/config/ini.ok:270 | ok |
| 12 12.7 | Own methods are called through self | C/analysis/check/call.rs:778,1558; C/analysis/registry.rs:3159 | ok |
| 12 12.7 | A hidden action is not public role implementation | C/analysis/check/call.rs:778,1558; C/analysis/registry.rs:3159 | ok |
| 12 12.7 | A constructor cannot be declared hidden | C/analysis/check/call.rs:778,1558; C/analysis/registry.rs:3159 | ok |
| 12 12.7 | Each action has its own hidden marker | C/analysis/check/call.rs:778,1558; C/analysis/registry.rs:3159 | ok |
| 12 12.7 | Bare calls need a declared callable rather than implicit self | C/analysis/check/call.rs:778 | text fixed |
| 12 12.8 declaration | A cap declares computed fields | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | Cap bodies read owner fields | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | Cap bodies have no self | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | Cap bodies cannot call owner methods through self | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | Owner double-colon acquires the cap | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | Cap fields are selected with double-colon | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | A cap has its own nominal type | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 declaration | A cap cannot be converted back to its owner | C/syntax/parser/decl.rs:715,749; C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1984 | ok |
| 12 12.8 beside owner | Caps may be declared at module level | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 beside owner | An external cap must name an owner from the same module | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 beside owner | External cap fields use Owner double-colon field | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 beside owner | Internal and external caps share a namespace | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 beside owner | Duplicate caps are refused | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 beside owner | Caps cannot extend imported objects | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 beside owner | A generic cap carries owner type arguments | C/analysis/registry.rs:1388,1402,1412,1708 | ok |
| 12 12.8 field bodies | Cap fields may use local bindings and control flow | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Cap fields may confirm and throw | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Nested anonymous actions do not restore cap self | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | A cap field cannot name another cap field | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Cap field bodies are synchronous | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Cap fields cannot await | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | A synchronous cap may return an explicitly constructed Future | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Caps cannot assign owner fields | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Caps cannot stage successors | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 field bodies | Caps may call methods on held collaborators | C/analysis/check/mod.rs:405; C/analysis/check/expr.rs:364,1779,1984; C/analysis/check/stmt.rs:144,158 | ok |
| 12 12.8 reads and ownership | Acquiring a cap evaluates owner expression once | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | Reading a cap field reevaluates its body | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | Cap field results are not memoized | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | Cap field errors are not memoized | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | A cap holds its complete owner | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | A cap can retain the owner's resources | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | Returning a fresh owner's cap transfers ownership | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | A cap of an already owned object borrows it | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 reads and ownership | A cap remains tied to its original object version | C/lowering/body/mod.rs:1601; C/analysis/check/expr.rs:1984; S/failures.rs:2551; E/12-cap-reads.ok:1 | ok |
| 12 12.8 limits | A cap cannot be boxed as any | C/analysis/registry.rs:3554; probe cap-any: check exit 1, Cannot initialize variable x of type any with O::V | text fixed |
| 12 12.8 limits | Typed boundaries preserve the exact cap type | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps have no equality | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps have no ordering | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps cannot key a map | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | An object containing a cap is not comparable | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | An array of cap-bearing objects is not comparable | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Comparison diagnostics walk the path to a cap | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps do not have constructors | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps do not have actions | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps do not have has fields | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps do not have nested caps | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps cannot be manually constructed | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | A cap does not convert to a role | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | A granted cap is not revoked | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 limits | Caps make no purity guarantee | C/analysis/registry.rs:3554; C/analysis/check/comparable.rs:78; C/syntax/parser/decl.rs:749 | ok |
| 12 12.8 standard caps | Head exposes HTTP status | std/http/message.ok:105; std/time/date.ok:68; std/regex/range.ok:36; std/time/duration.ok:60 | ok |
| 12 12.8 standard caps | Calendar exposes year | std/http/message.ok:105; std/time/date.ok:68; std/regex/range.ok:36; std/time/duration.ok:60 | ok |
| 12 12.8 standard caps | Bounds exposes start | std/http/message.ok:105; std/time/date.ok:68; std/regex/range.ok:36; std/time/duration.ok:60 | ok |
| 12 12.8 standard caps | Span exposes seconds | std/http/message.ok:105; std/time/date.ok:68; std/regex/range.ok:36; std/time/duration.ok:60 | ok |
| 12 12.8 standard caps | The std cap count is approximately 130 | grep -R -h -E '^[[:space:]]*cap [A-Z]' std --include='*.ok' count: 137; std/fs/file.ok:1; std/http/message.ok:1 | ok |
| 12 12.8 standard caps | File text remains an action | grep -R -h -E '^[[:space:]]*cap [A-Z]' std --include='*.ok' count: 137; std/fs/file.ok:1; std/http/message.ok:1 | ok |
| 12 12.8 standard caps | HTTP body reading remains an action | grep -R -h -E '^[[:space:]]*cap [A-Z]' std --include='*.ok' count: 137; std/fs/file.ok:1; std/http/message.ok:1 | ok |
| 12 12.9 | Ordinary objects compare structurally but runtime-backed state containers compare by identity | S/ops.rs:1169,1187,1215; C/analysis/check/comparable.rs:78 | text fixed |
| 12 12.9 | Object equality excludes once caches | S/ops.rs:1169,1187,1215; C/analysis/check/comparable.rs:78 | text fixed |
| 12 12.9 | Ordinary equality does not call user actions | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | Objects have identities for ownership | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | A successor has a new identity | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | No equals override changes structural equality | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | Role fields make ordinary objects noncomparable | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | The noncomparable-field rule is transitive | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | any fields make ordinary objects noncomparable | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | Cap fields make ordinary objects noncomparable | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | Value-object map keys compare fields | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | Array fields disqualify value-object keys | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | destroy disqualifies object keys | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.9 | Caps disqualify object keys | S/ops.rs:1040,1169; C/analysis/check/comparable.rs:58,78; C/analysis/registry.rs:850 | ok |
| 12 12.10 | Direct self action calls are forbidden in constructors | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Direct calls remain forbidden after all used fields were bound | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | A constructor may pass early self to a collaborator | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Indirect unfinished receiver calls must reject | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | A failed constructor leaves later receiver calls rejected | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Early self inside a functional block is supported | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Early self inside a nested block is supported | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Early self inside a conditional is supported | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Repeated early self uses share the object identity | C/analysis/check/call.rs:1558; C/lowering/body/mod.rs:1705,1844 | ok |
| 12 12.10 | Role calls must reject pending receivers before arguments | A-F2; C/lowering/body/calls.rs:288; release IR pending-role-args and pending-bound-args | finding |
| 12 12.10 | Bound-action calls must reject pending receivers before arguments | A-F2; C/lowering/body/calls.rs:288; release IR pending-role-args and pending-bound-args | finding |
| 12 12.11 | All constructor fields must be bound on successful completion | C/analysis/registry.rs:2798; C/lowering/body/mod.rs:2424; S/failures.rs:3873 | ok |
| 12 12.11 | Never-bound fields are compile-time errors | C/analysis/flow.rs:464; C/lowering/body/mod.rs:1611,1646; S/failures.rs:3873 | ok |
| 12 12.11 | Partially bound paths are checked on completion | C/analysis/flow.rs:464; C/lowering/body/mod.rs:1611,1646; S/failures.rs:3873 | ok |
| 12 12.11 | The missing-field runtime diagnostic names object and field | C/analysis/flow.rs:464; C/lowering/body/mod.rs:1611,1646; S/failures.rs:3873 | ok |
| 12 12.11 | Uninitialized-field failures are uncatchable | C/analysis/registry.rs:2798; C/lowering/body/mod.rs:2424; S/failures.rs:3873 | ok |
| 12 12.11 | Partial-construction resources close in reverse creation order, not binding order | S/failures.rs:2248 | text fixed |
| 12 12.11 | A temporary local closes on constructor-block unwind | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11 | A resource bound into a field outlives its nested block | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11 | Partial-construction field resources are released | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11 | The thrown error reaches catch after cleanup | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11 | The unfinished object's destroy is skipped | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11 | Complete resources held in fields still run their destroy | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11 | Escaped unfinished objects cannot receive ordinary actions | C/lowering/body/mod.rs:1186,1844; S/failures.rs:2917; E/12-partial.ok:1 | ok |
| 12 12.11–12.12 | An early-self object may exist without completing construction | C/lowering/body/mod.rs:1705,1844; E/12-order.ok:1 | text fixed |
| 12 12.11–12.12 | Successful construction establishes the Money and Line checks | C/lowering/body/mod.rs:1705,1844; E/12-order.ok:1 | text fixed |
| 12 12.11 | A Rust struct literal can supply unnamed fields through struct update | Stable language feature: Rust struct-update syntax; rustc --crate-type lib --cfg test --emit=metadata rust-struct-update-test-cfg.rs: exit 0 | text fixed |
| 12 12.11 | Java has no automatic constructor-failure resource release; manual cleanup remains possible | Stable language feature: Java does not automatically release arbitrary constructor-owned resources on a thrown exception | text fixed |
| 12 12.12 | Money, Line and Order expose behaviour over private fields | E/12-order.ok:1; R/rat.rs:28 | ok |
| 12 12.12 | Negative money and zero quantity throw typed errors | E/12-order.ok:1; R/rat.rs:28 | ok |
| 12 12.12 | Three teas at 7/2 and two cups at 12 total exactly 69/2 | E/12-order.ok:1; R/rat.rs:28 | ok |
| 12 12.12 | Currency mismatch is an explicit error | E/12-order.ok:1; R/rat.rs:28 | ok |
| 12 12.12 | Order total folds line values | E/12-order.ok:1; R/rat.rs:28 | ok |
| 12 12.12 | Changing the order constructs a new value | E/12-order.ok:1; R/rat.rs:28 | ok |
| 12 12.13 | The equality comparison table must qualify structural comparability and runtime-backed identity | S/ops.rs:1169; C/analysis/check/comparable.rs:58 | text fixed |
| 12 12.13–12.14 | The comparison table correctly denies external field access | C/analysis/check/expr.rs:1954; C/syntax/parser/decl.rs:461; std/async/atomic.ok:1 | ok |
| 12 12.13–12.14 | Constructor shorthand remains explicitly declared | C/analysis/check/expr.rs:1954; C/syntax/parser/decl.rs:461; std/async/atomic.ok:1 | ok |
| 12 12.13–12.14 | Ordinary object fields do not mutate | C/analysis/check/expr.rs:1954; C/syntax/parser/decl.rs:461; std/async/atomic.ok:1 | ok |
| 12 12.13–12.14 | Atomic can hold explicitly changing shared state | C/analysis/check/expr.rs:1954; C/syntax/parser/decl.rs:461; std/async/atomic.ok:1 | ok |
| 12 12.14 | Successful construction establishes written invariants rather than proving all objects valid at first identity creation | C/lowering/body/mod.rs:1705,1844; C/analysis/check/comparable.rs:58; S/failures.rs:2551 | text fixed |
| 12 12.14 | Sharing must respect ownership and not every object supports value comparison | C/lowering/body/mod.rs:1705,1844; C/analysis/check/comparable.rs:58; S/failures.rs:2551 | text fixed |
| 13 intro | Ordered and closed return new Tabs | E/13-successors.ok:1; C/lowering/body/mod.rs:3194 | ok |
| 13 intro | The original empty tab retains zero items | E/13-successors.ok:1; C/lowering/body/mod.rs:3194 | ok |
| 13 intro | The loop rebinds tab to its successor | E/13-successors.ok:1; C/lowering/body/mod.rs:3194 | ok |
| 13 intro | A failed order leaves receiver fields unchanged | E/13-successors.ok:1; C/lowering/body/mod.rs:3194 | ok |
| 13 intro | A closed tab refuses later ordering | E/13-successors.ok:1; C/lowering/body/mod.rs:3194 | ok |
| 13 13.1 | Action signatures declare a name and parameters | C/syntax/parser/decl.rs:505; C/analysis/check/mod.rs:1083 | ok |
| 13 13.1 | Action result declaration is mandatory | C/syntax/parser/decl.rs:505; C/analysis/check/mod.rs:1083 | ok |
| 13 13.1 | Action results are not inferred across declarations | C/syntax/parser/decl.rs:505; C/analysis/check/mod.rs:1083 | ok |
| 13 13.1 | Void actions use is void | C/syntax/parser/decl.rs:505; C/analysis/check/mod.rs:1083 | ok |
| 13 13.1 | A tail expression supplies an action result | C/syntax/parser/decl.rs:505; C/analysis/check/mod.rs:1083 | ok |
| 13 13.1 | Explicit return can leave before the tail | C/syntax/parser/decl.rs:505; C/analysis/check/mod.rs:1083 | ok |
| 13 13.1 returns | Return exits the action rather than its nested block | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | An anonymous action is its own return boundary | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Functional blocks share their enclosing return boundary | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Multiple returned values must be wrapped in one aggregate | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Return value is evaluated before cleanup | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Returned owned values transfer to the caller | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Reached defers run before returning | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Return is forbidden directly in constructors | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Return is forbidden directly in destroy | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Return is forbidden directly in tests | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Return is forbidden directly in defer | C/analysis/check/stmt.rs:490,506,513; C/analysis/check/collections.rs:386; C/lowering/body/mod.rs:2255 | ok |
| 13 13.1 returns | Bare return is allowed for void and successor actions | C/analysis/check/stmt.rs:490,513 | text fixed |
| 13 13.1 void | Void is a result marker rather than a first-class value type | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | No Unit or null result value is supplied | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | Fields cannot be void | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | Parameters cannot be void | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | Locals cannot be void | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | Collection elements cannot be void | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | A void body discards its final expression | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | Generic result-only parameters may infer void | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 void | Void cannot be written as a type argument | C/syntax/parser/types.rs:19,80; C/analysis/ty.rs:79; C/analysis/check/mod.rs:1083; C/analysis/check/call.rs:411 | ok |
| 13 13.1 self | Explicit self may be returned through a compatible role or any result | C/analysis/registry.rs:3554; probe self-role-return: check exit 0 | text fixed |
| 13 13.1 recursion | Named methods can call themselves through self | C/analysis/check/call.rs:1558; C/ir/recursion.rs:22,103,200 | ok |
| 13 13.1 recursion | Mutual named recursion is supported | C/analysis/check/call.rs:1558; C/ir/recursion.rs:22,103,200 | ok |
| 13 13.1 recursion | Direct recursive calls use ordinary call semantics | C/analysis/check/call.rs:1558; C/ir/recursion.rs:22,103,200 | ok |
| 13 13.1 recursion | Compiler rejects a recursive action with no possible completion | C/analysis/check/call.rs:1558; C/ir/recursion.rs:22,103,200 | ok |
| 13 13.1 recursion | The recursion check does not prove termination of a base-case recursion | C/analysis/check/call.rs:1558; C/ir/recursion.rs:22,103,200 | ok |
| 13 13.1 recursion | Anonymous actions cannot refer to themselves by a declaration name | C/analysis/check/call.rs:1558; C/ir/recursion.rs:22,103,200 | ok |
| 13 13.1 recursion | Constant-stack tail-call elimination requires no pending cleanup or unwind work | C/ir/recursion.rs:160,200 | text fixed |
| 13 13.2 | Parameter names may be grouped before a shared type | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Variadic parameters require their own type | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Positional calls are allowed | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Named calls are allowed | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Positional and named forms cannot mix | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Named arguments may be reordered | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Only trailing parameters may be defaulted positionally | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | A parameter after a defaulted parameter also needs a default | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Named calls may omit selected defaulted parameters | C/syntax/parser/decl.rs:561,625,677; C/analysis/check/call.rs:578 | ok |
| 13 13.2 | Defaults are reevaluated per call | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Defaults use the declaring module | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Defaults do not capture caller locals | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Parameter defaults cannot read self | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Generic defaults may name owner type parameters | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Receiver is evaluated once | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Written arguments run left to right | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Named arguments run in written order | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Shorthand arguments run in written order | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Omitted defaults run after supplied arguments | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.2 | Default evaluation follows declaration order | C/analysis/check/call.rs:578; C/lowering/body/calls.rs:89; C/analysis/check/call.rs:198 | ok |
| 13 13.3 | Actions overload by parameter types and arity | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Result type alone cannot distinguish an overload | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Parameter names alone cannot distinguish an overload | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Overloads can have distinct results when parameter types differ | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Wrong-arity candidates are excluded | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Missing named-parameter candidates are excluded | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Fixed candidates beat variadic candidates | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Exact argument matches beat role-compatible matches | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Role-compatible matches beat any | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | A winner must be at least as specific in every position | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | A strict improvement is needed in at least one position | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Declaration order cannot break a tie | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Overload resolution uses static argument types | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | any arguments are not dynamically unboxed to select an overload | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | Receiver role dispatch remains dynamic | C/analysis/registry.rs:2929; C/analysis/check/call.rs:277,411,545 | ok |
| 13 13.3 | A candidate requiring no omitted defaults beats candidates requiring defaults | C/analysis/check/call.rs:431,453 | text fixed |
| 13 13.3 | Ambiguity diagnostics list argument types | C/analysis/check/call.rs:411,545; E/13-ambiguous-rejected.ok:1 | ok |
| 13 13.3 | Ambiguity diagnostics list tied candidates | C/analysis/check/call.rs:411,545; E/13-ambiguous-rejected.ok:1 | ok |
| 13 13.3 | No-match diagnostics list received argument types | C/analysis/check/call.rs:411,545; E/13-ambiguous-rejected.ok:1 | ok |
| 13 13.3 | Overload identity was unified in 0.6.4 | git log v0.6.3..v0.6.4: f4a0481ec one overload identity for actions, roles, fakes and constructors | ok |
| 13 13.3 | The overload diagnostic improvement dates to 0.4.2 | git log v0.4.1..v0.4.2: d75e94e3f ambiguous overload diagnostics name arguments and candidates | ok |
| 13 13.4 | A variadic parameter is last | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Only one variadic parameter is allowed | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | A variadic parameter is explicitly typed | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | A variadic parameter has no default | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Variadic calls are positional | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Each supplied variadic element is type checked | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | A variadic binding is not an array | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Spread may form a let initializer | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Spread may form a constructor field initializer | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Spread may supply a for source | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | Spread may be the last argument of a variadic call | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | A zero-element variadic tail is supported | C/syntax/parser/decl.rs:677; C/analysis/check/call.rs:1489,2163; C/syntax/parser/expr.rs:422 | ok |
| 13 13.4 | A string variadic tail can convert scalar values by string | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | A string variadic tail can convert string-returning objects | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | A string variadic tail can convert string-returning role values | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | Text conversion is selected statically | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | An ordinary fitting signature wins before text conversion | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | Any-tail match can beat a string-tail conversion | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | A value lacking string is refused at a string tail | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.4 | An already spread tail is not elementwise converted | C/analysis/check/call.rs:1314; C/analysis/check/builtin.rs:268,282; std/strings/format.ok:14 | ok |
| 13 13.5 | Caret field binding stages a successor value | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Caret field binding is forbidden outside successors | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Successor completion copies receiver fields | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Staged fields replace copied values | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | The receiver remains unchanged | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | The successor has a distinct identity | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | An object's successor result is its own concrete object type | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Caret role result belongs to role declarations | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Successor body tail is discarded | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | A same-object-type replacement tail is rejected | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Reads during staging see the old receiver fields | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | Staging order does not change the field-read source | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.5 | The last repeated stage for a field wins | C/analysis/check/stmt.rs:158; C/analysis/registry.rs:2929; C/lowering/body/mod.rs:3194 | ok |
| 13 13.6 | Dropping a successor result is rejected | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Calling an action on a successor consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Returning a successor consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Passing a successor consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Binding a successor into a field consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Staging a successor into a field consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Storing a successor in an aggregate consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Eligible successor rebinding consumes the obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Merely naming a successor without later use is insufficient | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Every normal path must consume | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | A use only inside try is conservative on the catch path | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Awaiting a successor Future before anything failing has the documented special case | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Consumption does not prohibit reuse | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.6 | Aliases share one must-use obligation | C/analysis/flow.rs:3; C/analysis/check/stmt.rs:158 | ok |
| 13 13.7 | Rebinding requires an existing local | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | The declared local type must be an object with a real successor | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | An ordinary same-type-returning action does not enable rebinding | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | Scalars cannot be rebound | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | Arrays cannot be rebound | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | Maps cannot be rebound | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | Enums cannot be rebound | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | A nested rebind updates the declaring scope | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | A rebind transfers relevant nested ownership to the declaring scope | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | The old resource object is not destroyed early | C/analysis/check/stmt.rs:337; C/analysis/check/mod.rs:721; S/failures.rs:2551 | ok |
| 13 13.7 | Rebind RHS must be a successor-call chain rooted in the same local name; stored results and alias-rooted chains are refused | C/analysis/check/stmt.rs:385,427; probes rebind-stored and rebind-alias: check exit 1, Cannot rebind variable c to a new value | text fixed |
| 13 13.8 | A failed successor publishes no partial successor | C/lowering/body/mod.rs:3194; S/failures.rs:2917 | ok |
| 13 13.8 | Staged temporary resources are cleaned up on failure | C/lowering/body/mod.rs:3194; S/failures.rs:2917 | ok |
| 13 13.8 | The receiver's ordinary field state stays intact | C/lowering/body/mod.rs:3194; S/failures.rs:2917 | ok |
| 13 13.8 | Successor failure does not roll back I/O or held mutable collaborator effects | C/lowering/body/mod.rs:3194; std/async/atomic.ok:1; S/natives.rs:56 | text fixed |
| 13 13.9 | Reserved with-style successor naming is rejected | C/syntax/parser/decl.rs:505; C/syntax/parser/mod.rs:569 | ok |
| 13 13.9 | Other setter-like names remain a design choice rather than a blanket syntax ban | C/syntax/parser/decl.rs:505; C/syntax/parser/mod.rs:1 | ok |
| 13 13.10 | An outer successor may stage an inner successor | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3159; E/13-composition.ok:1 | ok |
| 13 13.10 | Unchanged parts retain their identity | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3159; E/13-composition.ok:1 | ok |
| 13 13.10 | Successor methods may be hidden | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3159; E/13-composition.ok:1 | ok |
| 13 13.10 | Hidden successors remain must-use | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3159; E/13-composition.ok:1 | ok |
| 13 13.10 | Hidden methods cannot implement a public role action | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3159; E/13-composition.ok:1 | ok |
| 13 13.11 | Cell constructor stores an initial value | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Cell value reads it | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Cell replace changes the held value | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Cell equality is identity equality | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | An async action cannot create a Cell | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | An async action cannot receive a Cell | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | An async action cannot use a Cell | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Async code may call a synchronous action that locally uses Cell | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | An ordinary object cannot hold a Cell | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Atomic supplies task-shared compare-and-replace | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Atomic requires explicit close | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Holding an Atomic does not rebind the owner's field | std/cell.ok:31,36,41,46; S/ops.rs:1169; C/analysis/check/mod.rs:530; C/analysis/registry.rs:3263 | ok |
| 13 13.11 | Cell is an explicit mutable container, not the library's only one | std/cell.ok:31; std/async/atomic.ok:1 | text fixed |
| 13 13.12 | Successor copying touches the receiver's field slots | C/lowering/body/mod.rs:3194; S/failures.rs:1917 | ok |
| 13 13.12 | Unchanged held objects retain identity | C/lowering/body/mod.rs:3194; S/failures.rs:1917 | ok |
| 13 13.12 | A composed transition copies the changed path rather than the entire reachable graph | C/lowering/body/mod.rs:3194; S/failures.rs:1917 | ok |
| 13 13.12 | Wide objects have greater copying cost | C/lowering/body/mod.rs:3194; S/failures.rs:1917 | ok |
| 13 13.13 | Once evaluation remembers the first successful result | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once result is stored per object | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Hidden actions can share cached work | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once is only an object action statement | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once cannot stand in nested blocks | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once can read fields | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once can read self | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once can read constants | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once can read earlier once declarations | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once cannot read call parameters | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once forbids effectful operations | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once forbids Cell | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once forbids async waiting or spawning | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once calls through roles rely on contracts | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once values may not retain resources | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Whole-program checks inspect role and closure resource retention | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once cache does not participate in equality | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once cache does not participate in map keys | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once cache does not participate in Dumper output | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Successors get fresh once caches | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Thrown once evaluation is retried later | C/analysis/check/stmt.rs:820; C/analysis/once.rs:45,119; C/lowering/body/mod.rs:1519; S/ops.rs:1215 | ok |
| 13 13.13 | Once storage is per declaration and object, not one total value per action | C/analysis/check/stmt.rs:820; C/lowering/body/mod.rs:1519 | text fixed |
| 13 13.13 | Once supports deferred work but does not forbid constructor work | C/analysis/check/stmt.rs:820; C/lowering/body/mod.rs:1519 | text fixed |
| 13 13.14 | Async successors return a Future of the new state | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Awaiting a successor preserves the old receiver | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | A failed async successor publishes no replacement | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Dropping an awaited successor result is refused | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Unawaited successor Future carries the must-use obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Passing the successor Future consumes its obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Returning the successor Future consumes its obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Storing the successor Future consumes its obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Spawning the successor Future consumes its obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Calling done alone does not consume it | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Calling cancelled alone does not consume it | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Cancelling a successor Future consumes its obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Dropped ordinary async-call statements are rejected | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | An unused ordinary Future bound to a local has no successor must-use obligation | C/analysis/flow.rs:14,19; S/tasks.rs:1532 | ok |
| 13 13.14 | Cancellation requests do not guarantee a transition has not already completed | S/tasks.rs:1532,1867 | text fixed |
| 13 13.15 | The order lifecycle chains pay, ship and deliver | E/13-lifecycle.ok:1; C/analysis/flow.rs:3 | ok |
| 13 13.15 | The original order remains a draft | E/13-lifecycle.ok:1; C/analysis/flow.rs:3 | ok |
| 13 13.15 | Transitions enforce their own typed preconditions | E/13-lifecycle.ok:1; C/analysis/flow.rs:3 | ok |
| 13 13.15 | Dropping pay is a must-use error | E/13-lifecycle.ok:1; C/analysis/flow.rs:3 | ok |
| 13 13.15 | Each transition names only changed fields | E/13-lifecycle.ok:1; C/analysis/flow.rs:3 | ok |
| 13 13.16–13.17 | Okkama ordinary fields stay fixed after construction | C/analysis/check/stmt.rs:337; C/lowering/body/mod.rs:3194; C/analysis/flow.rs:3 | ok |
| 13 13.16–13.17 | Okkama changes copy through named successors | C/analysis/check/stmt.rs:337; C/lowering/body/mod.rs:3194; C/analysis/flow.rs:3 | ok |
| 13 13.16–13.17 | Okkama exposes Cell and Atomic as explicit mutable escape hatches | C/analysis/check/stmt.rs:337; C/lowering/body/mod.rs:3194; C/analysis/flow.rs:3 | ok |
| 13 13.16–13.17 | Loops cannot prove must-use consumption when their bodies may not run | C/analysis/check/stmt.rs:337; C/lowering/body/mod.rs:3194; C/analysis/flow.rs:3 | ok |
| 13 13.17 | Final rollback guarantee is restricted to receiver fields | C/lowering/body/mod.rs:3194; S/natives.rs:56 | text fixed |
| 14 intro–14.1 | A role declares action signatures | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | A role has no ordinary fields | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | A role has no constructors | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | A role has no method implementations | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | A role may carry an optional fake | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Role signatures may overload by parameter types | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Result types may differ when parameter types differ | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Parameter names alone do not distinguish role signatures | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | An object declares role conformance with does | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Every required action must have an implementation | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Implementation parameter types must match exactly | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Fixed versus variadic shape must match | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | Implementation results must conform to the role result | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 intro–14.1 | A concrete successor may satisfy a role successor result | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3105 | ok |
| 14 14.1 | float is not a supertype that accepts every int; the contravariance comparison needs a genuinely broader input type | C/analysis/registry.rs:3105; C/analysis/check/expr.rs:584; R/float.rs:78 | text fixed |
| 14 14.2 | Matching method names do not create role conformance | C/analysis/registry.rs:3044,3554 | ok |
| 14 14.2 | Conformance is nominal | C/analysis/registry.rs:3044,3554 | ok |
| 14 14.2 | External modules cannot add conformance to an imported object | C/analysis/registry.rs:3044,3554 | ok |
| 14 14.2 | An adapter can implement a role and hold a foreign object | C/analysis/registry.rs:3044,3554 | ok |
| 14 14.3 boundaries | Concrete objects cross declared role locals | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Concrete objects cross declared role parameters | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Concrete objects cross declared role fields | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Concrete objects cross declared role results | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Array literals may use an expected role element type | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Array replacement coerces at the element boundary | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Maybe fallback may use an expected role result | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | find may use an expected role result | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Conditional branches may use an expected role result | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Compiler does not infer a common role from two distinct concrete types | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Equality does not create a role conversion | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 boundaries | Two role references are not structurally comparable | C/analysis/check/mod.rs:914; C/analysis/check/expr.rs:932; C/analysis/check/variants.rs:1112; C/analysis/check/builtin.rs:809 | ok |
| 14 14.3 restrictions | A role exposes only its declared actions | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Role-to-concrete downcast is unavailable | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Variant patterns cannot decompose a role value | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Aliases preserve the role restriction | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Fields preserve the role restriction | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Parameters preserve the role restriction | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Results preserve the role restriction | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Collections preserve the role restriction | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Bound actions preserve the declared role interface | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Maybe and Presence preserve role payload types | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Generic inference from a role yields the role | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | Boxing a role in any cannot recover the object | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | The implementation still uses its full self | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 restrictions | A declared concrete result can expose concrete actions | C/analysis/check/call.rs:1430; C/analysis/check/variants.rs:553; C/analysis/registry.rs:3554 | ok |
| 14 14.3 errors | User error enums cannot be used to recover a concrete object, while built-in object failures remain catchable | C/analysis/registry.rs:3087; S/failures.rs:3833 | text fixed |
| 14 14.3 caps | A cap exposes computed fields instead of role actions | C/analysis/check/expr.rs:1984; C/analysis/registry.rs:3554 | ok |
| 14 14.3 caps | A role reference cannot widen itself back to the hidden owner | C/analysis/check/expr.rs:1984; C/analysis/registry.rs:3554 | ok |
| 14 14.4 | Role narrowing requires target nominal conformance | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Target actions must be reachable through the source role | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Role widening is rejected | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | A mere signature subset without nominal target conformance is insufficient | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Compiler checks the signature subset | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Compiler requires some possible joint implementer | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Runtime verifies the actual underlying object's target role | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Failed narrowing is a runtime error | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | The diagnostic identifies source and target roles | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | A binding can request a role conversion | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | An argument boundary can request a role conversion | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Generic role bounds require the same role rather than a runtime narrowing | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.4 | Narrowing to the bound role first satisfies the generic requirement | C/analysis/registry.rs:3590,3649; C/analysis/check/mod.rs:1003; C/lowering/body/calls.rs:57,63 | ok |
| 14 14.5 | Roles may declare successor results | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Implementations return their own concrete successor type | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Role callers receive restricted role successor types | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Role successors preserve must-use | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | A concrete object cannot declare a successor returning a role | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Created exposes only id and authorize | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Authorization result variants carry Authorized or Declined | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | The authorization match must cover both cases | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Capture is available only through Authorized | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Refund is available only through Captured | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Payment implements the five role views | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Transition confirms check the private stage | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | An earlier immutable role value remains usable after a transition | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Repeated capture calls are not forbidden by linear typing | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.5 | Hidden concrete types keep their names out of importing modules | C/analysis/registry.rs:2929,3105; C/analysis/flow.rs:3; E/14-states.ok:1 | ok |
| 14 14.6 | Roles carry no reusable implementation | C/syntax/parser/decl.rs:777; E/14-decorators.ok:17,27 | ok |
| 14 14.6 | Decorators can hold another implementation of the same role | C/syntax/parser/decl.rs:777; E/14-decorators.ok:17,27 | ok |
| 14 14.6 | The discount example truncates the discount then subtracts it | C/syntax/parser/decl.rs:777; E/14-decorators.ok:17,27 | ok |
| 14 14.6 | The sample price path is 345 to 294 to 290 | C/syntax/parser/decl.rs:777; E/14-decorators.ok:17,27 | ok |
| 14 14.6 | A ten-action role requires ten explicit forwarding implementations | C/syntax/parser/decl.rs:777; E/14-decorators.ok:17,27 | ok |
| 14 14.6 | No delegation shorthand supplies forwarding code | C/syntax/parser/decl.rs:777; E/14-decorators.ok:17,27 | ok |
| 14 14.7 | Adding maps to plus with the declared operand/result types | std/operators.ok:21; C/analysis/check/expr.rs:726 | ok |
| 14 14.7 | Subtracting maps to minus with the declared operand/result types | std/operators.ok:27; C/analysis/check/expr.rs:726 | ok |
| 14 14.7 | Multiplying maps to times with the declared operand/result types | std/operators.ok:33; C/analysis/check/expr.rs:726 | ok |
| 14 14.7 | Dividing maps to divided with the declared operand/result types | std/operators.ok:39; C/analysis/check/expr.rs:726 | ok |
| 14 14.7 | Remaindering maps to remainder with the declared operand/result types | std/operators.ok:45; C/analysis/check/expr.rs:726 | ok |
| 14 14.7 | Negating maps to negated with the declared operand/result types | std/operators.ok:51; C/analysis/check/expr.rs:726 | ok |
| 14 14.7 | Operator dispatch starts with the left operand's declared roles | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | User ordering compares order result with standard Order | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | Merely naming a method plus does not grant addition | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | An object may declare several instances of one operator role | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | Instant minus Duration returns Instant | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | Instant minus Instant returns Duration | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | BigInt implements six arithmetic roles and Comparing | C/analysis/check/expr.rs:726; std/compare.ok:1 | ok |
| 14 14.7 | Operator RHS promises no implicit conversion but accepts role wrapping and any boxing | A-F4; std/operators.ok:12; C/analysis/check/expr.rs:714,726; probe operator-boundaries: check exit 0 | finding |
| 14 14.8 | Cursor available signals exhaustion | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | Cursor item reads the current item | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | Cursor successor returns another cursor | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | Cursor versions can remain usable | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | Iterating cursor element type determines the loop item type | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | Custom Iterating collections work with filter | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | Custom Iterating collections work with reduce | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.8 | A consumed source instead implements Batching | std/collections/iteration.ok:1; C/analysis/check/collections.rs:25,78,164; E/14-iterating.ok:1 | ok |
| 14 14.9 | Roles may declare async actions | C/analysis/registry.rs:3159; C/syntax/parser/decl.rs:534 | ok |
| 14 14.9 | An async requirement needs an async implementation | C/analysis/registry.rs:3159; C/syntax/parser/decl.rs:534 | ok |
| 14 14.9 | A synchronous requirement cannot be implemented as async | C/analysis/registry.rs:3159; C/syntax/parser/decl.rs:534 | ok |
| 14 14.9 | Awaiting an async role result requires an async caller | C/analysis/registry.rs:3159; C/syntax/parser/decl.rs:534 | ok |
| 14 14.9 | Only parameters and async shape match exactly; role result types may be compatible | C/analysis/registry.rs:3105,3159 | text fixed |
| 14 14.10–14.12 | Okkama role has no default method bodies | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | Role conformance is declared | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | Role downcasting is unavailable | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | No retroactive foreign-object conformance exists | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | Operators on user objects use declared roles | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | Operators inspect the left operand | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | An int cannot acquire a Money arithmetic role from another module | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | Role protocols do not require linear types | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 14 14.10–14.12 | A narrowed reference cannot regain removed actions | C/syntax/parser/decl.rs:777,802; C/analysis/registry.rs:3044,3649; C/analysis/check/expr.rs:678 | ok |
| 15 intro–15.1 | Tests can be declared next to source | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | A role can declare a fake implementation | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Property testing is provided by testing/property | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Test blocks have names and bodies | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Tests can stand at module level | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Tests can stand in objects | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Tests can stand in roles | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | run -t selects the supplied file's tests | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Default test order is declaration order | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | run -t does not call main | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Owned tests display Owner double-colon name | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | An owned test has no self | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | An owned test has no private field access | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | An owned test has no hidden method access | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Duplicate module test names are rejected | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Duplicate owner-scoped test names are rejected | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Tests use imports from their declaring file | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Without workers tests share the runner process | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Filter matches a substring | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Several filters are ORed | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | Tests may appear between hidden actions | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | testing/report offers human, TAP, JSON and JUnit | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 intro–15.1 | CLI report formats are human, JSON and JUnit | C/syntax/parser/decl.rs:802,938; S/lib.rs:732; S/test_report.rs:9; Q/main.rs:1406 | ok |
| 15 15.1 | Skipped production test/fake bodies are still lexed | C/syntax/parser/decl.rs:938; probe production-test-lex: build exit 1 lexical error Unknown escape sequence; production-test-semantic: build exit 0 | text fixed |
| 15 15.2 | The test API is implicit rather than imported | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.ok requires bool | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.is uses language equality | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.isnt negates language equality | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | Role-bearing values cannot be test.is compared | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | Cap-bearing values cannot be test.is compared | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | any-bearing values cannot be test.is compared | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.close compares floats using an absolute tolerance | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | NaN never satisfies close | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.text finds the differing scalar | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | Text diff reports expected line and column | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.bytes compares byte arrays | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | Byte diff reports first differing offset or sizes | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.fail records an explanation | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.skip stops the current test | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | test.throws returns the specified caught error | C/analysis/check/expr.rs:334; C/analysis/check/call.rs:1782; R/testing.rs:20,29,40; S/intrinsics.rs:637 | ok |
| 15 15.2 | Code after skip does not run | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Typed catch cannot undo skip | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Skip performs cleanup | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Skip does not fail an otherwise passing case | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Skip does not erase an earlier assertion failure | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | A failed assertion does not stop later assertions | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | All recorded assertions are reported | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Uncaught throw ends only the current test | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Panic ends only the current test | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | Cleanup failure ends only the current test | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | A later case can still run | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | No failed test yields process exit zero | R/testing.rs:54; S/intrinsics.rs:637,718; S/test_report.rs:68; S/failures.rs:3873 | ok |
| 15 15.2 | test.throws is try with a panic tail and typed catch | C/syntax/parser/expr.rs:540; R/testing.rs:29 | ok |
| 15 15.2 | No test.panics helper catches program bugs | C/syntax/parser/expr.rs:540; R/testing.rs:29 | ok |
| 15 15.2 | Test context follows the dynamic call extent | C/syntax/parser/expr.rs:540; R/testing.rs:29 | ok |
| 15 15.2 | Helpers in other modules can perform test assertions | C/syntax/parser/expr.rs:540; R/testing.rs:29 | ok |
| 15 15.2 | The implicit test API is recognized in helpers; assertions outside a running test fail at runtime rather than being undefined syntax | C/analysis/check/expr.rs:334; R/testing.rs:34,40 | text fixed |
| 15 15.3–15.4 | A fake belongs to its role | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | A role has at most one fake | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Role changes recheck fake conformance | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | A fake field requires a default | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | A fake accepts no constructor arguments | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Fake field defaults run per fake construction | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Fake actions can be successors | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Fake bodies may contain stub statements | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Test launch warns for fake stubs | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Reaching a fake stub fails that test | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Normal launches omit fake/test stubs | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Role.fake is test-mode-only | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.3–15.4 | Fake diagnostics refer to its own role and code | C/syntax/parser/decl.rs:802; C/analysis/registry.rs:3105; C/analysis/check/call.rs:814 | ok |
| 15 15.4 | Fake parameters and async shape match exactly while results need only conform | C/analysis/registry.rs:3105,3159 | text fixed |
| 15 15.4 | Role-scoped fake diagnostics were improved in 0.5.0 | git log v0.4.3..v0.5.0: 82dd48ade fake errors name the role and point at fake | ok |
| 15 15.5 | Fake ordinary fields are immutable | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | Fake successors create new fake values | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | A fake successor leaves the original value intact | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | A fake can retain Atomic state | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | Atomic value reads the current immutable map | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | Atomic replace changes the retained map value | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | Fresh fake defaults create distinct Atomic instances | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | A fake successor retains the same Atomic identity | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | A fake field cannot hold Cell | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | Missing fake-map lookup is an ordinary runtime error | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | Map has tests membership before lookup | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | There is no current fake.storage facility | C/lowering/body/mod.rs:3194; C/analysis/registry.rs:3263; chapters/en/15-testing.md:193; C/lowering/body/mod.rs:3194; std/async/atomic.ok:1 | ok |
| 15 15.5 | fake.storage was removed in 0.6.0 | git log v0.5.8..v0.6.0: 658a9f5e1 remove fake storage; tests use Atomic | ok |
| 15 15.6 | IntegerGeneration minimum is inclusive | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | IntegerGeneration maximum is exclusive | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | A property owns its seeded PCG stream | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Equal seeds reproduce generated inputs | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Sample size grows from zero to maximum across cases | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | The example requests 200 cases | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | The example maximum size is 1000 | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | The example shrink limit is 64 | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Reproduction records seed | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Reproduction records case index | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Reproduction records sample size | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Reproduction records the failing value | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | The negative-cent example leaves remainder minus one | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | A user typed error is reported as a property failure | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Property implements Checking | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | AsyncProperty takes an async condition | std/testing/property.ok:87,123; std/testing/generation.ok:1; E/15-property-tests.ok:1 | ok |
| 15 15.6 | Bounded greedy shrinking does not promise a globally smallest counterexample | std/testing/property.ok:175 | text fixed |
| 15 15.7 | The Clock fake always returns the chosen 10:00 instant | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.7 | The reminder at 30 minutes is due at 630 | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.7 | The Store fake retains state in Atomic | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.7 | The Store fake applies its capacity check | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.7 | The full-store test catches the fourth save | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.7 | The suite compares the typed failure payload | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.7 | The failed save does not publish a partial replacement | E/15-service-tests.ok:1; std/async/atomic.ok:1 | ok |
| 15 15.8 | Recording implements Timing | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | Recording wait records Duration and returns immediately | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | A first successful answer incurs no wait | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | Stub replies are consumed in order | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | Exhausted Stub throws StubExhausted | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | Three failed attempts produce two waits | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | The final typed Down error is rethrown | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | The fourth reply is not consumed | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | ManualClock holds waiting tasks until the test advances it | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | Duration assertion output describes fields | E/15-backoff-tests.ok:1; std/testing/double.ok:49; std/testing/time.ok:29 | ok |
| 15 15.8 | The fake-clock suite avoids real waiting but has no guaranteed millisecond runtime | E/15-backoff-tests.ok:1 | text fixed |
| 15 15.8 | Field-wise object assertion output dates to 0.6.0 | git log v0.5.8..v0.6.0: f5c1d993f test reports show objects and variants by value | ok |
| 15 15.9 | Checks and stateful test helpers require test context; pure generators are also usable separately | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1 | text fixed |
| 15 15.9 | TextEquals reports text differences | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | SequenceEquals compares elements | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | CloseTo applies float tolerance | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | MatchingRegex checks text against regex | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Eventually polls with explicit timing | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | ManualClock implements Timing | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | RecordedCalls preserves recorded order | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Stub returns configured values in order | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | No mock generation is implicit | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | No mock reset is implicit | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Boolean generators are supplied | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Integer generators are supplied | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Finite float generators are supplied | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Choice generators are supplied | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Filtered generators are supplied | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Sequence generators are supplied | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Generators carry reductions | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Snapshot checking is separate from explicit SnapshotUpdate | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 | Missing snapshots fail checks | std/testing/check.ok:1; std/testing/time.ok:29; std/testing/double.ok:49; std/testing/generation.ok:1; std/testing/snapshot.ok:105 | ok |
| 15 15.9 async | Async test syntax is supported | C/syntax/parser/decl.rs:938; S/lib.rs:732; S/tasks.rs:1702; Q/main.rs:157 | ok |
| 15 15.9 async | Runner waits for async test completion | C/syntax/parser/decl.rs:938; S/lib.rs:732; S/tasks.rs:1702; Q/main.rs:157 | ok |
| 15 15.9 async | Runner waits for async test cleanup | C/syntax/parser/decl.rs:938; S/lib.rs:732; S/tasks.rs:1702; Q/main.rs:157 | ok |
| 15 15.9 async | Unfinished children are cancelled at owning-scope end | C/syntax/parser/decl.rs:938; S/lib.rs:732; S/tasks.rs:1702; Q/main.rs:157 | ok |
| 15 15.9 async | Cancelled children are settled before case reporting | C/syntax/parser/decl.rs:938; S/lib.rs:732; S/tasks.rs:1702; Q/main.rs:157 | ok |
| 15 15.9 async | There is no implicit test deadline | C/syntax/parser/decl.rs:938; S/lib.rs:732; S/tasks.rs:1702; Q/main.rs:157 | ok |
| 15 15.9 subcases | test.case creates a named subcase | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 subcases | A subcase assertion failure does not abort later rows | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 subcases | A subcase expected throw is caught as Error | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 subcases | A panic aborts the test and remaining rows | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 subcases | A runtime error aborts the test and remaining rows | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 subcases | Subcase report names include the parent test and slash label | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 subcases | Subcase filters can select individual rows | C/syntax/parser/expr.rs:586; S/test_report.rs:123 | ok |
| 15 15.9 CLI | JSON report is supported | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | JUnit report is supported | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | Machine report tests are listed in declaration order | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | Machine report sends captured test output to stderr | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | Seed shuffles selected test execution reproducibly | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | Property generators keep their own seeds | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | workers runs each selected test in its own process | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | workers captures test output | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | Test timeout requires workers | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 CLI | An expired worker test is reported timed out | Q/main.rs:142,148,153,157,162,367; Q/workers.rs:1 | ok |
| 15 15.9 doctests | run -t includes documentation examples | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | An okkama fence must compile | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | Doctests see their module declarations | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | Runnable doctests are isolated in their own processes | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | The output fence is exact stdout | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | The quoted mismatching-output diagnostic identifies expected and received text | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | Ignore fences are not compiled | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | Indented examples are not compiled as doctests | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | Other-language fences are not compiled | Q/doctest.rs:60,336; E/15-doc-examples-tests.ok:1 | ok |
| 15 15.9 doctests | Unavailable process isolation is explicitly reported as compile-only checking | Q/doctest.rs:60,336 | text fixed |
| 15 15.9 | Snapshot checks do not implicitly rewrite expectations; an explicit SnapshotUpdate can | std/testing/snapshot.ok:105,151 | text fixed |
| 15 15.10–15.11 | Normal Okkama production parsing skips test and fake bodies | C/syntax/parser/decl.rs:938; Q/main.rs:148,162; std/testing/report.ok:1; C/analysis/flow.rs:3 | ok |
| 15 15.10–15.11 | A fake is optional and scoped to its role | C/syntax/parser/decl.rs:938; Q/main.rs:148,162; std/testing/report.ok:1; C/analysis/flow.rs:3 | ok |
| 15 15.10–15.11 | CLI has no TAP report option | C/syntax/parser/decl.rs:938; Q/main.rs:148,162; std/testing/report.ok:1; C/analysis/flow.rs:3 | ok |
| 15 15.10–15.11 | TAP remains a library report format | C/syntax/parser/decl.rs:938; Q/main.rs:148,162; std/testing/report.ok:1; C/analysis/flow.rs:3 | ok |
| 15 15.10–15.11 | Per-test timeout requires subprocess workers | C/syntax/parser/decl.rs:938; Q/main.rs:148,162; std/testing/report.ok:1; C/analysis/flow.rs:3 | ok |
| 15 15.10–15.11 | Passing a successor to test.is consumes its must-use obligation | C/syntax/parser/decl.rs:938; Q/main.rs:148,162; std/testing/report.ok:1; C/analysis/flow.rs:3 | ok |
| 15 15.10 | Rust cfg(test) compilation is a test configuration feature, not exclusive to cargo test | rustc --crate-type lib --cfg test --emit=metadata rust-struct-update-test-cfg.rs: exit 0; test-only declaration accepted without cargo test | text fixed |
| 15 15.12 | A role can have a maintained fake but is not required to have one | C/syntax/parser/decl.rs:802; std/testing/property.ok:175 | text fixed |
| 15 15.12 | Property reproduction uses a reduced failing input rather than a guaranteed minimum | C/syntax/parser/decl.rs:802; std/testing/property.ok:175 | text fixed |
| 15 15.12 | Tests do not obtain special access to private object state | C/analysis/check/expr.rs:1954; C/analysis/registry.rs:3159; std/testing/double.ok:49 | ok |
| 15 15.12 | RecordedCalls can record interactions explicitly | C/analysis/check/expr.rs:1954; C/analysis/registry.rs:3159; std/testing/double.ok:49 | ok |
| 15 15.12 | A fake remains checked against its role | C/analysis/check/expr.rs:1954; C/analysis/registry.rs:3159; std/testing/double.ok:49 | ok |
| 16 intro–16.1 | Enum declarations describe a closed set of cases | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/analysis/check/variants.rs:169 | ok |
| 16 intro–16.1 | A case can have typed payload fields | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/analysis/check/variants.rs:169 | ok |
| 16 intro–16.1 | match binds variant payloads | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/analysis/check/variants.rs:169 | ok |
| 16 intro–16.1 | Missing required cases cause a compile error | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/analysis/check/variants.rs:169 | ok |
| 16 intro–16.1 | Compact cases use colon values | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/analysis/check/variants.rs:169 | ok |
| 16 intro–16.1 | Underscore matches remaining cases | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/analysis/check/variants.rs:169 | ok |
| 16 16.1 | Enum type names start uppercase | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | Case names start lowercase | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | Uppercase case names get Expect enum case name | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | Case references are enum-qualified | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | Bare case names are not imported bindings | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | Case names may repeat across different enums | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | Duplicate cases in one enum are rejected | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | A trailing case comma is allowed | C/syntax/parser/decl.rs:168; C/analysis/registry.rs:1259; C/syntax/parser/mod.rs:633 | ok |
| 16 16.1 | An enum exposes no readable ordinal | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Enum-to-int conversion is refused | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Int-to-enum conversion is refused | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Plain enums have no ordering operators | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Plain enums have no string action | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Plain enums have no generated values list | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Error enums expose text as the exception | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Cross-enum equality is a static error | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Same enum equality compares case identity | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Plain enums may be map keys | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Plain enums may be array elements | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Map enum key order follows case declaration order | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.1 | Map key ordering does not grant a source ordering operator | C/analysis/check/builtin.rs:930; C/analysis/check/expr.rs:644; C/analysis/check/call.rs:1430; S/ops.rs:295 | ok |
| 16 16.2 | A variant value contains one case | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Payload constructor arguments are positional | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Named payload arguments get the positional-field diagnostic | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Payload fields are immutable | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Payload fields have no direct accessors | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | A pattern checks the case before reading payload | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Ordinary variant equality compares enum, case and payload | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Explicit-constructor equality can compare only the selected case | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | An explicit payload-free case comparison does not require other cases' payloads to compare | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | Whole-variant equality rejects role payloads | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 | A binding or constant is not an explicit constructor for this rule | C/analysis/check/variants.rs:56,903; C/analysis/check/expr.rs:356 | ok |
| 16 16.2 generics | Variant enums may be generic | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | Payload types can infer generic arguments | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | A payload-free case needs expected type or explicit arguments | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | Missing generic evidence produces Cannot infer type arguments | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | A field boundary can supply the expected variant specialization | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | Maybe is some or none | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | Presence adds missing | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 generics | Error enums count as variant enums even without payloads | C/analysis/check/variants.rs:56,871; C/analysis/registry.rs:1020 | ok |
| 16 16.2 catch | Catch destructuring uses flat names and underscore rather than all match patterns | C/analysis/check/expr.rs:1123; C/syntax/parser/stmt.rs:333 | text fixed |
| 16 16.2 | Constructor-directed equality dates to 0.7.9 | git log v0.7.8..v0.7.9: af1d7705d equality against explicit constructors is symmetric, DEC-04 | ok |
| 16 16.3 | Match subject is evaluated once | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | The first successful case wins | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Cases may contain multiple alternatives | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | There is no fall-through | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | A block case supplies its tail value when a match value is required | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Else matches the unhandled remainder | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | A value pattern compares using equality | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | An int-versus-range pattern is not membership | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Variant patterns bind payload fields by name | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Underscore ignores a payload field | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Payload patterns may nest | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Pattern arity must match case arity | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | Pattern bindings are local to their branch | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 | A visible constant cannot be rebound as a payload name | C/analysis/check/variants.rs:169,314,339; C/lowering/body/matching.rs:522,675; C/syntax/parser/stmt.rs:465 | ok |
| 16 16.3 nested limits | Nested patterns face coverage complexity limits in addition to parser depth | C/analysis/patterns.rs:83; C/analysis/check/variants.rs:711; C/syntax/parser/mod.rs:713 | text fixed |
| 16 16.3 literal subpatterns | Nested patterns accept decimal int | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept hexadecimal int | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept binary int | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept negative int | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept string | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept char | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept true | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept false | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 literal subpatterns | Nested patterns accept payload-free enum case | C/analysis/check/variants.rs:371,499 | ok |
| 16 16.3 guards | A guard requires bool | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Pattern matching precedes guard evaluation | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Guard sees successful pattern bindings | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | A false guard tries later branches | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | One guard applies to all alternatives of its case | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Guards do not move payload ownership | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Guard action calls are allowed | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | A guard may throw | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | A thrown guard exits the match | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Guard cannot await | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Guarded underscore catches only when true | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | A scalar case name is a compared value, not a new binding | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Match value branches must have one joined type | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Diverging return branches do not constrain the result type | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Throwing branches do not constrain the result type | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 guards | Panicking branches do not constrain the result type | C/analysis/check/variants.rs:314; C/analysis/patterns.rs:83; C/analysis/flow.rs:3 | ok |
| 16 16.3 exhaustiveness | Variant matches must be exhaustive | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Error-enum matches must be exhaustive | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Maybe matches must be exhaustive | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Presence matches must be exhaustive | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Variant statement matches must also be exhaustive | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Plain-enum value matches must be exhaustive | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Tail value matches diagnose missing cases | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Plain-enum statement matches may omit cases | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Lint warns about a nonexhaustive plain-enum statement match | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Adding a case exposes formerly exhaustive matches | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Else covers future new cases as well | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Duplicate variant patterns are rejected | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Duplicate literal patterns are rejected | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Covered nested cases are rejected as unreachable | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Else after complete coverage is rejected | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Int literal lists cannot exhaust int | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | String literal lists cannot exhaust string | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Char literal lists cannot exhaust char | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Bool true plus false gives complete coverage | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Nested enum coverage uses its full case set | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Guarded cases do not count as exhaustive coverage | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | An unreachable guarded case is still rejected | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Guarded underscore is unreachable only after preceding complete unguarded coverage | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 exhaustiveness | Coverage witnesses can display nested missing payload patterns | C/analysis/check/variants.rs:683,750,797,817; C/ide/lint.rs:315,344 | ok |
| 16 16.3 | Literal nested patterns date to 0.7.9 | git log v0.7.8..v0.7.9: b62f00f18 literal and payload-free enum subpatterns; eb43741be case guards | ok |
| 16 16.3 | Case guards date to 0.7.9 | git log v0.7.8..v0.7.9: b62f00f18 literal and payload-free enum subpatterns; eb43741be case guards | ok |
| 16 16.3 | The tail-match missing-case diagnostic changed in 0.5.0 | git log v0.4.3..v0.5.0: b4b568e81 tail match diagnostic names missing enum cases | ok |
| 16 16.3 | Unreachable-case checks expanded in 0.6.0 | git log v0.5.8..v0.6.0: 4b95acdc3 unreachable match cases become errors | ok |
| 16 16.3 | Nested variant patterns date to 0.7.1 | git log v0.7.0..v0.7.1: 560b4d796 nested variant patterns; merge 8be1f9a98 | ok |
| 16 16.4 | Compact case syntax is case pattern colon value semicolon | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Compact case value may throw | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Compact and block cases may mix | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Underscore may use compact or block form | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Else uses a block | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Case names remain fully qualified | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Compact cases preserve coverage checks | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Compact cases preserve duplicate checks | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Compact value matches preserve the single-result-type rule | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | Removed question-question syntax is rejected | C/syntax/parser/stmt.rs:465,534; C/syntax/parser/expr.rs:89,823; C/analysis/check/variants.rs:683 | ok |
| 16 16.4 | The older compact-choice notation was removed in 0.6.0 | git log v0.5.8..v0.6.0: 6f9aa66b5 compact match replaces question-question choices | ok |
| 16 16.5 | Enums cannot be extended from another module | C/analysis/registry.rs:1259,3044,3554; C/analysis/check/variants.rs:553 | ok |
| 16 16.5 | A new role implementation may be declared as another object | C/analysis/registry.rs:1259,3044,3554; C/analysis/check/variants.rs:553 | ok |
| 16 16.5 | A role cannot be decomposed by a variant pattern | C/analysis/registry.rs:1259,3044,3554; C/analysis/check/variants.rs:553 | ok |
| 16 16.5 | Role-pattern diagnostics recommend matching the enum type | C/analysis/registry.rs:1259,3044,3554; C/analysis/check/variants.rs:553 | ok |
| 16 16.5 | A variant may carry object payloads | C/analysis/registry.rs:1259,3044,3554; C/analysis/check/variants.rs:553 | ok |
| 16 16.6 | Command cases carry their own data | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.6 | State cases separate idle and credited states | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.6 | The machine handles all command variants | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.6 | A new service case is diagnosed by exhaustive command matches | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.6 | Machine step returns another value | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.6 | The command sequence is reduced over machine state | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.6 | Old machine states remain usable | E/16-machine.ok:1; C/analysis/check/variants.rs:683; C/analysis/check/collections.rs:562 | ok |
| 16 16.7–16.8 | Recursive variant values are supported | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Nested patterns are supported | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Literal nested patterns are supported | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Guards are supported | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Okkama enum comparison table correctly denies implicit ordinals | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Okkama enum comparison table correctly denies ordering operators | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Value matches receive exhaustiveness checks | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Plain-enum statement coverage is only a lint requirement | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7–16.8 | Enum cases have no user-defined actions | C/analysis/registry.rs:1977; C/analysis/check/variants.rs:169,371,499,683; C/analysis/check/expr.rs:644 | ok |
| 16 16.7 | Recursive variant data dates to 0.7.1 | git log v0.7.0..v0.7.1: 8ab6f6cd0 recursive variants; 560b4d796 nested patterns | ok |
| 16 16.7 | Nested pattern support dates to 0.7.1 | git log v0.7.0..v0.7.1: 8ab6f6cd0 recursive variants; 560b4d796 nested patterns | ok |
| 16 16.8 | The comparison paragraph repeats the correct nested-pattern release | git log v0.7.0..v0.7.1: 560b4d796; git log v0.7.8..v0.7.9: b62f00f18, eb43741be | ok |
| 16 16.8 | The comparison paragraph repeats the correct literal/guard release | git log v0.7.0..v0.7.1: 560b4d796; git log v0.7.8..v0.7.9: b62f00f18, eb43741be | ok |
| 16 16.9 recursion | A recursive variant can refer to itself directly | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Recursive variants can recur through arrays | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Recursive variants can recur through Maybe | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Recursive variants can recur through objects | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Mutually recursive variants are supported | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Recursive equality walks nested comparable values | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Uninhabited recursive variants are rejected | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Recursive error enums are rejected | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 recursion | Type-argument-growing recursion is rejected | C/analysis/registry.rs:1977; C/analysis/check/comparable.rs:58; S/ops.rs:1040 | ok |
| 16 16.9 patterns | Float-pattern refusal must not be explained by NaN values, which Okkama floats exclude | C/analysis/check/variants.rs:499; R/float.rs:9 | text fixed |
| 16 16.9 patterns | Nested float literals are refused with Float patterns are not supported | C/analysis/check/variants.rs:499; C/syntax/parser/stmt.rs:374; C/analysis/check/expr.rs:1123 | ok |
| 16 16.9 patterns | A nested constant name is treated as binding and refused | C/analysis/check/variants.rs:499; C/syntax/parser/stmt.rs:374; C/analysis/check/expr.rs:1123 | ok |
| 16 16.9 patterns | Catch accepts no guard | C/analysis/check/variants.rs:499; C/syntax/parser/stmt.rs:374; C/analysis/check/expr.rs:1123 | ok |
| 16 16.9 patterns | Catch accepts only flat name or underscore fields | C/analysis/check/variants.rs:499; C/syntax/parser/stmt.rs:374; C/analysis/check/expr.rs:1123 | ok |
| 16 16.9 patterns | An incompatible nested enum pattern names the payload field in its error | C/analysis/check/variants.rs:499; C/syntax/parser/stmt.rs:374; C/analysis/check/expr.rs:1123 | ok |
| 16 16.9 keys | Variant keyability depends on every case payload | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Variant key payloads may be scalar | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Variant key payloads may be plain enum | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Variant key payloads may be value object | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Variant key payloads may be recursively keyable variant | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Byte is allowed inside key payloads | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | An array payload disqualifies variant keys | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | A map payload disqualifies variant keys | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | A role payload disqualifies variant keys | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | An any payload disqualifies variant keys | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | An action payload disqualifies variant keys | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Recursive object/variant key types may compile | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | Key order follows case declaration then payload order | C/analysis/registry.rs:619,642,850; S/ops.rs:295,504 | ok |
| 16 16.9 keys | A terminating case does not ensure every early-self constructed key value is finite | A-F3; release cyclic-key check and ir exit 0; S/ops.rs:461 | finding |
| 16 16.10 | Printing an enum requires explicit representation logic | C/analysis/check/builtin.rs:930; C/syntax/parser/decl.rs:168; C/analysis/check/variants.rs:56 | ok |
| 16 16.10 | There is no generated values array | C/analysis/check/builtin.rs:930; C/syntax/parser/decl.rs:168; C/analysis/check/variants.rs:56 | ok |
| 16 16.10 | An explicitly written array of cases is not coverage checked | C/analysis/check/builtin.rs:930; C/syntax/parser/decl.rs:168; C/analysis/check/variants.rs:56 | ok |
| 16 16.10 | Variant payload arguments are positional | C/analysis/check/builtin.rs:930; C/syntax/parser/decl.rs:168; C/analysis/check/variants.rs:56 | ok |
| 16 16.10 | Closed enum declarations enable exhaustive matching | C/analysis/check/builtin.rs:930; C/syntax/parser/decl.rs:168; C/analysis/check/variants.rs:56 | ok |



## New findings: intended rules left unchanged

Runtime evidence is explicitly distinguished from static evidence below.
The four sources for A-F1–A-F3 passed the own release `okkama check` (exit 0, empty stdout/stderr).
`okkama ir NAME.ok --format text` also succeeded for the two pending-call sources
and the cyclic-key source. No existing book example was rerun.

Commands, with `B=/Volumes/SamsungSSD/stuff/okkama-work/t-080-vbibleA/release/okkama`:

```sh
OKKAMA_STDLIB_DIR=/Volumes/SamsungSSD/stuff/okkama-work/p-080-vbible/std "$B" check NAME.ok
OKKAMA_STDLIB_DIR=/Volumes/SamsungSSD/stuff/okkama-work/p-080-vbible/std "$B" ir NAME.ok --format text
```

### A-F1 — rat.float can double-round (classification unresolved)

Claim: §5.7 promises the nearest binary64 value. R/rat.rs:258–305 instead
rounds to 34 significant decimal digits with ties to even, then parses that
rounded decimal as binary64. A second rounding can change the result.

Minimal source (`rat-round.ok`):

```typescript
module probe; import "io/stdout" take Stdout; main() is int { let r = rat(9007199254740993, 9007199254740992) + rat(1, (10).pow(40)); Stdout().writeln((r.float() == 1.0).string()); 0; }
```

The exact rational is just above the midpoint between 1 and 1 + 2^-52.
Nearest binary64 is therefore `1.0000000000000002`, so the printed comparison
should be `false`. The deciding implementation first produces decimal
`1.000000000000000111022302462515654`, which parses to `1.0`: inferred output `true`.
Independent exact check, not an Okkama runtime observation:

```python
from fractions import Fraction
from decimal import Decimal, localcontext
r = Fraction(9007199254740993, 9007199254740992) + Fraction(1, 10**40)
print(repr(float(r)))  # 1.0000000000000002
with localcontext() as c:
    c.prec = 34
    d = Decimal(r.numerator) / Decimal(r.denominator)
    print(d, repr(float(d)))  # 1.000000000000000111022302462515654 1.0
```

Reading A: nearest-binary64 is the intended rule and this is a conversion defect.
Reading B: the DECIMAL128-style intermediate rounding is deliberate language
semantics and the table overpromises. No conformance/owner ruling located that
settles the nearest-rounding guarantee. Both text and code were left unchanged.
Runtime confirmation is pending because the mandatory cage could not launch.

### A-F2 — pending receiver: role/bound calls evaluate arguments too early

Intended rule: §12.10 rejects calls on unfinished receivers **before arguments**,
including aliases, roles and bound actions. Direct calls implement this in
C/lowering/body/calls.rs:250–287. The role branch at :288–305 evaluates
`arguments_in` before `CallRole`; the guard is only in the target method entry
(C/lowering/body/mod.rs:874,1844). Bound action calls have the same order.

Minimal source (`pending-role-args.ok`):

```typescript
module probe; import "io/stdout" take Stdout; role R { read(value is int) is int; } object Echo { Echo(); value() is int { Stdout().writeln("argument"); 1; } } object Node does R { has child is Child; Node() { child = Child(self); } read(value is int) is int { value; } } object Child { Child(n is R) { n.read(Echo().value()); } } main() is int { let n = Node(); 0; }
```

Release-generated IR for `Child.new` has this order:

```text
%1: int = call @Echo.value(%4)
%2: int = call.role %0, R.read(%1)
```

`Node.read` begins with `obj.pending` and the trap
`Action "read" on object "Node" was called before its construction completed`.
Thus the argument's output/effects occur before rejection. Expected stdout is
empty; code/IR imply `argument\n` before the pending-construction runtime error.
This output has not been observed in a runtime run in this sandbox.

Bound-action repro (`pending-bound-args.ok`):

```typescript
module probe; import "io/stdout" take Stdout; object Echo { Echo(); value() is int { Stdout().writeln("argument"); 1; } } object Node { has child is Child; Node() { child = Child(self); } read(value is int) is int { value; } } object Child { Child(n is Node) { let action is (int) is int = n.read; action(Echo().value()); } } main() is int { let n = Node(); 0; }
```

Its IR likewise calls `Echo.value` before `call.fn`; creating the closure does
not guard the receiver. This is one finding with two dispatch routes, not two
separate defects. Intended text and implementation were left unchanged.

### A-F3 — accepted cyclic object/variant key has no terminating key walk

Affected claims: §7.6, §8.3, §12.9, §16.9 (recursive keys/finite-value rationale).
C/analysis/registry.rs:619,642,850 accepts this key type. Early self escape is
permitted (C/lowering/body/mod.rs:1705). Minimal source (`cyclic-key.ok`):

```typescript
module probe; enum Link = (end, via(node is Node)); object Node { has link is Link; Node() { link = Link.via(self); } } main() is int { let n = Node(); let m = [n: 1]; m.size(); }
```

The release IR constructs an actual cycle, not just a recursive type:

```text
%3: Node = obj.new Node { link: %1, $pending: %2 }
%4: $variant_Link_0 = variant.new 1 (%3)
obj.init %3, link, %4
obj.init %3, $pending, %0
...
%2: map<Node,int> = map.new [%0: %1]
```

S/ops.rs:429 calls `is_key`; :461–489 walks nested object/variant fields using
an explicit pending stack, with no visited set. Here Node pushes via(Node),
which pushes Node forever. No budget poll occurs inside this helper.
The subsequent `object_key` at :504 has the same cycle problem.
Expected: either a finite key result under defined cyclic-value semantics or an
explicit rejection of cyclic key values; current code implies nontermination
before `m.size()`. No runtime hang was induced or observed.

Reading A: early-self cycles are valid values and the runtime key walk is a defect.
Reading B: map keys are intended to be finite trees (owner decision #1461), but
neither compiler nor runtime enforces that condition for this accepted program.
The assertion that a terminating enum case makes **every** value finite is
therefore disputed; intended text and code were left unchanged pending a ruling.

### A-F4 — operator RHS conversion contradicts the stated exact-type rule

Affected intended claims: §9.3, §14.7; std/operators.ok:12–15 says the right
operand must have exactly the declared type and nothing converts implicitly.
The checker instead uses ordinary action overload resolution and coerces the
argument (C/analysis/check/expr.rs:714–771; C/analysis/check/mod.rs:914).

Minimal source (`operator-boundaries.ok`):

```typescript
module probe;
import "operators" take Adding;
role R { value() is int; }
object V does R { V(); value() is int { 1; } }
object A does Adding<R,int> { A(); plus(other is R) is int { other.value(); } }
object B does Adding<any,int> { B(); plus(other is any) is int { 2; } }
main() is int { let first = A() + V(); let second = B() + 7; first + second; }
```

Own release `okkama check operator-boundaries.ok`: exit 0, stdout/stderr empty.
Both `A() + V()` (concrete-to-role wrapping) and `B() + 7` (any boxing) are
accepted. Under the stated exact-type rule these should be rejected.
Reading A: code is too permissive for operators. Reading B: the intended
restriction means only no implicit **numeric** conversion; the normal role/any
boundaries should apply. The std comment and Bible explicitly state the stricter
rule, but other boundary rules support the second reading. No owner/conformance
ruling located that settles this corner. Text and code were left unchanged.

## Verification environment and limitations

The required caged runtime probe failed before launching Okkama:
`PermissionError: [Errno 1] Operation not permitted: '/bin/ps'`.
Retrying the cage with an escalation request was rejected by automatic approval:
`approval request failed`. Isolation was not bypassed. This prevents observed
runtime outputs for A-F1–A-F3; deciding code and release-generated IR are the
stated evidence. The coordinator owns the final `build.py --check` run, as requested.

## Review completion record

- [x] Built own optimized 0.8.0 binaries first; used own target and this worktree's std.
- [x] Read every assigned EN paragraph and its RU counterpart, including introductions,
  tables, captions, limits and closing summaries; reviewed 185 numbered sections and
  14 introductions in each language.
- [x] Compared section IDs, included-example labels/order, diagnostic text blocks,
  language-version strings and code fences. No code-bearing mismatch remained.
  Inline differences were reviewed: translated placeholders/strings, code typography,
  decade spellings and written ordinals; they do not change rules, names or numbers.
- [x] Checked every extracted language claim using release frontend probes or deciding
  implementation code. Fixed text in paired chapter files; kept intended rules for findings.
- [x] Verified historical Okkama feature dates against tag intervals/implementation commits.
- [x] Recorded four findings with minimal sources, exact static results, code/IR evidence
  and the distinction between observed and inferred runtime behaviour.
- [x] Limited edits to the 28 assigned EN/RU chapter files and this ledger. No commits.
- [ ] Observed caged runtime results: blocked before program launch by `/bin/ps` denial;
  automatic approval rejected the escalation (`approval request failed`).
- [ ] Final `build.py --check`: coordinator's run, explicitly outside this worker's execution.

Static validation: 19 new Okkama `check` probes met their expected accept/refuse results
(11 accept, 8 refuse); two production `build` probes met expectations (one accept,
one lexical refusal); three release `ir` compilations succeeded. Two supplementary
Rust metadata-only compilations succeeded; no Rust/Okkama program execution was used
for those checks. Expected refusals are not test failures. Scratch sources and exact
compiler outputs are in the own target's `probes/`; essential findings are durable above.

`git diff --name-only v0.7.10 -- okkama-rs std conformance` lists only
`okkama-rs/Cargo.lock` and `okkama-rs/Cargo.toml` (release version metadata);
the implementation/std used for the audit matches the stated code baseline.

Supplementary math checks: exact Python fractions give H(10) = 7381/2520,
136 characters for H(160)'s fraction text and 22 digits for 2^70. The exact
rounding counterexample is explained under A-F1. Rust metadata assertions establish
`char::UNICODE_VERSION == (17,0,0)` for the compiler used to build this release;
struct-update and explicit `--cfg test` probes establish the corrected Rust comparisons.
The generic native code `unexpected` is still a stable NativeFailure categorization;
a provider Trap/InvalidState outside that channel is the runtime-error case (§10.11).

Final structural checks: `git diff --check` and allowed-path validation passed.
Evidence path/line bounds and Markdown ledger column counts were checked.
Runtime findings are not presented as observed outputs or as fixed implementation defects.

## Chapter totals (claim occurrences; EN and RU checked together)

| Chapter | Numbered sections read in each language | Claims | ok | text fixed | finding rows |
|---|---:|---:|---:|---:|---:|
| 01 | 10 | 50 | 47 | 3 | 0 |
| 02 | 12 | 39 | 37 | 2 | 0 |
| 03 | 14 | 73 | 60 | 13 | 0 |
| 05 | 14 | 122 | 118 | 3 | 1 |
| 06 | 12 | 129 | 124 | 5 | 0 |
| 07 | 14 | 84 | 76 | 8 | 0 |
| 08 | 13 | 191 | 182 | 9 | 0 |
| 09 | 12 | 145 | 140 | 4 | 1 |
| 10 | 19 | 222 | 212 | 10 | 0 |
| 12 | 14 | 202 | 181 | 19 | 2 |
| 13 | 17 | 215 | 204 | 11 | 0 |
| 14 | 12 | 118 | 114 | 3 | 1 |
| 15 | 12 | 187 | 176 | 11 | 0 |
| 16 | 10 | 187 | 183 | 3 | 1 |
| **Total** | **185** | **1964** | **1854** | **104** | **6** |
