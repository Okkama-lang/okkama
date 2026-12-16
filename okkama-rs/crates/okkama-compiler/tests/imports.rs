//! The import graph (#51): a module that many modules import is read and
//! parsed once; loops are found in linear time.

use okkama_compiler::lowering::{self, LoadedModule, ModuleLoader, RootFile};
use okkama_compiler::source::SourceFile;
use okkama_compiler::syntax::{self, ParseOptions};
use std::collections::{BTreeMap, HashMap};

/// Modules from memory by import path; counts the modules it parses.
struct Counting {
    modules: HashMap<String, String>,
    parsed: HashMap<String, usize>,
    resolves: bool,
}

impl ModuleLoader for Counting {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let Some(text) = self.modules.get(path) else {
            return Ok(None);
        };
        *self.parsed.entry(path.to_string()).or_default() += 1;
        let source = SourceFile::new(format!("/lib/{path}.ok"), text.clone()).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|_| "syntax".to_string())?;
        Ok(Some(LoadedModule { id: source.name().to_string(), program, source }))
    }

    fn resolve(&mut self, path: &str, _importer: &str) -> Result<Option<String>, String> {
        Ok((self.resolves && self.modules.contains_key(path)).then(|| format!("/lib/{path}.ok")))
    }

    fn folder(&mut self, folder: &str, importer: &str) -> Option<BTreeMap<String, String>> {
        let mut files = None;
        for path in self.modules.keys() {
            let Some(rest) = path.strip_prefix(folder).and_then(|rest| rest.strip_prefix('/')) else { continue };
            let files: &mut BTreeMap<String, String> = files.get_or_insert_default();
            let id = format!("/lib/{path}.ok");
            if !rest.contains('/') && id != importer {
                files.insert(rest.to_string(), id);
            }
        }
        files
    }

    fn read(&mut self, id: &str) -> Option<String> {
        self.modules.get(id.strip_prefix("/lib/")?.strip_suffix(".ok")?).cloned()
    }
}

/// `main` imports `count` modules, and each of them imports `shared`.
fn graph(count: usize, resolves: bool) -> (Counting, String) {
    let mut modules = HashMap::from([(
        "shared".to_string(),
        "module shared v1.0.0;\nobject Shared {\n    has n is int;\n    Shared(:n);\n}\n".to_string(),
    )]);
    let mut root = String::from("module app v1.0.0;\n");
    for index in 0..count {
        modules.insert(
            format!("m{index}"),
            format!("module m{index} v1.0.0;\nimport \"shared\" take Shared;\nobject M{index} {{\n    has s is Shared;\n    M{index}(:s);\n}}\n"),
        );
        root.push_str(&format!("import \"m{index}\";\n"));
    }
    root.push_str("main() is int { 0; }\n");
    (Counting { modules, parsed: HashMap::new(), resolves }, root)
}

fn check(loader: &mut Counting, root: &str) {
    let source = SourceFile::new("/app/main.ok", root.to_string()).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let checked = lowering::check_linked_files(&[RootFile { program: &program, source: &source }], loader);
    assert!(checked.is_ok(), "{:?}", checked.err());
}

#[test]
fn a_shared_import_is_parsed_once() {
    let (mut loader, root) = graph(256, true);
    check(&mut loader, &root);
    assert_eq!(loader.parsed["shared"], 1);
    assert!(loader.parsed.values().all(|&count| count == 1));
    // A loader that cannot resolve ids still links the same graph, parsing
    // the shared module once per importer.
    let (mut loader, root) = graph(8, false);
    check(&mut loader, &root);
    assert_eq!(loader.parsed["shared"], 8);
}

