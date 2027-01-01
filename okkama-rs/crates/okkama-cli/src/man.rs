//! `okkama man` (#512): reference pages from the doc comments of modules, read
//! through the one documentation model of the compiler (`okkama_compiler::doc`).
//!
//!     okkama man                         the index of std
//!     okkama man io/stdout               a module (std/io/stdout too)
//!     okkama man io/stdout Stdout        a declaration
//!     okkama man io/stdout Stdout.write  an action, every overload
//!     okkama man ./src/app.ok            a file of one's own
//!     okkama man string                  a builtin type's actions (#1196)
//!
//! Module paths go through the importer's own search (`FileLoader`): next to
//! the current directory and in its package, then `OKKAMA_IMPORT_DIRS`, then
//! std. A path that names both a module of one's own and a std module is
//! refused as ambiguous. Nothing is executed to read documentation.
//!
//! On a terminal the page is wrapped to its width, headings are bold unless
//! `NO_COLOR` is set, and `$PAGER` shows it when set (run directly, never
//! through a shell). Through a pipe the page is plain text at 80 columns.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use okkama_compiler::doc::{ModuleDoc, publish};
use okkama_compiler::doc::render::{self, IndexEntry, Style};

use super::{EXIT_DIAGNOSTICS, FileLoader, Outcome, locate};

pub(crate) const HELP: &str = "\
okkama man — reference pages from the doc comments of modules

USAGE:
    okkama man [--format text|markdown|man|html|json] [--no-pager]
    okkama man [OPTIONS] MODULE [NAME | NAME.ACTION]
    okkama man [OPTIONS] -k QUERY
    okkama man --all --format man|html|json --output DIRECTORY

MODULE is a module path (`io/stdout`, or `std/io/stdout` for std only) or a
source file (`./src/app.ok`). Without MODULE, the index of std. A builtin type
(int, byte, float, rat, string, char, bool, range, @T, %K:V, Future) lists its
builtin actions, from the table the compiler checks; NAME shows one of them.

OPTIONS:
    --format text      Terminal text (default)
    --format markdown  The page as Markdown
    --format man       A section-3 man(7) page (pipe to man -l -)
    --format html      A standalone static HTML page
    --format json      Documentation model, schema version 1
    --all              Export every std module (no MODULE or -k)
    --output DIRECTORY Write --all output there; man pages go directly here
    --no-pager         Never start $PAGER
    -k QUERY           Search std module paths, public names and summaries
";

#[derive(Copy, Clone, PartialEq, Eq)]
enum Format {
    Text,
    Markdown,
    Man,
    Html,
    Json,
}

