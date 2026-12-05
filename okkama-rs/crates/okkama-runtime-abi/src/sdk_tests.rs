//! The Rust extension SDK's boundary (#1238), checked from the workspace, which the SDK's packages do not contain.
//! okkama-ext, okkama-ext-macros and okkama-ext-abi are packaged and built on their own, so these checks cannot
//! live in them: a packaged crate has only its own files.
use std::path::{Path, PathBuf};

const CRATES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
const SDK: [&str; 3] = ["okkama-ext", "okkama-ext-macros", "okkama-ext-abi"];

/// The dependency names under `[dependencies]`, sorted.
fn dependencies(manifest: &str) -> Vec<String> {
    let mut section = false;
    let mut names = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') { section = line == "[dependencies]"; continue; }
        if section && !line.is_empty() && !line.starts_with('#') {
            names.push(line.split([' ', '=']).next().unwrap().to_owned());
        }
    }
    names.sort();
    names
}

/// Every file path a Rust source names for the compiler to read: `include_str!`, `include_bytes!`, `include!`
/// and `#[path = …]`, with the line it is on.
fn included_paths(source: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    for (number, line) in source.lines().enumerate() {
        for marker in ["include_str!(\"", "include_bytes!(\"", "include!(\"", "#[path = \""] {
            let mut rest = line;
            while let Some(at) = rest.find(marker) {
                rest = &rest[at + marker.len()..];
                let end = rest.find('"').expect("a closed string literal");
                found.push((number + 1, rest[..end].to_owned()));
                rest = &rest[end..];
            }
        }
    }
    found
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() { rust_files(&path, out); } else if path.extension().is_some_and(|e| e == "rs") { out.push(path); }
    }
}

/// Files a crate's sources include from outside the crate's own directory.
fn escaping_includes(root: &Path) -> Vec<String> {
    let root = root.canonicalize().unwrap();
    let mut files = Vec::new();
    for dir in ["src", "tests", "benches", "examples"] { rust_files(&root.join(dir), &mut files); }
    let mut escaping = Vec::new();
    for file in files {
        for (line, included) in included_paths(&std::fs::read_to_string(&file).unwrap()) {
            let target = file.parent().unwrap().join(&included);
            let inside = target.canonicalize().map(|t| t.starts_with(&root)).unwrap_or(false);
            if !inside { escaping.push(format!("{}:{line}: {included}", file.display())); }
        }
    }
    escaping
}

/// The SDK stays a closed set: okkama-ext, its macros and the ABI crate, over crates.io dependencies only; no
/// compiler, Sparrow or other workspace crate, so it builds and publishes on its own.
#[test]
fn sdk_dependencies_stay_outside_the_workspace() {
    let manifest = |name: &str| std::fs::read_to_string(format!("{CRATES}/{name}/Cargo.toml")).unwrap();
    assert_eq!(dependencies(&manifest("okkama-ext")), ["num-bigint", "okkama-ext-abi", "okkama-ext-macros"]);
    assert_eq!(dependencies(&manifest("okkama-ext-macros")), ["proc-macro2", "quote", "syn"]);
    let abi = manifest("okkama-ext-abi");
    assert_eq!(dependencies(&abi), Vec::<String>::new());
    assert!(!abi.contains("[dev-dependencies]") && !abi.contains("[build-dependencies]"), "okkama-ext-abi has no dependencies");
}

/// The value of `key = "…"` (or a bare value) in a manifest's `[package]` table.
fn package_key(manifest: &str, key: &str) -> Option<String> {
    let mut section = "";
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') { section = line; continue; }
        if section != "[package]" { continue; }
        let Some((name, value)) = line.split_once('=') else { continue };
        if name.trim() == key { return Some(value.trim().trim_matches('"').to_owned()); }
    }
    None
}

/// The three crates are released together: one version, the exact pin of the macros, the same edition and MSRV
/// written out (not inherited from the workspace, whose MSRV follows the toolchain), a README, the wire ABI in
/// `[package.metadata.okkama]` equal to the ABI the code speaks, and no build script, `links` or features.
#[test]
fn sdk_crates_are_released_together() {
    let manifest = |name: &str| std::fs::read_to_string(format!("{CRATES}/{name}/Cargo.toml")).unwrap();
    let version = package_key(&manifest("okkama-ext"), "version").unwrap();
    for name in SDK {
        let text = manifest(name);
        assert_eq!(package_key(&text, "version").as_deref(), Some(version.as_str()), "{name}'s version");
        assert_eq!(package_key(&text, "edition").as_deref(), Some("2024"), "{name}'s edition, written out");
        assert_eq!(package_key(&text, "rust-version").as_deref(), Some("1.97"), "{name}'s MSRV, written out");
        assert_eq!(package_key(&text, "readme").as_deref(), Some("README.md"), "{name}'s readme");
        assert!(Path::new(&format!("{CRATES}/{name}/README.md")).exists(), "{name} has a README.md");
        for absent in ["build", "links"] { assert_eq!(package_key(&text, absent), None, "{name} has no {absent}"); }
        assert!(!Path::new(&format!("{CRATES}/{name}/build.rs")).exists(), "{name} has no build script");
        assert!(!text.contains("[features]"), "{name} has no features");
    }
    let pin = format!("okkama-ext-macros = {{ version = \"={version}\"");
    assert!(manifest("okkama-ext").contains(&pin), "okkama-ext pins okkama-ext-macros exactly ({pin})");
    let abi = format!("[package.metadata.okkama]\next-abi = {}\n", crate::ext::OKKAMA_EXT_ABI);
    for name in ["okkama-ext", "okkama-ext-abi"] {
        assert!(manifest(name).contains(&abi), "{name} declares the wire ABI it speaks");
    }
}

