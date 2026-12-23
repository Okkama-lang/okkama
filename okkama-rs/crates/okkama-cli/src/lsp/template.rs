//! Virtual template modules and the generator's scalar source map (#1624).
use okkama_compiler::Span;
use okkama_compiler::ide::{self, LineIndex};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const GENERATOR_DEADLINE: Duration = Duration::from_secs(10);

fn output(command: &mut Command, directory: &Path) -> Result<Output, String> {
    let stdout = directory.join("stdout");
    let stderr = directory.join("stderr");
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            std::fs::File::create(&stdout).map_err(|e| e.to_string())?,
        ))
        .stderr(Stdio::from(
            std::fs::File::create(&stderr).map_err(|e| e.to_string())?,
        ))
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < GENERATOR_DEADLINE => {
                std::thread::sleep(Duration::from_millis(10))
            }
            other => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(other.err().map_or_else(
                    || "template generator timed out".to_string(),
                    |e| e.to_string(),
                ));
            }
        }
    };
    Ok(Output {
        status,
        stdout: std::fs::read(stdout).map_err(|e| e.to_string())?,
        stderr: std::fs::read(stderr).map_err(|e| e.to_string())?,
    })
}

#[derive(Default)]
pub struct Template {
    pub path: PathBuf,
    pub source: String,
    pub map: Vec<(Span, Span)>,
    pub header: ide::Range,
    pub error: Option<(ide::Range, String)>,
}

fn checked_scalar_offset(text: &str, line: u32, column: u32) -> Option<u32> {
    let row = line.checked_sub(1)? as usize;
    let col = column.checked_sub(1)? as usize;
    let start = text
        .split_inclusive('\n')
        .take(row)
        .map(str::len)
        .sum::<usize>();
    let tail = text.get(start..)?.split('\n').next()?;
    if row > text.bytes().filter(|b| *b == b'\n').count() {
        return None;
    }
    let byte = if col == tail.chars().count() {
        tail.len()
    } else {
        tail.char_indices().nth(col)?.0
    };
    u32::try_from(start.checked_add(byte)?).ok()
}

fn scalar_offset(text: &str, line: u32, column: u32) -> u32 {
    checked_scalar_offset(text, line, column).unwrap_or(text.len() as u32)
}

impl Template {
    pub fn parse(path: PathBuf, source: String, generated: &str) -> Self {
        let header_line = source
            .lines()
            .position(|line| line.trim_start().starts_with("% params "))
            .unwrap_or(0) as u32;
        let header_start = scalar_offset(&source, header_line + 1, 1);
        let header_length = source.lines().nth(header_line as usize).unwrap_or("").len() as u32;
        let header =
            LineIndex::new(&source).range(Span::new(header_start, header_start.saturating_add(header_length)));
        let mut result = Self {
            path,
            source,
            header,
            ..Self::default()
        };
        let parse = || -> Option<Vec<(Span, Span)>> {
            let (_, entries) = source_map(generated)?;
            let mut map = Vec::new();
            for entry in entries.split_whitespace() {
                let parts = entry
                    .split(':')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                let [line, col, len, original_line, original_col] = *parts.as_slice() else {
                    return None;
                };
                if len == 0 {
                    return None;
                }
                let g = checked_scalar_offset(generated, line, col)?;
                let ge = checked_scalar_offset(generated, line, col.checked_add(len)?)?;
                let s = checked_scalar_offset(&result.source, original_line, original_col)?;
                let se = checked_scalar_offset(
                    &result.source,
                    original_line,
                    original_col.checked_add(len)?,
                )?;
                if generated.get(g as usize..ge as usize)?
                    != result.source.get(s as usize..se as usize)?
                {
                    return None;
                }
                if map.iter().any(|(old, _): &(Span, Span)| old.end > g) {
                    return None;
                }
                map.push((Span::new(g, ge), Span::new(s, se)));
            }
            Some(map)
        };
        result.map = parse().unwrap_or_default();
        result
    }

