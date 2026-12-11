//! The places of a built program's instructions, kept beside its SPB (#1403).
//!
//! `okkama run` places a failure's stack in the source through the module it has just compiled. A built `.spb`
//! carries no source positions, so `okkama build` writes them next to it (`app.spb.map`): for each function its
//! file and, for each instruction where the place changes, the span and its line and column. The map names the
//! artifact it was written for by a digest of its bytes, and each file by a digest of its text; `okkama exec`
//! uses a map only for the very artifact, and shows a source line only when the file it finds has the text the
//! program was built from. Project files are named relative to the directory of the build, std files relative to
//! the std directory: no machine's absolute paths, and no source text, travel with the artifact.
//!
//! The text format, line by line:
//!
//! ```text
//! okkama-locations 1
//! artifact DIGEST
//! file INDEX DIGEST project|std|other PATH
//! fn FUNCTION FILE root|import PC:START:END:LINE:COLUMN ...
//! ```
//!
//! A `fn` line lists the instructions where the place changes; an instruction has the place of the last entry at or
//! before it. Functions without a source (generated ones) have no line.
use super::trace::{Place, render_places};
use crate::source::{LineColumn, SourceFile, Span};
use crate::ir;
use okkama_runtime_core::failure::Site;
use std::collections::HashMap;
use std::fmt::Write;

const HEADER: &str = "okkama-locations 1";

/// Where a file of the program lives, so that a later run can find it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// Under the directory of the build: named relative to it.
    Project,
    /// Under the std directory: named relative to it.
    Std,
    /// Anywhere else: named as found.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct File {
    digest: String,
    kind: FileKind,
    path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    pc: u32,
    span: Span,
    at: LineColumn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Function {
    file: usize,
    root: bool,
    entries: Vec<Entry>,
}

/// The places of one built artifact's instructions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locations {
    artifact: String,
    files: Vec<File>,
    functions: HashMap<u32, Function>,
}

impl Locations {
    /// The places of `module`'s instructions, for the artifact whose digest is `artifact`. `base` is the directory
    /// of the build and `std` the std directory; `digest` digests bytes as `artifact` was digested.
    pub fn of(module: &ir::Module, artifact: String, base: &str, std: &str, digest: &dyn Fn(&[u8]) -> String) -> Locations {
        // Every file the program was built from, with or without code of its own (#1406: Blade's fingerprint of an
        // app is these files).
        let mut files: Vec<File> = Vec::new();
        let mut by_module: HashMap<usize, usize> = HashMap::new();
        for (source_module, source) in module.debug.sources.iter().enumerate() {
            let Some(source) = source else { continue };
            let (kind, path) = named(source.name(), base, std);
            files.push(File { digest: digest(source.text().as_bytes()), kind, path });
            by_module.insert(source_module, files.len() - 1);
        }
        let mut functions = HashMap::new();
        for (index, function) in module.functions.iter().enumerate() {
            let func = ir::FuncId(index);
            let Some(&source_module) = module.debug.function_modules.get(index) else { continue };
            let Some(source) = module.source_of(func) else { continue };
            let Some(&file) = by_module.get(&source_module) else { continue };
            let mut entries: Vec<Entry> = Vec::new();
            let mut pc = 0;
            while let Some(span) = function.span_at(pc) {
                if entries.last().is_none_or(|last| last.span != span) {
                    entries.push(Entry { pc, span, at: source.location(span.start) });
                }
                pc += 1;
            }
            if !entries.is_empty() {
                functions.insert(index as u32, Function { file, root: module.in_root(func), entries });
            }
        }
        Locations { artifact, files, functions }
    }

    /// The files the program was built from: kind, name and the digest of the text that was read.
    pub fn files(&self) -> impl Iterator<Item = (FileKind, &str, &str)> {
        self.files.iter().map(|file| (file.kind, file.path.as_str(), file.digest.as_str()))
    }

    /// Whether the map was written for the artifact of this digest.
    pub fn is_for(&self, artifact: &str) -> bool {
        self.artifact == artifact
    }

    /// The map as text (deterministic: functions in order).
    pub fn to_text(&self) -> String {
        let mut out = format!("{HEADER}\nartifact {}\n", self.artifact);
        for (index, file) in self.files.iter().enumerate() {
            let kind = match file.kind {
                FileKind::Project => "project",
                FileKind::Std => "std",
                FileKind::Other => "other",
            };
            let _ = writeln!(out, "file {index} {} {kind} {}", file.digest, file.path);
        }
        let mut indices: Vec<&u32> = self.functions.keys().collect();
        indices.sort();
        for index in indices {
            let function = &self.functions[index];
            let _ = write!(out, "fn {index} {} {}", function.file, if function.root { "root" } else { "import" });
            for entry in &function.entries {
                let _ = write!(out, " {}:{}:{}:{}:{}", entry.pc, entry.span.start, entry.span.end, entry.at.line, entry.at.column);
            }
            out.push('\n');
        }
        out
    }

