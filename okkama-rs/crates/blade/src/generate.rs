//! Trusted, incremental package code generators (#1621).
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use crate::manifest::Generate;
use crate::{project, toolchain};

/// Supported globs: *, ?, character classes/ranges and ** as a whole directory segment.
pub(crate) fn check_glob(pattern: &str) -> Result<(), String> {
    for part in pattern.split('/') {
        if part.contains("**") && part != "**" {
            return Err(format!(
                "invalid glob {pattern}: ** must be a whole segment"
            ));
        }
        let mut chars = part.chars();
        while let Some(c) = chars.next() {
            if c == '[' {
                let mut count = 0;
                loop {
                    match chars.next() {
                        Some(']') if count > 0 => break,
                        Some(_) => count += 1,
                        None => {
                            return Err(format!(
                                "invalid glob {pattern}: unclosed character class"
                            ));
                        }
                    }
                }
            } else if c == ']' {
                return Err(format!("invalid glob {pattern}: unexpected ]"));
            }
        }
    }
    Ok(())
}

fn segment(pattern: &[char], text: &[char]) -> bool {
    match pattern.first() {
        None => text.is_empty(),
        Some('*') => (0..=text.len()).any(|n| segment(&pattern[1..], &text[n..])),
        Some('?') => !text.is_empty() && segment(&pattern[1..], &text[1..]),
        Some('[') => {
            let end = pattern.iter().position(|c| *c == ']').unwrap();
            let Some(c) = text.first() else { return false };
            let class = &pattern[1..end];
            let negated = matches!(class.first(), Some('!' | '^'));
            let mut i = usize::from(negated);
            let mut found = false;
            while i < class.len() {
                if i + 2 < class.len() && class[i + 1] == '-' {
                    found |= class[i] <= *c && *c <= class[i + 2];
                    i += 3;
                } else {
                    found |= class[i] == *c;
                    i += 1;
                }
            }
            found != negated && segment(&pattern[end + 1..], &text[1..])
        }
        Some(c) => text.first() == Some(c) && segment(&pattern[1..], &text[1..]),
    }
}

fn matches(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.first() {
        None => path.is_empty(),
        Some(&"**") => (0..=path.len()).any(|n| matches(&pattern[1..], &path[n..])),
        Some(part) => path.first().is_some_and(|name| {
            segment(
                &part.chars().collect::<Vec<_>>(),
                &name.chars().collect::<Vec<_>>(),
            ) && matches(&pattern[1..], &path[1..])
        }),
    }
}

/// Whether a proposed input will be visited and selected by this generation step.
pub fn accepts_input(step: &Generate, file: &str) -> bool {
    let parts: Vec<_> = file.split('/').collect();
    crate::manifest::generation_path(file)
        && !parts[..parts.len().saturating_sub(1)].iter().any(|p| p.starts_with('.'))
        && !matches!(parts.first(), Some(&"target" | &"pkg"))
        && step.inputs.iter().any(|pattern| accepts(pattern, file))
}

/// Whether the glob `pattern` names `file`, both relative to the package root.
pub(crate) fn accepts(pattern: &str, file: &str) -> bool {
    matches(&pattern.split('/').filter(|p| *p != ".").collect::<Vec<_>>(), &file.split('/').collect::<Vec<_>>())
}

fn files(root: &Path, dir: &Path, found: &mut Vec<String>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            // Hidden directories (.git, editor state), build output and installed packages hold no inputs.
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || (dir == root && (name == "target" || name == "pkg")) {
                continue;
            }
            files(root, &entry.path(), found)?;
        } else if kind.is_file() {
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap();
            // A name that is not portable (not UTF-8, a backslash, a colon) can never be an input: skip it.
            let Some(parts) = relative
                .components()
                .map(|part| part.as_os_str().to_str())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let portable = parts.join("/");
            if crate::manifest::generation_path(&portable) {
                found.push(portable);
            }
        }
    }
    Ok(())
}

/// Stable template-name root derived from the fixed directories of input globs.
pub fn template_root(step: &Generate) -> String {
    let mut common: Option<Vec<&str>> = None;
    for pattern in &step.inputs {
        let mut parts: Vec<_> = pattern.split('/').filter(|p| *p != ".").collect();
        parts.pop();
        let fixed: Vec<_> = parts.into_iter().take_while(|p| !p.contains(['*', '?', '['])).collect();
        if let Some(common) = &mut common {
            common.truncate(common.iter().zip(&fixed).take_while(|(a,b)| a == b).count());
        } else { common = Some(fixed); }
    }
    common.unwrap_or_default().join("/")
}

