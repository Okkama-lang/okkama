# Contributing to Okkama

- 🐛 Bugs: a minimal `.ok` program with expected and actual behavior is perfect.
- 💡 Design questions are welcome — Okkama says "no" a lot, and every "no" has a
  written rationale in the [Book](docs/OkkamaBook.md).
- 🤝 Pull requests: small and focused, with a test (a Rust test or a
  conformance case). CI must stay green.
- 🤖 Using an AI assistant? Give it the
  [guide for LLM agents](docs/LLM-GUIDE.md) first.

## Building and testing

```sh
make build                        # okkama, sparrow, blade, host cryptography built in (release)
make test                         # cargo test --workspace
make dist                         # packages for this machine into dist/
cd conformance && ./ocs run --adapter adapters/rust/adapter.json --profile full-release -j 8
```

`tools/build-icu-collation.sh` builds the pinned ICU 76.1 into `.runtime/`
for `locale/collation`; without it those natives report `unsupported`.

GitHub Actions run the tests on Linux and macOS and the conformance suite on
Sparrow for each push and pull request ([CI](.github/workflows/ci.yml)).
[Packages](.github/workflows/packages.yml) are built for every platform on
each push to `develop` (the `nightly` pre-release) and published as a release
for each `vX.Y.Z` tag, which must match the version in `okkama-rs/Cargo.toml`.

```text
okkama/
├── okkama-rs/        Rust implementation: compiler, Sparrow (Tweed),
│                     Sparrow runtime and natives, LSP, fmt, lint, blade
├── std/              standard library
├── docs/             the Book (EN/RU) and the guide for LLM agents
├── conformance/      conformance suite (OCS) and its runner
├── tools/            packaging and data generators for std (CLDR, IANA, ISO, ICU, tzdb)
└── vscode-okkama/    VS Code extension: highlighting + language server
```
