//! Packages from the first dependency to the running program, through the real `blade` and `okkama` (#1947): which
//! versions are chosen (#1948), what stops a build (#1949), changes made in `pkg/` (#1950), who may import what
//! (#1951) and what an install leaves as it was (#1952). Every package says its name, its version and what its
//! dependencies say, so a program's output shows which files were really called.
#![cfg(unix)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use blade::install::{self, Unlock};
use blade::lock::Lock;

/// Packages in git repositories or local directories, and projects that use them, in one temporary directory.
struct Lab(PathBuf);

/// A dependency as `blade.toml` declares it: its name and minimum.
type Needs<'a> = &'a [(&'a str, &'a str)];

impl Lab {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("blade-packages-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(std::fs::canonicalize(root).unwrap())
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.0.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn replace(&self, path: &str, from: &str, to: &str) {
        let text = self.read(path);
        assert!(text.contains(from), "{path} has no {from:?}:\n{text}");
        self.write(path, &text.replace(from, to));
    }

    /// `name = { git = …, version = … }` for each of `needs`.
    fn git_needs(&self, needs: Needs) -> String {
        needs.iter().map(|(name, min)| {
            format!("\"{name}\" = {{ git = \"{}\", version = \"{min}\" }}\n", self.0.join(name).display())
        }).collect()
    }

    /// The module of package `name`: an object whose `label` is `name-version/` and the labels of what it `needs`.
    fn module(name: &str, version: &str, needs: Needs) -> String {
        let imports: String = needs.iter().map(|(need, _)| format!("import \"pkg/{need}/src/api\" take {};\n", object(need))).collect();
        let labels: String = needs.iter().map(|(need, _)| format!(" + \"/\" + {}().label()", object(need))).collect();
        let object = object(name);
        format!("module {name}/api;\n{imports}object {object} {{ {object}(); label() is string {{ \"{name}-{version}\"{labels}; }} }}\n")
    }

    /// Release `version` of the package `name` in the repository of its name.
    fn release(&self, name: &str, version: &str, needs: Needs) {
        self.release_as(name, version, &self.git_needs(needs), &Self::module(name, version, needs));
    }

    fn release_as(&self, name: &str, version: &str, dependencies: &str, module: &str) {
        self.write(&format!("{name}/blade.toml"), &manifest(name, version, dependencies));
        self.write(&format!("{name}/src/api.ok"), module);
        self.tag(name, version);
    }

    fn tag(&self, name: &str, version: &str) {
        let dir = self.0.join(name);
        if !dir.join(".git").exists() {
            git(&dir, &["init", "-q"]);
        }
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-qm", version]);
        git(&dir, &["tag", &format!("v{version}")]);
    }

    /// The project `name` with the lines `dependencies`, whose program says the labels of the packages `used`.
    fn project(&self, name: &str, dependencies: &str, used: &[&str]) {
        self.write(&format!("{name}/blade.toml"), &manifest("sample", "1.0.0", dependencies));
        self.write(&format!("{name}/src/main.ok"), &program("sample", used, "pkg"));
    }

    fn command(&self, project: &str, args: &[&str]) -> Command {
        let bin = bin_dir();
        let tool = |name: &str| bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let mut command = Command::new(tool("blade"));
        command.args(args).current_dir(self.0.join(project)).env("BLADE_OKKAMA", tool("okkama"))
            .env("OKKAMA_STDLIB_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std"))
            .env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        command
    }

    fn blade(&self, project: &str, args: &[&str]) -> Output {
        self.command(project, args).output().unwrap()
    }

    /// What the program of `project` prints.
    fn run(&self, project: &str) -> String {
        said(&self.blade(project, &["run"]))
    }

    /// The standard error of a command that must fail.
    fn fails(&self, project: &str, args: &[&str]) -> String {
        let output = self.blade(project, args);
        assert_ne!(output.status.code(), Some(0), "{args:?}: {}", text(&output.stdout));
        text(&output.stderr)
    }

    /// The installed versions of `project` after a first `blade sync`, as `money 1.0.0, tax 1.0.0`.
    fn chosen(&self, project: &str) -> Result<String, String> {
        let root = self.0.join(project);
        install::sync(&root)?;
        let lock = Lock::read(&root)?;
        Ok(lock.packages.iter().map(|(name, package)| format!("{name} {}", package.version)).collect::<Vec<_>>().join(", "))
    }

    /// `blade.toml`, `blade.lock` and every file of `pkg/`, by path.
    fn state(&self, project: &str) -> BTreeMap<PathBuf, Vec<u8>> {
        let root = self.0.join(project);
        let mut found = BTreeMap::new();
        let mut next = vec![root.join("blade.toml"), root.join("blade.lock"), root.join("pkg")];
        while let Some(path) = next.pop() {
            if path.is_dir() {
                next.extend(std::fs::read_dir(&path).unwrap().map(|entry| entry.unwrap().path()));
            } else if path.is_file() {
                found.insert(path.strip_prefix(&root).unwrap().to_path_buf(), std::fs::read(&path).unwrap());
            }
        }
        found
    }

    /// `cart` → `tax` → `money` ≥ 1.0.0 and `ledger` → `money` ≥ 1.2.0, and the project `store` that uses both.
    fn store(name: &str) -> Self {
        let lab = Self::new(name);
        for version in ["1.0.0", "1.2.0", "1.5.0", "2.0.0"] {
            lab.release("money", version, &[]);
        }
        lab.release("tax", "1.0.0", &[("money", "1.0.0")]);
        lab.release("cart", "1.0.0", &[("tax", "1.0.0")]);
        lab.release("ledger", "1.0.0", &[("money", "1.2.0")]);
        lab.project("store", &lab.git_needs(&[("cart", "1.0.0"), ("ledger", "1.0.0")]), &["cart", "ledger"]);
        lab
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manifest(name: &str, version: &str, dependencies: &str) -> String {
    format!("[module]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\n{dependencies}")
}

/// `acme/web` → `AcmeWeb`.
fn object(name: &str) -> String {
    name.split('/').map(|part| part[..1].to_uppercase() + &part[1..]).collect()
}

/// A program that says the labels of the packages `used`, imported from the directory `pkg` as the source writes it.
fn program(module: &str, used: &[&str], pkg: &str) -> String {
    let imports: String = used.iter().map(|name| format!("import \"{pkg}/{name}/src/api\" take {};\n", object(name))).collect();
    let labels: Vec<String> = used.iter().map(|name| format!("{}().label()", object(name))).collect();
    let labels = if labels.is_empty() { "\"nothing\"".to_string() } else { labels.join(" + \" | \" + ") };
    format!("module {module};\nimport \"io/stdout\" take Stdout;\n{imports}main() is int {{ Stdout().writeln({labels}); 0; }}\n")
}

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "init.defaultBranch=main"])
        .args(args).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", text(&output.stderr));
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The standard output, trimmed, of a command that must succeed.
fn said(output: &Output) -> String {
    assert!(output.status.success(), "{}{}", text(&output.stdout), text(&output.stderr));
    text(&output.stdout).trim_end().to_string()
}

/// The directory with the built `blade` and `okkama`: OKKAMA_TEST_BIN_DIR, or the nearest ancestor of this test
/// binary that holds both (cargo test puts it in target/<profile>/deps; other runners may nest it deeper).
fn bin_dir() -> PathBuf {
    let exe = |dir: &Path, name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if let Some(dir) = std::env::var_os("OKKAMA_TEST_BIN_DIR") {
        let dir = PathBuf::from(dir);
        assert!(exe(&dir, "blade").is_file() && exe(&dir, "okkama").is_file(), "OKKAMA_TEST_BIN_DIR {}", dir.display());
        return dir;
    }
    let me = std::env::current_exe().unwrap();
    let found = me.ancestors().skip(1).find(|dir| exe(dir, "blade").is_file() && exe(dir, "okkama").is_file());
    found.map(Path::to_path_buf).unwrap_or_else(|| {
        panic!("no built blade and okkama above {}: build blade-cli and okkama-cli first, or set OKKAMA_TEST_BIN_DIR", me.display())
    })
}

