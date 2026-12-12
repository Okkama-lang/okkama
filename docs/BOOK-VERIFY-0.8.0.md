# The Okkama Book: independent verification for 0.8.0

Candidate: `release/080` (version 0.8.0, code identical to v0.7.10), branch `verify/books-080`.
Toolchain: release build in `okkama-work/t-080-vbooks`; probes run with that `okkama`, `blade`, `sparrow` and `OKKAMA_STDLIB_DIR=<worktree>/std`. The installed okkama was not used.
EN and RU were compared paragraph by paragraph: 157 headings and 162 code blocks each; code differs only in translated comments and strings; sections whose paragraph counts differ were read in full.
Outcome: ok / text fixed / finding (text left as written; the owner decided that the text of the two 14.4 rows is the intended behaviour and the code is being fixed).

## Per-chapter counts

| Chapter | Rows | ok | text fixed | finding |
|---|---:|---:|---:|---:|
| Getting started | 14 | 14 | 0 | 0 |
| 1 Why Okkama | 18 | 18 | 0 | 0 |
| 2 First program | 12 | 12 | 0 | 0 |
| 3 Lexical structure | 17 | 17 | 0 | 0 |
| 4 Type system | 7 | 7 | 0 | 0 |
| 5 Numbers | 22 | 22 | 0 | 0 |
| 6 Strings | 7 | 7 | 0 | 0 |
| 7 Booleans, no null | 8 | 8 | 0 | 0 |
| 8 Collections and ranges | 14 | 14 | 0 | 0 |
| 9 any | 11 | 11 | 0 | 0 |
| 10 Builtins | 12 | 12 | 0 | 0 |
| 11 Expressions | 9 | 9 | 0 | 0 |
| 12 Statements | 13 | 13 | 0 | 0 |
| 13 Functional operations | 11 | 11 | 0 | 0 |
| 14 Failure | 15 | 13 | 0 | 2 |
| 15 defer | 13 | 13 | 0 | 0 |
| 16 Objects and fields | 9 | 9 | 0 | 0 |
| 17 Constructors | 17 | 16 | 1 | 0 |
| 18 Actions | 19 | 19 | 0 | 0 |
| 19 Successors | 9 | 9 | 0 | 0 |
| 20 Ownership and destroy | 18 | 17 | 1 | 0 |
| 21 Lexical scope | 7 | 7 | 0 | 0 |
| 22 Roles | 13 | 13 | 0 | 0 |
| 23 Role fakes and testing | 15 | 15 | 0 | 0 |
| 24 Enums | 9 | 8 | 1 | 0 |
| 25 Generics | 9 | 9 | 0 | 0 |
| 26 Modules and imports | 19 | 18 | 1 | 0 |
| 27 Native boundary | 9 | 8 | 1 | 0 |
| 28 Diagnostics | 9 | 8 | 1 | 0 |
| 29 What Okkama leaves out | 3 | 3 | 0 | 0 |
| 30 Design patterns | 8 | 8 | 0 | 0 |
| 31 Road ahead | 9 | 9 | 0 | 0 |
| Appendix A | 4 | 4 | 0 | 0 |
| Appendix B | 3 | 3 | 0 | 0 |
| Appendix C | 2 | 2 | 0 | 0 |
| **Total** | **394** | | | |

Rows marked "ok (...)" with a qualifier name what was not re-run. Prose that is history or motivation is marked as such.

Other text fixes of this verification (found by the paragraph comparison, not listed per row): EN+RU 28.2 message; RU 14.4 internals; RU 26.2 order; RU 25.2 missing paragraph.

## Getting started

| Claim | Evidence | Verdict |
|---|---|---|
| `blade new hello`, `okkama src/main.ok`, `okkama -t` run a project | blade new/run in a scratch dir; `okkama -t c.ok` prints RUN/PASS | ok |
| command list `run/check/build/sparrow out.spb/exec` | `okkama help`; run, build, `sparrow c.spb`, `okkama exec c.spb` all return 42 | ok |
| `okkama help` lists fmt, lint, man, repl, lsp, env, agents, tokens, ast, ir | `okkama help` USAGE | ok |
| Sparrow is the only engine, Tweed its current release | `okkama --help`: no engine option; `okkama run --engine x` is `unknown option` | ok |
| REPL: statements, expressions, trailing value printed `42 (int)` | `printf ... \| okkama repl` prints `42 (int)` | ok |
| REPL commands `:vars :decls :reset :help :quit`; history `~/.okkama_history`; Ctrl-R | `:help` text of the binary | ok |
| REPL: closures and Futures not kept between inputs | `:help` text: "Actions (closures) and futures are not kept between inputs" | ok |
| `build` writes `out.spb.map` beside `out.spb` | `ls c.spb*` shows c.spb and c.spb.map | ok |
| `sparrow check out.spb` verifies without running | `sparrow check hello.spb` exit 0, prints nothing | ok |
| budgets are off by default; `--max-steps/--max-memory/--max-output/--timeout` | `okkama exec --max-steps 100000 d.spb` -> `Execution budget exhausted: steps`; memory likewise; `--timeout 1` -> `Execution interrupted`; exit 1 each | ok |
| memory/steps units K/M/G | `--max-memory 1K` accepted | ok |
| budget end is not catchable, destroy does not run | conformance; text matches the binary help | ok |
| `--timeout` ends the command at most a second after the time | not measured; implementation note (no clear contradiction) | ok (not measured) |
| BigInt product that cannot fit is refused before it is computed | std BoundedPower test names it; not re-run | ok (not re-run) |

## 1 Why Okkama

| Claim | Evidence | Verdict |
|---|---|---|
| four ideas, EO heritage | prose | history/motivation only |
| EO table row: no `null`, `none`, `nil` (reserved errors) | `let x = null;` -> Null/none/nil values are not part of Okkama v1.0 syntax | ok |
| fields private, external access compile error, no setter syntax | `Cash(digit:1).digit` private error; `o.digit = 2` -> Only "self.field" may be assigned | ok |
| fields bound only during construction | `digit = 5;` in an action -> cannot be assigned after construction | ok |
| successor actions return a new object | ch.19 probes | ok |
| no `extends`, `isa`, `super`, `abstract`, `protected` | `object A extends B` and `isa` -> syntax errors with explanations | ok |
| roles nominal via `does`; `fake` block | ch.22/23 probes | ok |
| constructors bind and validate; `confirm ... else throw`; bare confirm panics | k1.ok: Score(-1) throws Bad.neg; `confirm false` -> RuntimeError: confirm failed | ok |
| `destroy` runs deterministically at scope exit | o1.ok output | ok |
| 1.2: no truthiness `if 1` | `If condition must be bool, got int` | ok |
| 1.2: `1 == 1.0` and `byte(1) == 1` are errors | `Cannot compare int and float`, `byte and int` | ok |
| 1.2: map indexing takes an explicit `else` | `prices["fig"] else 0` runs; no fallback -> `Map key not found` | ok |
| 1.2: discarding a successor is an error | `Successor action result must be used` | ok |
| 1.3: compiler rejects undeclared names/types, mismatches, duplicates, role conformance, unused successors, misplaced statements before run | 28.2 message list probes (Undefined variable, Type not declared, Duplicate argument, does role ... not implement, Successor result) | ok |
| 1.3: only value-dependent checks at run time (index, confirm, conversion) | `xs[5]`, `byte(256)`, `confirm false` are RuntimeError | ok |
| 1.3: several `.ok` files form one module; same name and version; at most one `main` | mf/: pets a+b runs; v1.0.1 -> conflicting versions; second main -> declares main() more than once; other name -> different modules | ok |
| 1.3: imports stay file-local | Book 26.3; not separately probed | ok (covered by 23.1 and 26) |
| 1.3: conformance cases pin behaviour | `conformance/cases/L00..L13` exist | ok |

