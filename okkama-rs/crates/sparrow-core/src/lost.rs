//! Failures of tasks that nothing awaits (#1943, Bible 20.13): told on stderr while the program runs.
//!
//! A task that failed may still be awaited by whoever holds its Future, so a failure is lost only when a collection finds
//! that nothing of the program reaches the task, nor another failure that carries this one. The task is let go of then. The
//! failure is written between two turns of the scheduler, where no action of the program is in progress: its text is an
//! action of the program.
//!
//! How a run ends does not depend on when the collector ran: of the lost tasks the first in spawn order stays, and the run
//! ends with its failure as if there had been no collection.

use crate::runtime::{Ctx, FailureKind, Runtime};
use crate::tasks;
use crate::word::{FastMap, Repr, Word};
use crate::{Site, heap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::OnceLock;

/// The innermost actions that say where an error arose.
const PLACE: usize = 8;
/// More kinds of errors than a program has: then counting begins anew.
const KINDS: usize = 1000;

type Drawer = Box<dyn Fn(&[Site]) -> String + Send + Sync>;
static DRAWER: OnceLock<Drawer> = OnceLock::new();

/// How this process draws the stack of a failure that a running program reports; without it only its text is written.
pub fn draw_stacks(draw: impl Fn(&[Site]) -> String + Send + Sync + 'static) {
    let _ = DRAWER.set(Box::new(draw));
}

#[derive(Debug, Default)]
pub(crate) struct Lost {
    /// Whether they are written: for a run of `main`. A test ends soon, and with the first of them.
    pub told: bool,
    /// The task whose failure the run ends with, unless an earlier one is lost too. It is in `spawned`.
    first: Option<Word>,
    /// Failure records to write: roots.
    news: Vec<(Kind, Word)>,
    /// How often each kind was lost.
    known: FastMap<Kind, Known>,
    /// The kinds to write a count of.
    again: Vec<Kind>,
}

/// The type of an error and where it arose.
type Kind = u64;

#[derive(Debug, Default)]
struct Known {
    times: u64,
    /// The first line of its report.
    text: String,
}

impl Lost {
    pub fn records(&self) -> impl Iterator<Item = Word> + '_ {
        self.news.iter().map(|&(_, record)| record)
    }

    /// Whether a task that failed is a root only if it may still be awaited.
    #[inline]
    pub fn may_hold(&self, task: Word) -> bool {
        tasks::get(task, tasks::STATE) == tasks::FAILURE_STATE && self.first != Some(task)
    }

    /// What a collection is to look for among the `spawned` tasks.
    pub fn search(&self, spawned: &[Word]) -> Search {
        let failed: Vec<(usize, Word)> = spawned.iter().copied().enumerate().filter(|&(_, task)| self.may_hold(task)).collect();
        let before = if failed.is_empty() { None } else { self.first };
        let first = before.and_then(|first| spawned.iter().position(|&task| task == first));
        Search { failed, lost: Vec::new(), first: self.first, place: first.unwrap_or(usize::MAX) }
    }

    #[inline(always)]
    pub fn has_news(&self) -> bool {
        !self.news.is_empty() || !self.again.is_empty()
    }

    /// Another run begins.
    pub fn clear(&mut self) {
        *self = Self { told: self.told, ..Self::default() };
    }
}

/// The failed tasks of one collection that nothing but `spawned` is known to keep, in spawn order.
pub(crate) struct Search {
    failed: Vec<(usize, Word)>,
    /// Those that are lost, with their failure records.
    lost: Vec<(Word, Word)>,
    /// The task whose failure the run ends with, and its place among the spawned ones.
    first: Option<Word>,
    place: usize,
}