// ----- the whole way -----

#[test]
fn a_diamond_installs_one_copy_and_a_conflict_changes_nothing() {
    let lab = Lab::store("diamond");
    let says = "cart-1.0.0/tax-1.0.0/money-1.2.0 | ledger-1.0.0/money-1.2.0";
    said(&lab.blade("store", &["sync"]));
    assert_eq!(lab.run("store"), says);

    lab.release("newledger", "1.0.0", &[("money", "2.0.0")]);
    let before = lab.state("store");
    let repository = lab.0.join("newledger").display().to_string();
    let refused = lab.fails("store", &["add", "newledger", &repository]);
    assert!(refused.contains("no single major of \"money\""), "{refused}");
    assert!(refused.contains("newledger 1.0.0 → money ≥ 2.0.0") && refused.contains("→ money ≥ 1."), "both chains: {refused}");
    assert_eq!(lab.state("store"), before);
    assert_eq!(lab.run("store"), says);

    // A clean machine: the manifest, the lock and the sources.
    for file in ["blade.toml", "blade.lock", "src/main.ok"] {
        lab.write(&format!("fresh/{file}"), &lab.read(&format!("store/{file}")));
    }
    said(&lab.blade("fresh", &["sync"]));
    assert_eq!(lab.state("fresh"), before);
    assert_eq!(lab.run("fresh"), says);

    // `money` stays where it is when `ledger` goes, and moves down only when asked; the last dependency takes the rest along.
    lab.write("fresh/src/main.ok", &program("sample", &["cart"], "pkg"));
    said(&lab.blade("fresh", &["remove", "ledger"]));
    assert_eq!(lab.run("fresh"), "cart-1.0.0/tax-1.0.0/money-1.2.0");
    said(&lab.blade("fresh", &["update", "money"]));
    assert_eq!(lab.run("fresh"), "cart-1.0.0/tax-1.0.0/money-1.0.0");
    said(&lab.blade("fresh", &["remove", "cart"]));
    let left: Vec<_> = lab.state("fresh").into_keys().filter(|file| file.starts_with("pkg")).collect();
    assert_eq!(left, [PathBuf::from("pkg/.blade-installed")]);
}

#[test]
fn a_long_chain_runs_and_an_import_cycle_is_named() {
    let lab = Lab::new("chain");
    lab.release("kit0", "1.0.0", &[]);
    for level in 1..24 {
        lab.release(&format!("kit{level}"), "1.0.0", &[(&format!("kit{}", level - 1), "1.0.0")]);
    }
    lab.project("deep", &lab.git_needs(&[("kit23", "1.0.0")]), &["kit23"]);
    said(&lab.blade("deep", &["sync"]));
    assert_eq!(lab.run("deep").matches("-1.0.0").count(), 24);

    // Packages that need each other are fine as long as their modules do not import each other.
    lab.release("one", "1.0.0", &[("two", "1.0.0")]);
    lab.write("two/src/apart.ok", "module two/apart;\nobject Apart { Apart(); label() is string { \"apart\"; } }\n");
    lab.release("two", "1.0.0", &[("one", "1.0.0")]);
    lab.project("cycle", &lab.git_needs(&[("one", "1.0.0"), ("two", "1.0.0")]), &["one"]);
    said(&lab.blade("cycle", &["sync"]));
    assert!(lab.fails("cycle", &["run"]).contains("Import cycle"));
    lab.write("cycle/src/main.ok", "module sample;\nimport \"io/stdout\" take Stdout;\nimport \"pkg/two/src/apart\" take Apart;\n\
        main() is int { Stdout().writeln(Apart().label()); 0; }\n");
    assert_eq!(lab.run("cycle"), "apart");
}

// ----- the choice of versions (#1948) -----

/// `old` 1.0.0 with the dependencies `first`, and 1.1.0 with `second`; a project that asks for 1.0.0 itself and for
/// 1.1.0 through `bridge`, its two dependencies declared in both orders.
fn superseded(lab: &Lab, first: &str, second: &str) -> [Result<String, String>; 2] {
    let plain = |version: &str| format!("module old/api;\nobject Old {{ Old(); label() is string {{ \"old-{version}\"; }} }}\n");
    lab.release_as("old", "1.0.0", first, &plain("1.0.0"));
    lab.release_as("old", "1.1.0", second, &plain("1.1.0"));
    // A name after `old` and one before it: the order of the manifest is the order of the names.
    lab.release("bridge", "1.0.0", &[("old", "1.1.0")]);
    lab.release("zbridge", "1.0.0", &[("old", "1.1.0")]);
    ["bridge", "zbridge"].map(|bridge| {
        let project = format!("with-{bridge}");
        lab.project(&project, &lab.git_needs(&[("old", "1.0.0"), (bridge, "1.0.0")]), &["old", bridge]);
        lab.chosen(&project).map(|versions| versions.replace("zbridge", "bridge").split(", ")
            .collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", "))
    })
}

fn money(lab: &Lab) {
    for version in ["1.0.0", "1.2.0", "1.5.0", "2.0.0"] {
        lab.release("money", version, &[]);
    }
}

#[test]
fn a_superseded_version_cannot_make_a_good_graph_fail() {
    let good = Ok("bridge 1.0.0, money 1.0.0, old 1.1.0".to_string());
    // What 1.0.0 asks for and nobody can give: a version, a source, another major, another source of the same name.
    let wants = |lab: &Lab, min: &str| lab.git_needs(&[("money", min)]);
    let lab = Lab::new("superseded-version");
    money(&lab);
    assert_eq!(superseded(&lab, &wants(&lab, "1.9.0"), &wants(&lab, "1.0.0")), [good.clone(), good.clone()]);
    assert_eq!(lab.run("with-bridge"), "old-1.1.0 | bridge-1.0.0/old-1.1.0");

    let lab = Lab::new("superseded-source");
    money(&lab);
    let nowhere = format!("money = {{ git = \"{}\", version = \"1.0.0\" }}\n", lab.0.join("nowhere").display());
    assert_eq!(superseded(&lab, &nowhere, &wants(&lab, "1.0.0")), [good.clone(), good.clone()]);

    let lab = Lab::new("superseded-major");
    money(&lab);
    assert_eq!(superseded(&lab, &wants(&lab, "2.0.0"), &wants(&lab, "1.0.0")), [good.clone(), good.clone()]);

    let lab = Lab::new("superseded-other-source");
    money(&lab);
    git(&lab.0, &["clone", "-q", "money", "fork"]);
    let fork = format!("money = {{ git = \"{}\", version = \"1.5.0\" }}\n", lab.0.join("fork").display());
    assert_eq!(superseded(&lab, &fork, &wants(&lab, "1.0.0")), [good.clone(), good]);

    // What only a superseded version needs is not installed.
    let lab = Lab::new("superseded-orphan");
    money(&lab);
    let without = Ok("bridge 1.0.0, old 1.1.0".to_string());
    assert_eq!(superseded(&lab, &wants(&lab, "1.0.0"), ""), [without.clone(), without]);
}

/// The decision of #347: a minimum that can be met stays raised, whoever asked for it.
#[test]
fn a_superseded_minimum_that_can_be_met_still_counts() {
    let lab = Lab::new("superseded-reachable");
    money(&lab);
    let raised = Ok("bridge 1.0.0, money 1.5.0, old 1.1.0".to_string());
    let (high, low) = (lab.git_needs(&[("money", "1.5.0")]), lab.git_needs(&[("money", "1.0.0")]));
    assert_eq!(superseded(&lab, &high, &low), [raised.clone(), raised]);
}

