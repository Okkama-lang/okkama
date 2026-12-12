# The Okkama Book: independent verification for 0.8.0

Candidate: `release/080` (version 0.8.0, code identical to v0.7.10), branch `verify/books-080`.
Toolchain: `cargo build --release` in `okkama-work/t-080-vbooks`; every probe ran with that `okkama`, `blade` and
`sparrow` and `OKKAMA_STDLIB_DIR=<worktree>/std`. The installed okkama was never used.
Method: each chapter's checkable claims were run as minimal programs (or checked at file:line); EN and RU were compared
paragraph by paragraph (both editions have 157 headings, the same 162 code blocks, and the same paragraph structure in
every section; code blocks differ only in translated comments and strings).

Outcome kinds: ok / text fixed / finding (code or spec question, text left as written).

| Chapter | Claims checked | Text fixed | Findings |
|---|---|---|---|
| Getting started | 12 (commands, `okkama env`, budgets and their messages, exit statuses, `.spb.map`, REPL commands and history, `sparrow` and `exec` agree) | 0 | 0 |
| 1 Why Okkama | 3 | 0 | 0 |
| 2 First program | 6 (module/main rules, exit status, stubs) | 0 | 0 |
| 3 Lexical | 6 | 0 | 0 |
| 4 Types | 3 | 0 | 0 |
| 5 Numbers | 18 (literal limits, casts, `rat`, `byte`, bitwise ranges, rotate, `0x8000…&1`) | 0 | 0 |
| 6 Strings | 5 | 0 | 0 |
| 7 Booleans | 3 | 0 | 0 |
| 8 Collections | 14 (duplicate keys, key types, `+`/`-`, ranges, equality, role comparison) | 0 | 0 |
| 9 `any` | 6 | 0 | 0 |
| 10 Builtins | 20 (table rows, error texts, `less` order, `repeat`, `join`, `drop`) | 0 | 0 |
| 11 Expressions | 8 | 0 | 0 |
| 12 Statements | 12 (match rules, for value warning, loop, `next`/`last`) | 0 | 0 |
| 13 Functional | 6 | 0 | 0 |
| 14 Failure | 12 | 1 (RU 14.4 internals) | 2 (see below) |
| 15 `defer` | conformance case names exist; semantics covered by `book_examples.py` | 0 | 0 |
| 16 Objects | 7 | 0 | 0 |
| 17 Constructors | 6 | 0 | 0 |
| 18 Actions | 18 (overload ambiguity, stubs program and warnings, `once let`, anonymous actions, `...string` tail) | 0 | 0 |
| 19 Successors | 8 | 0 | 0 |
| 20 Ownership | 4 (async destroy, destroy rules) | 0 | 0 |
| 21 Scope | 2 | 0 | 0 |
| 22 Roles | 8 (RU-only claims of 22.1 too) | 0 | 0 |
| 23 Tests | 14 (exit statuses 0/1/2/3/4, `--filter`, `--seed` range, `--report`, `--workers`, `test.*`) | 0 | 0 |
| 24 Enums | 10 | 1 (RU 24.2 `else throw MyError()`) | 0 |
| 25 Generics | 6 | 1 (RU paragraph on `Box<@int>` added) | 0 |
| 26 Modules | 14 plus every capitalised identifier and module path of 26.5 against `std/` | 1 (RU 26.2 resolution order) | 0 |
| 27 Native boundary | 3 (the substrate table against `std/runtime/`) | 0 | 0 |
| 28 Diagnostics | 14 (message list, lint rules and levels, `man` formats, doctest limits in `doctest.rs`) | 1 (28.2 message) | 1 (see below) |
| 29 Leaves out | 3 | 0 | 0 |
| 30 Patterns | `book_examples.py` only | 0 | 0 |
| 31 Road ahead | 14 (channels, spawn, decimal, regex, exit codes, no `-d`/`--engine`) | 0 | 0 |
| Appendices A–C | 3 | 0 | 0 |

## Text fixes

| Place | Was | Now |
|---|---|---|
| EN+RU 28.2 | `Variable "leaked" uses undeclared type "T"` (no such message in the compiler) | `Type "T" is not declared` (the real text) |
| RU 14.4 | `Thrown.cause()` and `secondary_failures` (names that do not exist; EN says only that host diagnostics keep the chain) | prose as EN |
| RU 26.2 | import order: runtime dirs, own dir, std (wrong, and the package root was missing) | own dir, package root, `OKKAMA_IMPORT_DIRS`, std, as EN and `lowering/modules.rs` |
| RU 24.2 | `else throw MyError()` (errors are enum cases) | `else throw MyError.missing` |
| RU 25.2 | paragraph on `Box<@int>` literals missing | translated from EN |

## Findings (text left as written)

1. 14.4: "Array bounds diagnostics also show `index` and `length`." The binary prints only `RuntimeError: Array index out of
   bounds` plus the source line and stack. Repro: `main() is int { let xs = [1]; let i = 5; let y = xs[i]; 0; }`.
   Reading A: text stale (fix text). Reading B: runtime should print both (code gap).
2. 14.4: "long strings are marked as truncated" in an uncaught error report. Repro: `throw E.bad("x".repeat(200000))` prints
   the whole 200000-character text. Same two readings.
