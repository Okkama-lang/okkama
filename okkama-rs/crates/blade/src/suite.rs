//! `blade test` (#1676): the tests of a whole project, without a list of files to keep.
//!
//! Every `.ok` file of the project is a candidate: those under its root without hidden directories, `target/`, `pkg/`,
//! other packages (a directory with its own `blade.toml`) and what `[test] exclude` names. Files become modules as
//! they do in a build: the files of an entry together, an imported file alone. A file that nothing imports and that
//! declares the module of a file beside it is part of that module, so its tests reach the module's hidden
//! declarations. Each module with tests is run once, by `okkama run -t` in the project's root, however many modules
//! import it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use okkama_compiler::syntax::ast;

use crate::manifest::{MANIFEST, Manifest, PKG, is_dependency_path};
use crate::project::{Project, okkama};

const TARGET: &str = "target";
const GENERATED: &str = "target/generated";

/// A source file of the project, as far as its tests are concerned.
#[derive(Debug, Default)]
struct Source {
    /// The name its `module` line declares; empty when the file cannot be read as a program.
    module: String,
    /// The project's files that it imports by name.
    imports: BTreeSet<String>,
    /// Those that it may import through a folder (`"DIR/*"`).
    folders: BTreeSet<String>,
    /// Whether it has a test or a checked documentation example, or is broken, which only its run can show.
    tests: bool,
    main: bool,
}

/// The files of one module that are compiled together, the first one giving it its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    pub files: Vec<String>,
}

/// What ran: the tests and, of each module that failed, what to look at.
#[derive(Debug, Default)]
pub struct Summary {
    pub modules: usize,
    pub tests: usize,
    pub skipped: usize,
    /// `FILE: TEST`, or `FILE: why there is no verdict`.
    pub failures: Vec<String>,
}

impl Summary {
    /// The last lines of the command.
    pub fn text(&self) -> String {
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let of = format!("{} in {}", count(self.tests, "test"), count(self.modules, "module"));
        let skipped = if self.skipped == 0 { String::new() } else { format!(", {} skipped", self.skipped) };
        if self.failures.is_empty() {
            return format!("\nPASS: {of}{skipped}\n");
        }
        let mut text = format!("\nFAIL: {}, {of}{skipped}\n", count(self.failures.len(), "failure"));
        for failure in &self.failures {
            text.push_str(&format!("    {failure}\n"));
        }
        text
    }
}

