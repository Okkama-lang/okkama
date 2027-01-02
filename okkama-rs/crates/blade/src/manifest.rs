//! `blade.toml` — the manifest of a Blade project or package, and the project
//! layout the compiler resolves imports by.
//!
//! ```toml
//! [module]
//! name = "app"
//! version = "1.0.0"
//!
//! [dependencies]
//! web = "12.3.0"
//! json = { git = "https://example.org/json", version = "1.2.0" }
//! ```
//!
//! A directory with `blade.toml` is a package root. Dependencies live in the
//! `pkg/` directory of the project root, one directory per dependency:
//! `pkg/web/blade.toml`. A package inside `pkg/` belongs to the project whose
//! `pkg/` holds it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// File name of the manifest.
pub const MANIFEST: &str = "blade.toml";

/// Directory of installed dependencies, relative to the project root.
pub const PKG: &str = "pkg";

/// An import path into installed dependencies: `pkg/web/router`.
pub fn is_dependency_path(path: &str) -> bool {
    path.strip_prefix(PKG)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A package name is a module path, never a file system path: components
/// separated by `/`, each an identifier (`[A-Za-z_][A-Za-z0-9_]*`). It is also
/// the package's directory under `pkg/`, so nothing else may pass.
pub fn check_package_name(name: &str) -> Result<(), String> {
    let identifier = |part: &str| {
        let mut chars = part.chars();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    if name.split('/').all(identifier) {
        Ok(())
    } else {
        Err(format!(
            "invalid package name \"{name}\": use identifiers separated by \"/\" (letters, digits, \"_\")"
        ))
    }
}

/// Names whose directories under `pkg/` would be the same on a file system
/// that ignores letter case (macOS, Windows).
pub fn check_distinct<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for name in names {
        if let Some(other) = seen.insert(name.to_lowercase(), name) {
            return Err(format!(
                "packages \"{other}\" and \"{name}\" would share a directory of {PKG}/ (they differ only in letter case)"
            ));
        }
    }
    Ok(())
}

/// A parsed `blade.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// Project-level code generation, in declaration order.
    pub generate: Vec<Generate>,
    /// `[test] exclude`: globs of files that `blade test` leaves alone (#1676).
    pub test_exclude: Vec<String>,
    /// `[module] name`.
    pub name: Option<String>,
    /// `[module] version`.
    pub version: Option<String>,
    /// `[native] crate`, relative to the package root.
    pub native: Option<String>,
    /// `[native] allow`; only the root project grants consent.
    pub native_allow: Vec<String>,
    /// Every dependency of the project, by name: `[dependencies]` and those of its apps (`[apps."NAME".dependencies]`,
    /// #1406). One version of each package serves the whole project, so a name declared twice is declared alike.
    pub dependencies: BTreeMap<String, Dependency>,
    /// The packages each app declares for itself, by app (#1406); `[dependencies]` serves every app.
    pub app_dependencies: BTreeMap<String, Vec<String>>,
}

/// One trusted code generator and its package-relative input globs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generate {
    pub inputs: Vec<String>,
    pub generator: String,
}

/// Paths in generation declarations are portable and stay under the package root.
pub(crate) fn generation_path(path: &str) -> bool {
    !path.is_empty() && !path.chars().any(char::is_control) && !path.starts_with('/') && !path.contains(['\\', ':'])
        && path.split('/').all(|part| !part.is_empty() && part != "..")
}

/// One entry of `[dependencies]`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dependency {
    /// The minimum version: `"12.3.0"` means 12.3.0 or a later 12.x (#347).
    pub version: Option<String>,
    pub git: Option<String>,
    /// A local package, relative to the manifest.
    pub path: Option<String>,
}

