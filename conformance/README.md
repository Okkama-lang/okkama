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
missing mapping, a missing engine run, skipped or unsupported evidence and a wrong expected result.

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