/// `path` without `.` and `..`; `None` when it leaves the project.
fn normal(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => { parts.pop()?; }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn folder_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The `.ok` files under `dir`, relative to `root` with `/`.
fn walk(root: &Path, dir: &Path, found: &mut BTreeSet<String>) -> Result<(), String> {
    let wrong = |error: std::io::Error| format!("{}: {error}", dir.display());
    for entry in std::fs::read_dir(dir).map_err(wrong)? {
        let entry = entry.map_err(wrong)?;
        let (path, name) = (entry.path(), entry.file_name());
        let kind = entry.file_type().map_err(wrong)?;
        if kind.is_dir() {
            let name = name.to_string_lossy();
            let built = dir == root && (name == TARGET || name == PKG);
            if !name.starts_with('.') && !built && !path.join(MANIFEST).is_file() {
                walk(root, &path, found)?;
            }
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "ok") {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let parts: Option<Vec<&str>> = relative.components().map(|part| part.as_os_str().to_str()).collect();
            let parts = parts.ok_or_else(|| format!("{}: the name is not UTF-8", path.display()))?;
            found.insert(parts.join("/"));
        }
    }
    Ok(())
}

/// Where an import of `file` is looked for, as `okkama` does: beside the file, from the root, among the generated ones.
fn places(file: &str) -> [String; 3] {
    let own = file.strip_prefix(GENERATED).map_or(file, |file| file.trim_start_matches('/'));
    [folder_of(own).to_string(), String::new(), GENERATED.to_string()]
}

fn read(root: &Path, file: &str, files: &BTreeSet<String>) -> Source {
    // What cannot be read or parsed is run: `okkama` says what is wrong, and the command fails.
    let broken = Source { tests: true, ..Source::default() };
    let Ok(text) = std::fs::read_to_string(root.join(file)) else { return broken };
    let Ok(source) = okkama_compiler::SourceFile::new(file, &text) else { return broken };
    let parsed = okkama_compiler::syntax::parse_recovering(&source, &Default::default());
    let Some(program) = parsed.program else { return broken };
    let mut imports = BTreeSet::new();
    let mut folders = BTreeSet::new();
    for import in &program.imports {
        let path = import.path.literal.value.as_str();
        if is_dependency_path(path) {
            continue;
        }
        let places = places(file).into_iter();
        if let Some(folder) = import.folder() {
            for place in places.filter_map(|place| normal(&format!("{place}/{folder}"))) {
                folders.extend(files.iter().filter(|other| folder_of(other) == place && *other != file).cloned());
            }
            continue;
        }
        let name = if path.ends_with(".ok") { path.to_string() } else { format!("{path}.ok") };
        let mut places = places.filter_map(|place| normal(&format!("{place}/{name}")));
        imports.extend(places.find(|found| found != file && files.contains(found)));
    }
    let doc = okkama_compiler::doc::ModuleDoc::of(&source, &program);
    let illustrative = okkama_compiler::doc::examples::ExampleKind::Illustrative;
    let examples = doc.examples().map_or(true, |examples| examples.iter().any(|example| example.kind != illustrative));
    Source {
        module: program.module.path.iter().map(|part| part.text.as_str()).collect::<Vec<_>>().join("/"),
        imports,
        folders,
        tests: examples || !parsed.diagnostics.is_empty() || okkama_compiler::ide::program_has_tests(&program),
        main: program.items.iter().any(|item| matches!(item, ast::Item::Action(action) if action.name.text == "main")),
    }
}

/// The project's files that `start` reaches by imports, itself included.
fn reached(sources: &BTreeMap<String, Source>, start: &[String]) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut next: Vec<&String> = start.iter().collect();
    while let Some(file) = next.pop() {
        if seen.insert(file.clone()) && let Some(source) = sources.get(file) {
            next.extend(source.imports.iter().chain(&source.folders));
        }
    }
    seen
}

/// The modules of the project at `root` that have tests: those of the entries of `programs` first, the others by name.
/// With `only`, the modules that the program reaches, and of those that no program reaches the ones that import one of
/// them: a suite beside the code is a suite of the app whose code it tests.
pub fn units(root: &Path, programs: &[Project], only: Option<&Project>) -> Result<Vec<Unit>, String> {
    let exclude = Manifest::read(root)?.test_exclude;
    let mut own = BTreeSet::new();
    walk(root, root, &mut own)?;
    own.retain(|file| !exclude.iter().any(|glob| crate::generate::accepts(glob, file)));
    let entries: Vec<Vec<String>> = programs.iter().map(|program| {
        program.entry.iter().map(|file| normal(file).unwrap_or_else(|| file.clone())).collect()
    }).collect();
    own.extend(entries.iter().flatten().cloned());
    let mut files = own.clone();
    if root.join(GENERATED).is_dir() {
        walk(root, &root.join(GENERATED), &mut files)?;
    }
    let sources: BTreeMap<String, Source> = files.iter().map(|file| (file.clone(), read(root, file, &files))).collect();

    let mut units: Vec<Unit> = Vec::new();
    for files in &entries {
        let unit = Unit { files: files.clone() };
        if !units.contains(&unit) {
            units.push(unit);
        }
    }
    let of_entries: BTreeSet<&String> = entries.iter().flatten().collect();
    let imported: BTreeSet<&String> = sources.values().flat_map(|source| &source.imports).collect();
    let (alone, beside): (Vec<&String>, Vec<&String>) = own.iter().filter(|file| !of_entries.contains(file))
        .partition(|file| imported.contains(file) || sources[*file].main || sources[*file].module.is_empty());
    units.extend(alone.into_iter().map(|file| Unit { files: vec![file.clone()] }));
    let roots = units.len();
    for file in beside {
        let same = |other: &String| folder_of(other) == folder_of(file) && sources[other].module == sources[file].module;
        let joined: Vec<usize> = (0..units.len()).filter(|at| units[*at].files.iter().any(same)).collect();
        // The module's own files come first; without them, the files that no one imports make the module.
        let main = joined.iter().copied().filter(|at| *at < roots).collect::<Vec<_>>();
        let joined = if main.is_empty() { joined } else { main };
        if joined.is_empty() {
            units.push(Unit { files: vec![file.clone()] });
        }
        for at in joined {
            units[at].files.push(file.clone());
        }
    }
    let others = units.iter().take_while(|unit| of_entries.contains(&unit.files[0])).count();
    units[others..].sort_by(|one, other| one.files[0].cmp(&other.files[0]));

    if let Some(program) = only {
        let of = |program: &Project| {
            let at = programs.iter().position(|other| other == program).unwrap_or_default();
            reached(&sources, &entries[at])
        };
        let mine = of(program);
        let any: BTreeSet<String> = programs.iter().flat_map(of).collect();
        units.retain(|unit| {
            let its = |files: &BTreeSet<String>| unit.files.iter().any(|file| files.contains(file));
            its(&mine) || !its(&any) && reached(&sources, &unit.files).iter().any(|file| own.contains(file) && mine.contains(file))
        });
    }
    units.retain(|unit| unit.files.iter().any(|file| sources[file].tests));
    Ok(units)
}

