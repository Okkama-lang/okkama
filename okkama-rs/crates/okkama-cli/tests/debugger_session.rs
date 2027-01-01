//! A run under a debugger (#1865): it stops at a place, answers questions there, goes on and ends.
mod tree;

use okkama_compiler::codegen::sparrow;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
use okkama_compiler::{SourceFile, commands};
use okkama_sparrow::Instruction;
use sparrow_core::debug::{Frame, Gone, Hold, Session, session};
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

    /// Every place, or only those of the program's own file.
    fn places(&self, own: bool) -> Vec<Vec<u32>> {
        self.module.functions.iter().enumerate()
            .map(|(index, function)| match !own || self.module.in_root(ir::FuncId(index)) {
                true => function.points().iter().map(|point| point.pc).collect(),
                false => Vec::new(),
            })
            .collect()
    }

    fn start(&self, own: bool, paused: bool) -> (Session, JoinHandle<Outcome>) {
        let (session, hold) = session(&self.places(own), paused);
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
        let places = built.places(false);
        let (session, run) = built.start(false, true);
        let (mut count, mut deepest) = (0, 0);
        while let Some(stop) = session.stop() {
            count += 1;
            assert_eq!(stop.number, count);
            let (inner, waiting) = stop.frames.split_first().unwrap();
            assert!(places[inner.function as usize].contains(&inner.pc), "{name}: {inner:?}");
            for frame in waiting {
                let code = &built.program.functions[frame.function as usize].code[frame.pc as usize];
                assert!(!matches!(code, Instruction::Const { .. }), "{name}: {frame:?} waits at {code:?}");
            }
            deepest = deepest.max(stop.frames.len());
            session.pause();
            session.go(stop.number).unwrap();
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
        session.go(stop.number).unwrap();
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
        session.go(stop.number).unwrap();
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
    assert_eq!(session.go(0), Err(Gone));
    session.pause();
    session.go(first.number).unwrap();
    assert_eq!(session.go(first.number), Err(Gone), "it goes already");
    let second = session.stop().unwrap();
    assert_eq!(session.ask(first.number, |_| ()), Err(Gone));
    assert_eq!(session.ask(second.number, |stopped| stopped.frames.len()), Ok(1));
    session.go(second.number).unwrap();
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
    session.go(stop.number).unwrap();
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