    pub fn offset(&self, generated: &str, position: ide::Position) -> Option<u32> {
        let offset = LineIndex::new(&self.source).offset(position);
        let (g, s) = self
            .map
            .iter()
            .find(|(_, s)| s.start <= offset && offset <= s.end)?;
        let relative = self.source.get(s.start as usize..offset as usize)?;
        g.start.checked_add(
            generated
                .get(g.start as usize..g.end as usize)?
                .char_indices()
                .nth(relative.chars().count())
                .map_or(g.end - g.start, |(i, _)| i as u32),
        )
    }

    /// Constructor names are generated punctuation; their definition is the template's name.
    pub fn definition_range(&self, generated: &str, range: ide::Range) -> ide::Range {
        let mapped = self.range(generated, range);
        if mapped != self.header {
            return mapped;
        }
        // Parameter uses read generated fields. Their declarations are mapped in
        // the constructor's copied parameter list, rather than in its `has` line.
        if let Some(name) = generated
            .lines()
            .nth(range.start.line as usize)
            .and_then(|line| line.trim_start().strip_prefix("has "))
            .and_then(|tail| tail.split_whitespace().next())
            && let Some((_, source)) = self.map.iter().find(|(_, source)| {
                self.source
                    .get(source.start as usize..source.end as usize)
                    .is_some_and(|text| {
                        text.starts_with(name)
                            && text
                                .get(name.len()..)
                                .is_some_and(|tail| tail.starts_with(" is "))
                    })
            })
        {
            return LineIndex::new(&self.source)
                .range(Span::new(source.start, source.start + name.len() as u32));
        }
        self.map
            .iter()
            .find(|(g, _)| {
                generated
                    .get(..g.start as usize)
                    .is_some_and(|prefix| prefix.ends_with("object "))
            })
            .map_or(self.header, |(_, source)| {
                LineIndex::new(&self.source).range(*source)
            })
    }

    pub fn range(&self, generated: &str, range: ide::Range) -> ide::Range {
        let lines = LineIndex::new(generated);
        let start = lines.offset(range.start);
        let end = lines.offset(range.end);
        // Both endpoints must be mapped; otherwise use the template header.
        let translate = |offset: u32| -> Option<u32> {
            let (g, s) = self
                .map
                .iter()
                .find(|(g, _)| g.start <= offset && offset <= g.end)?;
            let count = generated
                .get(g.start as usize..offset as usize)?
                .chars()
                .count();
            let copied = self.source.get(s.start as usize..s.end as usize)?;
            let relative = if count == copied.chars().count() {
                copied.len()
            } else {
                copied.char_indices().nth(count)?.0
            };
            s.start.checked_add(relative as u32)
        };
        match (translate(start), translate(end)) {
            (Some(start), Some(end)) if start <= end => {
                LineIndex::new(&self.source).range(Span::new(start, end))
            }
            _ => self.header,
        }
    }

    /// Diagnostics on generated calls cover the copied expression or arguments.
    /// Navigation still requires both endpoints to have an original spelling.
    pub fn diagnostic_range(&self, generated: &str, range: ide::Range) -> ide::Range {
        let lines = LineIndex::new(generated);
        let start = lines.offset(range.start);
        let end = lines.offset(range.end);
        let mut covered = self.map.iter().filter(|(g, _)| g.start < end && start < g.end);
        let Some((first, _)) = covered.next() else {
            return self.range(generated, range);
        };
        let last = covered.next_back().map_or(first, |(g, _)| g);
        self.range(generated, lines.range(Span::new(start.max(first.start), end.min(last.end))))
    }
}

/// Parse the JSON filename without assuming ASCII or absence of spaces.
pub fn source_map(text: &str) -> Option<(String, &str)> {
    let line = text
        .lines()
        .last()?
        .strip_prefix("// okkama-source-map v1 ")?;
    let mut stream = serde_json::Deserializer::from_str(line).into_iter::<String>();
    let file = stream.next()?.ok()?;
    Some((file, &line[stream.byte_offset()..]))
}

/// The overlay has the same project-relative location as Blade's build artifact.
pub fn generated_path(path: &Path) -> PathBuf {
    let root = blade::manifest::package_root(path)
        .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
    root.join(blade::generate::template_output(&path.strip_prefix(&root).unwrap().to_string_lossy()))
}

