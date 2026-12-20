# Keyed actions: phase A execution record

Owner-approved scope: `okkama-keyed-actions-v1.ru.md`, sections 1–3, language
rows of 5 and language checks of 6.1–6.4. Starting commit: `e572d5615`.
Branch: `feat/1629`. Changes remain unstaged and uncommitted.

Implementation is available. Full acceptance remains blocked by the sandbox:
this record does **not** claim that every required runtime suite is green.
Template2 generation, Blade and examples were left unchanged.

## Implementation and decisions

- Lexer: one `KeyArrow` token for `=>`; source AST keeps the selector outside
  ordinary arguments, a family header, variant keys, parameters and bodies.
  Family metadata is boxed to keep ordinary AST nodes small.
- Registry: one family per object/name; each variant has an internal method
  identity using a reserved `$key$` suffix and a distinct ordinal. No path
  sanitization is involved, so `a/b`, `a_b` and `a-b` stay distinct.
- Analysis: keys use decoded literals or ordinary evaluated string consts,
  including qualified/imported references. Duplicate values report both sites.
  Every variant is checked as an ordinary object method. The key is immutable
  in its body and cannot clash with a parameter.
- Calls: select receiver/name/key first, then use the ordinary method argument
  checker and argument arrangement. Ordinary overload rules do not change.
  Ordinary methods and families with the same source name remain separate.
- Lowering: ordinary direct method calls, without a key ABI parameter, runtime
  lookup or VM changes. Used key bindings become constant initializers; unused
  bindings produce no IR instruction even with passes disabled.
- Formatter, AST dumps, syntax budgets, std-path rewriting, TextMate grammar,
  documentation output, IDE completion/signatures/definitions and source edits
  cover the new nodes. Unknown keys offer typo replacement and an editable
  `Add key` stub in an ordinary declaring source, including imported sources.
  Stub parameter types are left to the editor/user; they are not inferred silently.

## Verification

Use the following environment from `okkama-rs/`:

```sh
export RUSTUP_TOOLCHAIN=1.100.1
export CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/wt-1629-target
cargo build --release -p okkama-cli
cargo test -p okkama-compiler
cargo test -p okkama-cli
cargo test -p okkama-cli --test lsp_modules
cargo clippy -p okkama-compiler -p okkama-cli --all-targets -- -D warnings
```

- Release build and clippy: passed; clippy also passes with `--all-targets`.
- Compiler: full per-crate suite passed (1160 tests, including doctests).
  Dedicated tests cover diagnostic spans, declaration rules, same-shaped
  variants, ordinary coexistence, parser recovery, formatting, direct targets,
  collision avoidance and constant substitution. The dedicated suite now has 30 tests;
  parser robustness has 21 tests. Both pass after the final tree-budget change.
- LSP protocol suite: 8 passed, including typo fix, imported-source `Add key`
  and client recheck after an imported family's key changes. Compiler IDE tests
  also check key completion, selected signature and variant definition.
- `perl vscode-okkama/t/grammar.t`: 362 passed.
- OCS: six cases plus `CALL.STATIC-KEY`; coverage regenerated;
  `conformance/ocs coverage --check` and `conformance/ocs validate` pass.
  Existing suite-wide coverage gaps remain; no full OCS runtime run is claimed.
- CLI `fmt` round trip: byte-identical on the second run; output passes `check`.
  `man` lists the family and both variant signatures.
- `t/lang/keyed-actions.ok`: formats and checks with this tree's std and
  `OKKAMA_IMPORT_DIRS=t/support`; runtime via cage is blocked.
- Bible `build.py`: passed, generated EN/RU editions updated. `build.py --check`
  cannot run its cage: `/bin/ps` is denied by the sandbox.
- `cargo test -p okkama-cli`: 205 passed before the runner stopped at four
  existing TCP-listener tests with `permission_denied`; these are not green.
- `OKKAMA=.../release/okkama python3 examples/check.py`: 67/79 passed;
  12 network/server examples failed in the sandbox.
