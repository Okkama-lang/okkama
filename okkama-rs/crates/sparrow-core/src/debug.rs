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
//! Each stop has a number. A question or an order to go on names it, so one that comes late is refused instead of
//! meeting another stop.

use std::cell::Cell;
use std::sync::Arc;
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
    /// The innermost first.
    pub frames: Vec<Frame>,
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
    Go,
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
}

/// The run's end, for `run_held`.
#[derive(Debug)]
pub struct Hold {
    /// For each function, whether each of its instructions is a place.
    places: Vec<Box<[bool]>>,
    orders: Receiver<Order>,
    stops: Sender<Stop>,
    signals: Arc<Signals>,
    number: u64,
}

/// The two ends of a debugged run. `places` has for each function of the program the instructions where it can stop.
/// With `paused` the run stops at its first place.
pub fn session(places: &[Vec<u32>], paused: bool) -> (Session, Hold) {
    let (orders, taken) = channel();
    let (told, stops) = channel();
    let signals = Arc::new(Signals { pause: paused.into(), end: false.into() });
    let places = places.iter().map(|at| {
        let mut flags = vec![false; at.iter().max().map_or(0, |last| *last as usize + 1)];
        at.iter().for_each(|&pc| flags[pc as usize] = true);
        flags.into_boxed_slice()
    }).collect();
    (Session { orders, stops, signals: signals.clone(), at: Cell::new(0) }, Hold { places, orders: taken, stops: told, signals, number: 0 })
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

    /// Ask about stop `number`. The VM thread runs `question` and the run stays where it is.
    pub fn ask<T: Send + 'static>(&self, number: u64, question: impl FnOnce(&Stopped<'_>) -> T + Send + 'static) -> Result<T, Gone> {
        self.stands_at(number)?;
        let (answer, answered) = channel();
        let question = move |stopped: &Stopped<'_>| drop(answer.send(question(stopped)));
        self.orders.send(Order::Ask(Box::new(question))).map_err(|_| Gone)?;
        answered.recv().map_err(|_| Gone)
    }

    /// Go on from stop `number`.
    pub fn go(&self, number: u64) -> Result<(), Gone> {
        self.stands_at(number)?;
        self.at.set(0);
        self.orders.send(Order::Go).map_err(|_| Gone)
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

impl Hold {
    #[inline(always)]
    pub(crate) fn is_place(&self, function: usize, pc: usize) -> bool {
        self.places.get(function).is_some_and(|places| places.get(pc) == Some(&true))
    }

    /// The run is at a place; `frames` lists the actions in progress, the innermost first.
    pub(crate) fn arrive(&mut self, frames: impl FnOnce() -> Vec<Frame>) -> After {
        if self.signals.end.load(Ordering::Acquire) {
            return After::End;
        }
        if !self.signals.pause.swap(false, Ordering::AcqRel) {
            return After::Go;
        }
        self.number += 1;
        let frames = frames();
        if self.stops.send(Stop { number: self.number, frames: frames.clone() }).is_err() {
            return After::End;
        }
        let stopped = Stopped { frames: &frames };
        loop {
            match self.orders.recv() {
                Ok(Order::Ask(question)) => question(&stopped),
                Ok(Order::Go) => return After::Go,
                Ok(Order::End) | Err(_) => return After::End,
            }
        }
    }
}
