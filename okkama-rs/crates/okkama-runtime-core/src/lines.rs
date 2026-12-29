//! What changed between two lists of lines (#1719): `runtime/diff` and `okkama fmt --check` (#1198). No provider and no
//! host, so the compiler (wasm32 too) has it.
//!
//! Myers' algorithm in linear space ("An O(ND) Difference Algorithm and Its Variations", 1986, section 4b). A line that
//! the other side does not have at all is a change without a search. The result is a shortest one unless the sides differ
//! in more than [`PATIENCE`] places on a stretch: from there on the search takes the best way found so far, so the time
//! grows with the change and not with its square.
use std::collections::HashMap;
use std::ops::Range;

/// The changes on a stretch after which the search settles for a good answer.
const PATIENCE: usize = 1024;

/// Lines `old` of the first list are replaced by lines `new` of the second; one of the two may be empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The changes that turn `old` into `new`, in order; the lines between them are equal on both sides.
pub fn changes(old: &[&str], new: &[&str]) -> Vec<Change> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (left, right) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);

    // Lines as numbers; a line of one side only is changed for certain and leaves the search.
    let mut numbers: HashMap<&str, (u32, bool)> = HashMap::with_capacity(left.len());
    for line in left {
        let next = numbers.len() as u32;
        numbers.entry(line).or_insert((next, false));
    }
    let (mut a, mut b) = (Side::default(), Side::default());
    for (index, line) in right.iter().enumerate() {
        if let Some((number, shared)) = numbers.get_mut(line) {
            *shared = true;
            b.keep(*number, index);
        }
    }
    for (index, line) in left.iter().enumerate() {
        if let Some((number, true)) = numbers.get(line) {
            a.keep(*number, index);
        }
    }

    let mut found = Search::new(&a.numbers, &b.numbers).pairs();
    found.push((a.numbers.len(), b.numbers.len()));
    let mut out: Vec<Change> = Vec::new();
    let (mut x, mut y) = (0, 0);
    for (i, j) in found {
        // Past the last pair: the ends of both sides.
        let to_x = a.lines.get(i).copied().unwrap_or(left.len());
        let to_y = b.lines.get(j).copied().unwrap_or(right.len());
        if to_x > x || to_y > y {
            out.push(Change { old: x + head..to_x + head, new: y + head..to_y + head });
        }
        (x, y) = (to_x + 1, to_y + 1);
    }
    settle(old, new, &mut out);
    out
}

/// The lines of one side that the other has too.
#[derive(Default)]
struct Side {
    numbers: Vec<u32>,
    lines: Vec<usize>,
}

impl Side {
    fn keep(&mut self, number: u32, line: usize) {
        self.numbers.push(number);
        self.lines.push(line);
    }
}

struct Search<'a> {
    a: &'a [u32],
    b: &'a [u32],
    /// The furthest line of `a` reached on each diagonal `x - y`, from the front and from the back; `x - y` is counted
    /// from `-(b.len() + 1)`.
    front: Vec<isize>,
    back: Vec<isize>,
}

impl<'a> Search<'a> {
    fn new(a: &'a [u32], b: &'a [u32]) -> Self {
        let room = a.len() + b.len() + 3;
        Self { a, b, front: vec![0; room], back: vec![0; room] }
    }

    /// The equal lines of a shortest change, in order.
    fn pairs(&mut self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        // The parts still to compare, the next one last; a list, since a change of n lines may be n parts deep.
        let mut parts = vec![(0..self.a.len(), 0..self.b.len())];
        while let Some((mut a, mut b)) = parts.pop() {
            while !a.is_empty() && !b.is_empty() && self.a[a.start] == self.b[b.start] {
                out.push((a.start, b.start));
                (a.start, b.start) = (a.start + 1, b.start + 1);
            }
            let mut tail = 0;
            while a.len() > tail && b.len() > tail && self.a[a.end - tail - 1] == self.b[b.end - tail - 1] {
                tail += 1;
            }
            if tail > 0 {
                // Equal lines at the end come out after what is before them.
                parts.push((a.end - tail..a.end, b.end - tail..b.end));
                (a.end, b.end) = (a.end - tail, b.end - tail);
            }
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let (x, y) = self.middle(&a, &b);
            parts.push((x..a.end, y..b.end));
            parts.push((a.start..x, b.start..y));
        }
        out
    }

