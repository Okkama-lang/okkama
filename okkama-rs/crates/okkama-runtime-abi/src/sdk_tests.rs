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

/// The SDK's licence texts, kept once in tools/sdk/licenses (owner, 2026-12-05: the SDK is `MIT OR Apache-2.0`,
/// the rest of Okkama GPL-3.0-only). tools/sdk/check.py pins them to the official texts.
const SDK_LICENSES: [&str; 2] = ["LICENSE-APACHE", "LICENSE-MIT"];
/// What a crate's directory may hold besides its sources: a licence or notice file other than SDK_LICENSES (the
/// repository's GPL LICENSE copied back, say) would ship in the package next to them.
const LEGAL_PREFIXES: [&str; 5] = ["LICENSE", "COPYING", "NOTICE", "COPYRIGHT", "AUTHORS"];

/// Each SDK crate is `MIT OR Apache-2.0` and ships both texts. Cargo packages nothing from outside a crate's
/// directory, so every crate holds byte copies of tools/sdk/licenses/LICENSE-MIT and LICENSE-APACHE, lists them
/// where the manifest has an `include`, and holds no other licence or notice file. The workspace (the compiler,
/// Sparrow, std) stays GPL-3.0-only. A copy that drifts fails here, before tools/sdk/check.py finds it in the
/// packages.
#[test]
fn sdk_crates_carry_their_license() {
    let repo = format!("{CRATES}/../..");
    let reference = format!("{repo}/tools/sdk/licenses");
    let mut held: Vec<String> = std::fs::read_dir(&reference).unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    held.sort();
    assert_eq!(held, SDK_LICENSES, "tools/sdk/licenses holds exactly the SDK's two texts");
    let text = |name: &str| std::fs::read(format!("{reference}/{name}")).unwrap();
    assert!(text("LICENSE-APACHE").starts_with(b"\n                                 Apache License\n                           Version 2.0, January 2004\n"),
        "tools/sdk/licenses/LICENSE-APACHE is the Apache License 2.0");
    assert!(text("LICENSE-MIT").starts_with(b"MIT License\n\nCopyright (c) "), "tools/sdk/licenses/LICENSE-MIT is the MIT License");
    let workspace = std::fs::read_to_string(format!("{CRATES}/../Cargo.toml")).unwrap();
    assert!(workspace.contains("license = \"GPL-3.0-only\""), "the workspace licence stays GPL-3.0-only");
    for name in SDK {
        let manifest = std::fs::read_to_string(format!("{CRATES}/{name}/Cargo.toml")).unwrap();
        assert_eq!(package_key(&manifest, "license").as_deref(), Some("MIT OR Apache-2.0"), "{name}'s licence");
        assert!(!manifest.contains("license.workspace"), "{name} does not take the workspace's GPL-3.0-only");
        assert_eq!(package_key(&manifest, "license-file"), None, "{name} names its licence by SPDX, not by file");
        let include = manifest.lines().find(|line| line.starts_with("include = "));
        for file in SDK_LICENSES {
            let copy = std::fs::read(format!("{CRATES}/{name}/{file}")).unwrap_or_else(|e| panic!("{name}/{file}: {e}"));
            assert!(copy == text(file), "{name}/{file} differs from tools/sdk/licenses/{file}; copy it again");
            if let Some(include) = include {
                assert!(include.contains(&format!("\"{file}\"")), "{name}'s include lists {file}: {include}");
            }
        }
        let mut legal: Vec<String> = std::fs::read_dir(format!("{CRATES}/{name}")).unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| LEGAL_PREFIXES.iter().any(|p| n.to_uppercase().starts_with(p)))
            .collect();
        legal.sort();
        assert_eq!(legal, SDK_LICENSES, "{name} holds no other licence or notice file");
    }
}

/// Every source of the SDK (Rust, tests included, and the C header) starts with its SPDX licence identifier. The
/// rest of the repository has none: the SDK carries them because its files are copied into other projects.
#[test]
fn sdk_sources_state_their_license() {
    let mut files = Vec::new();
    for name in SDK { rust_files(Path::new(&format!("{CRATES}/{name}")), &mut files); }
    assert!(files.len() >= 10, "found the SDK's sources: {files:?}");
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.starts_with("// SPDX-License-Identifier: MIT OR Apache-2.0\n"), "{} starts with its SPDX line", file.display());
    }
    let header = std::fs::read_to_string(format!("{CRATES}/okkama-ext-abi/include/okkama_ext.h")).unwrap();
    assert!(header.starts_with("/* SPDX-License-Identifier: MIT OR Apache-2.0 */\n"), "okkama_ext.h starts with its SPDX line");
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