    /// A map read back; an error names what is wrong, and the caller then shows no places.
    pub fn parse(text: &str) -> Result<Locations, String> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(format!("not a `{HEADER}` map"));
        }
        let artifact = lines
            .next()
            .and_then(|line| line.strip_prefix("artifact "))
            .ok_or("no `artifact` line")?
            .to_string();
        let mut files = Vec::new();
        let mut functions = HashMap::new();
        for (number, line) in lines.enumerate() {
            let bad = || format!("line {}: `{line}`", number + 3);
            if let Some(rest) = line.strip_prefix("file ") {
                let mut parts = rest.splitn(4, ' ');
                let index: usize = parts.next().and_then(|part| part.parse().ok()).ok_or_else(bad)?;
                let digest = parts.next().ok_or_else(bad)?.to_string();
                let kind = match parts.next() {
                    Some("project") => FileKind::Project,
                    Some("std") => FileKind::Std,
                    Some("other") => FileKind::Other,
                    _ => return Err(bad()),
                };
                let path = parts.next().filter(|path| !path.is_empty()).ok_or_else(bad)?.to_string();
                if index != files.len() {
                    return Err(bad());
                }
                files.push(File { digest, kind, path });
            } else if let Some(rest) = line.strip_prefix("fn ") {
                let mut parts = rest.split(' ');
                let index: u32 = parts.next().and_then(|part| part.parse().ok()).ok_or_else(bad)?;
                let file: usize = parts.next().and_then(|part| part.parse().ok()).filter(|file| *file < files.len()).ok_or_else(bad)?;
                let root = match parts.next() {
                    Some("root") => true,
                    Some("import") => false,
                    _ => return Err(bad()),
                };
                let mut entries: Vec<Entry> = Vec::new();
                for part in parts {
                    let numbers: Vec<u32> = part.split(':').map(str::parse).collect::<Result<_, _>>().map_err(|_| bad())?;
                    let [pc, start, end, line, column] = numbers[..] else { return Err(bad()) };
                    if entries.last().is_some_and(|last| last.pc >= pc) || start > end {
                        return Err(bad());
                    }
                    entries.push(Entry { pc, span: Span { start, end }, at: LineColumn { line, column } });
                }
                if entries.is_empty() || functions.insert(index, Function { file, root, entries }).is_some() {
                    return Err(bad());
                }
            } else if !line.is_empty() {
                return Err(bad());
            }
        }
        Ok(Locations { artifact, files, functions })
    }

    /// The failure's place and call stack in the source, as `okkama run` shows them. `name` gives a function's
    /// name; `read` finds a file's text (a project file relative to the current directory, a std file under the std
    /// directory). A source line is shown only for a file whose text has the digest it was built from.
    pub fn render(
        &self,
        trace: &[Site],
        name: &dyn Fn(u32) -> String,
        read: &dyn Fn(FileKind, &str) -> Option<String>,
        digest: &dyn Fn(&[u8]) -> String,
    ) -> String {
        let sources: Vec<Option<SourceFile>> = self
            .files
            .iter()
            .map(|file| {
                read(file.kind, &file.path)
                    .filter(|text| digest(text.as_bytes()) == file.digest)
                    .and_then(|text| SourceFile::new(file.path.clone(), text).ok())
            })
            .collect();
        let shown = |file: &File| match file.kind {
            FileKind::Std => format!("std/{}", file.path),
            FileKind::Project | FileKind::Other => file.path.clone(),
        };
        render_places(trace, &|site| name(site.function), &|site| {
            let function = self.functions.get(&site.function)?;
            let entry = function.entries.iter().rev().find(|entry| entry.pc <= site.pc)?;
            let file = &self.files[function.file];
            let source = sources[function.file].as_ref();
            Some(Place {
                file: shown(file),
                at: entry.at,
                root: function.root,
                snippet: source.map(|source| (source, entry.span)),
            })
        })
    }
}

