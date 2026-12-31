# The Okkama workflow for agents

Write, then let the toolchain judge. Run these in order after every change; each one is cheap.

## 1. `okkama check FILE.ok`

Reports every compile-time error of the program and its imports, one per line:

    app.ok:2:32: semantic error: Cannot initialize variable "x" of type int with string

The place is `file:line:column`; the kind is `syntax error`, `semantic error` or `import error`. Fix them in order:
a later error is often a consequence of an earlier one. Exit status 0 means the program compiles.

Without errors it prints its warnings, which keep exit status 0. One of them is check's own: a string literal given
to `Regex(expression)` that is not Regex Dialect 1, at the place the constructor's `InvalidRegex` would name:

    app.ok:6:15: warning: Regex throws InvalidRegex at offset 3: invalid regex expression

A regex literal (`m/…/`, `s/…/…/`, `qr/…/`) has no such warning: a mistake in it is a compile error, and the message
ends with the text to write (`Write: …`). Take that text. A pattern built at run time is validated when the regex is
first used, as before.

## 2. `okkama fmt -w FILE.ok`

Rewrites the file in the one canonical layout (4-space indentation, one statement or member per line, `else` and
`catch` on their own line). Only whitespace changes. Always run it; `okkama fmt --check FILE.ok` changes nothing
and prints a unified diff of what `-w` would change (exit status 1 if anything would).

The editor and `okkama fmt` use the same 100-column limit. The count includes
indentation and the final semicolon. A short action, computed view field or collection
block can fit on one line, as in `values.map() -> value { value * 2; }`. Longer
chains break before a call's dot. A `match` keeps its arms on separate lines and
preserves each arm's colon or braces. A short arm can read `else { throw InputError.duplicate; }`.
Internal comments, multiline literals and nested control flow keep a body expanded.

## 3. `okkama lint FILE.ok`

The checks of `check` plus lint rules: unused imports, lets and hidden members, unreachable code, snake_case
names, non-exhaustive `match`, missing doc comments on public declarations, unresolved doc links; and, as a note,
accessors (a public action without parameters whose body only returns a field, style guide 1.2). Output is
`file:line:column: severity[rule]: message` (severity `error`, `warning` or `note`); exit status 1 if an error or a
warning was reported. A note is a review aid and never fails the run. A `let` whose name starts with
`_` is never reported as unused.

## 4. `okkama run -t FILE.ok`

Runs the module's `test` blocks (they live next to the code they test) and its documentation examples: fenced
`okkama` blocks in doc comments compile, `okkama,run` blocks run and must print exactly the adjacent `output` block.
`--filter TEXT` runs only matching tests; `--seed N` fixes the order. Options go before the file
(`okkama run -t --filter TEXT FILE.ok`); after it, the CLI refuses them. A failure prints the test, the failure and a
trace in Okkama terms.

## 5. `okkama run FILE.ok [ARGS]`

Runs `main`. Its `int` result in 0..255 becomes the exit status; an uncaught failure is reported on stderr with
the call stack (exit 1). Several files of one module: `okkama run a.ok b.ok`.

## Looking things up

- `okkama man` — every std module with its one-line summary; `okkama agents std` prints the same as Markdown.
- `okkama man MODULE` — a module's page; `okkama man MODULE NAME` — one declaration; `NAME.ACTION` — one action.
- `okkama man string` (`char`, `int`, `float`, `rat`, `byte`, `bool`, `@T`, `%K:V`, `Future`, `range`) — a builtin
  type's actions with their signatures and the forms with a block; `okkama man string slice` — one of them. A call of
  an action a type does not have is refused with the close names or the type's whole list.
- `okkama man -k QUERY` — search std's documentation.
- `okkama env` — the version, the binary, the std directory, and what else a build depends on.
- `okkama --version` — what the binary was built from (commit, profile, compiler) and the digest of its std; `okkama -v`
  — the version alone.
- `okkama repl` — try an expression or a declaration live (`:help` inside).

## When something fails

- **A compile error you do not understand:** read the declaration involved with `okkama man`, and the rule with
  `okkama agents language`; Okkama is not Java, Rust or Python, and guessing from them misleads.
- **A runtime failure:** the trace names the actions in order; the first line is the failure itself.
- **A test you cannot make pass:** run it alone with `--filter`, and print values with `io/stdout`'s `Stdout`.
