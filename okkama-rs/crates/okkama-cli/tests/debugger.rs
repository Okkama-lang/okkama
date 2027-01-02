//! The programs of the debugger and where it has to stop in them (#1862).
//!
//! `debugger/NAME.ok` is an ordinary program that prints `NAME.expected`; a comment `// A` at the end of a line names
//! the line. `NAME.steps` says what a user of the debugger does and sees:
//!
//! ```text
//! break B                                        set a breakpoint on the line B; `clear B` takes it away
//! run -> breakpoint B in Counter.total < main    an action, why it stopped, where, and the stack, the innermost first
//!     step = 10                                  a variable and its value, as `Dump(step).line()` writes it
//!     sum ?                                      a name that has no value here
//! continue -> exit 0
//! ```
//!
//! The actions are `run`, `continue`, `into`, `over` and `out`. A line of another file has the file before its name.
//! A stop is before the line does anything. A step that leaves an action stops on the line of the call when the line
//! has something left to do with the result, and at the next statement otherwise. A breakpoint on the way is the reason of the stop;
//! it is reached where its line begins, not by a return into the middle of it.
//!
//! The stops are written by hand from the meaning of the program. These tests keep the files sound and run them in the
//! debugger, as far as it has come: the stops (#1866) and the values (#1868). The command (#1870) has its own in `debug_adapter.rs`. `points.ok` belongs to `debugger_points.rs`.
mod tree;

use okkama_compiler::ir::{self, BindingRole};
use okkama_compiler::commands::debugger::{Breakpoint, Debugged, Held};
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use sparrow_core::debug::{Path as At, Reason, Session, Stop, Way, session};
use okkama_compiler::{SourceFile, commands};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A line of a program: its file, from the directory of the root, and its name.
type Line = (String, String);

#[derive(Debug)]
enum End {
    Stop { breakpoint: bool, line: Line, frames: Vec<String>, values: Vec<(String, Option<String>)> },
    Exit(i32),
}

#[derive(Debug)]
enum Step {
    Break(Line),
    Clear(Line),
    Go(String, End),
}

struct Case {
    name: String,
    /// Where the program runs, its file there, and the arguments of `okkama`.
    dir: PathBuf,
    root: String,
    command: &'static [&'static str],
    expected: Option<String>,
    steps: Vec<Step>,
}

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/debugger")
}

fn cases() -> Vec<Case> {
    let mut names: Vec<String> = std::fs::read_dir(directory()).unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().unwrap().strip_suffix(".steps").map(str::to_string))
        .collect();
    names.sort();
    names.into_iter().map(|name| {
        let (dir, root) = match name.as_str() {
            "project" => (directory().join("project"), "src/main.ok".to_string()),
            _ => (directory(), format!("{name}.ok")),
        };
        let command: &[&str] = if name == "tests" { &["run", "-t"] } else { &["run"] };
        let expected = std::fs::read_to_string(directory().join(format!("{name}.expected"))).ok();
        let steps = parse(&std::fs::read_to_string(directory().join(format!("{name}.steps"))).unwrap(), &root);
        Case { name, dir, root, command, expected, steps }
    }).collect()
}

/// `[FILE] NAME`; without a file it is the root.
fn line(text: &str, root: &str) -> Line {
    let (file, name) = text.rsplit_once(' ').unwrap_or((root, text));
    (file.to_string(), name.to_string())
}

