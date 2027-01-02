//! What a client asks to run, and the program built from it.

use super::{REMEMBERED, streams};
use crate::core::WorkerFile;
use crate::{CommandLine, Outcome, core, test_report};
use blade::project::{Apps, Selection};
use okkama_compiler::codegen::sparrow;
use okkama_compiler::{commands, ir};
use serde_json::Value;
use sparrow_core::budget::Limits;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The arguments of a `launch` request. `HELP` of [`super`] says what each means.
#[derive(Debug, PartialEq, Eq)]
pub struct Launch {
    files: Vec<String>,
    project: Option<PathBuf>,
    app: Option<String>,
    directory: Option<PathBuf>,
    arguments: Option<Vec<String>>,
    /// `None` takes a variable away.
    environment: Vec<(String, Option<String>)>,
    input: Option<PathBuf>,
    tests: bool,
    filters: Vec<String>,
    /// Stop before the first statement.
    pub paused: bool,
    /// Run as `okkama run` does, and never stop.
    pub plain: bool,
    /// How many statements it remembers.
    pub history: usize,
}

/// A program that waits for its start.
pub struct Built {
    pub module: ir::Module,
    pub run: Run,
    pub paused: bool,
    pub plain: bool,
    pub history: usize,
}

/// What the thread of the run takes.
pub struct Run {
    pub bytes: Vec<u8>,
    pub arguments: Vec<Vec<u8>>,
    pub workers: Vec<OsString>,
    /// Kept while the run may start workers.
    pub worker_file: Option<WorkerFile>,
    pub limits: Limits,
    /// With tests.
    pub plan: Option<test_report::TestPlan>,
}

/// One argument of a request, `None` when it is absent.
struct Argument<'a> {
    name: &'a str,
    value: &'a Value,
}

impl Argument<'_> {
    fn text(&self) -> Result<Option<String>, String> {
        match self.value {
            Value::Null => Ok(None),
            Value::String(text) => Ok(Some(text.clone())),
            _ => Err(format!("`{}` must be a string", self.name)),
        }
    }

    fn texts(&self) -> Result<Option<Vec<String>>, String> {
        let Value::Array(items) = self.value else {
            return if self.value.is_null() { Ok(None) } else { Err(format!("`{}` must be a list of strings", self.name)) };
        };
        let texts = items.iter().map(|item| item.as_str().map(str::to_string));
        texts.collect::<Option<_>>().map(Some).ok_or_else(|| format!("`{}` must be a list of strings", self.name))
    }

    fn flag(&self) -> Result<bool, String> {
        match self.value {
            Value::Null => Ok(false),
            Value::Bool(flag) => Ok(*flag),
            _ => Err(format!("`{}` must be true or false", self.name)),
        }
    }
}

impl Launch {
    pub fn read(arguments: &Value) -> Result<Self, String> {
        let argument = |name| Argument { name, value: &arguments[name] };
        let environment = match &arguments["env"] {
            Value::Null => Vec::new(),
            Value::Object(variables) => variables.iter().map(|(name, value)| {
                let value = Argument { name: &format!("env.{name}"), value }.text()?;
                Ok((name.clone(), value))
            }).collect::<Result<_, String>>()?,
            _ => return Err("`env` must be an object of strings".to_string()),
        };
        let files = match &arguments["program"] {
            Value::String(file) => vec![file.clone()],
            _ => argument("program").texts().map_err(|_| "`program` must be a file or a list of files")?.unwrap_or_default(),
        };
        let launch = Self {
            files,
            project: argument("project").text()?.map(Into::into),
            app: argument("app").text()?,
            directory: argument("cwd").text()?.map(Into::into),
            arguments: argument("args").texts()?,
            environment,
            input: argument("input").text()?.map(Into::into),
            tests: argument("tests").flag()?,
            filters: argument("filter").texts()?.unwrap_or_default(),
            paused: argument("stopOnEntry").flag()?,
            plain: argument("noDebug").flag()?,
            history: match &arguments["history"] {
                Value::Null => REMEMBERED,
                count => count.as_u64().and_then(|count| usize::try_from(count).ok()).ok_or("`history` must be a number of statements")?,
            },
        };
        if launch.files.is_empty() && launch.project.is_none() {
            return Err("name a `program` or a `project` to debug".to_string());
        }
        if launch.app.is_some() && launch.project.is_none() {
            return Err("`app` is one of a `project`'s: name the project too".to_string());
        }
        if launch.tests && launch.files.is_empty() {
            return Err("`tests` runs the tests of a `program`: name its file".to_string());
        }
        if !launch.filters.is_empty() && !launch.tests {
            return Err("`filter` selects tests: set `tests` too".to_string());
        }
        if launch.tests && launch.arguments.as_ref().is_some_and(|arguments| !arguments.is_empty()) {
            return Err("a test run takes no `args`".to_string());
        }
        Ok(launch)
    }

    /// What a list of programs calls it: its first file, or its project.
    pub fn name(&self) -> String {
        let named = self.files.first().map(Path::new).or(self.project.as_deref()).unwrap_or(Path::new(""));
        std::path::absolute(named).unwrap_or_else(|_| named.to_path_buf()).to_string_lossy().into_owned()
    }

