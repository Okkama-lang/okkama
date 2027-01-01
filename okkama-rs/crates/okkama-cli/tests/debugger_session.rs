//! A run under a debugger: it stops at a place, answers questions there, goes on and ends (#1865); breakpoints and steps (#1866).
mod tree;

use okkama_compiler::codegen::sparrow;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use okkama_compiler::{SourceFile, commands};
use okkama_sparrow::Instruction;
use okkama_compiler::commands::debugger::{Breakpoint, Debugged, Nowhere};
use okkama_sparrow::stops::Stops;
use sparrow_core::debug::{Frame, Gone, Hold, Reason, Session, Way, session};
use std::path::Path;
use std::thread::JoinHandle;
use std::time::Duration;

struct Stdlib {
    tests: bool,
}

impl ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let file = tree::std_dir().join(format!("{path}.ok"));
        let Ok(text) = std::fs::read_to_string(&file) else { return Ok(None) };
        let name = file.to_string_lossy().into_owned();
        commands::module(name.clone(), name, text, self.tests).map(Some)
    }
}

struct Built {
    module: ir::Module,
    program: okkama_sparrow::Program,
}

type Outcome = Result<i64, String>;

impl Built {
    fn new(text: &str) -> Self {
        let sources = [SourceFile::new("main.ok", text).unwrap()];
        let (module, _) = commands::lower_debug(&sources, false, &mut |tests| Stdlib { tests }).unwrap_or_else(|report| panic!("{}", report.text));
        let program = sparrow::generate(&module).unwrap();
        Self { module, program }
    }

