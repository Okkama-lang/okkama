//! The tasks of a stopped run (#1876). A task is what runs on its own: the program's entry, and each Future that was spawned. Its stack
//! is logical: the actions in progress, and below them those that wait for them. An action that waits is no frame of the machine: it is a
//! Future that keeps its registers and the `await` it stands at, so a debugger reads both like those of an action in progress.

use super::Frame;
use crate::runtime::Runtime;
use crate::tasks::{AWAITING, COMPLETING, CANCEL_REQUESTED, FLAGS, RESUME, RUNNING, SPAWNED, STATE, get};
use crate::word::{FastMap, UNBOUND, Word};

/// The number of the program's entry, or of a test's.
pub const MAIN: u64 = 1;

/// A task that has not ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// [`MAIN`], or counted as they are spawned: no later task of the run has it again.
    pub number: u64,
    /// The innermost first. None: it waits for a native answer, a timer or a channel, with no action of its own.
    pub frames: Vec<Frame>,
    /// The task whose end its innermost action waits for.
    pub waits_for: Option<u64>,
    /// It was asked to end, and has not yet.
    pub cancelled: bool,
}

/// An action in progress.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Active<'r> {
    pub at: Frame,
    pub registers: &'r [Word],
    /// Its Future, or 0 for a synchronous one.
    pub future: Word,
}

/// The numbers of the spawned Futures of a run.
#[derive(Debug)]
pub(crate) struct Numbers {
    of: FastMap<Word, u64>,
    last: u64,
}

impl Default for Numbers {
    fn default() -> Self {
        Self { of: FastMap::default(), last: MAIN }
    }
}

impl Numbers {
    /// A Future may have the place of one that is gone.
    pub(crate) fn spawned(&mut self, future: Word) {
        self.last += 1;
        self.of.insert(future, self.last);
    }

    /// The number of the task that a spawned Future is.
    pub(crate) fn of(&self, future: Word) -> u64 {
        self.of.get(&future).copied().unwrap_or(MAIN)
    }
}

/// A task with what a debugger reads of it.
#[derive(Debug)]
pub(crate) struct Flow<'r> {
    pub task: Task,
    /// Of each of its frames.
    pub active: Vec<Active<'r>>,
    /// How many of them are in progress; the others wait.
    pub running: usize,
    /// How many actions of any task are in progress up to its innermost: who spawned a task runs its beginning.
    pub depth: usize,
}

/// The stopped run as tasks: `active` are all actions in progress, the innermost first.
pub(crate) struct Tasks<'a, 'r> {
    pub runtime: &'r Runtime,
    pub numbers: &'a Numbers,
    pub active: &'a [Active<'r>],
}