    /// A point that a shortest way through the part goes by. Both ends of the part differ.
    fn middle(&mut self, a: &Range<usize>, b: &Range<usize>) -> (usize, usize) {
        let (a0, a1, b0, b1) = (a.start as isize, a.end as isize, b.start as isize, b.end as isize);
        let zero = self.b.len() as isize + 1;
        let at = |diagonal: isize| (diagonal + zero) as usize;
        let equal = |x: isize, y: isize| self.a[x as usize] == self.b[y as usize];
        let (lowest, highest) = (a0 - b1, a1 - b0);
        let (start, end) = (a0 - b0, a1 - b1);
        let odd = (start - end) % 2 != 0;
        let (mut f_low, mut f_high, mut b_low, mut b_high) = (start, start, end, end);
        self.front[at(start)] = a0;
        self.back[at(end)] = a1;
        for cost in 1.. {
            // The diagonals outside the part are never entered; the ones just beyond the known are out of reach.
            if f_low > lowest {
                f_low -= 1;
                self.front[at(f_low - 1)] = -1;
            } else {
                f_low += 1;
            }
            if f_high < highest {
                f_high += 1;
                self.front[at(f_high + 1)] = -1;
            } else {
                f_high -= 1;
            }
            for diagonal in (f_low..=f_high).rev().step_by(2) {
                let (below, above) = (self.front[at(diagonal - 1)], self.front[at(diagonal + 1)]);
                let mut x = if below >= above { below + 1 } else { above };
                while x < a1 && x - diagonal < b1 && equal(x, x - diagonal) {
                    x += 1;
                }
                self.front[at(diagonal)] = x;
                if odd && (b_low..=b_high).contains(&diagonal) && self.back[at(diagonal)] <= x {
                    return (x as usize, (x - diagonal) as usize);
                }
            }
            if b_low > lowest {
                b_low -= 1;
                self.back[at(b_low - 1)] = isize::MAX;
            } else {
                b_low += 1;
            }
            if b_high < highest {
                b_high += 1;
                self.back[at(b_high + 1)] = isize::MAX;
            } else {
                b_high -= 1;
            }
            for diagonal in (b_low..=b_high).rev().step_by(2) {
                let (below, above) = (self.back[at(diagonal - 1)], self.back[at(diagonal + 1)]);
                let mut x = if below < above { below } else { above - 1 };
                while x > a0 && x - diagonal > b0 && equal(x - 1, x - diagonal - 1) {
                    x -= 1;
                }
                self.back[at(diagonal)] = x;
                if !odd && (f_low..=f_high).contains(&diagonal) && x <= self.front[at(diagonal)] {
                    return (x as usize, (x - diagonal) as usize);
                }
            }
            if cost >= PATIENCE {
                // The way that has come furthest, from either end.
                let front = (f_low..=f_high).step_by(2).map(|diagonal| {
                    let x = self.front[at(diagonal)].min(a1).min(b1 + diagonal);
                    (x, x - diagonal)
                });
                let back = (b_low..=b_high).step_by(2).map(|diagonal| {
                    let x = self.back[at(diagonal)].max(a0).max(b0 + diagonal);
                    (x, x - diagonal)
                });
                let front = front.max_by_key(|(x, y)| x + y).expect("a diagonal");
                let back = back.min_by_key(|(x, y)| x + y).expect("a diagonal");
                let (x, y) = if a1 + b1 - (back.0 + back.1) < front.0 + front.1 - (a0 + b0) { front } else { back };
                return (x as usize, y as usize);
            }
        }
        unreachable!("the search ends when the two ways meet")
    }
}

/// Lines only added or only removed can often stand in several places: `}` and a blank line around a new function belong
/// to the one before it as well as to the one after. The block goes where it begins and ends with the least indent, after
/// a blank line if there is one, else as low as it can. Blocks that meet become one.
fn settle(old: &[&str], new: &[&str], changes: &mut Vec<Change>) {
    let mut out: Vec<Change> = Vec::with_capacity(changes.len());
    for at in 0..changes.len() {
        let mut change = changes[at].clone();
        let (from_old, from_new) = out.last().map_or((0, 0), |before| (before.old.end, before.new.end));
        let (to_old, to_new) = changes.get(at + 1).map_or((old.len(), new.len()), |next| (next.old.start, next.new.start));
        let one_sided = if change.old.is_empty() {
            Some((new, change.new.clone(), from_new..to_new))
        } else if change.new.is_empty() {
            Some((old, change.old.clone(), from_old..to_old))
        } else {
            None
        };
        if let Some((lines, block, room)) = one_sided {
            let up = (0..block.start - room.start).take_while(|n| lines[block.start - n - 1] == lines[block.end - n - 1]).count();
            let down = (0..room.end - block.end).take_while(|n| lines[block.start + n] == lines[block.end + n]).count();
            let best = (0..=up + down).rev().min_by_key(|shift| {
                let start = block.start - up + shift;
                let blank_before = start == 0 || lines[start - 1].trim().is_empty();
                (indent(lines, start), indent(lines, start + block.len()), !blank_before)
            });
            let best = best.expect("a place");
            for side in [&mut change.old, &mut change.new] {
                *side = side.start + best - up..side.end + best - up;
            }
        }
        match out.last_mut() {
            Some(before) if before.old.end == change.old.start && before.new.end == change.new.start => {
                (before.old.end, before.new.end) = (change.old.end, change.new.end);
            }
            _ => out.push(change),
        }
    }
    *changes = out;
}

