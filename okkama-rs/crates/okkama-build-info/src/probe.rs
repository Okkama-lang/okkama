//! How the facts of a build are found. The build script runs it, and the tests of this crate too.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The commit a source tree is at and whether its files are as committed; `None` is not known.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    pub commit: Option<String>,
    pub modified: Option<bool>,
}

impl Source {
    pub fn tree(&self) -> &'static str {
        match self.modified {
            Some(true) => "modified",
            Some(false) => "clean",
            None => "unknown",
        }
    }
}

/// What the binaries are built from, relative to the repository root: the manifests, each crate without its tests,
/// the vendored crates and the pages compiled in. The standard library is not here: it is installed beside the
/// binaries and has a digest of its own in `okkama --version`.
pub fn sources(root: &Path) -> Vec<String> {
    let mut paths: Vec<String> = ["okkama-rs/Cargo.toml", "okkama-rs/Cargo.lock", "okkama-rs/.cargo", "okkama-rs/vendor",
        "okkama-rs/tools/cli-build.rs", "okkama-rs/tools/allocation-counter", "docs/agents"].map(String::from).to_vec();
    let mut crates: Vec<String> = std::fs::read_dir(root.join("okkama-rs/crates")).into_iter().flatten().flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    crates.sort();
    for name in crates {
        paths.extend(["Cargo.toml", "build.rs", "src"].map(|part| format!("okkama-rs/crates/{name}/{part}")));
    }
    paths.retain(|path| root.join(path).exists());
    paths
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git").env("TZ", "UTC").arg("--no-optional-locks").arg("-C").arg(root).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim_end().to_string())
}

/// The state of `paths` in the repository at `root`. An unpacked source archive has no commit, also when it lies
/// inside some other repository: that one does not track its manifest.
pub fn source(root: &Path, paths: &[String]) -> Source {
    let commit = git(root, &["ls-files", "--error-unmatch", "okkama-rs/Cargo.toml"])
        .and_then(|_| git(root, &["rev-parse", "--verify", "HEAD"]));
    let mut status = vec!["status", "--porcelain", "--untracked-files=normal", "--"];
    status.extend(paths.iter().map(String::as_str));
    let modified = commit.as_ref().and_then(|_| git(root, &status)).map(|changes| !changes.is_empty());
    Source { commit, modified }
}

/// The day of the commit, `20270102`.
pub fn day(root: &Path) -> Option<String> {
    git(root, &["log", "-1", "--format=%cd", "--date=format-local:%Y%m%d"])
}

/// What all the builds of `package`, the version in Cargo.toml, have in common: `0.13` of an unstable 0.13.0 — an odd
/// minor is unstable and has no releases — and otherwise the version itself.
pub fn line(package: &str) -> &str {
    let unstable = |line: &&str| line.split_once('.').and_then(|(_, minor)| minor.parse::<u32>().ok()).is_some_and(|minor| minor % 2 == 1);
    package.strip_suffix(".0").filter(unstable).unwrap_or(package)
}

/// The version of a build: the one it was `given`, or a name without a number for an unstable one that has none.
pub fn version(package: &str, given: &str, day: Option<&str>) -> Result<String, String> {
    let line = line(package);
    match (given, day) {
        ("", _) if line == package => Ok(package.to_string()),
        ("", Some(day)) => Ok(format!("{line}-{day}")),
        ("", None) => Ok(line.to_string()),
        _ if given == package || line != package && given.strip_prefix(line).is_some_and(|rest| rest.starts_with('-')) => Ok(given.to_string()),
        _ => Err(format!("OKKAMA_BUILD_VERSION={given} is not a version of {package} (okkama-rs/Cargo.toml)")),
    }
}

/// The files of Git that change when HEAD moves, so that the next build records the new commit.
pub fn head_files(root: &Path) -> Vec<PathBuf> {
    let mut names = vec!["HEAD".to_string(), "logs/HEAD".to_string()];
    names.extend(git(root, &["symbolic-ref", "--quiet", "HEAD"]));
    names.iter().filter_map(|name| git(root, &["rev-parse", "--git-path", name]))
        .map(|path| root.join(path)).filter(|path| path.exists()).collect()
}

/// The cargo profile and whether a PGO profile was used. Cargo tells a build script `release` for every profile that
/// inherits it; the name is the directory of the target above `build`.
pub fn profile(out_dir: &Path, reported: &str, rustflags: &str) -> String {
    let parts: Vec<String> = out_dir.iter().map(|part| part.to_string_lossy().into_owned()).collect();
    let name = parts.iter().rposition(|part| part == "build").and_then(|at| at.checked_sub(1)).map(|at| parts[at].as_str());
    let mut text = name.unwrap_or(reported).to_string();
    let flags: Vec<&str> = rustflags.split('\x1f').collect();
    let codegen = |option: &str| flags.iter().enumerate().any(|(at, flag)| {
        let value = match flag.strip_prefix("-C").or_else(|| flag.strip_prefix("--codegen=")) {
            Some("") => flags.get(at + 1).copied().unwrap_or(""),
            Some(value) => value,
            None => return false,
        };
        value.starts_with(option)
    });
    if codegen("profile-use=") {
        text.push_str(", PGO");
    }
    if codegen("profile-generate") {
        text.push_str(", instrumented for PGO");
    }
    text
}

/// `1.97.1 (LLVM 22.1.2)` from `rustc -vV`.
pub fn compiler(verbose: &str) -> String {
    let field = |name: &str| verbose.lines().find_map(|line| line.strip_prefix(name)).map(str::trim);
    match (field("release:"), field("LLVM version:")) {
        (Some(release), Some(llvm)) => format!("{release} (LLVM {llvm})"),
        (Some(release), None) => release.to_string(),
        _ => "unknown".to_string(),
    }
}
