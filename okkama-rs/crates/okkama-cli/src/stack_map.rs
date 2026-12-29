//! The source places of a built artifact's stack (#1403): `okkama build` writes `OUTPUT.map` beside the SPB, and
//! `okkama exec` draws an uncaught failure's stack from it when the map was written for that very artifact. Without
//! a matching map the stack names the functions only; `OKKAMA_TRACE=vm` asks for Sparrow terms (instruction numbers
//! and texts) instead. See `okkama_compiler::commands::locations` for the map itself.
use okkama_compiler::commands::locations::{FileKind, Locations};
use okkama_compiler::ir;
use okkama_runtime_core::failure::{Site, frame_name, stack_text_by};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The digest a map names an artifact and a file by.
pub fn digest(bytes: &[u8]) -> String {
    let hex: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

/// Where the map of the artifact `output` lives.
pub fn path_of(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_owned();
    name.push(".map");
    PathBuf::from(name)
}

/// Writes the map of `module`, built into the SPB bytes `artifact` at `output`. `base` is the directory of the
/// build, `std` the std directory.
pub fn write(output: &Path, module: &ir::Module, artifact: &[u8], base: &str, std: &Path) -> Result<(), String> {
    let std = std::fs::canonicalize(std).unwrap_or_else(|_| std.to_path_buf());
    let locations = Locations::of(module, digest(artifact), base, &std.display().to_string(), &digest);
    let path = path_of(output);
    std::fs::write(&path, locations.to_text()).map_err(|error| format!("cannot write `{}`: {error}", path.display()))
}

/// How `okkama exec` draws a stack: `None` for Sparrow terms (`OKKAMA_TRACE=vm`), otherwise from the map of the
/// artifact at `artifact` if there is one for it, else by function names. The artifact is read and digested again
/// only when a stack is drawn, so a run that does not fail pays nothing.
pub fn exec_renderer(artifact: &Path, std: PathBuf) -> Option<Box<sparrow_core::StackRenderer>> {
    if std::env::var("OKKAMA_TRACE").is_ok_and(|mode| mode.eq_ignore_ascii_case("vm")) {
        return None;
    }
    let artifact = artifact.to_path_buf();
    Some(Box::new(move |functions: &[okkama_sparrow::Function], trace: &[Site]| {
        let name = |function: u32| {
            functions.get(function as usize).map_or_else(|| "?".to_string(), |function| frame_name(&function.symbol).into_owned())
        };
        match map_for(&artifact) {
            Some(map) => map.render(trace, &name, &|kind, path| read(kind, path, &std), &digest),
            None if trace.is_empty() => String::new(),
            None => stack_text_by("Stack trace (most recent call first):", trace, |site| name(site.function)),
        }
    }))
}

/// The map of the artifact, when there is one and it was written for these bytes.
fn map_for(artifact: &Path) -> Option<Locations> {
    let text = std::fs::read_to_string(path_of(artifact)).ok()?;
    let map = Locations::parse(&text).ok()?;
    let bytes = std::fs::read(artifact).ok()?;
    map.is_for(&digest(&bytes)).then_some(map)
}

fn read(kind: FileKind, path: &str, std: &Path) -> Option<String> {
    match kind {
        FileKind::Std => std::fs::read_to_string(std.join(path)).ok(),
        FileKind::Project | FileKind::Other => std::fs::read_to_string(path).ok(),
    }
}