#[test]
fn a_minimum_of_a_selected_version_that_nothing_meets_is_an_error_with_its_chain() {
    let lab = Lab::new("unmet");
    money(&lab);
    lab.release("strict", "1.0.0", &[("money", "1.9.0")]);
    for (project, others) in [("alone", &[][..]), ("beside", &[("money", "1.0.0")]), ("after", &[("zmoney", "1.0.0")])] {
        lab.release("zmoney", "1.0.0", &[("money", "1.2.0")]);
        let needs: Vec<_> = others.iter().chain(&[("strict", "1.0.0")]).copied().collect();
        lab.project(project, &lab.git_needs(&needs), &["strict"]);
        let before = lab.state(project);
        let refused = lab.chosen(project).unwrap_err();
        assert!(refused.contains("no version of \"money\" is ≥ 1.9.0 within major 1: wanted by sample → strict 1.0.0;"), "{refused}");
        assert_eq!(lab.state(project), before);
        let _ = std::fs::remove_dir_all(lab.0.join("zmoney"));
    }
}

#[test]
fn locked_versions_stay_through_an_update_of_others() {
    let lab = Lab::store("floors");
    let root = lab.0.join("store");
    lab.write("store/blade.toml", &manifest("sample", "1.0.0", &lab.git_needs(&[("ledger", "1.0.0"), ("money", "1.5.0")])));
    assert_eq!(lab.chosen("store").unwrap(), "ledger 1.0.0, money 1.5.0");
    lab.write("store/blade.toml", &manifest("sample", "1.0.0", &lab.git_needs(&[("ledger", "1.0.0"), ("cart", "1.0.0")])));
    install::update(&root, &["ledger".to_string()]).unwrap();
    assert_eq!(lab.chosen("store").unwrap(), "cart 1.0.0, ledger 1.0.0, money 1.5.0, tax 1.0.0");
    install::update(&root, &["money".to_string()]).unwrap();
    assert_eq!(lab.chosen("store").unwrap(), "cart 1.0.0, ledger 1.0.0, money 1.2.0, tax 1.0.0");

    // A locked version whose tag is gone is not quietly exchanged for an older one.
    git(&lab.0.join("money"), &["tag", "-d", "v1.2.0", "v1.5.0"]);
    lab.write("store/blade.toml", &manifest("sample", "1.0.0", &lab.git_needs(&[("cart", "1.0.0")])));
    let before = lab.state("store");
    let refused = install::install(&root, &Unlock::Nothing).unwrap_err();
    assert!(refused.contains("\"money\" is ≥ 1.2.0 within major 1: wanted by blade.lock;"), "{refused}");
    assert_eq!(lab.state("store"), before);
}

// ----- what stops a build (#1949) -----

/// Every command that makes something of the project refuses with `expected`, and changes nothing.
fn refused(lab: &Lab, project: &str, expected: &[&str]) {
    let before = lab.state(project);
    for command in ["check", "build", "run"] {
        let error = lab.fails(project, &[command]);
        for expected in expected {
            assert!(error.contains(expected), "blade {command}: no {expected:?} in\n{error}");
        }
    }
    assert_eq!(lab.state(project), before);
}

#[test]
fn a_lock_that_the_manifest_has_left_behind_stops_every_build() {
    let lab = Lab::store("stale");
    lab.project("app", &lab.git_needs(&[("money", "1.2.0")]), &["money"]);
    let test = "test \"it is there\" { test.ok(Money().label().length() > 0); }\n";
    lab.write("app/src/main.ok", &(lab.read("app/src/main.ok") + test));
    refused(&lab, "app", &["dependency \"money\" is not installed (there is no blade.lock); run `blade sync`"]);
    said(&lab.blade("app", &["sync"]));
    // A build that is up to date is not run either.
    assert_eq!(lab.run("app"), "money-1.2.0");
    lab.replace("app/blade.toml", "1.2.0", "1.5.0");
    refused(&lab, "app", &["blade.lock does not match blade.toml:\n  money: blade.toml wants ≥ 1.5.0, blade.lock has 1.2.0 — run `blade update money`"]);
    said(&lab.blade("app", &["update", "money"]));
    assert_eq!(lab.run("app"), "money-1.5.0");

    // A lower minimum is met by what is locked.
    lab.replace("app/blade.toml", "1.5.0", "1.0.0");
    assert_eq!(lab.run("app"), "money-1.5.0");
    said(&lab.blade("app", &["test"]));

    lab.replace("app/blade.toml", "version = \"1.0.0\" }", "version = \"2.0.0\" }");
    refused(&lab, "app", &["money: blade.toml wants ≥ 2.0.0, blade.lock has 1.5.0"]);
    lab.replace("app/blade.toml", "version = \"2.0.0\" }", "version = \"1.0.0\" }");
    lab.replace("app/blade.toml", "/money\"", "/fork\"");
    refused(&lab, "app", &["money: blade.toml wants it from git+", "/fork, blade.lock has git+"]);
    lab.replace("app/blade.toml", "/fork\"", "/money\"");

    // One more dependency; then one less, which changes no build.
    let one = lab.read("app/blade.toml");
    lab.write("app/blade.toml", &(one.clone() + &lab.git_needs(&[("tax", "1.0.0")])));
    refused(&lab, "app", &["tax: blade.toml wants ≥ 1.0.0, blade.lock has none — run `blade update tax`"]);
    said(&lab.blade("app", &["update", "tax"]));
    lab.write("app/blade.toml", &one);
    assert_eq!(lab.run("app"), "money-1.5.0");
}

#[test]
fn a_package_that_is_missing_or_older_than_the_lock_stops_every_build() {
    let lab = Lab::store("absent");
    said(&lab.blade("store", &["sync"]));
    let (old, says) = (lab.read("store/blade.lock"), lab.run("store"));
    std::fs::rename(lab.0.join("store/pkg/money"), lab.0.join("kept")).unwrap();
    refused(&lab, "store", &["pkg/ does not match blade.lock:\n  money: ", "1.0.0 wants it, pkg/money is missing — run `blade sync`"]);
    said(&lab.blade("store", &["sync"]));
    assert_eq!(lab.run("store"), says);

    // A lock that came with a pull: `pkg/` still is what the old one said.
    said(&lab.blade("store", &["add", "money", &lab.0.join("money").display().to_string(), "1.5.0"]));
    let new = lab.read("store/blade.lock");
    lab.write("pulled/blade.toml", &lab.read("store/blade.toml"));
    lab.write("pulled/src/main.ok", &lab.read("store/src/main.ok"));
    lab.write("pulled/blade.lock", &old);
    lab.replace("pulled/blade.toml", "version = \"1.5.0\"", "version = \"1.0.0\"");
    lab.fails("pulled", &["run"]);
    said(&lab.blade("pulled", &["update"]));
    lab.write("pulled/blade.toml", &lab.read("store/blade.toml"));
    lab.write("pulled/blade.lock", &new);
    refused(&lab, "pulled", &["money: pkg/money is 1.2.0, blade.lock has 1.5.0 — run `blade sync`"]);
    // Without Blade's record (a `pkg/` from elsewhere) its manifest says the version.
    std::fs::remove_file(lab.0.join("pulled/pkg/.blade-installed")).unwrap();
    refused(&lab, "pulled", &["money: pkg/money is 1.2.0, blade.lock has 1.5.0 — run `blade sync`"]);
}

