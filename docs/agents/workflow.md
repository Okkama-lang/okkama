# The Okkama workflow for agents

## Change or review: decide first

**A request to write, change or fix code** is edit mode. Write, then let the toolchain judge: run the commands of
sections 1 to 4 in order after every change; each one is cheap.

**A request to review, explain, compare or evaluate** is read-only, and does not become permission to edit or to run the
project. Report the problems you find; fix them only when asked. Follow the program as it is built: the entry files
that `blade.toml` names (without one, the file with `main`), what they import, and the clients of what you judge.

| Command | In a read-only review |
|---|---|
| Reading the sources, `okkama agents …`, `okkama man …` | The default, and enough for most reviews. |
| `okkama check`, `okkama lint`, `okkama fmt --check` | Static: they run nothing of the project and leave its files as they are. Use them if the review permits tools. Exit status 1 is a finding, not a broken tool: `fmt --check` returns it when the layout differs. |
| `okkama agents init --check` | Reads AGENTS.md and says whether it is current; changes nothing. |
| `okkama fmt -w`, `okkama agents init` | Write files: not in a review. |
| `blade check`, `blade test` | Both first run the project's `[[generate]]` steps, which are programs and may write files; `test` then runs the project's code. Not in a review unless it allows that; `okkama check` on the entry files is the static check. |
| `okkama run`, `okkama run -t`, `okkama build`, `blade run`, `blade build`, `blade generate` | Execute code or write artifacts: not in a review unless it allows that. |

If a verdict depends on something only a run would show, say so instead of running it.

## For every substantive task

The tools do not judge a design. For a substantive task (design, coding, refactoring, tests, module boundaries, review):

1. Read `okkama agents idioms` in full before you propose a design or a verdict, and look at the real clients and
   contracts. Once per session is enough while the context and the catalogue revision stay the same.
2. Open every idiom that applies, or might: `okkama agents idioms OI-NNN`. Return to it when an effect, a failure, a
   dependency, a representation or a test double appears.
3. Before you deliver, go through `okkama agents idioms --checklist` against the actual result, and the checklists of
   `okkama agents design` and `okkama agents layout` where they apply. Report the decisions that matter, briefly.

An explicit request to evaluate or compare designs has a method of its own, `okkama agents evaluate`. Other work needs no
numerical report.

A lookup or a mechanical edit needs none of this; if it grows into a decision, start at step 1. An output your tool
clipped was not read. The long guides come in steps that fit: `okkama agents language --index` lists them, and each step
ends with the command of the next one. Run one command per tool call. If a guide is missing, say so and do not guess it from its title.

After a change of the toolchain, run `okkama agents init --check` in a project that has a written AGENTS.md. It reports a
file that is outdated, one written by an earlier build of the same version too. Save lines of your own, then replace it
with `okkama agents init --force` (`--claude` for CLAUDE.md as well).

## 1. `okkama check FILE.ok`

Reports every compile-time error of the program and its imports, one per line:

    app.ok:2:32: semantic error: Cannot initialize variable "x" of type int with string

The place is `file:line:column`; the kind is `lexical error`, `syntax error` or `semantic error` (an import that
cannot be resolved is a `semantic error`). Fix them in order: a later error is often a consequence of an earlier
one. A message that ends with `Write: …` gives the text to write; take it. Exit status 0 means the program compiles,
1 that it does not, 3 that a file could not be read.

`check` takes the files of **one** module: for a module in several files, name them all
(`okkama check src/main.ok src/part.ok`). Imported modules are checked with it; a module that nothing imports needs
a `check` of its own.

Without errors it prints its warnings, which keep exit status 0. One of them is check's own: a string literal given
to `Regex(expression)` that is not Regex Dialect 1, at the place its `RegexError.pattern` would name:

    app.ok:4:23: warning: Regex throws RegexError.pattern at offset 3: invalid regex expression

A regex literal (`m/…/`, `s/…/…/`, `qr/…/`) has no such warning: a mistake in it is a compile error. A pattern built
at run time is validated when the regex is first used.

## 2. `okkama fmt -w FILE.ok…`

