# The Okkama Book: audit for 0.8.0 (#1428)

Both editions (`docs/OkkamaBook.md`, `docs/OkkamaBook-RU.md`) checked against the 0.7.10 candidate, **65af5319d**
(release/0710 HEAD), with a release toolchain built from that tree (`okkama`, `sparrow`, `blade`; the binary still
reports 0.7.9) and `OKKAMA_STDLIB_DIR` set to the tree's `std/`. The Book's last full check was against 0.6.2
(CHANGELOG 0.6.3); the CHANGELOG sections 0.6.3–0.7.9 and the 0.7.10 section of release/0710 were read for
language, std and CLI changes since then.

Tools kept in the tree:

- `docs/tools/book_examples.py` runs every ```` ```okkama ```` block of both editions. Each block carries a
  `<!-- check: KIND -->` comment (run, check, test, decls, body, mixed, error "TEXT", fragment), invisible in the
  rendered Markdown; hidden `decl=`/`pre=` context lets a fragment compile without showing set-up the prose
  supplies. Result at 65af5319d: **276 blocks, 0 failures** (EN 142: run 6, check 3, test 2, decls 28, body 43,
  mixed 10, error 6, fragment 44; RU the same blocks, with its own comments).
- `docs/tools/book_diagnostics.py` compiles or runs one small program for each diagnostic the prose quotes and
  checks the text. Result: **53 diagnostics, 0 failures**.

Commands: `python3 docs/tools/book_examples.py --okkama $T/okkama` and
`python3 docs/tools/book_diagnostics.py --okkama $T/okkama`, with `T=…/t-080-book/release`.

| Document / section | What was checked | SHA | Evidence | Outcome |
|---|---|---|---|---|
| Front matter | edition line, companion documents, commands, REPL, budgets | 65af5319d | `okkama help`, `okkama help run`, `sparrow --help` (sparrow-cli/src/main.rs:20), install.md on docs/readme-080 | fixed: edition 0.8.0, the first stable release, with the even/odd version rule and "Sparrow Tweed" (owner, 2026-12-12); private okkama-docs companions removed; new "Getting started" matching install.md (`blade new`, `okkama src/main.ok`, `okkama -t`); command list from `okkama help`; `.spb.map`; examples policy stated |
| Front matter | budgets `--max-steps/--max-memory/--max-output/--timeout`, exit texts | 65af5319d | okkama-cli/src/main.rs:169–183 | ok |
| Ch. 1 | EO table, refusals, implementation overview, multi-file run | 65af5319d | `okkama help` (several FILE paths form one module) | ok |
| Ch. 2 | `main` rules, exit status, Bottle program | 65af5319d | book_examples: run exit=42, run; diagnostics 2.1 (`Program requires main() declaration`, `main() must return an int in 0..255, got 256`) | fixed: `okkama run` without `main` is a compile error (#1436) |
| Ch. 3 | identifiers, literals, raw strings, reserved words | 65af5319d | syntax/token.rs:149–215 (keyword and reserved tables); book_examples decls/body | ok |
| Ch. 4 | type spellings | 65af5319d | fragment (type list) | ok, marked fragment |
| Ch. 5 | int/float/rat/byte, casts, bitwise, `0x`/`0b` any width (#1433) | 65af5319d | book_examples body ×5; value program (casts, `int(1e29/3)`, `byte(255.9)`, bitwise results, `0x8000_0000_0000_0000` = 9223372036854775808) | fixed: links to private spec and bitwise guide replaced by Bible 5.7; RU/EN cast blocks made identical; `map` to `@byte` block added to EN; `toggled` line added to RU |
| Ch. 6 | string builtins and their results | 65af5319d | value program: length, slice, split, replace, join, find_last, upper; diagnostics 6 | ok |
| Ch. 7 | absence, truthiness | 65af5319d | prose; diagnostics 24.2 (`Optional fallback requires Maybe<T>`) | ok |
| Ch. 8.1–8.4 | arrays, maps, duplicate keys (#954), key rules, `+`/`-`, ranges | 65af5319d | book_examples (Card mixed, Index error), diagnostics 8.2 ×5 | fixed: variants are map keys (#289) — the Book said an enum with payloads can never be a key |
| Ch. 8.5 | equality of composites | 65af5319d | analysis/check/comparable.rs:59–85; diagnostics 8.5 ×3, 22.1; 0.7.9 CHANGELOG | fixed: role values, `any`, caps, handles refused at any depth with the path message (#1348–#1350); enum-constructor-directed `==`; runtime capabilities by identity |
| Ch. 9 | `any` rules, heterogeneous literal message | 65af5319d | diagnostics 9/31.1 | ok |
| Ch. 10 | builtin table | 65af5319d | `okkama-compiler/tests/book_builtins.rs` (run, see below); value program; diagnostics 10 (`Can only call actions on objects`) | ok |
| Ch. 11 | operators, calls, named argument order (#1434), defaults, fallback, compact `if` | 65af5319d | book_examples body ×4; value program (compact if chain, `try?` with throwing branch = 7) | ok (#1434 already in text) |
| Ch. 12.1–12.3 | `let`, rebinding, blocks | 65af5319d | diagnostics 12.1a ×2; book_examples | fixed: dead link to `docs/todo/…` removed |
| Ch. 12.4 | `match`, coverage, guards (#1242), bool coverage (#1241) | 65af5319d | diagnostics 12.4 ×4; book_examples body (guarded remainder) | fixed: guards and bool coverage added |
| Ch. 12.5–12.7 | `for`, cursors, batches, `for await`, `loop`, `next`/`last` | 65af5319d | std/collections/iteration.ok; diagnostics 12.5 (warning), 12.6 | fixed: speed claim ("ten times less") removed; private link removed |
| Ch. 13 | functional operations | 65af5319d | book_examples body ×5 | ok |
| Ch. 14 | `confirm`, error enums, `text()`, catch patterns, causes, `try?`/`try!` | 65af5319d | diagnostics 14.2 ×2, 14.5 ×2; value program (`Ferr.text(...)`, `DbError.query(...)`) | ok |
| Ch. 15 | `defer` | 65af5319d | conformance `L07…/defer.*` named in text exist | fixed: private link removed |
| Ch. 16 | objects, fields, caps | 65af5319d | book_examples decls ×3; diagnostics 16.2 | fixed: cap example made a complete object (as RU); private guide/example links removed |
| Ch. 17 | constructors, shorthand, variadic, validation | 65af5319d | book_examples decls/mixed; diagnostics 17.2 | ok |
| Ch. 18.1–18.6 | actions, return, hidden, overloads, variadics, anonymous actions, `once let` | 65af5319d | diagnostics 18.1, 18.2 ×3, 18.4, 18.5, 18.6; book_examples | fixed: private links removed; `endl` (undefined) replaced by `"\n"` |
| Ch. 18.7 (new) | `...` stubs (#1402) | 65af5319d | conformance `L03.stub.*`; book_examples run (prints 10, warnings for lines 9, 13, 20); diagnostics 18.7 | fixed: section added in EN and RU |
| Ch. 19 | successors, must-use, async successor handoff (#790), `Cell` | 65af5319d | diagnostics 19 ×2, 19.1; book_examples decls exit=2 | fixed: example threw an object (`BottleAlreadyOpened()`), now an error enum; Counter/Waiter example added to RU |
| Ch. 20 | `destroy`, `async destroy`, ownership | 65af5319d | book_examples decls (File); diagnostics 20.1.1 | fixed: runtime-internal paragraphs (walk proofs, HTTP1 reader, RSS) removed |
| Ch. 21 | lexical boundaries | 65af5319d | book_examples error (`Undefined variable "leaked"`) | ok |
| Ch. 22 | roles, access through a role, operator roles | 65af5319d | diagnostics 22.1 ×3, 22.3; book_examples mixed (Money) | fixed: `shapes.contains(...)` and "compare through a role-typed binding" contradicted #1348; RU's claim that comparison keeps the objects' equality removed; RU 22.1 example aligned with EN (anchor `221-доступ-через-роль` kept for tour.md) |
| Ch. 23 | fakes, tests, runner flags, `test.*`, `test.case`, `testing/check` | 65af5319d | `okkama help run` (flags, exit statuses 0–4); book_examples test ×2 | ok; `test.throws` table sampled |
| Ch. 24 | enums, variants, nested and literal patterns, guards, `Maybe`/`Presence`, compact `match` | 65af5319d | diagnostics 24.1 ×2; book_examples | fixed: private example links replaced by Bible ch. 16 |
| Ch. 25 | generics | 65af5319d | book_examples decls/body | ok |
| Ch. 26.1–26.4 | imports, resolution, Blade, hidden, constants | 65af5319d | `blade --help`, blade/src/lib.rs:55–80; multi-module runs (take hidden, hidden type, role action, duplicate take, import cycle); diagnostics 26.3.2 | fixed: Blade apps (`[apps."NAME"]`, `--all`), local path dependencies, `--no-native`, `blade sync` without lock; build variables via `okkama env`; import alias block made identical in both editions |
| Ch. 26.5 | std areas | 65af5319d | every type name in backticks (388) found as an object/role/enum/cap in `std/`; sampled program over json, statistics, calendar, diff, csv, strings/parse, sha2, duration, utf, path, regex | fixed: okkama-docs guide links removed; the stdlib-v4 delivery notes (HTTP/TLS/x509/… with test counts) replaced by a short URL and cookie part (both examples run) |
| Ch. 26.5 "Streaming write `<-`" | io/stream roles, stdin program | 65af5319d | std/io/stream.ok:30–97, std/io/stdin.ok; book_examples | fixed: RU-only section translated into EN; `endl` removed; "no module value `out`" reworded for `const` |
| Ch. 27 | natives, `NativeFailure`, handles, substrate table | 65af5319d | std/runtime/*.ok (every module and native named exists) | fixed: private tutorial replaced by `extensions.md` and `port-protocol.md` |
| Ch. 28 | Dumper, error formats, lint rules, `okkama man`, doc examples | 65af5319d | `okkama lint --help`, `okkama man --help`, `okkama man -k`, `okkama man int`; diagnostics 28.2 list | fixed: `main()` result line has no `RuntimeError:` prefix; `man -k` and builtin types added |
| Ch. 29–30 | omissions, patterns, typestate table | 65af5319d | book_examples (Water, CashError); multi-module runs for the 30.6 table messages | fixed: private showcase/research links replaced by Bible ch. 25 |
| Ch. 31 | road ahead, regex, async, spawn, channels, Decimal, runner, CLI | 65af5319d | value program (regex, Decimal `5.66`, `1.699e1`); book_examples (spawn exit=42, channels async body); diagnostics 31.5, 31.9 ×2 | fixed: intro (no `docs/TODO.md`), CLI list, Future-drop rule (#1194) |
| Appendix A | reserved and keyword inventory | 65af5319d | syntax/token.rs:149–215 | ok |
| Appendix B | implementation status | 65af5319d | CHANGELOG 0.6.3–0.7.10 | fixed: guards, literal/nested patterns, variant keys, static equality, stubs, const, caps, async, extensions added; private roadmap link removed |
| Appendix C | quick reference | 65af5319d | fragment (`{ ... }` placeholders, undeclared names) | marked fragment |
| After Appendix C | ~570 lines of stdlib delivery notes (test counts, PERF numbers, okkama-docs links) | 65af5319d | — | removed from both editions |
| Whole Book | performance numbers | 65af5319d | grep for speed, %, ms, x-factors, RSS | fixed: none left |
| Whole Book | links | 65af5319d | every relative link resolves in the tree, except `install.md` and `tour.md`, which arrive with docs/readme-080 | ok |
| Tests that read the Book | `book_builtins` (ch. 10 lists every builtin, EN and RU) and `playground_run` (the playground runs the Book's complete programs as the CLI does) | 65af5319d | `cargo test --release -p okkama-compiler --test book_builtins`: 1 passed; `cargo test --release -p okkama-cli --test playground_run the_playground_runs_the_bible_and_the_book`: 1 passed | ok |
| EN/RU parity | sections and code blocks | 65af5319d | same `###` numbering; code blocks equal with comments and string texts ignored | fixed: blocks above aligned |

## Findings

None that contradict an intended rule. One note for the coordinator: the `main()` result failure prints without
the `RuntimeError:` prefix that other run-time failures carry (`okkama run` of `main() is int { 256; }` →
`main() must return an int in 0..255, got 256`); the Book now quotes it as printed.

## Not covered

- Fragments marked `fragment` (44 per edition) are shown, not compiled: signatures alone, placeholders
  (`{ ... }` in prose sense), code that needs a server, a database or `Role.fake()` outside test mode.