#[test]
fn a_build_looks_only_at_what_its_program_needs_and_needs_no_sources() {
    let lab = Lab::store("needs");
    let app = |name: &str, needs: Needs| format!("[apps.{name}]\n[apps.{name}.dependencies]\n{}", lab.git_needs(needs));
    let toml = format!("[module]\nname = \"sample\"\n\n{}\n{}", app("books", &[("money", "1.0.0")]), app("shop", &[("cart", "1.0.0")]));
    lab.write("twins/blade.toml", &toml);
    lab.write("twins/src/books.ok", &program("books", &["money"], "pkg"));
    lab.write("twins/src/shop.ok", &program("shop", &["cart"], "pkg"));
    said(&lab.blade("twins", &["sync"]));
    std::fs::remove_dir_all(lab.0.join("twins/pkg/tax")).unwrap();
    assert_eq!(said(&lab.blade("twins", &["run", "books"])), "money-1.0.0");
    assert!(lab.fails("twins", &["run", "shop"]).contains("tax: cart 1.0.0 wants it, pkg/tax is missing"));
    // A dependency of one app is the project's to import (#1466).
    said(&lab.blade("twins", &["sync"]));
    lab.write("twins/src/shop.ok", &program("shop", &["cart", "money"], "pkg"));
    assert_eq!(said(&lab.blade("twins", &["run", "shop"])), "cart-1.0.0/tax-1.0.0/money-1.0.0 | money-1.0.0");

    // A project that carries its pkg/ runs where its packages came from nowhere: no repository, no local directory.
    lab.write("near/core/blade.toml", &manifest("core", "1.0.0", ""));
    lab.write("near/core/src/api.ok", &Lab::module("core", "1.0.0", &[]));
    lab.write("near/facade/blade.toml", &manifest("facade", "1.0.0", "core = { path = \"../core\", version = \"1.0.0\" }\n"));
    lab.write("near/facade/src/api.ok", &Lab::module("facade", "1.0.0", &[("core", "1.0.0")]));
    lab.project("near/app", "facade = { path = \"../facade\", version = \"1.0.0\" }\n", &["facade"]);
    said(&lab.blade("near/app", &["sync"]));
    std::fs::rename(lab.0.join("near/app"), lab.0.join("moved")).unwrap();
    std::fs::remove_dir_all(lab.0.join("near")).unwrap();
    assert_eq!(lab.run("moved"), "facade-1.0.0/core-1.0.0");

    lab.project("plain", "", &[]);
    assert_eq!(lab.run("plain"), "nothing");
}

// ----- changes made in pkg/ (#1950) -----

#[test]
fn a_change_in_pkg_is_used_told_and_never_lost() {
    let lab = Lab::store("drift");
    said(&lab.blade("store", &["sync"]));
    let quiet = lab.blade("store", &["build"]);
    assert_eq!(text(&quiet.stderr), "");
    let api = "store/pkg/money/src/api.ok";
    let whole = lab.read(api);
    // As long as it was, so only the content says it.
    lab.replace(api, "money-1.2.0", "money-MINE!");
    let told = "blade: pkg/money (src/api.ok was changed) is not as it was installed; it is used as it is\n";
    for command in ["check", "build", "run", "update"] {
        let output = lab.blade("store", &[command]);
        assert!(output.status.success(), "{}", text(&output.stderr));
        assert!(text(&output.stderr).contains(told), "blade {command}: {}", text(&output.stderr));
    }
    assert_eq!(lab.run("store"), "cart-1.0.0/tax-1.0.0/money-MINE! | ledger-1.0.0/money-MINE!");
    let before = lab.state("store");
    let repository = lab.0.join("money").display().to_string();
    for args in [&["sync"][..], &["add", "money", &repository, "1.5.0"]] {
        let error = lab.fails("store", args);
        assert!(error.contains("pkg/money has local changes (src/api.ok differs from blade.lock)"), "{error}");
        assert_eq!(lab.state("store"), before, "{args:?}");
    }

    // Blade's record names the file without the repository.
    std::fs::rename(lab.0.join("money"), lab.0.join("away")).unwrap();
    lab.write(api, &whole);
    lab.write("store/pkg/money/.DS_Store", "the system's");
    assert_eq!(text(&lab.blade("store", &["build"]).stderr), "");
    for (change, detail) in [("store/pkg/money/src/more.ok", "src/more.ok was added"), ("store/pkg/money/NOTES", "NOTES was added")] {
        lab.write(change, "module money/more;\n");
        let error = text(&lab.blade("store", &["build"]).stderr);
        assert!(error.contains(&format!("pkg/money ({detail})")), "{error}");
        std::fs::remove_file(lab.0.join(change)).unwrap();
    }
    std::fs::remove_file(lab.0.join("store/pkg/tax/blade.toml")).unwrap();
    let error = text(&lab.blade("store", &["build"]).stderr);
    assert!(error.contains("pkg/tax (blade.toml was removed)"), "{error}");
}

/// A record of a Blade that kept no digests names the package alone, and the next install completes it.
#[test]
fn an_earlier_record_still_tells_a_changed_package() {
    let lab = Lab::store("record");
    said(&lab.blade("store", &["sync"]));
    let record = lab.read("store/pkg/.blade-installed");
    assert!(record.starts_with(&lab.read("store/blade.lock")) && record.contains("[files.\"money\"]"), "{record}");
    lab.write("store/pkg/.blade-installed", &lab.read("store/blade.lock"));
    lab.replace("store/pkg/money/src/api.ok", "1.2.0", "CUSTOM");
    let output = lab.blade("store", &["build"]);
    assert!(text(&output.stderr).starts_with("blade: pkg/money is not as it was installed;"), "{}", text(&output.stderr));
    lab.replace("store/pkg/money/src/api.ok", "CUSTOM", "1.2.0");
    assert_eq!(said(&lab.blade("store", &["sync"])), "dependencies are up to date");
    assert_eq!(lab.read("store/pkg/.blade-installed"), record);
}

// ----- who may import what (#1951) -----

#[test]
fn one_file_has_one_answer_however_its_path_is_written() {
    let lab = Lab::store("paths");
    said(&lab.blade("store", &["sync"]));
    let error = format!("\"money\" is not a dependency: add it to [dependencies] in {}", lab.0.join("store/blade.toml").display());
    let inside = lab.0.join("store/pkg").display().to_string();
    for pkg in ["pkg", "../pkg", "./../pkg", "../src/../pkg", &inside] {
        lab.write("store/src/main.ok", &program("sample", &["money"], pkg));
        assert!(lab.fails("store", &["check"]).contains(&error), "{pkg}");
        lab.write("store/src/main.ok", &program("sample", &["ledger"], pkg));
        assert_eq!(lab.run("store"), "ledger-1.0.0/money-1.2.0", "{pkg}");
    }
    // A whole folder, a link to the file, and a module beside the program.
    lab.write("store/src/main.ok", "module sample;\nimport \"../pkg/money/src/*\" take Money;\nmain() is int { 0; }\n");
    assert!(lab.fails("store", &["check"]).contains(&error));
    std::os::unix::fs::symlink("../pkg/money/src/api.ok", lab.0.join("store/src/link.ok")).unwrap();
    lab.write("store/src/main.ok", "module sample;\nimport \"link\" take Money;\nmain() is int { 0; }\n");
    assert!(lab.fails("store", &["check"]).contains(&error));
    std::fs::remove_file(lab.0.join("store/src/link.ok")).unwrap();
    lab.write("store/src/side.ok", "module side;\nimport \"../pkg/money/src/api\" take Money;\nobject Side { Side(); }\n");
    lab.write("store/src/main.ok", "module sample;\nimport \"side\" take Side;\nmain() is int { 0; }\n");
    let output = lab.fails("store", &["check"]);
    assert!(output.contains(&error) && output.contains("src/side.ok:2:8"), "{output}");
}

