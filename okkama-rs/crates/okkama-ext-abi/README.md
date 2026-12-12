# okkama-ext-abi

The C ABI, version 1, between an [Okkama](https://github.com/Okkama-lang/okkama) host and a native extension: the
`okk_*` structures, the kind and status constants, `OKKAMA_EXT_ABI` and `OKKAMA_EXT_STACK`, and the normative C
header `include/okkama_ext.h`; also ABI 1's optional extras (`okk_extras`, `OKK_EXTRAS_REVISION` and the optional
export `okkama_extension_attach`), which a newer host offers without changing ABI 1. No dependencies and no Okkama
compiler or runtime types.

Rust extensions normally use [okkama-ext](https://crates.io/crates/okkama-ext) and never these names. A C
extension includes the header and exports `const okk_extension okkama_extension`.

**ABI 1 is frozen.** This crate checks the layouts at compile time on every target, and its tests compile the
header against the Rust definitions and compare the header's declarations with ABI 1 as released. A different ABI
gets a new `OKKAMA_EXT_ABI` number; `okkama-ext-abi` 0.1.x is ABI 1. The extras are outside that comparison, and
their revisions only ever append entries. The contract (threading, ownership, statuses)
is described in the header and in
[docs/extensions.md](https://github.com/Okkama-lang/okkama/blob/main/docs/extensions.md).

**License:** MIT OR Apache-2.0, at your option; the texts are in this package's `LICENSE-MIT` and `LICENSE-APACHE`.
This covers the SDK crates only: the Okkama compiler, runtime and standard library are GPL-3.0-only.
