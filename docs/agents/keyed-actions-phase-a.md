# Keyed actions: phase A, specification v2

Scope: owner-approved `okkama-keyed-actions-v2.ru.md`, sections 1–3,
language rows of section 5 (including the v2 table), and the language portion
of 6.2–6.4. Starting HEAD: `534307bb3`, branch `feat/1629`.
Changes remain unstaged and uncommitted. Template2 generation, Blade,
`test_template2.py`, examples, generated-source quick fixes and benchmarks
belong to phase B and were not edited.

Implementation is present. Acceptance is **not complete**: the isolated runtime
checks below require execution permissions unavailable in this session.

## Implementation checklist

- [x] Flat actions store key expressions and optional `as` bindings, with source
  spans for keys, bindings, names and parameters. No nested family AST node.
  The removed header gets a local migration diagnostic showing a flat action.
- [x] String, arbitrary precision int, char, bool and payload-free enum keys use
  ordinary constant evaluation. Enum identity uses declaration IDs, not names
  or ordinals. Visibility and local/field shadowing apply. Expressions, calls,
  conversions, fields and unsupported types are refused in selector positions.
- [x] Registry indexes each object/name family once. It checks canonical
  duplicates at both sites, key types and result types, regardless of member
  placement. All bodies are checked, including unused actions.
- [x] Calls select a variant before ordinary argument checking. Same-name
  ordinary actions remain separate; missing arrows get fix-it hints. Parameter
  diagnostics show only the selected flat signature.
- [x] Distinct internal method ordinals prevent punctuation and type collisions.
  Lowering uses direct calls. Used `as` bindings become typed constants; unused
  keys add no IR. No key ABI argument, runtime lookup or VM instruction.
- [x] Formatting preserves flat declaration order, comments and idempotence.
  Split lists keep the selector on its own line. AST printing, tree budgets,
  std-path rewriting and TextMate grammar cover flat declarations.
- [x] IDE completion distinguishes char/string/enum keys and uses visible import
  aliases or consts. Signature help retains the selected variant for const
  selectors and handles quoted delimiters. Navigation spans the complete key.
  Typo fixes and ordinary-source Add key edits insert separate flat actions;
  unknown parameter types are left for editing, with an explicit comment.
  Stub results retain the declaring source's type spelling.
- [x] `okkama man`, the agent language reference, grammar summary, EN/RU Bible
  action chapters and Language changelog describe flat signatures.
- [x] OCS cases cover flat string families, effects/order, the spec's Examples
  object, canonical integer duplicates, enum identity and payload-enum refusal.
- [x] `std/template2/generate.ok` was inspected without changing it. Its
  CodeScanner scans character positions and delimiters rather than tokens;
  it does not need an additional operator token for `=>`.

## Verification

Build commands run from `okkama-rs` with:

```sh
export RUSTUP_TOOLCHAIN=1.100.1
export CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/wt-1629-target
cargo build --release -p okkama-cli
cargo test -p okkama-compiler
cargo test -p okkama-compiler --lib --test keyed_actions
cargo test -p okkama-cli --test lsp_modules
cargo clippy -p okkama-compiler -p okkama-cli --all-targets -- -D warnings
```

The entire workspace was never tested. The final full compiler run from
`okkama-rs` passed: 1189 passed, zero failed, 3 pre-existing ignored tests.
Final focused checks passed: 313 compiler unit tests and 53 keyed-action
integration tests. The LSP protocol suite passed 9/9. Clippy with `--all-targets`
and `-D warnings` passed for both changed crates, also from `okkama-rs`.
The final release build passed. Its IR specimen matches the excerpts below;
all five ordinary IR outputs and three SPB outputs match the clean baseline
byte for byte. CLI fmt/check and the expected outcomes/lines of all 13 OCS
keyed sources also pass on that final release binary.

- TextMate: `perl vscode-okkama/t/grammar.t`, 366 passed.
- OCS: `conformance/ocs coverage`, `coverage --check`, `validate` passed their
  generation/currentness/validation checks. The suite-wide coverage report
  still has 1134 existing gaps and 362 uncovered mandatory contracts; it is
  not a claim of complete suite-wide coverage.
- All 13 keyed OCS sources compile with their intended success/rejection and
  rejection line. Runtime outputs have not been verified in this session.
- `t/lang/keyed-actions.ok` (22 TAP assertions) and imported support compile;
  formatting a second time produces the same bytes. `man` prints flat actions.
- All 79 ordinary example programs pass `okkama check`. This does not replace
  the requested output comparison from `python3 examples/check.py`.