#[test]
fn a_package_imports_its_own_files_and_what_it_declares() {
    let lab = Lab::new("own");
    lab.release("money", "1.0.0", &[]);
    // Its own module by a relative path, and another package's without declaring it.
    lab.write("sly/src/parts/inner.ok", "module sly/inner;\nimport \"../names\" take Names;\nobject Inner { Inner(); text() is string { Names().text(); } }\n");
    lab.write("sly/src/names.ok", "module sly/names;\nobject Names { Names(); text() is string { \"sly\"; } }\n");
    let good = "module sly/api;\nimport \"parts/inner\" take Inner;\nobject Sly { Sly(); label() is string { Inner().text(); } }\n";
    lab.release_as("sly", "1.0.0", "", good);
    let bad = good.replace("module sly/api;\n", "module sly/api;\nimport \"../../money/src/api\" take Money;\n");
    lab.release_as("sly", "1.1.0", "", &bad);
    for (min, project) in [("1.0.0", "fair"), ("1.1.0", "unfair")] {
        lab.project(project, &lab.git_needs(&[("sly", min), ("money", "1.0.0")]), &["sly", "money"]);
        said(&lab.blade(project, &["sync"]));
    }
    assert_eq!(lab.run("fair"), "sly | money-1.0.0");
    let error = lab.fails("unfair", &["check"]);
    let sly = lab.0.join("unfair/pkg/sly/blade.toml");
    assert!(error.contains(&format!("\"money\" is not a dependency: add it to [dependencies] in {}", sly.display())), "{error}");

    // A file another project lends, and a directory named pkg where there is no project, are nobody's package.
    lab.write("lent/src/api.ok", &Lab::module("lent", "1.0.0", &[]));
    lab.project("borrows", "", &[]);
    lab.write("borrows/src/main.ok", &program("sample", &["lent"], "../.."));
    assert_eq!(lab.run("borrows"), "lent-1.0.0");
}

/// `acme/web` lies inside `acme` and is another package; each has its own dependencies (#2033).
#[test]
fn names_with_a_slash_are_packages_of_their_own() {
    let lab = Lab::new("slash");
    lab.release("money", "1.0.0", &[]);
    let acme = |name: &str, needs: Needs| {
        lab.write(&format!("repos/{name}/blade.toml"), &manifest(name, "1.0.0", &lab.git_needs(needs)));
        lab.write(&format!("repos/{name}/src/api.ok"), &Lab::module(name, "1.0.0", needs));
    };
    acme("acme", &[]);
    // A project of its own inside a package stays one.
    lab.write("repos/acme/examples/demo/blade.toml", &manifest("demo", "1.0.0", ""));
    lab.tag("repos/acme", "1.0.0");
    lab.write("elsewhere/web/blade.toml", &manifest("acme/web", "1.0.0", &lab.git_needs(&[("money", "1.0.0")])));
    lab.write("elsewhere/web/src/api.ok", &Lab::module("acme/web", "1.0.0", &[("money", "1.0.0")]));
    lab.tag("elsewhere/web", "1.0.0");
    let from = |name: &str, dir: &str| format!("\"{name}\" = {{ git = \"{}\", version = \"1.0.0\" }}\n", lab.0.join(dir).display());
    let both = from("acme", "repos/acme") + &from("acme/web", "elsewhere/web");
    lab.project("both", &both, &["acme", "acme/web"]);
    said(&lab.blade("both", &["sync"]));
    assert_eq!(lab.run("both"), "acme-1.0.0 | acme/web-1.0.0/money-1.0.0");
    assert_eq!(text(&lab.blade("both", &["build"]).stderr), "", "nested packages are not changes of `acme`");

    // `acme` alone does not give what lies in `pkg/acme/web`.
    lab.release("keeper", "1.0.0", &[]);
    lab.release_as("keeper", "1.1.0", &from("acme/web", "elsewhere/web"), &Lab::module("keeper", "1.1.0", &[("acme/web", "1.0.0")]));
    let needs = from("acme", "repos/acme") + &lab.git_needs(&[("keeper", "1.1.0")]);
    lab.project("outer", &needs, &["acme", "acme/web"]);
    said(&lab.blade("outer", &["sync"]));
    assert!(lab.fails("outer", &["check"]).contains("\"acme/web\" is not a dependency"));
    lab.write("outer/src/main.ok", &program("sample", &["acme", "keeper"], "pkg"));
    assert_eq!(lab.run("outer"), "acme-1.0.0 | keeper-1.1.0/acme/web-1.0.0/money-1.0.0");
}

// ----- what an install leaves as it was (#1952) -----

#[test]
fn a_refused_install_leaves_every_byte() {
    let lab = Lab::store("refused");
    said(&lab.blade("store", &["sync"]));
    let before = lab.state("store");
    lab.release_as("local", "1.0.0", "money = { path = \"../money\", version = \"1.0.0\" }\n", &Lab::module("local", "1.0.0", &[]));
    git(&lab.0, &["clone", "-q", "money", "fork"]);
    let forked = format!("money = {{ git = \"{}\", version = \"1.2.0\" }}\n", lab.0.join("fork").display());
    lab.release_as("forked", "1.0.0", &forked, &Lab::module("forked", "1.0.0", &[("money", "1.2.0")]));
    for (name, expected) in [
        ("local", "dependency \"money\" of a git package uses a local path"),
        ("forked", "\"money\" comes from two sources:"),
        ("nowhere", "git ls-remote"),
    ] {
        let repository = lab.0.join(name).display().to_string();
        let error = lab.fails("store", &["add", name, &repository, "1.0.0"]);
        assert!(error.contains(expected), "{name}: {error}");
        assert_eq!(lab.state("store"), before, "{name}");
    }
}

#[test]
fn without_its_repositories_a_project_runs_and_says_what_it_cannot_restore() {
    let lab = Lab::store("offline");
    said(&lab.blade("store", &["sync"]));
    for name in ["cart", "ledger", "money", "tax"] {
        std::fs::rename(lab.0.join(name), lab.0.join(format!("{name}-away"))).unwrap();
    }
    assert_eq!(said(&lab.blade("store", &["sync"])), "dependencies are up to date");
    assert_eq!(lab.run("store"), "cart-1.0.0/tax-1.0.0/money-1.2.0 | ledger-1.0.0/money-1.2.0");
    std::fs::remove_dir_all(lab.0.join("store/pkg/money")).unwrap();
    let before = lab.state("store");
    let error = lab.fails("store", &["sync"]);
    assert!(error.contains("git clone") && error.contains("/money"), "{error}");
    assert_eq!(lab.state("store"), before);
    std::fs::rename(lab.0.join("money-away"), lab.0.join("money")).unwrap();
    assert_eq!(said(&lab.blade("store", &["sync"])), "+ money 1.2.0");
    assert_eq!(lab.run("store"), "cart-1.0.0/tax-1.0.0/money-1.2.0 | ledger-1.0.0/money-1.2.0");
}

// ----- packages from a directory (#1953, #1954, #1955) -----

/// `facade` → `corelib` in directories beside the project `local`, which uses `facade`.
fn neighbours(name: &str) -> Lab {
    let lab = Lab::new(name);
    lab.write("corelib/blade.toml", &manifest("corelib", "1.0.0", ""));
    lab.write("corelib/src/api.ok", &Lab::module("corelib", "1.0.0", &[]));
    lab.write("facade/blade.toml", &manifest("facade", "1.0.0", "corelib = { path = \"../corelib\", version = \"1.0.0\" }\n"));
    lab.write("facade/src/api.ok", &Lab::module("facade", "1.0.0", &[("corelib", "1.0.0")]));
    lab.project("local", "facade = { path = \"../facade\", version = \"1.0.0\" }\n", &["facade"]);
    said(&lab.blade("local", &["sync"]));
    lab
}

#[test]
fn what_tools_make_in_a_directory_is_no_part_of_the_package() {
    let lab = neighbours("made");
    let before = lab.state("local");
    for made in ["target/test.bin", "target/generated.txt", "pkg/left/src/a.ok", "blade.lock", ".DS_Store", "src/.DS_Store", ".git/HEAD"] {
        lab.write(&format!("corelib/{made}"), "made");
        assert_eq!(text(&lab.blade("local", &["build"]).stderr), "", "{made}");
        assert_eq!(said(&lab.blade("local", &["sync"])), "dependencies are up to date", "{made}");
        assert_eq!(lab.state("local"), before, "{made}");
    }

    // Everything else is: what a program reads, what a licence says, what the tools of its author read.
    for own in ["resources/words.txt", "LICENSE", ".editorconfig", "docs/target/page.md", "target/generated/corelib/page.ok"] {
        lab.write(&format!("corelib/{own}"), "module corelib/page;\n");
        let told = text(&lab.blade("local", &["build"]).stderr);
        assert_eq!(told, format!("blade: ../corelib ({own} was added) is not what pkg/corelib was made from; run `blade sync` to take it over\n"));
        assert_eq!(said(&lab.blade("local", &["sync"])), "~ corelib 1.0.0 (files changed)", "{own}");
        assert!(lab.0.join("local/pkg/corelib").join(own).is_file(), "{own}");
    }
    assert!(!lab.0.join("local/pkg/corelib/target/test.bin").exists());
}

