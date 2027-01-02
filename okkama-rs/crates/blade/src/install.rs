//! Installing the dependencies of a project into its `pkg/`.
//!
//! A dependency comes from a git repository (versions are its `vX.Y.Z` tags)
//! or from a local directory (its version is the one in its `blade.toml`).
//! Resolution keeps one version of each package per project: the lowest
//! version that meets every minimum required of it, within one major
//! (`resolve`, #347); requirements no version meets, two majors or two
//! sources of one package are errors naming the chains that asked.
//!
//! A package is a repository with its modules in `src/` (#348). Its name is
//! the key it is declared under and its version is the tag; `blade.toml` is
//! needed only for dependencies, and a `[module]` in it must agree with both.
//! Only `src/**/*.ok` is checked; a package without `blade.toml` is installed
//! with a generated one, so the compiler finds where it belongs.
//!
//! Installation is all or nothing: the new `pkg/` is assembled next to the
//! old one and swapped in, then `blade.lock` records what was installed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use okkama_compiler::source::SourceFile;
use okkama_compiler::syntax::{self, ParseOptions, ast};
use sha2::{Digest, Sha256};

use crate::lock::{LOCK, Lock, Locked};
use crate::manifest::{self, Dependency, MANIFEST, Manifest, PKG};
use crate::version::{Requirement, Version};

/// Where a package comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Git(String),
    /// A local directory: `dir` canonical, to read it; `spelled` relative to
    /// the project's root with `/` separators, as `blade.lock` records it, so
    /// a project moved or checked out elsewhere with its packages keeps its
    /// lock (#1040).
    Path {
        dir: PathBuf,
        spelled: String,
    },
}

impl Source {
    /// `git+<url>` / `path+<dir>`: the source as `blade.lock` records it.
    pub fn id(&self) -> String {
        match self {
            Source::Git(url) => format!("git+{url}"),
            Source::Path { spelled, .. } => format!("path+{spelled}"),
        }
    }

    /// The git source `blade.lock` records as `id`, if it is one git may be
    /// given (#346).
    fn git_of_id(id: &str) -> Option<Source> {
        let url = id.strip_prefix("git+")?;
        check_git_url(url).ok()?;
        Some(Source::Git(url.to_string()))
    }

    /// The source of dependency `name` declared in a manifest located in
    /// `base` (`None` — a git checkout, where local paths mean nothing), for
    /// the project whose canonical root is `project`.
    fn of(
        name: &str,
        dependency: &Dependency,
        base: Option<&Path>,
        project: &Path,
    ) -> Result<Source, String> {
        match (&dependency.git, &dependency.path) {
            (Some(url), None) => {
                check_git_url(url).map_err(|error| format!("dependency \"{name}\": {error}"))?;
                Ok(Source::Git(url.clone()))
            }
            (None, Some(path)) => {
                let Some(base) = base else {
                    return Err(format!(
                        "dependency \"{name}\" of a git package uses a local path \"{path}\""
                    ));
                };
                let dir = base.join(path);
                let dir = std::fs::canonicalize(&dir).map_err(|error| {
                    format!("dependency \"{name}\": {}: {error}", dir.display())
                })?;
                Ok(Source::Path {
                    spelled: relative(&dir, project),
                    dir,
                })
            }
            (Some(_), Some(_)) => Err(format!(
                "dependency \"{name}\" has both git and path; use one"
            )),
            (None, None) => Err(format!(
                "dependency \"{name}\" has no source: add git = \"…\" or path = \"…\""
            )),
        }
    }
}

/// `dir` relative to `root`, both canonical, with `/` separators (`../util`,
/// `vendor/json`, `.`); a `dir` on another root (a Windows drive) stays absolute.
fn relative(dir: &Path, root: &Path) -> String {
    let (dir, root): (Vec<_>, Vec<_>) = (dir.components().collect(), root.components().collect());
    let common = dir.iter().zip(&root).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return dir.iter().collect::<PathBuf>().display().to_string();
    }
    let parts: Vec<String> = std::iter::repeat_n("..".to_string(), root.len() - common)
        .chain(
            dir[common..]
                .iter()
                .map(|part| part.as_os_str().to_string_lossy().into_owned()),
        )
        .collect();
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// Which locked versions an install may change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unlock {
    /// Keep every locked version that still satisfies the manifests.
    Nothing,
    /// `blade update`: resolve again without the locked versions.
    All,
    /// `blade update web`: only these packages.
    Packages(BTreeSet<String>),
}

impl Unlock {
    fn allows(&self, name: &str) -> bool {
        match self {
            Unlock::Nothing => false,
            Unlock::All => true,
            Unlock::Packages(names) => names.contains(name),
        }
    }
}

/// What an install changed, line by line: `+ web 12.3.1`, `~ web 12.3.0 -> 12.3.1`, `- json 1.0.0`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<String>,
}

/// Install the dependencies of the project at `root`.
pub fn install(root: &Path, unlock: &Unlock) -> Result<Report, String> {
    let _busy = Busy::take(root)?;
    install_busy(root, unlock)
}

/// `install` while this blade holds the project.
fn install_busy(root: &Path, unlock: &Unlock) -> Result<Report, String> {
    recover(root)?;
    let manifest = Manifest::read(root)?;
    let lock = Lock::read(root)?;
    let mut work = Work::new()?;
    let chosen = resolve(root, &manifest, &lock, unlock, &mut work)?;
    let new_lock = Lock {
        packages: chosen
            .iter()
            .map(|(name, package)| (name.clone(), package.locked()))
            .collect(),
    };
    let native = crate::native::consent(&manifest, &new_lock)?;
    let mut report = report(root, &installed_lock(root, &lock)?, &lock, &new_lock);
    report.lines.extend(native);
    commit(root, &chosen, &lock, &new_lock, false, &mut work)?;
    Ok(report)
}

/// `blade sync` (#349): install exactly what `blade.lock` records.
///
/// A package already in `pkg/` with its locked checksum stays as it is, so a
/// project whose `pkg/` matches the lock syncs without the network. Any other
/// is fetched by its locked commit, whatever its tags say now, and must have
/// its locked checksum; a local `path` package is copied again. Packages the
/// lock does not have leave `pkg/`. Without `blade.lock` this is the first
/// install: resolve, install, write the lock.
///
/// A lock that does not match the manifests changes nothing: the error says
/// what disagrees and what to run. A sync never picks a version.
pub fn sync(root: &Path) -> Result<Report, String> {
    let _busy = Busy::take(root)?;
    recover(root)?;
    if !root.join(LOCK).exists() {
        return install_busy(root, &Unlock::Nothing);
    }
    let manifest = Manifest::read(root)?;
    let lock = Lock::read(root)?;
    let project = canonical(root)?;
    let roots = wants_of(&manifest, Some(root), &project, MANIFEST)?;

    // What the lock reaches from the project by its own lists: no network.
    let mut lines = Vec::new();
    disagreements(&roots, &lock, &mut lines);
    let mut reached = BTreeSet::new();
    let mut queue: Vec<&String> = roots.iter().map(|want| &want.name).collect();
    while let Some(name) = queue.pop() {
        if let Some(locked) = lock.packages.get(name)
            && reached.insert(name.clone())
        {
            queue.extend(&locked.dependencies);
        }
    }
    unrequired(&lock, &reached, &mut lines);
    if !lines.is_empty() {
        return Err(disagree(&lines));
    }

    // The locked version of each package, through the manifests it has.
    let mut work = Work::new()?;
    let mut kept: BTreeMap<String, Package> = BTreeMap::new();
    let mut fetched: BTreeMap<String, Package> = BTreeMap::new();
    let top = manifest.name.as_deref().unwrap_or("the project");
    let mut ways: BTreeMap<String, String> = roots.iter().map(|want| (want.name.clone(), top.to_string())).collect();
    let mut queue = roots;
    while let Some(want) = queue.pop() {
        let name = want.name.clone();
        let way = ways[&name].clone();
        if kept.contains_key(&name) || fetched.contains_key(&name) {
            continue;
        }
        // A requirement the lock does not meet already has its line.
        let Some(locked) = lock.packages.get(&name) else {
            continue;
        };
        if locked.source != want.source.id() || !want.requirement.matches(&locked.version) {
            continue;
        }
        let package = match &want.source {
            Source::Path { .. } => {
                // A local package is live: its files may change, its version
                // may not.
                let version = work.versions(&want.source)?.into_keys().next();
                if version != Some(locked.version) {
                    lines.push(format!(
                        "{name}: {} is version {}, {LOCK} has {} — run `blade update {name}`",
                        want.source.id(),
                        version.map_or("none".to_string(), |version| version.to_string()),
                        locked.version
                    ));
                    continue;
                }
                work.fetch_locked(&name, &want.source, locked).map_err(|error| on_the_way(&error, &way, &name))?
            }
            Source::Git(_)
                if installed_matches(root, &name, &lock, &locked.checksum)? == Some(true) =>
            {
                let dir = root.join(PKG).join(&name);
                let manifest = Manifest::read_package(&dir)?;
                Package {
                    version: locked.version,
                    source: want.source.clone(),
                    commit: locked.commit.clone(),
                    dir,
                    manifest,
                    checksum: locked.checksum.clone(),
                }
            }
            Source::Git(_) => {
                work.fetch_locked(&name, &want.source, locked).map_err(|error| on_the_way(&error, &way, &name))?
            }
        };
        let by = format!("{name} {}", locked.version);
        let wants = wants_of(&package.manifest, package.base(), &project, &by)?;
        disagreements(&wants, &lock, &mut lines);
        for want in &wants {
            ways.entry(want.name.clone()).or_insert_with(|| format!("{way} → {by}"));
        }
        queue.extend(wants);
        if installed_matches(root, &name, &lock, &package.checksum)? == Some(true) {
            kept.insert(name, package);
        } else {
            fetched.insert(name, package);
        }
    }
    // A walk stopped at a disagreement did not reach everything below it, so
    // only a complete walk tells what is no longer required (#1040).
    if lines.is_empty() {
        let names: BTreeSet<String> = kept.keys().chain(fetched.keys()).cloned().collect();
        unrequired(&lock, &names, &mut lines);
    }
    if !lines.is_empty() {
        return Err(disagree(&lines));
    }

    let chosen: BTreeMap<String, Package> = kept.into_iter().chain(fetched).collect();
    let new_lock = Lock {
        packages: chosen
            .iter()
            .map(|(name, package)| (name.clone(), package.locked()))
            .collect(),
    };
    let native = crate::native::consent(&manifest, &new_lock)?;
    let mut report = report(root, &installed_lock(root, &lock)?, &lock, &new_lock);
    report.lines.extend(native);
    commit(root, &chosen, &lock, &new_lock, true, &mut work)?;
    Ok(report)
}