impl Manifest {
    /// Parse the text of a manifest; `Err` is a message without the file name.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let table: toml::Table = text
            .parse()
            .map_err(|error: toml::de::Error| error.to_string())?;
        let mut manifest = Manifest::default();
        if let Some(steps) = table.get("generate") {
            let steps = steps.as_array().ok_or_else(|| generation_error(text, 0, "generate must be an array of tables ([[generate]])"))?;
            for (index, step) in steps.iter().enumerate() {
                let parsed = (|| -> Result<Generate, String> {
                    let step = step.as_table().ok_or("[[generate]] must be a table")?;
                    if let Some(key) = step.keys().find(|key| !["inputs", "generator"].contains(&key.as_str())) {
                        return Err(format!("unknown key \"{key}\" in [[generate]] (known: inputs, generator)"));
                    }
                    let inputs = step.get("inputs").and_then(toml::Value::as_array)
                        .ok_or("[[generate]] inputs must be an array of globs")?;
                    let mut patterns = Vec::new();
                    for input in inputs {
                        let input = input.as_str().ok_or("[[generate]] inputs must be strings")?;
                        if !generation_path(input) {
                            return Err(format!("[[generate]] inputs: invalid relative glob \"{input}\" (no .. or absolute paths)"));
                        }
                        crate::generate::check_glob(input).map_err(|error| format!("[[generate]] inputs: {error}"))?;
                        patterns.push(input.to_string());
                    }
                    let generator = string_field(step, "[generate]", "generator")?
                        .ok_or("[[generate]] generator is required")?;
                    let path = generator.strip_prefix("std:").unwrap_or(&generator);
                    if !generation_path(path) || (!generator.starts_with("std:") && !path.ends_with(".ok"))
                        || path.contains(['*', '?', '[', ']']) {
                        return Err("[[generate]] generator must be std:MODULE or a relative .ok file".into());
                    }
                    Ok(Generate { inputs: patterns, generator })
                })();
                manifest.generate.push(parsed.map_err(|error| generation_error(text, index, &error))?);
            }
        }

        if let Some(test) = table.get("test") {
            let test = test.as_table().ok_or("[test] must be a table")?;
            if let Some(key) = test.keys().find(|key| *key != "exclude") {
                return Err(format!("unknown key \"{key}\" in [test] (known: exclude)"));
            }
            if let Some(globs) = test.get("exclude") {
                for glob in globs.as_array().ok_or("[test] exclude must be a list of globs")? {
                    let glob = glob.as_str().ok_or("[test] exclude must be a list of globs")?;
                    if !generation_path(glob) {
                        return Err(format!("[test] exclude: invalid relative glob \"{glob}\" (no .. or absolute paths)"));
                    }
                    crate::generate::check_glob(glob).map_err(|error| format!("[test] exclude: {error}"))?;
                    manifest.test_exclude.push(glob.to_string());
                }
            }
        }
        if let Some(module) = table.get("module") {
            let module = module.as_table().ok_or("[module] must be a table")?;
            manifest.name = string_field(module, "module", "name")?;
            if let Some(name) = &manifest.name {
                check_package_name(name)?;
            }
            manifest.version = string_field(module, "module", "version")?;
        }
        if let Some(native) = table.get("native") {
            let native = native.as_table().ok_or("[native] must be a table")?;
            if let Some(key) = native.keys().find(|key| !["crate", "allow"].contains(&key.as_str())) {
                return Err(format!("unknown key \"{key}\" in [native] (known: crate, allow)"));
            }
            manifest.native = string_field(native, "native", "crate")?;
            if let Some(path) = &manifest.native {
                crate::native::check_crate_path(path)?;
            }
            if let Some(allow) = native.get("allow") {
                let allow = allow.as_array().ok_or("[native] allow must be a list of package names")?;
                for name in allow {
                    let name = name.as_str().ok_or("[native] allow must be a list of package names")?;
                    check_package_name(name)?;
                    manifest.native_allow.push(name.to_string());
                }
            }
        }
        if let Some(dependencies) = table.get("dependencies") {
            manifest.dependencies = dependencies_of(dependencies, "dependencies")?;
        }
        // An app's own dependencies join the project's (#1406): one pkg/, one blade.lock.
        if let Some(apps) = table.get("apps").and_then(toml::Value::as_table) {
            for (app, settings) in apps {
                let Some(declared) = settings.as_table().and_then(|settings| settings.get("dependencies")) else { continue };
                let section = format!("apps.\"{app}\".dependencies");
                let own = dependencies_of(declared, &section)?;
                for (name, dependency) in &own {
                    let earlier = manifest.dependencies.get(name);
                    if earlier.is_some_and(|earlier| earlier != dependency) {
                        let first = if table.get("dependencies").and_then(|d| d.get(name)).is_some() {
                            "[dependencies]".to_string()
                        } else {
                            let other = manifest.app_dependencies.iter().find(|(_, names)| names.contains(name));
                            other.map_or("another app".to_string(), |(other, _)| format!("[apps.\"{other}\".dependencies]"))
                        };
                        return Err(format!(
                            "dependency \"{name}\" is declared differently in {first} and [{section}]: one version of a \
                             package serves the whole project, so declare it alike (or once, in [dependencies])"
                        ));
                    }
                    manifest.dependencies.insert(name.clone(), dependency.clone());
                }
                manifest.app_dependencies.insert(app.clone(), own.into_keys().collect());
            }
            check_distinct(manifest.dependencies.keys().map(String::as_str))?;
        }
        Ok(manifest)
    }

    /// The manifest of the package rooted at `root`.
    pub fn read(root: &Path) -> Result<Manifest, String> {
        let file = root.join(MANIFEST);
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        Manifest::parse(&text).map_err(|error| format!("{}: {error}", file.display()))
    }

    /// The manifest of a library being installed: a library without
    /// dependencies needs none, and then it reads as empty (#348). A project
    /// root always has one, so it is read with `read`.
    pub fn read_package(root: &Path) -> Result<Manifest, String> {
        if root.join(MANIFEST).exists() {
            Manifest::read(root)
        } else {
            Ok(Manifest::default())
        }
    }

    /// The dependency an import path `pkg/<name>/…` refers to: the longest
    /// declared name that is a whole-segment prefix of the rest of the path.
    pub fn dependency_of<'a>(&'a self, path: &str) -> Option<&'a str> {
        let rest = path.strip_prefix(PKG)?.strip_prefix('/')?;
        self.dependencies
            .keys()
            .filter(|name| {
                rest.strip_prefix(name.as_str())
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
            })
            .max_by_key(|name| name.len())
            .map(String::as_str)
    }
}

