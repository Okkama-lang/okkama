# Reference documentation audit — 0.8.0 (#1428)

Candidate: `65af5319d` (0.7.10 code candidate; its workspace version field is
still `0.7.9`, so executable version strings alone are not provenance). Worktree: `docs/reference-080`, initial
HEAD `bbd5abaea6723c165997173498989582f361f3e6`. The source trees used here
(`okkama-rs`, `std`, `tools`, `vscode-okkama`, `.github`, `Makefile`, `install.sh`)
have no diff against the candidate. Documents are English only. No compiler,
runtime or std changes, commits, pushes, board changes or CHANGELOG changes.

Read the binding r080 protocol, `CLAUDE.md`, the LLM guide, map README and
relevant state/decision/pipeline/rule entries, and the 0.7.10 CHANGELOG in
`p-0710`. The task's explicit no-commit instruction supersedes the protocol's
commit step. Shared map files belong to the coordinator; this ledger records
this lane's state and decisions.

Source paths in the table are relative to the repository root; crate paths
abbreviated `crates/` mean `okkama-rs/crates/`. Source inspection and test-source
inspection are distinguished from executed tests. Historical compatibility
rows in extensions.md remain historical evidence, not newly executed checks.

| document/section | what was checked (rule, API, flag, example) | candidate SHA | evidence (command and result, test, conformance case, source line) | outcome |
|---|---|---|---|---|
| Task / #1428 | Public task description | 65af5319d | `gh issue view 1428 --repo Okkama-lang/okkama`: API connection failed; escalated retry rejected by automatic approval (`approval request failed`). No remote mutations. | marked |
| All / provenance | Candidate code versus worktree | 65af5319d | `git diff 65af5319d --stat -- okkama-rs std tools vscode-okkama .github Makefile install.sh`: empty. | ok |
| All / release tools | One offline release build under shared bench.lock | 65af5319d | The task's exact lockf command waited without starting Cargo; a bounded retry (`lockf -t 1 -k ... cargo build ...`) exited 75, `already locked`. Used the user-authorized no-lockf fallback, same target and -j 4. Cargo first failed creating a temporary sibling of the absent target root; escalation was automatically rejected (`approval request failed`). Creating only the explicitly writable target root with mkdir allowed the normal sandboxed build to start. The offline `cargo build --offline -j 4 --release -p okkama-cli -p sparrow-cli -p blade-cli` then completed successfully. Every execution below used these binaries and this worktree's std. | ok |
| extensions / introduction | Trusted in-process library versus port helper, CBOR | 65af5319d | `crates/sparrow-core/src/ext.rs` uses dlopen/dlsym; `host/native_ext/values.rs` exposes typed host values. Port alternatives cross-reference retained. | ok |
| extensions / C ABI 1 | Descriptor ABI/size, slot kinds, status handling, state ownership, drop | 65af5319d | `crates/okkama-ext-abi/include/okkama_ext.h:13–154`; loader `ext.rs:236–250`, bindings `ext.rs:284`; `host/native_ext.rs` and `native_ext/states.rs`. `cargo test --offline -j 4 -p okkama-ext-abi --test header`: 4/4 passed (layout, header agreement, ABI freeze, append-only extras). | ok |
| extensions / extras | Optional size-bounded table, once-per-library attach, revisions 1/2 | 65af5319d | Header extras section; loader `ext.rs:254–275`; `okkama-ext/src/extras.rs:20–82`; host `host/native_ext.rs:369–392`. C attach sample reports `attach calls 1 size 64 revision 2` plain/checked; SDK sample reports revision 2 / size 64 in sync and blocking calls on JIT/interpreter, including disabled entries. Disabling cancellation entries preserves revision 2. | fixed |
| extensions / C blocks | All 3 C fences, including layout sketch and entry signatures | 65af5319d | Extract each fence; `cc -std=c11 -Wall -Wextra -Werror -fsyntax-only -Iokkama-rs/crates/okkama-ext-abi/include FILE.c`: all exit 0. Layout sketch now declares the type before using it. | fixed |
| extensions / cancellation | Notification threads, lock reentrancy, cleanup, polling fallback | 65af5319d | `host/native_ext/asynchronous.rs`; `okkama-ext/src/watch.rs`; `okkama-cli/tests/extensions.rs:498–559` inspected. The existing `tools/sdk/check.py::conformance` helper ran all 5 programs in plain/checked modes and all 8 fault cases with notification entries on and off (36 successful checks total), using a path-built SDK 0.1.1 fixture. `watch.ok` exercises on_cancel and wait, `cancel.ok` polls, and `taken.ok` verifies give-back. No socket/process worker test was run. Poll intervals are settings, not settlement deadlines. | fixed |
| extensions / async bytes | Retain/release, alloc/finish/discard, threshold, checked mode | 65af5319d | `host/native_ext/values.rs:349–409`; `okkama-ext/src/bytes.rs`; `okkama-cli/tests/extensions.rs:566–609`. Checked mode refuses retain but still adopts HostBytes results; disabled entries preserve revision 2. The SDK sample at 2048 bytes passed on JIT/interpreter in normal, disabled-entry and checked modes; runtime counters confirm adopted blocks still occur in checked mode. Boundary lengths 1016/1017 select copying/retention respectively. Removed obsolete copy-cost measurements. | fixed |
| extensions / SDK versions, ABI freeze, license | SDK 0.1.1 manifests, exact macro pin, MSRV, features, licensing metadata | 65af5319d | All 3 `okkama-ext*/Cargo.toml`, ABI compile-time layout assertions and `okkama-ext-abi/tests/header.rs` inspected; no build scripts/features. Registry publication of 0.1.1 not verified offline. | marked |
| extensions / compatibility history | Historical 0.1.0 host matrix and registry walkthrough | 65af5319d | Explicitly labelled historical. Current SDK dependency path and intended registry version 0.1.1 distinguished. All guide fixture files remain verbatim (`tools/sdk/check.py` invariant). Old host archives/platforms not rerun. | marked |
| extensions / empty project to Blade package | Guide Rust/Okkama/TOML fences, generated declaration and output | 65af5319d | Executed blade new greet/hello; cargo new, generate-lockfile --offline, build --release --locked --offline; ext declare exactly matches native.ok; blade sync/build/run, checked run and direct exec match expected.txt; --no-native gives the documented missing-provider refusal. Only the SDK dependency was changed to the absolute 0.1.1 checkout path; ambient Cargo cache was used. | ok |
| extensions / macros, states and types | Shared/Box release, bytes declaration, Taken, mappings, reserved names | 65af5319d | `okkama-ext/src/lib.rs`, `bytes.rs`, `watch.rs`, macros `src/lib.rs`; fixture and macro compile tests inspected. Corrected blanket statement that every blocking argument/result copies. All four driver sketches compile against SDK 0.1.1 with concrete stubs (`cargo check --offline -j 4 --manifest-path .../sketches/Cargo.toml`, exit 0); guide Rust crate also builds offline in release mode. `cargo test --offline -j 4 -p okkama-ext -p okkama-ext-macros --lib`: 17 SDK and 13 macro tests passed. Driver sketches explicitly labelled. | fixed |
| extensions / declarations | Symbol grammar, own-module state names, signature binding, ext declare | 65af5319d | Header descriptor comments; `ext.rs:284–310`; `okkama-cli/tests/extensions.rs:337–355,407–409`; `okkama check` of the small/native declaration/wrapper fence exits 0. Runtime execution requires the matching library, now stated. ext declare may call attach; clarified that it executes no exported action. | fixed |
| extensions / loading, Blade and trust | --ext, --no-native, root allow, locked cdylib builds, stamps, pkg paths | 65af5319d | `sparrow-core/src/budget.rs:305–332`; `blade/src/native.rs`; tests `blade/tests/native.rs` and `extension_example.rs` inspected. The complete guide and `examples/extensions/thumbs` Blade sync/build/run steps passed; --no-native was refused with the documented messages. Guide direct exec also matched. Remaining path-bearing CLI examples are explicit artifact templates. | fixed |
| examples/extensions / README | Standalone imagekit build; Blade thumbs build/output and native refusal | 65af5319d | `cargo build --offline --locked -j 4 --manifest-path examples/extensions/imagekit/native/Cargo.toml` (isolated target): exit 0. With candidate CLIs on PATH and matching std: blade sync/build/run, run -- input output, checked run and --no-native executed. All 3 filename/dimension/SHA-256 lines equal expected.txt; PNG headers and independent hashlib.sha256 match; refusal prefix equals no-native.expected.txt. | ok |
| install / archive flow | macOS binary deployment commands, packaging, tar install, checksum | 65af5319d | package.sh --no-build validates all 3 binaries' minos 12.0/chained fixups, strips/signs and makes tar/symbol archives. Tar install to an isolated prefix succeeds; env/run without OKKAMA_STDLIB_DIR find the copied std and print Hello, Okkama!. .pkg creation is blocked as detailed below. `shasum -a 256 -c okkama-0.8.0-audit-macos-aarch64.tar.gz.sha256`: OK after archive-only packaging. | marked |
| install / packages | Asset names, platforms, glibc, macOS minimum, nightly names, crypto | 65af5319d | `tools/package.sh:49–64,204–300`, `tools/cli-build.rs`; `.github/workflows/packages.yml` matrix builds macOS arm64/x86_64 and Linux x86_64 against glibc 2.17. Linux aarch64 is a script target, not a published workflow platform. | fixed |
| install / source and PATH | make install prerequisites, prefix, std/ICU lookup, optional editor | 65af5319d | Makefile install target; `install.sh` hardcodes `okkama-rs/target/release`; optional ICU branch and editor target inspected. PATH step added. Executed make -o build install MAKE=true PREFIX=... in an isolated layout, staging the once-built binaries at install.sh's fixed path and skipping editor installation. Installed env/run both pass with OKKAMA_STDLIB_DIR unset; std is found under prefix/lib/okkama/std. Optional ICU absent, as documented. | fixed |
| install / first program | blade new, direct run, -t, fmt, lint, build and sparrow | 65af5319d | blade new creates src/main.ok and prints hello from okkama when run. Corrected explicit module version (Blade owns it), nonexistent hello.ok, and missing tests. Current file: run/build+sparrow print Hello, Okkama! and exit 0; -t reports one PASS; fmt -w and lint exit 0. No-test -t deliberately verified: status 4, Test run requires at least one test. | fixed |
| install / editor | LSP capabilities, settings, VSIX, VS Code and Node requirements | 65af5319d | `vscode-okkama/package.json`, `extension.js`, grammar; CLI `src/lsp.rs:121–138` advertises formatting, references, rename, completion, signatures; `tools/vscode/build-vsix.sh` requires Node 22.12+. GUI installation and extension activation not executed. | marked |
| tour / model | Roles, successor obligation, missing old job example reference | 65af5319d | Compiler lowering and role/successor conformance sources; changed introductory reference to the payment example actually present. | fixed |
| tour / all 11 Okkama fences | Positive fragments in concrete module/main scaffolds, fake test mode | 65af5319d | All 11 fences executed: ten fragments use concrete module/main scaffolds, the complete payment program runs verbatim. Roles also pass -t. Assertions check values; observed cleanup is flush then close. Replaced removed ??/!! with compact Presence match and Config.parse with Config().parse. Presence else and dropped Bottle successor fail as stated; try! with a throwing parser produces Panic: Unexpected error: DbError.closed. | fixed |
| tour / diagnostics | Every row of state-view table and omitted Shape case | 65af5319d | All 12 table rows match candidate message text with exactly one semantic error per fixture; imported hidden type and public hidden return use separate modules. Omitting Shape.point gives Non-exhaustive match: missing point. Constructor Available note is additional context, not part of the table's primary message. | ok |
| tour / Sparrow | Run/build commands, compilation timing, interpreter | 65af5319d | `sparrow-core/src/jit.rs`, `interp.rs`; corrected eager “every function before it runs” claim to compilation when needed. The tour's standalone hello.ok run/build/sparrow commands also print Hello, Okkama! with status 0. No performance measurements retained. | fixed |
| security / scope and how-to table | Candidate date, source/run/check/byte-input boundary | 65af5319d | `okkama-cli/src/main.rs`; `sparrow-core/src/lib.rs:109–155,1092`; audit scope now separates inspected regression sources from rerun tests. | fixed |
| security / §1 source | Parser 64/128/2^20, imports 1024/16384/256 MiB, specialization 256/262144, ordering, allocator checker | 65af5319d | `syntax/mod.rs:82–104`; `lowering/modules.rs:131–135`, `lowering/ctx.rs`; named robustness/import/name/lowering tests exist. Renamed IR pass test reference; sampled lexer test does not prove universal termination. | fixed |
| security / §1 fuzz | Nightly configuration, all targets | 65af5319d | `.github/workflows/fuzz.yml`, `tools/fuzz/run.sh:38`: lex/parse/analyze/ir_verify/spb/exec/cbor/ext. Latest remote job results unavailable, explicitly marked. | marked |
| security / §2 bytecode | Decode/verifier limits, stubs, frames, contracts, compile-cost estimate | 65af5319d | codec.rs:13,17,121,498; verify.rs:660–748; jit.rs:330,336,1246,1544; runtime.rs:30; contracts.rs; cited codec/verify/helper/handler tests inspected. No adversarial execution/stress run performed. | ok |
| security / §3 programs | Budget defaults, steps, uncatchable stop, graph release, SQLite/X509/RSA | 65af5319d | budget.rs:1–66; runtime.rs exhaustion; runtime-core heap/x509 PATH_STEPS=1024; native/ops.rs RSA aws-lc branch. Updated renamed step-count test. Provider timing/blinding not independently verified and explicitly marked. | marked |
| security / §3 cancellation | Cooperative natives versus CLI watchdog, host effects | 65af5319d | CLI watchdog implementations poll every 20 ms then sleep 1 second; run_limited installs no CLI watchdog. Corrected description. | fixed |
| security / §4 packages | Staging/recovery, advisory workflow, release gate | 65af5319d | blade/install.rs recover calls and transaction implementation; install test `an_interrupted_install_recovers_to_one_consistent_state`; audit.yml lockfile matrix and --deny warnings. Remote advisory/gate results not verified. | ok |
| security / §5 embedding | Native classification, memory accounting, panic containment, process-worker isolation | 65af5319d | budget.rs permits/permits_external/set_memory_probe; runtime.rs memory_used and panic handling; heap.rs:983–1015; worker_process.rs pool/kill/reap and worker.rs reconstruction. The Rust Limits fence type-checks with rustc --emit=metadata against the built sparrow_core rlib. Cited test definitions checked; worker/network/stress suites not run on macOS. | marked |
| security / §6 extensions | Explicit paths, suppressed loader versus preloaded host code, attach/bind, retained bytes and state accounting | 65af5319d | budget.rs:305–332, ext.rs:236–310, natives.rs:62, drivers.rs:137; native_ext/values.rs:349–409. Fixed token-lifetime and native-memory blanket claims. OS constructors remain trusted embedder responsibility. | fixed |
| CONTRIBUTING / build and test | Build/test/dist targets, OCS CLI and profile | 65af5319d | `make -n build install test dist`: valid recipes; actual test target is cargo test --release --workspace. `./conformance/ocs run --help`: exit 0; full-release profile exists. Full make test/conformance deliberately not run. Source installation recipe and archive packaging executed as noted below; .pkg creation remains sandbox-blocked. | fixed |
| CONTRIBUTING / layout and CI | Directory inventory, ICU path, nightly naming and tag validation | 65af5319d | Paths exist; tools/build-icu-collation.sh pins ICU 76.1; ci.yml/packages.yml inspected. Fixed rolling-nightly wording. | fixed |
| All / fenced configuration and command syntax | TOML and shell fragments | 65af5319d | All 6 extension TOML fences parsed with the candidate's toml crate; all non-transcript shell fences pass bash -n. Transcript commands were executed in the walkthrough. Guide checker invariant: all 8 fixture files remain verbatim in extensions.md. | ok |
| All / generated maps | Existing map checker | 65af5319d | `python3 tools/map/gen.py --check`: files.md and rules.md current. | ok |