fn parse(text: &str, root: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    for (number, text) in text.lines().enumerate().filter(|(_, text)| !text.starts_with('#')) {
        let bad = || -> ! { panic!("line {}: {text}", number + 1) };
        if let Some(value) = text.strip_prefix("    ") {
            let Some(Step::Go(_, End::Stop { values, .. })) = steps.last_mut() else { bad() };
            values.push(match (value.split_once(" = "), value.strip_suffix(" ?")) {
                (Some((name, value)), _) => (name.to_string(), Some(value.to_string())),
                (None, Some(name)) => (name.to_string(), None),
                _ => bad(),
            });
            continue;
        }
        steps.push(if let Some(at) = text.strip_prefix("break ") {
            Step::Break(line(at, root))
        } else if let Some(at) = text.strip_prefix("clear ") {
            Step::Clear(line(at, root))
        } else {
            let Some((action, end)) = text.split_once(" -> ") else { bad() };
            if !["run", "continue", "into", "over", "out"].contains(&action) {
                bad();
            }
            let end = match (end.strip_prefix("exit "), end.split_once(" in ")) {
                (Some(status), _) => End::Exit(status.parse().unwrap()),
                (None, Some((place, frames))) => {
                    let Some((reason @ ("breakpoint" | "step"), at)) = place.split_once(' ') else { bad() };
                    End::Stop {
                        breakpoint: reason == "breakpoint",
                        line: line(at, root),
                        frames: frames.split(" < ").map(str::to_string).collect(),
                        values: Vec::new(),
                    }
                }
                _ => bad(),
            };
            Step::Go(action.to_string(), end)
        });
    }
    steps
}

/// The named lines of a source: each name stands once.
fn marks(source: &str) -> BTreeMap<String, usize> {
    let mut marks = BTreeMap::new();
    for (index, line) in source.lines().enumerate() {
        if let Some((code, name)) = line.rsplit_once(" // ")
            && !code.trim().is_empty() && name.len() == 1
        {
            assert!(marks.insert(name.to_string(), index + 1).is_none(), "{name} names two lines");
        }
    }
    marks
}

/// Whether `name` is a word of `source`.
fn names(source: &str, name: &str) -> bool {
    source.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == name)
}

#[test]
fn every_stop_names_a_line_an_action_and_variables_of_the_program() {
    let cases = cases();
    assert_eq!(cases.iter().map(|case| case.name.as_str()).collect::<Vec<_>>(), ["build", "calls", "capture", "flow", "project", "tests"]);
    for case in cases {
        let listing = tree::okkama().args(["ir", "--passes", "none", &case.root]).current_dir(&case.dir).output().unwrap();
        let listing = String::from_utf8(listing.stdout).unwrap();
        let source = |file: &str| std::fs::read_to_string(case.dir.join(file)).unwrap_or_else(|error| panic!("{}: {file}: {error}", case.name));
        let known = |(file, name): &Line| assert!(marks(&source(file)).contains_key(name), "{}: no line {name} in {file}", case.name);
        let mut set = BTreeSet::new();
        for (index, step) in case.steps.iter().enumerate() {
            match step {
                Step::Break(line) => {
                    known(line);
                    assert!(set.insert(line), "{}: {line:?} is set already", case.name);
                }
                Step::Clear(line) => assert!(set.remove(line), "{}: {line:?} is not set", case.name),
                Step::Go(_, End::Exit(_)) => assert_eq!(index + 1, case.steps.len(), "{}: steps after the exit", case.name),
                Step::Go(action, End::Stop { breakpoint, line, frames, values }) => {
                    known(line);
                    let returned = matches!(action.as_str(), "over" | "out");
                    assert!(*breakpoint == set.contains(line) || !breakpoint && returned, "{}: {action} to {line:?}", case.name);
                    for frame in frames {
                        let found = match frame.strip_prefix("test ") {
                            Some(title) => source(&case.root).contains(&format!("test {title} {{")),
                            None => case.command.contains(&"-t") || listing.contains(&format!("func @{frame}")) || listing.contains(&format!("::{frame}")),
                        };
                        assert!(found, "{}: no action {frame}", case.name);
                    }
                    let source = source(&line.0);
                    for (name, _) in values {
                        assert!(name == "self" || names(&source, name), "{}: no variable {name}", case.name);
                    }
                }
            }
        }
        assert!(matches!(case.steps.last(), Some(Step::Go(_, End::Exit(_)))), "{}: no exit", case.name);
    }
}

/// A file of the project or of its package, or a module of std.
struct Files<'a> {
    case: &'a Case,
    tests: bool,
}

impl ModuleLoader for Files<'_> {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let own = [format!("src/{path}.ok"), format!("{path}.ok")].into_iter().map(|file| (file.clone(), self.case.dir.join(file)));
        let std = (format!("{path}.ok"), tree::std_dir().join(format!("{path}.ok")));
        let Some((name, file)) = own.chain([std]).find(|(_, file)| file.is_file()) else { return Ok(None) };
        commands::module(name.clone(), name, std::fs::read_to_string(file).unwrap(), self.tests).map(Some)
    }
}