/// #472: inspecting an already parsed file gives what inspecting the text
/// gives. The full parse of a file without test items stands in for its
/// production parse; with test items it is the test pass's own parse.
#[test]
fn inspecting_a_parsed_file_matches_inspecting_its_text() {
    let modules = HashMap::from([(
        "shared".to_string(),
        "module shared v1.0.0;\nobject Shared {\n    has n is int;\n    Shared(:n);\n}\n".to_string(),
    )]);
    let cases = [
        ("module app v1.0.0;\nimport \"shared\" take Shared;\nmain() is int { let _s = Shared(n: 1); 0; }\n", false),
        ("module app v1.0.0;\nmain() is int { let x is int = \"s\"; 0; }\n", false),
        ("module app v1.0.0;\nmain() is int { 0; }\ntest \"t\" { let y is bool = 1; }\n", true),
    ];
    for (text, test_mode) in cases {
        let source = SourceFile::new("/app/main.ok", text).unwrap();
        let full = syntax::parse(&source, &ParseOptions::default()).expect("parses");
        let mut loader = Counting { modules: modules.clone(), parsed: HashMap::new(), resolves: true };
        let own = lowering::inspect(&source, &mut loader, test_mode);
        let mut loader = Counting { modules: modules.clone(), parsed: HashMap::new(), resolves: true };
        let given = lowering::inspect_parsed(&source, Some(full), &mut loader, test_mode);
        assert_eq!(given.parsed, own.parsed, "{text}");
        assert_eq!(given.diagnostics, own.diagnostics, "{text}");
        assert_eq!(format!("{:?}", given.outline), format!("{:?}", own.outline), "{text}");
        assert_eq!(own.diagnostics.is_empty(), text.contains("Shared(n: 1)"), "{text}: {:?}", own.diagnostics);
    }
}

/// Every message of checking `root` against `modules`, whichever stage
/// refused it.
fn link_messages(modules: &[(&str, &str)], root: &str) -> Vec<String> {
    let mut loader = Counting {
        modules: modules.iter().map(|(path, text)| (path.to_string(), text.to_string())).collect(),
        parsed: HashMap::new(),
        resolves: true,
    };
    let source = SourceFile::new("/app/main.ok", root.to_string()).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    match lowering::check_linked_files(&[RootFile { program: &program, source: &source }], &mut loader) {
        Ok(found) => found.into_iter().map(|e| e.error.message).collect(),
        Err(Ok(found)) => found.into_iter().map(|e| e.error.message).collect(),
        Err(Err(message)) => vec![message],
    }
}

/// #999: two files that declare one module cannot meet in a program.
#[test]
fn one_module_from_two_files_is_refused() {
    let module = "module same v1.0.0;\nobject S {\n    S();\n}\n";
    let found = link_messages(
        &[("a", module), ("b", module)],
        "module app v1.0.0;\nimport \"a\";\nimport \"b\";\nmain() is int { 0; }\n",
    );
    assert!(
        found.iter().any(|m| m.contains("Module \"same\" is loaded from two files: /lib/a.ok and /lib/b.ok")),
        "{found:?}"
    );
}

/// #999: a std path that names no module says so, with its std. spelling.
#[test]
fn a_missing_standard_module_is_named() {
    let found = link_messages(&[], "module app v1.0.0;\nmain() is int {\n    std.nosuch.Thing().go();\n    0;\n}\n");
    assert!(
        found.iter().any(|m| m == "Standard library module \"nosuch\" not found (std.nosuch)"),
        "{found:?}"
    );
}

/// #999: past MODULE_COUNT modules the import is refused with the limit.
#[test]
fn a_program_past_the_module_limit_is_refused() {
    let (loader, root) = graph(lowering::MODULE_COUNT, true);
    let modules: Vec<(String, String)> = loader.modules.into_iter().collect();
    let modules: Vec<(&str, &str)> = modules.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let found = link_messages(&modules, &root);
    let limit = format!("exceeds the program limit of {} modules", lowering::MODULE_COUNT);
    assert!(found.iter().any(|m| m.contains(&limit)), "{found:?}");
    let (loader, root) = graph(64, true);
    let modules: Vec<(String, String)> = loader.modules.into_iter().collect();
    let modules: Vec<(&str, &str)> = modules.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    assert!(link_messages(&modules, &root).is_empty());
}

