//! Shared linker contract for the three shipped CLI executables (#1173, #1446).

fn main() {
    println!("cargo:rerun-if-changed=../../tools/cli-build.rs");
    // Use the target, not the build host: Linux and wasm keep their existing flags.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // macOS 12.0 for this package only: rustc reads the variable from its own
        // environment and passes `-mmacosx-version-min=12.0` when it links the
        // binaries (and their tests). A workspace-wide `[env]` also reached host
        // proc-macro dylibs, where a 12.0 target makes the linker emit chained
        // fixups by default (#1446). It overrides an inherited value, so Make,
        // packaging, PGO and plain cargo builds agree.
        println!("cargo:rustc-env=MACOSX_DEPLOYMENT_TARGET=12.0");
        // Scope this to binaries: forcing chains on proc-macro dylibs exposes the
        // current Apple linker/loader's mis-aligned LINKEDIT string-pool defect.
        println!("cargo:rustc-link-arg-bins=-Wl,-fixup_chains");
    }
}