/// One compiled generator and a private scratch tree per server session.
pub struct Generator {
    directory: PathBuf,
    executable: PathBuf,
}
impl Drop for Generator {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
impl Generator {
    pub fn new(stdlib: &Path) -> Result<Self, String> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "okkama-lsp-template-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
        let result = Self {
            directory,
            executable: std::env::current_exe().map_err(|e| e.to_string())?,
        };
        let output = output(
            Command::new(&result.executable)
                .env("OKKAMA_STDLIB_DIR", stdlib)
                .arg("build")
                .arg(stdlib.join("template2/generate.ok"))
                .arg("-o")
                .arg(result.directory.join("generator.spb")),
            &result.directory,
        )?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        Ok(result)
    }
    pub fn generate(&self, path: &Path, source: &str, buffers: &[(PathBuf, String)]) -> Result<String, String> {
        // Preserve the project-relative module name; all physical writes stay in scratch.
        let root = blade::manifest::package_root(path)
            .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
        let relative = path.strip_prefix(&root).map_err(|e| e.to_string())?;
        let scratch = self.directory.join("buffers");
        let mut inputs = catalog(path);
        for (buffer, _) in buffers {
            if buffer.starts_with(&root) && !inputs.iter().any(|(_, p)| p == buffer) { inputs.push((String::new(), buffer.clone())); }
        }
        if !inputs.iter().any(|(_, p)| p == path) { inputs.push((String::new(), path.to_path_buf())); }
        let mut command = Command::new(&self.executable);
        command.arg("exec").arg(self.directory.join("generator.spb")).arg(&scratch);
        if let Ok(manifest) = blade::manifest::Manifest::read(&root)
            && let Some(step) = manifest.generate.iter().find(|s| s.generator == "std:template2/generate") {
                command.env("OKKAMA_TEMPLATE2_ROOT", blade::generate::template_root(step));
            }
        for (_, input_path) in inputs {
            let input_relative = input_path.strip_prefix(&root).map_err(|e| e.to_string())?;
            let input = scratch.join(input_relative);
            std::fs::create_dir_all(input.parent().unwrap()).map_err(|e| e.to_string())?;
            let text = if input_path == path { source.to_string() } else if let Some((_, text)) = buffers.iter().find(|(p, _)| p == &input_path) { text.clone() }
                else { std::fs::read_to_string(&input_path).map_err(|e| e.to_string())? };
            std::fs::write(input, text).map_err(|e| e.to_string())?;
            let generated = blade::generate::template_output(&input_relative.to_string_lossy());
            std::fs::create_dir_all(scratch.join(&generated).parent().unwrap()).map_err(|e| e.to_string())?;
            command.arg(input_relative).arg(generated);
        }
        let output_path = blade::generate::template_output(&relative.to_string_lossy());
        let output = output(&mut command, &self.directory)?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        std::fs::read_to_string(scratch.join(output_path)).map_err(|e| e.to_string())
    }
}

pub fn generation_error(message: &str, source: &str) -> (ide::Range, String) {
    for line in message.lines() {
        let pieces: Vec<&str> = line.splitn(4, ':').collect();
        if pieces.len() == 4
            && let (Ok(row), Ok(column)) = (pieces[1].parse::<u32>(), pieces[2].parse::<u32>())
        {
            let start = LineIndex::new(source).position(scalar_offset(source, row, column));
            return (
                ide::Range { start, end: start },
                pieces[3].trim().to_string(),
            );
        }
    }
    (ide::Range::default(), message.trim().to_string())
}

pub type Input = (String, Option<i32>, PathBuf, String);
pub type Batch = (u64, Vec<(String, Option<i32>, Result<String, String>)>, Vec<(PathBuf, String)>);
pub type Job = (u64, PathBuf, Vec<(PathBuf, String)>, Vec<Input>);
type Sources = Vec<(PathBuf, String)>;