impl Search {
    /// Everything that the program reaches is marked. A task is not lost while another failure carries its own: whoever gets
    /// that one gets both (#1320).
    pub fn look(&mut self, marked: &dyn Fn(Word) -> bool, visit: &mut dyn FnMut(Word, Repr)) {
        self.failed.retain(|&(_, task)| !marked(task));
        let carried: Vec<Word> = self.failed.iter().map(|&(_, task)| task).filter(|&task| marked(tasks::get(task, tasks::FAILURE))).collect();
        if !carried.is_empty() {
            // What they reach is marked next, and this is asked again.
            carried.into_iter().for_each(|task| visit(task, Repr::Ref));
            return;
        }
        let Some(&(place, task)) = self.failed.first() else { return };
        if place < self.place {
            (self.place, self.first) = (place, Some(task));
            visit(task, Repr::Ref);
        }
        for (_, task) in std::mem::take(&mut self.failed) {
            let record = tasks::get(task, tasks::FAILURE);
            visit(record, Repr::Ref);
            self.lost.push((task, record));
        }
    }

    pub fn has_found(&self) -> bool {
        !self.lost.is_empty()
    }
}

impl Runtime {
    /// After the collection, before anything is allocated: the words of the tasks that are gone are only compared.
    #[cold]
    #[inline(never)]
    pub(crate) fn lose(&mut self, search: Search) {
        okkama_devtrace::count!("runtime", "failed tasks nothing awaits", search.lost.len());
        let gone: std::collections::HashSet<Word> =
            search.lost.iter().map(|&(task, _)| task).chain(self.lost.first).filter(|&task| search.first != Some(task)).collect();
        self.lost.first = search.first;
        self.spawned.retain(|task| !gone.contains(task));
        self.forget_failed_tasks();
        if self.lost.told {
            search.lost.iter().for_each(|&(_, record)| self.note_lost(record));
        }
    }

    /// The first failure of a kind is to be written in full, the others are counted.
    fn note_lost(&mut self, record: Word) {
        let Some(kind) = self.lost_kind(record) else { return };
        if self.lost.known.len() == KINDS && !self.lost.known.contains_key(&kind) {
            self.lost.known.clear();
        }
        let known = self.lost.known.entry(kind).or_default();
        known.times += 1;
        if known.times == 1 {
            self.lost.news.push((kind, record));
        } else if 10u64.pow(known.times.ilog10()) == known.times && !self.lost.again.contains(&kind) {
            // 10, 100, 1000: a log is not to fill with one error.
            self.lost.again.push(kind);
        }
    }

    fn lost_kind(&self, record: Word) -> Option<Kind> {
        let failure = self.failure(record)?;
        let ty = match failure.kind {
            FailureKind::Thrown(value) => heap::payload(self.heap.header_of(value)),
            _ => 0,
        };
        let mut hasher = DefaultHasher::new();
        (std::mem::discriminant(&failure.kind), ty, &failure.trace[..failure.trace.len().min(PLACE)]).hash(&mut hasher);
        Some(hasher.finish())
    }

    /// What is to be written next, between two turns. It runs `text()` of the error, so the run may have ended after it.
    #[cold]
    #[inline(never)]
    pub(crate) fn next_lost(&mut self, ctx: *mut Ctx) -> String {
        if self.lost.news.is_empty() {
            let Some(kind) = self.lost.again.pop() else { return String::new() };
            return self.lost.known.get(&kind).map_or_else(String::new, |known| {
                format!("A task failed and nothing awaits it, {} times so far: {}\n", known.times, known.text)
            });
        }
        // The record leaves the roots here: `describe` keeps it.
        let (kind, record) = self.lost.news.remove(0);
        let report = self.describe(ctx, record);
        let uncaught = self.uncaught.take();
        if let Some(known) = self.lost.known.get_mut(&kind) {
            known.text = report.lines().next().unwrap_or_default().to_owned();
        }
        let report = match (&uncaught, DRAWER.get()) {
            (Some(uncaught), Some(draw)) => uncaught.render_report(&report, draw),
            _ => report,
        };
        format!("A task failed and nothing awaits it:\n{}\n", report.trim_end_matches('\n'))
    }
}

pub(crate) fn write(text: &str) {
    // A program goes on without its stderr.
    let _ = okkama_runtime_core::stdout::write_error(text.as_bytes());
}