/// A commit is the package, with a `target/` that somebody put there on purpose, and its checksum does not change.
#[test]
fn a_commit_is_taken_whole() {
    let lab = Lab::new("whole");
    lab.write("money/target/table.txt", "one");
    lab.write("money/blade.lock", "");
    lab.release("money", "1.0.0", &[]);
    lab.project("app", &lab.git_needs(&[("money", "1.0.0")]), &["money"]);
    said(&lab.blade("app", &["sync"]));
    assert_eq!(lab.read("app/pkg/money/target/table.txt"), "one");
    assert!(lab.0.join("app/pkg/money/blade.lock").is_file());
}

/// A lock and a `pkg/` of a Blade that took everything are put right by one sync, and lose nothing of the user's.
#[test]
fn a_copy_with_build_output_is_replaced_by_one_sync() {
    let lab = neighbours("older");
    let clean = lab.state("local");
    lab.write("corelib/target/test.bin", "made");
    lab.write("local/pkg/corelib/target/test.bin", "made");
    let (lock, record) = (lab.read("local/blade.lock"), lab.read("local/pkg/.blade-installed"));
    let corelib = Lock::read(&lab.0.join("local")).unwrap().packages["corelib"].checksum.clone();
    // The checksum of the whole tree, which a commit still has.
    for file in ["blade.toml", "src/api.ok", "target/test.bin"] {
        lab.write(&format!("whole/corelib/{file}"), &lab.read(&format!("local/pkg/corelib/{file}")));
    }
    lab.tag("whole/corelib", "1.0.0");
    lab.project("donor", &format!("corelib = {{ git = \"{}\", version = \"1.0.0\" }}\n", lab.0.join("whole/corelib").display()), &["corelib"]);
    said(&lab.blade("donor", &["sync"]));
    let all = Lock::read(&lab.0.join("donor")).unwrap().packages["corelib"].checksum.clone();
    assert_ne!(all, corelib);
    lab.write("local/blade.lock", &lock.replace(&corelib, &all));
    lab.write("local/pkg/.blade-installed", &record[..record.find("\n[files.").unwrap()].replace(&corelib, &all));
    assert_eq!(text(&lab.blade("local", &["build"]).stderr), "");
    assert_eq!(said(&lab.blade("local", &["sync"])), "~ corelib 1.0.0 (files changed)");
    assert_eq!(lab.state("local"), clean);
}

/// The next build after a change in the package's directory says that it still uses the copy, however deep the package is.
#[test]
fn a_change_in_a_packages_directory_is_told_until_it_is_taken_over() {
    let lab = neighbours("joint");
    lab.replace("corelib/src/api.ok", "1.0.0", "JOINT");
    let told = "blade: ../corelib (src/api.ok was changed) is not what pkg/corelib was made from; run `blade sync` to take it over\n";
    for command in ["check", "build", "run"] {
        let output = lab.blade("local", &[command]);
        assert!(output.status.success());
        assert_eq!(text(&output.stderr), told, "blade {command}");
    }
    assert_eq!(lab.run("local"), "facade-1.0.0/corelib-1.0.0");
    assert_eq!(said(&lab.blade("local", &["sync"])), "~ corelib 1.0.0 (files changed)");
    let quiet = lab.blade("local", &["run"]);
    assert_eq!((text(&quiet.stderr), said(&quiet)), (String::new(), "facade-1.0.0/corelib-JOINT".to_string()));

    // Moved together, the project finds its neighbours; without them it has its copy and nothing to say.
    std::fs::create_dir(lab.0.join("moved")).unwrap();
    for name in ["local", "facade", "corelib"] {
        std::fs::rename(lab.0.join(name), lab.0.join("moved").join(name)).unwrap();
    }
    assert_eq!(text(&lab.blade("moved/local", &["run"]).stderr), "");
    std::fs::remove_file(lab.0.join("moved/corelib/src/api.ok")).unwrap();
    assert!(text(&lab.blade("moved/local", &["build"]).stderr).contains("../corelib (src/api.ok was removed)"));
    std::fs::remove_dir_all(lab.0.join("moved/corelib")).unwrap();
    std::fs::remove_dir_all(lab.0.join("moved/facade")).unwrap();
    assert_eq!(text(&lab.blade("moved/local", &["run"]).stderr), "");
}

// ----- what is wrong in a package (#1958) -----

/// The compiler's own message, where the file is in the package and how the project came to it; no scratch directory is named.
#[test]
fn a_package_that_does_not_parse_is_told_as_the_compiler_tells_it() {
    let lab = neighbours("parse");
    let before = lab.state("local");
    lab.write("corelib/src/bad.ok", "module corelib/bad;\nobject Broken {\n    cap Spec {\n    }\n}\n");
    let expected = "src/bad.ok:3:5: syntax error at \"cap\": Replace 'cap' with 'shows' to declare a view.\n";
    let chain = "\n  sample → facade 1.0.0 → corelib\n";
    let error = lab.fails("local", &["sync"]);
    assert!(error.contains(&format!("corelib 1.0.0 (path+../corelib): {expected}")) && error.ends_with(chain), "{error}");
    assert_eq!(lab.state("local"), before);

    // The first install of a project, and a package from git, say the same.
    std::fs::remove_file(lab.0.join("local/blade.lock")).unwrap();
    let first = lab.fails("local", &["sync"]);
    assert_eq!(first, error);
    lab.release("money", "1.0.0", &[]);
    lab.write("money/src/bad.ok", "module money/bad; object Broken {");
    lab.release("money", "1.1.0", &[]);
    lab.release("tax", "1.0.0", &[("money", "1.1.0")]);
    lab.project("app", &lab.git_needs(&[("tax", "1.0.0")]), &["tax"]);
    let error = lab.fails("app", &["sync"]);
    assert!(error.contains("money v1.1.0 (git+") && error.contains("): src/bad.ok:1:34: syntax error"), "{error}");
    assert!(error.ends_with("\n  sample → tax 1.0.0 → money\n"), "{error}");
    // The checkout it was read from is nobody's business.
    assert!(!error.contains("package-"), "{error}");
    assert!(!lab.0.join("app/blade.lock").exists() && !lab.0.join("app/pkg").exists());
}

/// What okkama-sql-migrate 0.2.0 meets (#1960): a package written for another Okkama. What does not parse is refused at install; a module
/// of std that is not there any more is found by the program that needs it, in the file of the package that asks.
#[test]
fn a_package_for_another_okkama_stops_where_it_does_not_fit() {
    let lab = neighbours("another");
    let good = lab.read("corelib/src/api.ok");
    lab.write("corelib/src/stored.ok", "module corelib/stored;\nimport \"db/connection\" take DbConnection;\nobject Stored { Stored(); }\n");
    assert_eq!(said(&lab.blade("local", &["sync"])), "~ corelib 1.0.0 (files changed)");
    // Nobody reads that file yet.
    assert_eq!(lab.run("local"), "facade-1.0.0/corelib-1.0.0");
    lab.write("corelib/src/api.ok", &good.replace("module corelib/api;\n", "module corelib/api;\nimport \"stored\" take Stored;\n"));
    said(&lab.blade("local", &["sync"]));
    for command in ["check", "build", "run"] {
        let output = lab.blade("local", &[command]);
        let all = text(&output.stdout) + &text(&output.stderr);
        assert!(!output.status.success() && all.contains("pkg/corelib/src/stored.ok:2:1: semantic error: Import \"db/connection\" not found"), "{command}: {all}");
    }
}

// ----- blade sync --check (#1957) -----