/// Requirements that the lock does not meet, one line each.
fn disagreements(wants: &[Want], lock: &Lock, lines: &mut Vec<String>) {
    for want in wants {
        let source = Some(want.source.id());
        add_line(lines, disagreement(&want.name, &want.by, source, &want.requirement, lock));
    }
}

/// What the lock has against `by` wanting `name`; `None`: nothing. A `source` that is not known is not compared.
fn disagreement(
    name: &str,
    by: &str,
    source: Option<String>,
    requirement: &Requirement,
    lock: &Lock,
) -> Option<String> {
    let min = requirement.min();
    let locked = lock.packages.get(name);
    let line = match (locked, source) {
        (None, _) => format!("{name}: {by} wants ≥ {min}, {LOCK} has none"),
        (Some(locked), Some(source)) if locked.source != source => {
            format!("{name}: {by} wants it from {source}, {LOCK} has {}", locked.source)
        }
        (Some(locked), _) if !requirement.matches(&locked.version) => {
            format!("{name}: {by} wants ≥ {min}, {LOCK} has {}", locked.version)
        }
        (Some(_), _) => return None,
    };
    Some(format!("{line} — run `blade update {name}`"))
}

fn add_line(lines: &mut Vec<String>, line: Option<String>) {
    lines.extend(line.filter(|line| !lines.contains(line)));
}

/// Whether what is installed is what the manifests ask for, before anything is made of it (#1949): every package
/// that the dependencies `names` of the project lead to (all of the project's with `None`) is in `blade.lock` in a
/// version they accept, and in `pkg/` in the version `blade.lock` has. Only reads the project: nothing is fetched,
/// resolved or written. A package that nothing asks for any more changes no build, so it is left to `blade sync`.
pub fn check_installed(root: &Path, names: Option<&[String]>) -> Result<(), String> {
    settled(root)?;
    let manifest = Manifest::read(root)?;
    let needed = |name: &String| names.is_none_or(|names| names.contains(name));
    let lock = Lock::read(root)?;
    if !root.join(LOCK).exists()
        && let Some(name) = manifest.dependencies.keys().find(|name| needed(name))
    {
        return Err(format!("dependency \"{name}\" is not installed (there is no {LOCK}); run `blade sync`"));
    }
    let project = canonical(root)?;
    let installed = installed_lock(root, &lock)?;
    let (mut stale, mut absent) = (Vec::new(), Vec::new());
    let mut seen = BTreeSet::new();
    // Whose manifest, the directory its local paths start from, and its name in messages.
    let mut queue = vec![(manifest, Some(project.clone()), MANIFEST.to_string())];
    while let Some((declaring, base, by)) = queue.pop() {
        let whole = by != MANIFEST;
        for (name, dependency) in declaring.dependencies.iter().filter(|(name, _)| whole || needed(name)) {
            let requirement = requirement_of(name, dependency, &by)?;
            // A project that carries its pkg/ builds without the local directories its packages came from.
            let gone = dependency.path.as_ref().zip(base.as_ref()).is_some_and(|(path, base)| !base.join(path).exists());
            let source = if gone {
                None
            } else {
                let source = Source::of(name, dependency, base.as_deref(), &project);
                Some(source.map_err(|error| format!("{by}: {error}"))?.id())
            };
            let line = disagreement(name, &by, source, &requirement, &lock);
            let Some(locked) = lock.packages.get(name).filter(|_| line.is_none()) else {
                add_line(&mut stale, line);
                continue;
            };
            if !seen.insert(name.clone()) {
                continue;
            }
            let dir = root.join(PKG).join(name);
            if !dir.is_dir() {
                absent.push(format!("{name}: {by} wants it, {PKG}/{name} is missing — run `blade sync`"));
                continue;
            }
            let own = Manifest::read_package(&dir)?;
            if let Some(other) = other_version(root, name, locked, &installed, &own, &lock)? {
                absent.push(format!("{name}: {PKG}/{name} is {other}, {LOCK} has {} — run `blade sync`", locked.version));
                continue;
            }
            let base = locked.source.strip_prefix("path+").map(|spelled| project.join(spelled));
            queue.push((own, base, format!("{name} {}", locked.version)));
        }
    }
    if !stale.is_empty() {
        return Err(disagree(&stale));
    }
    if !absent.is_empty() {
        return Err(format!("{PKG}/ does not match {LOCK}:\n  {}", absent.join("\n  ")));
    }
    Ok(())
}

/// What `pkg/<name>` is when it is not what `locked` says: its version by Blade's record of what it installed
/// (`installed`), or by its manifest. Files that have the locked checksum are right whatever the record says.
fn other_version(
    root: &Path,
    name: &str,
    locked: &Locked,
    installed: &Lock,
    own: &Manifest,
    lock: &Lock,
) -> Result<Option<String>, String> {
    let recorded = installed.packages.get(name);
    let same = recorded.is_some_and(|recorded| {
        (recorded.version, &recorded.source, &recorded.commit, &recorded.checksum)
            == (locked.version, &locked.source, &locked.commit, &locked.checksum)
    });
    let declared = own.version.as_deref().and_then(Version::parse);
    if same && declared.is_none_or(|version| version == locked.version)
        || installed_matches(root, name, lock, &locked.checksum)? == Some(true)
    {
        return Ok(None);
    }
    let version = if same { declared } else { recorded.map(|recorded| recorded.version).or(declared) };
    Ok(Some(match version {
        Some(version) if version != locked.version => version.to_string(),
        _ => "another copy".to_string(),
    }))
}

/// The packages in `pkg/` whose files are not those Blade installed, each with the first file that differs (#1950).
/// Builds use them as they are: a change tried out in `pkg/` is work, and Blade neither loses nor hides it.
pub fn changed(root: &Path) -> Result<Vec<String>, String> {
    let lock = Lock::read(root)?;
    let installed = installed_lock(root, &lock)?;
    let drifted = |name: &String, locked: &Locked| -> Result<Option<String>, String> {
        if locked.checksum.is_empty() || installed_matches(root, name, &installed, &locked.checksum)? != Some(false) {
            return Ok(None);
        }
        let detail = Files::read(root)?.difference(root, name, &installed)?;
        Ok(Some(detail.map_or_else(|| format!("{PKG}/{name}"), |detail| format!("{PKG}/{name} ({detail})"))))
    };
    // Every file of pkg/ is read, before every build: as many packages at a time as there are processors.
    let packages: Vec<_> = installed.packages.iter().collect();
    let (next, found) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(BTreeMap::new()));
    let look = || {
        while let Some((name, locked)) = packages.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let answer = drifted(name, locked);
            found.lock().expect("changed packages").insert(*name, answer);
        }
    };
    let workers = std::thread::available_parallelism().map_or(1, usize::from).min(packages.len());
    std::thread::scope(|scope| {
        for _ in 1..workers {
            scope.spawn(look);
        }
        look();
    });
    let found = found.into_inner().expect("changed packages");
    found.into_values().filter_map(Result::transpose).collect()
}

/// The packages from directories that have changed since they were installed, as `../util (src/util.ok was changed) is not
/// what pkg/util was made from` (#1955). A directory that is not there says nothing: the project has its copy.
pub fn outdated(root: &Path) -> Result<Vec<String>, String> {
    let installed = installed_lock(root, &Lock::read(root)?)?;
    let paths: Vec<_> = installed.packages.iter()
        .filter_map(|(name, locked)| Some((name, locked.source.strip_prefix("path+")?))).collect();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut record = Files::read(root)?;
    let mut found = Vec::new();
    for (name, spelled) in paths {
        let dir = root.join(spelled);
        if !dir.is_dir() {
            continue;
        }
        // The manifest of a package that has none is Blade's.
        if !dir.join(MANIFEST).exists()
            && let Some(files) = record.0.get_mut(name)
        {
            files.remove(MANIFEST);
        }
        let now = package_files(&dir, &made_by_tools(&dir))?;
        if let Some(detail) = record.difference_of(name, &dir, now)? {
            found.push(format!("{spelled} ({detail}) is not what {PKG}/{name} was made from"));
        }
    }
    Ok(found)
}