## Findings and reproducible corrections

These are documentation defects, corrected here; no compiler/runtime defect was
identified. Use the release binary at `/Volumes/SamsungSSD/stuff/okkama-work/t-080-ref/release/okkama`
and `OKKAMA_STDLIB_DIR=/Volumes/SamsungSSD/stuff/okkama-work/p-080-ref/std`.

1. **Removed selection syntax in tour.** Old fragment `value ?? .some(v): v !! .none: 0;`
   fails at `??`: `?? / !! selection was removed; use a match with compact cases: match value { case Maybe.some(v): v; case _: 0; }`.
   The Presence example now uses an exhaustive compact match.
2. **Explicit module version in a Blade project.** Run `blade new hello`, put
   `module hello v1.0.0; main() is int { 0; }` in `hello/src/main.ok`, then
   `cd hello` and `okkama src/main.ok`: status 1,
   `Module version v1.0.0 is not allowed in a blade project: the version is set in blade.toml`.
   The installed guide now uses `module hello;`.
3. **No-test CLI example.** For a file containing `module hello; main() is int { 0; }`,
   `okkama -t FILE.ok` exits 4 with `okkama: Test run requires at least one test`.
   The first-program example now contains an inline test; it reports one PASS.
4. **Extras descriptions.** With the SDK sample from
   `okkama-cli/tests/extensions/rust`, use `OKKAMA_EXT_CANCEL_WATCH=0` and ask
   `host_extras()` / `host_extras_blocking()`: both still report revision 2,
   size 64 on this 64-bit host. For `pixels_block(len: 2048)` followed by
   `probe_view`, normal mode returns 1000, disabled entries and checked mode 0;
   checked-mode counters still include a host byte block. Corrected the claim
   that checked mode forces HostBytes result copies as well as argument copies.
