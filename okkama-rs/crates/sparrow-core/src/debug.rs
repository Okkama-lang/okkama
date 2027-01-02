//! A debugger's hold on a run (#1865): the run stops at a place, answers questions, and goes on.
//!
//! [`session`] makes two ends. The [`Hold`] goes with the run to the VM thread; the [`Session`] stays with the debugger, on any
//! other thread. Only the VM thread touches the runtime: a question is a function it runs while it is stopped
//! ([`Session::ask`]), and what comes back holds nothing of the runtime.
//!
//! The run stops only at the places the hold was made with, the instructions of `okkama_compiler::ir::InstKind::Point`, which do
//! nothing: there no operation is half done. The interpreter's loop is compiled twice from one text, and only the one
//! for a held run looks at places (`interp::run`).
//!
//! It stops where a breakpoint is, where a step ends (#1866) and where it was paused. A step goes by lines: it ends where a
//! line begins, or in the middle of one that an action has come back to. The run keeps the step, so no stop of it is a message.
//!
//! A run that only waits, for a timer, a socket or a native answer, comes to no place. Its scheduler looks at the debugger
//! meanwhile (#1867), and in such a stop no action is in progress. What it waits for goes on outside; nothing of the program runs.
//!
//! All tasks stop together (#1876), and the debugger can look at each ([`Stopped::tasks`]) and step in each ([`Session::go_in`]).
//!
//! An error stops it in two ways (#1869). Where one arises ([`Reason::Raised`]), before any handler runs, the whole stack is
//! there with its variables. Whether somebody will catch it nobody can tell then. An error that nobody caught stops the run once
//! more ([`Reason::Uncaught`]): it is over, so there is only the way the error took.
//!
//! Who made the hold may look at a breakpoint first ([`Hold::on_breakpoint`], #1874): it counts, tests a condition or writes a line,
//! on the VM thread, and the run goes on without a message when it says so. What it may ask the program is a [`Term`] (#1873).
//!
//! A run that is told to ([`Session::remember`], #1879) keeps what it has passed, and a stopped one is looked at there: an order to go
//! back, or on from there, moves the look and not the run ([`history`]).
//!
//! A function that no way leads from to a place runs as machine code once it is hot, in any run (#1878, [`closed`]): most of std does.
//!
//! Each stop has a number. A question or an order to go on names it, so one that comes late is refused instead of
//! meeting another stop.

#[cfg(feature = "jit")]
mod closed;
mod eval;
mod history;
mod tasks;

use crate::Uncaught;
use crate::dump::{Bounds, Part, Values};
use crate::program::Kind;
use crate::runtime::{Failure, FailureKind, Runtime};
use crate::word::Word;
use okkama_sparrow::layout::Repr;
use okkama_sparrow::stops::{Place, Stops};
use std::cell::{Cell, OnceCell};
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use history::History;
use tasks::{Flow, Numbers, Tasks};

pub use eval::{Arithmetic, Term};
pub use history::Back;
pub use tasks::{MAIN, Task};
pub(crate) use tasks::Active;
pub use okkama_runtime_core::ops::{Cmp, Scalar};

/// One action in progress: the function and the instruction it is at, a call while it waits for the callee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub function: u32,
    pub pc: u32,
}

/// The run has stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    /// Counts from 1.
    pub number: u64,
    pub reason: Reason,
    /// The task it has stopped in.
    pub task: u64,
    /// The actions of the task, the innermost first: those in progress, then those that wait for them. At an uncaught error they
    /// are the actions it has left, and none of them has a value.
    pub frames: Vec<Frame>,
    /// How many of `frames` are in progress. 0: every task waits.
    pub running: usize,
    /// What [`Reason::Raised`] and [`Reason::Uncaught`] are about.
    pub error: Option<Raised>,
    /// The run stands further on, and this is what it has passed.
    pub past: bool,
}

/// Why a run has stopped. A breakpoint on the way of a step is the reason, and so it is where a pause was asked for too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Breakpoint,
    Step,
    Pause,
    /// An error has come to an action that is shown; nothing has handled it there yet.
    Raised,
    /// The program, or a test of it, has ended with an error.
    Uncaught,
    /// Nothing before this is remembered.
    First,
}

impl Reason {
    /// The innermost action is inside a statement, not before one.
    pub fn is_error(self) -> bool {
        matches!(self, Self::Raised | Self::Uncaught)
    }
}

/// An error as a debugger shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raised {
    /// Its type, without the module: `Missing`, `NativeFailure`; `RuntimeError` and `Panic` are the machine's own.
    pub ty: String,
    /// The message, and where that is the program's own action to work out and the error has only arisen, the value.
    pub text: String,
}

/// How a run goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// To the next breakpoint.
    On,
    /// To the next line, in an action the line calls too.
    Into,
    /// To the next line of this action, or back in its caller.
    Over,
    /// Back in the caller, or after the body of a collection action, which has no frame.
    Out,
}