/// `blade sync --check` (#1957): whether the project has its packages as `blade sync` would leave them, for CI and for a project that
/// carries its `pkg/`. What a build stops at is an error here, and so is what a build only tells or leaves to `blade sync`: files
/// that are not those of `blade.lock`, a directory that has changed since, entries that nothing asks for. Nothing is written,
/// fetched, generated or run.
pub fn verify(root: &Path) -> Result<(), String> {
    check_installed(root, None)?;
    let manifest = Manifest::read(root)?;
    let lock = Lock::read(root)?;
    crate::native::consent(&manifest, &lock)?;
    let mut lines = Vec::new();
    let mut required = BTreeSet::new();
    let mut queue: Vec<String> = manifest.dependencies.keys().cloned().collect();
    while let Some(name) = queue.pop() {
        if required.insert(name.clone()) {
            queue.extend(Manifest::read_package(&root.join(PKG).join(&name))?.dependencies.into_keys());
        }
    }
    unrequired(&lock, &required, &mut lines);
    if !lines.is_empty() {
        return Err(disagree(&lines));
    }
    // Against the lock and not against Blade's record in pkg/: the lock is what a reviewer sees.
    let record = Files::read(root)?;
    for (name, locked) in &lock.packages {
        if installed_matches(root, name, &lock, &locked.checksum)? != Some(true) {
            let detail = record.difference(root, name, &lock)?.map(|detail| format!(" ({detail})")).unwrap_or_default();
            lines.push(format!("{name}: the files of {PKG}/{name} are not those {LOCK} has{detail}"));
        }
    }
    lines.extend(unknown_entries(root, &lock)?.iter().map(|entry| format!("{PKG}/{entry} is not in {LOCK}")));
    lines.extend(outdated(root)?.iter().map(|package| format!("{package} — run `blade sync`")));
    if lines.is_empty() { Ok(()) } else { Err(format!("{PKG}/ does not match {LOCK}:\n  {}", lines.join("\n  "))) }
}

/// `blade outdated` (#1963): the releases of the installed packages that are newer than what is installed, one line a package, and
/// the sources that did not answer. Only asks the repositories for their tags. A package from a directory has the one version it has.
pub fn newer(root: &Path) -> Result<(Vec<String>, Vec<String>), String> {
    check_installed(root, None)?;
    let lock = Lock::read(root)?;
    let packages: Vec<_> = lock.packages.iter().filter_map(|(name, locked)| Some((name, locked.version, locked.source.strip_prefix("git+")?))).collect();
    let (next, found) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(BTreeMap::new()));
    let ask = || {
        while let Some((name, version, url)) = packages.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            let tags = check_git_url(url).and_then(|()| remote_tags(url));
            found.lock().expect("newer versions").insert(*name, (*version, tags));
        }
    };
    // Waiting for a server, not work: a few at a time whatever the processors are.
    std::thread::scope(|scope| (0..packages.len().min(8)).for_each(|_| drop(scope.spawn(ask))));
    let (mut lines, mut silent) = (Vec::new(), Vec::new());
    for (name, (version, tags)) in found.into_inner().expect("newer versions") {
        match tags {
            Err(error) => silent.push(format!("{name}: {error}")),
            Ok(tags) => {
                let same = tags.keys().filter(|tag| tag.major == version.major && **tag > version).max();
                let other = tags.keys().filter(|tag| tag.major > version.major).max();
                let newer: Vec<String> = same.map(Version::to_string).into_iter().chain(other.map(|tag| format!("{tag} (another major)"))).collect();
                if !newer.is_empty() {
                    lines.push(format!("{name} {version} → {}", newer.join(", ")));
                }
            }
        }
    }
    Ok((lines, silent))
}

/// Locked packages that nothing requires any more.
fn unrequired(lock: &Lock, required: &BTreeSet<String>, lines: &mut Vec<String>) {
    for name in lock
        .packages
        .keys()
        .filter(|name| !required.contains(*name))
    {
        let line = format!("{name}: no longer required — run `blade update`");
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
}

fn disagree(lines: &[String]) -> String {
    format!(
        "{LOCK} does not match {MANIFEST}:\n  {}",
        lines.join("\n  ")
    )
}

/// `blade remove NAME`: drop the dependency from `blade.toml` (`[dependencies]` and every app's own table, #1466),
/// then install.
/// A failure leaves `blade.toml` as it was.
pub fn remove(root: &Path, name: &str) -> Result<Report, String> {
    let _busy = Busy::take(root)?;
    let file = root.join(MANIFEST);
    let before = std::fs::read(&file).map_err(io(&file))?;
    if !manifest::remove_dependency(root, name)? {
        return Err(format!("\"{name}\" is not a dependency in {MANIFEST}"));
    }
    install_busy(root, &Unlock::Nothing).inspect_err(|_| {
        let _ = std::fs::write(&file, &before);
    })
}

/// `blade add NAME GIT [MIN]` (#351): declare `NAME = { git = GIT, version =
/// MIN }` in the project's `[dependencies]`, then install it with every other
/// package where it is. Without `MIN` the minimum is the newest `vX.Y.Z` tag
/// of `GIT`, so a new dependency starts current and the manifest says so.
/// Adding a name declared from the same URL moves its minimum, up or down,
/// where it is declared (an app's own table included, #1466); from another
/// source it is an error. A failure leaves `blade.toml` as it
/// was.
pub fn add(root: &Path, name: &str, git: &str, min: Option<&str>) -> Result<Report, String> {
    manifest::check_package_name(name)?;
    check_git_url(git)?;
    let source = Source::Git(git.to_string());
    let min = match min {
        Some(min) => Requirement::parse(min)?.min(),
        None => Work::new()?
            .versions(&source)?
            .into_keys()
            .next_back()
            .ok_or_else(|| format!("{} has no versions (no vX.Y.Z tags)", source.id()))?,
    };
    let _busy = Busy::take(root)?;
    if let Some(declared) = Manifest::read(root)?.dependencies.get(name)
        && declared.git.as_deref() != Some(git)
    {
        let from = declared
            .git
            .as_deref()
            .or(declared.path.as_deref())
            .unwrap_or("nowhere");
        return Err(format!(
            "\"{name}\" is already a dependency, from {from}; `blade remove {name}` first to take it from {git}"
        ));
    }
    let dependency = Dependency {
        version: Some(min.to_string()),
        git: Some(git.to_string()),
        path: None,
    };
    let file = root.join(MANIFEST);
    let before = std::fs::read(&file).map_err(io(&file))?;
    manifest::add_dependency(root, name, &dependency)?;
    install_busy(root, &Unlock::Packages(BTreeSet::from([name.to_string()]))).inspect_err(|_| {
        let _ = std::fs::write(&file, &before);
    })
}

/// `blade update [NAME...]`: resolve again without the locked versions of
/// `names`, the others staying where they are unless the new requirements
/// force them up; without names, nothing stays.
pub fn update(root: &Path, names: &[String]) -> Result<Report, String> {
    let _busy = Busy::take(root)?;
    let unlock = if names.is_empty() {
        Unlock::All
    } else {
        let (manifest, lock) = (Manifest::read(root)?, Lock::read(root)?);
        if let Some(name) = names.iter().find(|name| {
            !lock.packages.contains_key(*name) && !manifest.dependencies.contains_key(*name)
        }) {
            return Err(format!("\"{name}\" is not a dependency of this project"));
        }
        Unlock::Packages(names.iter().cloned().collect())
    };
    install_busy(root, &unlock)
}

/// A git source as git will see it (#346): never an option, never a
/// transport helper (`ext::…`), no control characters. Which transports git
/// may use is also fixed in `git`.
fn check_git_url(url: &str) -> Result<(), String> {
    let helper = url
        .split_once("::")
        .is_some_and(|(transport, _)| !transport.contains('/'));
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_control) || helper {
        return Err(format!(
            "invalid git source {url:?}: use an https://, ssh://, git:// or file:// URL, user@host:path, or a local path"
        ));
    }
    Ok(())
}

fn list<'a>(versions: impl Iterator<Item = &'a Version>) -> String {
    let all: Vec<String> = versions.map(Version::to_string).collect();
    if all.is_empty() {
        "none".to_string()
    } else {
        all.join(", ")
    }
}

// ----- разрешение версий -----

/// A fetched package version.
#[derive(Clone, Debug)]
struct Package {
    version: Version,
    source: Source,
    commit: Option<String>,
    /// Checked files, ready to be copied into `pkg/<name>`.
    dir: PathBuf,
    manifest: Manifest,
    checksum: String,
}

impl Package {
    fn locked(&self) -> Locked {
        Locked {
            version: self.version,
            source: self.source.id(),
            commit: self.commit.clone(),
            checksum: self.checksum.clone(),
            dependencies: self.manifest.dependencies.keys().cloned().collect(),
            native: self.manifest.native.is_some(),
        }
    }

    /// The directory its path dependencies are relative to.
    fn base(&self) -> Option<&Path> {
        match &self.source {
            Source::Path { dir, .. } => Some(dir),
            Source::Git(_) => None,
        }
    }
}

/// A requirement as resolution meets it: the package, where it comes from,
/// its minimum, and the chain of package versions that asked for it.
#[derive(Clone)]
struct Want {
    name: String,
    source: Source,
    requirement: Requirement,
    by: String,
}

/// The requirements a manifest declares, for the project at the canonical
/// `project`; `by` names its chain.
fn wants_of(
    declaring: &Manifest,
    base: Option<&Path>,
    project: &Path,
    by: &str,
) -> Result<Vec<Want>, String> {
    declaring
        .dependencies
        .iter()
        .map(|(name, dependency)| {
            let requirement = requirement_of(name, dependency, by)?;
            let source = Source::of(name, dependency, base, project).map_err(|error| format!("{by}: {error}"))?;
            Ok(Want { name: name.clone(), source, requirement, by: by.to_string() })
        })
        .collect()
}

