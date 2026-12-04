# okkama-ext-macros

The procedural macros of [okkama-ext](https://crates.io/crates/okkama-ext), the Rust SDK for Okkama native
extensions. This crate is an implementation detail: depend on `okkama-ext`, which re-exports `#[native]`,
`#[state]` and `extension!` and pins this crate's exact version. Its output names only `::okkama_ext` paths and is
not usable without it.

**License:** see the `license` field of this package and the repository.