/// What a question sees of the stopped run (#1868). It reads the program's own words and runs nothing of the program, so what
/// an object would have to work out is named and not known. What it gives holds no value of the program.
pub struct Stopped<'a> {
    /// Those of the task the run has stopped in.
    pub frames: &'a [Frame],
    active: &'a [Active<'a>],
    pub(crate) runtime: &'a Runtime,
    /// All tasks, once a question is about them.
    tasks: OnceCell<Vec<Flow<'a>>>,
    numbers: Option<&'a Numbers>,
    /// All actions in progress.
    running: &'a [Active<'a>],
    /// What is looked at is this statement, and the run stands further on.
    past: Option<(&'a History, usize)>,
}

/// A value of a stopped run: what register `register` of frame `frame` holds (0 is the innermost), or a part of it, or a part of
/// that. It names the value at this stop only.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Path {
    /// The task of the frame; `None` is the one the run has stopped in.
    pub task: Option<u64>,
    pub frame: usize,
    pub register: u32,
    /// The place of each part in the one before, as [`Stopped::parts`] counts them.
    pub parts: Vec<usize>,
}

/// A value as a debugger shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// On one line: `3`, `"a"`, `Point { x: 1, y: 2 }`, `<not bound>`, `<not evaluated>`.
    pub text: String,
    /// The type of the value itself, also where a role or `any` holds it.
    pub ty: String,
    /// How many parts it has.
    pub parts: usize,
    /// The object's destructor has begun; what it had is still there.
    pub destroyed: bool,
}

/// Nested values deeper than this are `...`, and longer arrays and maps show their first items: the parts show the rest.
const DEPTH: usize = 3;
const ITEMS: usize = 20;

impl<'a> Stopped<'a> {
    fn new(frames: &'a [Frame], active: &'a [Active<'a>], runtime: &'a Runtime) -> Self {
        Self { frames, active, runtime, tasks: OnceCell::new(), numbers: None, running: &[], past: None }
    }

    /// The tasks that have not ended, in the order of their numbers. None where the run is over.
    pub fn tasks(&self) -> Vec<Task> {
        self.flows().iter().map(|flow| flow.task.clone()).collect()
    }

    fn flows(&self) -> &[Flow<'a>] {
        self.tasks.get_or_init(|| self.numbers.map_or_else(Vec::new, |numbers| Tasks { runtime: self.runtime, numbers, active: self.running }.all()))
    }

    fn frame(&self, task: Option<u64>, frame: usize) -> Option<&Active<'a>> {
        match task {
            None => self.active.get(frame),
            Some(task) => self.flows().iter().find(|flow| flow.task.number == task)?.active.get(frame),
        }
    }

    /// The value at `path`, its text no longer than `limit` bytes; `None` when there is none.
    pub fn value(&self, path: &Path, limit: usize) -> Option<Shown> {
        Some(self.shown(&self.part(path)?, limit))
    }

    /// `count` parts of the value at `path` from part `from` on, each with its name.
    pub fn parts(&self, path: &Path, from: usize, count: usize, limit: usize) -> Vec<(String, Shown)> {
        let Some(part) = self.part(path) else { return Vec::new() };
        self.parts_of(&part, from, count, limit).into_iter().map(|(name, part)| (name, self.shown(&part, limit))).collect()
    }

    /// Whether the bool in a register is true: a constructor keeps there whether it has bound a field.
    pub fn is_true(&self, task: Option<u64>, frame: usize, register: u32) -> bool {
        matches!(self.part(&Path { task, frame, register, parts: Vec::new() }), Some(Part::Value(word, _)) if word != 0)
    }

    fn values(&self) -> Values<'_> {
        Values { heap: &self.runtime.heap, program: &self.runtime.loaded.program }
    }

    fn part(&self, path: &Path) -> Option<Part> {
        let values = self.values();
        let frame = self.frame(path.task, path.frame)?;
        let function = &values.program.functions[frame.at.function as usize];
        let ty = *function.registers.get(path.register as usize)?;
        let word = frame.registers[path.register as usize];
        if word == 0 && Kind::of(values.program, ty).repr() != Repr::Raw {
            return None;
        }
        let mut part = Part::Value(word, ty);
        for &index in &path.parts {
            part = self.parts_of(&part, index, 1, 0).pop()?.1;
        }
        Some(part)
    }

    fn parts_of(&self, part: &Part, from: usize, count: usize, limit: usize) -> Vec<(String, Part)> {
        match *part {
            Part::Value(word, ty) => self.values().parts(word, ty, from, count, limit),
            Part::View(view) => self.values().computed(view).into_iter().skip(from).take(count).collect(),
            Part::Unbound(_) | Part::Computed(_) => Vec::new(),
        }
    }

    fn shown(&self, part: &Part, limit: usize) -> Shown {
        let values = self.values();
        let plain = |text: &str, ty: String, parts: usize| Shown { text: text.to_string(), ty, parts, destroyed: false };
        match *part {
            Part::Value(word, ty) => Shown {
                text: values.alone(word, ty, Bounds { depth: DEPTH, items: ITEMS, lines: false, limit }),
                ty: values.type_name(word, ty),
                parts: values.count(word, ty),
                destroyed: values.object(word, ty).is_some_and(|object| {
                    self.runtime.is_destroyed(object) && self.past.is_none_or(|(history, index)| history.had_destroyed(object, index))
                }),
            },
            Part::Unbound(ty) => plain("<not bound>", values.declared(ty), 0),
            Part::View(view) => plain("<not evaluated>", values.view_name(view), values.computed(view).len()),
            Part::Computed(ty) => plain("<not evaluated>", ty.map_or_else(String::new, |ty| values.declared(ty)), 0),
        }
    }
}