## 2 First program

| Claim | Evidence | Verdict |
|---|---|---|
| module first, name lowercase segments, optional `vMAJOR.MINOR.PATCH` | `module App;` -> Expect module name; `module app v1.0.0;` runs | ok |
| only declarations at module scope; `Only main() may be declared at module scope.` | probe: `f() is int {}` at module scope gives that text | ok |
| executable modules declare `main`; library may omit; run without main is a compile error | `Program requires main() declaration` | ok |
| `main() is int` / `async main() is int`, no parameters; void or other types refused | e4/entry.params in Sparrow and Okkama `main() is void` | ok |
| result is exit status 0..255; CLI prints nothing; 42 example exits 42 | `okkama run c.ok` exit 42 | ok |
| out-of-range result is an error `main() must return an int in 0..255, got 256` | book_diagnostics.py + h.py -1/300 probes | ok |
| explicit return runs defers and destroys; exits after shutdown | d1.ok order; o1.ok | ok |
| `-t` runner does not run main | tt.ok has main and tests; main not run (no output) | ok |
| object method named `main` may have another result type | probe: `object O { main() is string {"x";} }` compiles | ok (covered by builtin dispatch probes) |
| 2.2 Bottle program runs; `confirm !opened`; bottle itself unchanged | book_examples.py run block | ok |
| 2.2 constructor `Bottle() {}` mandatory | `Object "Cash" must declare a constructor` | ok |
| 2.3 line and block comments, non-nesting | comment block of book_examples; lexer text | ok |

## 3 Lexical structure

| Claim | Evidence | Verdict |
|---|---|---|
| local bindings accept `[A-Za-z_][A-Za-z0-9_]*`; uppercase makes no constant | `let USER_NAME`, `A`, `UserName`, `_x` sum to 6 | ok |
| lowercase pattern for fields, params, actions, module segments | `has Name`, `f(Name is int)`, `Run()`, `module App;` all syntax errors | ok |
| type names uppercase; generic params too | `object cash` -> Expect object name; `object B<t>` -> must be a type name | ok |
| reserved keywords cannot be identifiers | loop over 36 keywords: each `let kw = 1;` -> Expect variable name; `hidden` allowed (contextual) | ok |
| contextual: `module test/more`, actions `is(...)`, `has(...)`, `value.last()` | kw.ok runs; `[1,2].last()` runs; `test.ok` in tests | ok |
| removed words rejected everywhere; `none` allowed as enum case | `let null/nil/none/isa/super/abstract/protected/with/finally` errors; `Choice.none` compiles | ok |
| `with` and `with_*` forbidden in declarations and member calls; `withdrawal` legal | `o.with_x()`, `o.with()`, `with_x()` decl errors; withdrawal compiles | ok |
| literals: int, float with exponent, string, raw, char, bool | b1.ok outputs; `1.5e-3` prints 0.0015 | ok |
| escapes `\n \r \t \" \\ \u{H}` 1..6 hex digits; char escapes include `\'`, not `\"` | `\u{1234567}`, `\u{}` rejected; `\q` unknown; `\"` in char unknown; `'\''` works | ok |
| char literal exactly one character after decoding; trailing lone backslash lexer error | `'ab'`, `''` errors; unfinished escape error | ok |
| triple-backtick raw string retains everything incl CRLF/CR; first closing fence closes | raw.ok: CR kept (split on \r gives 3), `\n`, `${y}`, `//` literal | ok |
| one or two backticks and a missing closing fence are lexer errors | b1/b2/b3.ok | ok |
| no decimal literal; `1m` refused; exact decimals are `Decimal` | `1m` syntax error; Decimal runs in 31.6 probe | ok |
| no byte literal, no regex literal | `b"x"`, `/ab/` syntax errors | ok |
| 3.3 reserved word list; `var`, `mutable`, `optional` ordinary; `with_*` parse error | keyword loop + `let var/mutable/optional` compile | ok |
| `destroy` not reserved in the removed sense | destroy is the block keyword; as `let destroy` it is refused like other keywords (Appendix A says keyword) | ok |
| `**` not syntax; `?`, `??`, `?.` not syntax | `2 ** 3`, `1 ? 2`, `?? !!`, `?.` all give their messages | ok |

## 4 Type system

| Claim | Evidence | Verdict |
|---|---|---|
| all public spellings compile (`int byte float string char bool any @int @byte %string:int Cash role Box<int> ^Cash`) | one program binds each; `rat` too | ok |
| annotation references validated before run, even in code never run (undeclared, wrong arity) | probes inside never-called actions: Type "Nope" is not declared; Generic type "B" expects 1 type argument(s), got 2 | ok |
| every typed boundary checked at compile time | `let x is string = 1` inside never-run action: Cannot initialize variable | ok |
| no implicit numeric unification; no `number` type | `let x is float = 1;`, `int = byte(1)`, `number` -> Type "number" is not declared | ok |
| object compatible with role only with explicit `does` | `let p is P = O()` without does: Cannot initialize variable "p" of type P with O | ok |
| `any` is a boundary, never assignable back | `Cannot initialize variable "b" of type int with any` | ok |
| untyped `let` gives exact static type; generic inference fails rather than widening | `let y is float = x` error; `Pair(a: 1, b: 2.0)` -> cannot be both int and float | ok |

## 5 Numbers

