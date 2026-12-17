//! `okkama --version` (#1500): what this binary was built from, and which standard library it uses.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The build's facts, then the std directory and the digest of its modules, read now: the same digest on two machines
/// is the same standard library.
pub fn full(stdlib: &Path) -> String {
    let std = match digest(stdlib) {
        Ok((files, digest)) => format!("{}\n          {files} files, sha256 {digest}", stdlib.display()),
        Err(_) if !stdlib.exists() => format!("{} (missing)", stdlib.display()),
        Err(error) => format!("{} (unreadable: {error})", stdlib.display()),
    };
    format!("{}std       {std}\n", okkama_build_info::full("okkama"))
}

/// How many `.ok` files `stdlib` has, and the first 16 hex digits of the SHA-256 of their paths and contents.
fn digest(stdlib: &Path) -> std::io::Result<(usize, String)> {
    let mut files = Vec::new();
    modules(stdlib, "", &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for (name, path) in &files {
        let bytes = std::fs::read(path)?;
        hasher.update(name.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    let hex = hasher.finalize().iter().take(8).map(|byte| format!("{byte:02x}")).collect();
    Ok((files.len(), hex))
}

/// The `.ok` files under `dir`, each with its path from std's root, `/` between the parts on every system.
fn modules(dir: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path.file_name().map(|name| format!("{prefix}{}", name.to_string_lossy())) else { continue };
        if path.is_dir() {
            modules(&path, &format!("{name}/"), files)?;
        } else if name.ends_with(".ok") {
            files.push((name, path));
        }
    }
    Ok(())
}