pub(crate) fn command(args: &[String]) -> Outcome {
    let mut format = Format::Text;
    let mut pager = true;
    let mut all = false;
    let mut output = None;
    let mut positional = Vec::new();
    let mut query = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let value = match arg.as_str() {
            "-h" | "--help" => return Outcome::success(HELP.to_string()),
            "-k" => {
                if query.is_some() { return Outcome::usage("-k may be given only once"); }
                let Some(value) = rest.next().filter(|value| !value.trim().is_empty()) else {
                    return Outcome::usage("-k needs a non-empty QUERY");
                };
                query = Some(value.trim().to_string());
                continue;
            }
            "--all" => { all = true; continue; }
            "--output" => {
                if output.is_some() { return Outcome::usage("--output may be given only once"); }
                let Some(value) = rest.next().filter(|value| !value.is_empty()) else { return Outcome::usage("--output needs a directory"); };
                output = Some(PathBuf::from(value)); continue;
            }
            "--no-pager" => {
                pager = false;
                continue;
            }
            "--format" => match rest.next() {
                Some(value) => value.as_str(),
                None => return Outcome::usage("--format needs text, markdown, man, html or json"),
            },
            other => match other.strip_prefix("--format=") {
                Some(value) => value,
                None if other.starts_with('-') && other != "-" => {
                    return Outcome::usage(&format!("unknown option `{other}` for `okkama man`"));
                }
                None => {
                    positional.push(other.to_string());
                    continue;
                }
            },
        };
        format = match value {
            "text" => Format::Text,
            "markdown" | "md" => Format::Markdown,
            "man" => Format::Man,
            "html" => Format::Html,
            "json" => Format::Json,
            other => return Outcome::usage(&format!("unknown format `{other}`: text, markdown, man, html or json")),
        };
    }
    if (all || output.is_some())
        && (!all
            || output.is_none()
            || !positional.is_empty()
            || query.is_some()
            || !matches!(format, Format::Man | Format::Html | Format::Json))
    {
        return Outcome::usage("export needs --all --format man|html|json --output DIRECTORY, without MODULE or -k");
    }
    if query.is_some() && !matches!(format, Format::Text | Format::Markdown) {
        return Outcome::usage("-k supports text or markdown");
    }
    let terminal = std::io::stdout().is_terminal();
    let style = Style {
        width: if terminal { columns() } else { 80 },
        ansi: terminal
            && format == Format::Text
            && !crate::env_switch::no_color(std::env::var_os("NO_COLOR").as_deref())
            && std::env::var("TERM").map_or(true, |term| term != "dumb"),
    };
    let mut loader = FileLoader::from_env();
    // The export records each page's file: names stay whole (#1119).
    loader.base = None;
    let mut warnings = String::new();
    if query.is_some() && !positional.is_empty() {
        return Outcome::usage("-k QUERY cannot be combined with a module or declaration");
    }
    let page = if let Some(output) = output {
        export(&mut loader, format, &output, &mut warnings)
    } else if let Some(query) = query {
        search(&loader, &query, format, &style)
    } else { match positional.as_slice() {
        [] => if format == Format::Json { all_documents(&mut loader, &mut warnings).map(|docs| publish::json(&docs)) } else { index(&loader, format, &style) },
        // #1197: a group of std modules (`async` for `async/…`) that is not a module itself lists its modules.
        // #1196: a builtin type's spelling is its page (which names a module of that name); `array` and `map` are
        // one when no module has the word.
        [target] if builtin_spelling(target) => builtin_page(&mut loader, target, None, format).unwrap_or_else(|| Err(format!("no builtin type {target}"))),
        [target, name] if builtin_spelling(target) => builtin_page(&mut loader, target, Some(name), format).unwrap_or_else(|| Err(format!("no builtin type {target}"))),
        [target] => match module_page(&mut loader, target, None, format, &style, &mut warnings) {
            Err(_) if format != Format::Json && std_group(&loader, target) => group_index(&loader, target, format, &style),
            Err(message) if resolve(&mut loader, target).is_err() => builtin_page(&mut loader, target, None, format).unwrap_or(Err(message)),
            page => page,
        },
        [target, name] => module_page(&mut loader, target, Some(name), format, &style, &mut warnings),
        _ => return Outcome::usage("okkama man takes a module and at most one name"),
    }};
    let page = match page {
        Ok(page) => page,
        Err(message) => return Outcome::failure(format!("okkama man: {message}\n"), EXIT_DIAGNOSTICS),
    };
    if terminal
        && pager
        && format == Format::Text
        && let Ok(setting) = std::env::var("PAGER")
        && let Some(()) = show_in_pager(&setting, &page)
    {
        return Outcome { stdout: String::new(), stderr: warnings, code: 0 };
    }
    Outcome { stdout: page, stderr: warnings, code: 0 }
}

/// Whether `target` spells a builtin type: such a page comes before a module of that name (#1196), which the page
/// then points to.
fn builtin_spelling(target: &str) -> bool {
    matches!(target, "int" | "byte" | "float" | "rat" | "string" | "char" | "bool" | "range")
        || target.starts_with('@')
        || target.starts_with('%')
        || target.starts_with("Future")
}

