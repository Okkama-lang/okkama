# okkama-ext-macros

The procedural macros of [okkama-ext](https://crates.io/crates/okkama-ext), the Rust SDK for Okkama native
extensions. This crate is an implementation detail: depend on `okkama-ext`, which re-exports `#[native]`,
`#[state]` and `extension!` and pins this crate's exact version. Its output names only `::okkama_ext` paths and is
not usable without it.

**License:** MIT OR Apache-2.0, at your option; the texts are in this package's `LICENSE-MIT` and `LICENSE-APACHE`.
This covers the SDK crates only: the Okkama compiler, runtime and standard library are GPL-3.0-only.