    fn example(name: &str) -> Self {
        Self::new(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/debugger").join(name)).unwrap())
    }

    /// Where it stops: everywhere, or only in the program's own file.
    fn stops(&self, own: bool) -> Vec<Stops> {
        Debugged::new(&self.module, |source| !own || source.name() == "main.ok").stops().to_vec()
    }

    fn start(&self, own: bool, paused: bool) -> (Session, JoinHandle<Outcome>) {
        let (session, hold) = session(&self.stops(own), paused);
        (session, self.run(hold))
    }

    fn run(&self, hold: Hold) -> JoinHandle<Outcome> {
        let bytes = okkama_sparrow::encode(&self.program).unwrap();
        std::thread::spawn(move || {
            sparrow_core::run_held(bytes, Vec::new(), Vec::new(), Default::default(), hold).unwrap().map_err(|(error, _)| error.0)
        })
    }

    /// The line a frame is at.
    fn line(&self, frame: Frame) -> u32 {
        let func = ir::FuncId(frame.function as usize);
        let span = self.module.functions[func.0].span_at(frame.pc).unwrap();
        self.module.source_of(func).unwrap().location(span.start).line
    }
}

/// Paused again at each stop, a run goes from statement to statement; each action that waits is at the call it made.
#[test]
fn a_run_stops_at_each_place_it_comes_to() {
    for name in ["build.ok", "calls.ok", "capture.ok", "flow.ok", "points.ok", "variables.ok"] {
        let built = Built::example(name);
        let stops = built.stops(false);
        let (session, run) = built.start(false, true);
        let (mut count, mut deepest) = (0, 0);
        while let Some(stop) = session.stop() {
            count += 1;
            assert_eq!(stop.number, count);
            let (inner, waiting) = stop.frames.split_first().unwrap();
            assert_eq!(stop.reason, Reason::Pause);
            assert!(stops[inner.function as usize].places.iter().any(|place| place.pc == inner.pc), "{name}: {inner:?}");
            for frame in waiting {
                let code = &built.program.functions[frame.function as usize].code[frame.pc as usize];
                assert!(!matches!(code, Instruction::Const { .. }), "{name}: {frame:?} waits at {code:?}");
            }
            deepest = deepest.max(stop.frames.len());
            session.pause();
            session.go(stop.number, Way::On).unwrap();
        }
        assert_eq!(run.join().unwrap(), Ok(0), "{name}");
        assert!(count > 10 && deepest > 1, "{name}: {count} stops, {deepest} deep");
    }
}

const COUNTING: &str = "module main;
main() is int {
    let sum = [1, 2, 3].reduce(0) -> total, item {
        total + item;
    };
    sum;
}
";

const TASKS: &str = "module main;
object Work {
    async twice(n is int) is int {
        let doubled = await self.same(n) * 2;
        doubled;
    }
    async same(n is int) is int {
        n;
    }
}
async main() is int {
    let first = spawn Work().twice(1);
    let second = spawn Work().twice(2);
    let sum = await first + await second;
    sum;
}
";

/// Each task stops at each of its own statements, and an `await` is not a second stop at the same one.
#[test]
fn the_places_of_tasks_are_those_of_any_action() {
    let built = Built::new(TASKS);
    let (session, run) = built.start(true, true);
    let mut lines = Vec::new();
    while let Some(stop) = session.stop() {
        lines.push(built.line(stop.frames[0]));
        session.pause();
        session.go(stop.number, Way::On).unwrap();
    }
    assert_eq!(run.join().unwrap(), Ok(6));
    lines.sort();
    assert_eq!(lines, [4, 4, 5, 5, 8, 8, 12, 13, 14, 15]);
}

#[test]
fn the_places_come_in_the_order_of_the_program() {
    let built = Built::new(COUNTING);
    let (session, run) = built.start(true, true);
    let mut lines = Vec::new();
    while let Some(stop) = session.stop() {
        lines.push(built.line(stop.frames[0]));
        session.pause();
        session.go(stop.number, Way::On).unwrap();
    }
    assert_eq!(lines, [3, 4, 4, 4, 6]);
    assert_eq!(run.join().unwrap(), Ok(6));
}

/// A question is answered at its stop, any number of times, and refused before, after and elsewhere.
#[test]
fn a_question_belongs_to_one_stop() {
    let built = Built::new(COUNTING);
    let (session, run) = built.start(true, true);
    assert_eq!(session.ask(1, |_| ()), Err(Gone), "nobody has heard of the stop");
    let first = session.stop().unwrap();
    for _ in 0..3 {
        assert_eq!(session.ask(first.number, |stopped| stopped.frames.to_vec()), Ok(first.frames.clone()));
    }
    assert_eq!(session.ask(first.number + 1, |_| ()), Err(Gone));
    assert_eq!(session.go(0, Way::On), Err(Gone));
    session.pause();
    session.go(first.number, Way::On).unwrap();
    assert_eq!(session.go(first.number, Way::On), Err(Gone), "it goes already");
    let second = session.stop().unwrap();
    assert_eq!(session.ask(first.number, |_| ()), Err(Gone));
    assert_eq!(session.ask(second.number, |stopped| stopped.frames.len()), Ok(1));
    session.go(second.number, Way::On).unwrap();
    assert_eq!(session.stop(), None, "nobody paused it");
    assert_eq!(session.ask(second.number, |_| ()), Err(Gone));
    assert_eq!(run.join().unwrap(), Ok(6));
}

const ENDLESS: &str = "module main;
main() is int {
    loop {
        last if 1 > 2;
    }
    0;
}
";

#[test]
fn a_running_program_can_be_paused_and_ended() {
    let built = Built::new(ENDLESS);
    let (session, run) = built.start(true, false);
    assert!(session.stop_within(Duration::from_millis(50)).is_err(), "it runs");
    session.pause();
    let stop = session.stop().unwrap();
    assert_eq!(built.line(stop.frames[0]), 4);
    session.go(stop.number, Way::On).unwrap();
    assert!(session.stop_within(Duration::from_millis(50)).is_err(), "it runs again");
    session.end();
    assert_eq!(session.stop(), None);
    assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()));
}

/// Ended where it is stopped, also when nobody has heard of the stop, and by a debugger that goes away.
#[test]
fn a_stopped_program_can_be_ended() {
    let built = Built::new(ENDLESS);
    for heard in [true, false] {
        for dropped in [true, false] {
            let (session, run) = built.start(true, true);
            if heard {
                session.stop().unwrap();
            }
            if dropped {
                drop(session);
            } else {
                session.end();
                while session.stop().is_some() {}
            }
            assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()), "{heard} {dropped}");
        }
    }
}