/// The page of a builtin type (#1196): its actions with their signatures from the compiler's own table, and the
/// forms with a block; with `name`, that one action. `None` when `target` names no builtin type.
fn builtin_page(loader: &mut FileLoader, target: &str, name: Option<&str>, format: Format) -> Option<Result<String, String>> {
    use okkama_compiler::analysis::check::{BuiltinAction, builtin_type_page};
    let mut page = builtin_type_page(target)?;
    let shown = page.shown;
    if let Some(name) = name {
        page.actions.retain(|action| action.name == name);
        page.blocks.retain(|block| block.name == name);
        if page.actions.is_empty() && page.blocks.is_empty() {
            let all: Vec<&str> = builtin_type_page(target)?.actions.iter().map(|action| action.name).collect();
            return Some(Err(format!("builtin type {shown} has no action `{name}`; it has {}", all.join(", "))));
        }
    }
    let module = resolve(loader, target).ok().map(|path| path.display().to_string());
    if format == Format::Json {
        let actions: Vec<serde_json::Value> = page
            .actions
            .iter()
            .map(|action| {
                serde_json::json!({
                    "name": action.name,
                    "parameters": action.parameters,
                    "result": action.result,
                    "summary": action.summary,
                    "import": action.import.map(|(module, ty)| serde_json::json!({ "module": module, "type": ty })),
                    "requires": action.requires,
                })
            })
            .collect();
        let blocks: Vec<serde_json::Value> = page
            .blocks
            .iter()
            .map(|block| serde_json::json!({ "name": block.name, "shape": block.shape, "summary": block.summary }))
            .collect();
        let value = serde_json::json!({
            "schema_version": okkama_compiler::doc::publish::SCHEMA_VERSION,
            "builtin": shown,
            "actions": actions,
            "blocks": blocks,
            "module": module,
        });
        return Some(Ok(format!("{}\n", serde_json::to_string_pretty(&value).unwrap_or_default())));
    }
    if matches!(format, Format::Man | Format::Html) {
        return Some(Err(format!("the page of builtin type {shown} is text, markdown or json")));
    }
    let line = |action: &BuiltinAction| format!("{}({}) is {}", action.name, action.parameters.join(", "), action.result);
    let note = |action: &BuiltinAction| {
        let import = action.import.map(|(module, ty)| format!("import \"{module}\" take {ty};"));
        let parts: Vec<String> = [Some(action.summary.clone()).filter(|summary| !summary.is_empty()), action.requires.map(|requires| format!("needs {requires}")), import]
            .into_iter()
            .flatten()
            .collect();
        parts.join("; ")
    };
    let width = page.actions.iter().map(|action| line(action).chars().count()).chain(page.blocks.iter().map(|block| block.shape.chars().count())).max().unwrap_or(0);
    let row = |code: String, note: String| {
        if note.is_empty() { format!("    {code}\n") } else { format!("    {code:width$}  // {note}\n") }
    };
    let mut listing = String::new();
    if !page.actions.is_empty() {
        listing.push_str("Builtin actions (positional arguments only):\n\n");
        for action in &page.actions {
            listing.push_str(&row(line(action), note(action)));
        }
    }
    if !page.blocks.is_empty() {
        if !listing.is_empty() {
            listing.push('\n');
        }
        listing.push_str("With a block:\n\n");
        for block in &page.blocks {
            listing.push_str(&row(block.shape.clone(), block.summary.clone()));
        }
    }
    let see_also = module.map_or_else(String::new, |path| format!("\nA module of this name is here too: okkama man {path}\n"));
    Some(Ok(match format {
        Format::Markdown => format!("# {shown}\n\nA builtin type.\n\n```okkama\n{listing}```\n{see_also}"),
        _ => format!("{shown} — a builtin type\n\n{listing}{see_also}"),
    }))
}

/// The terminal's width: `COLUMNS` when set, else the window of standard
/// output when it is a terminal (#1017: only `COLUMNS` was read, so an
/// unexported one gave 80 in any window), else 80; pages keep between 40 and
/// 100 columns.
fn columns() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .or_else(|| okkama_runtime_core::native::terminal_columns(1).map(usize::from))
        .unwrap_or(80)
        .clamp(40, 100)
}

/// Shows `page` through `$PAGER`, split into a program and its arguments
/// without a shell; None when there is no pager or it cannot start.
fn show_in_pager(setting: &str, page: &str) -> Option<()> {
    let mut words = setting.split_whitespace();
    let program = words.next()?;
    let mut command = std::process::Command::new(program);
    command.args(words).stdin(std::process::Stdio::piped());
    // Bold headings are ANSI codes: `less` shows them as such only with -R,
    // so it gets R when `LESS` is not set, as git does (#1017).
    if std::env::var_os("LESS").is_none() {
        command.env("LESS", "R");
    }
    let mut child = command.spawn().ok()?;
    if let Some(mut input) = child.stdin.take() {
        // A pager that quits early closes its input: that is not an error.
        let _ = input.write_all(page.as_bytes());
    }
    let _ = child.wait();
    Some(())
}

/// The index of std, grouped by the first segment of each module path.
fn index(loader: &FileLoader, format: Format, style: &Style) -> Result<String, String> {
    let mut paths = Vec::new();
    collect(&loader.stdlib, &loader.stdlib, &mut paths);
    if paths.is_empty() {
        return Err(format!("no std found in {}", loader.stdlib.display()));
    }
    index_of(loader, paths, format, style)
}

