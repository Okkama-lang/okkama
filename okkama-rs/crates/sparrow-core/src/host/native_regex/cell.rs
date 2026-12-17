//! A query and its match in one heap cell (#1561): an array of integer words, which costs no entry in the host's
//! arena and no watch of the collector. `RegexQueryState` and `RegexMatchState` are the same cell.
//!
//! | word | what |
//! | --- | --- |
//! | 0 | the pattern, for the names of its groups: a `RegexState`, or the text of a literal |
//! | 1 | the flags of a literal |
//! | 2 | the outcome: [`MISSED`], a refusal below it, or [`FOUND`] with [`WIDE`] and [`NAMED`] |
//! | 3… | the bounds of the match and of its groups in bytes, -1 for a group that took no part |
//! | … | for a [`WIDE`] match the same bounds in scalars, the offsets a program sees |

use super::Refusal;
use crate::heap::{Heap, payload};
use crate::word::{Repr, UNBOUND, Word, small, small_value};

const PATTERN: usize = 0;
const FLAGS: usize = 1;
const OUTCOME: usize = 2;
const BOUNDS: usize = 3;

const MISSED: i64 = 0;
const FOUND: i64 = 1;
/// The text is not ASCII: the bounds in scalars follow those in bytes.
const WIDE: i64 = 2;
/// The pattern has groups with names.
const NAMED: i64 = 4;

/// Whose names the groups have.
#[derive(Clone, Copy)]
pub(super) struct Origin {
    pub(super) pattern: Word,
    pub(super) flags: i64,
    pub(super) named: bool,
}

/// What a search found: the bounds in bytes, and in scalars when they differ.
pub(super) struct Bounds<'a> {
    pub(super) bytes: &'a [i64],
    pub(super) scalars: &'a [i64],
}

fn int(value: i64) -> Word {
    small(value).expect("an offset of a text")
}

pub(super) fn allocate(heap: &mut Heap, origin: Origin, found: Result<Option<Bounds<'_>>, Refusal>) -> Word {
    let (outcome, bounds) = match found {
        Ok(Some(bounds)) => {
            let wide = if bounds.scalars.is_empty() { 0 } else { WIDE };
            (FOUND | wide | if origin.named { NAMED } else { 0 }, bounds)
        }
        Ok(None) => (MISSED, Bounds { bytes: &[], scalars: &[] }),
        Err(refusal) => (-1 - refusal as i64, Bounds { bytes: &[], scalars: &[] }),
    };
    let count = BOUNDS + bounds.bytes.len() + bounds.scalars.len();
    heap.allocate_array_filled(Repr::Int, count, |words| {
        words[PATTERN] = origin.pattern;
        words[FLAGS] = int(origin.flags);
        words[OUTCOME] = int(outcome);
        for (word, bound) in words[BOUNDS..].iter_mut().zip(bounds.bytes.iter().chain(bounds.scalars)) {
            *word = int(*bound);
        }
    })
}

/// A successful match.
#[derive(Clone, Copy)]
pub(crate) struct Found {
    cell: Word,
    outcome: i64,
    /// The match itself and its groups.
    count: usize,
}

impl Found {
    /// How many groups the pattern has.
    pub(crate) fn groups(self) -> usize {
        self.count - 1
    }

    pub(crate) fn named(self) -> bool {
        self.outcome & NAMED != 0
    }

    pub(super) fn origin(self, heap: &Heap) -> Origin {
        let flags = read(heap, self.cell, FLAGS);
        Origin { pattern: heap.field(self.cell, PATTERN), flags, named: self.named() }
    }

    /// The bounds of a group, 0 for the match itself, in scalars.
    pub(crate) fn scalars(self, heap: &Heap, index: usize) -> Option<(i64, i64)> {
        let skipped = if self.outcome & WIDE != 0 { self.count } else { 0 };
        self.at(heap, index, skipped)
    }

    /// The bounds of a group in bytes.
    pub(crate) fn bytes(self, heap: &Heap, index: usize) -> Option<(i64, i64)> {
        self.at(heap, index, 0)
    }

    fn at(self, heap: &Heap, index: usize, skipped: usize) -> Option<(i64, i64)> {
        let first = BOUNDS + 2 * (skipped + index);
        (index < self.count).then(|| (read(heap, self.cell, first), read(heap, self.cell, first + 1)))
    }
}

fn read(heap: &Heap, cell: Word, index: usize) -> i64 {
    small_value(heap.field(cell, index)).expect("a small integer of a regex cell")
}

/// What the query in `cell` found; the outer `None` is a cell that was never assigned.
pub(crate) fn outcome(heap: &Heap, cell: Word) -> Option<Result<Option<Found>, Refusal>> {
    if cell == UNBOUND {
        return None;
    }
    let outcome = read(heap, cell, OUTCOME);
    Some(match outcome {
        MISSED => Ok(None),
        -1 => Err(Refusal::Pattern),
        -2 => Err(Refusal::PatternLimit),
        ..-2 => Err(Refusal::Range),
        _ => {
            let bounds = (payload(heap.header_of(cell)) as usize - BOUNDS) / 2;
            let count = if outcome & WIDE != 0 { bounds / 2 } else { bounds };
            Ok(Some(Found { cell, outcome, count }))
        }
    })
}
