//! What a toolchain binary was built from (#1500): the commit, whether its sources were as committed, the cargo
//! profile and the compiler. `build.rs` records the facts when the binary is built; a fact it cannot find is
//! `unknown`. No user name or path of the build machine is recorded, and no time but the day in the version of an
//! unstable build (#1971).

pub mod arguments;
#[cfg(test)]
mod probe;

/// A stable release is `0.12.9`. An unstable build is named by its day and its number on that day, `0.13-20270102-1`
/// (#1971); one that nobody numbered has the day of its commit, `0.13-20270102`.
pub const VERSION: &str = env!("OKKAMA_BUILD_VERSION");
/// What `VERSION` is a build of, for a text that holds for all of them: `0.12.9`, or `0.13`.
pub const LINE: &str = env!("OKKAMA_BUILD_LINE");
/// The full commit hash, or empty when the sources had no Git metadata.
pub const COMMIT: &str = env!("OKKAMA_BUILD_COMMIT");
/// `clean`, `modified` or `unknown`.
pub const TREE: &str = env!("OKKAMA_BUILD_TREE");
/// The cargo profile, and `, PGO` when the binary was optimized with a profile of runs.
pub const PROFILE: &str = env!("OKKAMA_BUILD_PROFILE");
/// The Rust compiler's version and its LLVM.
pub const RUSTC: &str = env!("OKKAMA_BUILD_RUSTC");

/// What `PROGRAM -v` prints.
pub fn short(program: &str) -> String {
    format!("{program} {VERSION}\n")
}

/// What `PROGRAM --version` prints: the short line, then a line per fact.
pub fn full(program: &str) -> String {
    let commit = if COMMIT.is_empty() { "unknown (built without Git metadata)" } else { COMMIT };
    format!(
        "{}commit    {commit}\ntree      {TREE}\nprofile   {PROFILE}\nrustc     {RUSTC}\nplatform  {}-{}\n",
        short(program), std::env::consts::OS, std::env::consts::ARCH,
    )
}