/// Whether `target` (`async`, `std/async`) names a directory of std modules.
fn std_group(loader: &FileLoader, target: &str) -> bool {
    let group = target.strip_prefix("std/").unwrap_or(target).trim_end_matches('/');
    !group.is_empty() && group.split('/').all(segment) && loader.stdlib.join(group).is_dir()
}

/// #1197: the index of the std modules under the group `target` (`async/channel`, `async/timeout`, … for `async`).
fn group_index(loader: &FileLoader, target: &str, format: Format, style: &Style) -> Result<String, String> {
    let group = target.strip_prefix("std/").unwrap_or(target).trim_end_matches('/');
    let mut paths = Vec::new();
    collect(&loader.stdlib, &loader.stdlib.join(group), &mut paths);
    if paths.is_empty() {
        return Err(format!("no std module in the group {group}"));
    }
    index_of(loader, paths, format, style)
}

/// The index of these std module paths with their one-line summaries.
fn index_of(loader: &FileLoader, mut paths: Vec<String>, format: Format, style: &Style) -> Result<String, String> {
    // The top-level modules first, as one group, then each directory.
    paths.sort_by_key(|path| (path.contains('/'), path.clone()));
    let entries: Vec<IndexEntry> = paths
        .into_iter()
        .map(|path| {
            let summary = load_doc(&loader.stdlib.join(format!("{path}.ok")))
                .map(|doc| doc.summary())
                .unwrap_or_default();
            IndexEntry { path, summary }
        })
        .collect();
    Ok(match format {
        Format::Text => render::index_text(&entries, style),
        Format::Markdown => render::index_markdown(&entries),
        Format::Man => publish::index_man(&entries),
        Format::Html => publish::index_html(&entries),
        Format::Json => unreachable!("JSON index loads the full model"),
    })
}

/// #1190: the index of std for `okkama agents std`: every public module with its one-line summary, in Markdown as
/// `okkama man` prints it. std's own modules (`internal/` and `runtime/`) are left out (#1680).
pub(crate) fn std_public_index() -> Result<String, String> {
    let loader = FileLoader::from_env();
    let style = Style { width: 100, ansi: false };
    let mut paths = Vec::new();
    collect(&loader.stdlib, &loader.stdlib, &mut paths);
    paths.retain(|path| !path.starts_with("runtime/") && !path.split('/').any(|part| part == "internal"));
    if paths.is_empty() {
        return Err(format!("no std found in {}", loader.stdlib.display()));
    }
    index_of(&loader, paths, Format::Markdown, &style)
}

/// The documentation of the std file `path`, read and parsed (tests skipped).
fn load_doc(path: &Path) -> Result<ModuleDoc, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    ModuleDoc::parse(path.display().to_string(), text)
}

/// Module paths (`io/stdout`) below `dir`.
fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if segment(&name) {
                collect(root, &path, out);
            }
        } else if let Some(stem) = name.strip_suffix(".ok")
            && segment(stem)
            && let Ok(relative) = path.with_extension("").strip_prefix(root)
        {
            let parts: Vec<String> =
                relative.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
            out.push(parts.join("/"));
        }
    }
}

fn search(loader: &FileLoader, query: &str, format: Format, style: &Style) -> Result<String, String> {
    let mut paths = Vec::new();
    collect(&loader.stdlib, &loader.stdlib, &mut paths);
    if paths.is_empty() { return Err(format!("no std found in {}", loader.stdlib.display())); }
    paths.sort();
    let mut entries = Vec::new();
    for path in paths {
        let doc = load_doc(&loader.stdlib.join(format!("{path}.ok")))?;
        entries.extend(doc.search(query));
    }
    Ok(match format {
        Format::Text => render::search_text(&entries, style),
        Format::Markdown => render::search_markdown(&entries),
        _ => unreachable!("search formats validated before loading"),
    })
}

