//! `blade build` and `blade run`: the `[build]` and `[run]` sections of
//! `blade.toml`, or its named apps (`[apps."NAME"]`, #1406), and the `okkama`
//! commands they become.
//!
//! ```toml
//! [build]
//! entry = "src/main.ok"      # or a list: the files of the root module
//! output = "target/app.spb"  # default target/<name>.spb
//!
//! [run]
//! args = []                  # `blade run -- a b` appends
//! env = {}
//! ```
//!
//! A project with several programs names each instead (no `[build]`/`[run]`):
//!
//! ```toml
//! [apps."cmd/web"]
//! entry = "src/cmd/web.ok"       # default src/NAME.ok; or a list
//! output = "target/cmd/web.spb"  # default target/NAME.spb
//! args = []
//! env = {}
//! [apps."cmd/web".dependencies]  # its own, beside [dependencies]
//! ```

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::lock::{LOCK, Lock};
use crate::manifest::{MANIFEST, Manifest, PKG};
use crate::toolchain::{self, Toolchain};

/// One program of a project with its build and run settings resolved: the project's `[build]`/`[run]`, or one of
/// its apps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub root: PathBuf,
    pub name: String,
    /// The app's name in `[apps]` (#1406); `None` for the program of `[build]`/`[run]`.
    pub app: Option<String>,
    /// Files of the root module, relative to `root`.
    pub entry: Vec<String>,
    /// The built file, relative to `root`.
    pub output: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The dependencies the program may use: every one of the project's (`None`), or for an app those of
    /// `[dependencies]` and its own.
    pub dependencies: Option<Vec<String>>,
}

/// The programs of a project: the one of `[build]`/`[run]`, or its named apps in name order (#1406).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Apps {
    /// Whether the project names its apps (`[apps]`).
    pub named: bool,
    pub programs: Vec<Project>,
}

/// Which programs a command acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// None named on the command line: the project's one program.
    Default,
    /// The app of this name.
    App(String),
    /// Every app (`--all`).
    All,
}

impl Apps {
    /// The programs of the project at `root` (its `blade.toml`).
    pub fn read(root: &Path) -> Result<Apps, String> {
        let file = root.join(MANIFEST);
        let text = std::fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        Apps::parse(root, &text).map_err(|error| format!("{}: {error}", file.display()))
    }

    /// Parse `text` as the manifest of the project at `root`.
    pub fn parse(root: &Path, text: &str) -> Result<Apps, String> {
        let table: toml::Table = text.parse().map_err(|error: toml::de::Error| error.message().to_string())?;
        let Some(apps) = table.get("apps") else {
            return Ok(Apps { named: false, programs: vec![Project::parse(root, text)?] });
        };
        if let Some(section) = ["build", "run"].into_iter().find(|section| table.contains_key(*section)) {
            return Err(format!(
                "[{section}] and [apps] do not go together: a project with apps sets each app's entry, output, args \
                 and env in [apps.\"NAME\"]"
            ));
        }
        let apps = apps.as_table().ok_or("[apps] must hold one table per app: [apps.\"NAME\"]")?;
        if apps.is_empty() {
            return Err("[apps] declares no app".into());
        }
        let manifest = Manifest::parse(text)?;
        let name = manifest.name.clone().unwrap_or_else(|| "app".to_string());
        let common: Vec<String> = table
            .get("dependencies")
            .and_then(toml::Value::as_table)
            .map(|dependencies| dependencies.keys().cloned().collect())
            .unwrap_or_default();
        let mut programs = Vec::new();
        let mut outputs: BTreeMap<PathBuf, String> = BTreeMap::new();
        for (app, settings) in apps {
            check_app_name(app)?;
            let section = format!("apps.\"{app}\"");
            let settings = settings.as_table().ok_or(format!("[{section}] must be a table"))?;
            let known = ["entry", "output", "args", "env", "dependencies"];
            if let Some(key) = settings.keys().find(|key| !known.contains(&key.as_str())) {
                return Err(format!("unknown key \"{key}\" in [{section}] (known: {})", known.join(", ")));
            }
            let entry = entry_of(settings.get("entry"), &section, &format!("src/{app}.ok"))?;
            let output = text_of(settings, &section, "output")?.unwrap_or_else(|| format!("target/{app}.spb"));
            if let Some(other) = outputs.insert(normal(&output), app.clone()) {
                return Err(format!("apps \"{other}\" and \"{app}\" both build {output}: give each its own output"));
            }
            let mut dependencies = common.clone();
            dependencies.extend(manifest.app_dependencies.get(app).into_iter().flatten().cloned());
            programs.push(Project {
                root: root.to_path_buf(),
                name: name.clone(),
                app: Some(app.clone()),
                entry,
                output,
                args: args_of(settings.get("args"), &section)?,
                env: env_of(settings.get("env"), &section)?,
                dependencies: Some(dependencies),
            });
        }
        Ok(Apps { named: true, programs })
    }

    /// The programs `selection` names. A project with apps and no app named is refused when it has more than
    /// one: Blade neither picks one nor starts them all unasked.
    pub fn select(&self, selection: &Selection) -> Result<Vec<&Project>, String> {
        let names = || self.programs.iter().filter_map(|program| program.app.as_deref()).collect::<Vec<_>>().join(", ");
        match selection {
            Selection::All => Ok(self.programs.iter().collect()),
            Selection::Default if !self.named || self.programs.len() == 1 => Ok(self.programs.iter().collect()),
            Selection::Default => Err(format!(
                "this project has {} apps ({}): name one (`blade build {}`) or use --all",
                self.programs.len(),
                names(),
                self.programs[0].app.as_deref().unwrap_or_default()
            )),
            Selection::App(app) if !self.named => {
                Err(format!("this project names no apps, so there is no app \"{app}\": it builds [build] (no name needed)"))
            }
            Selection::App(app) => match self.programs.iter().find(|program| program.app.as_deref() == Some(app)) {
                Some(program) => Ok(vec![program]),
                None => Err(format!("no app \"{app}\" in this project (its apps: {})", names())),
            },
        }
    }
}

/// An app's name: a project-relative module path, segments of letters, digits, `_` and `-` joined by `/` (#1406).
pub fn check_app_name(name: &str) -> Result<(), String> {
    let segment = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    };
    if name.starts_with('-') || !name.split('/').all(segment) {
        return Err(format!(
            "app name \"{name}\" is not a module path: segments of letters, digits, _ and - joined by /, \
             not starting with -"
        ));
    }
    Ok(())
}

