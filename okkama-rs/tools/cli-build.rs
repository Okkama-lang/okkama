//! Shared linker contract for the three shipped CLI executables (#1173).

fn main() {
    println!("cargo:rerun-if-changed=../../tools/cli-build.rs");
    // Use the target, not the build host: Linux and wasm keep their existing flags.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Scope this to binaries: forcing chains on proc-macro dylibs exposes the
        // current Apple linker/loader's mis-aligned LINKEDIT string-pool defect.
        println!("cargo:rustc-link-arg-bins=-Wl,-fixup_chains");
    }
}