Rewrites the files in the one canonical layout (4-space indentation, one statement or member per line, `else` and
`catch` on their own line). Only whitespace changes. Always run it after a change. `okkama fmt --check FILE.ok` changes
nothing and prints a unified diff of what `-w` would change (exit status 1 if anything would): the form for a review and
for CI.

The editor and `okkama fmt` use the same 100-column limit. The count includes
indentation and the final semicolon. A short action, computed view field or collection
block can fit on one line, as in `values.map() -> value { value * 2; }`. Longer
chains break before a call's dot. A `match` keeps its arms on separate lines and
preserves each arm's colon or braces. A short arm can read `else { throw InputError.duplicate; }`.
Internal comments, multiline literals and nested control flow keep a body expanded.

## 3. `okkama lint FILE.ok…`

The checks of `check` plus lint rules. Output is `file:line:column: severity[rule]: message` (severity `error`,
`warning` or `note`; a compile error keeps no rule name, a syntax error is `error[syntax]`). Exit status 1 if an
error or a warning was reported, 0 for notes alone or nothing. Fix errors and warnings; answer notes. A rule that checks an idiom adds a line `= idiom OI-NNN (title): URL`.

The warnings: `unused-import`, `unused-let`, `unused-hidden`, `unreachable`, `snake-case`, `hidden-error`,
`non-exhaustive-match`, `doc-note`, `missing-docs`, `unresolved-doc-link`, `word-list-comma`, `word-list-quotes`.
The notes, questions that never fail the run: `accessor` (a public action without parameters whose body only returns a
field: does the caller need that value, or does it make the object's decision? `okkama agents style 1.2`) and `keyed-forwarding` (keys that only pick another object's action, 5.8). A
`let` whose name starts with `_` is never reported as unused. Style guide section 12 has the details.

## 4. `okkama run -t FILE.ok`

Runs the `test` blocks **of the files named on the command line** (they live next to the code they test) and their
documentation examples: fenced `okkama` blocks in doc comments compile, `okkama,run` blocks run and must print
exactly the adjacent `output` block. Tests of imported modules do **not** run. `--filter TEXT` runs only matching
tests; `--seed N` fixes the order. Options go before the file (`okkama run -t --filter TEXT FILE.ok`); after it, the
CLI refuses them. A failure prints the test, the failure and a trace in Okkama terms.

See what actually ran: each test is listed as `=== RUN name`; `--report json` gives names and totals. Exit status
0: they passed; 1: a test failed; 4: no verdict, because the source has an error or there is no test to run (`Test
run requires at least one test`).

## 5. `okkama run FILE.ok [ARGS]`

Runs `main`. Its `int` result in 0..255 becomes the exit status; an uncaught failure is reported on stderr with
the call stack (exit 1). Several files of one module: `okkama run a.ok b.ok`.

## 6. Blade projects

`blade new NAME` makes `blade.toml` and `src/main.ok` with a first test. `blade.toml` names the entry (`[build] entry`, one file or
the list of the files of the entry module), or several programs as `[apps.…]`. `blade --help` shows every key. The
version is the project's, set once in `blade.toml`: a module header in a Blade project has none (`module shop/cart;`),
and `module shop/cart v1.0.0;` is an error there.

| Command | Does |
|---|---|
| `blade check [APP\|--all]` | run the `[[generate]]` steps (they may write files), then check the entry module and what it imports |
| `blade test [APP\|--all]` | run the `[[generate]]` steps, then every test of the project (section 7) |
| `blade build`, `blade run [-- ARGS…]` | compile to `target/`, run |
| `blade generate` | run the `[[generate]]` steps alone |
| `blade add`, `blade sync`, `blade update` | dependencies, installed into `pkg/` |

A generated file starts with `// Generated by GENERATOR from INPUT. Do not edit.`: change the input or the generator
and run `blade generate`. A project has no `blade fmt` or `blade lint`: run `okkama fmt` and `okkama lint` on the
files.

A file in a subdirectory imports another directory from the project root, the directory of `blade.toml`:
`import "src/stock/count" take Count;` (`okkama agents language`, section 2).

## 7. All the tests of a project

`blade test` runs them: it finds every `.ok` file of the project with a `test` or a checked documentation example and
runs each module once, the entry's, the imported ones and those that nothing imports. There is no list to keep.