/// The build for a debugger knows the variables of each stop and no others (#1864): a name with a value is there, and
/// one without is not.
#[test]
fn every_stop_finds_its_variables() {
    for case in cases() {
        let tests = case.command.contains(&"-t");
        let sources = [SourceFile::new(case.root.clone(), std::fs::read_to_string(case.dir.join(&case.root)).unwrap()).unwrap()];
        let (module, _) = commands::lower_debug(&sources, tests, &mut |tests| Files { case: &case, tests }).unwrap_or_else(|report| panic!("{}: {}", case.name, report.text));
        for step in &case.steps {
            let Step::Go(_, End::Stop { line, frames, values, .. }) = step else { continue };
            let at = marks(&std::fs::read_to_string(case.dir.join(&line.0)).unwrap())[&line.1];
            let mut shown = Vec::new();
            for index in 0..module.functions.len() {
                let func = ir::FuncId(index);
                let Some(source) = module.source_of(func).filter(|source| source.name() == line.0) else { continue };
                let places = module.functions[index].points().into_iter().filter(|point| source.location(point.span.start).line as usize == at);
                shown.extend(places.map(|point| module.variables(func, point.pc)));
            }
            assert!(!shown.is_empty(), "{}: no stop at {line:?}", case.name);
            let right = shown.iter().any(|shown| values.iter().all(|(name, value)| match value {
                // The object a constructor makes is shown by the fields it has so far.
                Some(text) if name == "self" && frames[0].ends_with(".new") => {
                    let fields = shown.iter().filter(|variable| matches!(variable.role, BindingRole::Field { .. })).count();
                    fields == text.matches(": ").count() - text.matches("<not bound>").count()
                }
                _ => shown.iter().any(|variable| variable.name == name) == value.is_some(),
            }));
            assert!(right, "{}: {line:?} {values:?} shows {shown:?}", case.name);
        }
    }
}

/// What the innermost action shows for `name`; `None` when it has no value there.
fn value(debugged: &Debugged, session: &Session, stop: &Stop, name: &str) -> Option<String> {
    let frame = stop.frames[0];
    let text = |register: u32| {
        let path = At { task: None, frame: 0, register, parts: Vec::new() };
        session.ask(stop.number, move |stopped| stopped.value(&path, 1000)).unwrap().expect("a value").text
    };
    let seen = debugged.variables(frame.function, frame.pc).into_iter().find(|seen| seen.name == name)?;
    Some(match seen.held {
        Held::Register(register) => text(register),
        Held::Making { object, fields } => {
            let fields: Vec<String> = fields.into_iter().map(|field| {
                let value = field.at.filter(|&(_, bound)| session.ask(stop.number, move |stopped| stopped.is_true(None, 0, bound)).unwrap());
                format!("{}: {}", field.name, value.map_or("<not bound>".to_string(), |(value, _)| text(value)))
            }).collect();
            format!("{object} {{ {} }}", fields.join(", "))
        }
    })
}

