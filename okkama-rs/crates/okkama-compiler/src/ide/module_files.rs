//! The other files of an open file's module, for the editor (#1399).
//!
//! A module spans the files a command names or `blade.toml` lists (§19.1); the
//! language server finds them for a file it is shown alone. In a blade project
//! the list decides (`okkama lsp`). Without one, a file of the same directory
//! that declares the same module (name and version) joins when the files
//! already taken use a module-level name it declares and no other such file
//! declares; a second `main()` never joins. A directory of separate programs
//! that share a module name so stays apart, and a file needs no import of its
//! siblings (an import of a file of the same module is an error).
//!
//! Syntax only: [`FileHeader`] is what one file declares and mentions, from the
//! parser's recovering mode and the lexer, so a file in the middle of an edit
//! still has one. The file system is the caller's.

use std::collections::{BTreeSet, HashSet};

use crate::source::SourceFile;
use crate::syntax::{self, ParseOptions, ast, token::TokenKind};

/// What a file declares and mentions at module level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileHeader {
    /// The module path (`app/api`) and its version (`v1.0.0`, or empty).
    pub module: (String, String),
    /// Module-level names: objects, roles, enums, native objects and actions, constants.
    pub declares: Vec<String>,
    /// Whether the file has `main()`.
    pub main: bool,
    /// The names it may use from another file of its module: every identifier that does not follow a `.`, but
    /// its own module-level names and what its imports bring. A superset (locals and member names are in it
    /// too): only the names other files of the module declare at module level matter.
    pub needs: BTreeSet<String>,
}

/// The header of `source`, or `None` when its `module` declaration does not parse.
pub fn file_header(source: &SourceFile) -> Option<FileHeader> {
    let program = match syntax::parse(source, &ParseOptions::default()) {
        Ok(program) => program,
        Err(_) => syntax::parse_recovering(source, &ParseOptions::default()).program?,
    };
    let module = (
        program.module.path.iter().map(|part| part.text.as_str()).collect::<Vec<_>>().join("/"),
        program.module.version_text(),
    );
    if module.0.is_empty() {
        return None;
    }
    let mut declares = Vec::new();
    let mut main = false;
    for item in &program.items {
        let name = match item {
            ast::Item::Object(decl) => &decl.name,
            ast::Item::Role(decl) => &decl.name,
            ast::Item::Enum(decl) => &decl.name,
            ast::Item::NativeAction(decl) => &decl.name,
            ast::Item::NativeObject(decl) => &decl.name,
            ast::Item::Const(decl) => &decl.name,
            ast::Item::Action(decl) => {
                main |= decl.name.text == "main";
                continue;
            }
            ast::Item::Test(_) | ast::Item::Cap(_) => continue,
        };
        declares.push(name.text.clone());
    }
    // An import's names are the file's own: what it takes, its namespace (the alias or the path's last part).
    let mut local: HashSet<&str> = declares.iter().map(String::as_str).collect();
    for import in &program.imports {
        local.extend(import.take.iter().map(|name| name.text.as_str()));
        local.insert(import.namespace());
    }
    let text = source.text();
    let mut needs = BTreeSet::new();
    let mut after_dot = false;
    for token in syntax::lexer::lex(text).tokens {
        if token.kind == TokenKind::Identifier && !after_dot {
            let name = &text[token.span.start as usize..token.span.end as usize];
            if !local.contains(name) {
                needs.insert(name.to_string());
            }
        }
        after_dot = token.kind == TokenKind::Dot;
    }
    Some(FileHeader { module, declares, main, needs })
}

