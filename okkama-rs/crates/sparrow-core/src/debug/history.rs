//! What a held run has passed (#1879): its last statements, each with the registers it began with, so that the debugger looks back.
//!
//! Nothing runs again. A value of the program never changes and the heap does not move it, so a register that is kept is the value as it
//! was; what is kept is a root of the collector. Of what a debugger shows of an object two things do change, and each change is kept: a
//! field that a constructor binds after it has let `self` out, and the start of a destructor.
//!
//! An action that calls another one stands at the call until it is back, and one that awaits stays at its `await`: a step of the callee
//! shares what is kept of them with all its others.

use super::tasks::{Flow, MAIN, Numbers, Task, is_spawned};
use super::{Active, Frame, Stopped, Way};
use crate::runtime::Runtime;
use crate::word::{FastMap, Word};
use okkama_sparrow::stops::Place;
use std::cmp::Ordering;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// A program that holds more than this has its history cut, as long as that helps.
const HELD: usize = 512 << 20;

/// An action as it was.
#[derive(Debug)]
struct Action {
    at: Frame,
    registers: Box<[Word]>,
    /// Its Future, or 0 for a synchronous one.
    future: Word,
    /// It was in progress, and not at an `await`.
    running: bool,
    /// The action that waited for it, in the same task.
    below: Option<Arc<Action>>,
    /// How many there are up to the first of the task.
    depth: usize,
    task: u64,
    /// The collection that has seen it.
    seen: AtomicU32,
}

impl Action {
    /// Whether both are one action, at different statements of it.
    fn is(&self, other: &Self) -> bool {
        if self.future != 0 || other.future != 0 {
            return self.future == other.future;
        }
        match (&self.below, &other.below) {
            (None, None) => true,
            (Some(below), Some(other)) => Arc::ptr_eq(below, other),
            _ => false,
        }
    }
}

impl Drop for Action {
    /// A stack may be deep: one by one.
    fn drop(&mut self) {
        let mut below = self.below.take();
        while let Some(action) = below {
            below = Arc::into_inner(action).and_then(|mut action| action.below.take());
        }
    }
}

/// A statement the run has come to.
#[derive(Debug)]
struct Passed {
    action: Arc<Action>,
    place: Place,
}

/// A field that had `before` until the run was past the statement `after`.
#[derive(Debug)]
struct Bound {
    after: u64,
    object: Word,
    field: usize,
    before: Word,
}

#[derive(Debug, Default)]
pub(crate) struct History {
    /// How many statements are kept at most; 0: none are.
    limit: usize,
    passed: VecDeque<Passed>,
    /// How many were kept and are no more: the number of the first one.
    gone: u64,
    /// The actions in progress below the innermost, the outermost first, as they stand at their calls. Those that are not here yet have
    /// called since the last statement.
    calls: Vec<Arc<Action>>,
    /// Who waits for the Future that runs now, without being in progress.
    waiting: Option<(Word, u64, Option<Arc<Action>>)>,
    bound: VecDeque<Bound>,
    /// When the destructor of an object began.
    destroyed: FastMap<Word, u64>,
    collections: AtomicU32,
    ceiling: usize,
    /// What the program held when the history was last cut.
    cut: Option<usize>,
}

/// A way back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Back {
    /// To the line before in the same action, or that of its caller.
    Line,
    /// To the breakpoint before, or to the first statement that is kept.
    Breakpoint,
}

impl History {
    pub fn keep(&mut self, limit: usize) {
        self.limit = limit;
        if limit == 0 {
            self.forget();
        }
    }

    pub fn is_kept(&self) -> bool {
        self.limit != 0
    }

    /// Another run begins, or nobody looks back any more.
    pub fn forget(&mut self) {
        *self = Self { limit: self.limit, ..Self::default() };
    }

    pub fn len(&self) -> usize {
        self.passed.len()
    }

    /// Only the `depth` actions in progress from the outermost are left, and the innermost of them goes on.
    pub fn left(&mut self, depth: usize) {
        self.calls.truncate(depth.saturating_sub(1));
        self.waiting = None;
    }

