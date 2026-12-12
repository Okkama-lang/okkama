# okkama-ext

The Rust SDK for [Okkama](https://github.com/Okkama-lang/okkama) native extensions: ordinary Rust functions become
natives an Okkama program calls, through the extension C ABI 1.

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
okkama-ext = "0.1.1"
```

```rust
use okkama_ext::{Failure, extension, native};

#[native]
fn add(a: i64, b: i64) -> i64 { a.wrapping_add(b) }

#[native]
fn greeting(name: &str) -> Result<String, Failure> {
    if name.is_empty() {
        return Err(Failure::new("empty_name", "a greeting needs a name"));
    }
    Ok(format!("Hello, {name}!"))
}

extension!("greet/native", [add, greeting], states: []);
```

`okkama ext declare` prints the Okkama declarations of the built library; `okkama run --ext LIBRARY` or a Blade
package with `[native] crate = "native"` loads it. The guide, from an empty project to a Blade package, and the
reference are in [docs/extensions.md](https://github.com/Okkama-lang/okkama/blob/main/docs/extensions.md).

**Compatibility.** An SDK version speaks one wire ABI (`[package.metadata.okkama] ext-abi`, here 1), and a host
loads an extension only of the ABI it speaks. The table of SDK versions, ABIs, Okkama releases and platforms that
were actually tested is in docs/extensions.md; this README does not repeat it. A newer host may offer extras
beyond ABI 1 (Okkama 0.7.10 and later); `okkama_ext::extras::revision()` is `None` on an older host, and the SDK keeps its
ABI-1 path for anything a host does not offer. The host loads extensions on Unix only. Build with unwinding (the default): `panic = "abort"` ends the host process on a panic.

**Versions.** The SDK has its own semver, apart from Okkama's. `okkama-ext`, `okkama-ext-macros` and
`okkama-ext-abi` are released together with the same version; `okkama-ext` pins the macros exactly. Before 1.0 a
new wire ABI, a breaking Rust API change or a higher MSRV raises the minor version. MSRV: Rust 1.97.

**License:** MIT OR Apache-2.0, at your option; the texts are in this package's `LICENSE-MIT` and `LICENSE-APACHE`.
This covers the SDK crates only: the Okkama compiler, runtime and standard library are GPL-3.0-only.