/// The folder `db` of the tests below (#1534): a name of its own in each file, one in both, a hidden one, a folder in
/// it, and a file that does not parse.
const FOLDER: &[(&str, &str)] = &[
    ("db/a", "module db/a; object Alone { Alone(); } object Same { Same(); } hidden object Secret { Secret(); } const LIMIT = 5;"),
    ("db/b", "module db/b; object Same { Same(); } enum Kind = (one, two); role Named { name() is string; }"),
    ("db/broken", "module db/broken; object Lost { Lost( }"),
    ("db/deep/c", "module db/deep/c; object Deep { Deep(); }"),
    ("db", "module db; object Whole { Whole(); }"),
];

/// `"DIR/*"` gives a name as the import of its file would, in every form of the import (#1534).
#[test]
fn a_folder_is_imported_as_one_module() {
    for (import, body) in [
        ("import \"db/*\";", "let a = db.Alone(); let k is db.Kind = db.Kind.one; let n = db.LIMIT + 1;"),
        ("import \"db/*\" as data;", "let a = data.Alone(); let k = data.Kind.two;"),
        ("import \"db/*\" take Alone, Kind, LIMIT;", "let a = Alone(); let k is Kind = Kind.one; let n = LIMIT;"),
        ("import \"db/*\" as data take Alone;", "let a = data.Alone();"),
        ("import \"db/*\"; import \"db/a\" take Alone;", "let a is db.Alone = Alone();"),
        ("import \"db/*\"; import \"db/*\" take Alone;", "let a is db.Alone = Alone();"),
        ("import \"db/deep/*\";", "let d = deep.Deep();"),
        ("import \"db/*\"; import \"db\" as whole;", "let a = db.Alone(); let w = whole.Whole();"),
        // A name of two files and a broken file matter to nobody who does not use them.
        ("import \"db/*\";", ""),
    ] {
        let root = format!("module app; {import} main() is int {{ {body} 0; }}");
        assert_eq!(link_messages(FOLDER, &root), Vec::<String>::new(), "{root}");
    }
}

#[test]
fn the_names_of_a_folder_are_refused_as_those_of_a_file() {
    for (import, body, expected) in [
        ("import \"db/*\";", "let s = db.Same();", "\"Same\" of \"db/*\" is declared in \"/lib/db/a.ok\" and \"/lib/db/b.ok\"; import the file you mean"),
        ("import \"db/*\";", "let s is Maybe<db.Same> = Maybe<db.Same>.none;", "\"Same\" of \"db/*\" is declared in \"/lib/db/a.ok\" and \"/lib/db/b.ok\"; import the file you mean"),
        ("import \"db/*\" take Same;", "", "\"Same\" of \"db/*\" is declared in \"/lib/db/a.ok\" and \"/lib/db/b.ok\"; import the file you mean"),
        ("import \"db/*\";", "let s = db.Secret();", "Type \"db.Secret\" is hidden in module \"db/a\""),
        ("import \"db/*\" take Secret;", "", "Import \"db/*\" cannot take hidden declaration \"Secret\""),
        ("import \"db/*\";", "let s = db.Deep();", "Namespace \"db\" has no declaration \"Deep\""),
        ("import \"db/*\" take Deep;", "", "Import \"db/*\" has no declaration \"Deep\""),
        ("import \"db/*\" as data take Alone;", "let k = data.Kind.one;", "\"data.Kind\" is not a value; call it or use it as a type"),
        ("import \"db/*\" take Alone, Alone;", "", "Import \"db/*\" already takes \"Alone\""),
        ("import \"nope/*\";", "", "Import \"nope/*\" not found: no import directory has the folder \"nope\""),
        ("import \"db\"; import \"db/*\";", "", "Namespace \"db\" is already declared for module \"db\"; this import names folder \"db/*\""),
        // A name that nothing else declares may be in the file that does not parse.
        ("import \"db/*\";", "let l = db.Lost();", "syntax"),
        ("import \"db/*\" take Lost;", "", "syntax"),
    ] {
        let root = format!("module app; {import} main() is int {{ {body} 0; }}");
        let found = link_messages(FOLDER, &root);
        assert!(!found.is_empty() && found.iter().all(|message| message == expected), "{root}: {found:?}");
    }
}