/// One worker owns the cache and subprocesses. Track all std sources conservatively.
pub fn worker() -> (
    std::sync::mpsc::Sender<Job>,
    std::sync::mpsc::Receiver<Batch>,
) {
    let (send, jobs) = std::sync::mpsc::channel::<Job>();
    let (results, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut cached: Option<(Sources, Generator)> = None;
        for (revision, stdlib, buffers, inputs) in jobs {
            fn read_tree(root: &Path, files: &mut Sources) -> Result<(), String> {
                for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
                    let path = entry.map_err(|e| e.to_string())?.path();
                    if path.is_dir() {
                        read_tree(&path, files)?;
                    } else if path.extension().is_some_and(|ext| ext == "ok") {
                        files.push((
                            path.clone(),
                            std::fs::read_to_string(path).map_err(|e| e.to_string())?,
                        ));
                    }
                }
                Ok(())
            }
            let mut files = Vec::new();
            let build = read_tree(&stdlib, &mut files).and_then(|()| {
                for (path, text) in buffers {
                    if path.starts_with(&stdlib) {
                        files.retain(|(old, _)| old != &path);
                        files.push((path, text));
                    }
                }
                files.sort();
                if cached.as_ref().is_none_or(|(old, _)| old != &files) {
                    cached = None;
                    let shadow = std::env::temp_dir().join(format!(
                        "okkama-generator-stdlib-{}-{revision}",
                        std::process::id()
                    ));
                    std::fs::create_dir_all(&shadow).map_err(|e| e.to_string())?;
                    let result = (|| {
                        for (path, text) in &files {
                            let target =
                                shadow.join(path.strip_prefix(&stdlib).map_err(|e| e.to_string())?);
                            std::fs::create_dir_all(target.parent().unwrap())
                                .map_err(|e| e.to_string())?;
                            std::fs::write(target, text).map_err(|e| e.to_string())?;
                        }
                        Generator::new(&shadow)
                    })();
                    let _ = std::fs::remove_dir_all(shadow);
                    cached = Some((files, result?));
                }
                Ok(())
            });
            let template_buffers: Vec<_> = inputs.iter().map(|(_,_,path,source)| (path.clone(), source.clone())).collect();
            let mut overlays = Vec::new();
            let generated = inputs
                .into_iter()
                .map(|(uri, version, path, source)| {
                    let result = match &build {
                        Ok(()) => cached.as_ref().unwrap().1.generate(&path, &source, &template_buffers),
                        Err(error) => Err(error.clone()),
                    };
                    if result.is_ok() && let Some(root) = blade::manifest::package_root(&path) {
                        let registry = cached.as_ref().unwrap().1.directory.join("buffers/target/generated/template2.ok");
                        if let Ok(text) = std::fs::read_to_string(registry) { overlays.push((root.join("target/generated/template2.ok"), text)); }
                        for (_, input) in catalog(&path) {
                            if let Ok(relative) = input.strip_prefix(&root) {
                                let generated = blade::generate::template_output(&relative.to_string_lossy());
                                let scratch = cached.as_ref().unwrap().1.directory.join("buffers").join(&generated);
                                if let Ok(text) = std::fs::read_to_string(scratch) { overlays.push((root.join(generated), text)); }
                            }
                        }
                    }
                    (uri, version, result)
                })
                .collect();
            if results.send((revision, generated, overlays)).is_err() {
                break;
            }
        }
    });
    (send, receive)
}

/// The project's declared template names. Disk contents are replaced by open buffers by callers.
pub fn catalog(path: &Path) -> Vec<(String, PathBuf)> {
    let Some(root) = blade::manifest::package_root(path) else { return Vec::new() };
    let Ok(manifest) = blade::manifest::Manifest::read(&root) else { return Vec::new() };
    manifest.generate.iter().filter(|s| s.generator == "std:template2/generate")
        .flat_map(|step| blade::generate::template_inputs(&root, step).unwrap_or_default()).collect()
}

#[derive(Debug)]
pub struct RenderCall {
    pub name: String,
    pub span: Span,
    pub arguments: Vec<String>,
    pub values: Vec<Span>,
    pub receiver: Span,
}