/// A module path segment: a letter or `_`, then letters, digits and `_`.
pub(super) fn segment(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn module_page(
    loader: &mut FileLoader,
    target: &str,
    name: Option<&String>,
    format: Format,
    style: &Style,
    warnings: &mut String,
) -> Result<String, String> {
    let file = resolve(loader, target)?;
    let doc = load_document(loader, &file, warnings)?;
    let Some(name) = name else {
        return Ok(match format {
            Format::Text => render::module_text(&doc, style),
            Format::Markdown => render::module_markdown(&doc),
            Format::Man => publish::module_man(&doc),
            Format::Html => publish::module_html(&doc),
            Format::Json => publish::json(&[doc]),
        });
    };
    let (item_name, member) = match name.split_once('.') {
        Some((item, member)) => (item, Some(member)),
        None => (name.as_str(), None),
    };
    let Some(item) = doc.item(item_name) else {
        let names: Vec<&str> = doc.items.iter().map(|item| item.name.as_str()).collect();
        return Err(if names.is_empty() {
            format!("{} has no public declarations", doc.path)
        } else {
            format!("{} has no public declaration `{item_name}`; it has {}", doc.path, names.join(", "))
        });
    };
    let members = match member {
        Some(member) => {
            let found = item.members_named(member);
            if found.is_empty() {
                // Each name once, overloads apart from each other too (#1017:
                // `dedup` dropped only adjacent repeats).
                let mut seen = std::collections::HashSet::new();
                let names: Vec<&str> =
                    item.members.iter().map(|member| member.name.as_str()).filter(|name| seen.insert(*name)).collect();
                return Err(format!(
                    "{} {} has no public member `{member}`{}",
                    doc.path,
                    item.name,
                    if names.is_empty() { String::new() } else { format!("; it has {}", names.join(", ")) }
                ));
            }
            Some(found)
        }
        None => None,
    };
    Ok(match format {
        Format::Text => render::item_text(&doc, item, members.as_deref(), style),
        Format::Markdown => render::item_markdown(&doc, item, members.as_deref()),
        Format::Man | Format::Html | Format::Json => {
            let mut selected = doc.clone();
            let mut item = item.clone();
            if let Some(members) = members {
                item.members = members.into_iter().cloned().collect();
                item.doc = None;
            }
            selected.items = vec![item]; selected.overview = None;
            selected.notes.clear(); selected.link_warnings.clear();
            match format {
                Format::Man => publish::module_man(&selected),
                Format::Html => publish::module_html(&selected),
                _ => publish::json(&[selected]),
            }
        },
    })
}

/// Read through the existing compiler resolver/registry, preserving links and
/// their original source diagnostics for every publishing format.
fn load_document(loader: &mut FileLoader, file: &Path, warnings: &mut String) -> Result<ModuleDoc, String> {
    let text = std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let source = okkama_compiler::SourceFile::new(file.display().to_string(), text)
        .map_err(|_| format!("{}: the file is too large", file.display()))?;
    let doc = okkama_compiler::doc::document(&source, loader)?;
    for warning in &doc.link_warnings {
        let location = source.location(warning.span.start);
        warnings.push_str(&format!("{}:{}:{}: warning: unresolved documentation link [{}]\n", source.name(), location.line, location.column, warning.name));
    }
    Ok(doc)
}

fn all_documents(loader: &mut FileLoader, warnings: &mut String) -> Result<Vec<ModuleDoc>, String> {
    let mut paths = Vec::new();
    collect(&loader.stdlib, &loader.stdlib, &mut paths);
    if paths.is_empty() { return Err(format!("no std found in {}", loader.stdlib.display())); }
    paths.sort();
    // This synthetic root imports only discovered std paths. FileLoader's
    // ordinary std-import policy resolves every dependency; one compiler graph
    // supplies every page and all cross-module symbol links.
    let mut text = "module _okkama_doc_export;\n".to_string();
    for (index, path) in paths.iter().enumerate() { text.push_str(&format!("import \"{path}\" as reference_{index};\n")); }
    let source = okkama_compiler::SourceFile::new(loader.stdlib.join(".okkama-doc-export.ok").display().to_string(), text)
        .map_err(|_| "std reference index is too large".to_string())?;
    let mut docs = okkama_compiler::doc::document_graph(&source, loader)?.modules;
    docs.pop(); // The synthetic root is an implementation detail, never exported.
    docs.sort_by(|a, b| a.path.cmp(&b.path));
    let mut names = std::collections::HashSet::new();
    for doc in &docs {
        if !doc.path.split('/').all(segment) || !names.insert(publish::page_name(&doc.path)) {
            return Err(format!("{}: invalid or duplicate documentation page identity {}", doc.file, doc.path));
        }
        let text = std::fs::read_to_string(&doc.file).map_err(|error| format!("{}: {error}", doc.file))?;
        let source = okkama_compiler::SourceFile::new(doc.file.clone(), text).map_err(|_| format!("{}: the file is too large", doc.file))?;
        for warning in &doc.link_warnings {
            let location = source.location(warning.span.start);
            let file = super::current_dir().map_or_else(|| doc.file.clone(), |base| okkama_compiler::source::display_name(&doc.file, &base));
            warnings.push_str(&format!("{file}:{}:{}: warning: unresolved documentation link [{}]\n", location.line, location.column, warning.name));
        }
    }
    Ok(docs)
}

fn export(loader: &mut FileLoader, format: Format, directory: &Path, warnings: &mut String) -> Result<String, String> {
    let docs = all_documents(loader, warnings)?;
    if format == Format::Html && docs.iter().any(|doc| publish::page_name(&doc.path) == "index") {
        return Err("module index conflicts with the HTML index filename".into());
    }
    std::fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    let write = |name: &str, content: String| {
        let path = directory.join(name);
        std::fs::write(&path, content).map_err(|error| format!("{}: {error}", path.display()))
    };
    match format {
        Format::Json => {
            write("reference.json", publish::json(&docs))?;
            write("schema-v1.json", publish::JSON_SCHEMA.into())?;
        }
        Format::Html | Format::Man => {
            for doc in &docs {
                let name = publish::page_name(&doc.path);
                if format == Format::Html { write(&format!("{name}.html"), publish::module_html(doc))?; }
                else { write(&format!("{name}.3ok"), publish::module_man(doc))?; }
            }
            if format == Format::Html {
                let entries = docs.iter().map(|doc| IndexEntry { path: doc.path.clone(), summary: doc.summary() }).collect::<Vec<_>>();
                write("index.html", publish::index_html(&entries))?;
            }
        }
        _ => unreachable!("export formats validated before loading"),
    }
    Ok(String::new())
}

/// The source file of `target`: a file path as it is, a module path through
/// the importer's search.
fn resolve(loader: &mut FileLoader, target: &str) -> Result<PathBuf, String> {
    let as_file = target.ends_with(".ok")
        || target.starts_with("./")
        || target.starts_with("../")
        || Path::new(target).is_absolute();
    if as_file {
        let path = PathBuf::from(target);
        return if path.is_file() { Ok(path) } else { Err(format!("no such file: {target}")) };
    }
    let (std_only, path) = match target.strip_prefix("std/") {
        Some(rest) => (true, rest),
        None => (false, target),
    };
    if path.is_empty() || !path.split('/').all(segment) {
        return Err(format!("`{target}` is not a module path like io/stdout"));
    }
    let file = format!("{path}.ok");
    let in_std = locate(&file, std::slice::from_ref(&loader.stdlib));
    if std_only {
        return in_std.ok_or_else(|| format!("no std module {path} in {}", loader.stdlib.display()));
    }
    let (file, dirs) = loader.candidates(path, "<input>")?;
    let found = loader.locate_overlay(&file, &dirs);
    match (found, in_std) {
        (Some(found), Some(std)) if found != std => Err(format!(
            "{path} is both {} and a std module; say ./{path}.ok or std/{path}",
            found.display()
        )),
        (Some(found), _) => Ok(found),
        (None, _) => Err(format!("no module {path}: not next to the current directory, in its package, the import directories or std")),
    }
}

#[cfg(test)]
mod tests {
    use super::{segment, show_in_pager};

    #[test]
    fn keyword_search_checks_its_arguments_before_loading_std() {
        for args in [&["-k"][..], &["-k", " "], &["-k", "x", "module"], &["-k", "x", "-k", "y"]] {
            let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
            assert_eq!(super::command(&args).code, 2);
        }
        assert!(super::HELP.contains("-k QUERY"));
    }

    #[test]
    fn a_missing_pager_falls_back_to_printing() {
        assert_eq!(show_in_pager("/no/such/pager --flag", "page"), None);
        assert_eq!(show_in_pager("   ", "page"), None);
    }

    #[test]
    fn module_path_segments_are_names() {
        assert!(segment("io") && segment("_x1"));
        assert!(!segment("..") && !segment("") && !segment("1a") && !segment("a-b"));
    }
}