impl std::fmt::Debug for Stopped<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stopped").field("frames", &self.frames).finish_non_exhaustive()
    }
}

/// The run is not at the stop the debugger speaks of: it goes on, is at another, or has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gone;

type Question = Box<dyn FnOnce(&Stopped<'_>) + Send>;

enum Order {
    Ask(Question),
    Go(Option<u64>, Way),
    Back(u64, Back),
    End,
}

/// The debugger's end. The run ends when it is dropped.
#[derive(Debug)]
pub struct Session {
    orders: Sender<Order>,
    stops: Receiver<Stop>,
    signals: Arc<Signals>,
    /// The stop the run is at, as far as the debugger has heard; 0 while it runs. Nobody else can make it go on.
    at: Cell<u64>,
}

/// What the running program looks at when it comes to a place.
#[derive(Debug, Default)]
struct Signals {
    pause: AtomicBool,
    end: AtomicBool,
    /// Which errors it stops at.
    raised: AtomicBool,
    uncaught: AtomicBool,
    /// `breakpoints` has a set the run has not taken.
    changed: AtomicBool,
    breakpoints: Mutex<Vec<(u32, u32)>>,
    /// A step that has not ended is nobody's. Seen with `changed`.
    forget: AtomicBool,
    /// How many statements the run remembers. Seen with `changed`.
    remember: AtomicUsize,
}

/// The run's end, for `run_held`.
pub struct Hold {
    functions: Vec<Function>,
    breakpoints: Vec<(u32, u32)>,
    step: Option<Step>,
    orders: Receiver<Order>,
    stops: Sender<Stop>,
    signals: Arc<Signals>,
    number: u64,
    tasks: Numbers,
    stopped: Option<Box<dyn Fn() + Send>>,
    wanted: Option<Wanted>,
    heeded: Option<Heeded>,
    history: History,
    /// The functions that may be machine code, once a runtime has asked. One program has the same in each of its runs.
    #[cfg(feature = "jit")]
    closed: Option<Arc<[bool]>>,
}

/// Whether the run stops at a breakpoint it has come to.
type Wanted = Box<dyn Fn(&Stopped<'_>) -> bool + Send>;
/// Whether it stops at this error.
type Heeded = Box<dyn Fn(&Raised, Reason) -> bool + Send>;

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hold").field("number", &self.number).field("step", &self.step).finish_non_exhaustive()
    }
}

/// What an instruction is to a debugger.
const PLACE: u8 = 1;
const RETURN: u8 = 2;
const BREAKPOINT: u8 = 4;

#[derive(Debug)]
struct Function {
    /// For each instruction up to the last that matters.
    marks: Box<[u8]>,
    stops: Stops,
}

/// A step that has not ended.
#[derive(Debug, Clone, Copy)]
struct Step {
    way: Way,
    /// Where it began; `None` once its action was left, and then any place of the action below ends it.
    from: Option<Place>,
    /// How many actions are in progress up to the one it is in. 0: that one is over, and nobody waits for it on the stack.
    depth: usize,
    /// The action it is in is not shown, so the next one it calls is as good as its own line.
    hidden: bool,
    /// An action has just come back to `depth`.
    returned: bool,
    /// The task it is in waits; this is its frame.
    parked: Option<u64>,
}