/// Template names and source files for editor tooling, using the same globs as generation.
pub fn template_inputs(root: &Path, step: &Generate) -> Result<Vec<(String, std::path::PathBuf)>, String> {
    let mut all = Vec::new();
    files(root, root, &mut all)?;
    let prefix = template_root(step);
    all.sort();
    Ok(all.into_iter().filter(|file| accepts_input(step, file))
        .map(|file| {
            let relative = file.strip_prefix(&format!("{prefix}/")).unwrap_or(&file);
            let name = relative.strip_suffix(".tok").unwrap_or(relative).to_string();
            (name, root.join(file))
        }).collect())
}

/// Generated template module path; unsafe components use an injective scalar encoding.
pub fn template_output(input: &str) -> std::path::PathBuf {
    let stem = input.strip_suffix(".tok").unwrap_or(input);
    let module = stem.split('/').map(|part| {
        if part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && part.as_bytes().first().is_some_and(|c| c.is_ascii_lowercase() || *c == b'_')
            && part != "template2"
            && !part.starts_with("template2_") {
            part.to_string()
        } else {
            format!("template2_{}", part.chars().map(|c| (c as u32).to_string()).collect::<Vec<_>>().join("_"))
        }
    }).collect::<Vec<_>>().join("/");
    Path::new("target/generated").join(format!("{module}.ok"))
}

fn output(generator: &str, input: &str) -> String {
    if generator == "std:template2/generate" && input.ends_with(".tok") {
        template_output(input).to_string_lossy().into_owned()
    } else {
        Path::new("target/generated").join(input).with_extension("ok").to_string_lossy().into_owned()
    }
}

fn header(generator: &str, input: &str) -> String {
    format!("// Generated by {generator} from {input}. Do not edit.")
}

