//! Records what the binaries are built from (#1500); `src/probe.rs` says how each fact is found.

#[path = "src/probe.rs"]
mod probe;

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let set = |name: &str, value: &str| println!("cargo:rustc-env=OKKAMA_BUILD_{name}={value}");
    let var = |name: &str| std::env::var(name).unwrap_or_default();

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).expect("okkama-rs/crates/okkama-build-info").to_path_buf();
    let sources = probe::sources(&root);
    let source = probe::source(&root, &sources);
    set("COMMIT", source.commit.as_deref().unwrap_or(""));
    set("TREE", source.tree());
    for path in sources.iter().map(|path| root.join(path)).chain(probe::head_files(&root)) {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    set("PROFILE", &probe::profile(&PathBuf::from(var("OUT_DIR")), &var("PROFILE"), &var("CARGO_ENCODED_RUSTFLAGS")));
    let rustc = Command::new(var("RUSTC")).arg("-vV").output().map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    set("RUSTC", &probe::compiler(&rustc.unwrap_or_default()));
}