/// A file's kind and its name in the map.
fn named(found: &str, base: &str, std: &str) -> (FileKind, String) {
    let under = |dir: &str| {
        (!dir.is_empty())
            .then(|| std::path::Path::new(found).strip_prefix(dir).ok())
            .flatten()
            .filter(|relative| !relative.as_os_str().is_empty())
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
    };
    // std first: a project inside the std directory is not a case worth a machine path.
    if let Some(relative) = under(std) {
        (FileKind::Std, relative)
    } else if let Some(relative) = under(base) {
        (FileKind::Project, relative)
    } else if std::path::Path::new(found).is_relative() {
        (FileKind::Project, found.replace('\\', "/"))
    } else {
        (FileKind::Other, found.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Locations {
        let mut functions = HashMap::new();
        functions.insert(
            0,
            Function {
                file: 0,
                root: true,
                entries: vec![
                    Entry { pc: 0, span: Span { start: 23, end: 30 }, at: LineColumn { line: 2, column: 5 } },
                    Entry { pc: 3, span: Span { start: 44, end: 51 }, at: LineColumn { line: 4, column: 9 } },
                ],
            },
        );
        functions.insert(
            2,
            Function {
                file: 1,
                root: false,
                entries: vec![Entry { pc: 0, span: Span { start: 0, end: 4 }, at: LineColumn { line: 1, column: 1 } }],
            },
        );
        Locations {
            artifact: "sha256:aa".into(),
            files: vec![
                File { digest: "sha256:01".into(), kind: FileKind::Project, path: "src/main file.ok".into() },
                File { digest: "sha256:02".into(), kind: FileKind::Std, path: "io/stdout.ok".into() },
            ],
            functions,
        }
    }

    #[test]
    fn a_map_reads_back_as_it_was_written() {
        let map = sample();
        let text = map.to_text();
        assert_eq!(
            text,
            "okkama-locations 1\nartifact sha256:aa\nfile 0 sha256:01 project src/main file.ok\n\
             file 1 sha256:02 std io/stdout.ok\nfn 0 0 root 0:23:30:2:5 3:44:51:4:9\nfn 2 1 import 0:0:4:1:1\n"
        );
        assert_eq!(Locations::parse(&text), Ok(map));
    }

    #[test]
    fn a_damaged_map_is_refused_not_half_read() {
        let text = sample().to_text();
        for (from, to) in [
            ("okkama-locations 1", "okkama-locations 2"),
            ("artifact ", "artefact "),
            (" project ", " elsewhere "),
            ("fn 0 0 root", "fn 0 7 root"),
            ("3:44:51:4:9", "0:44:51:4:9"),
            ("3:44:51:4:9", "3:51:44:4:9"),
            ("3:44:51:4:9", "3:44:51:4"),
            ("fn 2 1 import", "fn 0 1 import"),
        ] {
            assert!(Locations::parse(&text.replacen(from, to, 1)).is_err(), "{from} -> {to}");
        }
        assert!(Locations::parse(&format!("{text}junk\n")).is_err());
    }

    #[test]
    fn files_are_named_without_machine_paths_where_they_can_be() {
        assert_eq!(named("/work/app/src/main.ok", "/work/app", "/opt/okkama/std"), (FileKind::Project, "src/main.ok".into()));
        assert_eq!(named("/opt/okkama/std/io/stdout.ok", "/work/app", "/opt/okkama/std"), (FileKind::Std, "io/stdout.ok".into()));
        assert_eq!(named("src/main.ok", "/work/app", "/opt/okkama/std"), (FileKind::Project, "src/main.ok".into()));
        assert_eq!(named("/elsewhere/lib.ok", "/work/app", "/opt/okkama/std"), (FileKind::Other, "/elsewhere/lib.ok".into()));
        assert_eq!(named("/work/application/x.ok", "/work/app", ""), (FileKind::Other, "/work/application/x.ok".into()));
    }

    #[test]
    fn the_stack_takes_places_from_the_map_and_lines_only_from_matching_files() {
        let map = sample();
        let text = "module app v1.0.0;\nfn() {\n    ok();\n        fail(1);\n}\n";
        let digest = |bytes: &[u8]| if bytes == text.as_bytes() { "sha256:01".to_string() } else { "sha256:ff".to_string() };
        let name = |function: u32| format!("f{function}");
        let trace = [Site { function: 0, pc: 4 }, Site { function: 2, pc: 9 }, Site { function: 1, pc: 0 }];
        let found = map.render(&trace, &name, &|kind, path| (kind == FileKind::Project && path == "src/main file.ok").then(|| text.to_string()), &digest);
        assert!(found.starts_with(" --> src/main file.ok:4:9\n  |\n4 |         fail(1);\n  |         ^^^^^^^\n"), "{found}");
        assert!(found.contains("  at f0 (src/main file.ok:4:9)\n  at f2 (std/io/stdout.ok:1:1)\n  at f1\n"), "{found}");
        // The file changed since the build: the places stay, the line goes.
        let changed = map.render(&trace, &name, &|_, _| Some("module app v1.0.1;\n".to_string()), &digest);
        assert!(!changed.contains("-->"), "{changed}");
        assert!(changed.starts_with("Stack trace (most recent call first):\n  at f0 (src/main file.ok:4:9)\n"), "{changed}");
    }
}