// Check every component without following links, including dangling links.
fn safe_path(root: &Path, relative: &str) -> Result<(), String> {
    if !crate::manifest::generation_path(relative) {
        return Err(format!("generate: unsupported path {relative}"));
    }
    let mut path = root.to_path_buf();
    let parts = relative.split('/').collect::<Vec<_>>();
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!("generate: refusing symlink {}", path.display()));
                }
                if index + 1 < parts.len() && !meta.is_dir() {
                    return Err(format!("generate: not a directory {}", path.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(())
}

fn owns(root: &Path, generator: &str, input: &str) -> Result<bool, String> {
    let out = output(generator, input);
    safe_path(root, &out)?;
    Ok(std::fs::read_to_string(root.join(out))
        .ok()
        .is_some_and(|text| text.lines().next() == Some(header(generator, input).as_str())))
}

const RECORD: &str = "target/blade-generate.json";

/// Where the project's own generator of step `index` is built. The map beside it lists the files the generator is
/// made of, its imports included (#1625).
fn program(index: usize) -> String {
    format!("target/blade-generator-{index}.spb")
}

/// What the generator built at `program` was read from, if every file still has the text it was built from.
fn read_from(root: &Path, program: &str) -> Option<String> {
    project::read_by_map_in(root, &root.join(format!("{program}.map")), Some(&root.join("target")))
}

fn write_record(root: &Path, records: &[serde_json::Value]) -> Result<(), String> {
    use std::io::Write;
    safe_path(root, RECORD)?;
    std::fs::create_dir_all(root.join("target")).map_err(|e| e.to_string())?;
    // create_new prevents a pre-existing entry (including a symlink) being opened.
    let (temp, mut file) = (0..)
        .find_map(|n| {
            let path = root.join(format!(
                "target/.blade-generate-{}-{n}.tmp",
                std::process::id()
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => Some(Ok((path, file))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(e.to_string())),
            }
        })
        .unwrap()?;
    let result = (|| {
        file.write_all(serde_json::json!({"steps": records}).to_string().as_bytes())
            .map_err(|e| e.to_string())?;
        drop(file);
        safe_path(root, RECORD)?;
        std::fs::rename(&temp, root.join(RECORD)).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

pub(crate) fn run(root: &Path, cache: &Path, steps: &[Generate]) -> Result<(), String> {
    let root = std::fs::canonicalize(root).map_err(|e| e.to_string())?;
    safe_path(&root, RECORD)?;
    let previous: serde_json::Value = match std::fs::read(root.join(RECORD)) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("generate: {RECORD}: {e}"))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Value::Null,
        Err(e) => return Err(format!("generate: {RECORD}: {e}")),
    };
    let old = previous["steps"].as_array().cloned().unwrap_or_default();
    if steps.is_empty() && old.is_empty() {
        return Ok(());
    }
    let mut all = Vec::new();
    if !steps.is_empty() {
        files(&root, &root, &mut all)?;
    }
    let mut outputs = BTreeMap::new();
    let mut planned = Vec::new();
    // Plan every step before invoking generators or reconciling retired outputs.
    for step in steps {
        let inputs: BTreeSet<String> = all
            .iter()
            .filter(|file| accepts_input(step, file))
            .cloned()
            .collect();
        let mut owned_inputs = inputs.clone();
        if step.generator == "std:template2/generate" && !inputs.is_empty() {
            owned_inputs.insert("template2".to_string());
        }
        for input in &owned_inputs {
            let out = output(&step.generator, input);
            if let Some(other) = outputs.insert(out.to_lowercase(), input.clone()) {
                return Err(format!("generate: {other} and {input} both produce {out}"));
            }
            let sibling = std::path::PathBuf::from(&out).strip_prefix("target/generated").unwrap().to_path_buf();
            if root.join(&sibling).exists() {
                return Err(format!("generate: both {} and its generated module {out}", sibling.display()));
            }
            safe_path(&root, &out)?;
            if root.join(&out).exists() && !owns(&root, &step.generator, input)? {
                return Err(format!(
                    "generate: refusing to overwrite {out} from {input}: missing header {}",
                    header(&step.generator, input)
                ));
            }
        }
        planned.push(inputs);
    }
    for record in &old {
        if let (Some(inputs), Some(generator), Some(recorded_outputs)) = (
            record["inputs"].as_array(),
            record["generator"].as_str(),
            record["outputs"].as_array(),
        ) {
            // Retire the recorded location as well when the module encoding changes.
            for (input, out) in inputs.iter().zip(recorded_outputs) {
                let (Some(input), Some(out)) = (input.as_str(), out.as_str()) else { continue };
                if !crate::manifest::generation_path(input)
                    || !crate::manifest::generation_path(out)
                    || !Path::new(out).starts_with("target/generated") {
                    continue;
                }
                safe_path(&root, out)?;
                if !outputs.contains_key(&out.to_lowercase())
                    && std::fs::read_to_string(root.join(out)).ok()
                        .is_some_and(|text| text.lines().next() == Some(header(generator, input).as_str())) {
                    std::fs::remove_file(root.join(out)).map_err(|e| e.to_string())?;
                }
            }
        }
    }
    if steps.is_empty() {
        return write_record(&root, &[]);
    }
    let okkama = project::okkama();
    let tools = toolchain::Probe::start(&okkama, &root, cache).finish()?;
    let mut records = Vec::new();
    let mut recovery = old.clone();
    for (index, (step, inputs)) in steps.iter().zip(planned).enumerate() {
        let generator = match step.generator.strip_prefix("std:") {
            Some(module) => toolchain::std_dir(&okkama, &root)?.join(format!("{module}.ok")),
            None => root.join(&step.generator),
        };
        let source = std::fs::read(&generator)
            .map_err(|e| format!("generate: generator {}: {e}", generator.display()))?;
        let digest =
            crate::install::checksum_of(&root, &inputs.iter().cloned().collect::<Vec<_>>())?;
        use sha2::{Digest, Sha256};
        let mut signature = format!("{tools}{step:?}\n{digest}\n{:?}", Sha256::digest(source));
        // A std generator's modules are the toolchain's part. The project's own is built, not run from source, for
        // its map: a change to a module it imports runs it again (#1625).
        let built = (!step.generator.starts_with("std:") && !inputs.is_empty()).then(|| program(index));
        let base = signature.clone();
        if let Some(built) = &built {
            safe_path(&root, built)?;
            safe_path(&root, &format!("{built}.map"))?;
            // `None`, a changed or missing file, never matches a record.
            let read = read_from(&root, built).unwrap_or_else(|| "changed".to_string());
            signature = format!("{base}\n{read}");
        }
        let mut owned_inputs = inputs.clone();
        if step.generator == "std:template2/generate" && !inputs.is_empty() {
            owned_inputs.insert("template2".to_string());
        }
        let mut record = serde_json::json!({
            "signature": signature, "generator": step.generator,
            "outputs": owned_inputs.iter().map(|input| output(&step.generator, input)).collect::<Vec<_>>(), "inputs": owned_inputs,
        });
        let owned = owned_inputs
            .iter()
            .map(|input| owns(&root, &step.generator, input))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .all(|owned| owned);
        if old
            .get(index)
            .is_some_and(|old| old["signature"].as_str() == Some(&signature))
            && owned
        {
            records.push(record);
            continue;
        }
        // Retain both retired history and this attempt if execution fails midway.
        record["signature"] = serde_json::Value::Null;
        if let Some(old) = recovery.get_mut(index) {
            old["signature"] = serde_json::Value::Null;
        }
        recovery.push(record.clone());
        write_record(&root, &recovery)?;
        if !inputs.is_empty() {
            let failed = |error: &dyn std::fmt::Display| format!("generate: {} failed: {error}", step.generator);
            let mut command = Command::new(&okkama);
            command.current_dir(&root);
            if let Some(built) = &built {
                let status = Command::new(&okkama)
                    .current_dir(&root)
                    .args(["build", &step.generator, "-o", built])
                    .status()
                    .map_err(|e| failed(&e))?;
                if !status.success() {
                    return Err(format!("generate: {} failed", step.generator));
                }
                command.arg("exec").arg(built).arg(&root);
            } else {
                command.arg("run").arg(&generator).arg("--").arg(&root);
            }
            if step.generator == "std:template2/generate" {
                command.env("OKKAMA_TEMPLATE2_ROOT", template_root(step));
            }
            for input in &inputs {
                safe_path(&root, &output(&step.generator, input))?;
                std::fs::create_dir_all(root.join(output(&step.generator, input)).parent().unwrap())
                    .map_err(|e| e.to_string())?;
                command.arg(input).arg(output(&step.generator, input));
            }
            let status = command.status().map_err(|e| failed(&e))?;
            if !status.success() {
                return Err(format!("generate: {} failed", step.generator));
            }
            for input in &owned_inputs {
                if !owns(&root, &step.generator, input)? {
                    return Err(format!(
                        "generate: {} from {input}: missing header {}",
                        output(&step.generator, input),
                        header(&step.generator, input)
                    ));
                }
            }
        }
        // By the map of this build. A file edited while the generator ran matches no digest: the step runs again.
        record["signature"] = match &built {
            Some(built) => read_from(&root, built).map(|read| format!("{base}\n{read}")).into(),
            None => signature.into(),
        };
        records.push(record);
    }
    write_record(&root, &records)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proposed_inputs_obey_globs_and_walk_exclusions() {
        for (pattern, file, expected) in [
            ("views/*.tok", "views/auth/login.tok", false),
            ("views/**/*.tok", "views/auth/new-post.tok", true),
            ("**/*.tok", "target/generated/page.tok", false),
            ("**/*.tok", "pkg/page.tok", false),
            ("**/*.tok", "views/.hidden/page.tok", false),
            ("**/*.tok", "views/страница.tok", true),
        ] {
            let step = Generate { inputs: vec![pattern.into()], generator: "std:template2/generate".into() };
            assert_eq!(accepts_input(&step, file), expected, "{file}");
        }
    }

    #[test]
    fn repeated_suffix_and_encoded_module_paths() {
        let root = std::env::temp_dir().join(format!("blade-template-encoded-{}", std::process::id()));
        std::fs::create_dir_all(root.join("views")).unwrap();
        std::fs::write(root.join("views/card.tok.tok"), "OK").unwrap();
        let step = Generate { inputs: vec!["views/**/*.tok".into()], generator: "std:template2/generate".into() };
        assert_eq!(template_inputs(&root, &step).unwrap(), vec![("card.tok".into(), root.join("views/card.tok.tok"))]);
        assert_eq!(template_output("views/card.ok.tok"), Path::new("target/generated/views/template2_99_97_114_100_46_111_107.ok"));
        assert_ne!(template_output("views/a.b.tok"), template_output("views/a/b.tok"));
        assert!(!accepts_input(&step, "views/line\nbreak.tok"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn names_use_glob_roots_even_with_one_nested_input() {
        for (inputs, expected) in [
            (vec!["views/**/*.tok"], "views"),
            (vec!["views/admin/*.tok", "views/layouts/*.tok"], "views"),
            (vec!["*.tok"], ""),
        ] {
            let step = Generate { inputs: inputs.into_iter().map(str::to_string).collect(), generator: "std:template2/generate".into() };
            assert_eq!(template_root(&step), expected);
        }
    }

    #[test]
    fn globs_cover_direct_and_nested_files() {
        for (pattern, file, expected) in [
            ("views/**/*.ep", "views/posts.ep", true),
            ("views/**/*.ep", "views/a/posts.ep", true),
            ("views/*.ep", "views/a/posts.ep", false),
            ("[a-c]?.txt", "b2.txt", true),
            ("[!a-c]*", "xyz", true),
        ] {
            assert_eq!(
                matches(
                    &pattern
                        .split('/')
                        .filter(|part| *part != ".")
                        .collect::<Vec<_>>(),
                    &file.split('/').collect::<Vec<_>>()
                ),
                expected
            );
        }
    }
}