- Checks of `std/strings/buffer.ok`, `std/math/rounding.ok`,
  `std/template2/generate.ok` and `std/web/reply.ok` pass.
- Bible `build.py` passed and regenerated both editions.

## Blocked acceptance checks

- [ ] OCS runtime conformance, std runtime suites and `python3 examples/check.py`:
  the project requires Docker for suites with network/process capabilities.
  Docker's Unix socket is denied in the sandbox. Escalation was attempted;
  the approval mechanism returned `approval request failed`.
- [ ] `python3 tools/t/run.py --configs sparrow --cage --okkama BIN t/lang/keyed-actions.ok`:
  cage exits before launching the program because `/bin/ps` is denied.
  Escalation was attempted and returned `approval request failed`.
- [ ] Bible `build.py --check`: compile-only examples check, but runtime examples
  cannot start through cage for the same `/bin/ps` restriction. Escalation
  returned `approval request failed`.

No runtime acceptance item is marked complete on the basis of compilation.
The remaining actions are to rerun these commands in the required isolation
with execution permissions, then verify their outputs. Phase B remains separate.

## Existing-program comparison against e572d5615

A clean `git archive e572d5615` was extracted into
`/private/tmp/1629-v2-baseline-src` and built with Rust 1.100.1 and the same
CARGO_TARGET_DIR. Baseline and candidate commands use identical source paths
and this checkout's std. The following IR outputs are byte-identical:

- `examples/syntax/requests.ok`
- `examples/statistics/describe.ok`
- `examples/calendar/month.ok`
- `std/strings/buffer.ok`
- `std/math/rounding.ok`

The three executable examples also have byte-identical SPB:

| Source | SHA-256 |
|---|---|
| requests | `04ad50163baa36c9d1b9db2e3f94274fd47b1f5df34acf549da3cb63883ba60f` |
| describe | `fa8f64db458911c5385e8027f7f2ae7714c8fe3ceb79abf9a74f711c49b5c1fc` |
| month | `9b1fa6828f1554c2d904eb90642a9bf914671f8c15df0cc023d933f1a9393eab` |

## Reproducible IR specimen

Use `OKKAMA_IR_PASSES=none okkama ir FILE` with this program and the tree's std:

```okkama
module keyed;
import "io/stdout" take Stdout;
object Messages {
    Messages();
    text(=> "auth/login", email, password is string) is string { email + password; }
    text(=> "debug" as key, message is string) is string { key + ": " + message; }
    status(=> 404 as code) is int { code; }
}
main() is int {
    let messages = Messages();
    Stdout().writeln(messages.text(=> "auth/login", email: "Ada", password: "!"));
    Stdout().writeln(messages.text(=> "debug", message: "OK"));
    Stdout().writeln(messages.status(=> 0x194).string());
    0;
}
```

Relevant real output:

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

func @Messages.status$key$2(%0: Messages) -> int [method Messages] {
^b0:
    %1: int = const 404
    ret %1
}

    %4: str = call @Messages.text$key$0(%0, %2, %3)
    %8: str = call @Messages.text$key$1(%0, %7)
    %11: int = call @Messages.status$key$2(%0)
```

## Files changed

- `CHANGELOG.md`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate.control/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate.control/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-duplicate/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-enum-identity.control/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-enum-identity.control/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-enum-identity/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-enum-identity/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-int-duplicate.control/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-int-duplicate.control/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-int-duplicate/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-int-duplicate/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-order/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-order/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-payload-enum.control/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-payload-enum.control/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-payload-enum/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-payload-enum/main.ok`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-typed/case.json`
- `conformance/cases/L03-control-flow-and-calls/calls.static-key-typed/main.ok`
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
- `okkama-rs/crates/okkama-cli/tests/lsp_modules.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/call.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/consts.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/keyed.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/check/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/analysis/registry.rs`
- `okkama-rs/crates/okkama-compiler/src/doc/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/complete.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/index.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/lint.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/outline.rs`
- `okkama-rs/crates/okkama-compiler/src/ide/tests.rs`
- `okkama-rs/crates/okkama-compiler/src/lowering/std_paths.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/ast/mod.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/format.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/limits.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/parser/decl.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/parser/expr.rs`
- `okkama-rs/crates/okkama-compiler/src/syntax/print/build.rs`
- `okkama-rs/crates/okkama-compiler/tests/keyed_actions.rs`
- `t/lang/keyed-actions.ok`
- `t/support/keyed.ok`
- `vscode-okkama/syntaxes/okkama.tmLanguage.json`
- `vscode-okkama/t/grammar.t`