/// A path without its `.` components, to compare outputs.
fn normal(path: &str) -> PathBuf {
    Path::new(path).components().filter(|part| !matches!(part, std::path::Component::CurDir)).collect()
}

/// The default `[build] output` of package `name`: `target/<last segment>.spb`.
pub fn default_output(name: &str) -> String {
    let leaf = name.rsplit('/').next().unwrap_or(name);
    format!("target/{leaf}.spb")
}

impl Project {
    /// The manifest section that sets the program's entry and output: `build`, or `apps."NAME"` for an app (#1466).
    pub fn section(&self) -> String {
        self.app.as_ref().map_or_else(|| "build".to_string(), |app| format!("apps.\"{app}\""))
    }

    /// The project at `root` (its `blade.toml`).
    pub fn read(root: &Path) -> Result<Project, String> {
        let file = root.join(MANIFEST);
        let text = std::fs::read_to_string(&file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        Project::parse(root, &text).map_err(|error| format!("{}: {error}", file.display()))
    }

    /// Parse `text` as the manifest of the project at `root`.
    pub fn parse(root: &Path, text: &str) -> Result<Project, String> {
        let manifest = Manifest::parse(text)?;
        let table: toml::Table = text.parse().map_err(|error: toml::de::Error| error.message().to_string())?;
        let section = |name: &str, keys: &[&str]| -> Result<toml::Table, String> {
            let Some(value) = table.get(name) else { return Ok(toml::Table::new()) };
            let section = value.as_table().ok_or(format!("[{name}] must be a table"))?.clone();
            // One engine, one target (owner, 2026-11-20): Sparrow bytecode, run with `okkama exec`.
            let gone = |key: &&String| matches!((name, key.as_str()), ("build", "target") | ("run", "engine"));
            if let Some(key) = section.keys().find(gone) {
                return Err(format!("[{name}] {key} is gone: Sparrow is the only engine; remove the key"));
            }
            if let Some(key) = section.keys().find(|key| !keys.contains(&key.as_str())) {
                return Err(format!("unknown key \"{key}\" in [{name}] (known: {})", keys.join(", ")));
            }
            Ok(section)
        };
        if let Some(apps) = table.get("apps") {
            let names: Vec<&str> = apps.as_table().map(|apps| apps.keys().map(String::as_str).collect()).unwrap_or_default();
            return Err(format!("this project has apps ({}): name one, as `blade build APP`", names.join(", ")));
        }
        let build = section("build", &["entry", "output"])?;
        let run = section("run", &["args", "env"])?;
        let name = manifest.name.clone().unwrap_or_else(|| "app".to_string());
        let entry = entry_of(build.get("entry"), "build", "src/main.ok")?;
        let output = text_of(&build, "build", "output")?.unwrap_or_else(|| default_output(&name));
        let args = args_of(run.get("args"), "run")?;
        let env = env_of(run.get("env"), "run")?;
        Ok(Project { root: root.to_path_buf(), name, app: None, entry, output, args, env, dependencies: None })
    }

    fn output_path(&self) -> PathBuf {
        self.root.join(&self.output)
    }

    /// `OUTPUT.blade-stamp`: what the output was built from (#1040).
    fn stamp_path(&self) -> PathBuf {
        let mut path = self.output_path().into_os_string();
        path.push(STAMP);
        PathBuf::from(path)
    }

    /// `OUTPUT.map`: what `okkama build` read, file by file (#1403), so the fingerprint of an app is the files its
    /// entry reaches (#1406).
    fn map_path(&self) -> PathBuf {
        let mut path = self.output_path().into_os_string();
        path.push(".map");
        PathBuf::from(path)
    }

    /// `OUTPUT.blade-cache`: the digests of the toolchain's files (#1080).
    fn cache_path(&self) -> PathBuf {
        let mut path = self.output_path().into_os_string();
        path.push(CACHE);
        PathBuf::from(path)
    }
}

/// The suffix of the stamp beside the output.
pub const STAMP: &str = ".blade-stamp";
/// The suffix of the toolchain's digest cache beside the output.
pub const CACHE: &str = ".blade-cache";
/// The first line of a stamp. A stamp of another format (one of 0.6.5's
/// first builds, `inputs …` and `output …` alone; before #1406 every source
/// by content) never matches, so the output is built again (#1080).
const STAMP_FORMAT: &str = "blade-stamp 3";

fn strings(values: &[toml::Value], what: &str) -> Result<Vec<String>, String> {
    values
        .iter()
        .map(|value| value.as_str().map(str::to_string).ok_or(format!("{what} must be strings")))
        .collect()
}

/// `entry`: a file or a non-empty list of the root module's files.
fn entry_of(value: Option<&toml::Value>, section: &str, default: &str) -> Result<Vec<String>, String> {
    match value {
        None => Ok(vec![default.to_string()]),
        Some(toml::Value::String(file)) => Ok(vec![file.clone()]),
        Some(toml::Value::Array(files)) if !files.is_empty() => strings(files, &format!("[{section}] entry")),
        Some(_) => Err(format!("[{section}] entry must be a file or a non-empty list of files")),
    }
}

fn args_of(value: Option<&toml::Value>, section: &str) -> Result<Vec<String>, String> {
    match value {
        None => Ok(Vec::new()),
        Some(toml::Value::Array(args)) => strings(args, &format!("[{section}] args")),
        Some(_) => Err(format!("[{section}] args must be a list of strings")),
    }
}

fn env_of(value: Option<&toml::Value>, section: &str) -> Result<BTreeMap<String, String>, String> {
    match value {
        None => Ok(BTreeMap::new()),
        Some(toml::Value::Table(env)) => env
            .iter()
            .map(|(key, value)| match value {
                toml::Value::String(value) => Ok((key.clone(), value.clone())),
                _ => Err(format!("[{section}] env \"{key}\" must be a string")),
            })
            .collect(),
        Some(_) => Err(format!("[{section}] env must be a table of strings")),
    }
}

fn text_of(table: &toml::Table, section: &str, key: &str) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(toml::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("[{section}] {key} must be a string")),
    }
}

