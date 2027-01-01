//! #1933: a build has of the main file what `main` reaches, as it has of every other module; the rest of the file is
//! checked all the same.
mod tree;

use std::path::PathBuf;
use std::process::Output;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Program(PathBuf);

impl Program {
    fn new(text: &str) -> Self {
        let number = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("okkama-unused-test-{}-{number}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("main.ok"), format!("module app;\n{text}")).unwrap();
        Self(dir)
    }

    fn okkama(&self, args: &[&str]) -> Output {
        tree::okkama().args(args).current_dir(&self.0).output().unwrap()
    }

    /// The names of the objects and the functions of the built program.
    fn built(&self) -> Vec<String> {
        let output = self.okkama(&["build", "main.ok", "-o", "main.spb"]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let program = okkama_sparrow::decode(&std::fs::read(self.0.join("main.spb")).unwrap()).unwrap();
        let objects = program.objects.iter().map(|object| object.name.clone());
        objects.chain(program.functions.iter().map(|function| function.symbol.clone())).collect()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const HELPED: &str = "import \"async/lock\" take Lock;\n\
    object Used { Used(); size() is int { 1; } spare() is int { 2; } }\n\
    hidden object Helper { Helper(); lock() is Lock { Lock(); } }\n\
    role Spare { text() is string; }\n\
    test \"a helper\" { Helper().lock(); confirm Used().spare() == 2; }\n\
    main() is int { confirm Used().size() == 1; 0; }\n";

#[test]
fn a_build_has_what_main_reaches_and_the_tests_keep_their_helpers() {
    let program = Program::new(HELPED);
    let names = program.built();
    assert!(names.iter().any(|name| name.contains("Used.size")), "{names:?}");
    for unused in ["Helper", "Lock", "spare"] {
        assert!(!names.iter().any(|name| name.contains(unused)), "{unused} in {names:?}");
    }
    for args in [&["run", "main.ok"][..], &["run", "-t", "main.ok"]] {
        let output = program.okkama(args);
        assert!(output.status.success(), "{args:?}: {}", String::from_utf8_lossy(&[output.stdout, output.stderr].concat()));
    }
}

/// A file without `main` is a module: all of it is built.
#[test]
fn a_module_is_built_whole() {
    let names = Program::new("object Spare { Spare(); size() is int { 1; } }\n").built();
    assert!(names.iter().any(|name| name.contains("Spare.size")), "{names:?}");
}

/// The errors that only lowering finds: they are the program's, whether `main` reaches them or not.
#[test]
fn an_error_in_unused_code_fails_every_command() {
    for (object, message) in [
        ("object Unused { has a is int; has b is int; Unused() { self.a = 1; } }", "Object \"Unused\" field \"b\" was not initialized"),
        ("object Unused { Unused(); big() is int { self.big(); } }", "Infinite recursion: \"Unused.big\" cannot complete without calling itself"),
        (
            "object Used { Used(); size() is int { 1; } big() is int { self.more(); } more() is int { self.big(); } }",
            "Infinite recursion: \"Used.big\" cannot complete without recursive calls through \"Used.more\"",
        ),
        (
            "object Held { Held(); destroy { } }\nobject Unused { Unused(); held() is Held { once let held = Held(); held; } }",
            "once let cannot keep a resource: its value would outlive the scope that releases it",
        ),
    ] {
        let program = Program::new(&format!("{object}\nmain() is int {{ {} 0; }}\n", if object.contains("Used()") { "Used().size();" } else { "" }));
        for args in [&["check", "main.ok"][..], &["run", "main.ok"], &["build", "main.ok", "-o", "main.spb"]] {
            let output = program.okkama(args);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.code() == Some(1) && stderr.contains(message), "{args:?} {object}: {stderr}");
        }
    }
}