/// Attach the offending declaration's source location to semantic generation errors.
fn generation_error(text: &str, index: usize, error: &str) -> String {
    let offset = toml_edit::Document::parse(text).ok().and_then(|document| {
        let item = document.get("generate")?;
        let Some(table) = item.as_array_of_tables().and_then(|tables| tables.get(index)) else {
            return item.span().map(|span| span.start);
        };
        let key = if error.starts_with("unknown key") {
            error.split('"').nth(1)
        } else {
            ["inputs", "generator"].into_iter().find(|key| error.contains(key))
        };
        key.and_then(|key| table.get(key).and_then(toml_edit::Item::span))
            .or_else(|| table.span()).map(|span| span.start)
    }).unwrap_or(0);
    let prefix = &text[..offset];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    format!("{line}:{column}: {error}")
}

/// Declare `name` as `dependency` in the manifest of `root`, keeping the rest of the file as written. Where the
/// manifest declares `name` already, in `[dependencies]` or in apps' own tables (#1466), each declaration is
/// replaced, so they stay alike; a name declared nowhere goes to `[dependencies]`, which serves every app.
pub fn add_dependency(root: &Path, name: &str, dependency: &Dependency) -> Result<(), String> {
    edit(root, |document| {
        let mut entry = toml_edit::InlineTable::new();
        for (key, value) in [
            ("git", &dependency.git),
            ("path", &dependency.path),
            ("version", &dependency.version),
        ] {
            if let Some(value) = value {
                entry.insert(key, value.as_str().into());
            }
        }
        let mut declared = false;
        for table in dependency_tables(document)? {
            if table.contains_key(name) {
                table.insert(name, toml_edit::value(entry.clone()));
                declared = true;
            }
        }
        if !declared {
            if !document.contains_key("dependencies") {
                document.insert("dependencies", toml_edit::table());
            }
            let dependencies = document["dependencies"]
                .as_table_like_mut()
                .ok_or("[dependencies] must be a table")?;
            dependencies.insert(name, toml_edit::value(entry));
        }
        Ok(())
    })
}

/// Remove `name` from `[dependencies]` and from every app's own table (#1466); `Ok(false)` — no table declared it.
pub fn remove_dependency(root: &Path, name: &str) -> Result<bool, String> {
    let mut removed = false;
    edit(root, |document| {
        for table in dependency_tables(document)? {
            removed |= table.remove(name).is_some();
        }
        Ok(())
    })?;
    Ok(removed)
}