/// `blade sync --check` of `project` fails with every one of `expected`, and leaves the project as it is.
fn differs(lab: &Lab, project: &str, expected: &[&str]) {
    let before = (lab.state(project), lab.0.join(project).join("target").exists());
    let error = lab.fails(project, &["sync", "--check"]);
    for part in expected {
        assert!(error.contains(part), "no {part:?} in {error}");
    }
    assert_eq!((lab.state(project), lab.0.join(project).join("target").exists()), before);
}

#[test]
fn a_check_says_what_sync_would_do_and_does_nothing() {
    const SAME: &str = "dependencies are up to date";
    let lab = Lab::store("verify");
    differs(&lab, "store", &["is not installed (there is no blade.lock); run `blade sync`"]);
    said(&lab.blade("store", &["sync"]));
    let (good, lock) = (lab.state("store"), lab.read("store/blade.lock"));
    // Where the packages came from is not asked: a project with its pkg/ is checked without a network.
    for package in ["cart", "tax", "ledger", "money"] {
        std::fs::rename(lab.0.join(package), lab.0.join(format!("{package}-away"))).unwrap();
    }
    assert_eq!(said(&lab.blade("store", &["sync", "--check"])), SAME);
    assert_eq!(lab.state("store"), good);
    assert!(!lab.0.join("store/target").exists());

    // What a build stops at.
    std::fs::rename(lab.0.join("store/pkg/money"), lab.0.join("kept")).unwrap();
    differs(&lab, "store", &["pkg/money is missing — run `blade sync`"]);
    std::fs::rename(lab.0.join("kept"), lab.0.join("store/pkg/money")).unwrap();

    // What a build only tells, or does not look at: all of it at once.
    let source = lab.read("store/pkg/money/src/api.ok");
    lab.write("store/pkg/money/src/api.ok", &format!("{source}\n"));
    lab.write("store/pkg/mine/note.txt", "mine");
    differs(&lab, "store", &["money: the files of pkg/money are not those blade.lock has (src/api.ok was changed)", "pkg/mine is not in blade.lock"]);
    std::fs::remove_dir_all(lab.0.join("store/pkg/mine")).unwrap();
    // The lock is the measure, not the record beside the files: without it the change is still one.
    let record = lab.read("store/pkg/.blade-installed");
    std::fs::remove_file(lab.0.join("store/pkg/.blade-installed")).unwrap();
    differs(&lab, "store", &["money: the files of pkg/money are not those blade.lock has\n"]);
    lab.write("store/pkg/.blade-installed", &record);
    lab.write("store/pkg/money/src/api.ok", &source);
    assert_eq!(said(&lab.blade("store", &["sync", "--check"])), SAME);

    // A package that nothing asks for any more.
    lab.write("store/blade.toml", &manifest("sample", "1.0.0", &lab.git_needs(&[("cart", "1.0.0")])));
    differs(&lab, "store", &["ledger: no longer required — run `blade update`"]);
    assert_eq!(lab.read("store/blade.lock"), lock);

    assert!(lab.fails("store", &["sync", "--chek"]).starts_with("blade — "));
}

#[test]
fn a_check_knows_packages_from_directories_and_projects_without_packages() {
    let lab = neighbours("verify-near");
    assert_eq!(said(&lab.blade("local", &["sync", "--check"])), "dependencies are up to date");
    lab.write("corelib/src/more.ok", "module corelib/more;\n");
    differs(&lab, "local", &["../corelib (src/more.ok was added) is not what pkg/corelib was made from — run `blade sync`"]);
    std::fs::remove_dir_all(lab.0.join("corelib")).unwrap();
    assert_eq!(said(&lab.blade("local", &["sync", "--check"])), "dependencies are up to date");

    lab.project("plain", "", &[]);
    assert_eq!(said(&lab.blade("plain", &["sync", "--check"])), "dependencies are up to date");
    assert_eq!(lab.state("plain").len(), 1);
}

// ----- several apps of one project (#1466, #1956) -----

#[test]
fn apps_share_one_installation_and_each_builds_from_what_it_imports() {
    let lab = Lab::store("apps");
    let app = |name: &str, needs: Needs| format!("[apps.{name}.dependencies]\n{}", lab.git_needs(needs));
    let toml = |books: Needs, shop: Needs| format!("[module]\nname = \"sample\"\n\n{}\n{}", app("books", books), app("shop", shop));
    lab.write("twins/blade.toml", &toml(&[("money", "1.0.0")], &[("cart", "1.0.0")]));
    // Both read a module of the project that imports what only `books` declares: declared once, a package is the project's.
    let shared = "module prices;\nimport \"pkg/money/src/api\" take Money;\nobject Price { Price(); text() is string { \"price \" + Money().label(); } }\n";
    let entry = |name: &str, used: &str, says: &str| {
        format!("module {name};\nimport \"src/prices\" take Price;\nimport \"io/stdout\" take Stdout;\n{used}main() is int {{ Stdout().writeln({says}); 0; }}\n")
    };
    lab.write("twins/src/prices.ok", shared);
    lab.write("twins/src/books.ok", &entry("books", "", "Price().text()"));
    lab.write("twins/src/shop.ok", &entry("shop", "import \"pkg/cart/src/api\" take Cart;\n", "Price().text() + \" \" + Cart().label()"));
    said(&lab.blade("twins", &["sync"]));
    assert_eq!(said(&lab.blade("twins", &["run", "books"])), "price money-1.0.0");
    assert!(said(&lab.blade("twins", &["run", "shop"])).starts_with("price money-1.0.0 cart-1.0.0"));
    said(&lab.blade("twins", &["check", "--all"]));

    // A package that does not compile stops the app that reads it, alone or among all, and no other.
    let tax = lab.read("twins/pkg/tax/src/api.ok");
    lab.write("twins/pkg/tax/src/api.ok", "module tax/api; object {");
    assert_eq!(said(&lab.blade("twins", &["run", "books"])), "price money-1.0.0");
    for args in [["check", "shop"], ["check", "--all"]] {
        assert!(lab.fails("twins", &args).contains("pkg/tax/src/api.ok:1:"), "{args:?}");
    }
    lab.write("twins/pkg/tax/src/api.ok", &tax);

    // An import of a package that nobody declares is an error of the app that has it.
    lab.write("twins/src/shop.ok", &entry("shop", "import \"pkg/stamps/src/api\" take Stamps;\n", "Stamps().label()"));
    let error = lab.fails("twins", &["check", "shop"]);
    assert!(error.contains("stamps"), "{error}");
    assert_eq!(said(&lab.blade("twins", &["run", "books"])), "price money-1.0.0");

    // One installation: a minimum of one app is met for all, and two majors cannot be.
    lab.write("twins/blade.toml", &toml(&[("money", "1.5.0")], &[("cart", "1.0.0")]));
    said(&lab.blade("twins", &["update"]));
    assert_eq!(said(&lab.blade("twins", &["run", "books"])), "price money-1.5.0");
    lab.write("twins/blade.toml", &toml(&[("money", "2.0.0")], &[("cart", "1.0.0")]));
    let before = lab.state("twins");
    let error = lab.fails("twins", &["update"]);
    assert!(error.contains("money") && error.contains("2.0.0") && error.contains("1."), "{error}");
    assert_eq!(lab.state("twins"), before);

    // `add` moves a package where it is declared; `remove` takes it from every app, and what only it needed with it.
    lab.write("twins/blade.toml", &toml(&[("money", "1.0.0")], &[("cart", "1.0.0"), ("ledger", "1.0.0")]));
    said(&lab.blade("twins", &["update"]));
    said(&lab.blade("twins", &["add", "money", &lab.0.join("money").display().to_string(), "1.5.0"]));
    let moved = lab.read("twins/blade.toml");
    assert!(moved.contains("version = \"1.5.0\"") && !moved.contains("\n[dependencies]"), "{moved}");
    said(&lab.blade("twins", &["remove", "cart"]));
    assert!(!lab.read("twins/blade.toml").contains("cart") && !lab.0.join("twins/pkg/cart").exists() && !lab.0.join("twins/pkg/tax").exists());
    assert!(lab.0.join("twins/pkg/ledger").exists() && lab.0.join("twins/pkg/money").exists());
}

