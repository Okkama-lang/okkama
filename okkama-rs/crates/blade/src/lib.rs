//! Core library for the Blade command-line tool.

pub mod install;
pub mod generate;
pub mod graph;
pub mod lock;
pub mod manifest;
mod native;
pub mod project;
pub mod suite;
mod supervise;
mod toolchain;
pub mod version;

use std::{io::Write, process::ExitCode};
use std::path::PathBuf;

use install::Report;

/// Help text shared by Blade command-line front ends.
pub const HELP: &str = "\
blade — Blade command-line tool

USAGE:
    blade new NAME                   create the project NAME in a new directory
                                     NAME (never over an existing one)
    blade add NAME GIT [MIN]         depend on the package in the git repository
                                     GIT, version MIN or later (default: its
                                     newest tag), and install it; adding NAME
                                     again with another MIN moves it where it
                                     is declared ([dependencies] or apps' own)
    blade sync                       install exactly what blade.lock records into
                                     pkg/; without blade.lock, resolve and write it
    blade sync --check               only say whether pkg/ and blade.lock are as
                                     blade sync leaves them, and if not, what
                                     differs (exit code 2); writes, fetches and
                                     runs nothing
    blade update [NAME...]           choose the versions of NAMEs again, the others
                                     staying where they are; without NAME, of
                                     everything: the lowest that meet every
                                     minimum, not the newest
    blade outdated                   ask the repositories which packages have newer
                                     versions; changes nothing (to take one:
                                     blade add NAME GIT MIN)
    blade remove NAME                drop a dependency (from [dependencies] and
                                     every app) and what only it needed
    blade tree [APP]                 show what the project, or one app of it,
                                     depends on: each package under those that
                                     ask for it, with its version and source
    blade why NAME                   show who asks for the package NAME, and for
                                     which version
    blade generate                   run code generators declared by [[generate]]
    blade test [APP|--all]           generate, then run every test of the project,
                                     the files found under its root, one module
                                     after another (okkama run -t); with APP,
                                     only those of the modules the app imports
                                     and of the suites that import them
    blade check [APP|--all]          generate, then check entry modules
    blade build [APP|--all]          compile the project as [build] says, or
                                     the app APP, or each app on its own
    blade run [--no-native] [APP|--all] [-- ARGS...]
                                     build if the sources differ from the last
                                     build's (contents, files added or removed)
                                     or okkama does (its version, its binary,
                                     its std, OKKAMA_IMPORT_DIRS, the variables
                                     that change a build: okkama env), then run
                                     it as [run] says; ARGS follow [run] args
                                     --no-native skips native builds and loading
                                     --all builds every app (none starts if one
                                     fails), runs them together with output
                                     lines marked [APP], stops the others when
                                     one fails and exits with its status;
                                     ARGS go to one app, not to --all
    blade --help                     (also -h, help)
    blade -v                         the version
    blade --version                  the version, the commit it was built from,
                                     the build profile and the compiler
                                     (also -V, version)

MIN is MAJOR.MINOR.PATCH: that version or a later one of the same major.
Blade installs the lowest version that meets every minimum in the project,
so a new release changes nothing until a minimum is raised. A package is a
git repository with its modules in src/, imported as pkg/NAME/src/…; its
version is its vX.Y.Z tag, and it needs blade.toml only for dependencies of
its own. A local directory is declared by hand, NAME = { path = \"DIR\",
version = \"MIN\" }, and versioned by its own blade.toml; blade.lock
records DIR relative to the project, so the two move together.

blade.toml, build and run (all keys optional, defaults shown):
    [build]
    entry = \"src/main.ok\"       # or a list of the root module's files
    output = \"target/NAME.spb\"  # Sparrow bytecode; OUTPUT.blade-stamp beside
                                # it fingerprints the sources and the okkama
                                # it was built from
    [run]
    args = []
    env = {}

Several programs in one project: named apps instead of [build] and [run].
APP is the name exactly as declared, a project-relative path.
    [apps.\"cmd/web\"]
    entry = \"src/cmd/web.ok\"     # default src/APP.ok, or a list
    output = \"target/cmd/web.spb\"  # default target/APP.spb
    args = []
    env = {}
    [apps.\"cmd/web\".dependencies]  # its own; one version of a package
                                   # serves the whole project
Tests are found without a list: every .ok file with a test or a checked
documentation example, each module once however many import it. Files that
nothing imports and that declare the module of a file beside them are tested as
part of it. Hidden directories, target/, pkg/ and nested packages are not
searched. A failure does not stop the rest; the exit status is 1 when a test
failed or a module did not run, 4 when there are no tests.
    [test]
    exclude = [\"tests/broken/**\"]  # globs of files that are not tests

Project-level code generation (also with apps), before build/run/test/check:
    [[generate]]
    inputs = [\"data/**/*.txt\"]  # relative globs; no .. or absolute paths
    generator = \"generate.ok\"    # or std:MODULE (MODULE.ok in toolchain std)
Outputs replace each input extension with .ok. The generator writes the first line:
    // Generated by GENERATOR from INPUT. Do not edit.
Blade checks ownership before overwriting and after generation; removed inputs'
owned outputs are deleted. Unchanged steps are skipped; hidden directories,
target/ and pkg/ are never searched.
Generators are trusted code, run in the package root with arguments:
    okkama run GENERATOR -- PACKAGE_ROOT INPUT1 OUTPUT1 INPUT2 OUTPUT2 ...
Blade runs the okkama next to it (or on PATH; BLADE_OKKAMA overrides).
";


pub trait Command {
    fn execute(&self) -> ExitCode;
}

#[derive(Debug)]
pub struct Cli {
    args: Vec<String>,
}

struct CommandNew {
    args: Vec<String>,
}

struct CommandAdd {
    args: Vec<String>,
}

struct CommandOutdated {
    args: Vec<String>
}

struct CommandTree {
    args: Vec<String>
}

struct CommandWhy {
    args: Vec<String>
}

struct CommandSync {
    args: Vec<String>,
}

struct CommandRemove {
    args: Vec<String>,
}

struct CommandUpdate {
    args: Vec<String>,
}

struct CommandBuild {
    args: Vec<String>,
}

struct CommandGenerate {
    args: Vec<String>,
}

struct CommandTest {
    args: Vec<String>,
}

struct CommandCheck {
    args: Vec<String>,
}

struct CommandRun {
    args: Vec<String>,
}

struct CommandUsage {
    error: bool,
}

struct CommandVersion {
    version: String,
}

impl Command for CommandNew {
    fn execute(&self) -> ExitCode {
        let [name] = self.args.as_slice() else {
            eprint!("{HELP}");
            return ExitCode::from(2);
        };
        // The manifest of the new project must pass its own check (#1039).
        if let Err(e) = manifest::check_package_name(name) {
            return failure(&e);
        }
        let root = match std::env::current_dir() {
            Ok(cwd) => cwd.join(name),
            Err(e) => return failure(&format!("cannot read the current directory: {e}")),
        };
        // Never over an existing file or directory: `new` writes nothing it did not create (#1039).
        if root.symlink_metadata().is_ok() {
            return failure(&format!("{name} already exists; `blade new` makes a new project"));
        }
        match new_project(&root, name) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => failure(&format!("cannot make the project {name}: {e}")),
        }
    }
}

/// The files of a new project `name` in the new directory `root`: `src/main.ok` with a first test (#1683), `blade.toml` and an empty
/// `pkg/` for dependencies. Each directory and file is created new, so nothing existing is overwritten.
fn new_project(root: &std::path::Path, name: &str) -> std::io::Result<()> {
    if let Some(parent) = root.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(root)?;
    std::fs::create_dir(root.join("src"))?;
    std::fs::create_dir(root.join(manifest::PKG))?;
    let main_ok = format!(
        r#"module {name};

import "io/stdout" take Stdout;

// A greeting from someone.
object Greeting {{
    has name is string;

    // A greeting from name.
    Greeting(name is string) {{
        name = name;
    }}

    // The greeting as one line.
    line() is string {{ "hello from " + name; }}
}}

main() is int {{
    Stdout().writeln(Greeting("okkama").line());
    0;
}}

test "a greeting names who it comes from" {{
    test.is(Greeting("{name}").line(), "hello from {name}");
}}
"#
    );
    let output = project::default_output(name);
    let manifest = format!(
        r#"[module]
name = "{name}"
version = "1.0.0"

[build]
entry = "src/main.ok"
output = "{output}"

[run]
args = []
env = {{}}

[dependencies]
"#
    );
    for (path, text) in [("src/main.ok", main_ok), (manifest::MANIFEST, manifest)] {
        std::fs::File::create_new(root.join(path))?.write_all(text.as_bytes())?;
    }
    Ok(())
}

impl Command for CommandAdd {
    fn execute(&self) -> ExitCode {
        let (name, git, min) = match self.args.as_slice() {
            [name, git] => (name, git, None),
            [name, git, min] => (name, git, Some(min.as_str())),
            _ => {
                eprint!("{HELP}");
                return ExitCode::from(2);
            }
        };
        match project_root() {
            Ok(root) => finish(&root, install::add(&root, name, git, min)),
            Err(e) => failure(&e),
        }
    }
}

/// Print `lines`, or the error.
fn show(lines: Result<Vec<String>, String>) -> ExitCode {
    match lines {
        Ok(lines) => {
            println!("{}", lines.join("\n"));
            ExitCode::SUCCESS
        }
        Err(error) => failure(&error),
    }
}

impl Command for CommandOutdated {
    fn execute(&self) -> ExitCode {
        if !self.args.is_empty() {
            return failure("usage: blade outdated");
        }
        match project_root().and_then(|root| install::newer(&root)) {
            Ok((lines, silent)) => {
                if !lines.is_empty() {
                    println!("{}", lines.join("\n"));
                } else if silent.is_empty() {
                    println!("no newer versions");
                }
                if silent.is_empty() { ExitCode::SUCCESS } else { failure(&silent.join("\nblade: ")) }
            }
            Err(error) => failure(&error),
        }
    }
}

impl Command for CommandTree {
    fn execute(&self) -> ExitCode {
        match self.args.as_slice() {
            [] => show(project_root().and_then(|root| graph::tree(&root, None))),
            [app] if !app.starts_with('-') => show(project_root().and_then(|root| graph::tree(&root, Some(app)))),
            _ => failure("usage: blade tree [APP]"),
        }
    }
}

impl Command for CommandWhy {
    fn execute(&self) -> ExitCode {
        match self.args.as_slice() {
            [name] if !name.starts_with('-') => show(project_root().and_then(|root| graph::why(&root, name))),
            _ => failure("usage: blade why NAME"),
        }
    }
}

impl Command for CommandSync {
    fn execute(&self) -> ExitCode {
        let check = self.args == ["--check"];
        if !check && !self.args.is_empty() {
            eprint!("{HELP}");
            return ExitCode::from(2);
        }
        match project_root() {
            Ok(root) if check => match install::verify(&root) {
                Ok(()) => {
                    println!("dependencies are up to date");
                    ExitCode::SUCCESS
                }
                Err(e) => failure(&e),
            },
            Ok(root) => finish(&root, install::sync(&root)),
            Err(e) => failure(&e),
        }
    }
}

impl Command for CommandRemove {
    fn execute(&self) -> ExitCode {
        let [name] = self.args.as_slice() else {
            eprint!("{HELP}");
            return ExitCode::from(2);
        };
        let root = match project_root() {
            Ok(root) => root,
            Err(e) => return failure(&e),
        };
        finish(&root, install::remove(&root, name))
    }
}

impl Command for CommandUpdate {
    fn execute(&self) -> ExitCode {
        let root = match project_root() {
            Ok(root) => root,
            Err(e) => return failure(&e),
        };
        finish(&root, install::update(&root, &self.args))
    }
}

/// The project of the current directory: the nearest directory with blade.toml.
fn project_root() -> Result<PathBuf, String> {
    let cwd = std::env::current_dir().map_err(|e| format!("cannot read the current directory: {e}"))?;
    manifest::find_root(&cwd)
        .ok_or_else(|| format!("no {} in {} or above it", manifest::MANIFEST, cwd.display()))
}

fn failure(message: &str) -> ExitCode {
    eprintln!("blade: {message}");
    ExitCode::from(2)
}

/// Say which packages in `pkg/` have been changed by hand since Blade installed them (#1950), and which packages from a directory
/// have changed there since (#1955).
fn tell_changed(root: &std::path::Path) {
    if let Ok(outdated) = install::outdated(root) {
        for package in outdated {
            eprintln!("blade: {package}; run `blade sync` to take it over");
        }
    }
    // What keeps them from being read is the command's own to say.
    let Ok(changed) = install::changed(root) else { return };
    for package in &changed {
        eprintln!("blade: {package} is not as it was installed; it is used as it is");
    }
    if !changed.is_empty() {
        eprintln!(
            "blade: to keep a change, move the package out of pkg/ and declare it with path = \"DIR\"; to drop it, \
             delete its directory in pkg/ and run `blade sync`"
        );
    }
}

fn finish(root: &std::path::Path, result: Result<Report, String>) -> ExitCode {
    if result.is_ok() {
        tell_changed(root);
    }
    match result {
        Ok(report) if report.lines.is_empty() => {
            println!("dependencies are up to date");
            ExitCode::SUCCESS
        }
        Ok(report) => {
            for line in &report.lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => failure(&e),
    }
}

/// `APP`, `--all` or nothing, before the program's arguments (#1406).
fn selection(args: &[String]) -> Result<(project::Selection, &[String]), ()> {
    match args.split_first() {
        Some((all, rest)) if all == "--all" => Ok((project::Selection::All, rest)),
        Some((app, rest)) if !app.starts_with('-') => Ok((project::Selection::App(app.clone()), rest)),
        Some((dashes, _)) if dashes != "--" => Err(()),
        _ => Ok((project::Selection::Default, args)),
    }
}

impl Command for CommandGenerate {
    fn execute(&self) -> ExitCode {
        if !self.args.is_empty() { return failure("usage: blade generate"); }
        match project_root().and_then(|root| project::Apps::read(&root))
            .and_then(|apps| project::generate(&apps.programs[0])) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => failure(&error),
        }
    }
}

impl Command for CommandTest {
    fn execute(&self) -> ExitCode {
        let Ok((which, [])) = selection(&self.args) else { return failure("usage: blade test [APP|--all]"); };
        let apps = match project_root().and_then(|root| project::Apps::read(&root)) {
            Ok(apps) => apps, Err(error) => return failure(&error),
        };
        // The suite is the project's, so it needs no app named; an app narrows it.
        let only = match &which {
            project::Selection::App(_) => match apps.select(&which) {
                Ok(programs) => Some(programs[0]), Err(error) => return failure(&error),
            },
            _ => None,
        };
        tell_changed(&apps.programs[0].root);
        match project::test(&apps, only) {
            Ok(Some(summary)) => {
                print!("{}", summary.text());
                if summary.failures.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) }
            }
            Ok(None) => {
                eprintln!("blade: no tests: no module has a test or a checked documentation example");
                ExitCode::from(4)
            }
            Err(error) => failure(&error),
        }
    }
}

impl Command for CommandCheck {
    fn execute(&self) -> ExitCode {
        let Ok((which, [])) = selection(&self.args) else { return failure("usage: blade check [APP|--all]"); };
        let apps = match project_root().and_then(|root| project::Apps::read(&root)) {
            Ok(apps) => apps, Err(error) => return failure(&error),
        };
        let programs = match apps.select(&which) {
            Ok(programs) => programs, Err(error) => return failure(&error),
        };
        tell_changed(&programs[0].root);
        for program in programs {
            if let Err(error) = project::check(program) { return failure(&error); }
        }
        ExitCode::SUCCESS
    }
}

impl Command for CommandBuild {
    fn execute(&self) -> ExitCode {
        let Ok((which, [])) = selection(&self.args) else {
            eprint!("{HELP}");
            return ExitCode::from(2);
        };
        let apps = match project_root().and_then(|root| project::Apps::read(&root)) {
            Ok(apps) => apps,
            Err(e) => return failure(&e),
        };
        let programs = match apps.select(&which) {
            Ok(programs) => programs,
            Err(e) => return failure(&e),
        };
        tell_changed(&programs[0].root);
        // Each app on its own: one that fails does not stop the others (#1406).
        let mut failed = false;
        for project in programs {
            match project::build(project, true) {
                Ok(_) => println!("built {}", project.output),
                Err(e) => {
                    failed = true;
                    match &project.app {
                        Some(app) => eprintln!("blade: app {app}: {e}"),
                        None => eprintln!("blade: {e}"),
                    }
                }
            }
        }
        if failed { ExitCode::from(2) } else { ExitCode::SUCCESS }
    }
}

impl Command for CommandRun {
    fn execute(&self) -> ExitCode {
        let (no_native, args) = match self.args.split_first() {
            Some((flag, rest)) if flag == "--no-native" => (true, rest),
            _ => (false, self.args.as_slice()),
        };
        let Ok((which, args)) = selection(args) else {
            eprint!("{HELP}");
            return ExitCode::from(2);
        };
        let extra = match args.split_first() {
            None => &[][..],
            Some((dashes, rest)) if dashes == "--" => rest,
            Some(_) => {
                eprint!("{HELP}");
                return ExitCode::from(2);
            }
        };
        let apps = match project_root().and_then(|root| project::Apps::read(&root)) {
            Ok(apps) => apps,
            Err(e) => return failure(&e),
        };
        tell_changed(&apps.programs[0].root);
        if which == project::Selection::All && apps.named {
            if !extra.is_empty() {
                return failure("arguments after -- go to one app: `blade run APP -- ARGS`; give each app its own in \
                                [apps.\"NAME\"] args");
            }
            return match project::run_all(&apps.programs, no_native) {
                Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
                Err(e) => failure(&e),
            };
        }
        let project = match apps.select(&which) {
            Ok(programs) => programs[0],
            Err(e) => return failure(&e),
        };
        match project::run_with_native(project, &okkama_build_info::arguments::as_given(extra), no_native) {
            // The program's status, clamped to what a process can return.
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(e) => failure(&e),
        }
    }
}

impl Command for  CommandVersion {
    fn execute(&self) -> ExitCode {
        print!("{}", self.version);
        ExitCode::SUCCESS
    }
}

impl Command for CommandUsage {
    fn execute(&self) -> ExitCode {
        if self.error {
            eprint!("{HELP}");
            ExitCode::from(2)
        }
        else {
            print!("{HELP}");
            ExitCode::SUCCESS
        }
    }
}

impl CommandNew {
    fn new(args: Vec<String>) -> Self {
        Self { args }
    }
}

impl CommandUsage {
    fn new(error: bool) -> Self {
        Self{ error }
    }
}

impl  CommandVersion {
    pub fn new(version: String) -> Self {
        Self { version }
    }
}

impl Cli {
    /// `args`: the arguments after the program name.
    pub fn new(args: Vec<String>) -> Self {
        Self { args }
    }

    pub fn command(self) -> Box<dyn Command> {
        let mut args = self.args.into_iter();
        let command = args.next();
        let args: Vec<String> = args.collect();
        // After `--` the arguments belong to the program (`blade run -- --help`).
        let help = args.iter().take_while(|arg| *arg != "--").any(|arg| arg == "--help" || arg == "-h");
        let cmd: Box<dyn Command> = match command.as_deref() {
            Some(_) if help                       => Box::new(CommandUsage::new(false)),
            Some("new")                           => Box::new(CommandNew::new(args)),
            Some("add")                           => Box::new(CommandAdd { args }),
            Some("sync")                          => Box::new(CommandSync { args }),
            Some("outdated")                      => Box::new(CommandOutdated { args }),
            Some("tree")                          => Box::new(CommandTree { args }),
            Some("why")                           => Box::new(CommandWhy { args }),
            Some("remove")                        => Box::new(CommandRemove { args }),
            Some("update")                        => Box::new(CommandUpdate { args }),
            Some("generate")                      => Box::new(CommandGenerate { args }),
            Some("test")                          => Box::new(CommandTest { args }),
            Some("check")                         => Box::new(CommandCheck { args }),
            Some("build")                         => Box::new(CommandBuild { args }),
            Some("run")                           => Box::new(CommandRun { args }),
            Some("--help" | "-h" | "help") | None => Box::new(CommandUsage::new(false)),
            Some("-v")                            => Box::new(CommandVersion::new(okkama_build_info::short("blade"))),
            Some("--version" | "-V" | "version")  => Box::new(CommandVersion::new(okkama_build_info::full("blade"))),
            Some(_)                               => Box::new(CommandUsage::new(true)),
        };
        cmd
    }
}