/// The tables that declare the project's dependencies: `[dependencies]` and `[apps."NAME".dependencies]` of each
/// app (#1406), those present.
fn dependency_tables(document: &mut toml_edit::DocumentMut) -> Result<Vec<&mut dyn toml_edit::TableLike>, String> {
    let mut tables = Vec::new();
    for (key, item) in document.as_table_mut().iter_mut() {
        match key.get() {
            "dependencies" => tables.push(item.as_table_like_mut().ok_or("[dependencies] must be a table")?),
            "apps" => {
                let Some(apps) = item.as_table_like_mut() else { continue };
                for (app, settings) in apps.iter_mut() {
                    let Some(own) = settings.as_table_like_mut().and_then(|settings| settings.get_mut("dependencies"))
                    else {
                        continue;
                    };
                    let section = format!("[apps.\"{}\".dependencies] must be a table", app.get());
                    tables.push(own.as_table_like_mut().ok_or(section)?);
                }
            }
            _ => {}
        }
    }
    Ok(tables)
}

fn edit(
    root: &Path,
    change: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), String>,
) -> Result<(), String> {
    let file = root.join(MANIFEST);
    let text = std::fs::read_to_string(&file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let mut document: toml_edit::DocumentMut = text
        .parse()
        .map_err(|error| format!("{}: {error}", file.display()))?;
    change(&mut document).map_err(|error| format!("{}: {error}", file.display()))?;
    std::fs::write(&file, document.to_string())
        .map_err(|error| format!("cannot write {}: {error}", file.display()))
}

fn string_field(table: &toml::Table, section: &str, key: &str) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(toml::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("[{section}] {key} must be a string")),
    }
}

/// The nearest directory with `blade.toml`, starting from `dir` itself.
pub fn find_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|dir| dir.join(MANIFEST).is_file())
        .map(Path::to_path_buf)
}

/// The package root of `file`: the nearest directory above it with `blade.toml`.
pub fn package_root(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .find(|dir| dir.join(MANIFEST).is_file())
        .map(Path::to_path_buf)
}

/// The project a package root belongs to: a package installed in
/// `<project>/pkg/<name>` belongs to `<project>`, otherwise it is the project.
pub fn project_root(package: &Path) -> PathBuf {
    let mut root = package.to_path_buf();
    while let Some((project, _)) = installed_in(&root) {
        root = project;
    }
    root
}

/// The project whose `pkg/` holds the package root `package`, and the package's name there. A name may have
/// several parts (`acme/web`, #2033); a project deeper inside a package, such as an example with its own
/// `blade.toml`, looks the same, so then `blade.lock` tells whether it is a package.
pub fn installed_in(package: &Path) -> Option<(PathBuf, String)> {
    let mut parts = vec![package.file_name()?.to_str()?];
    for dir in package.ancestors().skip(1) {
        let name = dir.file_name()?.to_str()?;
        let project = dir.parent()?;
        if name != PKG || !project.join(MANIFEST).is_file() {
            parts.push(name);
            continue;
        }
        parts.reverse();
        let name = parts.join("/");
        let installed = parts.len() == 1
            || crate::lock::Lock::read(project).is_ok_and(|lock| lock.packages.contains_key(&name));
        return installed.then(|| (project.to_path_buf(), name));
    }
    None
}