/// Lexing avoids treating comments and quoted examples as calls.
pub fn render_calls(text: &str) -> Vec<RenderCall> {
    use okkama_compiler::syntax::{lexer, token::TokenValue};
    let tokens = lexer::lex(text).tokens;
    let word = |i: usize| &text[tokens[i].span.start as usize..tokens[i].span.end as usize];
    let mut calls = Vec::new();
    for i in 2..tokens.len().saturating_sub(4) {
        if word(i-1) != "." || word(i) != "render" || word(i+1) != "(" || word(i+2) != "=>" { continue; }
        let Some(TokenValue::Str(name)) = &tokens[i+3].value else { continue; };
        let mut arguments = Vec::new();
        let mut values = Vec::new();
        let mut depth = 0usize;
        let mut start = i+4;
        for j in i+4..tokens.len() {
            let current = word(j);
            if depth == 0 && (current == "," || current == ")") {
                if start < j {
                    let first = word(start);
                    let value = if first == ":" && start+1 < j { start+1 }
                        else if start+1 < j && word(start+1) == ":" { start+2 }
                        else { start };
                    arguments.push(if first == ":" && start+1 < j { word(start+1).into() }
                        else if start+1 < j && word(start+1) == ":" { first.into() }
                        else { format!("#{}", arguments.len()) });
                    values.push(Span::new(tokens[value].span.start, if value < j { tokens[j-1].span.end } else { tokens[value].span.start }));
                }
                start = j+1;
                if current == ")" { break; }
            }
            if matches!(current, "(" | "[" | "{") { depth += 1; }
            if matches!(current, ")" | "]" | "}") { depth = depth.saturating_sub(1); }
        }
        calls.push(RenderCall { name: name.value.clone(), span: tokens[i+3].span, arguments, values, receiver: if word(i-2) == ")" && i >= 4 { tokens[i-4].span } else { tokens[i-2].span } });
    }
    calls
}

