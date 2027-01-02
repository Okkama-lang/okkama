//! What the project depends on, for a person to read: `blade tree` (#1961) and `blade why` (#1962).
//!
//! Both read `blade.toml`, `blade.lock` and the manifests in `pkg/`, and nothing else: no network, no writes. They answer only for
//! a project whose three agree (`install::check_installed`), so what they show is what a build uses.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use crate::install::{check_installed, requirement_of};
use crate::lock::{Lock, Locked};
use crate::manifest::{MANIFEST, Manifest, PKG};
use crate::project::{Apps, Selection};
use crate::version::Version;

/// The installed packages and who asks for which, with the lowest version each asks for.
struct Graph {
    /// The project, or one app of it.
    top: String,
    /// What the top asks for.
    roots: BTreeMap<String, Version>,
    packages: BTreeMap<String, (Locked, BTreeMap<String, Version>)>,
}

impl Graph {
    fn read(root: &Path, app: Option<&str>) -> Result<Graph, String> {
        let manifest = Manifest::read(root)?;
        let mut top = manifest.name.clone().unwrap_or_else(|| "the project".to_string());
        let mut names = None;
        if let Some(app) = app {
            let apps = Apps::read(root)?;
            names = apps.select(&Selection::App(app.to_string()))?[0].dependencies.clone();
            top = app.to_string();
        }
        check_installed(root, names.as_deref())?;
        let asks = |manifest: &Manifest, by: &str| -> Result<BTreeMap<String, Version>, String> {
            manifest.dependencies.iter().map(|(name, dependency)| Ok((name.clone(), requirement_of(name, dependency, by)?.min()))).collect()
        };
        let mut roots = asks(&manifest, MANIFEST)?;
        if let Some(names) = names {
            roots.retain(|name, _| names.contains(name));
        }
        let lock = Lock::read(root)?;
        let mut packages = BTreeMap::new();
        let mut queue: Vec<String> = roots.keys().cloned().collect();
        while let Some(name) = queue.pop() {
            if packages.contains_key(&name) {
                continue;
            }
            let locked = lock.packages.get(&name).ok_or_else(|| format!("{name} is not in blade.lock"))?.clone();
            let asked = asks(&Manifest::read_package(&root.join(PKG).join(&name))?, &format!("{name} {}", locked.version))?;
            queue.extend(asked.keys().cloned());
            packages.insert(name, (locked, asked));
        }
        Ok(Graph { top, roots, packages })
    }

    fn version(&self, name: &str) -> Version {
        self.packages[name].0.version
    }

    /// Lines for `asked` below a line that starts with `indent`; what a package asks for stands where it is met first.
    fn branches(&self, asked: &BTreeMap<String, Version>, indent: &str, shown: &mut BTreeSet<String>, lines: &mut Vec<String>) {
        for (at, name) in asked.keys().enumerate() {
            let last = at + 1 == asked.len();
            let (locked, asks) = &self.packages[name];
            let first = shown.insert(name.clone());
            let more = if first { format!("({})", origin(locked)) } else { "(above)".to_string() };
            lines.push(format!("{indent}{} {name} {} {more}", if last { "└──" } else { "├──" }, locked.version));
            if first {
                self.branches(asks, &format!("{indent}{}", if last { "    " } else { "│   " }), shown, lines);
            }
        }
    }

    /// The shortest way from the top to each package, as `sample → cart 1.0.0`.
    fn ways(&self) -> BTreeMap<&str, String> {
        let step = |way: &str, name: &str| format!("{way} → {name} {}", self.version(name));
        let mut ways: BTreeMap<&str, String> = self.roots.keys().map(|name| (name.as_str(), step(&self.top, name))).collect();
        let mut queue: VecDeque<&str> = self.roots.keys().map(String::as_str).collect();
        while let Some(name) = queue.pop_front() {
            for next in self.packages[name].1.keys() {
                if !ways.contains_key(next.as_str()) {
                    let way = step(&ways[name], next);
                    ways.insert(next, way);
                    queue.push_back(next);
                }
            }
        }
        ways
    }
}

/// Where a package comes from, as `blade.toml` has it.
fn origin(locked: &Locked) -> &str {
    let source = locked.source.as_str();
    source.strip_prefix("git+").or_else(|| source.strip_prefix("path+")).unwrap_or(source)
}

/// `blade tree [APP]`: every package under those that ask for it, once in full.
pub fn tree(root: &Path, app: Option<&str>) -> Result<Vec<String>, String> {
    let graph = Graph::read(root, app)?;
    let mut lines = vec![graph.top.clone()];
    graph.branches(&graph.roots, "", &mut BTreeSet::new(), &mut lines);
    if graph.roots.is_empty() {
        lines.push("no dependencies".to_string());
    }
    Ok(lines)
}

/// `blade why NAME`: each manifest that asks for the package, by the shortest way to it, with the lowest version it accepts.
pub fn why(root: &Path, name: &str) -> Result<Vec<String>, String> {
    let graph = Graph::read(root, None)?;
    let Some((locked, _)) = graph.packages.get(name) else {
        return Err(format!("nothing in this project depends on \"{name}\"; `blade tree` shows what it depends on"));
    };
    let ways = graph.ways();
    let top = graph.roots.get(name).map(|min| (graph.top.clone(), *min));
    let packages = graph.packages.iter().filter_map(|(by, (_, asks))| Some((ways[by.as_str()].clone(), *asks.get(name)?)));
    let mut asked: Vec<(String, Version)> = top.into_iter().chain(packages).collect();
    asked.sort();
    let mut lines = vec![format!("{name} {} ({})", locked.version, origin(locked))];
    lines.extend(asked.iter().map(|(way, min)| format!("  {way} → {name} ≥ {min}")));
    let most = asked.iter().map(|(_, min)| *min).max();
    if let Some(most) = most.filter(|most| *most != locked.version) {
        lines.push(format!(
            "{most} would do; blade.lock has {}, the lowest there was or one that was needed before. `blade update {name}` chooses again",
            locked.version
        ));
    }
    Ok(lines)
}
