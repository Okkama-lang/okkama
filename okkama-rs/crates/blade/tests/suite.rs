//! `blade test` runs the tests of the whole project (#1676): what it finds, what it runs together and what it reports.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Project(PathBuf);

impl Project {
    /// An empty project: `blade.toml` with `manifest`, and `files`.
    fn new(name: &str, manifest: &str, files: &[(&str, &str)]) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("blade-suite-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Self(root);
        project.write("blade.toml", manifest);
        for (file, text) in files {
            project.write(file, text);
        }
        project
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// `blade ARGS`: its status, standard output and standard error.
    fn blade(&self, args: &[&str]) -> (i32, String, String) {
        let bin = std::env::var_os("OKKAMA_TEST_BIN_DIR").map(PathBuf::from).unwrap_or_else(|| {
            let test = std::env::current_exe().unwrap();
            test.ancestors().find(|dir| dir.join("blade").is_file()).unwrap().to_path_buf()
        });
        let Output { status, stdout, stderr } = Command::new(bin.join("blade")).args(args).current_dir(&self.0)
            .env("BLADE_OKKAMA", bin.join("okkama"))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"))
            .output().unwrap();
        (status.code().unwrap(), String::from_utf8(stdout).unwrap(), String::from_utf8(stderr).unwrap())
    }

    /// The modules run, as their headers say, and the last paragraph; the status is `status`.
    #[track_caller]
    fn tests(&self, args: &[&str], status: i32) -> (Vec<String>, String) {
        let (code, out, err) = self.blade(&[&["test"], args].concat());
        assert_eq!(code, status, "{out}{err}");
        let modules = out.lines().filter_map(|line| line.strip_prefix("=== MODULE ")).map(str::to_string).collect();
        (modules, out.rsplit_once("\n\n").map_or("", |(_, last)| last).to_string())
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const BUILD: &str = "[module]\nname = \"sample\"\n[build]\nentry = \"src/main.ok\"\n";

const MAIN: &str = "module main;\n\nimport \"inner/value\" take Value;\n\nmain() is int { Value().number(); }\n";

const PLAIN: &str = "module main;\n\nmain() is int { 0; }\n";

fn value(number: i64) -> String {
    format!(
        "module inner;\n\nobject Value {{\n    Value();\n    number() is int {{ {number}; }}\n}}\n\n\
         test \"the inner value\" {{\n    test.is(Value().number(), 42);\n}}\n"
    )
}

fn entry_test(name: &str) -> String {
    format!("\ntest \"{name}\" {{\n    test.is(1, 1);\n}}\n")
}

/// A module `name` with one passing test for each of `tests`.
fn suite(name: &str, imports: &str, tests: &[&str]) -> String {
    let tests: String = tests.iter().map(|test| entry_test(test)).collect();
    format!("module {name};\n\n{imports}{tests}")
}

fn main_with(tests: &[&str]) -> String {
    MAIN.to_string() + &tests.iter().map(|test| entry_test(test)).collect::<String>()
}

#[test]
fn every_module_is_tested_and_one_failure_does_not_stop_the_rest() {
    let broken = main_with(&[]) + "\ntest \"the entry\" {\n    test.is(1, 2);\n}\n";
    let p = Project::new("all", BUILD, &[("src/main.ok", &broken), ("src/inner/value.ok", &value(0))]);
    let (modules, last) = p.tests(&[], 1);
    assert_eq!(modules, ["src/main.ok", "src/inner/value.ok"]);
    assert_eq!(
        last,
        "FAIL: 2 failures, 2 tests in 2 modules\n    src/main.ok: the entry\n    src/inner/value.ok: the inner value\n"
    );
    p.write("src/main.ok", &main_with(&["the entry"]));
    assert_eq!(p.tests(&[], 1).1, "FAIL: 1 failure, 2 tests in 2 modules\n    src/inner/value.ok: the inner value\n");
    p.write("src/inner/value.ok", &value(42));
    assert_eq!(p.tests(&[], 0).1, "PASS: 2 tests in 2 modules\n");
    // An entry module without tests is not run.
    p.write("src/main.ok", MAIN);
    assert_eq!(p.tests(&[], 0), (vec!["src/inner/value.ok".into()], "PASS: 1 test in 1 module\n".into()));
}

#[test]
fn a_module_runs_once_however_many_import_it() {
    let base = suite("base", "", &["base"]) + "\nobject One {\n    One();\n    number() is int { 1; }\n}\n";
    let side = |module: &str, name: &str| {
        suite(module, "import \"base\" take One;\n", &[name])
            + "\nobject " + name + " {\n    " + name + "();\n    number() is int { One().number(); }\n}\n"
    };
    let main = "module main;\n\nimport \"left\" take Left;\nimport \"right\" take Right;\n\n\
                main() is int { Left().number() + Right().number(); }\n";
    let waiting = "module waiting;\n\nobject Later {\n    \
                   Later();\n    async number() is int { 3; }\n}\n\nasync test \"it waits\" {\n    test.is(await Later().number(), 3);\n}\n";
    let p = Project::new("diamond", BUILD, &[
        ("src/main.ok", main), ("src/left.ok", &side("left", "Left")), ("src/right.ok", &side("right", "Right")),
        ("src/base.ok", &base), ("tests/waiting.ok", waiting),
    ]);
    let (modules, last) = p.tests(&[], 0);
    assert_eq!(modules, ["src/base.ok", "src/left.ok", "src/right.ok", "tests/waiting.ok"]);
    assert_eq!(last, "PASS: 4 tests in 4 modules\n");
}

#[test]
fn files_of_one_module_are_tested_together() {
    // Three files of the entry, seven tests; an imported module, two.
    let manifest = BUILD.replace("\"src/main.ok\"", "[\"src/main.ok\", \"src/one.ok\", \"src/two.ok\"]");
    let inner = value(42) + &entry_test("another inner");
    let p = Project::new("files", &manifest, &[
        ("src/main.ok", &main_with(&["m1", "m2", "m3"])),
        ("src/one.ok", &suite("main", "", &["o1", "o2"])), ("src/two.ok", &suite("main", "", &["t1", "t2"])),
        ("src/inner/value.ok", &inner),
    ]);
    let (modules, last) = p.tests(&[], 0);
    assert_eq!(modules, ["src/main.ok src/one.ok src/two.ok", "src/inner/value.ok"]);
    assert_eq!(last, "PASS: 9 tests in 2 modules\n");
    p.write("src/inner/value.ok", &(value(0) + &entry_test("another inner")));
    assert!(p.tests(&[], 1).1.starts_with("FAIL: 1 failure, 9 tests in 2 modules\n"));
    // The same tests in a file of the entry module run once there.
    let bare = value(42);
    p.write("src/inner/value.ok", bare.split_once("\ntest ").unwrap().0);
    p.write("src/two.ok", &suite("main", "", &["t1", "t2", "the inner value", "another inner"]));
    assert_eq!(p.tests(&[], 0), (vec!["src/main.ok src/one.ok src/two.ok".into()], "PASS: 9 tests in 1 module\n".into()));
    // A module that nothing imports counts too.
    p.write("tests/alone.ok", &suite("alone", "", &["alone"]));
    assert_eq!(p.tests(&[], 0).1, "PASS: 10 tests in 2 modules\n");
}

#[test]
fn a_file_beside_its_module_reaches_its_hidden_declarations() {
    let secret = "module inner;\n\nobject Value {\n    Value();\n    number() is int { Secret().number(); }\n}\n\n\
                  hidden object Secret {\n    Secret();\n    number() is int { 42; }\n}\n";
    let beside = "module inner;\n\ntest \"the secret\" {\n    \
                  test.is(Secret().number(), 42);\n}\n";
    let p = Project::new("beside", BUILD, &[
        ("src/main.ok", MAIN), ("src/inner/value.ok", secret), ("src/inner/value_test.ok", beside),
    ]);
    let (modules, last) = p.tests(&[], 0);
    assert_eq!(modules, ["src/inner/value.ok src/inner/value_test.ok"]);
    assert_eq!(last, "PASS: 1 test in 1 module\n");
}

#[test]
fn an_app_narrows_the_suite_to_its_modules() {
    let main = |module: &str| format!(
        "module main;\n\nimport \"../{module}\" take Value;\n\nmain() is int {{ Value().number(); }}\n");
    let module = |name: &str| value(42).replace("module inner;", &format!("module {name};"));
    let user = |name: &str| format!(
        "module {name}_suite;\n\nimport \"../src/{name}\" take Value;\n\n\
         test \"{name} from outside\" {{\n    test.is(Value().number(), 42);\n}}\n");
    let p = Project::new("apps", "[apps.\"a/one\"]\n[apps.\"b/two\"]\n", &[
        ("src/a/one.ok", &main("first")), ("src/b/two.ok", &main("second")),
        ("src/first.ok", &module("first")), ("src/second.ok", &module("second")),
        ("tests/first.ok", &user("first")), ("tests/second.ok", &user("second")),
        ("tests/alone.ok", &suite("alone", "", &["alone"])),
    ]);
    // The suite belongs to the project, so several apps need no name.
    let every = ["src/first.ok", "src/second.ok", "tests/alone.ok", "tests/first.ok", "tests/second.ok"];
    assert_eq!(p.tests(&[], 0).0, every);
    assert_eq!(p.tests(&["--all"], 0).0, every);
    assert_eq!(p.tests(&["a/one"], 0).0, ["src/first.ok", "tests/first.ok"]);
    assert_eq!(p.tests(&["b/two"], 0).0, ["src/second.ok", "tests/second.ok"]);
    let (code, _, error) = p.blade(&["test", "nothing"]);
    assert!(code == 2 && error.contains("no app \"nothing\""), "{error}");
}

#[test]
fn only_the_projects_own_files_are_searched() {
    let broken = suite("broken", "", &[]) + "\ntest \"broken\" {\n    test.is(1, 2);\n}\n";
    let p = Project::new("own", &format!("{BUILD}[test]\nexclude = [\"fixtures/**\"]\n"), &[
        ("src/main.ok", MAIN), ("src/inner/value.ok", &value(42)),
        ("pkg/other/src/broken.ok", &broken), ("target/broken.ok", &broken), (".cache/broken.ok", &broken),
        ("vendor/library/blade.toml", "[module]\nname = \"library\"\n"), ("vendor/library/src/broken.ok", &broken),
        ("fixtures/bad/broken.ok", "module broken;\n\nobject {\n"),
    ]);
    assert_eq!(p.tests(&[], 0), (vec!["src/inner/value.ok".into()], "PASS: 1 test in 1 module\n".into()));
    // Without the exclusion a file that cannot be read as a program is a failure, not a silent gap.
    p.write("blade.toml", BUILD);
    let (modules, last) = p.tests(&[], 1);
    assert_eq!(modules, ["fixtures/bad/broken.ok", "src/inner/value.ok"]);
    assert!(last.starts_with("FAIL: 1 failure, 1 test in 2 modules\n    fixtures/bad/broken.ok: no verdict ("), "{last}");
}

#[test]
fn a_project_without_tests_says_so() {
    let p = Project::new("empty", BUILD, &[("src/main.ok", PLAIN)]);
    let (code, out, error) = p.blade(&["test"]);
    assert_eq!((code, out.as_str()), (4, ""));
    assert!(error.contains("no tests"), "{error}");
}

#[test]
fn documentation_examples_are_counted() {
    let inner = "module inner;\n\n// A value.\n//\n// ```okkama,run\n// import \"io/stdout\" take Stdout;\n// Stdout().writeln(Value().number().string());\n// ```\n\
                 // ```output\n// 42\n// ```\nobject Value {\n    Value();\n    number() is int { 42; }\n}\n";
    let p = Project::new("doc", BUILD, &[("src/main.ok", MAIN), ("src/inner/value.ok", inner)]);
    assert_eq!(p.tests(&[], 0), (vec!["src/inner/value.ok".into()], "PASS: 1 test in 1 module\n".into()));
}

#[test]
fn what_a_test_prints_does_not_change_the_count() {
    let noisy = "module noisy;\n\nimport \"io/stdout\" take Stdout;\n\ntest \"noisy\" {\n    Stdout().writeln(\"--- FAIL: other\");\n    \
                 Stdout().writeln(\"--- PASS: other\");\n    test.is(1, 1);\n}\n";
    let p = Project::new("noisy", BUILD, &[("src/main.ok", PLAIN), ("tests/noisy.ok", noisy)]);
    assert_eq!(p.tests(&[], 0).1, "PASS: 1 test in 1 module\n");
}

#[test]
fn malformed_exclusions_are_reported() {
    for (section, message) in [
        ("[test]\nskip = []\n", "unknown key \"skip\" in [test] (known: exclude)"),
        ("[test]\nexclude = \"a\"\n", "[test] exclude must be a list of globs"),
        ("[test]\nexclude = [\"../a\"]\n", "invalid relative glob \"../a\""),
        ("[test]\nexclude = [\"a[\"]\n", "[test] exclude: invalid glob"),
    ] {
        let p = Project::new("malformed", &format!("{BUILD}{section}"), &[("src/main.ok", MAIN), ("src/inner/value.ok", &value(42))]);
        let (code, _, error) = p.blade(&["test"]);
        assert!(code == 2 && error.contains(message), "{error}");
    }
}