/// The lowest available version of `min`'s major that is at least `min`.
fn lowest(available: &BTreeMap<Version, Option<String>>, min: Version) -> Option<Version> {
    available
        .keys()
        .copied()
        .find(|version| version.major == min.major && *version >= min)
}

/// The minimum that `by` declares of its dependency `name`.
pub(crate) fn requirement_of(name: &str, dependency: &Dependency, by: &str) -> Result<Requirement, String> {
    let version = dependency.version.as_deref().ok_or_else(|| {
        format!("dependency \"{name}\" of {by} has no version: add version = \"MAJOR.MINOR.PATCH\", the lowest that works")
    })?;
    Requirement::parse(version).map_err(|error| format!("dependency \"{name}\" of {by}: {error}"))
}

/// `lowest`, or the error that no version of `name` meets the minimum `by` wants.
fn met(
    available: &BTreeMap<Version, Option<String>>,
    min: Version,
    name: &str,
    by: &str,
) -> Result<Version, String> {
    lowest(available, min).ok_or_else(|| {
        format!(
            "no version of \"{name}\" is ≥ {min} within major {}: wanted by {by}; available: {}",
            min.major,
            list(available.keys())
        )
    })
}

/// A package, its source and the major a requirement is in.
type Key = (String, String, u64);

fn key_of(want: &Want) -> Key {
    (
        want.name.clone(),
        want.source.id(),
        want.requirement.min().major,
    )
}

/// Minimum version selection (#347): one version per package, the lowest
/// that meets every minimum, in two passes that end on any input.
///
/// Pass 1 walks the requirement graph: from the project, every requirement
/// leads to the lowest version that meets that requirement, whose manifest
/// gives more. It keeps, per package, source and major, the largest minimum
/// seen that some version meets: one that none meets leads nowhere and raises
/// nothing (#1948). Every requirement is followed, not only the largest, so
/// what is visited does not depend on the order of the manifests. Versions
/// are finite and none is expanded twice, so the pass ends on any input,
/// cycles included; the second expands one version per package. A locked
/// version of a package that is not being updated counts as one more minimum,
/// whether or not it is still there to be had.
///
/// Pass 2 walks again from the project, through the selected versions only
/// (the lowest that meets the largest minimum). The packages it reaches are
/// installed. A package reached with two majors or two sources is a
/// conflict, reported with both chains. A version that pass 1 visited but
/// pass 2 does not select (a superseded one) never causes an error: a bad
/// package or a minimum no version meets matters only on the way pass 2
/// takes, and every requirement there is looked at. A minimum of a superseded
/// version that can be met stays raised (#347): the answer is then the same
/// whatever the order, and never lower than a selected version needs.
fn resolve(
    root: &Path,
    manifest: &Manifest,
    lock: &Lock,
    unlock: &Unlock,
    work: &mut Work,
) -> Result<BTreeMap<String, Package>, String> {
    let project = manifest
        .name
        .clone()
        .unwrap_or_else(|| "the project".to_string());
    let base = canonical(root)?;
    let roots = wants_of(manifest, Some(root), &base, &project)?;

    // Pass 1.
    let mut mins: BTreeMap<Key, (Version, String)> = BTreeMap::new();
    let mut nodes: BTreeMap<(String, String, Version), Result<Package, String>> = BTreeMap::new();
    let mut queue = roots.clone();
    while let Some(want) = queue.pop() {
        let key = key_of(&want);
        let mut minimums = vec![(want.requirement.min(), want.by.clone())];
        if !mins.contains_key(&key) {
            minimums.extend(floor(lock, unlock, &want).map(|locked| (locked, LOCK.to_string())));
        }
        // An unreachable source matters only if pass 2 goes there.
        let Ok(available) = work.versions(&want.source) else {
            continue;
        };
        for (min, by) in minimums {
            let found = lowest(&available, min);
            if found.is_some() || by == LOCK {
                let largest = mins.entry(key.clone()).or_insert((min, by.clone()));
                if largest.0 < min {
                    *largest = (min, by);
                }
            }
            let Some(version) = found else {
                continue;
            };
            let node = (want.name.clone(), want.source.id(), version);
            if nodes.contains_key(&node) {
                continue;
            }
            let fetched = fetch_checked(root, work, &want, version, lock, unlock);
            if let Ok(package) = &fetched {
                let by = format!("{} → {} {version}", want.by, want.name);
                // Pass 2 reports what is wrong with them, if it goes there.
                queue.extend(wants_of(&package.manifest, package.base(), &base, &by).unwrap_or_default());
            }
            nodes.insert(node, fetched);
        }
    }

    // Pass 2.
    let mut chosen: BTreeMap<String, (Want, Package)> = BTreeMap::new();
    let mut queue = roots;
    while let Some(want) = queue.pop() {
        let key = key_of(&want);
        if let Some((first, _)) = chosen.get(&want.name) {
            if first.source != want.source {
                return Err(format!(
                    "\"{}\" comes from two sources:\n  {} → {} ({})\n  {} → {} ({})",
                    want.name,
                    first.by,
                    want.name,
                    first.source.id(),
                    want.by,
                    want.name,
                    want.source.id()
                ));
            }
            if first.requirement.min().major != want.requirement.min().major {
                return Err(format!(
                    "no single major of \"{}\":\n  {} → {} {}\n  {} → {} {}",
                    want.name,
                    first.by,
                    want.name,
                    first.requirement,
                    want.by,
                    want.name,
                    want.requirement
                ));
            }
            let available = work.versions(&want.source)?;
            met(&available, want.requirement.min(), &want.name, &want.by)?;
            continue;
        }
        let available = work.versions(&want.source)?;
        met(&available, want.requirement.min(), &want.name, &want.by)?;
        let (min, by) = &mins[&key];
        let version = met(&available, *min, &want.name, by)?;
        let package = nodes
            .get(&(want.name.clone(), want.source.id(), version))
            .cloned()
            .unwrap_or_else(|| fetch_checked(root, work, &want, version, lock, unlock))
            .map_err(|error| on_the_way(&error, &want.by, &want.name))?;
        let by = format!("{} → {} {version}", want.by, want.name);
        queue.extend(wants_of(&package.manifest, package.base(), &base, &by)?);
        chosen.insert(want.name.clone(), (want, package));
    }
    Ok(chosen
        .into_iter()
        .map(|(name, (_, package))| (name, package))
        .collect())
}

/// `error` of the package `name`, and how the project `by` came to it when that was through another package (#1958).
fn on_the_way(error: &str, by: &str, name: &str) -> String {
    if by.contains(" → ") { format!("{error}\n  {by} → {name}") } else { error.to_string() }
}

/// The locked version of a package that is not being updated, when it is
/// from the same source and major and meets the requirement: it stays.
fn floor(lock: &Lock, unlock: &Unlock, want: &Want) -> Option<Version> {
    let min = want.requirement.min();
    lock.packages
        .get(&want.name)
        .filter(|locked| locked.source == want.source.id() && !unlock.allows(&want.name))
        .map(|locked| locked.version)
        .filter(|version| version.major == min.major && *version >= min)
}

/// Fetch a version and check that it is the package the requirement names;
/// a version `blade.lock` records is checked against its commit and files.
fn fetch_checked(
    root: &Path,
    work: &mut Work,
    want: &Want,
    version: Version,
    lock: &Lock,
    unlock: &Unlock,
) -> Result<Package, String> {
    if let Some(kept) = installed_as_tagged(root, work, want, version, lock)? {
        return Ok(kept);
    }
    // `blade update` rewrites the lock entry instead of checking against it.
    let expected = lock.packages.get(&want.name).filter(|locked| {
        locked.source == want.source.id() && locked.version == version && !unlock.allows(&want.name)
    });
    work.fetch(&want.name, &want.source, &version, expected)
}

/// The package in `pkg/`, when it is the commit that the tag of `version` names now and its files are those of the lock (#1966): a
/// clone would bring the same bytes, and cloning is nearly all the time of an install.
fn installed_as_tagged(root: &Path, work: &mut Work, want: &Want, version: Version, lock: &Lock) -> Result<Option<Package>, String> {
    let Some(locked) = lock.packages.get(&want.name).filter(|locked| locked.source == want.source.id() && locked.version == version) else {
        return Ok(None);
    };
    if !matches!(want.source, Source::Git(_)) || locked.commit.is_none() || work.versions(&want.source)?.get(&version) != Some(&locked.commit)
        || installed_matches(root, &want.name, lock, &locked.checksum)? != Some(true)
    {
        return Ok(None);
    }
    let dir = root.join(PKG).join(&want.name);
    let manifest = Manifest::read_package(&dir)?;
    Ok(Some(Package { version, source: want.source.clone(), commit: locked.commit.clone(), dir, manifest, checksum: locked.checksum.clone() }))
}

// ----- загрузка -----

/// Scratch space of one install: clones and fetched package versions.
struct Work {
    dir: PathBuf,
    clones: HashMap<String, PathBuf>,
    tags: HashMap<String, BTreeMap<Version, String>>,
    fetched: HashMap<(String, String, Version), Package>,
    count: usize,
}