/// The two ends of a debugged run. `stops` has for each function of the program where it can stop. With `paused` the run
/// stops at its first place.
pub fn session(stops: &[Stops], paused: bool) -> (Session, Hold) {
    let (orders, taken) = channel();
    let (told, at) = channel();
    let signals = Arc::new(Signals { pause: paused.into(), ..Signals::default() });
    let functions = stops.iter().map(|stops| {
        let last = stops.places.iter().map(|place| place.pc).chain(stops.returns.iter().map(|(pc, _)| *pc)).max();
        let mut marks = vec![0; last.map_or(0, |last| last as usize + 1)];
        stops.places.iter().for_each(|place| marks[place.pc as usize] |= PLACE);
        stops.returns.iter().for_each(|(pc, _)| marks[*pc as usize] |= RETURN);
        Function { marks: marks.into(), stops: stops.clone() }
    }).collect();
    (
        Session { orders, stops: at, signals: signals.clone(), at: Cell::new(0) },
        Hold { functions, breakpoints: Vec::new(), step: None, orders: taken, stops: told, signals, number: 0, tasks: Numbers::default(), stopped: None, wanted: None, heeded: None, history: History::default(), #[cfg(feature = "jit")] closed: None },
    )
}

impl Session {
    /// The next stop, when the run comes to it; `None` once the run is over.
    pub fn stop(&self) -> Option<Stop> {
        let stop = self.stops.recv().ok();
        self.at.set(stop.as_ref().map_or(0, |stop| stop.number));
        stop
    }

    /// As [`Session::stop`], for `limit` at most: `Err` when the run still goes on then.
    pub fn stop_within(&self, limit: Duration) -> Result<Option<Stop>, RecvTimeoutError> {
        match self.stops.recv_timeout(limit) {
            Ok(stop) => {
                self.at.set(stop.number);
                Ok(Some(stop))
            }
            Err(RecvTimeoutError::Disconnected) => Ok(None),
            Err(waiting) => Err(waiting),
        }
    }

    /// Stop at the next place, or where the program only waits. Inside a native call nothing happens until it returns.
    pub fn pause(&self) {
        self.signals.pause.store(true, Ordering::Release);
    }

    /// Nobody waits any more for a pause or a step that was asked for.
    pub fn forget(&self) {
        self.signals.pause.store(false, Ordering::Release);
        self.signals.forget.store(true, Ordering::Release);
        self.signals.changed.store(true, Ordering::Release);
    }

    /// The run stops before these instructions, each a function and a place of it, and no longer at those of the last call. It
    /// holds from the next place the run comes to.
    pub fn breakpoints(&self, at: Vec<(u32, u32)>) {
        *self.signals.breakpoints.lock().unwrap_or_else(PoisonError::into_inner) = at;
        self.signals.changed.store(true, Ordering::Release);
    }

    /// The run stops where an error arises, if `raised`, and when it ends with one, if `uncaught`. Neither at first.
    pub fn errors(&self, raised: bool, uncaught: bool) {
        self.signals.raised.store(raised, Ordering::Release);
        self.signals.uncaught.store(uncaught, Ordering::Release);
    }

    /// The run keeps the last `statements` it passes, for [`Session::back`]; 0, as at first: none. It holds from the next place the run comes to.
    pub fn remember(&self, statements: usize) {
        self.signals.remember.store(statements, Ordering::Release);
        self.signals.changed.store(true, Ordering::Release);
    }

    /// Ask about stop `number`. The VM thread runs `question` and the run stays where it is.
    pub fn ask<T: Send + 'static>(&self, number: u64, question: impl FnOnce(&Stopped<'_>) -> T + Send + 'static) -> Result<T, Gone> {
        self.stands_at(number)?;
        let (answer, answered) = channel();
        let question = move |stopped: &Stopped<'_>| drop(answer.send(question(stopped)));
        self.orders.send(Order::Ask(Box::new(question))).map_err(|_| Gone)?;
        answered.recv().map_err(|_| Gone)
    }

    /// Look at what `task` has passed before stop `number`. The run stays where it is, and the next stop is there. [`Session::go`] then goes on
    /// through what the run has passed, and stops once more where it stands.
    pub fn back(&self, number: u64, task: u64, back: Back) -> Result<(), Gone> {
        self.orders(number, Order::Back(task, back))
    }

    /// Go on from stop `number`.
    pub fn go(&self, number: u64, way: Way) -> Result<(), Gone> {
        self.goes(number, None, way)
    }

    /// The same, with the step in `task`. The others go on too. One that waits comes to the end of its step when it has what it waits
    /// for. A task that is not there is that of the stop.
    pub fn go_in(&self, number: u64, task: u64, way: Way) -> Result<(), Gone> {
        self.goes(number, Some(task), way)
    }

    fn goes(&self, number: u64, task: Option<u64>, way: Way) -> Result<(), Gone> {
        self.orders(number, Order::Go(task, way))
    }

    fn orders(&self, number: u64, order: Order) -> Result<(), Gone> {
        self.stands_at(number)?;
        self.at.set(0);
        self.orders.send(order).map_err(|_| Gone)
    }

    /// End the run, as an interrupt does: at once when it is stopped, where [`Session::pause`] would stop it otherwise. [`Session::stop`] gives
    /// `None` when it is over.
    pub fn end(&self) {
        self.at.set(0);
        self.signals.end.store(true, Ordering::Release);
        // For a run that is stopped. One that runs reads the signal, and the order stays unread.
        let _ = self.orders.send(Order::End);
    }

    fn stands_at(&self, number: u64) -> Result<(), Gone> {
        if number != 0 && self.at.get() == number { Ok(()) } else { Err(Gone) }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

/// What the run does after a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum After {
    Go,
    End,
}

