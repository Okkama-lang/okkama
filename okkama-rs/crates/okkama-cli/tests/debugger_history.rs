//! What a run under a debugger has passed can be looked at again (#1879).
mod tree;

use okkama_compiler::codegen::sparrow;
use okkama_compiler::commands::debugger::Debugged;
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use okkama_compiler::{SourceFile, commands, ir};
use okkama_sparrow::stops::Stops;
use sparrow_core::debug::{Back, Frame, MAIN, Path, Reason, Session, Stop, Stopped, Way, session};
use std::thread::JoinHandle;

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
    stops: Vec<Stops>,
}

type Outcome = Result<i64, String>;

/// Everything a debugger can read of a task: of each action its place and all its registers, with their first parts.
type Seen = Vec<(Frame, Vec<Option<String>>)>;

fn seen(stopped: &Stopped<'_>, registers: &[usize]) -> Seen {
    let show = |frame: usize, register: usize| {
        let path = Path { task: None, frame, register: register as u32, parts: Vec::new() };
        let shown = stopped.value(&path, 300)?;
        let parts: Vec<_> = stopped.parts(&path, 0, 5, 100).into_iter().map(|(name, part)| format!("{name}={}", part.text)).collect();
        Some(format!("{}: {} {} {parts:?}", shown.ty, shown.text, shown.destroyed))
    };
    stopped.frames.iter().enumerate().map(|(index, &frame)| (frame, (0..registers[frame.function as usize]).map(|register| show(index, register)).collect())).collect()
}

impl Built {
    fn new(text: &str) -> Self {
        let sources = [SourceFile::new("main.ok", text).unwrap()];
        let (module, _) = commands::lower_debug(&sources, false, &mut |tests| Stdlib { tests }).unwrap_or_else(|report| panic!("{}", report.text));
        let program = sparrow::generate(&module).unwrap();
        let stops = Debugged::new(&module, |source| source.name() == "main.ok").stops().to_vec();
        Self { module, program, stops }
    }