/// A debugger stops where the scripts say, for the reason they give, with the stack (#1866) and the values (#1868)
/// they show.
#[test]
fn the_debugger_stops_where_the_scripts_say() {
    let mut differ = Vec::new();
    for case in cases() {
        let tests = case.command.contains(&"-t");
        let text = |file: &str| std::fs::read_to_string(case.dir.join(file)).unwrap();
        let sources = [SourceFile::new(case.root.clone(), text(&case.root)).unwrap()];
        let (module, _) = commands::lower_debug(&sources, tests, &mut |tests| Files { case: &case, tests }).unwrap_or_else(|report| panic!("{}: {}", case.name, report.text));
        let bytes = okkama_sparrow::encode(&okkama_compiler::codegen::sparrow::generate(&module).unwrap()).unwrap();
        let debugged = Debugged::new(&module, |source| case.dir.join(source.name()).is_file());
        let (session, hold) = session(debugged.stops(), false);
        // The run starts with the first `run`.
        let mut start = Some(hold);
        let mut run = None;
        let (mut set, mut at): (BTreeMap<&Line, Vec<(u32, u32)>>, _) = (BTreeMap::new(), 0);
        for step in &case.steps {
            let (action, end) = match step {
                Step::Break(place) => {
                    let line = marks(&text(&place.0))[&place.1] as u32;
                    let Breakpoint::At { line: found, places } = debugged.breakpoint(&place.0, line) else { panic!("{}: {place:?}", case.name) };
                    assert_eq!(found, line, "{}: {place:?}", case.name);
                    set.insert(place, places);
                    session.breakpoints(set.values().flatten().copied().collect());
                    continue;
                }
                Step::Clear(place) => {
                    set.remove(place);
                    session.breakpoints(set.values().flatten().copied().collect());
                    continue;
                }
                Step::Go(action, end) => (action, end),
            };
            if let Some(hold) = start.take() {
                let bytes = bytes.clone();
                run = Some(std::thread::spawn(move || match tests {
                    true => sparrow_core::run_tests_held(bytes, Default::default(), None, Vec::new(), Default::default(), hold).map(|report| i64::from(!report.passed())),
                    false => sparrow_core::run_held(bytes, Vec::new(), Vec::new(), Default::default(), hold).unwrap().map_err(|(error, _)| error),
                }));
            } else {
                let way = match action.as_str() {
                    "into" => Way::Into,
                    "over" => Way::Over,
                    "out" => Way::Out,
                    _ => Way::On,
                };
                session.go(at, way).unwrap();
            }
            let found = session.stop().map(|stop| {
                at = stop.number;
                if let End::Stop { values, line, .. } = end {
                    for (name, expected) in values {
                        let found = value(&debugged, &session, &stop, name);
                        if found != *expected {
                            differ.push(format!("{}: {action} to {line:?}: {name} is {found:?}, not {expected:?}", case.name));
                        }
                    }
                }
                let inner = stop.frames[0];
                let func = ir::FuncId(inner.function as usize);
                let frames: Vec<String> = stop.frames.iter().filter(|frame| !debugged.stops()[frame.function as usize].places.is_empty())
                    .map(|frame| debugged.name(frame.function))
                    .collect();
                (stop.reason, module.source_of(func).unwrap().name().to_string(), debugged.line(inner.function, inner.pc, true).unwrap(), frames)
            });
            let expected = match end {
                End::Exit(_) => None,
                End::Stop { breakpoint, line, frames, .. } => {
                    let reason = if *breakpoint { Reason::Breakpoint } else { Reason::Step };
                    Some((reason, line.0.clone(), marks(&text(&line.0))[&line.1] as u32, frames.clone()))
                }
            };
            if found != expected {
                differ.push(format!("{}: {action} -> {end:?}\n  found {found:?}", case.name));
                break;
            }
            if let End::Exit(status) = end {
                assert_eq!(run.take().unwrap().join().unwrap().unwrap(), i64::from(*status), "{}", case.name);
            }
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// The programs do the same in the build for a debugger, on the interpreter, as in an ordinary one.
#[test]
fn the_programs_run_the_same_in_the_build_for_a_debugger() {
    for case in cases() {
        let run = |settings: &[(&str, &str)]| {
            let output = tree::okkama().args(case.command).arg(&case.root).current_dir(&case.dir).envs(settings.iter().copied()).output().unwrap();
            let Some(Step::Go(_, End::Exit(status))) = case.steps.last() else { panic!("{}: no exit", case.name) };
            assert_eq!(output.status.code(), Some(*status), "{}: {}", case.name, String::from_utf8_lossy(&output.stderr));
            String::from_utf8(output.stdout).unwrap()
        };
        let ordinary = run(&[]);
        if let Some(expected) = &case.expected {
            assert_eq!(&ordinary, expected, "{}", case.name);
        }
        assert_eq!(run(&[("OKKAMA_IR_PASSES", "debugger"), ("SPARROW_CORE_INTERPRET", "1")]), ordinary, "{}", case.name);
    }
}