/// Only the files whose names the importing file uses are read into the program.
#[test]
fn a_folder_brings_only_the_files_it_is_used_for() {
    for (import, body, loaded) in [
        ("import \"db/*\";", "let a = db.Alone();", vec!["db/a"]),
        ("import \"db/*\";", "let k = db.Kind.one;", vec!["db/b"]),
        ("import \"db/*\" take Kind, Alone;", "let k = Kind.one; let a = Alone();", vec!["db/a", "db/b"]),
        // A value called `db` is not the folder, and its members name nothing in it.
        ("import \"db/*\";", "let db = \"x\"; let n = db.length();", vec![]),
    ] {
        let mut loader = Counting {
            modules: FOLDER.iter().map(|(path, text)| (path.to_string(), text.to_string())).collect(),
            parsed: HashMap::new(),
            resolves: true,
        };
        let source = SourceFile::new("/app/main.ok", format!("module app; {import} main() is int {{ {body} 0; }}")).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
        lowering::check_linked_files(&[RootFile { program: &program, source: &source }], &mut loader).expect("links");
        let mut parsed: Vec<&str> = loader.parsed.keys().map(String::as_str).collect();
        parsed.sort_unstable();
        assert_eq!(parsed, loaded, "{import} {body}");
    }
}

/// A file that imports its own folder is not among the folder's files, and a cycle is one only through the files used.
#[test]
fn a_file_may_import_its_own_folder() {
    let own = [
        ("app/a", "module app/a; import \"app/*\"; object A { A(); b() is app.B { app.B(); } }"),
        ("app/b", "module app/b; import \"app/*\"; object B { B(); n() is int { app.LIMIT; } }"),
        ("app/c", "module app/c; const LIMIT = 1;"),
    ];
    let root = "module root; import \"app/*\"; main() is int { app.A().b().n(); }";
    assert_eq!(link_messages(&own, root), Vec::<String>::new());
    let mut cycle = own;
    cycle[2] = ("app/c", "module app/c; import \"app/*\"; const LIMIT = 1; object C { C(); a() is app.A { app.A(); } }");
    assert_eq!(link_messages(&cycle, root), ["Import cycle detected: app/a -> app/b -> app/c -> app/a"]);
}

#[test]
fn a_star_stands_only_for_all_files_of_a_folder() {
    for (import, expected) in [
        ("import \"*\";", "Import \"*\" names no folder; `*` follows one: \"io/*\"."),
        ("import \"/*\";", "Import \"/*\" names no folder; `*` follows one: \"io/*\"."),
        ("import \"db/p*\";", "Import \"db/p*\" has `*` inside a name; it stands only for all files of a folder: \"io/*\"."),
        ("import \"*/pool\";", "Import \"*/pool\" has `*` inside a name; it stands only for all files of a folder: \"io/*\"."),
        ("import \"db/**\";", "Import \"db/**\" has `*` inside a name; it stands only for all files of a folder: \"io/*\"."),
        ("import \"db/*.ok\";", "Import \"db/*.ok\" has `*` inside a name; it stands only for all files of a folder: \"io/*\"."),
        ("import \"./*\";", "Import \"./*\" has no folder name for a namespace: add `as NAME` or `take`."),
    ] {
        let source = SourceFile::new("/app/main.ok", format!("module app; {import} main() is int {{ 0; }}")).unwrap();
        let errors = syntax::parse(&source, &ParseOptions::default()).expect_err(import);
        assert_eq!(errors[0].message, expected, "{import}");
    }
}