/// The files of `candidates` that join `checked`'s module, by index, in the order they join: a candidate of the
/// same module (name and version) joins when the files taken so far need a name it declares and no other
/// candidate of that module declares it; one with `main()` never joins a set that has one.
pub fn needed_siblings(checked: &FileHeader, candidates: &[FileHeader]) -> Vec<usize> {
    let same: Vec<usize> = (0..candidates.len()).filter(|&at| candidates[at].module == checked.module).collect();
    let mut declared: HashSet<&str> = checked.declares.iter().map(String::as_str).collect();
    let mut main = checked.main;
    let mut wanted: Vec<&str> = checked.needs.iter().map(String::as_str).rev().collect();
    let mut chosen = Vec::new();
    while let Some(name) = wanted.pop() {
        if declared.contains(name) {
            continue;
        }
        let mut providers = same.iter().copied().filter(|&at| candidates[at].declares.iter().any(|found| found == name));
        let (Some(only), None) = (providers.next(), providers.next()) else {
            continue;
        };
        let file = &candidates[only];
        if chosen.contains(&only) || (file.main && main) {
            continue;
        }
        chosen.push(only);
        main |= file.main;
        declared.extend(file.declares.iter().map(String::as_str));
        wanted.extend(file.needs.iter().map(String::as_str).rev());
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands;
    use crate::ide::{Inspection, Severity};
    use crate::lowering::{LoadedModule, ModuleLoader};

    /// Imports from memory: path → text.
    struct Memory(Vec<(&'static str, &'static str)>);

    impl ModuleLoader for Memory {
        fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
            let Some((_, text)) = self.0.iter().find(|(name, _)| *name == path) else {
                return Ok(None);
            };
            commands::module(format!("/lib/{path}.ok"), format!("/lib/{path}.ok"), text.to_string(), false).map(Some)
        }
    }

    fn header_of(text: &str) -> FileHeader {
        file_header(&SourceFile::new("/m/a.ok", text).unwrap()).unwrap()
    }

    fn names(found: &[&str]) -> BTreeSet<String> {
        found.iter().map(|name| name.to_string()).collect()
    }

    /// The module's files `files` ((name, text), in name order) inspected for file `checked`.
    fn inspect(files: &[(&str, &str)], checked: usize) -> Inspection {
        let sources: Vec<SourceFile> = files.iter().map(|(name, text)| SourceFile::new(*name, *text).unwrap()).collect();
        commands::inspect_module(&sources, checked, &mut |_| Memory(vec![("lib", "module lib;\nobject Gadget { Gadget(); }\n")]))
    }

    fn errors(inspection: &Inspection) -> Vec<(String, u32, String)> {
        inspection
            .diagnostics
            .iter()
            .filter(|found| found.severity == Severity::Error)
            .map(|found| (found.path.clone(), found.range.start.line, found.message.clone()))
            .collect()
    }

    /// #1399: a header names the module and its version, the module-level declarations and `main()`; what it
    /// needs leaves out its own names, what its imports bring (taken names, a namespace by alias or by the
    /// path's last part) and names after a `.` (members, enum cases, namespaced names).
    #[test]
    fn a_header_lists_declarations_and_the_names_needed_from_elsewhere() {
        let header = header_of(
            "module app/api v1.0.0;\nimport \"shop/money\" take Money;\nimport \"shop/basket\";\nimport \"io/stdout\" as out;\n\
             const LIMIT = 3;\nenum Kind = (a, b);\nrole Shape { area() is int; }\n\
             object Box does Shape { Box(); area() is int { Money(1).cents() + basket.Basket().size() + LIMIT; } }\n\
             main() is int { out.Stdout().write(Helper().name()); Kind.a; Part(); 0; }\n",
        );
        assert_eq!(header.module, ("app/api".to_string(), "v1.0.0".to_string()));
        assert_eq!(header.declares, ["LIMIT", "Kind", "Shape", "Box"]);
        assert!(header.main);
        // Every other identifier that does not follow a `.` counts (a superset: it only has to meet a sibling's
        // module-level name).
        assert!(header.needs.is_superset(&names(&["Helper", "Part"])), "{:?}", header.needs);
        for own_or_imported in ["LIMIT", "Kind", "Shape", "Box", "Money", "basket", "out"] {
            assert!(!header.needs.contains(own_or_imported), "{own_or_imported}: {:?}", header.needs);
        }
        for member in ["cents", "Basket", "size", "Stdout", "write", "name"] {
            assert!(!header.needs.contains(member), "{member}: {:?}", header.needs);
        }
        // A file in the middle of an edit still has its header.
        let broken = header_of("module app;\nobject Box { Box(); }\nmain() is int { Helper(; }\n");
        assert_eq!(broken.module, ("app".to_string(), String::new()));
        assert_eq!(broken.declares, ["Box"]);
        assert!(broken.needs.contains("Helper"));
        assert!(file_header(&SourceFile::new("/m/a.ok", "modul app;\n").unwrap()).is_none());
    }

    /// #1399: a sibling joins only when a name the set needs is declared by it alone, in the same module (name and
    /// version), and it does not bring a second `main()`; what it needs brings more.
    #[test]
    fn siblings_join_by_need_in_one_module_only() {
        let checked = header_of("module app;\nmain() is int { Helper().part(); }\n");
        let candidates = [
            header_of("module app;\nobject Unused { Unused(); }\n"),
            header_of("module app;\nobject Helper { Helper(); part() is int { Part().n(); } }\n"),
            header_of("module app;\nobject Part { Part(); n() is int { 1; } }\n"),
            header_of("module other;\nobject Helper { Helper(); }\n"),
            header_of("module app v1.0.0;\nobject Helper { Helper(); }\n"),
        ];
        // Helper (and Part, which Helper needs); not the unused file, nor another module's or version's Helper.
        assert_eq!(needed_siblings(&checked, &candidates), [1, 2]);
        // Two files of the module declare it: neither joins.
        let twice = [header_of("module app;\nobject Helper { Helper(); }\n"), header_of("module app;\nobject Helper { Helper(); }\n")];
        assert!(needed_siblings(&checked, &twice).is_empty());
        // A separate program of the same module (its own `main()`) never joins one with `main()`.
        let program = [header_of("module app;\nobject Helper { Helper(); }\nmain() is int { 0; }\n")];
        assert!(needed_siblings(&checked, &program).is_empty());
        let library = header_of("module app;\nobject User { User(); n() is int { Helper(); 0; } }\n");
        assert_eq!(needed_siblings(&library, &program), [0]);
        // A name the file declares itself is not taken from a sibling.
        let own = header_of("module app;\nobject Helper { Helper(); }\nmain() is int { Helper(); 0; }\n");
        assert!(needed_siblings(&own, &[candidates[1].clone()]).is_empty());
    }

    /// #1399: a module's file is analysed with its other files, as `okkama check` takes them: a sibling's
    /// declaration resolves, with hover and its definition in the sibling; the sibling's own error is in it;
    /// imports stay with their file; a name declared in two files is an error in both.
    #[test]
    fn a_module_file_is_inspected_with_its_other_files() {
        let main = "module sample;\nmain() is int { Helper().number(); }\n";
        let helper = "module sample;\n// A helper.\nobject Helper { Helper(); number() is int { 42; } }\n";
        let files = [("/m/helper.ok", helper), ("/m/main.ok", main)];
        let inspection = inspect(&files, 1);
        assert!(inspection.analysed);
        assert_eq!(errors(&inspection), []);
        let at = main.find("Helper()").unwrap() as u32 + 1;
        let symbol = inspection.symbol_at(at).expect("a symbol at Helper");
        assert!(symbol.hover.contains("**Owner:** `object Helper`") && symbol.hover.contains("`sample`"), "{}", symbol.hover);
        let definition = symbol.definition.as_ref().unwrap();
        assert_eq!((definition.path.as_str(), definition.range.start.line), ("/m/helper.ok", 2));
        // The outline is the checked file's.
        assert_eq!(inspection.outline.len(), 1);
        // Alone, as before #1399, the name is unknown.
        let alone = inspect(&files[1..], 0);
        assert!(errors(&alone).iter().any(|(path, _, message)| path == "/m/main.ok" && message.contains("Helper")), "{alone:?}");

        // The sibling's error is in the sibling, not in the checked file.
        let broken = "module sample;\nobject Helper { Helper(); number() is int { \"text\"; } }\n";
        let found = errors(&inspect(&[("/m/helper.ok", broken), ("/m/main.ok", main)], 1));
        assert!(!found.is_empty() && found.iter().all(|(path, line, _)| path == "/m/helper.ok" && *line == 1), "{found:?}");

        // Imports stay with their file: Gadget, taken by the sibling, is unknown in the checked file.
        let importing = "module sample;\nimport \"lib\" take Gadget;\nobject Helper { Helper(); number() is int { Gadget(); 42; } }\n";
        let uses = "module sample;\nmain() is int { Gadget(); Helper().number(); }\n";
        let found = errors(&inspect(&[("/m/helper.ok", importing), ("/m/main.ok", uses)], 1));
        assert!(found.iter().any(|(path, line, message)| path == "/m/main.ok" && *line == 1 && message.contains("Gadget")), "{found:?}");
        assert!(found.iter().all(|(path, ..)| path == "/m/main.ok"), "{found:?}");

        // A sibling's analysis warnings are its own too.
        let warned = "module sample;\nobject Helper { Helper(); number() is int { let n = 2; for 0..n -> index { index; } } }\n";
        let inspection = inspect(&[("/m/helper.ok", warned), ("/m/main.ok", main)], 1);
        assert!(inspection.diagnostics.iter().any(|found| found.severity == Severity::Warning && found.path == "/m/helper.ok" && found.message.contains("For loop value")), "{:?}", inspection.diagnostics);

        // A name declared in two files is an error in both.
        let twice = "module sample;\nobject Helper { Helper(); number() is int { 1; } }\nmain() is int { Helper().number(); }\n";
        let found = errors(&inspect(&[("/m/helper.ok", helper), ("/m/main.ok", twice)], 1));
        assert!(found.iter().any(|(path, ..)| path == "/m/helper.ok") && found.iter().any(|(path, ..)| path == "/m/main.ok"), "{found:?}");
    }

    /// #1641: a sibling that does not parse leaves the checked file its lint findings.
    #[test]
    fn a_broken_sibling_keeps_the_findings_of_the_checked_file() {
        let main = "module sample;\nmain() is int { let spare = 1; return Helper().number(); 2; }\nobject Own { has n is int; Own(:n); f() is int { let left = 1; n; } }\n";
        let broken = "module sample;\nobject Helper { Helper(); number() is int { let = 1; } }\n";
        let inspection = inspect(&[("/m/helper.ok", broken), ("/m/main.ok", main)], 1);
        let found: Vec<_> = inspection.diagnostics.iter().filter(|found| found.severity == Severity::Warning && found.code.as_deref() != Some("missing-docs"))
            .map(|found| (found.path.as_str(), found.code.as_deref(), found.range.start.line)).collect();
        // `main` calls the damaged declaration, so only the object is judged.
        assert_eq!(found, [("/m/main.ok", Some("unused-let"), 2)], "{:?}", inspection.diagnostics);
    }

    /// #1399: a module file that does not parse stops the analysis with its own syntax errors in it; the checked
    /// file keeps its outline. A file with tests puts the whole module in test mode, as `okkama check` does.
    #[test]
    fn a_module_file_that_does_not_parse_reports_in_itself() {
        let main = "module sample;\nmain() is int { Helper().number(); }\n";
        let broken = "module sample;\nobject Helper { Helper(); number() is int { let = 1; } }\n";
        let inspection = inspect(&[("/m/helper.ok", broken), ("/m/main.ok", main)], 1);
        assert!(inspection.parsed && !inspection.analysed);
        assert!(!inspection.outline.is_empty());
        let found = errors(&inspection);
        assert!(!found.is_empty() && found.iter().all(|(path, line, _)| path == "/m/helper.ok" && *line == 1), "{found:?}");

        let tested = "module sample;\nobject Helper { Helper(); number() is int { 42; } }\ntest \"number\" { test.is(Helper().number(), 42); }\n";
        let inspection = inspect(&[("/m/helper.ok", tested), ("/m/main.ok", main)], 1);
        assert_eq!(errors(&inspection), []);
        let failing = tested.replace("test.is(Helper().number(), 42)", "test.is(Helper().number(), \"x\")");
        let found = errors(&inspect(&[("/m/helper.ok", &failing), ("/m/main.ok", main)], 1));
        assert!(found.iter().any(|(path, line, _)| path == "/m/helper.ok" && *line == 2), "{found:?}");
    }
}