#[cfg(test)]
mod tests {
    use super::probe::{Source, compiler, day, head_files, line, profile, source, sources, version};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A directory of its own, removed at the end.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("okkama-build-info-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn git(&self, args: &[&str]) -> String {
            let output = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false"])
                .arg("-C").arg(&self.0).args(args).output().unwrap();
            assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&output.stderr));
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }

        fn tree(&self) {
            self.write("okkama-rs/Cargo.toml", "[workspace]\n");
            self.write("okkama-rs/crates/a/src/lib.rs", "");
            self.write("okkama-rs/crates/a/tests/t.rs", "");
        }

        fn source(&self) -> Source {
            source(&self.0, &sources(&self.0))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn known(commit: &str, modified: bool) -> Source {
        Source { commit: Some(commit.to_string()), modified: Some(modified) }
    }

    #[test]
    fn the_commit_and_the_tree_are_the_repositorys() {
        let repo = Scratch::new("repo");
        repo.tree();
        repo.git(&["init", "-q"]);
        repo.git(&["add", "."]);
        repo.git(&["commit", "-qm", "one"]);
        let one = repo.git(&["rev-parse", "HEAD"]);
        assert_eq!(repo.source(), known(&one, false));

        // A file outside the binaries' sources does not matter: a test, a note.
        repo.write("okkama-rs/crates/a/tests/t.rs", "// changed");
        repo.write("notes.txt", "");
        assert_eq!(repo.source(), known(&one, false));
        repo.write("okkama-rs/crates/a/src/lib.rs", "// changed");
        assert_eq!(repo.source(), known(&one, true));

        let before = std::fs::read_to_string(&head_files(&repo.0)[1]).unwrap();
        repo.git(&["commit", "-qam", "two"]);
        let two = repo.git(&["rev-parse", "HEAD"]);
        assert_ne!(one, two);
        assert_eq!(repo.source(), known(&two, false));
        assert_ne!(std::fs::read_to_string(&head_files(&repo.0)[1]).unwrap(), before, "a commit changes a watched file");

        repo.write("okkama-rs/crates/a/src/new.rs", "");
        assert_eq!(repo.source(), known(&two, true));
    }

    #[test]
    fn an_archive_has_no_commit_even_inside_another_repository() {
        let unknown = Source { commit: None, modified: None };
        assert_eq!(unknown.tree(), "unknown");
        let outer = Scratch::new("outer");
        outer.write("README", "");
        outer.git(&["init", "-q"]);
        outer.git(&["add", "."]);
        outer.git(&["commit", "-qm", "another project"]);
        outer.tree();
        assert_eq!(outer.source(), unknown);
    }

    #[test]
    fn an_unstable_build_is_named_by_its_day() {
        let (given, day) = ("0.13-20270102-3", Some("20270101"));
        assert_eq!(version("0.13.0", given, day).unwrap(), given);
        assert_eq!(version("0.13.0", "", day).unwrap(), "0.13-20270101");
        assert_eq!(version("0.13.0", "", None).unwrap(), "0.13");
        assert_eq!(line("0.13.0"), "0.13");
        // A release is its number, and so is a pre-release that has a name of its own.
        for package in ["0.12.9", "0.14.0", "1.0.0", "0.13.0-alpha.1"] {
            assert_eq!(version(package, "", day).unwrap(), package);
            assert_eq!(version(package, package, day).unwrap(), package);
            assert_eq!(line(package), package);
        }
        // A name left over from another build.
        assert!(version("0.14.0", given, day).is_err());
        assert!(version("0.15.0", given, day).is_err());
        assert!(super::VERSION.starts_with(super::LINE));
    }

    #[test]
    fn the_day_of_a_commit_is_that_of_utc() {
        let repo = Scratch::new("day");
        repo.tree();
        repo.git(&["init", "-q"]);
        repo.git(&["add", "."]);
        let commit = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false"])
            .arg("-C").arg(&repo.0).args(["commit", "-qm", "one"]).env("GIT_COMMITTER_DATE", "2027-01-02T01:30:00+0300").status();
        assert!(commit.unwrap().success());
        assert_eq!(day(&repo.0).as_deref(), Some("20270101"));
    }

    #[test]
    fn the_profile_is_the_directory_and_pgo_is_a_flag() {
        let name = |dir: &str, flags: &str| profile(Path::new(dir), "release", flags);
        assert_eq!(name("/t/release/build/okkama-build-info-1/out", ""), "release");
        assert_eq!(name("/t/aarch64-apple-darwin/checked/build/okkama-build-info-1/out", ""), "checked");
        assert_eq!(name("/build/t/debug/build/okkama-build-info/1/out", ""), "debug");
        assert_eq!(name("/elsewhere/out", ""), "release");
        assert_eq!(name("/t/release/build/a/out", "--cfg\x1fokkama_release\x1f-Cprofile-use=/x"), "release, PGO");
        assert_eq!(name("/t/release/build/a/out", "-C\x1fprofile-use=/x"), "release, PGO");
        assert_eq!(name("/t/release/build/a/out", "-Cprofile-generate=/x"), "release, instrumented for PGO");
        assert_eq!(name("/t/release/build/a/out", "--cfg\x1fprofile-use=no"), "release");
    }

    /// This test runs from `target/PROFILE/deps`: the recorded profile is the one it was built in.
    #[test]
    fn the_recorded_profile_is_this_builds() {
        let exe = std::env::current_exe().unwrap();
        let recorded = super::PROFILE.split(',').next().unwrap();
        assert!(exe.iter().any(|part| part == recorded), "{recorded}: {}", exe.display());
    }

    #[test]
    fn the_compiler_is_named_with_its_llvm() {
        assert_eq!(compiler("rustc 1.97.1\nrelease: 1.97.1\nLLVM version: 22.1.2\n"), "1.97.1 (LLVM 22.1.2)");
        assert_eq!(compiler(""), "unknown");
        assert_ne!(super::RUSTC, "unknown");
    }

    #[test]
    fn the_report_has_a_line_per_fact() {
        let text = super::full("okkama");
        assert!(text.starts_with(&super::short("okkama")), "{text}");
        let keys: Vec<&str> = text.lines().skip(1).map(|line| line.split(' ').next().unwrap()).collect();
        assert_eq!(keys, ["commit", "tree", "profile", "rustc", "platform"]);
        assert!(super::COMMIT.is_empty() == (super::TREE == "unknown") || super::COMMIT.len() == 40, "{text}");
    }
}