const PROGRAM: &str = "RuntimeError";
const PANIC: &str = "Panic";
/// The longest text of an error that has arisen.
const MESSAGE: usize = 1 << 10;

impl Raised {
    /// The message of an error that an object is would be an action of the program, which does not run while it is stopped.
    fn of(failure: &Failure, runtime: &Runtime) -> Self {
        let values = Values { heap: &runtime.heap, program: &runtime.loaded.program };
        let machine = |ty: &str, text: &str| Self { ty: ty.to_string(), text: text.to_string() };
        match &failure.kind {
            FailureKind::Cancelled => machine(PROGRAM, "Operation was cancelled"),
            FailureKind::Program(message) => machine(PROGRAM, message),
            FailureKind::Panic(message) => machine(PANIC, message),
            FailureKind::Native(object) => machine("NativeFailure", runtime.heap.text(runtime.heap.field(*object, 3))),
            FailureKind::Thrown(object) => {
                let (ty, text) = values.thrown(*object, Bounds { depth: DEPTH, items: ITEMS, lines: false, limit: MESSAGE });
                Self { ty, text }
            }
        }
    }
}

impl Step {
    /// Whether the step ends at `place`, in the action `depth` from the outermost.
    fn ends(&self, place: Place, depth: usize) -> bool {
        if depth > self.depth {
            return self.way == Way::Into || self.depth == 0 || self.way == Way::Over && self.hidden;
        }
        let Some(from) = self.from else { return true };
        // The same place again is another turn of a loop.
        let line = place.first || place.line != from.line || place.pc == from.pc;
        match self.way {
            Way::On => false,
            Way::Into => place.inlined > from.inlined || line,
            Way::Over => place.inlined < from.inlined || place.inlined == from.inlined && line,
            Way::Out => place.inlined < from.inlined,
        }
    }
}

impl Hold {
    /// The run calls `stopped` on its own thread at each stop, when [`Session::stop`] has it: a debugger that waits for other
    /// things too need not wait there.
    pub fn on_stop(self, stopped: impl Fn() + Send + 'static) -> Self {
        Self { stopped: Some(Box::new(stopped)), ..self }
    }