    fn example(name: &str) -> Self {
        Self::new(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/debugger").join(name)).unwrap())
    }

    fn start(&self, paused: bool, remembered: usize) -> (Session, JoinHandle<Outcome>) {
        let (session, hold) = session(&self.stops, paused);
        session.remember(remembered);
        session.errors(false, true);
        let bytes = okkama_sparrow::encode(&self.program).unwrap();
        let run = std::thread::spawn(move || {
            sparrow_core::run_held(bytes, Vec::new(), Vec::new(), Default::default(), hold).unwrap().map_err(|(error, _)| error.0)
        });
        (session, run)
    }

    fn line(&self, stop: &Stop) -> u32 {
        let frame = stop.frames[0];
        let func = ir::FuncId(frame.function as usize);
        self.module.source_of(func).unwrap().location(self.module.functions[func.0].span_at(frame.pc).unwrap().start).line
    }

    /// The places of a line.
    fn at(&self, line: u32) -> Vec<(u32, u32)> {
        let all = self.stops.iter().enumerate().flat_map(|(function, stops)| stops.places.iter().map(move |place| (function as u32, place)));
        all.filter(|(_, place)| place.line == line).map(|(function, place)| (function, place.pc)).collect()
    }

    fn is_place(&self, frame: Frame) -> bool {
        self.stops[frame.function as usize].places.iter().any(|place| place.pc == frame.pc)
    }

    fn see(&self, session: &Session, stop: &Stop) -> Seen {
        let registers: Vec<usize> = self.program.functions.iter().map(|function| function.registers.len()).collect();
        session.ask(stop.number, move |stopped| seen(stopped, &registers)).unwrap()
    }
}

fn next(session: &Session, stop: &Stop, way: Way) -> Option<Stop> {
    session.go(stop.number, way).unwrap();
    session.stop()
}

fn back(session: &Session, stop: &Stop, back: Back) -> Stop {
    session.back(stop.number, stop.task, back).unwrap();
    session.stop().unwrap()
}

const SELF: &str = "module main;
object Log {
    Log() {}
    keep(shape is Shape) is int { let kept = [shape]; kept.size(); }
}
object Shape {
    has sides is int;
    has name is string;
    has seen is int;
    Shape(count is int, log is Log) {
        sides = count;
        name = `shape {count}`;
        let kept = log.keep(self);
        seen = kept;
        let all = kept + count;
        confirm all > 0 else panic \"none\";
    }
    count() is int { sides; }
    wider(by is int) is ^Shape {
        ^sides = sides + by;
        ^name = `{name} and {by}`;
    }
}
main() is int {
    let first = Shape(3, Log());
    let second = first.wider(2);
    let all = [first, second].map() -> shape { shape.count() * 2; };
    let most = all.reduce(0) -> sum, each {
        let more = sum + each;
        more;
    };
    most;
}
";

/// What was seen when the run came to a statement is seen again there from further on: each action, each register, each object.
#[test]
fn the_past_is_what_it_was() {
    let mut programs: Vec<(String, Built)> = ["build.ok", "calls.ok", "capture.ok", "flow.ok", "points.ok", "variables.ok"].iter().map(|name| (name.to_string(), Built::example(name))).collect();
    programs.push(("self".to_string(), Built::new(SELF)));
    for (name, built) in programs {
        for way in [Way::Into, Way::Over] {
            // How many stops there are, to stand at the last one the next time.
            let count = {
                let (session, run) = built.start(true, 0);
                let mut stop = session.stop();
                let mut count = 0;
                while let Some(at) = stop {
                    count += 1;
                    stop = next(&session, &at, way);
                }
                let _ = run.join().unwrap();
                count
            };
            let (session, run) = built.start(true, 100_000);
            let mut stop = session.stop().unwrap();
            let mut live = Vec::new();
            for _ in 1..count {
                live.push((stop.clone(), built.see(&session, &stop)));
                stop = next(&session, &stop, way).unwrap();
            }
            let last = (stop.clone(), built.see(&session, &stop));
            // The middle of a statement is not remembered.
            live.retain(|(stop, _)| built.is_place(stop.frames[0]));
            stop = back(&session, &stop, Back::Breakpoint);
            assert_eq!((stop.reason, stop.past), (Reason::First, true), "{name}");
            for (then, was) in &live {
                assert!(stop.past);
                assert_eq!((built.line(&stop), &stop.frames, stop.running), (built.line(then), &then.frames, then.running), "{name} {way:?}");
                assert_eq!(&built.see(&session, &stop), was, "{name} {way:?}: line {}", built.line(&stop));
                stop = next(&session, &stop, way).unwrap();
            }
            assert_eq!((stop.past, stop.reason, &stop.frames, built.see(&session, &stop)), (false, last.0.reason, &last.0.frames, last.1), "{name} {way:?}");
            // The way back over the calls is the way there.
            if way == Way::Over {
                let mut lines: Vec<u32> = live.iter().map(|(stop, _)| built.line(stop)).collect();
                lines.dedup();
                let mut way_back = Vec::new();
                loop {
                    stop = back(&session, &stop, Back::Line);
                    if stop.reason == Reason::First {
                        break;
                    }
                    way_back.insert(0, built.line(&stop));
                }
                // A turn of a loop that stays on its line is a stop on the way back.
                way_back.dedup();
                assert_eq!(way_back, lines, "{name}");
            }
            drop(session);
            let _ = run.join().unwrap();
        }
    }
}

const ENDS: &str = "module main;
enum Bad is Error = (big(by is int));
object Box {
    has n is int;
    Box(:n);
    check(limit is int) is int {
        let over = n - limit;
        confirm over < 0 else throw Bad.big(over);
        n;
    }
}
main() is int {
    for [1, 2, 3, 4] -> n {
        let box = Box(:n);
        box.check(3);
    }
    0;
}
";

/// An error that nobody caught has ended the program: how it came to that is still there.
#[test]
fn a_program_that_has_ended_is_looked_back_at() {
    let built = Built::new(ENDS);
    let (session, run) = built.start(false, 1000);
    let over = session.stop().unwrap();
    assert_eq!((over.reason, over.past), (Reason::Uncaught, false));
    let stop = back(&session, &over, Back::Line);
    assert_eq!((built.line(&stop), stop.task, stop.frames.len()), (8, MAIN, 2));
    assert!(built.see(&session, &stop)[0].1.contains(&Some("int: 0 false []".to_string())));
    let stop = back(&session, &stop, Back::Line);
    assert_eq!(built.line(&stop), 7);
    let stop = back(&session, &stop, Back::Line);
    assert_eq!((built.line(&stop), stop.frames.len()), (15, 1), "who called it");
    // A breakpoint that is set now is one of what was.
    session.breakpoints(built.at(14));
    let mut stop = stop;
    for reason in [Reason::Breakpoint, Reason::Breakpoint, Reason::Breakpoint, Reason::First] {
        stop = back(&session, &stop, Back::Breakpoint);
        assert_eq!(stop.reason, reason);
    }
    for _ in 0..3 {
        stop = next(&session, &stop, Way::On).unwrap();
        assert_eq!((stop.reason, built.line(&stop), stop.past), (Reason::Breakpoint, 14, true));
    }
    stop = next(&session, &stop, Way::On).unwrap();
    assert_eq!((stop.reason, &stop.frames, &stop.error, stop.past), (Reason::Uncaught, &over.frames, &over.error, false));
    assert_eq!(next(&session, &stop, Way::On), None);
    assert!(run.join().unwrap().is_err());
}

/// The run keeps the last statements and no more, and none when it is told so.
#[test]
fn what_is_remembered_has_an_end() {
    let text = "module main;
main() is int {
    for [1..=1000] -> n {
        let twice = n * 2;
        twice;
    }
    0;
}
";
    let built = Built::new(text);
    for (remembered, lines) in [(5, vec![4, 5, 4, 5]), (0, Vec::new())] {
        let (session, run) = built.start(false, remembered);
        session.breakpoints(built.at(7));
        let mut stop = session.stop().unwrap();
        let mut seen = Vec::new();
        loop {
            stop = back(&session, &stop, Back::Line);
            if stop.reason == Reason::First {
                break;
            }
            seen.insert(0, built.line(&stop));
        }
        assert_eq!(seen, lines, "{remembered}");
        drop(session);
        let _ = run.join().unwrap();
    }
}

const TASKS: &str = "module main;
import \"time\" take Duration, Millisecond, SystemClock;
object Work {
    async outer(n is int) is int {
        let inner = await self.inner(n);
        inner + 1;
    }
    async inner(n is int) is int {
        let before = n * 10;
        await SystemClock().wait(Duration(n * Millisecond));
        let after = before + 1;
        after;
    }
}
async main() is int {
    let first = spawn Work().outer(1);
    let second = spawn Work().outer(40);
    let one = await first;
    let two = await second;
    one + two;
}
";

/// A step back stays in its task, also past an `await`; the others are shown as they were.
#[test]
fn tasks_are_looked_back_at() {
    let built = Built::new(TASKS);
    let (session, run) = built.start(false, 1000);
    session.breakpoints(built.at(20));
    let end = session.stop().unwrap();
    assert_eq!((end.task, built.line(&end)), (MAIN, 20));
    session.breakpoints(built.at(11));
    let mut stop = back(&session, &end, Back::Breakpoint);
    assert_eq!((stop.task, built.line(&stop), stop.frames.len(), stop.running), (3, 11, 2, 1));
    for line in [10, 9, 5] {
        stop = back(&session, &stop, Back::Line);
        assert_eq!((stop.task, built.line(&stop)), (3, line));
        let tasks = session.ask(stop.number, |stopped| stopped.tasks()).unwrap();
        // Both were there, whoever has ended since.
        assert!(tasks.iter().any(|task| task.number == MAIN) && tasks.iter().any(|task| task.number == 2), "{tasks:?}");
    }
    // On again, in the same task and past its `await`.
    session.breakpoints(Vec::new());
    for line in [9, 10, 11, 12, 6] {
        stop = next(&session, &stop, if line == 9 { Way::Into } else { Way::Over }).unwrap();
        assert_eq!((stop.task, built.line(&stop)), (3, line));
    }
    drop(session);
    let _ = run.join().unwrap();
}
