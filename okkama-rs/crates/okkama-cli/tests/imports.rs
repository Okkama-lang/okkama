//! Глубина графа импортов (аудит S06, #20): обход не расходует стек
//! потока, а слишком глубокая цепочка — диагностика, не аварийный выход.
mod tree;

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "okkama-imports-test-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    /// `main.ok` → m1 → m2 → … → m`depth`; `last` — импорты последнего.
    fn chain(&self, depth: usize, last: &str) -> &Path {
        for index in 1..=depth {
            let import = if index < depth {
                format!("import \"m{}\" take T{};\n", index + 1, index + 1)
            } else {
                last.to_string()
            };
            let text = format!("module m{index};\n{import}object T{index} {{ T{index}(); }}\n");
            std::fs::write(self.0.join(format!("m{index}.ok")), text).unwrap();
        }
        let main = "module app;\nimport \"m1\" take T1;\nmain() is int { 0; }\n";
        std::fs::write(self.0.join("main.ok"), main).unwrap();
        &self.0
    }
}

impl WorkDir {
    /// The given files, by name, in the directory.
    fn files(&self, files: &[(&str, &str)]) -> &Path {
        for (name, text) in files {
            std::fs::write(self.0.join(name), text).unwrap();
        }
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn check(dir: &Path) -> Output {
    tree::okkama()
        .arg("check")
        .arg("main.ok")
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn a_deep_import_chain_checks_without_exhausting_the_stack() {
    let dir = WorkDir::new();
    let output = check(dir.chain(1000, ""));
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn an_import_chain_past_the_depth_limit_is_a_diagnostic() {
    // 16 000 модулей раньше переполняли стек (SIGABRT).
    let dir = WorkDir::new();
    let output = check(dir.chain(16_000, ""));
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("m1024.ok:2:1: semantic error: Import \"m1025\" nests deeper than 1024 modules"),
        "{stderr}"
    );
}

#[test]
fn a_cycle_at_the_end_of_a_long_chain_keeps_its_diagnostic() {
    let dir = WorkDir::new();
    let output = check(dir.chain(600, "import \"m598\" take T598;\n"));
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("m600.ok:2:1: semantic error: Import cycle detected: m598 -> m599 -> m600 -> m598"),
        "{stderr}"
    );
}

/// #1119: a diagnostic names an imported file relative to the current directory when the file is under it, and
/// by its path otherwise; the file the user named keeps the user's spelling. One rule for every command: check,
/// build and run report the same names, and a run-time trace follows it too.
#[test]
fn diagnostics_name_an_imported_file_relative_to_the_current_directory() {
    let dir = WorkDir::new();
    let root = dir.0.canonicalize().unwrap();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/bad.ok"), "module sub/bad;\nobject Bad {\n    Bad();\n    size() is int { missing; }\n}\n").unwrap();
    std::fs::write(root.join("main.ok"), "module app;\nimport \"sub/bad\" take Bad;\nmain() is int { Bad().size(); }\n").unwrap();
    let report = |cwd: &Path, command: &str, file: &str| {
        let output = tree::okkama().arg(command).arg(file).current_dir(cwd).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{command} {file}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let message = ":4:21: semantic error: Undefined variable \"missing\"\n";
    for command in ["check", "run"] {
        assert_eq!(report(&root, command, "main.ok"), format!("sub/bad.ok{message}"), "{command}");
        assert_eq!(report(&root.join("sub"), command, "../main.ok"), format!("bad.ok{message}"), "{command}");
        // Outside the current directory: the path as found.
        let elsewhere = std::env::temp_dir().join(format!("okkama-imports-elsewhere-{}", std::process::id()));
        std::fs::create_dir_all(&elsewhere).unwrap();
        let main = root.join("main.ok").display().to_string();
        assert_eq!(report(&elsewhere, command, &main), format!("{}{message}", root.join("sub/bad.ok").display()), "{command}");
        std::fs::remove_dir_all(&elsewhere).unwrap();
    }
}

/// #1244 across modules: a constant taken from another module cannot become a pattern binding, and a constant seen
/// only as `namespace.NAME` leaves the short name free to bind.
#[test]
fn a_taken_constant_cannot_be_a_pattern_binding_and_a_namespaced_one_leaves_the_name_free() {
    let shapes = "module shapes;\nconst zero = 0;\nenum Shape = (dot, circle(r is int));\n";
    let taken = WorkDir::new();
    let output = check(taken.files(&[
        ("shapes.ok", shapes),
        (
            "main.ok",
            "module app;\nimport \"shapes\" take zero, Shape;\n\
             main() is int { match Shape.circle(5) { case Shape.circle(zero) { zero; } case Shape.dot { 1; } } }\n",
        ),
    ]));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("Constant \"zero\" cannot be rebound by a pattern; bind another name"), "{stderr}");

    let namespaced = WorkDir::new();
    let dir = namespaced.files(&[
        ("shapes.ok", shapes),
        (
            "main.ok",
            "module app;\nimport \"io/stdout\" take Stdout;\nimport \"shapes\" take Shape;\nimport \"shapes\" as sh;\n\
             main() is int { let got = match Shape.circle(5) { case Shape.circle(zero) { zero + sh.zero; } case Shape.dot { 1; } }; \
             Stdout().writeln(got); 0; }\n",
        ),
    ]);
    let output = tree::okkama().arg("run").arg("main.ok").current_dir(dir).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "5\n");
}

/// #1856: a case of the value's own enum whose name the file did not take is refused for that, with the import to add as
/// the file already writes the module. Another enum of the same name keeps the message about types.
#[test]
fn a_pattern_of_an_enum_that_is_not_imported_says_so() {
    let dir = WorkDir::new();
    let root = dir.files(&[
        (
            "shapes.ok",
            "module shapes;\nenum Shape = (empty, round(radius is int));\n\
             object Shapes {\n    Shapes();\n    shape() is Shape { Shape.round(3); }\n    maybe() is Maybe<Shape> { Maybe.some(Shape.round(3)); }\n}\n",
        ),
        ("other.ok", "module other;\nenum Shape = (empty, round(radius is int));\n"),
    ]);
    let report = |imports: &str, body: &str| {
        std::fs::write(root.join("main.ok"), format!("module app;\nimport \"./shapes\" take Shapes;\n{imports}main() is int {{ {body} }}\n")).unwrap();
        let output = check(root);
        assert_eq!(output.status.code(), Some(1), "{body}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let hint = "Enum Shape is not imported: add `import \"./shapes\" take Shape;`";
    let top = "match Shapes().shape() { case Shape.round(r) { r; } else { 0; } }";
    let said = report("", top);
    assert!(said.contains(hint) && !said.contains("cannot match") && !said.contains("Undefined"), "{said}");
    let said = report("", "match Shapes().maybe() { case Maybe.some(Shape.round(r)) { r; } else { 0; } }");
    assert!(said.contains(hint) && !said.contains("cannot match"), "{said}");
    let said = report("import \"./other\" take Shape;\n", top);
    assert!(said.contains("Pattern Shape.round(r) cannot match a value of type Shape") && !said.contains("not imported"), "{said}");
}

/// `okkama COMMAND main.ok` in `dir`.
fn okkama(dir: &Path, command: &str) -> Output {
    tree::okkama().arg(command).arg("main.ok").current_dir(dir).output().unwrap()
}

/// What `okkama run` of the directory's `main.ok` prints.
fn ran(dir: &Path) -> String {
    let output = okkama(dir, "run");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// #1934: what only the tests of a file name is theirs: a program runs and builds without loading it, here without
/// the module there at all. `check` and `run -t` read the tests, so they need it.
#[test]
fn a_program_loads_nothing_that_only_tests_name() {
    let dir = WorkDir::new();
    let root = dir.files(&[
        (
            "main.ok",
            "module app;\nimport \"io/stdout\" take Stdout;\nimport \"thing\" take Thing;\nimport \"absent\" take Sample;\n\
             main() is int { Stdout().write(Thing().size()); 0; }\ntest \"a sample\" { Sample(); }\n",
        ),
        (
            "thing.ok",
            "module thing;\nimport \"absent\" as gone;\nimport \"absent\" take Sample;\nobject Thing {\n    Thing();\n    size() is int { 1; }\n    \
             test \"a sample\" { let text = `{Sample()}`; gone.Other(); }\n}\n",
        ),
    ]);
    assert_eq!(ran(root), "1");
    let built = tree::okkama().args(["build", "main.ok", "-o", "main.spb"]).current_dir(root).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    for command in [&["check"][..], &["run", "-t"]] {
        let output = tree::okkama().args(command).arg("main.ok").current_dir(root).output().unwrap();
        assert!(!output.status.success(), "{command:?}");
        let said = [output.stdout, output.stderr].concat();
        assert!(String::from_utf8_lossy(&said).contains("semantic error: Import \"absent\" not found"), "{command:?}: {}", String::from_utf8_lossy(&said));
    }
}

/// #1934: an import that the program names anywhere, or that nothing names, is loaded as before.
#[test]
fn a_program_loads_what_it_names_and_what_nothing_names() {
    for (line, named) in [
        ("import \"absent\" take Sample;", "object Held { has one is Sample; }"),
        ("import \"absent\" take Sample;", "object Held { Held(); text() is string { `{Sample().text()}`; } }"),
        ("import \"absent\" as gone;", "object Held { Held(); make() is void { gone.Sample(); } }"),
        ("import \"absent\" take Sample;", "role Held { text() is string; fake { text() is string { Sample().text(); } } }"),
        ("import \"absent\" take Other;", ""),
    ] {
        let dir = WorkDir::new();
        let text = format!("module app;\n{line}\nmain() is int {{ 0; }}\n{named}\ntest \"a sample\" {{ Sample(); gone.Sample(); }}\n");
        let output = okkama(dir.files(&[("main.ok", &text)]), "run");
        assert_eq!(output.status.code(), Some(1), "{text}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("main.ok:2:1: semantic error: Import \"absent\" not found"), "{text}{stderr}");
    }
}

/// #1934: of a folder, a program loads the files whose names it writes outside the tests.
#[test]
fn a_program_loads_of_a_folder_what_it_names_outside_tests() {
    let dir = WorkDir::new();
    std::fs::create_dir(dir.0.join("parts")).unwrap();
    std::fs::write(dir.0.join("parts/one.ok"), "module parts/one;\nobject One { One(); size() is int { 1; } }\n").unwrap();
    std::fs::write(dir.0.join("parts/two.ok"), "module parts/two;\nimport \"absent\" take Sample;\nobject Two { Two(); make() is void { Sample(); } }\n").unwrap();
    let root = dir.files(&[(
        "main.ok",
        "module app;\nimport \"io/stdout\" take Stdout;\nimport \"parts/*\";\nmain() is int { Stdout().write(parts.One().size()); 0; }\n\
         test \"two\" { parts.Two(); }\n",
    )]);
    assert_eq!(ran(root), "1");
    assert_eq!(okkama(root, "check").status.code(), Some(1));
}

/// #1934: `ordering()` and `order()` are there once `compare` is loaded, whoever names what it takes.
#[test]
fn the_order_of_values_needs_no_name_of_its_module() {
    let dir = WorkDir::new();
    let root = dir.files(&[(
        "main.ok",
        "module app;\nimport \"io/stdout\" take Stdout;\nimport \"compare\" take Order;\n\
         main() is int { Stdout().write([2, 1].ordering().map() -> n { n.string(); }.join(\" \")); 0; }\n\
         test \"less\" { test.equal(1.order(2), Order.less); }\n",
    )]);
    assert_eq!(ran(root), "1 2");
}

/// #1935: a project's module may have the path of a std module, and then its objects are its own: the runtime's
/// implementation belongs to std's `Lock`, `Event` and `Atomic` alone.
#[test]
fn a_projects_own_lock_event_and_atomic_run_their_own_code() {
    let dir = WorkDir::new();
    std::fs::create_dir(dir.0.join("async")).unwrap();
    for (name, text) in [
        ("lock", "object Lock { has closed is bool; Lock(closed is bool) { self.closed = closed; } locked() is bool { closed; } }"),
        ("event", "object Event { has title is string; Event(title is string) { self.title = title; } set() is string { \"moved \" + title; } }"),
        ("atomic", "object Atomic { has held is int; Atomic(value is int) { held = value; } value() is int { held * 100; } }"),
    ] {
        std::fs::write(dir.0.join(format!("async/{name}.ok")), format!("module async/{name};\n{text}\n")).unwrap();
    }
    let root = dir.files(&[(
        "main.ok",
        "module app;\nimport \"async/lock\" take Lock;\nimport \"async/event\" take Event;\nimport \"async/atomic\" take Atomic;\n\
         import \"io/stdout\" take Stdout;\nmain() is int {\n    let held is %Atomic:int = [Atomic(1): 1];\n    \
         Stdout().write([Lock(true).locked().string(), Lock(false).locked().string(), Event(\"party\").set(), Atomic(7).value().string(), held[Atomic(1)].string()].join(\" \"));\n    0;\n}\n",
    )]);
    let output = tree::okkama().args(["run", "main.ok"]).current_dir(root).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "true false moved party 700 1", "{}", String::from_utf8_lossy(&output.stderr));
}