- The files of one module run together: those of an entry, and a file that nothing imports with the module it declares
  beside it. So `src/cart_test.ok` with `module shop/cart;` tests the hidden declarations of `src/cart.ok`.
- `=== MODULE FILES` stands before the tests of each module; the last lines give the total and name every failed test.
  Exit status: 0 passed, 1 a test failed or a module did not run, 4 the project has no tests, 2 a wrong command or
  `blade.toml`.
- `blade test APP` is narrower: the modules that the app imports, and the suites that import one of them. `--all` is the
  same as no name.
- Not searched: hidden directories, `target/`, `pkg/`, directories with their own `blade.toml`. Leave files that are
  broken on purpose out with `[test]` and `exclude = ["tests/broken/**"]` in `blade.toml`.

A project with a script that ran `okkama run -t` on each file: run both once, compare the `=== RUN` names, then use
`blade test` alone, in CI too. After moving code or tests, compare those names again. `okkama run -t FILE…` stays the way
to run the tests of the named files only.

## 8. Looking things up

Before writing a custom helper, check the builtins and standard library available to this project, even for a small edit.

1. Run `okkama --version` and `okkama env` to identify the installed compiler and std. Keep installed behavior, changes on
   the repository's `develop` branch, and open proposals distinct. A proposal or a newer checkout is not an installed API.
2. Find builtins via `okkama agents language --index`. Browse std via `okkama agents std --index`, search with
   `okkama man -k QUERY`, then read the declaration with `okkama man MODULE [NAME]`.
3. If the contract is unclear, inspect the matching source and check a minimal example and its edge cases. A review
   request alone does not authorize running project code; follow section 0 and record what you could not verify.

### Before proposing or reviewing an extension

Before proposing an extension to Okkama or its standard library, show the simplest solution using the existing language
and standard library. Explain precisely where it falls short. If it already solves the whole problem, show it and stop:
do not propose an extension. If no complete solution is possible, show the nearest existing solution and name the exact
obstacle. Reviewers apply the same criterion, even to a small proposed API.

For example, before proposing `map_values` for a blog map, try the existing key/value form of `reduce`:

```okkama
module example;

main() is int {
    let source = ["k": 1];
    let result is %string:int = source.reduce([:]) -> acc, key, value {
        acc + [key: value + 1];
    };
    if result == ["k": 2] { 0; } else { 1; }
}
```

For an array page, check `drop(offset).take(limit)` (see `okkama agents language 4`): a short final page keeps the
remaining items, an offset past the end gives an empty array, and negative arguments fail. Validate external
page parameters before calling these operations. For descending sort keys, check `okkama man collections/ordering SortedBy` and
`okkama man compare Descending`. For replacement at a known array position, check `replaced(index, value)` and whether
duplicate keys are possible.

- `okkama man` — every std module with its one-line summary; `okkama agents std` is the public ones as Markdown.
- `okkama man MODULE` — a module's page; `okkama man MODULE NAME` — one declaration; `NAME.ACTION` — one action.
  MODULE may also be a file of your own (`okkama man ./src/stock/count.ok`).
- `okkama man string` (`char`, `int`, `float`, `rat`, `byte`, `bool`, `@T`, `%K:V`, `Future`, `range`) — a builtin
  type's actions with their signatures and the forms with a block; `okkama man string slice` — one of them. A call of
  an action a type does not have is refused with the close names or the type's whole list.
- `okkama man -k QUERY` — search std's documentation.
- `okkama env` — the version, the binary, the std directory, and what else a build depends on.
- `okkama --version` — what the binary was built from (commit, profile, compiler) and the digest of its std; `okkama -v`
  — the version alone.
- `okkama help COMMAND` — a command's options; `okkama repl` — try an expression or a declaration live (`:help` inside).

## 9. When something fails

- **A compile error you do not understand:** read the declaration involved with `okkama man`, and the rule with
  the section of `okkama agents language --index` it belongs to; Okkama is not Java, Rust or Python, and guessing from
  them misleads.
- **`Import "…" not found`:** the path is looked up from the importing file's directory, then from the directory of
  `blade.toml`.
- **A runtime failure:** the first line is the failure itself, then the source line and the actions on the stack.
- **A test you cannot make pass:** run it alone with `--filter`, and print values with `io/stdout`'s `Stdout`.