    /// The run is at `place`, in the innermost of `depth` actions; `frames` lists as many of them as it is asked for, the innermost first.
    pub fn passes<'r>(&mut self, place: Place, depth: usize, frames: &impl Fn(usize) -> Vec<Active<'r>>, runtime: &Runtime, numbers: &Numbers) {
        self.calls.truncate(depth - 1);
        let mut missing = frames(depth - self.calls.len());
        let innermost = missing.remove(0);
        for active in missing.iter().rev() {
            let action = self.action(active, None, runtime, numbers);
            self.calls.push(action);
        }
        // Once the history is full each statement takes the memory of the one it puts out.
        let spare = if self.passed.len() < self.limit { None } else { self.passed.pop_front() };
        if spare.is_some() {
            self.has_dropped(1);
        }
        let action = self.action(&innermost, spare.map(|passed| passed.action), runtime, numbers);
        self.passed.push_back(Passed { action, place });
    }

    /// An action in progress, on top of `calls`.
    fn action(&mut self, active: &Active<'_>, spare: Option<Arc<Action>>, runtime: &Runtime, numbers: &Numbers) -> Arc<Action> {
        let under = |history: &Self| history.calls.last().map_or((MAIN, None), |below| (below.task, Some(below.clone())));
        let future = active.future;
        let (task, below) = match &self.waiting {
            _ if future == 0 => under(self),
            Some((known, task, below)) if *known == future => (*task, below.clone()),
            _ => {
                let (task, below) = match runtime.awaiter(future) {
                    _ if is_spawned(future) => (numbers.of(future), None),
                    // Who runs a Future for the first time waits for it on the machine's stack.
                    None => under(self),
                    Some(_) => waiting(future, runtime, numbers),
                };
                self.waiting = Some((future, task, below.clone()));
                (task, below)
            }
        };
        if let Some(mut spare) = spare
            && let Some(old) = Arc::get_mut(&mut spare)
            && old.registers.len() == active.registers.len()
        {
            old.registers.copy_from_slice(active.registers);
            (old.at, old.future, old.running) = (active.at, future, true);
            (old.depth, old.task) = (below.as_ref().map_or(0, |below| below.depth) + 1, task);
            old.below = below;
            return spare;
        }
        action(active, true, task, below)
    }

    fn drop_first(&mut self, count: usize) {
        self.passed.drain(..count);
        self.has_dropped(count);
    }

    fn has_dropped(&mut self, count: usize) {
        self.gone += count as u64;
        while self.bound.front().is_some_and(|bound| bound.after < self.gone) {
            self.bound.pop_front();
        }
        if self.destroyed.len() > 2 * self.limit {
            let gone = self.gone;
            self.destroyed.retain(|_, after| *after >= gone);
        }
    }

    /// The statement the run is in, by its number.
    fn now(&self) -> Option<u64> {
        (self.gone + self.passed.len() as u64).checked_sub(1).filter(|_| !self.passed.is_empty())
    }

    /// A field of an object that others may know already is about to be bound.
    pub fn binds(&mut self, object: Word, field: usize, before: Word) {
        if let Some(after) = self.now() {
            self.bound.push_back(Bound { after, object, field, before });
        }
    }

    pub fn destroys(&mut self, object: Word) {
        if let Some(after) = self.now() {
            self.destroyed.insert(object, after);
        }
    }

    /// What is kept, once: the registers of each action with its function, its Future, and the objects with a field that was bound.
    /// What such a field had is no object.
    pub fn roots(&self, mut registers: impl FnMut(u32, &[Word]), mut object: impl FnMut(Word)) {
        let collection = self.collections.fetch_add(1, Relaxed).wrapping_add(1);
        let kept = self.passed.iter().map(|passed| &passed.action).chain(&self.calls);
        for first in kept.chain(self.waiting.iter().filter_map(|(.., below)| below.as_ref())) {
            let mut next = Some(first);
            while let Some(action) = next.filter(|action| action.seen.swap(collection, Relaxed) != collection) {
                registers(action.at.function, &action.registers);
                if action.future != 0 {
                    object(action.future);
                }
                next = action.below.as_ref();
            }
        }
        self.bound.iter().for_each(|bound| object(bound.object));
    }

    /// The program holds `held` bytes after a collection, garbage that only the history keeps among them.
    pub fn collected(&mut self, held: usize) {
        if held <= self.ceiling.max(HELD) || self.passed.len() < 2 {
            return;
        }
        // The last cut has freed next to nothing: the program itself is that big.
        if self.cut.is_some_and(|before| held > before - before / 10) {
            self.ceiling = held.saturating_mul(2);
            self.cut = None;
            return;
        }
        self.cut = Some(held);
        self.drop_first(self.passed.len() / 2);
    }

    /// What the statement `index` is to the action of `other`: `Less` when one that waits for that action is at it, `Equal` when the
    /// action itself is, and `Greater` in the body of a collection action there; `None` in any other action.
    fn relation(&self, index: usize, other: usize) -> Option<std::cmp::Ordering> {
        let (one, other) = (&self.passed[index], &self.passed[other]);
        if one.action.task != other.action.task {
            return None;
        }
        let same = std::iter::successors(Some(&other.action), |action| action.below.as_ref()).find(|action| action.depth <= one.action.depth)?;
        (same.depth == one.action.depth && same.is(&one.action)).then(|| (one.action.depth, one.place.inlined).cmp(&(other.action.depth, other.place.inlined)))
    }

    /// The last statement before `index` that is of its action, or of one that waits for it.
    fn before(&self, index: usize) -> Option<usize> {
        (0..index).rev().find(|&earlier| self.relation(earlier, index).is_some_and(Ordering::is_le))
    }

    /// Where the run is when it stands at `at`: that is the last statement, or it is in the middle of one.
    pub fn here(&self, at: Option<Frame>) -> usize {
        let last = self.passed.len().saturating_sub(1);
        if self.passed.back().is_some_and(|passed| Some(passed.action.at) == at) { last } else { self.passed.len() }
    }

    /// The line before the one at `from` in `task`; where the run is in the middle of a statement of the action `depth` of the task, the
    /// line that statement is on.
    pub fn line_before(&self, from: usize, task: u64, depth: usize) -> Option<usize> {
        let in_task = from < self.passed.len() && self.task(from) == task;
        let mut found = if in_task { self.before(from) } else {
            (0..from).rev().find(|&index| self.task(index) == task && self.passed[index].action.depth <= depth)
        }?;
        // Back to where the line begins.
        while let Some(earlier) = self.before(found).filter(|&earlier| !self.begins(found, earlier)) {
            found = earlier;
        }
        Some(found)
    }

    /// Whether a line begins at `index` for who comes from `earlier`.
    fn begins(&self, index: usize, earlier: usize) -> bool {
        let (place, before) = (self.passed[index].place, self.passed[earlier].place);
        self.relation(index, earlier) != Some(Ordering::Equal) || place.first || place.line != before.line || place.pc == before.pc
    }

    /// Where a step from `from`, of `task`, ends.
    pub fn after(&self, from: usize, task: u64, way: Way) -> Option<usize> {
        let begun = (0..=from).rev().find(|&index| self.task(index) == task);
        (from + 1..self.passed.len()).filter(|&index| self.task(index) == task).find(|&index| {
            let Some(begun) = begun else { return true };
            let relation = self.relation(index, begun);
            match way {
                Way::On => false,
                Way::Into => self.begins(index, begun),
                Way::Over => relation.is_some_and(Ordering::is_le) && self.begins(index, begun),
                Way::Out => relation == Some(Ordering::Less),
            }
        })
    }

    pub fn at(&self, index: usize) -> Frame {
        self.passed[index].action.at
    }

    pub fn task(&self, index: usize) -> u64 {
        self.passed[index].action.task
    }

    /// The actions of the statement's task, and how many of them were in progress.
    pub fn stack(&self, index: usize) -> (Vec<Active<'_>>, usize) {
        let actions = || std::iter::successors(Some(&self.passed[index].action), |action| action.below.as_ref());
        let active = actions().map(|action| Active { at: action.at, registers: &action.registers, future: 0 }).collect();
        (active, actions().take_while(|action| action.running).count())
    }

    /// The tasks there were: each at the last statement it had come to. Of `now`, those there are, one may have come to none yet.
    pub fn tasks(&self, index: usize, now: &[Task]) -> Vec<Flow<'_>> {
        let mut last = std::collections::BTreeMap::new();
        for index in 0..=index {
            last.insert(self.task(index), index);
        }
        let goes_on = |task: u64| now.iter().any(|now| now.number == task) || (index + 1..self.passed.len()).any(|index| self.task(index) == task);
        last.into_iter().filter(|&(task, at)| at == index || goes_on(task)).map(|(number, at)| {
            let (active, running) = self.stack(at);
            let frames = active.iter().map(|active| active.at).collect();
            Flow { task: Task { number, frames, waits_for: None, cancelled: false }, depth: 0, running: if at == index { running } else { 0 }, active }
        }).collect()
    }

    /// Whether the destructor of `object` had begun at `index`; it has now.
    pub fn had_destroyed(&self, object: Word, index: usize) -> bool {
        self.destroyed.get(&object).is_none_or(|&after| after < self.gone + index as u64)
    }

    /// Give each field that was bound since `index` what it had, and take what it has; the same call again undoes that.
    pub fn exchange(&mut self, index: usize, back: bool, runtime: &Runtime) {
        let since = self.gone + index as u64;
        let exchange = |bound: &mut Bound| bound.before = runtime.heap.exchange_field(bound.object, bound.field, bound.before);
        let first = self.bound.partition_point(|bound| bound.after < since);
        if back { self.bound.range_mut(first..).rev().for_each(exchange) } else { self.bound.range_mut(first..).for_each(exchange) }
    }
}

fn action(active: &Active<'_>, running: bool, task: u64, below: Option<Arc<Action>>) -> Arc<Action> {
    let depth = below.as_ref().map_or(0, |below| below.depth) + 1;
    Arc::new(Action { at: active.at, registers: active.registers.into(), future: active.future, running, below, depth, task, seen: AtomicU32::new(0) })
}

/// The task of `future`, which others await, and the one that awaits it as its caller.
#[cold]
fn waiting(future: Word, runtime: &Runtime, numbers: &Numbers) -> (u64, Option<Arc<Action>>) {
    let all: Vec<Word> = std::iter::successors(runtime.awaiter(future), |&future| runtime.awaiter(future)).collect();
    let task = all.last().filter(|&&root| is_spawned(root)).map_or(MAIN, |&root| numbers.of(root));
    let below = all.iter().rev().filter_map(|&future| runtime.waiting(future)).fold(None, |below, active| Some(action(&active, false, task, below)));
    (task, below)
}

impl Stopped<'_> {
    /// The run has passed this already: it stands further on.
    pub fn is_past(&self) -> bool {
        self.past.is_some()
    }
}