/// Resolve a new template using Blade's configured root, refusing traversal and symlinks.
pub fn new_template(path: &Path, key: &str) -> Result<PathBuf, String> {
    if key.is_empty() || key.split('/').any(|s| s.is_empty() || s == "." || s == ".." || s.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '[' | ']' | '{' | '}'))) {
        return Err("invalid template key".into());
    }
    if key.split('/').any(|s| s.contains('.') && !s.ends_with(".tok")) {
        return Err("extension-looking template key".into());
    }
    let root = blade::manifest::package_root(path).ok_or("no Blade project")?;
    let manifest = blade::manifest::Manifest::read(&root)?;
    let step = manifest.generate.iter().find(|s| s.generator == "std:template2/generate").ok_or("no template2 generator")?;
    let target = root.join(blade::generate::template_root(step)).join(format!("{key}.tok"));
    let relative = target.strip_prefix(&root).map_err(|e| e.to_string())?;
    if !blade::generate::accepts_input(step, &relative.to_string_lossy().replace('\\', "/")) {
        return Err("template is outside generator inputs".into());
    }
    let source_module = blade::generate::template_output(&relative.to_string_lossy());
    if root.join(source_module.strip_prefix("target/generated").unwrap()).exists() {
        return Err("template collides with a source module".into());
    }
    let mut current = root.clone();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) { return Err("template path escapes project".into()); }
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => return Err("template path is not a directory".into()),
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.to_string()),
            _ => {}
        }
    }
    if target.exists() { return Err("template already exists".into()); }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_render_calls_ignore_comments_and_keep_nested_arguments() {
        let text = r#"// Template2().render("ignored")
let page = Template2().render(=> "admin/users", users: [User(name: "x")], :title);
let quoted = "Template2().render(\"ignored\")";"#;
        let calls = render_calls(text);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "admin/users");
        assert_eq!(calls[0].arguments, ["users", "title"]);
        assert_eq!(&text[calls[0].span.start as usize..calls[0].span.end as usize], "\"admin/users\"");
    }

    #[test]
    fn incomplete_receivers_do_not_panic() {
        for source in [".render(=> \"x\")", "render(=> \"x\")", "t.render(=>", "t.render(=>)", "t.render(=> \"x\", name:)", ".render(=>"] {
            let _ = render_calls(source);
        }
    }

    #[test]
    fn new_keys_stay_inside_configured_root_and_never_replace_sources() {
        let dir = std::env::temp_dir().join(format!("okkama-lsp-template-paths-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("views")).unwrap();
        std::fs::write(dir.join("blade.toml"), "[module]\nname = \"test\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n").unwrap();
        let path = dir.join("main.ok");
        for key in ["../escape", "/absolute", "a/../../escape", "a//b", "a\\b", "a:", "a/.", "a*b", "a?b", "a[b]", "foo.ok", "card.ok", "x.txt/y"] {
            assert!(new_template(&path, key).is_err(), "{key}");
        }
        assert_eq!(new_template(&path, "auth/login").unwrap(), dir.join("views/auth/login.tok"));
        for key in ["new-post", "404", "страница"] { assert!(new_template(&path, key).is_ok()); }
        std::fs::write(dir.join("blade.toml"), "[module]\nname = \"test\"\n[[generate]]\ninputs = [\"views/*.tok\"]\ngenerator = \"std:template2/generate\"\n").unwrap();
        assert!(new_template(&path, "auth/login").is_err());
        std::fs::write(dir.join("blade.toml"), "[module]\nname = \"test\"\n[[generate]]\ninputs = [\"**/*.tok\"]\ngenerator = \"std:template2/generate\"\n").unwrap();
        for key in ["target/generated/page", "pkg/page", "views/.hidden/page"] { assert!(new_template(&path, key).is_err()); }
        std::fs::write(dir.join("blade.toml"), "[module]\nname = \"test\"\n[[generate]]\ninputs = [\"views/**/*.tok\"]\ngenerator = \"std:template2/generate\"\n").unwrap();
        std::fs::write(dir.join("views/existing.tok"), "keep").unwrap();
        assert!(new_template(&path, "existing").is_err());
        assert!(new_template(&path, "existing.tok/item").is_err());
        assert!(new_template(&path, "card.tok").is_ok());
        std::fs::write(dir.join("views/source.ok"), "keep").unwrap();
        assert!(new_template(&path, "source").is_err());
        #[cfg(unix)] {
            std::os::unix::fs::symlink(&dir, dir.join("views/link")).unwrap();
            assert!(new_template(&path, "link/escape").is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn position(line: u32, character: u32) -> ide::Position {
        ide::Position { line, character }
    }

    #[test]
    fn scalar_maps_round_trip_unicode_expressions_in_utf16() {
        let source = "% params ();\n<p>🦀<%= 名😀 %></p>\n";
        let generated = "module page;\n  sink( 名😀 );\n// okkama-source-map v1 \"views/my page.tok\" 2:8:4:2:8\n";
        let template =
            Template::parse(PathBuf::from("views/my page.tok"), source.into(), generated);
        let generated_start = generated.find('名').unwrap() as u32;
        assert_eq!(
            template.offset(generated, position(1, 9)),
            Some(generated_start)
        );
        assert_eq!(
            template.offset(generated, position(1, 12)),
            Some(generated_start + "名😀".len() as u32)
        );
        let found = template.range(
            generated,
            ide::Range {
                start: position(1, 8),
                end: position(1, 11),
            },
        );
        assert_eq!(
            found,
            ide::Range {
                start: position(1, 9),
                end: position(1, 12)
            }
        );
        // HTML is deliberately absent from the generated-code map.
        assert_eq!(template.offset(generated, position(1, 1)), None);
    }

    #[test]
    fn mojo_forms_map_only_copied_expressions() {
        for form in ["<%= 名😀 =%>", "<%== 名😀 %>", "%= 名😀", "%== 名😀"] {
            let source = format!("% params ();\n{form}\n");
            let byte = form.find('名').unwrap();
            let column = form[..byte].chars().count() + 1;
            let generated = format!(
                "sink(名😀);\n// okkama-source-map v1 \"page.tok\" 1:6:2:2:{column}\n"
            );
            let template = Template::parse(PathBuf::from("page.tok"), source, &generated);
            assert_eq!(template.map.len(), 1, "{form}");
            let start = form[..byte].encode_utf16().count() as u32;
            assert_eq!(template.offset(&generated, position(1, start)), Some(5));
            assert_eq!(template.offset(&generated, position(1, 0)), None);
            assert_eq!(
                template.range(&generated, ide::Range {
                    start: position(0, 5), end: position(0, 8),
                }),
                ide::Range { start: position(1, start), end: position(1, start + 3) }
            );
        }
    }

    #[test]
    fn unmapped_generated_errors_fall_back_to_the_template_header() {
        let source = "<!-- 🦀 -->\n% params (name is string); // 🦀\n<p>hello</p>\n";
        let generated = "module page;\nobject Page {}\n";
        let template = Template::parse(PathBuf::from("page.tok"), source.into(), generated);
        let header = ide::Range {
            start: position(1, 0),
            end: position(
                1,
                source.lines().nth(1).unwrap().encode_utf16().count() as u32,
            ),
        };
        assert_eq!(
            template.range(
                generated,
                ide::Range {
                    start: position(0, 0),
                    end: position(0, 6)
                }
            ),
            header
        );
        assert_eq!(template.offset(generated, position(2, 4)), None);
    }

    #[test]
    fn source_map_reads_json_filenames_and_refuses_other_versions() {
        let valid = "// okkama-source-map v1 \"views/мой \\\"page\\\".tok\" 2:3:4:5:6\n";
        let (file, spans) = source_map(valid).unwrap();
        assert_eq!(file, "views/мой \"page\".tok");
        assert_eq!(spans.trim(), "2:3:4:5:6");
        assert!(source_map("// okkama-source-map v2 \"page.tok\" 2:3:4:5:6").is_none());
        assert!(source_map("// okkama-source-map v1 page.tok 2:3:4:5:6").is_none());
        assert!(source_map("module page;").is_none());
    }

    #[test]
    fn maps_reject_malformed_out_of_bounds_and_mismatched_copies() {
        for entries in [
            "garbage",
            "1:1:x:3:1:1",
            "1:1:99:1:1",
            "99:1:1:1:1",
            "1:1:1:1:99",
            "1:1:1:1:1",
            "1:1:1:1:2 garbage",
        ] {
            let generated = format!("x\n// okkama-source-map v1 \"page.tok\" {entries}\n");
            let template = Template::parse("page.tok".into(), "ax".into(), &generated);
            assert!(template.map.is_empty(), "{entries}");
        }
    }

    #[test]
    fn multiline_unicode_crlf_endpoints_map_independently() {
        let source = "<% call(名,\r\n  🦀); %>\r\n";
        let generated =
            "  call(名,\r\n  🦀);\r\n// okkama-source-map v1 \"page.tok\" 1:3:8:1:4 2:1:5:2:1\n";
        let template = Template::parse("page.tok".into(), source.into(), generated);
        assert_eq!(template.map.len(), 2);
        assert_eq!(
            template.range(
                generated,
                ide::Range {
                    start: position(0, 2),
                    end: position(1, 6)
                }
            ),
            ide::Range {
                start: position(0, 3),
                end: position(1, 6)
            }
        );
        // Missing endpoints follow the explicit header fallback policy.
        assert_eq!(
            template.range(
                generated,
                ide::Range {
                    start: position(0, 0),
                    end: position(1, 6)
                }
            ),
            template.header
        );
        // Even stale/untrusted callers cannot panic by shortening either text.
        assert_eq!(template.offset("", position(1, 3)), None);
        let _ = template.range("", ide::Range::default());
    }

    #[test]
    fn subprocess_deadline_kills_and_reaps() {
        let dir = std::env::temp_dir().join(format!("okkama-deadline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let start = Instant::now();
        let error = output(Command::new("sh").arg("-c").arg("exec sleep 60"), &dir).unwrap_err();
        assert_eq!(error, "template generator timed out");
        assert!(start.elapsed() < GENERATOR_DEADLINE + Duration::from_secs(3));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn generation_errors_convert_scalar_columns_and_keep_the_message() {
        let source = "% params ();\n🦀<script><%= name %></script>\n";
        let (range, message) =
            generation_error("views/page.tok:2:10: unsafe HTML context\n", source);
        assert_eq!(
            range,
            ide::Range {
                start: position(1, 10),
                end: position(1, 10)
            }
        );
        assert_eq!(message, "unsafe HTML context");
        let (range, message) = generation_error("generator failed\n", source);
        assert_eq!(range, ide::Range::default());
        assert_eq!(message, "generator failed");
    }
}