/// The stops of a run that goes `way` from each, by line, from a breakpoint on line `from`.
fn steps(text: &str, from: u32, ways: &[Way]) -> Vec<(Reason, u32)> {
    let built = Built::new(text);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let Breakpoint::At { line, places } = debugged.breakpoint("main.ok", from) else { panic!("no line {from}") };
    assert_eq!(line, from);
    let (session, hold) = session(debugged.stops(), false);
    session.breakpoints(places);
    let run = built.run(hold);
    let mut found = Vec::new();
    for way in [&[Way::On], ways].concat() {
        if !found.is_empty() {
            session.go(found.len() as u64, way).unwrap();
        }
        let Some(stop) = session.stop() else { break };
        // Each breakpoint holds for its first stop only.
        session.breakpoints(Vec::new());
        found.push((stop.reason, debugged.line(stop.frames[0].function, stop.frames[0].pc, true).unwrap()));
    }
    session.end();
    while session.stop().is_some() {}
    let _ = run.join().unwrap();
    found
}

fn lines(text: &str, from: u32, ways: &[Way]) -> Vec<u32> {
    steps(text, from, ways).into_iter().map(|(_, line)| line).collect()
}

const ONE_LINE: &str = "module main;
main() is int {
    let a = 1; let b = 2;
    for [1, 2] -> x { a; b; }
    let odd = [1, 2, 3].filter() -> n { n % 2 == 1; }; a;
    b;
}
";

/// A line is one step, whatever stands on it; the body of a collection action is entered as an action is.
#[test]
fn a_step_goes_by_lines() {
    use Way::{Into, Out, Over};
    assert_eq!(lines(ONE_LINE, 3, &[Over, Over, Over, Over]), [3, 4, 5, 6]);
    // Three turns of the body, and the rest of the line after it.
    assert_eq!(lines(ONE_LINE, 5, &[Into, Over, Over, Over, Over]), [5, 5, 5, 5, 5, 6]);
    assert_eq!(lines(ONE_LINE, 5, &[Into, Out, Over]), [5, 5, 5, 6]);
    assert_eq!(lines(ONE_LINE, 4, &[Out]), [4], "nobody waits for main");
}