    /// The run asks `wanted` on its own thread at each breakpoint and goes on when it says no. It sees the innermost action only.
    pub fn on_breakpoint(self, wanted: impl Fn(&Stopped<'_>) -> bool + Send + 'static) -> Self {
        Self { wanted: Some(Box::new(wanted)), ..self }
    }

    /// The run asks `heeded` on its own thread about each error that [`Session::errors`] would stop it at.
    pub fn on_error(self, heeded: impl Fn(&Raised, Reason) -> bool + Send + 'static) -> Self {
        Self { heeded: Some(Box::new(heeded)), ..self }
    }

    /// Whether the run looks at the debugger before this instruction: `depth` actions are in progress, and `task` is the
    /// frame of the innermost when it is a task's.
    #[inline(always)]
    pub(crate) fn looks(&mut self, function: usize, pc: usize, depth: usize, task: u64) -> bool {
        let mark = self.functions.get(function).and_then(|function| function.marks.get(pc)).copied().unwrap_or(0);
        if let Some(step) = &mut self.step {
            if step.parked.is_some_and(|parked| parked == task) {
                step.parked = None;
                step.depth = depth;
                // It is at its `await` again, which now has what it waited for: the instruction after it is where it goes on.
                if step.returned {
                    return mark & PLACE != 0;
                }
            }
            if step.returned && step.depth == depth {
                step.returned = mark & RETURN != 0;
                return mark != 0;
            }
        }
        mark & PLACE != 0
    }

    /// The innermost action has ended or failed: `depth` are in progress now, and `below` is the function of the innermost
    /// of them. `back`: the instruction that called it goes on. `heir`: the function and the Future of the action that waits for it
    /// and is not in progress.
    pub(crate) fn left(&mut self, depth: usize, below: Option<u32>, back: bool, heir: Option<(u32, Word)>) {
        self.history.left(depth);
        let Some(step) = &mut self.step else { return };
        if step.parked.is_none() && depth < step.depth {
            if let Some((function, future)) = heir {
                step.parked = Some(future);
                step.from = None;
                step.returned = back;
                step.hidden = self.functions.get(function as usize).is_none_or(|function| function.stops.places.is_empty());
                return;
            }
            step.depth = depth;
            step.from = None;
            step.returned = back && depth != 0;
            step.hidden = below.is_some_and(|below| self.functions.get(below as usize).is_none_or(|function| function.stops.places.is_empty()));
        }
    }

    /// A Future has become a task.
    pub(crate) fn spawned(&mut self, future: Word) {
        self.tasks.spawned(future);
    }

    /// Another program begins, or the same one again.
    pub(crate) fn begins(&mut self) {
        self.history.forget();
    }

    /// What the run remembers, if it does.
    pub(crate) fn history(&self) -> Option<&History> {
        Some(&self.history).filter(|history| history.is_kept())
    }

    pub(crate) fn remembers(&mut self) -> Option<&mut History> {
        Some(&mut self.history).filter(|history| history.is_kept())
    }

    /// The task of `frame`, the innermost of `depth` actions, waits and leaves the stack.
    pub(crate) fn parks(&mut self, depth: usize, frame: u64) {
        self.history.left(depth.saturating_sub(1));
        if let Some(step) = &mut self.step
            && step.depth == depth && step.parked.is_none()
        {
            step.parked = Some(frame);
        }
    }

    /// The run is at `at`, an instruction [`Hold::looks`] named, with `depth` actions in progress; `frames` lists them, the
    /// innermost first, and at most as many as it is asked for.
    pub(crate) fn arrive<'r>(&mut self, at: Frame, depth: usize, frames: impl Fn(usize) -> Vec<Active<'r>>, runtime: &'r Runtime) -> After {
        if self.signals.end.load(Ordering::Acquire) {
            return After::End;
        }
        self.hears();
        let Function { marks, stops } = &self.functions[at.function as usize];
        let mark = marks[at.pc as usize];
        if mark & PLACE != 0 && self.history.is_kept()
            && let Ok(index) = stops.places.binary_search_by_key(&at.pc, |place| place.pc)
        {
            self.history.passes(stops.places[index], depth, &frames, runtime, &self.tasks);
        }
        // The middle of a statement is a stop for a step only.
        let returned = mark & RETURN != 0 && self.step.as_mut().is_some_and(|step| step.depth == depth && std::mem::take(&mut step.returned));
        let index = match returned {
            true => stops.returns.binary_search_by_key(&at.pc, |(pc, _)| *pc).map(|found| stops.returns[found].1 as usize),
            false => stops.places.binary_search_by_key(&at.pc, |place| place.pc),
        };
        let place = stops.places[index.expect("a marked instruction")];
        let wanted = || self.wanted.as_ref().is_none_or(|wanted| {
            wanted(&Stopped::new(&[at], &frames(1), runtime))
        });
        let reason = if mark & BREAKPOINT != 0 && wanted() {
            Reason::Breakpoint
        } else if returned || self.step.as_ref().is_some_and(|step| step.parked.is_none() && step.ends(place, depth)) {
            Reason::Step
        } else if mark & PLACE != 0 && self.signals.pause.load(Ordering::Acquire) {
            Reason::Pause
        } else {
            return After::Go;
        };
        self.stands(reason, None, &frames(usize::MAX), runtime, Some(place), depth)
    }

    /// What the debugger has said since the last place.
    fn hears(&mut self) {
        if self.signals.changed.swap(false, Ordering::AcqRel) {
            if self.signals.forget.swap(false, Ordering::AcqRel) {
                self.step = None;
            }
            self.history.keep(self.signals.remember.load(Ordering::Acquire));
            self.take_breakpoints();
        }
    }

    /// Whether an error that arises is a stop.
    pub(crate) fn heeds(&self) -> bool {
        self.signals.raised.load(Ordering::Acquire)
    }

    /// For each function of `program`, whether nobody can tell that it is machine code.
    #[cfg(feature = "jit")]
    pub(crate) fn closed(&mut self, program: &okkama_sparrow::Program) -> Arc<[bool]> {
        let functions = &self.functions;
        let shown = |function: usize| functions.get(function).is_some_and(|function| !function.stops.places.is_empty());
        self.closed.get_or_insert_with(|| closed::closed(program, shown).into()).clone()
    }

    fn is_shown(&self, function: u32) -> bool {
        self.functions.get(function as usize).is_some_and(|function| !function.stops.places.is_empty())
    }

    /// An error is about to reach the action of `function`. It stops the run there when it has come from outside what is
    /// shown or has arisen there, and not again on its way. One that only ends a task or a test is no error.
    pub(crate) fn meets(&self, failure: &Failure, function: u32) -> bool {
        self.is_shown(function) && !matches!(failure.kind, FailureKind::Cancelled) && !failure.trace.iter().any(|&(before, _)| self.is_shown(before))
    }