/// The indent of the first line from `at` on that is not blank, looking a few lines ahead.
fn indent(lines: &[&str], at: usize) -> usize {
    let line = lines[at.min(lines.len())..].iter().take(20).find(|line| !line.trim().is_empty());
    line.map_or(0, |line| line.chars().take_while(|c| matches!(c, ' ' | '\t')).map(|c| if c == '\t' { 8 } else { 1 }).sum())
}

/// Changes that are shown together, with the lines around them.
#[derive(Debug)]
pub struct Hunk<'a> {
    pub changes: &'a [Change],
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// Hunks with up to `context` equal lines around each change; changes that share such lines are in one hunk.
pub fn hunks(changes: &[Change], old_lines: usize, context: usize) -> Vec<Hunk<'_>> {
    let mut out = Vec::new();
    let mut rest = changes;
    while let Some(first) = rest.first() {
        let count = 1 + rest.windows(2).take_while(|pair| pair[1].old.start - pair[0].old.end <= context.saturating_mul(2)).count();
        let (together, after) = rest.split_at(count);
        let last = &together[count - 1];
        let before = context.min(first.old.start);
        let behind = context.min(old_lines - last.old.end);
        out.push(Hunk {
            changes: together,
            old: first.old.start - before..last.old.end + behind,
            new: first.new.start - before..last.new.end + behind,
        });
        rest = after;
    }
    out
}

/// A line of a comparison and its place on the sides that have it, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Kept(usize, usize),
    Removed(usize),
    Added(usize),
}

/// Every line of `old` and `new` (the parts of both sides that `changes` belong to), in the order of a unified diff.
pub fn edits(changes: &[Change], old: Range<usize>, new: Range<usize>) -> impl Iterator<Item = Edit> + '_ {
    let shift = move |x: usize, change: Option<&Change>| match change {
        Some(change) => x + change.new.end - change.old.end,
        None => x + new.start - old.start,
    };
    (0..=changes.len()).flat_map(move |at| {
        let before = at.checked_sub(1).map(|at| &changes[at]);
        let next = changes.get(at);
        let kept = before.map_or(old.start, |change| change.old.end)..next.map_or(old.end, |change| change.old.start);
        let (removed, added) = next.map_or((0..0, 0..0), |change| (change.old.clone(), change.new.clone()));
        kept.map(move |x| Edit::Kept(x, shift(x, before))).chain(removed.map(Edit::Removed)).chain(added.map(Edit::Added))
    })
}

/// A side of `@@ -1,4 +1,5 @@`: the count is left out when it is 1, an empty range names the line before it.
pub fn unified_range(range: &Range<usize>) -> String {
    match range.len() {
        0 => format!("{},0", range.start),
        1 => format!("{}", range.start + 1),
        count => format!("{},{count}", range.start + 1),
    }
}

fn context_range(range: &Range<usize>) -> String {
    match range.len() {
        0 => format!("{}", range.start),
        1 => format!("{}", range.start + 1),
        _ => format!("{},{}", range.start + 1, range.end),
    }
}

/// Two lists of lines and what changed. A line has its line feed; the last one of a text may have none.
#[derive(Debug)]
pub struct Comparison<'a> {
    pub old: &'a [&'a str],
    pub new: &'a [&'a str],
    pub changes: &'a [Change],
}