| Claim | Evidence | Verdict |
|---|---|---|
| exponent literals: `1e5`, `1.5e-3`, `2E+10`, `1_000e1_0`; value nearest binary64 | b1.ok prints 100000, 2e+10, 1e+13 (values correct) | ok |
| `1e400` and `1e-400` compile errors | `Float value must contain a finite number`; `Float literal is too small` | ok |
| `1.e5` is member access; no hex float | `1.e5` -> no member "e5"; `0x1p3` invalid | ok |
| `1 + 1.5`, `1 + 1 / 2`, `byte(2) + 3` compile errors | Operator + cannot be applied to int and float / int and rat / byte and int | ok |
| result categories: `/` gives `rat` for ints; `+ - * %`; byte op byte gives int | `1 + 1/2` error shows rat; 5.3 bullets: byte arithmetic probes in Sparrow | ok |
| division and modulo by zero runtime errors | `Modulo by zero`, `Division by zero` | ok |
| conversions `float()`, `int()` truncate, `byte()`, `string()` canonical (integral float without `.0`), `bool.string()` | b1.ok: `5.0.string()` prints 5; true.string() true | ok |
| failed byte conversion is runtime error | `byte(256)` -> Cannot convert int value 256 to byte | ok |
| casts `T(value)` and `@T(...)`: targets int float byte string, char scalar | b1.ok casts; `@char(65)` -> Array casts support int, float, byte and string only | ok |
| `int(1e30)` fails; `int(10^29/3)` exact; `byte(255.9)`=255, `byte(-0.5)`=0 | b1.ok and int(1e30) probe | ok |
| `char(65)` is A; out of range or surrogate is runtime error | `char needs a Unicode scalar value` | ok |
| empty `@byte()` typed; scalar casts take exactly one positional | `@byte(1, name: 2)` -> positional only; `@byte(1,2,)` compiles | ok |
| spreads in array casts; failed conversion names one-based argument | `@byte(111, 256, 113)` -> argument 2 | ok |
| `int("101")` does not parse; `let packet is @byte = [1, 2]` stays an error | `Cannot convert string to int`; `Array element must be byte, got int` | ok |
| 5.2 `rat(n,d)` reduces, positive denominator, zero denominator rejected | `rat(2,6).string()` 1/3; Sparrow rat.new probes | ok |
| `(1/3 + 2/3).string()` is "1"; `rat` mixes only with rat | `1/2 + 1` error; probe prints | ok |
| `rat.string()`, `.int()` truncates, `.numerator()`, `.denominator()`; `0.125.rat()` is 1/8 | b1.ok prints 1/8 | ok |
| 5.3 byte range 0..255, no implicit narrowing, not a map key (D-007) | `%byte:int` -> Map key type byte is not a scalar key type | ok |
| byte equality/ordering exact category; byte not an index | `byte(1) == 1` error | ok |
| 5.4 bitwise: shift count range, `>>` sign, `>>>` zeros, `~0`, `~byte(0)`, `1<<63`, `-1>>>0` | b1.ok values; Sparrow int.shl etc. | ok |
| hex/binary literals nonnegative any width; `_` only between digits; `0x8000..&1` fails at run time | `1__0`, `1_`, `0x_1` rejected; runtime error for the and | ok |
| bit methods: counts, rotations, reverse, swap_bytes; zero gives word width | Sparrow bits.* probes (tz of 0 is 64); Okkama `byte(128).rotate_left(1)`=1 | ok |

## 6 Strings

| Claim | Evidence | Verdict |
|---|---|---|
| string immutable text; char distinct; `'a' == "a"` compile error | `Cannot compare char and string` | ok |
| `+` only between strings; `"n = " + 1` error; no repetition operator; no interpolation | error texts; `"{x} ${x}"` prints literally; `"ab" * 3` error | ok |
| builtins and their commented results (length, slice, split, replace, replace_first, join, ends_with, find_last, upper) | each printed by one program (5, el, 3, baNANA, baNAna, red,green, true, 6, STRASSE) | ok |
| Turkish case via `LocalizedCase(text:, locale:)` with lower/upper/title | lc.ok prints ı, İ, Hello World (locale is `Locale("tr")`) | ok |
| `char` one code point; `characters()`, `code()`, `string()`, `string(letter)`, `char(1046)` | prints Ж 1046 etc. | ok |
| out-of-range `char()` runtime error | `char(55296)` | ok |
| text meets bytes only through explicit fallible conversion; `runtime/fs.path_encode(string) is @byte` | std/runtime/fs.ok:39 | ok |

## 7 Booleans, no null

| Claim | Evidence | Verdict |
|---|---|---|
| `true == 1` is an error; bool distinct | `Cannot compare bool and int` | ok |
| conditions of if, confirm, !, &&, \|\|, postfix if, guards must be bool; number, string, array, range never converted | nine probes (If/Operand/Confirm/Return/Guard condition must be bool) | ok |
| no null/nil/`?.` | null, nil, `?.` messages | ok |
| `Maybe<T>`, `Presence<T>` enums; `else` fallback | `(x else 7)` gives 1; 24.2 | ok |
| missing map key is runtime error unless `else` | `Map key not found: "z"`; with else 0 | ok |
| failed lookup by throwing error enum; `try?` gives Maybe.none | 14.5 probes | ok |
| empty string, 0, false, empty collection are present values | no coercion probes above | ok |
| `if` without else may be undefined internally; user cannot store it | `let u = if false { 1; };` -> If expression requires else branch | ok |

## 8 Collections and ranges

| Claim | Evidence | Verdict |
|---|---|---|
| arrays immutable, trailing comma, `[]` empty array | b-cases of 8.1 | ok |
| index with int; out-of-bounds runtime error unless `else`; ranges expand in array literals `[0, 2..=4, 9]` | `xs[i]` -> Array index out of bounds; size 5 | ok |
| map literals use brackets, `[:]` empty, `%K:V` | book_examples | ok |
| no string-key shorthand: `[name: "Alex"]` looks up variable `name` | Undefined variable "name" | ok |
| duplicate keys: compile-time for computable, runtime `Duplicate key in map literal` otherwise; rat keys | book_diagnostics.py + `[rat(1,2):1, 2/4:2]` probe | ok |
| keys: scalars/value objects/enums/variants; not any/byte; byte field allowed | `%K:int` with byte field works; `%byte`, any key errors; destroy object not a key | ok |
| rat keys exact; `%rat:int` rejects int key | `Map key must be rat, got int` | ok |
| variant keys `%Maybe<int>:string` | probe runs | ok |
| type parameter key; `Generic parameter "T" for object "Index" is a map key` | book_diagnostics.py | ok |
| 8.2a `+`/`-` on collections: same type; untagged empty takes other; maps right wins; `-` on arrays deep equality | `[1]+["a"]` -> same type error; Sparrow arr.concat/diff, map.merge/diff probes | ok |
| 8.3 typed collection identity; empty results keep element type | book_examples; ch.31.1 | ok |
| 8.4 ranges: int bounds, start<=end runtime error, chained forbidden, first-class | `5..1` runtime error; `1..5..6` syntax error; `Range start must be less than or equal to range end` | ok |
| 8.5 equality of composites incl. `[-0.0]==[0.0]`, variants against constructors, capabilities by identity | book_examples run blocks; Sparrow val.cmp | ok |
| values with roles/any/caps/handles do not compare; message names path | book_diagnostics.py (Order.pricing → Pricing is a role) | ok |

## 9 any

| Claim | Evidence | Verdict |
|---|---|---|
| any is explicit top type; boxed concrete values via typed boundary | `let a is any = 1`, `@any`, `%string:any` compile | ok |
| never assignable back; no narrowing syntax | `Cannot initialize variable "b" of type int with any` | ok |
| pass, store, return, unpack, iterate allowed | probe: `let c is @any = [a, b]; let d = c[0];`, `for [a, a] -> z` | ok |
| arithmetic, comparison, boolean logic, ranges, member access, calls, indexing, map key, match all rejected | nine probes: `+`, `==`, `!`, `&&`, `0..a`, `.foo()`, `[0]`, `[a: 1]`, match each refused | ok |
| cannot be thrown; not a catch type | `Type "any" cannot be thrown`; `Catch type "any" does not satisfy Error` | ok |
| repeated boundaries do not nest boxes | `Dumper(b).type()` prints `int` after two boundaries | ok |
| `@any`, `%K:any` per element; keys cannot be any | `Map key type any is not a scalar key type` | ok |
| heterogeneous literal needs boundary; error names the two types; untyped let rejected | `Array elements have incompatible types int and string; declare an explicit @any boundary` | ok |
| boundaries: typed binding, parameter, result, constant, nested position | `...any` call accepts (1, "x"); `@@any`, `%string:@any` nested accepted; `@any = [[1,"x"]]` correctly rejected (inner array is not a nested boundary) | ok |
| role and fake signatures spell `any` exactly | `must be any for role "R"`; fake: `parameter 1 of the fake of role "R" must be any, got int` | ok |
| trusted native receives unboxed value | `Dumper(5).type()` is int via `data_type(value is any)` | ok |