5. **Source/package facts.** Fixed Linux glibc 2.17 versus 2.35, dated nightly
   names, built-in host crypto, Makefile's release test profile, stale security
   version/test citations and blanket token/native-memory statements. Removed
   copy/cancellation performance measurements from the extension guide.

## Verification limits

- GitHub issue #1428 could not be fetched: network failure and rejected escalation.
- The release build used the explicitly permitted fallback after lockf refused.
  It needed only creation of the writable target directory after Cargo's initial
  temporary-sibling permission failure; no expanded build permissions were used.
- `.pkg` creation via `tools/package.sh --no-build --installer` failed at pkgbuild
  with a write-permission refusal inside this sandbox. Escalated retry was
  automatically rejected (`approval request failed`). Archive packaging and
  source/archive installation are independent checks; no system prefix was changed.
- Linux package installation, actual macOS 12/Intel, a fresh network/Cargo cache,
  crates.io publication of SDK 0.1.1, remote CI/advisories, Gatekeeper and VS Code
  GUI activation remain unverified. Security claims requiring external proof are
  explicitly marked in the document. Historical compatibility rows were not rerun.
- Full make test, conformance, fuzz, network and process-worker suites were not run.
  No shared state/decision maps were edited; generated maps remain current.

## Local evidence and handoff

Raw fixtures, command outputs, diagnostics, SDK checker log, byte-path counters
and binary hashes are retained in
`/Volumes/SamsungSSD/stuff/okkama-work/t-080-ref/reference-audit/` on this Mac
(outside the documentation diff). They are audit artifacts, not installed tools
or a new supported test runner. The release tools remain in `t-080-ref/release`.

All available local reference checks are complete. Remaining verification is
limited to the environment/external items explicitly listed above. Changed
tracked documents: `docs/extensions.md`, `docs/install.md`, `docs/tour.md`,
`docs/security-model.md`, `CONTRIBUTING.md`; new acceptance record:
`docs/REFERENCE-AUDIT-0.8.0.md`. No commits were made.