const CALLED_BACK: &str = "module main;
import \"io/stdout\" take Stdout; enum Bad is Error = (low);
object Guard {
    has name is string;
    Guard(:name);
    name() is string { name; }
    destroy {
        let text = name;
        Stdout().writeln(text);
    }
}
object Work {
    Work() {}
    made() is int {
        let guard = Guard(name: \"a\");
        let other = Guard(name: \"b\");
        guard.name().length();
    }
    failing(n is int) is int {
        confirm n > 1 else throw Bad.low;
        n;
    }
    saved(n is int) is int {
        try {
            self.failing(n);
        }
        catch Bad.low {
            0;
        }
    }
}
main() is int {
    let made = Work().made();
    let saved = Work().saved(1);
    saved;
}
";

/// What an action leaves behind is destroyed without a stop, and a failure ends the actions it passes.
#[test]
fn a_step_passes_destructors_and_follows_a_failure() {
    use Way::{Into, Out, Over};
    assert_eq!(lines(CALLED_BACK, 17, &[Over]), [17, 34]);
    assert_eq!(lines(CALLED_BACK, 17, &[Out]), [17, 34]);
    // Entered, a destructor is an action like any other, and the next one is not its next line.
    assert_eq!(lines(CALLED_BACK, 9, &[Over]), [9, 34]);
    assert_eq!(lines(CALLED_BACK, 9, &[Into, Into]), [9, 8, 9]);
    assert_eq!(lines(CALLED_BACK, 20, &[Over]), [20, 28]);
    assert_eq!(lines(CALLED_BACK, 20, &[Out]), [20, 28]);
}

/// A step over an `await` stays in its task while the others run.
#[test]
fn a_step_stays_in_its_task() {
    use Way::{Into, Out, Over};
    assert_eq!(lines(TASKS, 14, &[Over]), [14, 15]);
    assert_eq!(lines(TASKS, 4, &[Over]), [4, 5]);
    assert_eq!(lines(TASKS, 4, &[Into]), [4, 8]);
    assert_eq!(lines(TASKS, 8, &[Out]), [8, 4]);
}

const LEFT_OUT: &str = "module main;
object Work {
    has n is int;

    Work(:n);

    used() is int {
        // A comment.

        let long = [
            n,
            2
        ];
        long.size();
    }

    unused() is int {
        n;
    }
}
main() is int {
    Work(n: 1).used();
}
test \"one\" {
    test.is(1, 1);
}
";

#[test]
fn a_breakpoint_says_where_it_is_or_why_it_is_nowhere() {
    let built = Built::new(LEFT_OUT);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let at = |line: u32| match debugged.breakpoint("main.ok", line) {
        Breakpoint::At { line, places } => {
            assert!(!places.is_empty());
            Ok(line)
        }
        Breakpoint::Nowhere(why) => Err(why),
    };
    assert_eq!(at(5), Ok(5), "a constructor without a body");
    assert_eq!([7, 8, 9, 10, 11, 14].map(at), [Ok(10), Ok(10), Ok(10), Ok(10), Ok(14), Ok(14)]);
    assert_eq!([1, 2, 3, 6, 15, 16, 19, 23, 99].map(at), [Err(Nowhere::Statement); 9]);
    assert_eq!([17, 18, 24, 25].map(at), [Err(Nowhere::Unreached); 4]);
    assert_eq!(debugged.breakpoint("other.ok", 1), Breakpoint::Nowhere(Nowhere::File));
}

/// Breakpoints change while the program runs, and the one it has just stopped at does not stop it again.
#[test]
fn breakpoints_change_while_the_program_runs() {
    let built = Built::new(&ENDLESS.replace("last if 1 > 2;", "let n = 1;\n        last if n > 2;"));
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let places = |line: u32| match debugged.breakpoint("main.ok", line) {
        Breakpoint::At { places, .. } => places,
        nowhere => panic!("{nowhere:?}"),
    };
    let (session, hold) = session(debugged.stops(), false);
    let run = built.run(hold);
    assert!(session.stop_within(Duration::from_millis(50)).is_err());
    session.breakpoints(places(4));
    let stop = session.stop().unwrap();
    assert_eq!((stop.reason, built.line(stop.frames[0])), (Reason::Breakpoint, 4));
    session.breakpoints([places(4), places(5)].concat());
    session.go(stop.number, Way::On).unwrap();
    let stop = session.stop().unwrap();
    assert_eq!((stop.reason, built.line(stop.frames[0])), (Reason::Breakpoint, 5));
    session.breakpoints(Vec::new());
    session.go(stop.number, Way::On).unwrap();
    assert!(session.stop_within(Duration::from_millis(50)).is_err(), "none is left");
    session.end();
    assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()));
}

/// Whichever way it goes, a program comes to its end, and only its own lines are stops.
#[test]
fn a_program_ends_as_it_would_whatever_the_steps() {
    for name in ["build.ok", "calls.ok", "capture.ok", "flow.ok", "points.ok", "variables.ok"] {
        let built = Built::example(name);
        let mut counts = Vec::new();
        for way in [Way::Into, Way::Over, Way::Out] {
            let (session, run) = built.start(true, true);
            let mut count = 0;
            while let Some(stop) = session.stop() {
                count += 1;
                assert!(built.module.in_root(ir::FuncId(stop.frames[0].function as usize)), "{name}");
                session.go(stop.number, way).unwrap();
            }
            assert_eq!(run.join().unwrap(), Ok(0), "{name} {way:?}");
            counts.push(count);
        }
        assert!(counts[0] > counts[1] && counts[1] > counts[2], "{name}: {counts:?}");
    }
}

/// The work for a debugger grows with the program and not with its square.
#[test]
fn a_long_action_is_ready_at_once() {
    let body: String = (0..20_000).map(|index| format!("    let a{index} = Work().same({index}) + 1;\n")).collect();
    let built = Built::new(&format!("module main;\nobject Work {{\n    Work() {{}}\n    same(n is int) is int {{ n; }}\n}}\nmain() is int {{\n{body}    0;\n}}\n"));
    let start = std::time::Instant::now();
    let stops = built.stops(true);
    let took = start.elapsed();
    assert!(stops.iter().any(|stops| stops.places.len() == 20_001 && stops.returns.len() >= 20_000));
    assert!(took < Duration::from_secs(5), "{took:?}");
    eprintln!("took {took:?}");
}
