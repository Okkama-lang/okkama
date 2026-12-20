//! Virtual template modules and the generator's scalar source map (#1624).
use okkama_compiler::Span;
use okkama_compiler::ide::{self, LineIndex};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub struct Template {
    pub path: PathBuf,
    pub source: String,
    pub map: Vec<(Span, Span)>,
    pub header: ide::Range,
    pub error: Option<(ide::Range, String)>,
}

fn scalar_offset(text: &str, line: u32, column: u32) -> u32 {
    let start = text
        .split_inclusive('\n')
        .take(line.saturating_sub(1) as usize)
        .map(str::len)
        .sum::<usize>();
    let tail = text[start.min(text.len())..]
        .split('\n')
        .next()
        .unwrap_or_default();
    (start
        + tail
            .char_indices()
            .nth(column.saturating_sub(1) as usize)
            .map_or(tail.len(), |(i, _)| i)) as u32
}

impl Template {
    pub fn parse(path: PathBuf, source: String, generated: &str) -> Self {
        let header_line = source
            .lines()
            .position(|line| line.trim_start().starts_with("% template "))
            .unwrap_or(0) as u32;
        let header_start = scalar_offset(&source, header_line + 1, 1);
        let header_length = source.lines().nth(header_line as usize).unwrap_or("").len() as u32;
        let header =
            LineIndex::new(&source).range(Span::new(header_start, header_start + header_length));
        let mut result = Self {
            path,
            source,
            header,
            ..Self::default()
        };
        if let Some((_, entries)) = source_map(generated) {
            for entry in entries.split_whitespace() {
                let parts: Vec<u32> = entry.split(':').filter_map(|n| n.parse().ok()).collect();
                if let [line, col, len, original_line, original_col] = parts.as_slice() {
                    let g = scalar_offset(generated, *line, *col);
                    let s = scalar_offset(&result.source, *original_line, *original_col);
                    let ge = scalar_offset(generated, *line, col.saturating_add(*len));
                    let se = scalar_offset(
                        &result.source,
                        *original_line,
                        original_col.saturating_add(*len),
                    );
                    result.map.push((Span::new(g, ge), Span::new(s, se)));
                }
            }
        }
        result
    }

    pub fn offset(&self, generated: &str, position: ide::Position) -> Option<u32> {
        let offset = LineIndex::new(&self.source).offset(position);
        let (g, s) = self
            .map
            .iter()
            .find(|(_, s)| s.start <= offset && offset <= s.end)?;
        let relative = &self.source[s.start as usize..offset as usize];
        Some(
            g.start
                + generated[g.start as usize..g.end as usize]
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
                let text = &self.source[source.start as usize..source.end as usize];
                text.starts_with(name) && text[name.len()..].starts_with(" is ")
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
        let Some((g, s)) = self
            .map
            .iter()
            .find(|(g, _)| g.start <= start && start <= g.end)
        else {
            return self.header;
        };
        let translate = |offset: u32| {
            let count = generated[g.start as usize..offset.min(g.end) as usize]
                .chars()
                .count();
            s.start
                + self.source[s.start as usize..s.end as usize]
                    .char_indices()
                    .nth(count)
                    .map_or(s.end - s.start, |(i, _)| i as u32)
        };
        LineIndex::new(&self.source).range(Span::new(translate(start), translate(end.max(start))))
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
        let output = Command::new(&result.executable)
            .env("OKKAMA_STDLIB_DIR", stdlib)
            .arg("build")
            .arg(stdlib.join("template2/generate.ok"))
            .arg("-o")
            .arg(result.directory.join("generator.spb"))
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        Ok(result)
    }
    pub fn generate(&self, path: &Path, source: &str) -> Result<String, String> {
        // Preserve the project-relative module name; all physical writes stay in scratch.
        let root = blade::manifest::package_root(path)
            .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_path_buf());
        let relative = path.strip_prefix(root).map_err(|e| e.to_string())?;
        let scratch = self.directory.join("buffers");
        let input = scratch.join(relative);
        std::fs::create_dir_all(input.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&input, source).map_err(|e| e.to_string())?;
        let output_path = relative.with_extension("ok");
        let output = Command::new(&self.executable)
            .arg("exec")
            .arg(self.directory.join("generator.spb"))
            .arg(&scratch)
            .arg(relative)
            .arg(&output_path)
            .output()
            .map_err(|e| e.to_string())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn position(line: u32, character: u32) -> ide::Position {
        ide::Position { line, character }
    }

    #[test]
    fn scalar_maps_round_trip_unicode_expressions_in_utf16() {
        let source = "% template Page ();\n<p>🦀<%= 名😀 %></p>\n";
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
    fn unmapped_generated_errors_fall_back_to_the_template_header() {
        let source = "<!-- 🦀 -->\n% template Page (name is string); // 🦀\n<p>hello</p>\n";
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
    fn generation_errors_convert_scalar_columns_and_keep_the_message() {
        let source = "% template Page ();\n🦀<script><%= name %></script>\n";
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