/// Each SDK crate ships the project's licence. Cargo packages nothing from outside a crate's directory, so every
/// crate holds a copy of the root LICENSE (and of any NOTICE*, COPYRIGHT* or AUTHORS* there), byte for byte, and
/// lists it where the manifest has an `include`. The licence stays the workspace's (`license.workspace = true`,
/// GPL-3.0-only); a copy that drifts from the root fails here, before tools/sdk/check.py finds it in the packages.
#[test]
fn sdk_crates_carry_the_project_license() {
    let repo = format!("{CRATES}/../..");
    let notice = |n: &str| ["NOTICE", "COPYRIGHT", "AUTHORS"].iter().any(|p| n.to_uppercase().starts_with(p));
    let mut legal: Vec<String> = std::fs::read_dir(&repo).unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n == "LICENSE" || notice(n))
        .collect();
    legal.sort();
    assert!(legal.iter().any(|n| n == "LICENSE"), "the repository has a LICENSE");
    let workspace = std::fs::read_to_string(format!("{CRATES}/../Cargo.toml")).unwrap();
    assert!(workspace.contains("license = \"GPL-3.0-only\""), "the workspace licence is GPL-3.0-only");
    for name in SDK {
        let text = std::fs::read_to_string(format!("{CRATES}/{name}/Cargo.toml")).unwrap();
        assert!(text.contains("license.workspace = true"), "{name} takes the workspace licence");
        assert_eq!(package_key(&text, "license-file"), None, "{name} names its licence by SPDX, not by file");
        let include = text.lines().find(|line| line.starts_with("include = "));
        for file in &legal {
            let root = std::fs::read(format!("{repo}/{file}")).unwrap();
            let copy = std::fs::read(format!("{CRATES}/{name}/{file}")).unwrap_or_else(|e| panic!("{name}/{file}: {e}"));
            assert!(copy == root, "{name}/{file} differs from the repository's {file}; copy it again");
            if let Some(include) = include {
                assert!(include.contains(&format!("\"{file}\"")), "{name}'s include lists {file}: {include}");
            }
        }
    }
}

/// A packaged SDK crate holds only its own directory, so none of its sources (tests included: the package ships
/// them) may read a file outside it; one that did built in the workspace and failed in the package.
#[test]
fn sdk_sources_include_only_their_own_files() {
    for name in SDK {
        let escaping = escaping_includes(Path::new(&format!("{CRATES}/{name}")));
        assert!(escaping.is_empty(), "{name} includes files outside its package:\n{}", escaping.join("\n"));
    }
}

/// The scan itself: an include that leaves the crate is found, one inside it is not.
#[test]
fn an_include_from_a_sibling_crate_is_found() {
    let source = "let a = include_str!(\"../Cargo.toml\");\nlet b = include_bytes!(\"../../other/x\"); #[path = \"m.rs\"] mod m;";
    assert_eq!(included_paths(source),
        [(1, "../Cargo.toml".to_owned()), (2, "../../other/x".to_owned()), (2, "m.rs".to_owned())]);
    let scratch = std::env::temp_dir().join(format!("okkama-sdk-includes-{}", std::process::id()));
    let src = scratch.join("inner/src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(scratch.join("inner/Cargo.toml"), "").unwrap();
    std::fs::write(scratch.join("outer.txt"), "").unwrap();
    std::fs::write(src.join("lib.rs"),
        "const A: &str = include_str!(\"../Cargo.toml\");\nconst B: &str = include_str!(\"../../outer.txt\");\n").unwrap();
    let escaping = escaping_includes(&scratch.join("inner"));
    std::fs::remove_dir_all(&scratch).unwrap();
    assert_eq!(escaping.len(), 1, "{escaping:?}");
    assert!(escaping[0].ends_with("lib.rs:2: ../../outer.txt"), "{escaping:?}");
}