/// Runs the tests of `unit` and shows them as they run.
fn run_unit(root: &Path, unit: &Unit, libraries: &[PathBuf], summary: &mut Summary) -> Result<(), String> {
    println!("=== MODULE {}", unit.files.join(" "));
    let mut command = Command::new(okkama());
    command.current_dir(root).args(["run", "-t"]);
    for library in libraries {
        command.arg("--ext").arg(library);
    }
    let wrong = |error: std::io::Error| format!("cannot run {}: {error}", okkama().display());
    let mut child = command.args(&unit.files).stdout(Stdio::piped()).spawn().map_err(wrong)?;
    let mut lines = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let (mut line, mut test) = (Vec::new(), String::new());
    let before = summary.failures.len();
    while lines.read_until(b'\n', &mut line).map_err(wrong)? != 0 {
        let mut out = std::io::stdout().lock();
        // A reader that has gone away does not stop the tests: their verdict is the exit status.
        let _ = out.write_all(&line).and_then(|()| out.flush());
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\n', '\r']);
        if let Some(name) = text.strip_prefix("=== RUN   ") {
            test = name.to_string();
        } else if text.starts_with("ok - doctest ") {
            summary.tests += 1;
        } else if let Some(verdict) = ["PASS", "FAIL", "SKIP"].into_iter().find(|verdict| {
            // What a test prints without a line break stands before its verdict.
            !test.is_empty() && text.split_once(&format!("--- {verdict}: {test}")).is_some_and(|(_, rest)| {
                rest.is_empty() || *verdict == "SKIP"
            })
        }) {
            summary.tests += 1;
            match verdict {
                "FAIL" => summary.failures.push(format!("{}: {test}", unit.files[0])),
                "SKIP" => summary.skipped += 1,
                _ => {}
            }
            test.clear();
        }
        line.clear();
    }
    let status = child.wait().map_err(wrong)?;
    summary.modules += 1;
    if !status.success() && summary.failures.len() == before {
        let why = if status.code() == Some(1) { "failed".to_string() } else { format!("no verdict ({status})") };
        summary.failures.push(format!("{}: {why}", unit.files[0]));
    }
    Ok(())
}

/// Runs the tests of `units` one module after another.
pub fn run(root: &Path, units: &[Unit], libraries: &[PathBuf]) -> Result<Summary, String> {
    let mut summary = Summary::default();
    for unit in units {
        run_unit(root, unit, libraries, &mut summary)?;
    }
    Ok(summary)
}