impl Work {
    fn new() -> Result<Work, String> {
        // Счётчик различает установки одного процесса, время — разные запуски.
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("blade-{}-{stamp}-{count}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        Ok(Work {
            dir,
            clones: HashMap::new(),
            tags: HashMap::new(),
            fetched: HashMap::new(),
            count: 0,
        })
    }

    /// Versions of a source; for git — with the commit of each tag.
    fn versions(&mut self, source: &Source) -> Result<BTreeMap<Version, Option<String>>, String> {
        match source {
            Source::Path { dir, .. } => {
                let manifest = Manifest::read(dir)?;
                let version = manifest
                    .version
                    .as_deref()
                    .and_then(Version::parse)
                    .ok_or_else(|| {
                        format!(
                            "{}: [module] version must be like 1.2.3",
                            dir.join(MANIFEST).display()
                        )
                    })?;
                Ok(BTreeMap::from([(version, None)]))
            }
            Source::Git(url) => {
                if !self.tags.contains_key(url) {
                    let tags = remote_tags(url)?;
                    self.tags.insert(url.clone(), tags);
                }
                Ok(self.tags[url]
                    .iter()
                    .map(|(version, commit)| (*version, Some(commit.clone())))
                    .collect())
            }
        }
    }

    /// Copy version `version` of package `name` from `source`, by its tag,
    /// into the scratch space and check it. `expected` — what `blade.lock`
    /// says this version is.
    fn fetch(
        &mut self,
        name: &str,
        source: &Source,
        version: &Version,
        expected: Option<&Locked>,
    ) -> Result<Package, String> {
        let commit = match source {
            Source::Path { .. } => None,
            Source::Git(url) => {
                let commit = self.versions(source)?[version].clone().unwrap_or_default();
                if let Some(locked) = expected.and_then(|locked| locked.commit.as_ref())
                    && *locked != commit
                {
                    return Err(format!(
                        "tag v{version} of {url} now points at {commit}, but {LOCK} has {locked}; \
                             the tag was moved — check the package, then run `blade update`"
                    ));
                }
                Some(commit)
            }
        };
        self.build(name, source, version, commit, expected)
    }

    /// The version `blade.lock` records, by its commit and never by its tag
    /// (#349): no tags are listed, and the files must have the locked
    /// checksum.
    fn fetch_locked(
        &mut self,
        name: &str,
        source: &Source,
        locked: &Locked,
    ) -> Result<Package, String> {
        let version = locked.version;
        let commit = match source {
            Source::Path { .. } => None,
            Source::Git(url) => {
                let commit = locked.commit.clone().unwrap_or_default();
                check_commit(&commit)
                    .map_err(|error| format!("{name} {version}: {LOCK}: {error}"))?;
                let clone = self.clone_of(url)?;
                let clone = path_str(&clone)?;
                let object = format!("{commit}^{{commit}}");
                let present = || git(&["-C", clone, "cat-file", "-e", &object]).is_ok();
                if !present() {
                    // A server may still give a commit that no ref reaches.
                    let _ = git(&["-C", clone, "fetch", "--quiet", "origin", &commit]);
                }
                if !present() {
                    return Err(format!(
                        "{name} {version}: the locked commit {commit} is not in {url} any more; \
                         run `blade update {name}` to choose a version again"
                    ));
                }
                Some(commit)
            }
        };
        self.build(name, source, &version, commit, Some(locked))
    }

    /// Copy a version of package `name` into the scratch space, from its
    /// directory or its git `commit`, and check it.
    fn build(
        &mut self,
        name: &str,
        source: &Source,
        version: &Version,
        commit: Option<String>,
        expected: Option<&Locked>,
    ) -> Result<Package, String> {
        let key = (name.to_string(), source.id(), *version);
        if let Some(package) = self.fetched.get(&key) {
            return Ok(package.clone());
        }
        // Every refusal names the package and its tag.
        let label = match source {
            Source::Git(_) => format!("{name} v{version} ({})", source.id()),
            Source::Path { .. } => format!("{name} {version} ({})", source.id()),
        };
        self.count += 1;
        let dir = self.dir.join(format!("package-{}", self.count));
        match source {
            Source::Path { dir: origin, .. } => {
                copy_package(origin, &dir, &made_by_tools(origin)).map_err(|error| format!("{label}: {error}"))?;
            }
            Source::Git(url) => {
                let commit = commit.as_deref().unwrap_or_default();
                check_commit(commit).map_err(|error| format!("{label}: {error}"))?;
                let clone = self.clone_of(url)?;
                git(&[
                    "-C",
                    path_str(&clone)?,
                    "checkout",
                    "--quiet",
                    "--force",
                    commit,
                ])?;
                copy_package(&clone, &dir, &|_| false).map_err(|error| format!("{label}: {error}"))?;
            }
        }
        let manifest = Manifest::read_package(&dir).map_err(|error| format!("{label}: {error}"))?;
        if let Some(declared) = &manifest.name
            && declared != name
        {
            return Err(format!(
                "{label}: {MANIFEST} declares [module] name \"{declared}\"; the name in [dependencies] must match"
            ));
        }
        if let Some(declared) = &manifest.version
            && Version::parse(declared) != Some(*version)
        {
            return Err(format!(
                "{label}: {MANIFEST} declares [module] version {declared}, but the tag is v{version}"
            ));
        }
        check_package(&dir, name).map_err(|error| format!("{label}: {error}"))?;
        // Without it the compiler would take the files for the project's.
        let generated = dir.join(MANIFEST);
        if !generated.exists() {
            std::fs::write(&generated, generated_manifest(name, version))
                .map_err(io(&generated))?;
        }
        let checksum = checksum(&dir)?;
        if let (Some(locked), Source::Git(_)) = (expected, source)
            && !locked.checksum.is_empty()
            && locked.checksum != checksum
        {
            return Err(format!(
                "{name} {version}: the files differ from {LOCK} ({checksum} != {})",
                locked.checksum
            ));
        }
        let package = Package {
            version: *version,
            source: source.clone(),
            commit,
            dir,
            manifest,
            checksum,
        };
        self.fetched.insert(key, package.clone());
        Ok(package)
    }

    fn clone_of(&mut self, url: &str) -> Result<PathBuf, String> {
        if let Some(clone) = self.clones.get(url) {
            return Ok(clone.clone());
        }
        let clone = self.dir.join(format!("clone-{}", self.clones.len() + 1));
        git(&[
            "clone",
            "--quiet",
            "--no-checkout",
            "--",
            url,
            path_str(&clone)?,
        ])?;
        self.clones.insert(url.to_string(), clone.clone());
        Ok(clone)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A commit id as `blade.lock` may hold it: hex, never an option for git.
fn check_commit(commit: &str) -> Result<(), String> {
    if commit.len() >= 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(format!("{commit:?} is not a commit id"))
    }
}

fn path_str(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not a UTF-8 path", path.display()))
}

fn git(args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        // The transports a package may come by (#346); `ext::` and the rest
        // could run commands.
        .env("GIT_ALLOW_PROTOCOL", "file:git:https:ssh")
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `vX.Y.Z` tags of a repository and their commits (annotated tags peeled).
fn remote_tags(url: &str) -> Result<BTreeMap<Version, String>, String> {
    let mut tags = BTreeMap::new();
    let mut peeled = BTreeMap::new();
    for line in git(&["ls-remote", "--tags", "--", url])?.lines() {
        let Some((commit, reference)) = line.split_once('\t') else {
            continue;
        };
        let Some(tag) = reference.strip_prefix("refs/tags/") else {
            continue;
        };
        let (tag, target) = match tag.strip_suffix("^{}") {
            Some(tag) => (tag, &mut peeled),
            None => (tag, &mut tags),
        };
        if !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        if tag.starts_with('v')
            && let Some(version) = Version::parse(tag)
        {
            target.insert(version, commit.to_string());
        }
    }
    tags.extend(peeled);
    Ok(tags)
}

// ----- проверка и копирование -----

/// The directory of a package's modules.
const SRC: &str = "src";

/// What a directory holds beside the package's own files, once it has been worked in (#1953). A commit has none of it, or has it
/// on purpose, so this is asked only of a package from a directory.
enum Made {
    /// A file or a directory of this path.
    At(String),
    /// Whatever is in this directory but for one entry, which belongs to the package.
    Inside(String, &'static str),
    /// A file that the system leaves in folders it shows.
    System,
}

impl Made {
    fn is(&self, path: &str) -> bool {
        match self {
            Made::At(made) => path == made,
            Made::Inside(dir, kept) => path
                .strip_prefix(dir.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
                .is_some_and(|rest| rest != *kept && !rest.starts_with(&format!("{kept}/"))),
            Made::System => os_file(path),
        }
    }
}

/// What Blade, Cargo and the system make in `dir`. The modules that the package's `[[generate]]` made stay: its users import them.
fn made_by_tools(dir: &Path) -> impl Fn(&str) -> bool + use<> {
    let target = match dir.join("target/generated").is_dir() {
        true => Made::Inside("target".into(), "generated"),
        false => Made::At("target".into()),
    };
    let mut made = vec![target, Made::At(LOCK.into()), Made::System];
    // A manifest that cannot be read is refused after the copy, with its message.
    if let Ok(Manifest { native: Some(native), .. }) = Manifest::read_package(dir) {
        made.push(Made::At(format!("{}/target", native.trim_end_matches('/'))));
    }
    move |path| made.iter().any(|made| made.is(path))
}

/// Copy the files of a package, apart from what `skip` says of a relative path.
fn copy_package(from: &Path, to: &Path, skip: &dyn Fn(&str) -> bool) -> Result<(), String> {
    copy_files(from, to, &package_files(from, skip)?)
}

/// The files of a package in `dir`: without `.git`, its own `pkg/`, blade's scratch directories and what `skip` says of a relative
/// path. Links are refused: a package is plain files.
fn package_files(dir: &Path, skip: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let mut found = files_but(dir, &|path| {
        path == PKG || path.starts_with("pkg.blade-") || path.rsplit('/').next() == Some(".git") || skip(path)
    })?;
    found.sort();
    Ok(found)
}

fn files_but(dir: &Path, skip: &dyn Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let (mut found, mut next) = (Vec::new(), vec![String::new()]);
    while let Some(inside) = next.pop() {
        let here = dir.join(&inside);
        for entry in std::fs::read_dir(&here).map_err(io(&here))? {
            let entry = entry.map_err(io(&here))?;
            let name = entry.file_name();
            let text = name.to_string_lossy();
            let path = if inside.is_empty() { text.into_owned() } else { format!("{inside}/{text}") };
            if skip(&path) {
                continue;
            }
            let kind = entry.file_type().map_err(io(&entry.path()))?;
            if kind.is_symlink() {
                return Err(format!(
                    "{} is a symbolic link; a package must contain plain files only",
                    entry.path().display()
                ));
            } else if kind.is_dir() {
                next.push(path);
            } else if kind.is_file() {
                found.push(path);
            }
        }
    }
    Ok(found)
}

fn copy_files(from: &Path, to: &Path, files: &[String]) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(io(to))?;
    for file in files {
        let (source, target) = (from.join(file), to.join(file));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io(parent))?;
        }
        std::fs::copy(&source, &target).map_err(io(&source))?;
    }
    Ok(())
}