impl<'r> Tasks<'_, 'r> {
    /// The task that runs; where nothing does, the one the program waits for.
    pub fn current(&self) -> Option<Flow<'r>> {
        if self.active.is_empty() {
            let waiting = Some(self.runtime.main).filter(|&main| main != UNBOUND);
            return waiting.or_else(|| self.spawned().next()).map(|root| self.flow(root));
        }
        Some(self.in_progress(0))
    }

    /// Every task: the entry, and the others in the order they were spawned.
    pub fn all(&self) -> Vec<Flow<'r>> {
        // A task that runs code of another, which it has just spawned, is in progress below it.
        let mut flows: Vec<Flow<'r>> = Vec::new();
        for index in 0..self.active.len() {
            let number = self.number(self.root(index));
            if !flows.iter().any(|flow| flow.task.number == number) {
                flows.push(self.in_progress(index));
            }
        }
        for root in Some(self.runtime.main).filter(|&main| main != UNBOUND).into_iter().chain(self.spawned()) {
            let number = self.number(root);
            if !flows.iter().take(self.active.len()).any(|flow| flow.task.number == number) {
                flows.push(self.flow(root));
            }
        }
        flows.sort_by_key(|flow| flow.task.number);
        flows
    }

    fn spawned(&self) -> impl Iterator<Item = Word> + '_ {
        self.runtime.spawned.iter().copied().filter(|&task| get(task, STATE) == RUNNING)
    }

    fn number(&self, root: Word) -> u64 {
        if is_spawned(root) { self.numbers.of(root) } else { MAIN }
    }

    /// The Future a task began with: that of `active[index]`. `UNBOUND`: a program without tasks.
    fn root(&self, index: usize) -> Word {
        let running = &self.runtime.running;
        let Some(future) = self.active[index..].iter().map(|active| active.future).find(|&future| future != 0) else { return UNBOUND };
        // Who runs a Future for the first time waits for it on the machine's stack, and is not yet among its waiters.
        let below = running.iter().rposition(|&frame| frame == future).map_or(0, |at| at + 1);
        for &frame in running[..below].iter().rev() {
            if get(frame, FLAGS) & SPAWNED != 0 {
                return frame;
            }
        }
        let outermost = running.first().copied().unwrap_or(future);
        self.awaiting(outermost).last().unwrap_or(outermost)
    }

    /// Who waits for `future` as its caller, and who for that one, up to the beginning of the task.
    fn awaiting(&self, future: Word) -> impl Iterator<Item = Word> + 'r {
        let runtime = self.runtime;
        std::iter::successors(runtime.awaiter(future), |&future| runtime.awaiter(future))
    }

    /// The task of `active[index]`, its innermost action.
    fn in_progress(&self, index: usize) -> Flow<'r> {
        let (root, below) = (self.root(index), &self.active[index..]);
        let mut active = below.to_vec();
        // Under the action a task began with is who spawned it.
        let begun = below.iter().position(|active| root != UNBOUND && active.future == root);
        begun.inspect(|&first| active.truncate(first + 1));
        let running = active.len();
        if begun.is_none() && let Some(&outermost) = self.runtime.running.first() {
            active.extend(self.awaiting(outermost).filter_map(|future| self.runtime.waiting(future)));
        }
        self.told(root, active, running, below.len(), None)
    }

    /// A task that waits, from the Future it began with.
    fn flow(&self, root: Word) -> Flow<'r> {
        let (mut active, mut future, mut joined) = (Vec::new(), root, None);
        loop {
            active.extend(self.runtime.waiting(future));
            let next = get(future, AWAITING);
            if next == UNBOUND || get(next, STATE) != RUNNING || !self.runtime.waiters_of(next).contains(&future) {
                break;
            }
            if get(next, FLAGS) & SPAWNED != 0 {
                joined = Some(self.number(next));
                break;
            }
            future = next;
        }
        active.reverse();
        self.told(root, active, 0, 0, joined)
    }

    fn told(&self, root: Word, active: Vec<Active<'r>>, running: usize, depth: usize, waits_for: Option<u64>) -> Flow<'r> {
        let frames = active.iter().map(|active| active.at).collect();
        let cancelled = root != UNBOUND && get(root, FLAGS) & CANCEL_REQUESTED != 0;
        Flow { task: Task { number: self.number(root), frames, waits_for, cancelled }, active, running, depth }
    }
}

/// Whether `future` is what a task began with, other than the program's entry.
pub(super) fn is_spawned(future: Word) -> bool {
    future != UNBOUND && get(future, FLAGS) & SPAWNED != 0
}

impl Runtime {
    /// The action of `future` at its `await`; `None` for a native one, and for one that has ended and only lets go of what it holds.
    pub(super) fn waiting(&self, future: Word) -> Option<Active<'_>> {
        let pc = get(future, RESUME).checked_sub(1)?;
        if self.is_driver(future) || get(future, FLAGS) & COMPLETING != 0 {
            return None;
        }
        let at = Frame { function: self.function_of(future) as u32, pc: pc as u32 };
        Some(Active { at, registers: self.registers_of(future), future })
    }

    /// The Future that waits for `future` as the caller of its action; a spawned one has none.
    pub(crate) fn awaiter(&self, future: Word) -> Option<Word> {
        if get(future, FLAGS) & SPAWNED != 0 {
            return None;
        }
        self.waiter(future)
    }

    fn waiter(&self, future: Word) -> Option<Word> {
        self.waiters_of(future).iter().copied().find(|&waiter| get(waiter, STATE) == RUNNING)
    }

    /// The action of the program that goes on when that of `future` is over, past native ones: for a task who waits for its end.
    pub(crate) fn heir(&self, future: Word) -> Option<Word> {
        std::iter::successors(self.waiter(future), |&future| self.waiter(future)).find(|&future| !self.is_driver(future))
    }
}