- Unsandboxed rerun requests failed with `approval request failed`.
- Maps regenerated and `tools/map/gen.py --check` passes; `state.md` and
  `decisions.md` were not edited. `git diff --check` passes.

## Existing-program artifact comparison

A separate source archive of the starting HEAD was built into a baseline
binary. Both binaries used the same source paths and this checkout's std.
The following IR and SPB outputs are byte-identical before/after:

| Source | SPB SHA-256 |
|---|---|
| `examples/syntax/requests.ok` | `04ad50163baa36c9d1b9db2e3f94274fd47b1f5df34acf549da3cb63883ba60f` |
| `examples/statistics/describe.ok` | `fa8f64db458911c5385e8027f7f2ae7714c8fe3ceb79abf9a74f711c49b5c1fc` |
| `examples/calendar/month.ok` | `9b1fa6828f1554c2d904eb90642a9bf914671f8c15df0cc023d933f1a9393eab` |

## Reproducible IR specimen

Save this as a temporary `.ok` source, set `OKKAMA_STDLIB_DIR` to this checkout's
`std`, then use `OKKAMA_IR_PASSES=none .../release/okkama ir FILE`.

```okkama
module keyed;
import "io/stdout" take Stdout;
object Messages {
    Messages();
    text(=> key is string) is string {
        "auth/login"(email is string, password is string) { email + password; }
        "debug"(message is string) { key + ": " + message; }
    }
}
main() is int {
    let messages = Messages();
    Stdout().writeln(messages.text(=> "auth/login", email: "Ada", password: "!"));
    Stdout().writeln(messages.text(=> "debug", message: "OK"));
    0;
}
```

The complete variant bodies from that command:

```text
func @Messages.text$key$0(%0: Messages, %1: str, %2: str) -> str [method Messages] {
^b0:
    %3: str = str.concat %1, %2
    ret %3
}

func @Messages.text$key$1(%0: Messages, %1: str) -> str [method Messages] {
^b0:
    %2: str = const "debug"
    %3: str = const ": "
    %4: str = str.concat_n [%2, %3, %1]
    ret %4
}

```

Call sites:

```text
    %4: str = call @Messages.text$key$0(%0, %2, %3)
    %8: str = call @Messages.text$key$1(%0, %7)
```

The first call passes receiver/email/password. The second passes receiver/message;
`debug` is a constant in the callee. There is no selector string at either call.

## Files changed

- `CHANGELOG.md`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate.control/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate.control/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-order/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-order/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-unknown.control/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-unknown.control/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-unknown/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-unknown/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key/main.ok`
- `conformance/contracts/control-and-calls.json`
- `conformance/coverage/COVERAGE.md`
- `conformance/coverage/matrix.json`
- `docs/OkkamaBible/OkkamaBible-RU.md`
- `docs/OkkamaBible/OkkamaBible.md`
- `docs/OkkamaBible/chapters/en/13-actions.md`
- `docs/OkkamaBible/chapters/ru/13-actions.md`
- `docs/agents/keyed-actions-phase-a.md`
- `docs/agents/language.md`
- `docs/map/files.md`
- `docs/map/pipeline.md`
- `docs/map/rules.md`
- `okkama-rs/crates/okkama-cli/src/lsp.rs`
- `okkama-rs/crates/okkama-cli/tests/lsp_modules.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/call.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/collections.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/delegation.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/expr.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/keyed.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/membership.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/regex.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/stmt.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/variants.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/registry.rs`
- `okkama-rs/crates/okkama-compiler/src/doc/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/complete.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/index.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/lint.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/outline.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/tests.rs`
- `okkama-rs/crates/okkama-compiler/src/lowering/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/lowering/std_paths.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/ast/expr.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/ast/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/format.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/lexer/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/limits.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/parser/decl.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/parser/expr.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/print/build.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/token.rs`
- `okkama-rs/crates/okkama-compiler/tests/keyed_actions.rs`
- `t/lang/keyed-actions.ok`
- `t/support/keyed.ok`
- `vscode-okkama/syntaxes/okkama.tmLanguage.json`
- `vscode-okkama/t/grammar.t`