/// The `okkama` Blade uses: `BLADE_OKKAMA`, the one next to `blade`, or `okkama` on PATH.
pub fn okkama() -> PathBuf {
    if let Some(path) = std::env::var_os("BLADE_OKKAMA") {
        return PathBuf::from(path);
    }
    let name = format!("okkama{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Every declared dependency is installed as `blade.lock` says.
fn check_installed(project: &Project) -> Result<(), String> {
    crate::install::settled(&project.root)?;
    let manifest = Manifest::read(&project.root)?;
    let lock = Lock::read(&project.root)?;
    // An app needs [dependencies] and its own, not another app's (#1406).
    let needed: Vec<&String> = match &project.dependencies {
        Some(names) => names.iter().collect(),
        None => manifest.dependencies.keys().collect(),
    };
    let missing = needed
        .into_iter()
        .find(|name| !lock.packages.contains_key(*name) || !project.root.join(PKG).join(name).is_dir());
    match missing {
        Some(name) => Err(format!(
            "dependency \"{name}\" is not installed (no {LOCK} entry or {PKG}/{name}); run `blade sync`"
        )),
        None => Ok(()),
    }
}

/// The files Blade builds from, relative to the root with `/` separators and
/// sorted: every `.ok` file outside the output's directory and hidden
/// directories, `blade.toml` and `blade.lock`.
fn inputs(project: &Project) -> Result<Vec<String>, String> {
    inputs_in(&project.root, project.output_path().parent())
}

/// [`inputs`] of the project at `root` without the directory `skip`.
fn inputs_in(root: &Path, skip: Option<&Path>) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let generated = root.join("target/generated");
    // Generated sources remain inputs even when the build output directory is skipped.
    if generated.is_dir() {
        stack.push(generated.clone());
    }
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|error| format!("{}: {error}", path.display()))?;
            let name = entry.file_name();
            if kind.is_dir() {
                if !name.to_string_lossy().starts_with('.') && path != generated
                    && (Some(path.as_path()) != skip || path.starts_with(&generated)) {
                    stack.push(path);
                }
                continue;
            }
            if path.extension().is_some_and(|e| e == "ok") || name == MANIFEST || name == LOCK {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let parts: Vec<String> =
                    relative.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
                found.push(parts.join("/"));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The stamp of a build: the toolchain that made it (the `okkama` version,
/// its binary and its std, by content, #1080), the project's tree (which files
/// there are; the manifest, the lock and the entry by content), what the build
/// read (its map, #1406, or without one every source by content) and the
/// output it made. Modification times play no part: a deleted source, or one
/// replaced by an older file (`cp -p`, an unpacked archive), changes the stamp
/// as an edit does (#1040).
fn stamp(project: &Project, toolchain: &Toolchain, tree: &str, read: &str) -> Result<String, String> {
    let output = crate::install::checksum_of(&project.root, std::slice::from_ref(&project.output))?;
    Ok(format!("{STAMP_FORMAT}\n{toolchain}tree {tree}\n{read}\noutput {output}\n"))
}

/// The fingerprint of every file the project builds from, now (by content).
fn fingerprint(project: &Project) -> Result<String, String> {
    crate::install::checksum_of(&project.root, &inputs(project)?)
}

/// The project's tree: the names of the files it builds from, and the manifest, the lock and the program's entry
/// files by content. A file added or removed anywhere changes it; an edit to another app's file does not (#1406).
fn tree(project: &Project) -> Result<String, String> {
    let names = inputs(project)?;
    let mut contents: Vec<String> = [MANIFEST, LOCK]
        .into_iter()
        .map(str::to_string)
        .filter(|file| names.contains(file))
        .chain(project.entry.iter().filter(|file| project.root.join(file).is_file()).cloned())
        .collect();
    contents.dedup();
    let by_content = crate::install::checksum_of(&project.root, &contents)?;
    Ok(format!("{by_content} files {}", digest_text(&names.join("\n"))))
}

/// What the last build read: `map DIGEST` when its map lists the files, each still with the text that was read;
/// `None` when a file has changed since or there is no map.
fn read_by_map(project: &Project) -> Option<String> {
    read_by_map_in(&project.root, &project.map_path(), project.output_path().parent())
}

/// [`read_by_map`] of the program built in `root` with the map `map`; `skip` is the directory of its output.
pub(crate) fn read_by_map_in(root: &Path, map: &Path, skip: Option<&Path>) -> Option<String> {
    let text = std::fs::read_to_string(map).ok()?;
    let map = okkama_compiler::commands::locations::Locations::parse(&text).ok()?;
    let mut folders = std::collections::BTreeSet::new();
    for (kind, path, digest) in map.files() {
        if kind == okkama_compiler::commands::locations::FileKind::Std {
            continue; // the toolchain's part of the stamp
        }
        let bytes = std::fs::read(root.join(path)).ok()?;
        if digest_bytes(&bytes) != digest {
            return None;
        }
        folders.extend(imported_folders(&bytes));
    }
    let read = format!("map {}", digest_text(&text));
    if folders.is_empty() {
        return Some(read);
    }
    Some(format!("{read}\nfolders {}", folder_names(root, skip, &folders)?))
}

/// The folders that a source imports whole (`"DIR/*"`, okkama #1534), without the `.` and `..` of their paths.
fn imported_folders(source: &[u8]) -> Vec<Vec<String>> {
    let Ok(text) = std::str::from_utf8(source) else { return Vec::new() };
    if !text.contains("/*\"") {
        return Vec::new();
    }
    let Ok(source) = okkama_compiler::SourceFile::new("source.ok", text) else { return Vec::new() };
    let program = okkama_compiler::syntax::parse_recovering(&source, &Default::default()).program;
    let folders = program.iter().flat_map(|program| &program.imports).filter_map(|import| import.folder());
    folders.map(|folder| folder.split('/').filter(|part| !matches!(*part, "" | "." | "..")).map(str::to_string).collect()).collect()
}

/// The digest of the names that the files of `folders` declare. A build reads only the files whose names it uses, but
/// the name it uses may come to be declared in another file of the folder too.
fn folder_names(root: &Path, skip: Option<&Path>, folders: &std::collections::BTreeSet<Vec<String>>) -> Option<String> {
    let mut found = String::new();
    for file in inputs_in(root, skip).ok()?.iter().filter(|file| file.ends_with(".ok")) {
        let dir: Vec<&str> = file.split('/').collect();
        let dir = &dir[..dir.len() - 1];
        if !folders.iter().any(|folder| dir.len() >= folder.len() && dir[dir.len() - folder.len()..].iter().eq(folder.iter())) {
            continue;
        }
        let names = okkama_compiler::lowering::Names::of(&std::fs::read_to_string(root.join(file)).ok()?);
        let mut hidden: Vec<&String> = names.hidden.iter().collect();
        hidden.sort_unstable();
        found.push_str(&format!("{file} {:?} {hidden:?}\n", names.public));
    }
    Some(digest_text(&found))
}

fn digest_bytes(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hex: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

fn digest_text(text: &str) -> String {
    digest_bytes(text.as_bytes())
}

/// Was the output built by this toolchain from these very inputs, and is it
/// still what that build wrote?
fn up_to_date(project: &Project, toolchain: &Toolchain, tree: &str) -> Result<bool, String> {
    let Ok(recorded) = std::fs::read_to_string(project.stamp_path()) else {
        return Ok(false);
    };
    if !project.output_path().is_file() {
        return Ok(false);
    }
    let read = match read_by_map(project) {
        Some(read) => read,
        None if project.map_path().exists() => return Ok(false),
        None => format!("inputs {}", fingerprint(project)?),
    };
    Ok(recorded == stamp(project, toolchain, tree, &read)?)
}

/// Build the project unless its output was built from the sources as they are
/// (`force` always compiles bytecode; unchanged native crates stay built).
/// `Ok(true)` — the bytecode was built.
pub fn build(project: &Project, force: bool) -> Result<bool, String> {
    build_natives_and_bytecode(project, force, false).map(|(built, _)| built)
}

/// The bytecode and the native libraries of `project` (none with `no_native`): whether the bytecode was built, and
/// the libraries to load. The program of `[build]` builds every native package, as before; an app builds its
/// bytecode first and then only the native packages its program reads (#1406), found in its map.
fn build_natives_and_bytecode(project: &Project, force: bool, no_native: bool) -> Result<(bool, Vec<PathBuf>), String> {
    check_installed(project)?;
    generate(project)?;
    if project.app.is_none() {
        let libraries = if no_native { Vec::new() } else { crate::native::build(&project.root)? };
        return Ok((build_bytecode(project, force)?, libraries));
    }
    let built = build_bytecode(project, force)?;
    if no_native {
        return Ok((built, Vec::new()));
    }
    let used = packages_read(project)?;
    Ok((built, crate::native::build_only(&project.root, Some(&used))?))
}

/// Run the project's generation steps, independently of app selection.
pub fn generate(project: &Project) -> Result<(), String> {
    let steps = Manifest::read(&project.root)?.generate;
    crate::generate::run(&project.root, &project.cache_path(), &steps)
}

/// Generate, then check the entry module.
pub fn check(project: &Project) -> Result<(), String> {
    check_installed(project)?;
    generate(project)?;
    let status = Command::new(okkama()).current_dir(&project.root).arg("check").args(&project.entry).status()
        .map_err(|error| error.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("check failed ({status})")) }
}

/// Generate, then run the tests of the whole project, or with `only` those of one of its apps (#1676). `None`: there
/// are no tests to run.
pub fn test(apps: &Apps, only: Option<&Project>) -> Result<Option<crate::suite::Summary>, String> {
    let root = &apps.programs[0].root;
    generated(apps, only)?;
    let units = crate::suite::units(root, &apps.programs, only)?;
    if units.is_empty() {
        return Ok(None);
    }
    crate::suite::run(root, &units, &libraries(root, only)?).map(Some)
}

/// What a program of the project needs to run from its sources, as a debugger runs it (okkama #1870): the dependencies
/// installed, the generated modules made and the native libraries built, which it returns. Those of one app, or with `None` of
/// them all.
pub fn ready(apps: &Apps, only: Option<&Project>) -> Result<Vec<PathBuf>, String> {
    generated(apps, only)?;
    libraries(&apps.programs[0].root, only)
}

fn generated(apps: &Apps, only: Option<&Project>) -> Result<(), String> {
    for project in only.map_or_else(|| apps.programs.iter().collect(), |project| vec![project]) {
        check_installed(project)?;
        check_entry(project)?;
    }
    generate(&apps.programs[0])
}

fn libraries(root: &Path, only: Option<&Project>) -> Result<Vec<PathBuf>, String> {
    match only.and_then(|project| project.dependencies.as_ref()) {
        None => crate::native::build(root),
        Some(names) => crate::native::build_only(root, Some(&with_their_own(root, names)?)),
    }
}

/// The installed packages `names` and those they depend on.
fn with_their_own(root: &Path, names: &[String]) -> Result<std::collections::BTreeSet<String>, String> {
    let mut all = std::collections::BTreeSet::new();
    let mut next = names.to_vec();
    while let Some(name) = next.pop() {
        if all.insert(name.clone()) {
            next.extend(Manifest::read_package(&root.join(PKG).join(&name))?.dependencies.into_keys());
        }
    }
    Ok(all)
}

/// The packages the last build of `project` read: the `pkg/NAME/…` files its map lists.
fn packages_read(project: &Project) -> Result<std::collections::BTreeSet<String>, String> {
    let file = project.map_path();
    let text = std::fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let map = okkama_compiler::commands::locations::Locations::parse(&text).map_err(|error| format!("{}: {error}", file.display()))?;
    Ok(map
        .files()
        .filter(|(kind, ..)| *kind == okkama_compiler::commands::locations::FileKind::Project)
        .filter_map(|(_, path, _)| path.strip_prefix(&format!("{PKG}/"))?.split('/').next().map(str::to_string))
        .collect())
}

/// The files of the root module are there.
fn check_entry(project: &Project) -> Result<(), String> {
    for file in &project.entry {
        if !project.root.join(file).is_file() {
            return Err(format!("[{}] entry \"{file}\" does not exist", project.section()));
        }
    }
    Ok(())
}

fn build_bytecode(project: &Project, force: bool) -> Result<bool, String> {
    check_installed(project)?;
    check_entry(project)?;
    // Taken before the build: a source or the toolchain changed while it runs
    // makes the next run build again.
    let probe = toolchain::Probe::start(&okkama(), &project.root, &project.cache_path());
    let tree = tree(project)?;
    let toolchain = probe.finish()?;
    if !force && up_to_date(project, &toolchain, &tree)? {
        return Ok(false);
    }
    // Without a map (an okkama before #1403) every source counts, taken before the build as the tree is.
    let every_source = fingerprint(project)?;
    let stamp_file = project.stamp_path();
    if let Err(error) = std::fs::remove_file(&stamp_file)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        return Err(format!("{}: {error}", stamp_file.display()));
    }
    let output = project.output_path();
    if let Some(dir) = output.parent() {
        std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }
    let status = Command::new(okkama())
        .current_dir(&project.root)
        .arg("build")
        .args(&project.entry)
        .arg("-o")
        .arg(&project.output)
        .status()
        .map_err(|error| format!("cannot run {}: {error}", okkama().display()))?;
    if !status.success() {
        return Err(format!("build failed ({status})"));
    }
    // The map lists what this build read, by the digests of what it read: a source edited while it ran no longer
    // has that digest, so the next run builds again.
    let read = read_by_map(project).unwrap_or_else(|| format!("inputs {every_source}"));
    std::fs::write(&stamp_file, stamp(project, &toolchain, &tree, &read)?)
        .map_err(|error| format!("{}: {error}", stamp_file.display()))?;
    Ok(true)
}

/// The bytecode command without extensions, with `extra` after configured arguments.
pub fn run_command(project: &Project, extra: &[String]) -> Command {
    execution_command(project, &given(extra), &[], false)
}

fn given(extra: &[String]) -> Vec<OsString> {
    extra.iter().map(OsString::from).collect()
}

/// `extra` may hold arguments that are not UTF-8: they go to the program as they came (#1692).
fn execution_command(project: &Project, extra: &[OsString], libraries: &[PathBuf], no_native: bool) -> Command {
    let mut command = Command::new(okkama());
    command.arg("exec");
    if no_native {
        command.arg("--no-native");
    } else {
        for library in libraries {
            command.arg("--ext").arg(library);
        }
    }
    command.arg(project.output_path());
    command.current_dir(&project.root).args(&project.args).args(extra).envs(&project.env);
    command
}

/// Build when needed, run, and return the program's exit status.
pub fn run(project: &Project, extra: &[String]) -> Result<i32, String> {
    run_with_native(project, &given(extra), false)
}

pub(crate) fn run_with_native(project: &Project, extra: &[OsString], no_native: bool) -> Result<i32, String> {
    let libraries = prepare(project, no_native)?;
    let mut command = execution_command(project, extra, &libraries, no_native);
    let status = command
        .status()
        .map_err(|error| format!("cannot run {}: {error}", command.get_program().to_string_lossy()))?;
    Ok(status.code().unwrap_or(1))
}

/// Everything a run needs: the dependencies installed, the native libraries and the bytecode built when needed.
fn prepare(project: &Project, no_native: bool) -> Result<Vec<PathBuf>, String> {
    build_natives_and_bytecode(project, false, no_native).map(|(_, libraries)| libraries)
}

/// `blade run --all` (#1406): every app built first, none started when one fails to build; then all of them at
/// once, as [`crate::supervise`] describes. Each runs with its own `[apps."NAME"]` args and env.
pub fn run_all(programs: &[Project], no_native: bool) -> Result<i32, String> {
    let mut ready = Vec::new();
    let mut failures = Vec::new();
    for project in programs {
        let app = project.app.clone().unwrap_or_else(|| project.name.clone());
        match prepare(project, no_native) {
            Ok(libraries) => ready.push((app, execution_command(project, &[], &libraries, no_native))),
            Err(error) => failures.push(format!("app {app}: {error}")),
        }
    }
    if !failures.is_empty() {
        return Err(format!("no app started: {}", failures.join("; ")));
    }
    crate::supervise::run(ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_run_options_precede_bytecode_and_program_arguments() {
        let project = Project::parse(Path::new("/p"), "[run]\nargs = [\"configured\"]").unwrap();
        let libraries = [PathBuf::from("/p/first.so"), PathBuf::from("/p/second.so")];
        let args = ["--no-native".to_string()];
        let command = execution_command(&project, &given(&args), &libraries, false);
        assert_eq!(command.get_args().collect::<Vec<_>>(), [
            "exec", "--ext", "/p/first.so", "--ext", "/p/second.so", "/p/target/app.spb", "configured", "--no-native",
        ]);
        let command = execution_command(&project, &[], &libraries, true);
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["exec", "--no-native", "/p/target/app.spb", "configured"]);
    }

    #[test]
    fn defaults_follow_the_module() {
        let root = Path::new("/p");
        let project = Project::parse(root, "[module]\nname = \"acme/web\"\n").unwrap();
        assert_eq!(project.entry, ["src/main.ok"]);
        assert_eq!(project.output, "target/web.spb");
        assert!(project.args.is_empty() && project.env.is_empty());
    }

    #[test]
    fn malformed_settings_are_reported() {
        let root = Path::new("/p");
        for (text, expected) in [
            ("[build]\nentry = []\n", "non-empty list"),
            ("[build]\nentry = 3\n", "[build] entry"),
            ("[build]\ntarget = \"sparrow\"\n", "[build] target is gone"),
            ("[run]\nengine = \"sparrow\"\n", "[run] engine is gone"),
            ("[run]\nargs = \"a\"\n", "[run] args must be a list"),
            ("[run]\nargs = [1]\n", "[run] args must be strings"),
            ("[run]\nenv = { A = 1 }\n", "[run] env \"A\" must be a string"),
            ("[run]\nmode = \"x\"\n", "unknown key \"mode\" in [run]"),
            ("build = 1\n", "[build] must be a table"),
        ] {
            let error = Project::parse(root, text).unwrap_err();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }

    /// A temporary project removed when dropped.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("blade-project-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }

        fn write(&self, path: &str, text: &str) -> PathBuf {
            let file = self.0.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            file
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn generated_modules_are_build_inputs_under_target() {
        let temp = Temp::new("generated-inputs");
        temp.write(MANIFEST, "[module]\nname = \"app\"\n");
        temp.write("src/main.ok", "module app;\n");
        temp.write("target/generated/views/page.ok", "module views/page;\n");
        temp.write("target/unrelated.ok", "module unrelated;\n");
        let project = Project::parse(&temp.0, "[module]\nname = \"app\"\n").unwrap();
        assert!(inputs(&project).unwrap().contains(&"target/generated/views/page.ok".to_string()));
        assert!(!inputs(&project).unwrap().contains(&"target/unrelated.ok".to_string()));
        let before = fingerprint(&project).unwrap();
        temp.write("target/generated/views/page.ok", "module changed;\n");
        assert_ne!(fingerprint(&project).unwrap(), before);
    }

    fn age(file: &Path, hours: u64) {
        let time = std::time::SystemTime::now() - std::time::Duration::from_secs(3600 * hours);
        std::fs::File::options().write(true).open(file).unwrap().set_modified(time).unwrap();
    }

    /// #1040: the inputs are a set of files by content. Deleting, adding or
    /// renaming a source changes the fingerprint, and so does a source replaced
    /// by an older file; a time alone changes nothing.
    #[test]
    fn the_fingerprint_follows_the_files_and_their_bytes_not_their_times() {
        let temp = Temp::new("fingerprint");
        temp.write(MANIFEST, "[module]\nname = \"app\"\n");
        let main = temp.write("src/main.ok", "module app;\nimport \"greet\";\n");
        let greet = temp.write("src/greet.ok", "module app/greet; // hello\n");
        temp.write("pkg/util/src/util.ok", "module util;\n");
        temp.write("target/app.spb", "built");
        temp.write("target/old.ok", "module old;\n");
        temp.write(".git/hooks/x.ok", "module x;\n");
        temp.write("notes.txt", "not a source");
        let project = Project::parse(&temp.0, "[module]\nname = \"app\"\n").unwrap();
        assert_eq!(inputs(&project).unwrap(), ["blade.toml", "pkg/util/src/util.ok", "src/greet.ok", "src/main.ok"]);
        let first = fingerprint(&project).unwrap();

        age(&main, 2);
        temp.write("notes.txt", "edited");
        assert_eq!(fingerprint(&project).unwrap(), first, "times and other files do not count");

        // The same length, other bytes, an older time (`cp -p`).
        std::fs::write(&greet, "module app/greet; // HELLO\n").unwrap();
        age(&greet, 3);
        let older = fingerprint(&project).unwrap();
        assert_ne!(older, first);
        std::fs::write(&greet, "module app/greet; // hello\n").unwrap();
        assert_eq!(fingerprint(&project).unwrap(), first);

        std::fs::rename(&greet, temp.0.join("src/hello.ok")).unwrap();
        let renamed = fingerprint(&project).unwrap();
        std::fs::remove_file(temp.0.join("src/hello.ok")).unwrap();
        let deleted = fingerprint(&project).unwrap();
        temp.write(LOCK, "version = 1\n");
        let locked = fingerprint(&project).unwrap();
        let all = [&first, &older, &renamed, &deleted, &locked];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    /// #1040: a stamp holds only for the inputs it was written for and the
    /// output that build made.
    #[test]
    fn a_stamp_holds_for_its_inputs_and_its_output_only() {
        let temp = Temp::new("stamp");
        temp.write("src/main.ok", "module app;\n");
        let project = Project::parse(&temp.0, "[module]\nname = \"app\"\n").unwrap();
        let inputs = tree(&project).unwrap();
        let every = format!("inputs {}", fingerprint(&project).unwrap());
        let tools = toolchain();
        assert!(!up_to_date(&project, &tools, &inputs).unwrap(), "never built");
        let output = temp.write("target/app.spb", "built");
        assert_eq!(project.stamp_path(), temp.0.join("target/app.spb.blade-stamp"));
        std::fs::write(project.stamp_path(), stamp(&project, &tools, &inputs, &every).unwrap()).unwrap();
        assert!(up_to_date(&project, &tools, &inputs).unwrap());

        temp.write("src/main.ok", "module app; // edited\n");
        assert!(!up_to_date(&project, &tools, &tree(&project).unwrap()).unwrap());
        temp.write("src/main.ok", "module app;\n");
        assert!(up_to_date(&project, &tools, &tree(&project).unwrap()).unwrap());

        std::fs::write(&output, "other").unwrap();
        assert!(!up_to_date(&project, &tools, &inputs).unwrap(), "the output was replaced");
        std::fs::write(&output, "built").unwrap();
        std::fs::remove_file(&output).unwrap();
        assert!(!up_to_date(&project, &tools, &inputs).unwrap(), "no output");
    }

    fn toolchain() -> Toolchain {
        Toolchain {
            version: "okkama 0.6.5".to_string(),
            binary: format!("sha256:{}", "b".repeat(64)),
            std: format!("sha256:{}", "5".repeat(64)),
            imports: Vec::new(),
            build: Vec::new(),
        }
    }

    /// #1080: a stamp holds only for the toolchain that made the output: its
    /// version, its binary and its std. A stamp from before #1080 (inputs and
    /// output alone) holds for none, so the output is built again.
    #[test]
    fn a_stamp_holds_for_its_toolchain_only() {
        let temp = Temp::new("toolchain");
        temp.write("src/main.ok", "module app;\n");
        temp.write("target/app.spb", "built");
        let project = Project::parse(&temp.0, "[module]\nname = \"app\"\n").unwrap();
        let inputs = tree(&project).unwrap();
        let every = format!("inputs {}", fingerprint(&project).unwrap());
        let built = toolchain();
        std::fs::write(project.stamp_path(), stamp(&project, &built, &inputs, &every).unwrap()).unwrap();
        assert!(up_to_date(&project, &built, &inputs).unwrap());
        let other = |change: fn(&mut Toolchain)| {
            let mut now = built.clone();
            change(&mut now);
            now
        };
        for (what, now) in [
            ("version", other(|t| t.version = "okkama 0.6.6".to_string())),
            ("binary", other(|t| t.binary = format!("sha256:{}", "c".repeat(64)))),
            ("std", other(|t| t.std = "missing".to_string())),
            // #1087: the import directories, by content and order, and the build variables.
            ("import directory", other(|t| t.imports = vec![format!("sha256:{}", "1".repeat(64))])),
            ("missing import directory", other(|t| t.imports = vec!["missing".to_string()])),
            ("build variable", other(|t| t.build = vec!["OKKAMA_IR_PASSES=\"none\"".to_string()])),
        ] {
            assert!(!up_to_date(&project, &now, &inputs).unwrap(), "another {what}");
        }

        // What a #1040 blade wrote for this very output and these inputs.
        let output = crate::install::checksum_of(&temp.0, std::slice::from_ref(&project.output)).unwrap();
        std::fs::write(project.stamp_path(), format!("inputs {inputs}\noutput {output}\n")).unwrap();
        assert!(!up_to_date(&project, &built, &inputs).unwrap(), "a stamp of the old format");
        let current = stamp(&project, &built, &inputs, &every).unwrap();
        assert!(current.starts_with("blade-stamp 3\nokkama 0.6.5\nbinary sha256:"), "{current}");
        assert!(current.ends_with(&format!("tree {inputs}\n{every}\noutput {output}\n")), "{current}");
    }

    /// #1087: stamp format 3 (#1406) records each import directory and build variable on its own line,
    /// in the order `okkama env` gives; without them it still records the tree and mapped inputs.
    #[test]
    fn a_stamp_names_import_directories_and_build_variables_in_order() {
        let temp = Temp::new("imports");
        temp.write("src/main.ok", "module app;\n");
        temp.write("target/app.spb", "built");
        let project = Project::parse(&temp.0, "[module]\nname = \"app\"\n").unwrap();
        let inputs = tree(&project).unwrap();
        let every = format!("inputs {}", fingerprint(&project).unwrap());
        let output = crate::install::checksum_of(&temp.0, std::slice::from_ref(&project.output)).unwrap();
        let plain = toolchain();
        let b = "b".repeat(64);
        let five = "5".repeat(64);
        assert_eq!(
            stamp(&project, &plain, &inputs, &every).unwrap(),
            format!("blade-stamp 3\nokkama 0.6.5\nbinary sha256:{b}\nstd sha256:{five}\ntree {inputs}\n{every}\noutput {output}\n")
        );
        let (one, two) = (format!("sha256:{}", "1".repeat(64)), format!("sha256:{}", "2".repeat(64)));
        let mut ordered = toolchain();
        ordered.imports = vec![one.clone(), two.clone()];
        ordered.build = vec!["OKKAMA_IR_PASSES=\"none\"".to_string()];
        let text = stamp(&project, &ordered, &inputs, &every).unwrap();
        assert!(text.contains(&format!("std sha256:{five}\nimport {one}\nimport {two}\nbuild OKKAMA_IR_PASSES=\"none\"\ntree ")), "{text}");
        let mut swapped = ordered.clone();
        swapped.imports.reverse();
        std::fs::write(project.stamp_path(), text).unwrap();
        assert!(up_to_date(&project, &ordered, &inputs).unwrap());
        assert!(!up_to_date(&project, &swapped, &inputs).unwrap(), "the search order counts");
    }

    const APPS: &str = "[module]\nname = \"shop\"\n[dependencies]\nutil = \"1.0.0\"\n\
                        [apps.\"cmd/web\"]\nargs = [\"--port\", \"8080\"]\nenv = { MODE = \"web\" }\n\
                        [apps.\"cmd/web\".dependencies]\nhttpkit = \"2.0.0\"\n\
                        [apps.\"cmd/cli\"]\nentry = [\"src/cmd/cli.ok\", \"src/cmd/cli_help.ok\"]\noutput = \"target/bin/cli.spb\"\n\
                        [apps.\"tools/web\"]\n[apps.\"app/v01/bin/web\"]\n";

    /// #1406: named apps, each a project-relative module path, with defaults from its name, its own args, env and
    /// dependencies beside the common ones, in name order.
    #[test]
    fn apps_are_named_programs_with_their_own_settings() {
        let apps = Apps::parse(Path::new("/p"), APPS).unwrap();
        assert!(apps.named);
        let names: Vec<&str> = apps.programs.iter().map(|p| p.app.as_deref().unwrap()).collect();
        assert_eq!(names, ["app/v01/bin/web", "cmd/cli", "cmd/web", "tools/web"]);
        let web = &apps.programs[2];
        assert_eq!((web.entry.as_slice(), web.output.as_str()), (&["src/cmd/web.ok".to_string()][..], "target/cmd/web.spb"));
        assert_eq!(web.args, ["--port", "8080"]);
        assert_eq!(web.env.get("MODE").map(String::as_str), Some("web"));
        assert_eq!(web.dependencies.as_deref(), Some(&["util".to_string(), "httpkit".to_string()][..]));
        let cli = &apps.programs[1];
        assert_eq!(cli.entry, ["src/cmd/cli.ok", "src/cmd/cli_help.ok"]);
        assert_eq!(cli.output, "target/bin/cli.spb");
        assert_eq!(cli.dependencies.as_deref(), Some(&["util".to_string()][..]), "not another app's own");
        // Two apps with the same last segment are two apps with two outputs.
        assert_eq!(apps.programs[3].output, "target/tools/web.spb");
        assert_eq!(apps.programs[0].output, "target/app/v01/bin/web.spb");
        // A project without [apps] is its one program, as before.
        let plain = Apps::parse(Path::new("/p"), "[module]\nname = \"acme/web\"\n").unwrap();
        assert!(!plain.named);
        assert_eq!((plain.programs[0].app.as_deref(), plain.programs[0].output.as_str()), (None, "target/web.spb"));
    }

    /// #1406: an app is selected by its exact declared name; none named is refused when there are several; `--all`
    /// is every one; a leaf, a path with `..` or another spelling is no app.
    #[test]
    fn an_app_is_selected_by_its_exact_name_only() {
        let apps = Apps::parse(Path::new("/p"), APPS).unwrap();
        let one = |name: &str| apps.select(&Selection::App(name.to_string()));
        assert_eq!(one("cmd/web").unwrap()[0].app.as_deref(), Some("cmd/web"));
        assert_eq!(one("app/v01/bin/web").unwrap()[0].output, "target/app/v01/bin/web.spb");
        for name in ["web", "cmd", "src/cmd/web.ok", "cmd/web.ok", "./cmd/web", "cmd/../cmd/web", "../etc", "/cmd/web", "CMD/WEB"] {
            let error = one(name).unwrap_err();
            assert!(error.contains(&format!("no app \"{name}\"")) && error.contains("cmd/cli, cmd/web"), "{name}: {error}");
        }
        let error = apps.select(&Selection::Default).unwrap_err();
        assert!(error.contains("4 apps") && error.contains("--all"), "{error}");
        assert_eq!(apps.select(&Selection::All).unwrap().len(), 4);
        // One app needs no name; a project without apps takes none.
        let single = Apps::parse(Path::new("/p"), "[apps.\"cmd/only\"]\n").unwrap();
        assert_eq!(single.select(&Selection::Default).unwrap()[0].app.as_deref(), Some("cmd/only"));
        let plain = Apps::parse(Path::new("/p"), "").unwrap();
        assert!(plain.select(&Selection::App("cmd/web".into())).unwrap_err().contains("names no apps"));
        assert_eq!(plain.select(&Selection::Default).unwrap().len(), 1);
    }

    /// #1406: what a manifest with apps may not say.
    #[test]
    fn malformed_apps_are_reported() {
        let root = Path::new("/p");
        for (text, expected) in [
            ("[build]\nentry = \"src/a.ok\"\n[apps.\"a\"]\n", "[build] and [apps] do not go together"),
            ("[run]\nargs = []\n[apps.\"a\"]\n", "[run] and [apps] do not go together"),
            ("apps = 1\n", "one table per app"),
            ("[apps]\n", "declares no app"),
            ("[apps.\"../a\"]\n", "is not a module path"),
            ("[apps.\"a//b\"]\n", "is not a module path"),
            ("[apps.\"a/./b\"]\n", "is not a module path"),
            ("[apps.\"-a\"]\n", "is not a module path"),
            ("[apps.\"a b\"]\n", "is not a module path"),
            ("[apps.\"a\"]\nmode = 1\n", "unknown key \"mode\" in [apps.\"a\"]"),
            ("[apps.\"a\"]\nentry = []\n", "[apps.\"a\"] entry must be a file"),
            ("[apps.\"a\"]\nargs = \"x\"\n", "[apps.\"a\"] args must be a list"),
            ("[apps.\"a\"]\nenv = { A = 1 }\n", "[apps.\"a\"] env \"A\" must be a string"),
            ("[apps.\"a\"]\noutput = \"target/x.spb\"\n[apps.\"b\"]\noutput = \"target/./x.spb\"\n", "both build"),
            ("[apps.\"a\"]\n[apps.\"b\"]\noutput = \"target/a.spb\"\n", "both build"),
            ("[dependencies]\nu = \"1.0.0\"\n[apps.\"a\".dependencies]\nu = \"2.0.0\"\n", "declared differently in [dependencies] and [apps.\"a\".dependencies]"),
            ("[apps.\"a\".dependencies]\nu = \"1.0.0\"\n[apps.\"b\".dependencies]\nu = { path = \"../u\", version = \"1.0.0\" }\n",
             "declared differently in [apps.\"a\".dependencies] and [apps.\"b\".dependencies]"),
        ] {
            let error = Apps::parse(root, text).unwrap_err();
            assert!(error.contains(expected), "{text}: {error}");
        }
        // Alike in two apps is one dependency of the project.
        let manifest = Manifest::parse("[apps.\"a\".dependencies]\nu = \"1.0.0\"\n[apps.\"b\".dependencies]\nu = \"1.0.0\"\n").unwrap();
        assert_eq!(manifest.dependencies.len(), 1);
        assert_eq!(manifest.app_dependencies["a"], ["u"]);
        // The old reader names the apps instead of guessing.
        let error = Project::parse(root, APPS).unwrap_err();
        assert!(error.contains("this project has apps (") && error.contains("cmd/web") && error.contains("name one"), "{error}");
    }

    /// #1406: with a map, an app's build holds while the files the map lists keep the text that was read and the
    /// tree keeps its files; another app's file, edited, changes nothing.
    #[test]
    fn a_stamp_by_the_map_follows_the_files_the_build_read() {
        let temp = Temp::new("map");
        temp.write(MANIFEST, "[apps.\"cmd/a\"]\n[apps.\"cmd/b\"]\n");
        temp.write("src/cmd/a.ok", "module cmd/a;\n");
        temp.write("src/cmd/b.ok", "module cmd/b;\n");
        temp.write("src/shared.ok", "module shared;\n");
        temp.write("target/cmd/a.spb", "built");
        let apps = Apps::read(&temp.0).unwrap();
        let a = apps.select(&Selection::App("cmd/a".into())).unwrap()[0].clone();
        let digest = |text: &str| digest_text(text);
        let map = format!(
            "okkama-locations 1\nartifact sha256:00\nfile 0 {} project src/cmd/a.ok\nfile 1 {} project src/shared.ok\n\
             file 2 sha256:99 std io/stdout.ok\n",
            digest("module cmd/a;\n"),
            digest("module shared;\n")
        );
        temp.write("target/cmd/a.spb.map", &map);
        let read = read_by_map(&a).expect("the files have the text that was read");
        let tools = toolchain();
        let built = tree(&a).unwrap();
        std::fs::write(a.stamp_path(), stamp(&a, &tools, &built, &read).unwrap()).unwrap();
        assert!(up_to_date(&a, &tools, &built).unwrap());
        temp.write("src/cmd/b.ok", "module cmd/b; // edited\n");
        assert!(up_to_date(&a, &tools, &tree(&a).unwrap()).unwrap(), "another app's file");
        temp.write("src/shared.ok", "module shared; // edited\n");
        assert!(read_by_map(&a).is_none());
        assert!(!up_to_date(&a, &tools, &tree(&a).unwrap()).unwrap(), "a file the build read");
        temp.write("src/shared.ok", "module shared;\n");
        assert!(up_to_date(&a, &tools, &tree(&a).unwrap()).unwrap());
        temp.write("src/new.ok", "module new;\n");
        assert!(!up_to_date(&a, &tools, &tree(&a).unwrap()).unwrap(), "a file added to the tree");
        std::fs::remove_file(temp.0.join("src/new.ok")).unwrap();
        assert!(up_to_date(&a, &tools, &tree(&a).unwrap()).unwrap());
        // #1534: a file of an imported folder that the build did not read counts by the names it declares.
        temp.write("src/cmd/a.ok", "module cmd/a;\nimport \"db/*\";\n");
        temp.write("src/db/pool.ok", "module db/pool;\nobject Pool { Pool(); }\n");
        temp.write("target/cmd/a.spb.map", &map.replace(&digest("module cmd/a;\n"), &digest("module cmd/a;\nimport \"db/*\";\n")));
        let built = tree(&a).unwrap();
        let read = read_by_map(&a).unwrap();
        std::fs::write(a.stamp_path(), stamp(&a, &tools, &built, &read).unwrap()).unwrap();
        assert!(up_to_date(&a, &tools, &built).unwrap());
        temp.write("src/db/pool.ok", "module db/pool;\nobject Pool { Pool(); size() is int { 1; } }\n");
        temp.write("src/cmd/b.ok", "module cmd/b;\nobject Pool { Pool(); }\n");
        assert!(up_to_date(&a, &tools, &built).unwrap(), "no name of the folder changed");
        temp.write("src/db/pool.ok", "module db/pool;\nobject Pool { Pool(); }\nobject Other { Other(); }\n");
        assert!(!up_to_date(&a, &tools, &built).unwrap(), "a name declared in the folder");
        temp.write("target/cmd/a.spb.map", "okkama-locations 1\nbroken\n");
        assert!(!up_to_date(&a, &tools, &tree(&a).unwrap()).unwrap(), "a map that does not read");
    }
}
