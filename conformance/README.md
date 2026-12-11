# Okkama Conformance Suite (OCS)

An implementation-independent, executable specification of Okkama. Every case is
an ordinary Okkama program (`.ok`) with a JSON sidecar stating what must be
observed. The same programs and the same expectations run unchanged against
the Rust implementation (Sparrow VM) or any future interpreter, compiler, VM or JIT — only the adapter
configuration changes.

* Suite version: see `VERSION` and `release.json` (currently **0.1.0, draft**:
  coverage obligations are not complete, so no implementation can pass the
  release gate yet — see `coverage/COVERAGE.md`).
* Normative rules of the suite: [`SPECIFICATION.md`](SPECIFICATION.md).
* Adapter protocol: [`adapters/PROTOCOL.md`](adapters/PROTOCOL.md).
* Authoring cases: [`CONTRIBUTING.md`](CONTRIBUTING.md).
* Contract inventory, discrepancy ledger and design study: [`contracts/`](contracts/README.md).

## Quick start

Requirements: Python 3.9+ (standard library only) for the runner; whatever the
implementation under test needs (Rust for the Rust adapter).

```sh
cd conformance
./ocs validate                                   # metadata, discovery, contracts, profiles, ledger
python3 runner-tests/test_runner.py              # runner self-tests (deliberate failures)
python3 runner-tests/test_schema_sync.py
python3 runner-tests/test_rust_adapter.py        # Rust adapter: engine, build cache

./ocs run --adapter adapters/rust/adapter.json --profile full-release -j 8
./ocs run --adapter adapters/rust/adapter.json --profile bootstrap
./ocs run --adapter adapters/rust/adapter.json --profile full-release --adapter-env OCS_RUST_ENGINE=sparrow
./ocs run --adapter adapters/rust/adapter.json --profile full-release --case L05   # id prefix filter

./ocs coverage --results reports/runs/<run>      # contract -> cases -> results
./ocs gate --results reports/runs/<run>          # release-gate verdict (+ --out claim.json)
./ocs gate --profile frontend --results ...      # milestone verdict, never a release claim
./ocs diff --left reports/runs/<previous> --right reports/runs/<sparrow>
./ocs mutate --adapter adapters/rust/adapter.json   # mutation controls must all be killed
```

Each run writes `results.jsonl` (raw evidence per case: command, request,
response, stdout/stderr bytes, process status, source hashes), `summary.json`
and `summary.md`. Non-passing cases keep their temporary directory for
inspection (`--keep failed`).

The Rust adapter uses Sparrow. Removed engines are rejected (#584, #585).
Results for one engine do not establish support in another. The selected engine appears in each run's adapter configuration.

## The language report and the language gate (#1400)

The 0.8.0 gate is about the language alone. Contracts carry a `scope`; the gate profile
`profiles/language-core.json` counts only `scope: language` contracts and the mandatory cases that are
evidence for them (a case importing a std module outside the profile's `std_allow_list`, or needing an
environment outside its `environment_within`, is cross-surface and proves no language rule). It needs one
run per engine it names, from the same suite tree and the same implementation revision. The Rust adapter
reports the engine in `--info`: `sparrow-interpreter` under `SPARROW_CORE_INTERPRET=1`, otherwise
`sparrow-jit`.

```sh
cd conformance
T=/path/to/target        # e.g. okkama-work/t-<worktree>
CARGO_NET_OFFLINE=true ./ocs run --adapter adapters/rust/adapter.json --profile language-core \
  --adapter-env OCS_RUST_TARGET_DIR=$T -j 4 --quiet --out reports/runs/lang-jit
CARGO_NET_OFFLINE=true ./ocs run --adapter adapters/rust/adapter.json --profile language-core \
  --adapter-env OCS_RUST_TARGET_DIR=$T --adapter-env SPARROW_CORE_INTERPRET=1 --timeout-scale 4 \
  -j 4 --quiet --out reports/runs/lang-interp

./ocs report --results reports/runs/lang-jit --results reports/runs/lang-interp --out reports/language
./ocs gate --profile language-core --results reports/runs/lang-jit --results reports/runs/lang-interp
```

`--profile language-core` runs only the language evidence; a `full-release` run (as the Wave runs it)
serves the report and the gate as well. `ocs report` writes `language-report.json` and
`language-report.md`: per contract, aspect and engine one verdict of `missing-mapping`, `not-run`,
`skipped`, `unsupported`, `failing` or `passing`, with the suite tree, git commit and implementation
revision of each run. `ocs gate --profile language-core` is PASSED only when every required aspect is
passing on every engine and nothing else is open; each reason it prints is one missing piece of evidence.
`ocs validate` prints the language scope's counts (contracts, required aspects, missing mappings,
evidence and cross-surface cases, negatives without `rejection.line` or `control_of`) on every run.

A language negative names where its first diagnostic must point (`expect.rejection.line`, file and line;
the Rust adapter reports it as `failure.location`) and its positive control (`control_of`, the passing
case that differs from it in the one offending expression). The gate counts negatives without either as
open oracle obligations: a negative that fails on an unrelated error is not evidence.

