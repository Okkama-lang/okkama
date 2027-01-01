//! The programs of `bench/` compile with the std beside them. `bench/micro` has its own check, which runs them too; the
//! others run only before a release, and a change of std would be noticed there (#1937).
mod tree;

use std::path::{Path, PathBuf};

fn programs(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "micro") {
                programs(&path, found);
            }
        } else if path.extension().is_some_and(|extension| extension == "ok") {
            found.push(path);
        }
    }
}

#[test]
fn the_programs_of_the_release_measurements_compile() {
    let mut found = Vec::new();
    programs(&tree::root().join("bench"), &mut found);
    assert!(found.len() > 2, "{found:?}");
    for program in found {
        let output = tree::okkama().arg("check").arg(&program).output().unwrap();
        assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    }
}