/// A dependencies table (`[dependencies]` or an app's): each name a version string or a table.
fn dependencies_of(value: &toml::Value, section: &str) -> Result<BTreeMap<String, Dependency>, String> {
    let dependencies = value.as_table().ok_or(format!("[{section}] must be a table"))?;
    let mut found = BTreeMap::new();
    for (name, value) in dependencies {
        check_package_name(name)?;
        let dependency = match value {
            toml::Value::String(version) => Dependency {
                version: Some(version.clone()),
                ..Dependency::default()
            },
            toml::Value::Table(fields) => {
                let section = format!("{section}.{name}");
                Dependency {
                    version: string_field(fields, &section, "version")?,
                    git: string_field(fields, &section, "git")?,
                    path: string_field(fields, &section, "path")?,
                }
            }
            _ => {
                return Err(format!(
                    "dependency \"{name}\" must be a version string or a table"
                ));
            }
        };
        found.insert(name.clone(), dependency);
    }
    check_distinct(found.keys().map(String::as_str))?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_crate_and_root_consent_parse_separately() {
        let package = Manifest::parse("[native]\ncrate = \"rust/native\"\n").unwrap();
        assert_eq!(package.native.as_deref(), Some("rust/native"));
        assert!(package.native_allow.is_empty());
        let root = Manifest::parse("[native]\nallow = [\"bird\", \"acme/image\"]\n").unwrap();
        assert_eq!(root.native_allow, ["bird", "acme/image"]);
        assert!(root.native.is_none());
        assert!(Manifest::parse("").unwrap().native.is_none());
    }

    #[test]
    fn native_settings_refuse_malformed_or_external_paths() {
        for text in [
            "native = true", "[native]\ncrate = 1", "[native]\nallow = \"bird\"",
            "[native]\nallow = [1]", "[native]\nallow = [\"../bird\"]",
            "[native]\nprebuilt = \"bird.so\"",
        ] {
            assert!(Manifest::parse(text).is_err(), "{text}");
        }
        for path in ["", "/native", "../native", "native/../other", ".", "native\\other"] {
            let text = format!("[native]\ncrate = {}\n", toml::Value::String(path.into()));
            assert!(Manifest::parse(&text).is_err(), "{path}");
        }
    }

    #[test]
    fn short_and_table_dependencies_parse() {
        let manifest = Manifest::parse(
            r#"
[module]
name = "app"
version = "1.0.0"

[build]
output = "target/app.spb"

[dependencies]
web = "12.3.0"
json = { git = "https://example.org/json", version = "1.2.0" }

[dependencies.local]
path = "../local"
"#,
        )
        .unwrap();
        assert_eq!(manifest.name.as_deref(), Some("app"));
        assert_eq!(manifest.version.as_deref(), Some("1.0.0"));
        assert_eq!(
            manifest.dependencies["web"].version.as_deref(),
            Some("12.3.0")
        );
        assert_eq!(
            manifest.dependencies["json"].git.as_deref(),
            Some("https://example.org/json")
        );
        assert_eq!(
            manifest.dependencies["local"].path.as_deref(),
            Some("../local")
        );
    }

    #[test]
    fn malformed_manifests_are_reported() {
        assert!(Manifest::parse("[dependencies]\nweb = 12").is_err());
        assert!(Manifest::parse("[module]\nname = 1").is_err());
        assert!(Manifest::parse("[dependencies\n").is_err());
    }

    #[test]
    fn imports_resolve_to_whole_segment_dependencies() {
        let manifest =
            Manifest::parse("[dependencies]\nweb = \"1.0.0\"\n\"web/extra\" = \"1.0.0\"\n")
                .unwrap();
        assert_eq!(manifest.dependency_of("pkg/web/router"), Some("web"));
        assert_eq!(manifest.dependency_of("pkg/web"), Some("web"));
        assert_eq!(manifest.dependency_of("pkg/web/extra/x"), Some("web/extra"));
        assert_eq!(manifest.dependency_of("pkg/webby/x"), None);
        assert_eq!(manifest.dependency_of("web/router"), None);
    }

    #[test]
    fn dependencies_are_edited_in_place() {
        let root = std::env::temp_dir().join(format!("blade-edit-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(MANIFEST),
            "# the app\n[module]\nname = \"app\" # name\n",
        )
        .unwrap();
        let web = Dependency {
            version: Some("12.3.1".to_string()),
            path: Some("/home/user/pkg/web".to_string()),
            git: None,
        };
        add_dependency(&root, "web", &web).unwrap();
        let text = std::fs::read_to_string(root.join(MANIFEST)).unwrap();
        assert!(
            text.starts_with("# the app\n[module]\nname = \"app\" # name\n"),
            "{text}"
        );
        assert_eq!(Manifest::read(&root).unwrap().dependencies["web"], web);
        assert!(remove_dependency(&root, "web").unwrap());
        assert!(!remove_dependency(&root, "web").unwrap());
        assert!(Manifest::read(&root).unwrap().dependencies.is_empty());
        assert_eq!(find_root(&root.join("src")), Some(root.clone()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn installed_packages_belong_to_the_project_holding_them() {
        let base = std::env::temp_dir().join(format!("blade-layout-{}", std::process::id()));
        let web = base.join("pkg").join("web");
        let json = web.join("pkg").join("json");
        std::fs::create_dir_all(&json).unwrap();
        std::fs::create_dir_all(base.join("src")).unwrap();
        for dir in [&base, &web] {
            std::fs::write(dir.join(MANIFEST), "").unwrap();
        }
        assert_eq!(
            package_root(&base.join("src").join("main.ok")),
            Some(base.clone())
        );
        assert_eq!(package_root(&web.join("router.ok")), Some(web.clone()));
        assert_eq!(project_root(&web), base);
        assert_eq!(project_root(&base), base);
        // Без собственного blade.toml каталог внутри pkg/ пакетом не считается.
        assert_eq!(package_root(&json.join("x.ok")), Some(web.clone()));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