    /// The program, built for a debugger. The process goes to its directory and has its input; what the work prints goes where the
    /// program's own output does.
    pub fn build(mut self) -> Result<Built, String> {
        let mut limits = Limits { interrupt: Some(Arc::new(AtomicBool::new(false))), ..Limits::default() };
        if let Some(directory) = self.project.take() {
            self.prepare(&directory, &mut limits)?;
        }
        if let Some(directory) = &self.directory {
            std::env::set_current_dir(directory).map_err(|error| format!("cannot go to {}: {error}", directory.display()))?;
        }
        if let Some(file) = &self.input {
            streams::input(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        }
        for (name, value) in &self.environment {
            sparrow_core::set_environment(name, value.as_deref());
        }
        let mut files = self.files.into_iter();
        let line = CommandLine { input: files.next(), more_inputs: files.collect(), tests: self.tests, ..CommandLine::default() };
        let sources = crate::load_all(&line).map_err(said)?;
        let (mut module, warnings) = if self.plain {
            crate::lower_source(&sources, self.tests).map_err(said)?
        } else {
            commands::lower_debug(&sources, self.tests, &mut crate::loader).map(|(module, warnings)| (module, warnings.text)).map_err(|report| report.text)?
        };
        eprint!("{warnings}");
        let mut plan = None;
        if self.tests {
            let plan = plan.insert(test_report::TestPlan::default());
            if !crate::select_tests(&mut module, &self.filters, plan) {
                return Err(format!("no test has {} in its name", self.filters.join(" or ")));
            }
        } else {
            commands::require_entry(&module, &sources[0]).map_err(|report| report.text)?;
        }
        crate::provide_icu();
        let program = sparrow::generate(&module).map_err(|error| error.to_string())?;
        let bytes = okkama_sparrow::encode(&program).map_err(|error| error.to_string())?;
        let (workers, worker_file) = core::workers_for(&program, &bytes, &limits)?;
        let arguments = self.arguments.into_iter().flatten().map(String::into_bytes).collect();
        let run = Run { bytes, arguments, workers, worker_file, limits, plan };
        Ok(Built { module, run, paused: self.paused, plain: self.plain, history: self.history })
    }

    /// Take from the Blade project at `directory` what the launch does not say itself, and make ready what its programs need.
    fn prepare(&mut self, directory: &Path, limits: &mut Limits) -> Result<(), String> {
        let root = std::path::absolute(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
        let apps = Apps::read(&root)?;
        let base = self.directory.as_ref().map_or_else(|| root.clone(), |directory| std::path::absolute(directory).unwrap_or_default());
        let real = |file: PathBuf| std::fs::canonicalize(&file).unwrap_or(file);
        let given: Vec<PathBuf> = self.files.iter().map(|file| real(base.join(file))).collect();
        // A file that an app begins with is that app. The tests of a file, or another program, need no one app: they have the packages
        // of them all.
        let app = match self.app.take() {
            Some(app) => Some(apps.select(&Selection::App(app))?[0]),
            None if given.is_empty() => Some(apps.select(&Selection::Default)?[0]),
            None if self.tests => None,
            None => apps.programs.iter().find(|app| {
                let entry: Vec<PathBuf> = app.entry.iter().map(|file| real(root.join(file))).collect();
                given.iter().all(|file| entry.contains(file))
            }),
        };
        let begins = app.is_some_and(|app| given.iter().all(|file| app.entry.iter().any(|entry| real(root.join(entry)) == *file)));
        for library in blade::project::ready(&apps, app)? {
            limits.option("--ext", &library.to_string_lossy())?;
        }
        if let Some(app) = app {
            // All the files of its module, where one was named.
            if begins && !self.tests {
                self.files = app.entry.iter().map(|file| root.join(file).to_string_lossy().into_owned()).collect();
            }
            if self.arguments.is_none() && !self.tests {
                self.arguments = Some(app.args.clone());
            }
            let own = app.env.iter().map(|(name, value)| (name.clone(), Some(value.clone())));
            self.environment.splice(..0, own);
        }
        self.directory.get_or_insert(root);
        Ok(())
    }
}

fn said(outcome: Outcome) -> String {
    outcome.stderr
}

#[cfg(test)]
mod tests {
    use super::Launch;
    use serde_json::json;

    #[test]
    fn what_a_launch_cannot_mean_is_refused() {
        for (arguments, why) in [
            (json!({}), "name a `program`"),
            (json!({ "program": 1 }), "`program` must be a file or a list of files"),
            (json!({ "program": ["a.ok", 2] }), "`program` must be a file or a list of files"),
            (json!({ "program": "a.ok", "args": "x" }), "`args` must be a list of strings"),
            (json!({ "program": "a.ok", "cwd": [] }), "`cwd` must be a string"),
            (json!({ "program": "a.ok", "env": ["A=1"] }), "`env` must be"),
            (json!({ "program": "a.ok", "env": { "A": 1 } }), "`env.A` must be a string"),
            (json!({ "program": "a.ok", "stopOnEntry": "yes" }), "`stopOnEntry` must be true or false"),
            (json!({ "program": "a.ok", "app": "web" }), "name the project too"),
            (json!({ "program": "a.ok", "filter": ["x"] }), "set `tests` too"),
            (json!({ "program": "a.ok", "tests": true, "args": ["x"] }), "takes no `args`"),
            (json!({ "project": ".", "tests": true }), "name its file"),
        ] {
            let error = Launch::read(&arguments).unwrap_err();
            assert!(error.contains(why), "{arguments}: {error}");
        }
        let empty = json!({ "type": "okkama", "name": "Debug", "program": "a.ok", "args": [], "env": { "A": "1", "B": null }, "tests": true });
        let launch = Launch::read(&empty).unwrap();
        assert_eq!(launch.environment, [("A".to_string(), Some("1".to_string())), ("B".to_string(), None)]);
    }
}