/// Relative paths of the files of a tree, sorted, with `/` separators.
pub(crate) fn files(dir: &Path) -> Result<Vec<String>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
        let entries =
            std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("{}: {error}", dir.display()))?
                .path();
            if path.is_dir() {
                walk(root, &path, out)?;
            } else {
                let relative = path.strip_prefix(root).unwrap_or(&path);
                let parts: Vec<String> = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(parts.join("/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// The `blade.toml` installed with a package that has none: the same bytes
/// for the same name and version, since they are part of the checksum.
fn generated_manifest(name: &str, version: &Version) -> String {
    format!("[module]\nname = \"{name}\"\nversion = \"{version}\"\n")
}

/// The rules a package must follow to be installed. Only its modules in
/// `src/` are read; the rest (a licence, examples, tests) is copied as is.
fn check_package(dir: &Path, name: &str) -> Result<(), String> {
    let manifest = Manifest::read_package(dir)?;
    if let Some(path) = &manifest.native {
        crate::native::crate_dir(dir, path)?;
    }
    if !dir.join(SRC).is_dir() {
        return Err(format!(
            "no {SRC}/ directory; a package keeps its modules in {SRC}/"
        ));
    }
    let all = files(dir)?;
    // macOS и Windows не различают регистр: такие два файла станут одним.
    let mut folded: HashMap<String, &String> = HashMap::new();
    for file in &all {
        if let Some(other) = folded.insert(file.to_lowercase(), file) {
            return Err(format!("{other} and {file} differ only in letter case"));
        }
    }
    let modules = all
        .iter()
        .filter(|file| file.starts_with(&format!("{SRC}/")) && file.ends_with(".ok"));
    for file in modules {
        let text =
            std::fs::read_to_string(dir.join(file)).map_err(|error| format!("{file}: {error}"))?;
        let source =
            SourceFile::new(file.clone(), text).map_err(|error| format!("{file}: {error}"))?;
        let program = syntax::parse(&source, &ParseOptions::default())
            .map_err(|found| okkama_compiler::commands::Report::syntax(&found, &source).text.trim_end().to_string())?;
        let module: Vec<&str> = program
            .module
            .path
            .iter()
            .map(|part| part.text.as_str())
            .collect();
        let module = module.join("/");
        if let Some(version) = &program.module.version {
            return Err(format!(
                "{file} declares module version {}; a package's version is its tag",
                version.text()
            ));
        }
        if module != name && !module.starts_with(&format!("{name}/")) {
            return Err(format!(
                "{file} declares module \"{module}\"; modules of package \"{name}\" are named \"{name}\" or \"{name}/…\""
            ));
        }
        if manifest.native.is_none() && program.items.iter().any(|item| {
            matches!(
                item,
                ast::Item::NativeAction(_) | ast::Item::NativeObject(_)
            )
        }) {
            return Err(format!(
                "{file} declares a native; natives are provided by the Okkama runtime and cannot come from a package"
            ));
        }
    }
    Ok(())
}

fn checksum(dir: &Path) -> Result<String, String> {
    checksum_of(dir, &files(dir)?)
}

/// Does `pkg/<name>` as it is installed have `checksum`, without the
/// packages nested in it (`acme/web` in `acme`)? `None` when it is not
/// there. Files the operating system leaves in folders it shows do not
/// count (#353), unless the package has them itself.
fn installed_matches(
    root: &Path,
    name: &str,
    lock: &Lock,
    checksum: &str,
) -> Result<Option<bool>, String> {
    let dir = root.join(PKG).join(name);
    if !dir.is_dir() {
        return Ok(None);
    }
    let own = own_files(&dir, &nested_in(name, lock))?;
    if checksum_of(&dir, &own)? == checksum {
        return Ok(Some(true));
    }
    let without: Vec<String> = own.iter().filter(|file| !os_file(file)).cloned().collect();
    Ok(Some(
        without.len() != own.len() && checksum_of(&dir, &without)? == checksum,
    ))
}

/// The files of the package in `dir` apart from the packages `nested` in it.
fn own_files(dir: &Path, nested: &[String]) -> Result<Vec<String>, String> {
    let inside = |file: &String| nested.iter().any(|inner| file.starts_with(&format!("{inner}/")));
    Ok(files(dir)?.into_iter().filter(|file| !inside(file)).collect())
}

/// A file an operating system leaves in the folders it shows (#353):
/// Finder's `.DS_Store` and `._*`, Windows' `Thumbs.db` and `desktop.ini`.
fn os_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == ".DS_Store" || name.starts_with("._") || name == "Thumbs.db" || name == "desktop.ini"
}

/// The locked packages inside `pkg/<name>`, relative to it.
fn nested_in(name: &str, lock: &Lock) -> Vec<String> {
    let prefix = format!("{name}/");
    lock.packages
        .keys()
        .filter_map(|other| other.strip_prefix(&prefix).map(str::to_string))
        .collect()
}

/// `sha256:` of `files` of `dir`: each one's path and bytes, in the given order.
pub(crate) fn checksum_of(dir: &Path, files: &[String]) -> Result<String, String> {
    let mut hasher = Sha256::new();
    for file in files {
        let bytes = std::fs::read(dir.join(file)).map_err(|error| format!("{file}: {error}"))?;
        hasher.update(file.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    let digest = hasher.finalize();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("sha256:{hex}"))
}

// ----- фиксация pkg/ и blade.lock -----
//
// pkg/ and blade.lock change together: the entries of pkg/ that change and
// the lock are prepared next to the old ones (`pkg.blade-new`,
// `blade.lock.blade-new`), then a marker (`pkg.blade-commit`) records that
// the new state is complete and which entries it replaces or removes, then
// the renames happen: the old entries into `pkg.blade-old`, the new ones in.
// A blade that finds the marker finishes the renames; without it the prepared
// files are discarded and the old state stays. Entries that do not change are
// not touched (#350).

const STAGED: &str = "pkg.blade-new";
/// Blade's record of what it installed, in `pkg/`: the lock as it was when
/// `pkg/` was last committed. A pulled `blade.lock` may say something else;
/// local changes are what differs from this record (#350).
const INSTALLED: &str = ".blade-installed";
const OLD: &str = "pkg.blade-old";
const STAGED_LOCK: &str = "blade.lock.blade-new";
const COMMIT: &str = "pkg.blade-commit";

/// The canonical project root, the base of the paths `blade.lock` records.
fn canonical(root: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(root).map_err(io(root))
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> String + use<> {
    let path = path.display().to_string();
    move |error: std::io::Error| format!("{path}: {error}")
}

thread_local! {
    static FAIL_AT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Tests only: stop the next commit after `step` as if the process died
/// there (`staged`, `lock`, `marker`, `pkg-moved`, `pkg-in`, `lock-in`).
#[doc(hidden)]
pub fn fail_after(step: Option<&'static str>) {
    FAIL_AT.with(|cell| cell.set(step));
}

fn step(name: &'static str) -> Result<(), String> {
    if FAIL_AT.with(|cell| cell.get()) == Some(name) {
        FAIL_AT.with(|cell| cell.set(None));
        return Err(format!("interrupted after {name}"));
    }
    Ok(())
}

/// Write `text` to `file` and sync it to disk before the next step.
fn write_synced(file: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut handle = std::fs::File::create(file).map_err(io(file))?;
    handle
        .write_all(text.as_bytes())
        .and_then(|()| handle.sync_all())
        .map_err(io(file))
}

/// What a commit does to `pkg/`, by its top-level entries (`acme` holds
/// `acme` and `acme/web`): the entries rebuilt in the staging directory and
/// the entries removed. No other entry is touched.
#[derive(Default)]
struct Plan {
    replace: Vec<String>,
    remove: Vec<String>,
}

impl Plan {
    fn is_empty(&self) -> bool {
        self.replace.is_empty() && self.remove.is_empty()
    }

    /// The marker's text; `v2` tells it from the whole-`pkg/` swap of 0.5.1.
    fn text(&self) -> String {
        let mut text = String::from("v2\n");
        for entry in &self.replace {
            text.push_str(&format!("replace {entry}\n"));
        }
        for entry in &self.remove {
            text.push_str(&format!("remove {entry}\n"));
        }
        text
    }
}

/// The top-level entry of `pkg/` a package lives in.
fn top(name: &str) -> &str {
    name.split('/').next().unwrap_or(name)
}

/// What begins a package's part of the record after the lock.
const FILES: &str = "\n[files.";

/// The digest of each file Blade installed, by package, kept in its record after the lock (#1950): what says which
/// file of `pkg/` has changed without fetching the package again.
#[derive(Default)]
struct Files(BTreeMap<String, BTreeMap<String, String>>);

impl Files {
    /// Those of the packages `chosen`, from the checked copies they are installed from.
    fn of(chosen: &BTreeMap<String, Package>, lock: &Lock) -> Result<Files, String> {
        let mut found = Files::default();
        for (name, package) in chosen {
            let nested = nested_in(name, lock);
            let mut own = own_files(&package.dir, &nested)?;
            // A copy kept from pkg/ may have files of the operating system beside its own.
            if checksum_of(&package.dir, &own)? != package.checksum {
                own.retain(|file| !os_file(file));
            }
            let digests = own.into_iter().map(|file| {
                let digest = checksum_of(&package.dir, std::slice::from_ref(&file))?;
                Ok((file, digest))
            });
            found.0.insert(name.clone(), digests.collect::<Result<_, String>>()?);
        }
        Ok(found)
    }

    fn text(&self) -> String {
        let quote = |text: &str| toml::Value::String(text.to_string()).to_string();
        let mut out = String::new();
        for (name, files) in &self.0 {
            out.push_str(&format!("{FILES}{}]\n", quote(name)));
            for (file, digest) in files {
                out.push_str(&format!("{} = {}\n", quote(file), quote(digest)));
            }
        }
        out
    }

    /// Those of the record in `pkg/`; empty without one, or with one of an earlier Blade.
    fn read(root: &Path) -> Result<Files, String> {
        let file = root.join(PKG).join(INSTALLED);
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Ok(Files::default());
        };
        let table: toml::Table =
            text.parse().map_err(|error: toml::de::Error| format!("{}: {}", file.display(), error.message()))?;
        let packages = table.get("files").and_then(toml::Value::as_table).into_iter().flatten();
        let files = packages.filter_map(|(name, files)| {
            let digest = |(file, digest): (&String, &toml::Value)| Some((file.clone(), digest.as_str()?.to_string()));
            Some((name.clone(), files.as_table()?.iter().filter_map(digest).collect()))
        });
        Ok(Files(files.collect()))
    }

    /// The first file, in order, of `pkg/<name>` that is not as it was installed.
    fn difference(&self, root: &Path, name: &str, lock: &Lock) -> Result<Option<String>, String> {
        let dir = root.join(PKG).join(name);
        self.difference_of(name, &dir, own_files(&dir, &nested_in(name, lock))?)
    }

    /// The first of the files `now` of `dir`, in order, that the package `name` was not installed with.
    fn difference_of(&self, name: &str, dir: &Path, now: Vec<String>) -> Result<Option<String>, String> {
        let Some(then) = self.0.get(name) else {
            return Ok(None);
        };
        let now: BTreeSet<String> = now.into_iter().collect();
        for file in now.iter().chain(then.keys()).collect::<BTreeSet<_>>() {
            match then.get(file) {
                None if os_file(file) => {}
                None => return Ok(Some(format!("{file} was added"))),
                Some(_) if !now.contains(file) => return Ok(Some(format!("{file} was removed"))),
                Some(digest) if checksum_of(dir, std::slice::from_ref(file))? != *digest => {
                    return Ok(Some(format!("{file} was changed")));
                }
                Some(_) => {}
            }
        }
        Ok(None)
    }
}

/// What `pkg/` holds by Blade's record of it, or by `blade.lock` when there
/// is no record (a `pkg/` of Blade 0.5.1).
fn installed_lock(root: &Path, lock: &Lock) -> Result<Lock, String> {
    let file = root.join(PKG).join(INSTALLED);
    if !file.is_file() {
        return Ok(lock.clone());
    }
    let text = std::fs::read_to_string(&file).map_err(io(&file))?;
    // The digests after the lock are many and are read only for a package that has changed.
    let lock = text.find(FILES).map_or(text.as_str(), |end| &text[..end]);
    Lock::parse(lock).map_err(|error| format!("{}: {error}", file.display()))
}

/// What going from what is installed to `new` does to `pkg/`, refusing to
/// lose the user's work (#350): an entry of `pkg/` that Blade did not
/// install, or a package with local changes that would be replaced or
/// removed, stops the operation before anything changes. A `strict` commit
/// (`blade sync`) also replaces a package whose files differ from what was
/// installed when its entry stays.
fn plan(
    root: &Path,
    old: &Lock,
    new: &Lock,
    strict: bool,
    work: &mut Work,
) -> Result<Plan, String> {
    let installed = installed_lock(root, old)?;
    let mut known = installed.clone();
    for (name, locked) in &old.packages {
        known
            .packages
            .entry(name.clone())
            .or_insert_with(|| locked.clone());
    }
    let (old, known) = (&installed, &known);
    let unknown = unknown_entries(root, known)?;
    if !unknown.is_empty() {
        let list: Vec<String> = unknown
            .iter()
            .map(|entry| format!("{PKG}/{entry}"))
            .collect();
        return Err(format!(
            "{} {} not in {LOCK}, and Blade deletes only what it installed;\n\
             move {} out of {PKG}/, then run the command again",
            list.join(", "),
            if list.len() == 1 { "is" } else { "are" },
            if list.len() == 1 { "it" } else { "them" }
        ));
    }
    let entries: BTreeSet<&str> = old
        .packages
        .keys()
        .chain(new.packages.keys())
        .map(|name| top(name))
        .collect();
    let mut plan = Plan::default();
    let mut refusals = Vec::new();
    for entry in entries {
        let of = |lock: &Lock| -> Vec<(String, Locked)> {
            lock.packages
                .iter()
                .filter(|(name, _)| top(name) == entry)
                .map(|(name, locked)| (name.clone(), locked.clone()))
                .collect()
        };
        let (before, after) = (of(old), of(new));
        let mut changed = Vec::new();
        for (name, locked) in known.packages.iter().filter(|(name, _)| top(name) == entry) {
            if installed_matches(root, name, known, &locked.checksum)? == Some(false) {
                changed.push((name, locked));
            }
        }
        let missing = after
            .iter()
            .any(|(name, _)| !root.join(PKG).join(name).is_dir());
        if before == after && !missing && !(strict && !changed.is_empty()) {
            continue;
        }
        for (name, locked) in changed {
            refusals.push(local_changes(root, name, locked, known, work));
        }
        if after.is_empty() {
            plan.remove.push(entry.to_string());
        } else {
            plan.replace.push(entry.to_string());
        }
    }
    if !refusals.is_empty() {
        return Err(refusals.join("\n"));
    }
    Ok(plan)
}

/// Entries of `pkg/` that hold no package of `lock`, as paths inside `pkg/`.
fn unknown_entries(root: &Path, lock: &Lock) -> Result<Vec<String>, String> {
    let mut found = Vec::new();
    let mut dirs = vec![String::new()];
    while let Some(dir) = dirs.pop() {
        let path = root.join(PKG).join(&dir);
        if !path.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(&path).map_err(io(&path))? {
            let entry = entry.map_err(io(&path))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let inner = if dir.is_empty() {
                name
            } else {
                format!("{dir}/{name}")
            };
            let holds = lock
                .packages
                .keys()
                .any(|locked| locked.starts_with(&format!("{inner}/")));
            let ours = dir.is_empty() && inner == INSTALLED;
            if lock.packages.contains_key(&inner) || ours || os_file(&inner) {
                continue;
            } else if holds && entry.path().is_dir() {
                dirs.push(inner);
            } else {
                found.push(inner);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The refusal for a package whose files in `pkg/` are not the locked ones,
/// with the first file that differs when the locked commit can be fetched.
fn local_changes(root: &Path, name: &str, locked: &Locked, lock: &Lock, work: &mut Work) -> String {
    let detail = Source::git_of_id(&locked.source)
        .and_then(|source| work.fetch_locked(name, &source, locked).ok())
        .and_then(|original| {
            first_difference(
                &root.join(PKG).join(name),
                &original.dir,
                &nested_in(name, lock),
            )
        })
        .map(|detail| format!(" ({detail})"))
        .unwrap_or_default();
    format!(
        "{PKG}/{name} has local changes{detail};\n\
         move them away or delete {PKG}/{name}, then run the command again"
    )
}

/// The first file, in order, that differs between an installed package and
/// the locked original, apart from the packages nested in it.
fn first_difference(installed: &Path, original: &Path, nested: &[String]) -> Option<String> {
    let own = |dir: &Path| Some(own_files(dir, nested).ok()?.into_iter().collect::<BTreeSet<String>>());
    let (now, then) = (own(installed)?, own(original)?);
    now.union(&then)
        .find_map(|file| match (now.contains(file), then.contains(file)) {
            (true, false) if os_file(file) => None,
            (true, false) => Some(format!("{file} was added")),
            (false, true) => Some(format!("{file} was removed")),
            _ => {
                let differs = std::fs::read(installed.join(file)).ok()?
                    != std::fs::read(original.join(file)).ok()?;
                differs.then(|| format!("{file} differs from {LOCK}"))
            }
        })
}

/// Commit `new`, whose packages are `chosen`, over `old`: the entries of
/// `pkg/` that change are rebuilt beside it and moved in; the others keep
/// their files, inodes and times (#350). False when nothing was to be done.
fn commit(
    root: &Path,
    chosen: &BTreeMap<String, Package>,
    old: &Lock,
    new: &Lock,
    strict: bool,
    work: &mut Work,
) -> Result<bool, String> {
    let mut plan = plan(root, old, new, strict, work)?;
    let record = root.join(PKG).join(INSTALLED);
    let recorded = std::fs::read_to_string(&record).ok();
    let now = format!("{}{}", new.text(), Files::of(chosen, new)?.text());
    let settled = recorded.as_deref() == Some(now.as_str())
        || (recorded.is_none() && !root.join(PKG).exists() && new.packages.is_empty());
    if plan.is_empty() && old == new && root.join(LOCK).exists() && settled {
        return Ok(false);
    }
    let staged = root.join(STAGED);
    for dir in [&staged, &root.join(OLD)] {
        if dir.exists() {
            std::fs::remove_dir_all(dir).map_err(io(dir))?;
        }
    }
    std::fs::create_dir_all(&staged).map_err(io(&staged))?;
    crate::manifest::check_distinct(chosen.keys().map(String::as_str))?;
    // Shorter names first: a nested package (`acme/web`) goes into the
    // directory of its parent (`acme`) and must not land on its files.
    let mut names: Vec<&String> = chosen
        .keys()
        .filter(|name| plan.replace.iter().any(|entry| entry == top(name)))
        .collect();
    names.sort_by_key(|name| name.len());
    let pkg = root.join(PKG);
    for name in names {
        crate::manifest::check_package_name(name)?;
        let target = staged.join(name);
        if !target.starts_with(&staged) || target.exists() {
            return Err(format!(
                "package \"{name}\" would overwrite files of another package in {PKG}/"
            ));
        }
        let package = &chosen[name];
        copy_files(&package.dir, &target, &files_but(&package.dir, &|_| false)?)?;
        // A package kept from pkg/ comes without the packages nested in it.
        if package.dir.starts_with(&pkg) {
            for inner in nested_in(name, new) {
                let inside = target.join(inner);
                if inside.exists() {
                    std::fs::remove_dir_all(&inside).map_err(io(&inside))?;
                }
            }
        }
    }
    write_synced(&staged.join(INSTALLED), &now)?;
    plan.replace.push(INSTALLED.to_string());
    step("staged")?;
    write_synced(&root.join(STAGED_LOCK), &new.text())?;
    step("lock")?;
    write_synced(&root.join(COMMIT), &plan.text())?;
    step("marker")?;
    finish_commit(root)?;
    Ok(true)
}

/// The renames after the marker; each is skipped when already done, so a
/// blade interrupted anywhere here is finished by the next one.
fn finish_commit(root: &Path) -> Result<(), String> {
    let (staged, old, pkg) = (root.join(STAGED), root.join(OLD), root.join(PKG));
    let marker = root.join(COMMIT);
    let text = std::fs::read_to_string(&marker).map_err(io(&marker))?;
    if let Some(lines) = text.strip_prefix("v2\n") {
        let entries: Vec<(&str, &str)> = lines
            .lines()
            .filter_map(|line| line.split_once(' '))
            .collect();
        std::fs::create_dir_all(&old).map_err(io(&old))?;
        // Out first: what is replaced or removed goes into pkg.blade-old.
        for (action, entry) in &entries {
            let (current, gone) = (pkg.join(entry), old.join(entry));
            let pending = *action == "remove" || staged.join(entry).exists();
            if pending && current.exists() && !gone.exists() {
                std::fs::rename(&current, &gone).map_err(io(&current))?;
            }
        }
        step("pkg-moved")?;
        for (action, entry) in &entries {
            let new = staged.join(entry);
            if *action == "replace" && new.exists() {
                std::fs::create_dir_all(&pkg).map_err(io(&pkg))?;
                std::fs::rename(&new, pkg.join(entry)).map_err(io(&new))?;
            }
        }
        if staged.exists() {
            std::fs::remove_dir_all(&staged).map_err(io(&staged))?;
        }
    } else if staged.exists() {
        // A commit of Blade 0.5.1 swaps the whole of pkg/.
        if pkg.exists() {
            if old.exists() {
                std::fs::remove_dir_all(&old).map_err(io(&old))?;
            }
            std::fs::rename(&pkg, &old).map_err(io(&pkg))?;
        }
        std::fs::rename(&staged, &pkg).map_err(io(&staged))?;
    }
    step("pkg-in")?;
    let staged_lock = root.join(STAGED_LOCK);
    if staged_lock.exists() {
        std::fs::rename(&staged_lock, root.join(LOCK)).map_err(io(&staged_lock))?;
    }
    step("lock-in")?;
    std::fs::remove_file(&marker).map_err(io(&marker))?;
    if old.exists() {
        std::fs::remove_dir_all(&old).map_err(io(&old))?;
    }
    Ok(())
}

/// Bring an interrupted commit to one state: forward when its marker is
/// there, back to the old pkg/ and lock otherwise. `install` does it first;
/// the caller holds the project (or nothing else runs on it).
pub fn recover(root: &Path) -> Result<(), String> {
    if root.join(COMMIT).exists() {
        return finish_commit(root);
    }
    let (staged, old, pkg) = (root.join(STAGED), root.join(OLD), root.join(PKG));
    if staged.exists() {
        std::fs::remove_dir_all(&staged).map_err(io(&staged))?;
    }
    let staged_lock = root.join(STAGED_LOCK);
    if staged_lock.exists() {
        std::fs::remove_file(&staged_lock).map_err(io(&staged_lock))?;
    }
    if old.exists() {
        if pkg.exists() {
            std::fs::remove_dir_all(&old).map_err(io(&old))?;
        } else {
            std::fs::rename(&old, &pkg).map_err(io(&old))?;
        }
    }
    Ok(())
}

/// The installed state is consistent (no interrupted commit) — for commands
/// that read pkg/ and blade.lock without changing them (`blade build`).
pub fn settled(root: &Path) -> Result<(), String> {
    // A blade at work has its staging files out: that is no interruption.
    let busy = root.join(BUSY);
    if busy.exists() {
        return Err(busy_error(&busy));
    }
    for name in [COMMIT, STAGED, STAGED_LOCK, OLD] {
        if root.join(name).exists() {
            return Err(format!(
                "an earlier blade was interrupted ({name} exists); run `blade sync` to finish it"
            ));
        }
    }
    Ok(())
}

/// The file a blade holds while it works on a project.
const BUSY: &str = "pkg.blade-busy";

fn busy_error(file: &Path) -> String {
    format!(
        "another blade is working on this project ({} exists; remove it if no blade is running)",
        file.display()
    )
}

/// Only one blade works on a project at a time.
struct Busy(PathBuf);

impl Busy {
    fn take(root: &Path) -> Result<Busy, String> {
        let file = root.join(BUSY);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)
            .map(|_| Busy(file.clone()))
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::AlreadyExists => busy_error(&file),
                _ => format!("{}: {error}", file.display()),
            })
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What a commit from what `pkg/` holds (`installed`, Blade's record of it)
/// to `new` does, package by package: added (or missing from `pkg/`), moved
/// to another version or source, its tag moved, its files changed (a local
/// package edited, #1040), removed. A package whose `pkg/` entry already is
/// what `new` records but whose entry in `blade.lock` (`locked`) changes is
/// reported too, as the same change `in blade.lock` (#1096): a moved tag the
/// lock follows is never silent, and "up to date" means that neither `pkg/`
/// nor the lock changes.
fn report(root: &Path, installed: &Lock, locked: &Lock, new: &Lock) -> Report {
    let present = |name: &str| root.join(PKG).join(name).is_dir();
    let mut lines = Vec::new();
    let mut reported = BTreeSet::new();
    for (name, package) in &new.packages {
        let line = match installed.packages.get(name) {
            None => Some(format!("+ {name} {}", package.version)),
            Some(_) if !present(name) => Some(format!("+ {name} {}", package.version)),
            Some(before) => change(name, before, package),
        };
        if let Some(line) = line {
            lines.push(line);
            reported.insert(name);
        }
    }
    for (name, before) in &installed.packages {
        if !new.packages.contains_key(name) && present(name) {
            lines.push(format!("- {name} {}", before.version));
            reported.insert(name);
        }
    }
    for (name, package) in &new.packages {
        let line = match locked.packages.get(name) {
            _ if reported.contains(name) => None,
            None => Some(format!("+ {name} {}", package.version)),
            Some(before) => change(name, before, package).or_else(|| {
                (before.dependencies != package.dependencies)
                    .then(|| format!("~ {name} {} (dependencies changed)", package.version))
            }),
        };
        lines.extend(line.map(|line| format!("{line} in {LOCK}")));
    }
    for (name, before) in &locked.packages {
        if !new.packages.contains_key(name) && !reported.contains(name) {
            lines.push(format!("- {name} {} in {LOCK}", before.version));
        }
    }
    Report { lines }
}

/// The report line of a package recorded as `before` and now as `after`, if
/// they differ by version, source, commit (a moved tag) or files.
fn change(name: &str, before: &Locked, after: &Locked) -> Option<String> {
    let short = |commit: &Option<String>| {
        commit
            .as_deref()
            .unwrap_or("-")
            .chars()
            .take(10)
            .collect::<String>()
    };
    let version = after.version;
    if before.version != version {
        Some(format!("~ {name} {} -> {version}", before.version))
    } else if before.source != after.source {
        Some(format!(
            "~ {name} {version} (source {} -> {})",
            before.source, after.source
        ))
    } else if before.commit != after.commit {
        Some(format!(
            "~ {name} {version} (tag moved: {} -> {})",
            short(&before.commit),
            short(&after.commit)
        ))
    } else if before.checksum != after.checksum {
        Some(format!("~ {name} {version} (files changed)"))
    } else {
        None
    }
}