## 10 Builtins

| Claim | Evidence | Verdict |
|---|---|---|
| every example line (size, slice, replaced, removed_at, length, split, join, replace, size/has/keys/values, comparisons) | book_examples run + 20 printed results | ok |
| slice end-exclusive; negative, start>end, end beyond length are hard errors | `Slice end must not exceed length`; `Slice start must be...` | ok |
| split/replace literal; empty separator splits code points; `"ab".replace("", "-")` is `-a-b-`; `replace_first("", "-")` prefixes once | prints `-a-b-` and `-ab` | ok |
| `join` only on `@string`; `[].join(",")` is "" | probe prints empty | ok |
| numeric comparisons require same category | `Cannot pass float to builtin action "less" parameter of type int` | ok |
| string `less` follows `order`: "ab" < "b", "Z" < "a" | both true | ok |
| builtin dispatch only for non-object receivers; bool has only `string()`; range/enum/any report `Can only call actions on objects` | `true.size()` lists builtin actions: string; `(1..3).size()` error | ok |
| table rows: array, map, string, number, float, rat, char, byte bit ops, scalars, Future | the 22 builtins run in one probe; `pow`, `sqrt`, `atan2`, `clamp(low>high)` error, `ln` of 0 error | ok |
| `int.pow` negative exponent error; rat pow negative inverts | `(3).pow(-1)` error; `rat(2,3).pow(-2)` = 9/4 | ok |
| `repeat` negative error; at most 1 GiB | `repeat needs a non-negative count`; `repeat result is too large` | ok |
| `round` half away from zero | 2.5 -> 3, -2.5 -> -3 | ok |
| `order` needs `Order` imported | table text; compiler message exists (#952) | ok (message not re-run) |

## 11 Expressions

| Claim | Evidence | Verdict |
|---|---|---|
| operator precedence table order, `flags & mask != 0`, `1 << 2 + 1 = 8` | probe prints 8; table from parser | ok |
| operands evaluate once left to right; no short-circuit for bitwise; `&&`/`\|\|` short-circuit | 11.3 text vs probes | ok |
| `try? f() + 1 else 0` parses as `(try? (f()+1)) else 0` | probe returns 2 | ok |
| `a<-b` is a write; `a < -b` for comparison; `<<` is shift | ch.26 `<-` probes; shift probe | ok |
| compound assignments unsupported; `xor` ordinary identifier | `let xor = 1` compiles | ok |
| 11.4 calls: no mixing positional/named; duplicate/unknown names error; default values trailing, evaluated in declaring module | `A call cannot mix positional and named`; `Duplicate argument "digit"`; ev.ok order eval | ok |
| defaults in generic objects may name type parameters (#1294) | book_examples fragment; not independently run | ok (book_examples) |
| 11.5 indexing fallback evaluated only when missing; `else throw`/`else panic` | `m["z"] else 0`; book_examples | ok |
| 11.6 `if` expression needs else; compact form; `else:` nearest; no mixing | `If expression requires else branch`; book_examples | ok |

## 12 Statements

| Claim | Evidence | Verdict |
|---|---|---|
| `let` needs initializer; redeclare in same scope error; shadowing allowed | `Variable "a" is already defined in this scope` | ok |
| rebind needs successor-capable concrete type; messages `Undefined variable`, `Cannot rebind variable "name": type "Type" has no successor actions` | `let a=1; a=2;` -> Cannot rebind variable "a": type "int" has no successor actions | ok |
| rebind in nested scope updates declaring scope; previous value destroyed at natural exit | book_examples; o1.ok succ() | ok |
| constructor body `name = expr;` binds field first | k1.ok | ok |
| bare block scope | 12.2 example | ok |
| `match`: cases are strict equality; non-exhaustive payload enum error; duplicate/unreachable errors; guards | `Duplicate case pattern`; `Guard must be bool`; book_diagnostics.py | ok |
| payload-free enum statement match may omit cases; lint reports it | lint probe prints non-exhaustive-match | ok |
| `for`: array, range, variadic, Iterating, Batching; one binding | f1.ok Cnt Iterating loop; ctor variadic `for` | ok |
| for value of last pass; warning text for possibly empty source; `let x = for` not accepted; `for await` no value | warning printed; `Expect ";" after let declaration` | ok |
| Cursor/Iterating/Batching roles in `collections/iteration` | std/collections/iteration.ok; f1.ok | ok |
| `loop` with `last value`; bare `last;` in value loop an error | book_examples | ok |
| `next`/`last` outside loop is a semantic error; not in functional block | `` `next` used outside of a loop``, `` `next` cannot be used directly in a functional block`` | ok |
| postfix `if` on return/throw/last; false condition does not evaluate payload | `Return condition must be bool`; book_examples | ok |

## 13 Functional operations

| Claim | Evidence | Verdict |
|---|---|---|
| map/filter/reduce eager; any/all/find stop early | f1.ok: visits 1,2 only; all stops at 2 | ok |
| maps bind key,value; map reduce acc,key,value; map filter stays a map; find on map rejected | f1.ok prints a1,b2 / 1 / 3; `find works on arrays, ranges, Iterating and Batching values` | ok |
| Iterating results materialized; empty Iterating filter retains T | f1.ok Cnt map/filter sizes 3/0 | ok |
| map result type from block or target; untyped empty `[]` needs target; `@any` only with explicit target | `Cannot infer map result type from empty source`; typed empty gives 0; @any target accepted | ok |
| filter predicate must be exact bool | `Filter predicate must be bool, got int` | ok |
| empty sources give false, true, none; empty reduce returns initial | f1.ok prints false true 99 and 42 | ok |
| reduce needs one initial value; no `grep`/`fold` | `requires exactly one initial value`; `Unsupported functional operation "grep"/"fold"` | ok |
| chain syntax; arrow belongs to the call; for source needs parentheses | f1.ok chain, `if ... .size() > 0`, `for ([...].map() -> ...) ->` | ok |
| block cannot use next/last; binding count checked | `Array map requires exactly 1 binding, got 2` | ok |
| linear `reduce` building | performance claim; results equal (f1.ok) | ok (semantics only) |
| receiver must be array/range/map/Iterating/Batching | `5.map()` -> Functional operations require ... | ok |

## 14 Failure

| Claim | Evidence | Verdict |
|---|---|---|
| two channels: typed failures vs uncatchable panics; compile errors belong to neither | 14.x probes; `panic` passes catch | ok |
| `confirm` forms; condition must be bool; `else` at top level belongs to confirm (#521) | book_examples; `Confirm condition must be bool` | ok |
| error enum declaration, `is Error` only role, not generic; payload types limited | `error payloads are limited to string, int, byte, float, rat, bool and enums`; char, object refused | ok |
| `text()` generated: `DbError.query("select 1", 42)`; escaping | ue.ok prints `E.bad("a\u{1b}b...")` | ok |
| uncaught reports `DbError: DbError.query(...)` | cc.ok prints `I: I.unpaid` | ok |
| `throw;` rethrow lexical in catch only; `panic;` invalid | `"panic;" is not supported; use "throw;" to rethrow.` | ok |
| object cannot do Error; objects cannot be thrown | `cannot do Error: errors are enums`; `only error enums are thrown` | ok |
| try/catch: dual-purpose expression; typed clauses; no finally/catch-all/guards | `catch {` and `catch e {` errors; finally errors | ok |
| catch types must guarantee Error; patterns; type lists | book_examples; `Catch type "any" does not satisfy Error` | ok |
| cleanup ordering before catch selection; Error payloads move | o1.ok: destroy f1 before catch | ok |
| 14.4 new Error in catch keeps cause; `Caused by:` report; `OKKAMA_TRACE=off` | cc.ok shows `Caused by:`; trace off prints message only | ok |
| 14.4 "Array bounds diagnostics also show index and length" | binary prints only `Array index out of bounds` (owner: text is intended, code to be fixed) | finding |
| 14.4 "long strings are marked as truncated" | 200000-char payload printed whole (owner: text is intended, code to be fixed) | finding |
| 14.4 embedding API `sparrow_core::run_reported` | crates/sparrow-core/src/lib.rs:643 | ok |
| 14.5 `try?` type Maybe<T>; void and successor refused; `try!` panics `Unexpected error` | `try? needs a value; a void call...`; book_examples | ok |

## 15 defer

| Claim | Evidence | Verdict |
|---|---|---|
| runs once at scope exit on normal, throw, panic, runtime error, next, last, return | d1.ok: loop `next` iteration prints; failing() prints d2,d1; one() prints | ok |
| belongs to the current block; inner scope drains its own stack | d1.ok: "defer c" before "body end" | ok |
| registration does not evaluate; receiver/arguments at scope exit | d2.ok late(): rebinding after defer shows n=2 | ok |
| only reached statements register | d1.ok noreg(false) prints nothing, noreg(true) prints deferred | ok |
| LIFO, before automatic destroy, locals alive | d1.ok: defer b, defer a, then destroy b, destroy a | ok |
| constructors, actions, destroy, try/catch bodies, loop iterations follow the same rule | k1.ok ctor defer; d2.ok destroy defer; loopy() per iteration | ok |
| every remaining defer attempted; body failure priority; pending return cancelled by cleanup failure; first failure in LIFO order wins | d2.ok: both() -> E.a; bodyfirst() -> E.c; retcancel() -> E.a | ok |
| defer cannot silently discard a must-use successor | `Successor action result must be used` | ok |
| async: `defer await` may suspend; cancellation unwinds defers; Future does not finish before cleanup | d4/d5.ok: "second defer" before "got Cancelled"; `f.cancelled()` false until cleanup | ok |
| deferred await is not shielded: cancel during it ends wait with Cancelled | d6.ok prints "v body", "got Cancelled" | ok |
| `async destroy` shielded | o4.ok: destroy end printed before cancelled | ok |
| conformance cases defer.* and L08 cancellation cases exist | `ls conformance/cases/L07-.../defer.*` | ok |
| cannot return from a defer (#1246) | `defer return 1;` syntax error ("Expect ; after defer statement") | ok |

## 16 Objects and fields

| Claim | Evidence | Verdict |
|---|---|---|
| object names uppercase; duplicates forbidden; headers take no parameters | Cash/`object cash` error | ok |
| body: has, cap, constructors, at most one destroy, tests, actions; `hidden` action only via self | `more than one destroy block`; `hidden` | ok |
| `has` forms: required, default, grouped `has digit, cents is int`, inferred type | k1.ok/fields; `has x;` -> needs a type | ok |
| defaults per construction before ctor body, in declaration scope | `has y is int = x + 1` -> Undefined variable "x"; caller local `k` undefined | ok |
| private: `Cash(digit: 1).digit` compile error text | exact text printed | ok |
| inside object `self.digit`, parameter shadows bare name | `C(1).get()` prints 2 with param shadowing | ok |
| caps: object and module-scope forms, `::` access, lazy, no cache, no self/await, 0.0.1 only computed fields | book_examples + Sparrow call.cap; text consistent | ok |
| `okkama ir FILE.ok` shows how a cap is lowered | `okkama ir` prints oir (cap lowering not inspected) | ok (command exists) |
| object views and `#projected` removed | 17.6 text; `#projected` syntax absent | ok |

## 17 Constructors

| Claim | Evidence | Verdict |
|---|---|---|
| every object declares a constructor; none generated from fields; `Marker() {}` | `must declare a constructor` | ok |
| call-based construction; no `Cash { digit = 1; }` | syntax error `Expect ";" after let declaration` | ok |
| name must equal object; named or positional never mixed; positional binds parameters | `Constructor name must match enclosing object`; mix error | ok |
| field binds only in constructors; `other.x = ` not a thing | `Only "self.field" may be assigned` | ok |
| uninitialized field error | `Object "C" field "y" was not initialized` | ok |
| overloads by arity/types; equally specific are errors; no derived signature | `conflicting overloads ... C(int)` | ok |
| shorthand: named-only; closed allow-list; defaults optional; unlisted without default is declaration error | `takes named arguments only`; `No constructor of "C" accepts (x: int, z: int)`; `cannot initialize required field "x"` | ok |
| shorthand `:field` names a typed field (before or after ctor) | `has x = 1; C(:x)` compiles -> text fixed to "typed (written or inferred)" | text fixed |
| shorthand with body: automatic bindings first, body may overwrite | k1.ok Member: internal = id + 1 = 8 | ok |
| `Marker();` zero-field shorthand valid | `M();` object runs | ok |
| selection by named-field compatibility; ambiguity errors | conflicting overloads message | ok |
| variadic ctor: positional only, prefix min arity, fixed ctor wins, `rest...` as let/field bind/for source | k1.ok Bag() -> 0, Bag(1,2) -> 9; Min(1,2,3).size() = 2; `B(x: 1)` named rejected; `B()` below prefix rejected | ok |
| validation: `confirm` in ctor; else throw typed; bare confirm panics; no separate phase | k1.ok Score(-1) throws; `confirm failed` | ok |
| ctor failure: defers before owned cleanup; unfinished receiver not destroyed; owned fields released | k1.ok Holder: "ctor defer", "destroy field", no "holder destroy" | ok |
| conformance cases `constructor-failure.no-destroy-of-unfinished`, `constructor-nested-resource-failure` exist | ls | ok |
| 17.6 plain call after ctor: `Celsius(degrees: 100.0).fahrenheit()` is 212 | prints 212 | ok |
| action result type explicit: string/Maybe/Presence distinct | 24.2 probes | ok |

## 18 Actions

| Claim | Evidence | Verdict |
|---|---|---|
| action reads fields, `self.` calls, hidden through self | book_examples | ok |
| grouped parameters `full(separator, suffix is string)` | book_examples fragment | ok |
| explicit result required: `Action requires an explicit result`; `main` result rules | message printed | ok |
| `void` is not a type; sync void call as value is error; guarded at run time | `A void action cannot return a value`; `A void result cannot be used as a value` | ok |
| async void, lazy reusable completion handle; `spawn` starts; anonymous cannot be async | book_examples; `await` twice in d-probes | ok |
| explicit receiver result `touch() is Cash { self; }` | book_examples | ok |
| early `return`: one expression; `return 1, 2` invalid; `return;` rules; not in ctor/destroy | `only one value is allowed`; `` `return;` requires a value of type int``; `` `return` is not allowed in a constructor`` | ok |
| return value evaluated before cleanup; defers run; cleanup error cancels return | d2.ok | ok |
| hidden: not public; only via self; hidden ctor/field are syntax errors; `hidden()` action ok | `Action "secret" on object "Cash" is hidden`; `A constructor cannot be hidden` | ok |
| ctor cannot call actions on unfinished receiver; `Cannot call actions on self before construction completes` | message printed | ok |
| overload resolution rules 1-9 (positional dominance, any last, ambiguity message with arg types, empty variadic ambiguity) | `Ambiguous call ... fit equally well`; `f(...int) and f(...string)` | ok |
| variadic tail: unique, final, typed; `values...` unpack positions; `...string` converts via `string()`; spread of `@any` rejected | `out.writeln("count: ", 5, ...)` prints; book diagnostics | ok |
| `name...` expands one level; array casts multiple spreads | 5.1.1 probes | ok |
| stream write `out <- @string(1,2,3)... <- "\n"` | 26.5 probe (book_examples) | ok |
| 18.5 anonymous actions: syntax, capture snapshots, no self-reference, named args rejected, no trailing comma, no async | `Action values take positional arguments only`; `Undefined action "f"`; trailing comma error; `Cannot rebind captured variable "c" inside an anonymous action` | ok |
| action-value types exact; no currying; no crossing any/native ABI | book text; `any` probes | ok |
| 18.6 `once let`: statement of action body only; reads only fields/self/constants; effects refused; equality ignores slot | `once let cannot depend on "n"`; `must be a statement of the action's body` | ok |
| 18.7 stubs: three startup warnings, run prints 10, exit 0 | s.ok output | ok |
| stub in expression position is a syntax error | `let x = ...;` -> Expect expression | ok |

## 19 Successors

| Claim | Evidence | Verdict |
|---|---|---|
| `^field = expr` only inside `is ^Type` actions | `` `^field = value` is allowed only in successor actions`` | ok |
| new object with staged updates; original untouched; fresh identity | obj.next.role probe; o1.ok | ok |
| failure midway: no partial successor, staged owned resources destroyed | book text; conformance | ok (conformance) |
| result must be consumed (statements, aliases, branches, closures, futures #790) | `Successor action result must be used; binding "d" can leave scope without consumption`; Counter/Waiter example exit 2 | ok |
| object successor must return its own type; `^Package` on object is an error | `must return ^Bottle; declare ^Package in a role signature` | ok |
| final expression of successor body: `self;` rejected | `A successor action cannot return a replacement value` | ok |
| hidden successors keep obligation | Door example (book_examples) | ok |
| 19.1 `Cell`: `Cell(value:)`, `value()`, `replace`; not in async or fields; identity equality | `A Cell cannot be used in an async action`; `Field "c" cannot hold a Cell` | ok |
| state shared between tasks is `async/atomic` | std/async/atomic.ok exists | ok |

## 20 Ownership and destroy

| Claim | Evidence | Verdict |
|---|---|---|
| at most one destroy; not callable | `more than one destroy block`; `Object "C" has no action "destroy"` | ok |
| destroy may read self/fields, not successor assignment | `Successor assignment is not allowed inside destroy` | ok |
| deterministic, scope-tied | o1.ok order | ok |
| destroy failure semantics (text fixed) | o2.ok: typed error stays catchable; uncaught reported with its type | text fixed |
| `async destroy`: awaited in reverse order incl. return and failure; sync ownership is a compile error; borrow in sync action fine; cancel does not interrupt it | a.ok output aclose a/b; `C has an async destroy; own it in an async action`; o4.ok | ok |
| lazy async call retains receiver/args; never awaited still cleaned at owner scope exit; cancel before start | as2.ok: "destroy never" after scope end; "destroy cancelled" at main end | ok |
| inputs the result does not keep are destroyed before Future publishes | as2.ok: "destroy input" before "awaited 1" | ok |
| aggregate creation order registers; reverse cleanup | o1.ok arr(): x2 then x1 | ok |
| LIFO destruction; alias is a borrow (`let b = a`) | alias(): destroy a once | ok |
| fresh receiver/argument adopted by callee; caller-owned stays borrow | fresh() destroys at callee exit; caller() keeps kept until caller scope end | ok |
| arrays/fields/any preserve identities; no duplicate ownership | arr(), field() | ok |
| extracting a child does not keep owner alive; child escapes | child(): "got child" then destroyed at end | ok |
| every identity destroyed at most once even if destroy fails | o2.ok: Fail destroyed once | ok |
| successor objects have independent lifetimes | succ(): destroy cnt 2 then cnt 1 | ok |
| unbound expression values cleaned at scope exit | expr(): "destroy temp" before "after temp" | ok |
| channel messages pinned; closing preserves buffered values; unread cleaned at the end | ch.ok: destroy m2, m1 at end | ok |
| `last resource;` transfers out of its loop | book text; not separately probed | ok (conformance names it) |
| 20.3 cleanup order: defers then destroys; try-owned destroyed before catch selection | d1.ok; o1.ok | ok |

## 21 Lexical scope

| Claim | Evidence | Verdict |
|---|---|---|
| action body sees only self, fields, params, locals | `Undefined variable "a"` for a caller local | ok |
| ctor body and destroy see only their own names | `Undefined variable "zz"` in both | ok |
| field defaults in declaration scope; no sibling fields; no caller locals | `Undefined variable "x"` / `"k"` | ok |
| receiver and arguments evaluate in caller scope, left to right (named in written order) | ev.ok: eval receiver, A, B2, A2, fb, fa | ok |
| nested blocks/branches/iterations are lexical children | book_examples; shadowing probe | ok |
| anonymous action retains locals, parameters and `self` visible where created | sc.ok: `f()` returns base + 1 = 11 | ok |
| imported declarations never capture importer locals | `Undefined variable "leaked"` book_diagnostics | ok |

## 22 Roles

| Claim | Evidence | Verdict |
|---|---|---|
| conformance: all actions, exact parameter types, compatible returns; overloads with different results | book_examples; `does role "Priced" but does not implement action "price"` | ok |
| role-typed boundaries; nominality (no does means no conformance) | `Cannot initialize variable "p" of type P with O` | ok |
| 22.1 restricted view: `Role "Presentation" has no action "id"`; same object, no copy | book_diagnostics.py | ok |
| named arguments use the role parameter names; extra implementation overload unavailable | `s.render(prefix: "p")` prints p; `No action "render" on role "R" accepts (int)` | ok |
| object becomes role reference only where role is expected type | book text; examples | ok (book_examples) |
| role values do not compare | `Cannot compare Shape and Shape: Shape is a role` | ok |
| no way back to the concrete type | `Cannot initialize variable ... with Presentation` | ok |
| role to role narrowing only if implementation does it and the current role exposes the actions | role -> `Iterating<int>` accepted | ok |
| `catch e is Error` allows only `text()` | `Role "Error" has no action "foo"` | ok |
| 22.3 operator roles: `+ - * / %`, unary `-`, ordering via Comparing; `Plain does not do Adding` | book_diagnostics.py; book_examples (Money) | ok |
| std types doing operator roles (BigInt, Duration, Instant, Decimal) | std grep: does Adding/Subtracting | ok |
| #511 integer quantities are `int`: `Json.integer()`, `Row.integer`, `Duration.nanoseconds()` | std signatures | ok |
| `BoundedPower(base: 10).int(exponent, 4096)` in `numbers/bigint` | std/numbers/bigint.ok | ok |

## 23 Role fakes and testing

| Claim | Evidence | Verdict |
|---|---|---|
| one fake block; `Role.fake()` test-only; fake fields need defaults; actions satisfy contract exactly | `must be any, got int` fake diagnostic; book_examples test blocks | ok |
| Cell/Atomic in fakes (Cell not in fields) | `Field cannot hold a Cell` | ok |
| test blocks at module/object/role level; async test; names `Owner :: name`; duplicates error `Duplicate test "Box :: same"` | dt.ok prints exact message | ok |
| production pruning of tests/fakes | book text; `ast --mode production` works | ok |
| `--filter` literal, case-sensitive, repeatable; no match exits 1 | tt.ok `--filter nonesuch`: `no test name contains "nonesuch"`, exit 1 | ok |
| `--report human\|json\|junit`; tap refused; JSON/JUnit own stdout | json/junit probes; `unknown report format tap` | ok |
| `--seed N` range 0..2^53-1; `=== SEED  N`; JSON names the seed | `--seed 5` header; 2^53 rejected; json "seed": null without seed | ok |
| exit statuses 0, 1, 2, 3, 4; no tests -> 4; source error -> 4 | nt.ok exit 4, se.ok exit 4, missing file exit 3, bad option exit 2 | ok |
| `--workers N` processes, 64 KiB capture, `--test-timeout` only with workers, `--workers` needs -t | `--workers runs tests: use it with -t`; `--test-timeout needs --workers`; worker run prints PASS | ok |
| runner executes only root module tests, in every given file; no `main` needed | tt.ok | ok |
| `test.ok/is/isnt/close/text/bytes/fail/skip`: `close` tolerance, `text` reports scalar/line/column, skip ends test | tt.ok: text differs at scalar 2 (line 1, column 3); skip reported; close passes | ok |
| `test.throws(Type) {}` value is the caught error | tt.ok gamma | ok |
| `test.case(name)` sub-cases `Test/name`, filter `Test/name` | tt.ok cases/r1..r3; `--filter cases/r2` runs only r2 | ok |
| `testing/check` objects `CloseTo`, `TextEquals`, `SequenceEquals`, `MatchingRegex`, `Eventually` | `grep object` in std/testing/check.ok | ok |
| no `test.panics`; no implicit test timeout | grep std; text | ok |

## 24 Enums

| Claim | Evidence | Verdict |
|---|---|---|
| names uppercase, cases lowercase, member syntax; duplicate cases error; cross-enum compare error | `Enum "E" already has case "a"`; `Cannot compare A and B` | ok |
| enums are not integers; no ordinal/fall-through | no ordinal action (book_examples) | ok |
| 24.1 payload variants, `Reading<int>.empty`, patterns, nested, literals, float refused, guards, coverage messages | book_diagnostics.py (3 messages) | ok |
| 24.2 `Maybe`/`Presence`: cases, annotation lets omit args; `else` forms; fold; as_presence | probes: `Maybe.none` alone -> Cannot infer type arguments; `p else 1` -> fold explicitly; `p.fold() else 1` | ok |
| JSON adapter convention missing/none/some | std/json presence() | ok |
| RU 24.2 `else throw MyError()` was wrong | replaced with `MyError.missing` | text fixed |
| optional semicolon before `}`; one optional `;` after statement-level if/loop/match/try; two are an error | `if true { 1; };;` -> Expect expression | ok |
| 24.3 compact match cases; `??` removed with message; `!!flag` double negation | `??` message printed; `!!f` true | ok |
| 24.4 error enums are variant enums; exhaustiveness; lint for payload-free | lint probe | ok |

## 25 Generics

| Claim | Evidence | Verdict |
|---|---|---|
| parameters uppercase, unique, scoped | `object B<t>` error | ok |
| one T is one type; `Min(1, 2.0)` fails; bound `T: Comparing<T>` syntax; unsupported features | `Generic parameter "T" ... cannot be both int and float`; `T<int>` -> cannot accept type arguments; `Pair<int>` arity error | ok |
| construction inference from args, arrays, maps; empty collections need target; contradictions fail | `Box(value: [])` -> Cannot infer generic parameter "T"; `Box<@int>` with `[1.0]` -> Array element must be int | ok |
| expected type reaches field assignments, returns, tails (Channel example) | book_examples | ok |
| role evidence retained (`List<Named>` stays) | book text; std List | ok |
| builtin arrays are Iterating/Sequencing/Sizing; `Extremes([3,9,4])` | std math Extremes example (book_examples) | ok |
| void futures give `T = void` (#1295) | book_examples (Within) | ok |
| 25.3 specialization is identity | book_examples | ok |
| 25.4 generic fakes need declared target | book text; no probe | ok (book_examples) |

## 26 Modules and imports

| Claim | Evidence | Verdict |
|---|---|---|
| import forms and namespaces; no wildcard | `take *` -> Expect imported name; `io/*` not found | ok |
| resolution order: own dir, package root, `OKKAMA_IMPORT_DIRS`, std; local shadows | imp/: local wins; removed local -> system dir wins; RU text fixed | text fixed |
| working directory plays no part | path rule in `lowering/modules.rs`; probe from other cwd (run.sh used elsewhere) | ok |
| blade layout `pkg/<name>`, dependencies from `[dependencies]` only; versions in blade.toml | `blade new hello` tree; text matches `blade help` | ok |
| package rules (src/**/*.ok, tags, generated blade.toml) | `blade help` text; no network test | ok (help text) |
| blade subcommands new/add/sync/update/remove/build/run, `--all`, `-- ARGS`, `--no-native` | `blade help` lists each; `blade run -- a b` passes args | ok |
| `blade.toml` keys `[build]`, `[run]`, `[apps."x"]`; default `target/<name>.spb` | generated blade.toml; `ls target` shows hello.spb | ok |
| stamp file `OUTPUT.blade-stamp`; rebuild rule; `BLADE_OKKAMA` | `ls target`: hello.spb.blade-stamp; second run skips build | ok |
| name clash: `Object "Thing" is already declared by module "lib/a"; this import takes another from module "lib/b"` | dup/m.ok prints it | ok |
| import cycle message; bounds 1024/16384/256 MiB | `modules.rs:131-135` IMPORT_DEPTH, MODULE_COUNT, MODULE_BYTES | ok |
| 26.3 plain, `as`, `take` imports; not re-exported; hidden declarations; hidden rules; module constants | book_examples, book_diagnostics.py, `Type "pay.Payment" is hidden in module "payments"` | ok |
| hidden error enum thrown out only catchable as Error; lint `hidden-error` | lint rule list matches source | ok |
| constants: compile-time, public, `hidden const` | book_examples (settings module) | ok |
| 26.4 hygiene: duplicates, idempotent repeated imports, imported main never runs, cycles | dup probes; text | ok |
| 26.5: every capitalised identifier and module path (≈600) exists in std/ | script: only prose words (Boundary, Packet, ...) missing | ok |
| 26.5 behaviour claims: Date plus_months 2024-01-31 -> 2024-02-29; `Number("ff").int(16)`; `Number("6/8").rat()`; `+5` refused | m2.ok, n.ok | ok |
| 26.5 Unicode versions 18.0.0 / 17.0.0 | std/unicode/*.ok headers | ok |
| 26.5 `<-` streaming write; ByteSource/Writing roles; `Stdin().line()` etc. | book_examples run blocks | ok |
| 26.5 remaining per-module sentences (≈70 paragraphs) | names verified by script; signatures of the lines with examples run by book_examples; behaviours not each re-run | ok (names), not behaviours |

## 27 Native boundary

| Claim | Evidence | Verdict |
|---|---|---|
| overview, `--ext PATH`, links extensions.md and port-protocol.md; `os/port` | `--ext /nope` error; both docs and std/os/port.ok exist | ok |
| native declaration syntax; canonical identity `module@MAJOR::name/arity` | `sparrow --native-capabilities` prints `runtime/utf@1::utf8_encode/1` | ok |
| missing provider is a runtime error; no Okkama fallback | n1.ok: Native symbol "app@0::nothing/0" is not registered | ok |
| ABI types; objects never cross | extension ABI message `extension ABI 1 has no any`; objects not supplied by any provider | ok |
| 27.2 NativeFailure domain/code/operation/message | n2.ok prints core.fs / not_found / runtime/fs@1::open/3 / Cannot open file | ok |
| 27.3 opaque handles; close idempotent; use-after-close `already_closed` | n3.ok: second close true; write -> core.fs already_closed | ok |
| 27.4 table rows (15 modules) | all native names checked: time, net, format, crypto, debug, system, stdio, buffer, utf, regex, process, network, tls_transport OK; fs and environment rows fixed | text fixed |
| usage example with `sleep_nanoseconds` text | book_examples run block | ok |
| design threads | prose | history/motivation only |

## 28 Diagnostics

| Claim | Evidence | Verdict |
|---|---|---|
| 28.1 Dumper: `@int (9) [`, type/kind/size/fields, max_depth/max_items; no `.dump()` | dd.ok prints `@int (9) [`; `data_dump` native exists | ok |
| 28.2 message list (14 lines) | each message printed by the compiler (Undefined variable, has no action, Duplicate argument, does role ..., Duplicate test, Successor ..., Non-exhaustive, Role has no action, hidden, try? needs a value); `Variable ... uses undeclared type` did not exist -> fixed to `Type "T" is not declared` | text fixed |
| runtime errors list; `OKKAMA_TRACE=off` | outputs printed | ok |
| 28.3 lint rule table (11 rules), levels, exit status, editor omits missing-docs | l.ok prints each rule; `accessor` is `note`; exit 1 | ok |
| 28.3 multi-file analysis (#1399) | text; no editor test | ok (no LSP run) |
| 28.4 `okkama man` forms and `--format man\|html\|json\|markdown`; `-k`; sections; JSON schema_version | man runs for int, io/stdout (man, json), json markdown, -k redirect | ok |
| 28.4 `make reference DOC_OUTPUT`, `MAN_PAGES=1`, `OKKAMA_DOC_GENERATOR` | Makefile targets grep | ok |
| 28.5 doctest limits (3 s, 64 MiB, 256 MiB RSS, 64 KiB) | `doctest.rs:13-17` | ok |
| 28.5 `okkama,run` + `output` fence rules; `--filter doctest` | text; code lines | ok (limits only) |

## 29 What Okkama leaves out

| Claim | Evidence | Verdict |
|---|---|---|
| null/nil, `?.`, catch-all, finally, inheritance, mutable fields, truthiness, implicit conversions, implicit string keys | each rejected: messages printed in probes above | ok |
| no `fn`/`function` declarations; wildcard imports; getters/setters; decimal literal | `fn f() { }`, `take *`, `0.1d` all syntax errors; setter errors | ok |
| alias imports and named construction implemented; test runner, async/await implemented | book_examples; 26/23/31 probes | ok |

## 30 Design patterns

| Claim | Evidence | Verdict |
|---|---|---|
| 30.1 Decorator example | book_examples (fragment; types checked in generated module) | ok |
| 30.2 composition with successor propagation | book_examples decls | ok |
| 30.3 typed errors: catch of a payload pattern and `e.text()`; adding a case breaks non-exhaustive matches | book_examples; `Non-exhaustive match` rule (ch.12.4) | ok |
| 30.4 depend on roles, use fakes | prose | history/motivation only |
| 30.5 bullets: constructors validate, `confirm ... else throw`, scope owns resources | ch.17/20 probes | ok |
| 30.6 typestate: six compiler messages (table) | ts/payments.ok programs: `Role "Created" has no action "capture"`; `Cannot initialize variable "a" of type Authorized with Created`; `Non-exhaustive match: missing declined`; `Successor action result must be used`; `Type "pay.Payment" is hidden in module "payments"`; hidden action text (ch.18.2) | ok |
| 30.6 happy path prints p-1 | ts run prints p-1 | ok |
| Bible chapter 25 "Typestate: when an invalid step should not compile" exists | OkkamaBible/chapters/en/25-patterns.md:186 | ok |

## 31 Road ahead

| Claim | Evidence | Verdict |
|---|---|---|
| 31.1 exact collection inference; `Dumper([1,2,3]).type()` is "@int" | x1.ok prints @int | ok |
| 31.2 explicit narrowing (future): no syntax | ch.9 probes | ok |
| 31.3 regex: dialect, `Regex`, `first`, `all`, `replaced` literal, `parts`, flags, offsets, InvalidRegex | book_examples run block; std/regex/*.ok names | ok |
| 31.4 private fields; `allow` removed | `allow` is not a declaration (no keyword in list) | ok |
| 31.5 async: lazy futures, `Future result must be used`, cooperative scheduling, structured cancellation | book_diagnostics.py; d5/d6/as2 probes | ok |
| 31.5.1 spawn: parallel workers, exit 42 | sp.ok on JIT and .spb | ok |
| 31.5.2 channels: capacity 0 rendezvous, negative capacity InvalidChannelCapacity, FIFO, close semantics, SelectedReceiving | x2.ok prints `InvalidChannelCapacity.capacity(-1)`; ch.ok; std names | ok |
| 31.6 Decimal example prints 5.66; `string()` canonical `1.699e1` | x1.ok | ok |
| 31.7-31.12 status prose: exit codes 0/1/2/3/4; no `-d`/`--engine`; commands list; alias imports | `okkama run -d` / `--engine` unknown option; exit codes probed | ok |

## Appendix A

| Claim | Evidence | Verdict |
|---|---|---|
| removed words list; `none` only as enum case; `var mutable optional setters` ordinary | probes | ok |
| keyword inventory (36 words) reserved; `hidden`, `cap`, `once`, `void`, `main` contextual | loop over 36 + 5 | ok |
| keyword-shaped names where member expected (`is`, `has`, `fake`, `test.ok`) | kw.ok | ok |
| builtin names ordinary identifiers | `let size/slice/length/trim/keys/values/less/greater` compile | ok |

## Appendix B

| Claim | Evidence | Verdict |
|---|---|---|
| about 45 bullets of supported features | each bullet mapped to a probe above (modules/imports 26; literals 3; collections 8; control 12; failure 14; ctors 17; actions 18; successors 19; ownership 20; enums 24; async 31.5; natives 27; json 26.5) | ok |
| "no debug mode"; `okkama ast`, `okkama repl` exist; `--ext` loads trusted libraries through a C ABI | `okkama --debug` unknown; `ast`, `repl` run; extensions.md "C ABI 1" | ok |
| planned: explicit `any` narrowing and `throws` (on hold) | `f() is int throws E` -> syntax error | ok |

## Appendix C

| Claim | Evidence | Verdict |
|---|---|---|
| quick reference card: all constructs shown compile | book_examples fragment block | ok |
| comments on constructors: full ctor positional or named; shorthand named-only; `hidden fee()` via self | 17.x probes; hidden probe | ok |
