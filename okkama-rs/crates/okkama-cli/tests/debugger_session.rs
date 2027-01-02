//! A run under a debugger: it stops at a place, answers questions there, goes on and ends (#1865); breakpoints and steps (#1866).
mod tree;

use okkama_compiler::codegen::sparrow;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use okkama_compiler::{SourceFile, commands};
use okkama_sparrow::Instruction;
use okkama_compiler::commands::debugger::{Breakpoint, Debugged, Held, Nowhere};
use okkama_sparrow::stops::Stops;
use sparrow_core::debug::{Frame, Gone, Hold, MAIN, Path, Reason, Session, Stop, Way, session};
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
        Self::new(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/debugger").join(name)).unwrap())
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

    /// The lines of the actions of the program's own file.
    fn stack(&self, frames: &[Frame]) -> Vec<u32> {
        let own = |frame: &&Frame| self.module.source_of(ir::FuncId(frame.function as usize)).is_some_and(|source| source.name() == "main.ok");
        frames.iter().filter(own).map(|&frame| self.line(frame)).collect()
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

/// Nothing runs for a second, then line 10 does; main then waits for an hour.
const WAITING: &str = "module main;
import \"time\" take Duration, Hour, Millisecond, SystemClock;
object Work {
    has clock is SystemClock;

    Work(:clock);

    async late() is int {
        await clock.wait(Duration(1000 * Millisecond));
        let one = 1;
        one + 1;
    }
}
async main() is int {
    let work = spawn Work(clock: SystemClock()).late();
    let done = await work;
    await SystemClock().wait(Duration(Hour));
    done;
}
";

/// Every task waits: the run stops in the program's own, with the actions that wait, answers, goes on, and stops there again.
#[test]
fn a_waiting_program_can_be_paused() {
    let built = Built::new(&WAITING.replace("1000 * Millisecond", "Hour"));
    let (session, run) = built.start(true, false);
    let first = waits(&session).number;
    session.go(first, Way::On).unwrap();
    for number in first + 1..first + 4 {
        session.pause();
        let stop = session.stop().unwrap();
        assert_eq!((stop.number, stop.reason, stop.task, stop.running, stop.error.as_ref()), (number, Reason::Pause, MAIN, 0, None));
        assert_eq!(built.stack(&stop.frames), [16]);
        let tasks = session.ask(number, |stopped| stopped.tasks()).unwrap();
        assert_eq!(tasks.iter().map(|task| (task.number, task.waits_for, task.cancelled)).collect::<Vec<_>>(), [(MAIN, Some(2), false), (2, None, false)]);
        assert_eq!((&tasks[0].frames, built.stack(&tasks[1].frames)), (&stop.frames, vec![9]));
        let nothing = Path { task: Some(7), frame: 0, register: 0, parts: Vec::new() };
        assert_eq!(session.ask(number, move |stopped| (stopped.frames.len(), stopped.value(&nothing, 10))), Ok((1, None)));
        session.go(number, Way::On).unwrap();
        assert_eq!(session.go(number, Way::On), Err(Gone), "it goes already");
    }
    session.end();
    assert_eq!(session.stop(), None);
    assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()));
}

/// The stop of a run once all its tasks wait.
fn waits(session: &Session) -> Stop {
    loop {
        session.pause();
        let stop = session.stop().unwrap();
        if stop.running == 0 {
            return stop;
        }
        session.go(stop.number, Way::On).unwrap();
    }
}

/// A step of a task that waits ends when it goes on, whatever the others do. Time does not stop with the program.
#[test]
fn a_step_from_a_waiting_program_stays_in_the_task() {
    let built = Built::new(WAITING);
    std::thread::scope(|scope| {
        for (task, way, line) in [(MAIN, Way::Into, 17), (MAIN, Way::Over, 17), (2, Way::Into, 10), (2, Way::Over, 10), (2, Way::Out, 17)] {
            let built = &built;
            scope.spawn(move || {
                let (session, run) = built.start(true, false);
                session.go_in(waits(&session).number, task, way).unwrap();
                let stop = session.stop().unwrap();
                assert_eq!((stop.reason, built.line(stop.frames[0])), (Reason::Step, line), "{task} {way:?}");
                drop(session);
                assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()));
            });
        }
    });
}

