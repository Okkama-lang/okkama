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
//! Each stop has a number. A question or an order to go on names it, so one that comes late is refused instead of
//! meeting another stop.

use okkama_sparrow::stops::{Place, Stops};
use std::cell::Cell;
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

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
    /// The innermost first.
    pub frames: Vec<Frame>,
}

/// Why a run has stopped. A breakpoint on the way of a step is the reason, and so it is where a pause was asked for too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Breakpoint,
    Step,
    Pause,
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

/// What a question sees of the stopped run.
#[derive(Debug)]
pub struct Stopped<'a> {
    pub frames: &'a [Frame],
}

/// The run is not at the stop the debugger speaks of: it goes on, is at another, or has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gone;

type Question = Box<dyn FnOnce(&Stopped<'_>) + Send>;

enum Order {
    Ask(Question),
    Go(Way),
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
    /// `breakpoints` has a set the run has not taken.
    changed: AtomicBool,
    breakpoints: Mutex<Vec<(u32, u32)>>,
}

/// The run's end, for `run_held`.
#[derive(Debug)]
pub struct Hold {
    functions: Vec<Function>,
    breakpoints: Vec<(u32, u32)>,
    step: Option<Step>,
    orders: Receiver<Order>,
    stops: Sender<Stop>,
    signals: Arc<Signals>,
    number: u64,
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
#[derive(Debug)]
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
        Hold { functions, breakpoints: Vec::new(), step: None, orders: taken, stops: told, signals, number: 0 },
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

    /// Stop at the next place. Nothing happens before the program comes to one.
    pub fn pause(&self) {
        self.signals.pause.store(true, Ordering::Release);
    }

    /// The run stops before these instructions, each a function and a place of it, and no longer at those of the last call. It
    /// holds from the next place the run comes to.
    pub fn breakpoints(&self, at: Vec<(u32, u32)>) {
        *self.signals.breakpoints.lock().unwrap_or_else(PoisonError::into_inner) = at;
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

    /// Go on from stop `number`.
    pub fn go(&self, number: u64, way: Way) -> Result<(), Gone> {
        self.stands_at(number)?;
        self.at.set(0);
        self.orders.send(Order::Go(way)).map_err(|_| Gone)
    }

    /// End the run, as an interrupt does: at once when it is stopped, at the next place otherwise. [`Session::stop`] gives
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
    /// Whether the run looks at the debugger before this instruction: `depth` actions are in progress, and `task` is the
    /// frame of the innermost when it is a task's.
    #[inline(always)]
    pub(crate) fn looks(&mut self, function: usize, pc: usize, depth: usize, task: u64) -> bool {
        let mark = self.functions.get(function).and_then(|function| function.marks.get(pc)).copied().unwrap_or(0);
        if let Some(step) = &mut self.step {
            if step.parked.is_some_and(|parked| parked == task) {
                step.parked = None;
                step.depth = depth;
            }
            if step.returned && step.depth == depth {
                step.returned = mark & RETURN != 0;
                return mark != 0;
            }
        }
        mark & PLACE != 0
    }

    /// The innermost action has ended or failed: `depth` are in progress now, and `below` is the function of the innermost
    /// of them. `back`: the instruction that called it goes on.
    pub(crate) fn left(&mut self, depth: usize, below: Option<u32>, back: bool) {
        let Some(step) = &mut self.step else { return };
        if step.parked.is_none() && depth < step.depth {
            step.depth = depth;
            step.from = None;
            step.returned = back && depth != 0;
            step.hidden = below.is_some_and(|below| self.functions.get(below as usize).is_none_or(|function| function.stops.places.is_empty()));
        }
    }

    /// The task of `frame`, the innermost of `depth` actions, waits and leaves the stack.
    pub(crate) fn parks(&mut self, depth: usize, frame: u64) {
        if let Some(step) = &mut self.step
            && step.depth == depth && step.parked.is_none()
        {
            step.parked = Some(frame);
        }
    }

    /// The run is at `at`, an instruction [`Hold::looks`] named, with `depth` actions in progress; `frames` lists them, the
    /// innermost first.
    pub(crate) fn arrive(&mut self, at: Frame, depth: usize, frames: impl FnOnce() -> Vec<Frame>) -> After {
        if self.signals.end.load(Ordering::Acquire) {
            return After::End;
        }
        if self.signals.changed.swap(false, Ordering::AcqRel) {
            self.take_breakpoints();
        }
        let Function { marks, stops } = &self.functions[at.function as usize];
        let mark = marks[at.pc as usize];
        // The middle of a statement is a stop for a step only.
        let returned = mark & RETURN != 0 && self.step.as_mut().is_some_and(|step| step.depth == depth && std::mem::take(&mut step.returned));
        let index = match returned {
            true => stops.returns.binary_search_by_key(&at.pc, |(pc, _)| *pc).map(|found| stops.returns[found].1 as usize),
            false => stops.places.binary_search_by_key(&at.pc, |place| place.pc),
        };
        let place = stops.places[index.expect("a marked instruction")];
        let reason = if mark & BREAKPOINT != 0 {
            Reason::Breakpoint
        } else if returned || self.step.as_ref().is_some_and(|step| step.parked.is_none() && step.ends(place, depth)) {
            Reason::Step
        } else if mark & PLACE != 0 && self.signals.pause.load(Ordering::Acquire) {
            Reason::Pause
        } else {
            return After::Go;
        };
        self.signals.pause.store(false, Ordering::Release);
        self.step = None;
        self.number += 1;
        let frames = frames();
        if self.stops.send(Stop { number: self.number, reason, frames: frames.clone() }).is_err() {
            return After::End;
        }
        let stopped = Stopped { frames: &frames };
        loop {
            match self.orders.recv() {
                Ok(Order::Ask(question)) => question(&stopped),
                Ok(Order::Go(way)) => {
                    self.step = (way != Way::On).then_some(Step { way, from: Some(place), depth, hidden: false, returned: false, parked: None });
                    return After::Go;
                }
                Ok(Order::End) | Err(_) => return After::End,
            }
        }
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
