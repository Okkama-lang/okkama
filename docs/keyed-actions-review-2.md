# Keyed actions: second review verification

Base: `feat/1629`, `12d0c3c31`. Toolchain: Rust 1.100.1. Phase B is excluded.
Changes remain uncommitted; `docs/map/state.md` and `decisions.md` are untouched.

## Findings

- [x] 1: Qualified calls reject mixed arguments before binding can discard a positional expression. Ordinary constructors, module-qualified natives, object methods and function values have compiler regression coverage and four OCS negative/control pairs. The existing missing-arrow diagnostic keeps its priority.
- [x] 2: Name/namespace/type probes use capture-free local visibility checks. `as` constant methods in one and two nested closures lower without runtime captures. Compiler regression and `t/lang/keyed-constant-binding.ok` cover this.
- [x] 3: A spread supplies the variadic tail only; it cannot stand in for missing fixed parameters. Compiler regression and an OCS negative/control pair check both rejection and a valid explicit fixed argument.
- [x] 4: Key completion accepts the `async` signature prefix. IDE and real stdio LSP regressions require both async and synchronous keys.
- [x] 5: The constant-binding exception applies to a bare name only. A binding shadows the namespace at the root of a composite selector. Compiler regression and an OCS negative/control pair cover the imported enum.
- [x] 6: Editable key spellings have an explicit accessibility result. Unavailable enum names are omitted from fixes and completion; display-only diagnostics can still name the enum. IDE and real stdio LSP regressions use a client importing only `A, Ea`.
- [x] 7: Incomplete signature selection normalizes integer spellings and uses evaluated visible constants. Arrow detection uses significant tokens, accepting preceding comments. IDE and real stdio LSP regressions cover `2`, `0x2`, computed `TWO`, argument completion and a completed call with `/* hi */`.
- [x] 8: Unused-hidden diagnostics use the source declaration's action name. IDE and real stdio LSP regressions reject `$key$` in warnings.
- [x] #1631: Each object caches a name-to-method-indices index on first lookup. Calls, bound methods, delegation, role implementation and cap diagnostics use the index. A hash of `(name, parameter types, variadic)` detects ordinary overload conflicts, skipping erroneous types as before. Vectors retain declaration order and first-conflict locations.

## Verification

From `okkama-rs`, with `RUSTUP_TOOLCHAIN=1.100.1` and
`CARGO_TARGET_DIR=/Volumes/SamsungSSD/stuff/okkama-work/wt-1629-target`:

- `cargo test -p okkama-compiler`: **1214 passed, 0 failed, 3 ignored**, including 68 keyed-action tests.
- `cargo test -p okkama-cli --test lsp_modules`: **12 passed**.
- `cargo clippy -p okkama-compiler -p okkama-cli --all-targets -- -D warnings`: passed.
- `cargo build -p okkama-cli --release`: passed.
- `python3 conformance/ocs validate`: passed. The twelve new OCS fixture inputs were also checked directly with the rebuilt CLI: six semantic rejections, six successful controls. The OCS adapter run was not completed: its default checked-profile build selected the old default toolchain rather than the requested toolchain; direct checks used the rebuilt Rust 1.100.1 binary.
- `okkama check t/lang/keyed-constant-binding.ok` with `OKKAMA_IMPORT_DIRS=$PWD/t/support`: passed. Runtime TAP execution in the standard cage was blocked by sandbox access to `/bin/ps`; the escalation request returned `approval request failed`.
- `python3 tools/map/gen.py` and `--check`: passed.
- `git diff --check`: passed.

The original release binary was built before editing and copied to `/private/tmp/okkama-1629-before`.
`okkama ir` output compared byte-for-byte for an object with ordinary `f(int)`,
an interposed keyed `f(=> 1)`, ordinary `f(string)`, unoverloaded `g`, and ordinary `f()`;
and separately for a role fake with the three ordinary overloads. Both comparisons
match, including `A.f#0`, `#1`, `#2` and `R$fake.f#0`, `#1`, `#2`.
Conflicting overload diagnostics for an ordinary object and a role fake also match
byte-for-byte between the original and changed release binaries.

## Release check timings

Reproduce with `python3 tools/perf/keyed-check.py BEFORE AFTER`. The script creates
pure compiler inputs, executes no Okkama code, warms up each binary once, alternates
binary order and reports medians of three subprocess runs. Build time is excluded.
Keyed and distinct-name rows declare N actions and call each once. The ordinary
overload row declares N signatures with a fixed 13-parameter list of `int`/`string`
combinations, avoiding an additional growing set of nominal types or growing arity.
Times are wall-clock milliseconds and include process startup.

| Input | 1000 before → after | 2000 before → after | 4000 before → after | 8000 before → after |
|---|---:|---:|---:|---:|
| Keyed, call every action | 13.99 → 11.41 | 19.89 → 15.32 | 48.01 → 25.56 | 158.49 → 51.75 |
| Distinct names, call every action | 11.06 → 8.90 | 17.66 → 12.56 | 44.43 → 20.50 | 148.53 → 38.25 |
| Ordinary overload declarations | 47.10 → 14.32 | 155.82 → 23.50 | 572.28 → 44.28 | 2214.26 → 86.35 |

The final release rebuild took 2m34s (excluded from timings). These alternating
measurements ran after compiler tests, clippy and both release builds had finished.
At 8000 actions the improvements are approximately 3.1x, 3.9x and 25.6x respectively.
The fixed overload parameter count makes total input size proportional to N.

The shorthand qualified-constructor OCS negative was also checked against the original
binary: it succeeds before the fix and receives the mixed-argument diagnostic after it.
Both ICE reproducers were compiled with `okkama ir` before/after: the constant closure
now lowers successfully, and the missing fixed parameter now receives a semantic error.