/// Given while it runs and waits, they hold when a task goes on.
#[test]
fn a_waiting_program_takes_breakpoints() {
    let built = Built::new(WAITING);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let (session, hold) = session(debugged.stops(), false);
    let run = built.run(hold);
    session.go(waits(&session).number, Way::On).unwrap();
    let Breakpoint::At { places, .. } = debugged.breakpoint("main.ok", 11) else { panic!("line 11") };
    session.breakpoints(places);
    let stop = session.stop().unwrap();
    assert_eq!((stop.reason, built.line(stop.frames[0])), (Reason::Breakpoint, 11));
    drop(session);
    assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()));
}

/// A future nobody awaits yet runs nothing: a step passes the line that makes it, and its body comes at the `await`.
#[test]
fn a_cold_future_is_entered_where_it_is_awaited() {
    let text = "module main;
object Work {
    Work();

    async one() is int {
        1;
    }
}
async main() is int {
    let work = Work();
    let made = work.one();
    let other = 2;
    let one = await made;
    one + other;
}
";
    assert_eq!(lines(text, 11, &[Way::Into, Way::Into, Way::Into]), [11, 12, 13, 6]);
    assert_eq!(lines(text, 13, &[Way::Over]), [13, 14]);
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

const ERRORS: &str = "module main;
import \"strings\" take Number;
enum Bad is Error = (low(by is int));
object Guard {
    Guard();
    destroy { let gone = 1; gone; }
}
object Work {
    Work();

    checked(by is int) is int {
        let guard = Guard();
        throw Bad.low(by) if by > 2;
        by;
    }

    passed(by is int) is int {
        try { self.checked(by); }
        catch error is Bad { throw error; }
    }

    async later(by is int) is int {
        self.checked(by);
    }
}
async main() is int {
    let tried = try? Work().passed(3);
    let read = try? Number(\"x\").int();
    let task = spawn Work().later(4);
    await task;
}
";

/// What a run stops at with these filters: the reason, the type and text of the error, and the lines of the stack.
fn errors(text: &str, raised: bool, uncaught: bool) -> (Vec<(Reason, String, Vec<u32>)>, Outcome) {
    let built = Built::new(text);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let (session, hold) = session(debugged.stops(), false);
    session.errors(raised, uncaught);
    let run = built.run(hold);
    let mut found = Vec::new();
    while let Some(stop) = session.stop() {
        let error = stop.error.unwrap();
        let own = |frame: &&Frame| built.module.source_of(ir::FuncId(frame.function as usize)).is_some_and(|source| source.name() == "main.ok");
        found.push((stop.reason, format!("{}: {}", error.ty, error.text), stop.frames.iter().filter(own).map(|&frame| built.line(frame)).collect()));
        session.go(stop.number, Way::On).unwrap();
    }
    (found, run.join().unwrap())
}

/// An error stops once, where it arises or where std passes it on, whatever it unwinds on its way; `throw error` in a `catch`
/// is another. A task has the actions of its own, not who spawned it. The one that ends the program stops at the end. The program ends as it does without a debugger.
#[test]
fn an_error_stops_where_it_arises_and_at_the_end() {
    let raised = vec![
        (Reason::Raised, "Bad: Bad.low(3)".to_string(), vec![13, 18, 27]),
        (Reason::Raised, "Bad: Bad.low(3)".to_string(), vec![19, 27]),
        (Reason::Raised, "StringsError: StringsError.not_int(\"x\")".to_string(), vec![28]),
        (Reason::Raised, "Bad: Bad.low(4)".to_string(), vec![13, 23]),
    ];
    let uncaught = vec![(Reason::Uncaught, "Bad: Bad.low(4)".to_string(), vec![13, 23, 30])];
    let (none, plain) = errors(ERRORS, false, false);
    assert_eq!(none, []);
    assert!(plain.is_err());
    assert_eq!(errors(ERRORS, true, false), (raised.clone(), plain.clone()));
    assert_eq!(errors(ERRORS, false, true), (uncaught.clone(), plain.clone()));
    assert_eq!(errors(ERRORS, true, true), ([raised, uncaught].concat(), plain));

    let machine = "module main;\nmain() is int {\n    let all = [1, 2];\n    all[7];\n}\n";
    let told = "RuntimeError: Array index out of bounds: index 7, length 2".to_string();
    let (found, end) = errors(machine, true, true);
    assert_eq!(found, [(Reason::Raised, told.clone(), vec![4]), (Reason::Uncaught, told.clone(), vec![4])]);
    assert_eq!(end, Err(told));
}

/// Where an error arises every action still has its variables, and a step goes to who catches it. At the end there are none.
#[test]
fn an_error_has_the_variables_of_its_actions() {
    let built = Built::new(ERRORS);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    for (way, line) in [(Way::Into, 6), (Way::Over, 19), (Way::Out, 19)] {
        let (session, hold) = session(debugged.stops(), false);
        session.errors(true, true);
        let run = built.run(hold);
        let stop = session.stop().unwrap();
        let names = names(&debugged, &stop, 0);
        let by = names.iter().find(|(name, _)| name == "by").unwrap().1;
        let value = |frame, register| move |stopped: &sparrow_core::debug::Stopped<'_>| {
            stopped.value(&Path { task: None, frame, register, parts: Vec::new() }, 100).map(|value| value.text)
        };
        assert_eq!(session.ask(stop.number, value(0, by)), Ok(Some("3".to_string())));
        session.go(stop.number, way).unwrap();
        let stop = session.stop().unwrap();
        assert_eq!((stop.reason, built.line(stop.frames[0])), (Reason::Step, line), "{way:?}");
        session.errors(false, true);
        session.go(stop.number, Way::On).unwrap();
        let stop = session.stop().unwrap();
        assert_eq!(stop.reason, Reason::Uncaught);
        assert_eq!(session.ask(stop.number, value(0, by)), Ok(None));
        session.go(stop.number, Way::Over).unwrap();
        assert_eq!(session.stop(), None);
        assert!(run.join().unwrap().is_err());
    }
}

/// Ended at an error, a program ends as at any stop; one that is interrupted has no error.
#[test]
fn a_program_can_be_ended_at_an_error() {
    let built = Built::new(ERRORS);
    let (session, hold) = session(&built.stops(true), false);
    session.errors(true, true);
    let run = built.run(hold);
    assert_eq!(session.stop().unwrap().reason, Reason::Raised);
    session.end();
    assert_eq!(session.stop(), None);
    assert_eq!(run.join().unwrap(), Err("Execution interrupted".to_string()));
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
    let body: String = (0..4_000).map(|index| format!("    let a{index} = Work().same({index}) + 1;\n")).collect();
    let built = Built::new(&format!("module main;\nobject Work {{\n    Work() {{}}\n    same(n is int) is int {{ n; }}\n}}\nmain() is int {{\n{body}    0;\n}}\n"));
    let start = std::time::Instant::now();
    let stops = built.stops(true);
    let took = start.elapsed();
    assert!(stops.iter().any(|stops| stops.places.len() == 4_001 && stops.returns.len() >= 4_000));
    assert!(took < Duration::from_secs(2), "{took:?}");
}

const VALUES: &str = "module main;
role Named { name() is string; }
enum Sent = (waiting, sent(by is string, days is int));
object Line {
    has sku is string;
    Line(:sku);
}
object Order does Named {
    has id is int;
    has note is string;
    has lines is @Line;
    Order(:id, :note, :lines);
    name() is string { note; }
    first() is int {
        once let sum = id + 1;
        sum;
    }
    shows Card {
        title is string { note + \"!\"; }
        number is int { id; }
    }
}
object Conn {
    has port is int;
    Conn(:port);
    destroy { let gone = port; }
}
object Work {
    Work() {}
    look(order is Order, named is Named, text is string) is int {
        let card = order::Card;
        let box is any = order;
        let sent = Sent.sent(\"DHL\", 3);
        let maybe is Maybe<int> = Maybe.none;
        let many = (0..1000).map($);
        let bytes = [byte(1), byte(182), byte(208), byte(9)];
        let prices is %string:int = [\"a\": 1, \"b\": 2];
        let keyed is %int:Line = [7: Line(sku: \"k\")];
        let act = (n is int) is int { n; };
        let big = 2.pow(70);
        let half = 0.5;
        let flag = true;
        let letter = 'x';
        let span = 1..=3;
        0;
    }
}
main() is int {
    let order = Order(id: 1, note: \"n\", lines: [Line(sku: \"s\")]);
    let long = \"ж\".repeat(5000);
    let conn = Conn(port: 80);
    Work().look(order, order, long);
}
";

/// The names of frame `frame` with their registers.
fn names(debugged: &Debugged, stop: &Stop, frame: usize) -> Vec<(String, u32)> {
    let at = stop.frames[frame];
    debugged.variables(at.function, at.pc).into_iter().filter_map(|seen| match seen.held {
        Held::Register(register) => Some((seen.name, register)),
        Held::Making { .. } => None,
    }).collect()
}

/// Values of each kind with their types and parts; nothing of the program runs to show them.
#[test]
fn a_stop_shows_values_and_their_parts() {
    let built = Built::new(VALUES);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let last = VALUES.lines().position(|line| line.contains("let span")).unwrap() as u32 + 1;
    let Breakpoint::At { places, .. } = debugged.breakpoint("main.ok", last) else { panic!("no line {last}") };
    let (session, hold) = session(debugged.stops(), false);
    session.breakpoints(places);
    let run = built.run(hold);
    let stop = session.stop().unwrap();
    let find = |frame: usize, name: &str| names(&debugged, &stop, frame).into_iter().find(|(found, _)| found == name).unwrap_or_else(|| panic!("no {name}")).1;
    let shown = |frame: usize, name: &str, parts: &[usize], limit: usize| {
        let path = Path { task: None, frame, register: find(frame, name), parts: parts.to_vec() };
        session.ask(stop.number, move |stopped| stopped.value(&path, limit)).unwrap()
    };
    let text = |name: &str, parts: &[usize]| shown(0, name, parts, 200).map(|shown| (shown.text, shown.ty, shown.parts));
    let is = |text: &str, ty: &str, parts: usize| Some((text.to_string(), ty.to_string(), parts));
    let parts = |name: &str, path: &[usize], from: usize, count: usize| {
        let path = Path { task: None, frame: 0, register: find(0, name), parts: path.to_vec() };
        let found = session.ask(stop.number, move |stopped| stopped.parts(&path, from, count, 200)).unwrap();
        found.into_iter().map(|(name, shown)| format!("{name} = {}", shown.text)).collect::<Vec<_>>()
    };
    let order = "Order { id: 1, note: \"n\", lines: @Line (1) [Line { sku: \"s\" }] }";
    for name in ["order", "named", "box"] {
        assert_eq!(text(name, &[]), is(order, "Order", 4), "{name}");
    }
    assert_eq!(parts("order", &[], 0, 9), ["id = 1", "note = \"n\"", "lines = @Line (1) [Line { sku: \"s\" }]", "::Card = <not evaluated>"]);
    assert_eq!(text("order", &[2, 0, 0]), is("\"s\"", "string", 0), "a part of a part of a part");
    assert_eq!(text("order", &[3]), is("<not evaluated>", "Order::Card", 2));
    assert_eq!(text("card", &[]).unwrap().1, "Order::Card");
    for view in [("order", &[3][..]), ("card", &[])] {
        assert_eq!(parts(view.0, view.1, 0, 9), ["title = <not evaluated>", "number = <not evaluated>"]);
    }
    assert_eq!(text("card", &[1]), is("<not evaluated>", "int", 0));
    assert_eq!(text("sent", &[]), is("Sent.sent(\"DHL\", 3)", "Sent", 2));
    assert_eq!(parts("sent", &[], 0, 9), ["by = \"DHL\"", "days = 3"]);
    assert_eq!(text("maybe", &[]), is("Maybe.none", "Maybe<int>", 0));
    assert_eq!(text("many", &[]).unwrap().2, 1000);
    assert!(text("many", &[]).unwrap().0.ends_with("18, 19, ... 980 more]"));
    assert_eq!(parts("many", &[], 998, 9), ["[998] = 998", "[999] = 999"]);
    assert_eq!(parts("bytes", &[], 1, 2), ["[1] = 182", "[2] = 208"]);
    assert_eq!(parts("prices", &[], 0, 9), ["\"a\" = 1", "\"b\" = 2"]);
    assert_eq!(parts("keyed", &[], 0, 9), ["7 = Line { sku: \"k\" }"]);
    assert_eq!(text("keyed", &[0, 0]), is("\"k\"", "string", 0));
    assert_eq!(text("act", &[]), is("<action>", "(int) is int", 0));
    for (name, value, ty) in [("big", "1180591620717411303424", "int"), ("half", "0.5", "float"), ("flag", "true", "bool"), ("letter", "'x'", "char")] {
        assert_eq!(text(name, &[]), is(value, ty, 0), "{name}");
    }
    // A long text is cut, between characters, and a longer limit shows more of it.
    let long = shown(0, "text", &[], 100).unwrap().text;
    assert!(long.starts_with("\"жж") && long.ends_with("ж...") && long.len() < 110, "{long}");
    assert_eq!(shown(0, "text", &[], 20_000).unwrap().text, format!("\"{}\"", "ж".repeat(5000)));
    // The caller, and what there is not.
    assert_eq!(shown(1, "conn", &[], 200).unwrap().text, "Conn { port: 80 }");
    assert_eq!(names(&debugged, &stop, 1).into_iter().map(|(name, _)| name).collect::<Vec<_>>(), ["order", "long", "conn"]);
    assert_eq!(text("order", &[9]), None);
    assert_eq!(text("order", &[0, 0]), None);
    assert!(!names(&debugged, &stop, 0).iter().any(|(name, _)| name == "span"), "not before its line");
    session.go(stop.number, Way::Over).unwrap();
    let stop = session.stop().unwrap();
    let path = Path { task: None, frame: 0, register: names(&debugged, &stop, 0).into_iter().find(|(name, _)| name == "span").unwrap().1, parts: Vec::new() };
    assert_eq!(session.ask(stop.number, move |stopped| stopped.value(&path, 200)).unwrap().unwrap().text, "1..=3");
    session.go(stop.number, Way::On).unwrap();
    assert_eq!(session.stop(), None);
    assert_eq!(run.join().unwrap(), Ok(0));
}

const CLOSED: &str = "module main;
object Conn {
    has port is int;
    Conn(:port);
    port() is int { port; }
    destroy { let gone = port; }
}
object Work {
    Work() {}
    use(conn is Conn) is int { conn.port(); }
}
main() is int {
    let conn = Conn(port: 80);
    let used = Work().use(conn);
    used;
}
";

/// An object that is destroyed says so, and its destructor still sees what it has.
#[test]
fn a_destructor_shows_its_object() {
    let built = Built::new(CLOSED);
    let debugged = Debugged::new(&built.module, |source| source.name() == "main.ok");
    let (session, hold) = session(debugged.stops(), true);
    let run = built.run(hold);
    let mut seen = Vec::new();
    while let Some(stop) = session.stop() {
        for (name, register) in names(&debugged, &stop, 0).into_iter().filter(|(name, _)| name == "conn" || name == "self") {
            let path = Path { task: None, frame: 0, register, parts: Vec::new() };
            let shown = session.ask(stop.number, move |stopped| stopped.value(&path, 200)).unwrap().unwrap();
            let line = debugged.line(stop.frames[0].function, stop.frames[0].pc, true).unwrap();
            seen.push((line, name, shown.text, shown.destroyed));
        }
        session.go(stop.number, Way::Into).unwrap();
    }
    assert_eq!(run.join().unwrap(), Ok(80));
    assert!(seen.iter().filter(|(_, _, text, _)| text.starts_with("Conn")).all(|(line, _, text, destroyed)| text == "Conn { port: 80 }" && *destroyed == (*line == 6)), "{seen:?}");
}