Updating obligations: a new language rule gets a contract with `scope: language`, anchored references
(`docs/agents/language.md#3.4`, `docs/OkkamaBible/chapters/en/16-enums.md#exhaustiveness`, `#NNNN` for an
owner ruling) and, for each aspect, `required` or an N/A whose reason is specific to the rule; its cases
map to it in the same change. A count is not coverage: the report says what each mapped case proves on
each engine, and `runner-tests/test_runner.py` (`LanguageGateBehaviour`) proves the gate fails on a
missing mapping, a missing engine run, skipped or unsupported evidence and a wrong expected result
(`IncrementalCheck` does the same for `ocs changed`). New builtins need a row in `contracts/builtins.json`
(Bible appendix B); a negative needs `rejection.line` and a positive control `<negative id>.control`, the same
fixture with the one offending expression repaired.

### In CI

- **Wave, job "Language gate" (blocking).** It runs after the two conformance jobs (`sparrow` and
  `sparrow-interp`, each a `full-release` run), downloads their results and runs `ocs report` and
  `ocs gate --profile language-core` on them. It fails when an engine's results are missing, when the two runs
  come from different suite trees or implementations (the adapter's source fingerprint), and for every reason
  the gate prints. The artifact `language-report` holds `language-report.json`, `language-report.md` and
  `gate.json`; the step summary shows the verdict.
- **CI, job "Language rules changed with their tests" (pull requests).** `ocs changed --base <merge base>`
  compares the suite with the base branch and fails when a new or changed `scope: language` contract has a
  required aspect without evidence, a new or changed language negative lacks `rejection.line` or
  `control_of`, or a case or language contract disappears without an explanation in the ledger or a
  successor case. `ocs changed --print-cases` lists the new and changed cases to run first locally.

```sh
./ocs changed --base origin/develop          # the incremental check a pull request gets
./ocs run --adapter adapters/rust/adapter.json --profile language-core \
  $(./ocs changed --base origin/develop --print-cases | sed 's/^/--case /')
```

### Residual limitations

What the language gate does not establish, so that a green gate is not read as more than it is:

- **Coverage is per aspect, not per program.** Each language contract has normal, boundary, invalid and
  interaction evidence or a rule-specific N/A. That is a reviewed minimum, not a proof that every program
  behaves; the gate never claims "100% language coverage".
- **A rejection names a line, not a column or a message.** `rejection.line` proves the first diagnostic is
  on the intended line; a fixture written on one line (the equality one-liners) cannot tell two
  expressions on that line apart, so its positive control carries the proof. Diagnostic text is not
  normative (#1438 is an example of a message to improve).
- **Failing runs:** exit status 1, the category and the primary error's type are normative (DEC-06); the
  cause chain and the secondary cleanup lines are informative and not asserted.
- **Documented limits are informative** (DEC-08): only exceeding the pattern nesting limit is pinned, as a
  rejection rather than a crash; the source size, node count, import bounds and `repeat` result limit are
  not language guarantees. Budgets, stack depth and JIT limits are implementation limits (OUT-06).
- **Cross-surface cases are not language evidence.** 14 mandatory cases import std modules outside the
  DEC-09 allow-list or need other environments; the rules they touch rely on their pure twins. Their own
  behaviour stays in the release gate.
- **Out of the language scope:** the `-t` runner, `okkama man`, `fmt`, `lint`, the editor, `blade`, the
  native ABI, the standard library and the application scenarios (OUT-01 to OUT-10). They keep their own
  gates; their references are checked for staleness but not gated.
- **Two engines of one implementation.** The gate names Sparrow's JIT and interpreter; another
  implementation needs its own adapter and engine labels in the profile.
- **Timing.** A case that exceeds its budget (× `--timeout-scale`, 4 for the interpreter) is a TIMEOUT and
  fails the gate; slow shared runners can therefore fail it without a semantic change (see the Wave run's
  annotations before blaming the code).
- **The Bible's generated files** (`docs/OkkamaBible/OkkamaBible*.md`, PDF) are rebuilt at release; the
  chapters are the source the contracts cite.

## Locating the implementation and the standard library

* The standard library root defaults to `../std` (relative to this directory,
  set in `release.json`) and can be overridden with `OCS_STDLIB_ROOT=/path` or
  `--stdlib-root /path`. It is passed explicitly to every adapter.
* The Rust adapter builds `OCS_RUST_IMPLEMENTATION_ROOT` (default
  `../../okkama-rs`). Override with
  `--adapter-env OCS_RUST_IMPLEMENTATION_ROOT=/elsewhere/okkama-rs`.

If the suite is extracted into its own repository, keep this directory layout
and point those settings at the implementation and library checkouts.

## Layout

```
conformance/
  ocs                    command-line entry point
  README.md SPECIFICATION.md CONTRIBUTING.md VERSION release.json
  schema/                JSON Schemas (generated from runner/ocs/model.py)
  contracts/             contract inventories, std inventory, discrepancy ledger, design study
  cases/L00-...L13-...   one directory per case: case.json + main.ok (+ modules, data)
  harness/okkama/        Okkama support module copied into harness cases (conformance/check)
  fixtures/              suite-owned loopback service fixtures
  adapters/              adapter protocol and the Rust adapter
  runner/ocs/            runner package (stdlib-only Python)
  runner-tests/          runner self-tests, fake adapter, mutation controls
  profiles/              fixed profile definitions
  coverage/              generated coverage matrix
  defects/               implementation defect records referenced by cases
  reports/               run outputs, gate/diff/mutation reports, final report
  tools/                 std inventory, schema writer, ledger renderer
```

## What a pass means

`ocs gate` applies the release rule of `SPECIFICATION.md` §2: all mandatory
cases PASS in all member profiles, from the same suite tree, with complete
coverage and no unresolved contract. Profile runs report counts of every
status; unsupported, blocked or not-run cases are never folded into a
percentage of "supported" passes.