impl Comparison<'_> {
    fn line(out: &mut String, mark: &str, line: &str) {
        out.push_str(mark);
        out.push_str(line);
        if !line.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
    }

    /// As `diff -u`; empty when nothing changed.
    pub fn unified(&self, from: &str, to: &str, context: usize) -> String {
        let mut out = String::new();
        for hunk in hunks(self.changes, self.old.len(), context) {
            if out.is_empty() {
                out.push_str(&format!("--- {from}\n+++ {to}\n"));
            }
            out.push_str(&format!("@@ -{} +{} @@\n", unified_range(&hunk.old), unified_range(&hunk.new)));
            for edit in edits(hunk.changes, hunk.old.clone(), hunk.new.clone()) {
                match edit {
                    Edit::Kept(x, _) => Self::line(&mut out, " ", self.old[x]),
                    Edit::Removed(x) => Self::line(&mut out, "-", self.old[x]),
                    Edit::Added(y) => Self::line(&mut out, "+", self.new[y]),
                }
            }
        }
        out
    }

    /// As `diff -c`: a side without changes of its own has only its range.
    pub fn context(&self, from: &str, to: &str, context: usize) -> String {
        let mut out = String::new();
        for hunk in hunks(self.changes, self.old.len(), context) {
            if out.is_empty() {
                out.push_str(&format!("*** {from}\n--- {to}\n"));
            }
            let side = |out: &mut String, lines: &[&str], whole: &Range<usize>, own: fn(&Change) -> (&Range<usize>, &Range<usize>), mark: &str| {
                if hunk.changes.iter().all(|change| own(change).0.is_empty()) {
                    return;
                }
                let mut at = whole.start;
                for change in hunk.changes {
                    let (mine, other) = own(change);
                    lines[at..mine.start].iter().for_each(|line| Self::line(out, "  ", line));
                    let mark = if other.is_empty() { mark } else { "! " };
                    lines[mine.clone()].iter().for_each(|line| Self::line(out, mark, line));
                    at = mine.end;
                }
                lines[at..whole.end].iter().for_each(|line| Self::line(out, "  ", line));
            };
            out.push_str(&format!("***************\n*** {} ****\n", context_range(&hunk.old)));
            side(&mut out, self.old, &hunk.old, |change| (&change.old, &change.new), "- ");
            out.push_str(&format!("--- {} ----\n", context_range(&hunk.new)));
            side(&mut out, self.new, &hunk.new, |change| (&change.new, &change.old), "+ ");
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(state: &mut u64, below: usize) -> usize {
        *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((*state >> 33) as usize) % below
    }

    /// The longest common subsequence by its definition.
    fn longest(a: &[&str], b: &[&str]) -> usize {
        let mut row = vec![0; b.len() + 1];
        for x in a {
            let mut corner = 0;
            for (j, y) in b.iter().enumerate() {
                let above = row[j + 1];
                row[j + 1] = if x == y { corner + 1 } else { above.max(row[j]) };
                corner = above;
            }
        }
        row[b.len()]
    }

    fn checked(a: &[&str], b: &[&str]) -> usize {
        let changes = changes(a, b);
        let (mut left, mut right, mut kept) = (Vec::new(), Vec::new(), 0);
        for edit in edits(&changes, 0..a.len(), 0..b.len()) {
            match edit {
                Edit::Kept(x, y) => {
                    assert_eq!(a[x], b[y]);
                    kept += 1;
                    left.push(x);
                    right.push(y);
                }
                Edit::Removed(x) => left.push(x),
                Edit::Added(y) => right.push(y),
            }
        }
        assert_eq!(left, (0..a.len()).collect::<Vec<_>>());
        assert_eq!(right, (0..b.len()).collect::<Vec<_>>());
        for pair in changes.windows(2) {
            assert!(pair[0].old.end < pair[1].old.start && pair[0].new.end < pair[1].new.start, "{changes:?}");
        }
        kept
    }

    #[test]
    fn a_change_is_a_shortest_one() {
        let words = ["a\n", "b\n", "c\n", "\n", "  d\n", "}\n"];
        let mut state = 7;
        for _ in 0..4000 {
            let kinds = 1 + random(&mut state, words.len());
            let list = |state: &mut u64| {
                (0..random(state, 24)).map(|_| words[random(state, kinds)]).collect::<Vec<_>>()
            };
            let (a, b) = (list(&mut state), list(&mut state));
            assert_eq!(checked(&a, &b), longest(&a, &b), "{a:?} {b:?}");
        }
    }

    #[test]
    fn large_lists_with_everything_changed_end_soon() {
        let words = ["\n", "}\n", "a\n", "b\n", "c\n", "d\n", "e\n", "f\n"];
        let mut state = 11;
        let mut list = || (0..10_000).map(|_| words[random(&mut state, words.len())]).collect::<Vec<_>>();
        let (a, b) = (list(), list());
        // Two random lists over eight words share over half of their length.
        assert!(checked(&a, &b) > 4_500);
    }

    #[test]
    fn a_new_function_is_shown_whole() {
        let old: Vec<&str> = "a {\n  x\n}\n\nc {\n  x\n}\n".split_inclusive('\n').collect();
        let new: Vec<&str> = "a {\n  x\n}\n\nb {\n  x\n}\n\nc {\n  x\n}\n".split_inclusive('\n').collect();
        assert_eq!(changes(&old, &new), [Change { old: 4..4, new: 4..8 }]);
    }

    #[test]
    fn a_missing_last_line_feed_is_told() {
        let (old, new) = (["a\n", "b"], ["a\n", "b\n"]);
        let changes = changes(&old, &new);
        let text = Comparison { old: &old, new: &new, changes: &changes }.unified("x", "y", 3);
        assert_eq!(text, "--- x\n+++ y\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n");
    }
}
