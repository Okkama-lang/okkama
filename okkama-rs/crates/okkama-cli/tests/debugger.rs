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
//! The stops are written by hand from the meaning of the program. These tests keep the files sound; the
//! debugger runs them as its parts arrive (#1866, #1868, #1870). `points.ok` belongs to `debugger_points.rs`.
mod tree;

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