// ----- blade tree (#1961) and blade why (#1962) -----

/// What a command that only reads says, with the directory of the lab as `LAB`.
fn shown(lab: &Lab, project: &str, args: &[&str]) -> String {
    let before = lab.state(project);
    let output = lab.blade(project, args);
    assert_eq!(text(&output.stderr), "", "{args:?}");
    assert_eq!(lab.state(project), before);
    text(&output.stdout).replace(&lab.0.display().to_string(), "LAB")
}

#[test]
fn a_tree_shows_each_package_once_in_full() {
    let lab = Lab::store("tree");
    assert!(lab.fails("store", &["tree"]).contains("run `blade sync`"));
    said(&lab.blade("store", &["sync"]));
    let expected = "sample\n\
        ├── cart 1.0.0 (LAB/cart)\n\
        │   └── tax 1.0.0 (LAB/tax)\n\
        │       └── money 1.2.0 (LAB/money)\n\
        └── ledger 1.0.0 (LAB/ledger)\n    \
            └── money 1.2.0 (above)\n";
    assert_eq!(shown(&lab, "store", &["tree"]), expected);

    lab.project("plain", "", &[]);
    assert_eq!(shown(&lab, "plain", &["tree"]), "sample\nno dependencies\n");
    // Directories, and packages that ask for each other.
    lab.write("left/blade.toml", &manifest("left", "1.0.0", "right = { path = \"../right\", version = \"1.0.0\" }\n"));
    lab.write("left/src/api.ok", "module left/api;\n");
    lab.write("right/blade.toml", &manifest("right", "1.1.0", "left = { path = \"../left\", version = \"1.0.0\" }\n"));
    lab.write("right/src/api.ok", "module right/api;\n");
    lab.project("ring", "left = { path = \"../left\", version = \"1.0.0\" }\n", &[]);
    said(&lab.blade("ring", &["sync"]));
    assert_eq!(shown(&lab, "ring", &["tree"]), "sample\n└── left 1.0.0 (../left)\n    └── right 1.1.0 (../right)\n        └── left 1.0.0 (above)\n");
    assert_eq!(shown(&lab, "ring", &["why", "left"]), "left 1.0.0 (../left)\n  sample → left ≥ 1.0.0\n  sample → left 1.0.0 → right 1.1.0 → left ≥ 1.0.0\n");

    // One app of several: what its own build looks at.
    let app = |name: &str, needs: Needs| format!("[apps.{name}.dependencies]\n{}", lab.git_needs(needs));
    lab.write("twins/blade.toml", &format!("[module]\nname = \"sample\"\n\n{}\n{}", app("books", &[("money", "1.0.0")]), app("shop", &[("cart", "1.0.0")])));
    said(&lab.blade("twins", &["sync"]));
    assert_eq!(shown(&lab, "twins", &["tree", "books"]), "books\n└── money 1.0.0 (LAB/money)\n");
    assert_eq!(shown(&lab, "twins", &["tree"]).lines().count(), 5);
    assert!(lab.fails("twins", &["tree", "nobody"]).contains("nobody"));
}

#[test]
fn why_names_who_asks_and_what_holds_the_version() {
    let lab = Lab::store("why");
    said(&lab.blade("store", &["sync"]));
    let asked = "money 1.2.0 (LAB/money)\n  sample → cart 1.0.0 → tax 1.0.0 → money ≥ 1.0.0\n";
    assert_eq!(shown(&lab, "store", &["why", "money"]), format!("{asked}  sample → ledger 1.0.0 → money ≥ 1.2.0\n"));
    assert_eq!(shown(&lab, "store", &["why", "cart"]), "cart 1.0.0 (LAB/cart)\n  sample → cart ≥ 1.0.0\n");
    assert!(lab.fails("store", &["why", "stamps"]).contains("nothing in this project depends on \"stamps\""));

    // The lock keeps what was chosen for a package that has left.
    said(&lab.blade("store", &["remove", "ledger"]));
    let kept = "1.0.0 would do; blade.lock has 1.2.0, the lowest there was or one that was needed before. `blade update money` chooses again\n";
    assert_eq!(shown(&lab, "store", &["why", "money"]), format!("{asked}{kept}"));
    said(&lab.blade("store", &["update", "money"]));
    assert_eq!(shown(&lab, "store", &["why", "money"]), asked.replace("money 1.2.0", "money 1.0.0"));
}

// ----- blade outdated, and which way each command moves a version (#1963) -----

#[test]
fn outdated_names_newer_releases_and_only_add_raises_a_minimum() {
    let lab = Lab::store("outdated");
    let url = lab.0.join("money").display().to_string();
    said(&lab.blade("store", &["sync"]));
    assert_eq!(shown(&lab, "store", &["outdated"]), "money 1.2.0 → 1.5.0, 2.0.0 (another major)\n");
    // A release changes nothing by itself, and `update` chooses the lowest version again, not the newest.
    lab.release("tax", "1.1.0", &[("money", "1.0.0")]);
    assert_eq!(shown(&lab, "store", &["outdated"]), "money 1.2.0 → 1.5.0, 2.0.0 (another major)\ntax 1.0.0 → 1.1.0\n");
    for command in ["sync", "update"] {
        assert_eq!(said(&lab.blade("store", &[command])), "dependencies are up to date");
    }
    // Down when less is asked for, and named; up when `add` raises the minimum.
    said(&lab.blade("store", &["remove", "ledger"]));
    assert!(lab.read("store/blade.lock").contains("version = \"1.2.0\""));
    assert_eq!(said(&lab.blade("store", &["update", "money"])), "~ money 1.2.0 -> 1.0.0");
    assert_eq!(said(&lab.blade("store", &["add", "money", &url, "1.5.0"])), "~ money 1.0.0 -> 1.5.0");
    assert_eq!(shown(&lab, "store", &["outdated"]), "money 1.5.0 → 2.0.0 (another major)\ntax 1.0.0 → 1.1.0\n");

    // A repository that does not answer hides no other.
    std::fs::rename(lab.0.join("tax"), lab.0.join("tax-away")).unwrap();
    let output = lab.blade("store", &["outdated"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "money 1.5.0 → 2.0.0 (another major)\n");
    assert!(text(&output.stderr).starts_with("blade: tax: "));

    let near = neighbours("outdated-near");
    assert_eq!(shown(&near, "local", &["outdated"]), "no newer versions\n");
}

/// A package that is installed as its tag names it is not cloned again (#1966): here its repository has its tags and nothing else.
#[test]
fn what_is_installed_as_tagged_is_not_fetched_again() {
    let lab = Lab::store("again");
    said(&lab.blade("store", &["sync"]));
    lab.release("stamps", "1.0.0", &[]);
    for package in ["cart", "tax", "ledger", "money"] {
        let objects = lab.0.join(package).join(".git/objects");
        std::fs::remove_dir_all(&objects).unwrap();
        std::fs::create_dir(&objects).unwrap();
    }
    assert_eq!(said(&lab.blade("store", &["update"])), "dependencies are up to date");
    assert_eq!(said(&lab.blade("store", &["add", "stamps", &lab.0.join("stamps").display().to_string()])), "+ stamps 1.0.0");
    assert_eq!(said(&lab.blade("store", &["remove", "stamps"])), "- stamps 1.0.0");
    assert_eq!(said(&lab.blade("store", &["sync", "--check"])), "dependencies are up to date");
    // What has to be fetched still is, and a repository that cannot give it is an error that changes nothing.
    let before = lab.state("store");
    assert!(lab.fails("store", &["add", "money", &lab.0.join("money").display().to_string(), "1.5.0"]).contains("git "));
    assert_eq!(lab.state("store")[Path::new("blade.lock")], before[Path::new("blade.lock")]);
}