    /// The error has reached `at`, with `depth` actions in progress up to it; `frames` are all of them.
    pub(crate) fn raised<'r>(&mut self, at: Frame, depth: usize, frames: &[Active<'r>], failure: &Failure, runtime: &'r Runtime) -> After {
        let error = Raised::of(failure, runtime);
        if self.heeded.as_ref().is_some_and(|heeded| !heeded(&error, Reason::Raised)) {
            return After::Go;
        }
        self.stands(Reason::Raised, Some(error), frames, runtime, self.statement(at), depth)
    }

    /// The statement that an action is in.
    fn statement(&self, at: Frame) -> Option<Place> {
        let places = &self.functions.get(at.function as usize)?.stops.places;
        places[..places.partition_point(|place| place.pc <= at.pc)].last().copied()
    }

    /// The run has ended with an error, and nothing of it goes on.
    pub(crate) fn ends(&mut self, uncaught: &Uncaught, runtime: &Runtime) {
        // An interrupt and an exhausted budget are no errors of the program.
        if self.signals.end.load(Ordering::Acquire) || !self.signals.uncaught.load(Ordering::Acquire) || uncaught.category == "exhausted" {
            return;
        }
        let ty = uncaught.error_type.clone().unwrap_or_else(|| if uncaught.category == "panic" { PANIC } else { PROGRAM }.to_string());
        let error = Raised { ty, text: uncaught.message.clone() };
        if self.heeded.as_ref().is_some_and(|heeded| !heeded(&error, Reason::Uncaught)) {
            return;
        }
        let frames: Vec<Frame> = uncaught.trace.iter().map(|site| Frame { function: site.function, pc: site.pc }).collect();
        // No task is left, and an action that is over has no value.
        let stop = Stop { number: 0, reason: Reason::Uncaught, task: MAIN, frames, running: 0, error: Some(error), past: false };
        let stopped = Stopped::new(&[], &[], runtime);
        self.waits(stop, &stopped);
    }

    /// Nothing of the program can run before something outside happens (#1867).
    pub(crate) fn idles(&mut self, runtime: &Runtime) -> After {
        if self.signals.end.load(Ordering::Acquire) {
            return After::End;
        }
        if !self.signals.pause.load(Ordering::Acquire) {
            return After::Go;
        }
        self.stands(Reason::Pause, None, &[], runtime, None, 0)
    }

    /// The run is stopped until the debugger lets it go on. `active` are the actions in progress, and a step begins at
    /// `from` in the one with `depth` of them up to it: an error has others above it, which it has left.
    fn stands(&mut self, reason: Reason, error: Option<Raised>, active: &[Active<'_>], runtime: &Runtime, from: Option<Place>, depth: usize) -> After {
        let numbers = std::mem::take(&mut self.tasks);
        let tasks = Tasks { runtime, numbers: &numbers, active };
        let (frames, seen, number, running) = match tasks.current() {
            Some(flow) => (flow.task.frames, flow.active, flow.task.number, flow.running),
            None => (Vec::new(), Vec::new(), MAIN, 0),
        };
        let stop = Stop { number: 0, reason, task: number, frames: frames.clone(), running, error, past: false };
        let stopped = Stopped { numbers: Some(&numbers), running: active, ..Stopped::new(&frames, &seen, runtime) };
        let gone = self.waits(stop, &stopped);
        let step = gone.map(|(task, way)| {
            let other = task.filter(|&task| task != number).and_then(|task| stopped.flows().iter().find(|flow| flow.task.number == task));
            let step = Step { way, from, depth, hidden: false, returned: false, parked: None };
            let (active, running, depth) = match other {
                Some(flow) => (&flow.active, flow.running, flow.depth),
                None if running == 0 => (&seen, 0, 0),
                None => return step,
            };
            // The step is one of the innermost action that is shown.
            let index = active.iter().position(|active| self.is_shown(active.at.function)).unwrap_or(0);
            let Some(action) = active.get(index) else { return step };
            let waits = index >= running;
            Step { from: self.statement(action.at), depth: if waits { 0 } else { depth - index }, parked: waits.then_some(action.future), ..step }
        });
        drop(stopped);
        self.tasks = numbers;
        match step {
            Some(step) => {
                self.step = (step.way != Way::On).then_some(step);
                After::Go
            }
            None => After::End,
        }
    }

    /// Tell the debugger of `stop` and answer its questions; the way the run goes on, in which task, or `None` when it ends.
    fn waits(&mut self, stop: Stop, stopped: &Stopped<'_>) -> Option<(Option<u64>, Way)> {
        self.signals.pause.store(false, Ordering::Release);
        self.signals.forget.store(false, Ordering::Release);
        self.step = None;
        // Where the debugger looks when it is not where the run stands.
        let mut past: Option<usize> = None;
        self.tells(stop.clone())?;
        loop {
            let order = self.orders.recv().ok()?;
            let (before, reason) = match (order, past) {
                (Order::End, _) => return None,
                (Order::Ask(question), None) => {
                    question(stopped);
                    continue;
                }
                (Order::Ask(question), Some(index)) => {
                    self.looks_at(index, stopped, |_, past| question(past));
                    continue;
                }
                (Order::Go(task, way), None) => return Some((task, way)),
                (Order::Go(task, way), Some(index)) => {
                    self.hears();
                    // Who looked back has left, and nothing is remembered any more.
                    if !self.history.is_kept() {
                        return Some((None, way));
                    }
                    self.goes_on(index, task.unwrap_or_else(|| self.history.task(index)), way, stopped)
                }
                (Order::Back(task, back), _) => {
                    self.hears();
                    let (at, flows) = (stop.frames.first().copied().filter(|_| !stop.reason.is_error()), stopped.flows());
                    let depth = flows.iter().find(|flow| flow.task.number == task).map_or(usize::MAX, |flow| flow.active.len());
                    self.goes_back(past.unwrap_or_else(|| self.history.here(at)), task, depth, back, stopped)
                }
            };
            past = before;
            self.tells(match past {
                None => Stop { reason: if reason == Reason::First { reason } else { stop.reason }, ..stop.clone() },
                Some(index) => {
                    let (active, running) = self.history.stack(index);
                    Stop { number: 0, reason, task: self.history.task(index), frames: active.iter().map(|active| active.at).collect(), running, error: None, past: true }
                }
            })?;
        }
    }

    fn tells(&mut self, stop: Stop) -> Option<()> {
        self.number += 1;
        self.stops.send(Stop { number: self.number, ..stop }).ok()?;
        self.stopped.as_ref().inspect(|told| told());
        Some(())
    }

    /// Show `look` what there was when the run came to the statement `index`.
    fn looks_at<T>(&mut self, index: usize, now: &Stopped<'_>, look: impl FnOnce(&Self, &Stopped<'_>) -> T) -> T {
        self.history.exchange(index, true, now.runtime);
        let (active, _) = self.history.stack(index);
        let frames: Vec<Frame> = active.iter().map(|active| active.at).collect();
        let past = Stopped { past: Some((&self.history, index)), ..Stopped::new(&frames, &active, now.runtime) };
        let _ = past.tasks.set(self.history.tasks(index, &now.tasks()));
        let seen = look(self, &past);
        drop(past);
        drop(active);
        self.history.exchange(index, false, now.runtime);
        seen
    }

    /// Whether the run would have stopped at a breakpoint there.
    fn is_wanted(&mut self, index: usize, now: &Stopped<'_>) -> bool {
        let at = self.history.at(index);
        let marked = self.functions[at.function as usize].marks[at.pc as usize] & BREAKPOINT != 0;
        marked && self.looks_at(index, now, |hold, past| hold.wanted.as_ref().is_none_or(|wanted| wanted(past)))
    }

    /// From the statement `index` on through what the run has passed; `None`: to where it stands.
    fn goes_on(&mut self, index: usize, task: u64, way: Way, now: &Stopped<'_>) -> (Option<usize>, Reason) {
        let end = self.history.after(index, task, way);
        let to = end.unwrap_or(self.history.len());
        let met = (index + 1..to).find(|&index| self.is_wanted(index, now));
        let to = met.or(end);
        (to.filter(|&to| !self.stands_there(to, now)), if met.is_some() { Reason::Breakpoint } else { Reason::Step })
    }

    fn goes_back(&mut self, from: usize, task: u64, depth: usize, back: Back, now: &Stopped<'_>) -> (Option<usize>, Reason) {
        let found = match back {
            Back::Line => self.history.line_before(from, task, depth).map(|index| (index, Reason::Step)),
            Back::Breakpoint => (0..from).rev().find(|&index| self.is_wanted(index, now)).map(|index| (index, Reason::Breakpoint)),
        };
        match found {
            Some((index, reason)) => (Some(index), reason),
            None => ((self.history.len() != 0 && !self.stands_there(0, now)).then_some(0), Reason::First),
        }
    }

    /// The run is at the statement `index` itself.
    fn stands_there(&self, index: usize, now: &Stopped<'_>) -> bool {
        index + 1 == self.history.len() && now.active.first().is_some_and(|active| active.at == self.history.at(index))
    }

    fn take_breakpoints(&mut self) {
        let next = self.signals.breakpoints.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut mark = |at: &[(u32, u32)], set: bool| {
            for &(function, pc) in at {
                if let Some(mark) = self.functions.get_mut(function as usize).and_then(|function| function.marks.get_mut(pc as usize))
                    && *mark & PLACE != 0
                {
                    *mark = if set { *mark | BREAKPOINT } else { *mark & !BREAKPOINT };
                }
            }
        };
        mark(&self.breakpoints, false);
        mark(&next, true);
        self.breakpoints = next;
    }
}
