//! The matcher of Okkama's regular expressions (#1546), over the UTF-8 bytes of a text, with no copy of it.
//!
//! A search tries the positions of the text from left to right, and at a position the ways of the pattern in their
//! order: the first that matches is the match, as in Perl. Two machines give that answer:
//!
//! - [`Machine::attempt`] goes down one way and comes back on a failure. It marks every (choice, position) it has
//!   entered and never enters one twice, so it is linear in the text and no pattern can hang it. One table of marks
//!   serves all the starting positions of a search: what failed from one start fails from the next.
//! - [`Machine::simulate`] carries all the ways at once. It takes over when the marks would need too much memory.
//!
//! What makes the common patterns fast is decided once, in [`Machine::new`]: which bytes can begin a match, which
//! choices the next byte decides, and which loops (`\w+` before `=`) can never give back what they took.

use super::{Rules, Visited};
use okkama_runtime_core::regex_dialect::{Instruction, Matcher, Op};
use std::cell::{OnceCell, RefCell};

/// An unset group bound.
pub(super) const UNSET: usize = usize::MAX;
/// The marks of one search: past this many bits [`Machine::simulate`] goes on.
const MARK_BITS: usize = 1 << 21;
/// Choices that get a table of the next byte; a larger pattern works without the tables.
const DECIDED_CHOICES: usize = 128;
/// The entry of a byte table for the end of the text.
const END: usize = 256;

/// A set of characters: a table for ASCII and lazily computed pages of 256 for the rest.
#[derive(Debug)]
struct Set {
    ascii: [bool; 128],
    matcher: Matcher,
    wide: Wide,
}

/// What a set holds past ASCII.
#[derive(Debug)]
enum Wide {
    Nothing,
    Everything,
    /// By the upper bits of the character: 4096 characters in sixteen pages.
    Pages(OnceCell<Box<[Pages]>>),
}

type Pages = OnceCell<Box<[OnceCell<[u64; 4]>; 16]>>;

impl Set {
    fn new(rules: &Rules, matcher: &Matcher) -> Set {
        let mut ascii = [false; 128];
        for (point, inside) in ascii.iter_mut().enumerate() {
            *inside = rules.matches_character(matcher, point as u32);
        }
        let wide = match past_ascii(rules, matcher) {
            Some(false) => Wide::Nothing,
            Some(true) => Wide::Everything,
            None => Wide::Pages(OnceCell::new()),
        };
        Set { ascii, matcher: matcher.clone(), wide }
    }

    /// Whether the set holds `point`, a character past ASCII.
    fn holds_wide(&self, rules: &Rules, point: u32) -> bool {
        match &self.wide {
            Wide::Nothing => false,
            Wide::Everything => true,
            Wide::Pages(blocks) => {
                let blocks = blocks.get_or_init(|| (0..0x110).map(|_| Pages::new()).collect());
                let pages = blocks[(point >> 12) as usize].get_or_init(|| Box::new([const { OnceCell::new() }; 16]));
                let page = pages[(point >> 8 & 15) as usize].get_or_init(|| {
                    let mut bits = [0u64; 4];
                    for low in 0..256 {
                        if rules.matches_character(&self.matcher, point & !255 | low) {
                            bits[(low >> 6) as usize] |= 1 << (low & 63);
                        }
                    }
                    bits
                });
                page[(point >> 6 & 3) as usize] >> (point & 63) & 1 != 0
            }
        }
    }

    /// The position after the character at `at` when the set holds it.
    #[inline(always)]
    fn step(&self, rules: &Rules, text: &[u8], at: usize) -> Option<usize> {
        let byte = *text.get(at)?;
        if byte < 0x80 {
            return self.ascii[byte as usize].then_some(at + 1);
        }
        let (point, next) = wide_at(text, at);
        self.holds_wide(rules, point).then_some(next)
    }

    /// Whether the two sets share no character past ASCII. `false` also when it is not evident.
    fn apart_past_ascii(&self, other: &Set, rules: &Rules) -> bool {
        matches!(self.wide, Wide::Nothing)
            || matches!(other.wide, Wide::Nothing)
            || apart(rules, &self.matcher, &other.matcher)
            || apart(rules, &other.matcher, &self.matcher)
    }
}

/// Whether the matcher holds every character past ASCII or none of them; `None` when it depends on the character.
fn past_ascii(rules: &Rules, matcher: &Matcher) -> Option<bool> {
    match matcher {
        Matcher::Dot => Some(true),
        Matcher::Ranges(ranges) if !rules.ignore_case && ranges.iter().all(|(_, last)| *last < 0x80) => Some(false),
        Matcher::Shorthand { negate, .. } | Matcher::Property { negate, .. } if rules.ascii => Some(*negate),
        Matcher::Class { negate, members } => {
            let members: Vec<_> = members.iter().map(|member| past_ascii(rules, member)).collect();
            if members.contains(&Some(true)) {
                Some(!negate)
            } else {
                members.iter().all(|member| *member == Some(false)).then_some(*negate)
            }
        }
        _ => None,
    }
}

/// Whether `one` holds no character of `other`, as far as their forms tell.
fn apart(rules: &Rules, one: &Matcher, other: &Matcher) -> bool {
    match (one, other) {
        (Matcher::Class { negate: false, members }, _) => members.iter().all(|member| {
            apart(rules, member, other) || apart(rules, other, member)
        }),
        (Matcher::Shorthand { code, negate }, Matcher::Shorthand { code: also, negate: not }) => {
            if code == also { negate != not } else { !negate && !not && (*code == 's' || *also == 's') }
        }
        // A few characters, case folding aside: each is asked.
        (Matcher::Ranges(ranges), _) if !rules.ignore_case => {
            ranges.iter().map(|(first, last)| u64::from(last - first) + 1).sum::<u64>() <= 256
                && ranges.iter().all(|(first, last)| (*first..=*last).all(|point| !rules.matches_character(other, point)))
        }
        _ => false,
    }
}

/// The character at `at`, whose first byte is past ASCII, and the position after it. The text is valid UTF-8.
fn wide_at(text: &[u8], at: usize) -> (u32, usize) {
    let low = |offset: usize| u32::from(text[at + offset] & 0x3f);
    match text[at] {
        lead @ 0..0xe0 => (u32::from(lead & 0x1f) << 6 | low(1), at + 2),
        lead @ 0xe0..0xf0 => (u32::from(lead & 0x0f) << 12 | low(1) << 6 | low(2), at + 3),
        lead => (u32::from(lead & 0x07) << 18 | low(1) << 12 | low(2) << 6 | low(3), at + 4),
    }
}

/// The character at `at` and the position after it.
fn character(text: &[u8], at: usize) -> (u32, usize) {
    if text[at] < 0x80 { (u32::from(text[at]), at + 1) } else { wide_at(text, at) }
}

/// The position after the character at `at`.
fn after(text: &[u8], at: usize) -> usize {
    character(text, at).1
}

/// The character that ends before `at`, a position past the beginning.
fn before(text: &[u8], at: usize) -> u32 {
    let mut first = at - 1;
    while text[first] & 0xc0 == 0x80 {
        first -= 1;
    }
    character(text, first).0
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Byte { byte: u8, next: u32 },
    Set { set: u32, next: u32 },
    /// As many characters of the set as there are, none of them given back.
    Run { set: u32, run: u32, next: u32 },
    /// `table` is an index into [`Machine::tables`], or `u32::MAX`. A `looped` choice leads back to itself.
    Split { first: u32, second: u32, mark: u32, table: u32, looped: bool },
    /// A step that more than one way leads to.
    Join { mark: u32, next: u32 },
    Save { slot: u32, next: u32 },
    Start { next: u32 },
    End { next: u32 },
    Word { negate: bool, next: u32 },
    Match,
}

/// Where a match can begin.
#[derive(Debug)]
enum Begin {
    Anywhere,
    /// Only at the beginning of the text.
    Text,
    Literal(Box<memchr::memmem::Finder<'static>>),
    One(u8),
    Two(u8, u8),
    Three(u8, u8, u8),
    Bytes(Box<[bool; 256]>),
}

/// For the next byte, or the end: 1 when the first way of a choice can go on, 2 when the second can.
type Table = [u8; 257];

#[derive(Debug)]
pub(super) struct Machine {
    steps: Vec<Step>,
    start: u32,
    sets: Vec<Set>,
    marks: usize,
    runs: usize,
    slots: usize,
    tables: Vec<Table>,
    begin: Begin,
}

/// What the ways from a step can read next.
struct Firsts {
    bytes: [bool; 256],
    /// The sets and the bytes among them.
    sets: Vec<u32>,
    /// A match needs nothing more, on a way without an assertion.
    ends: bool,
    /// A match needs nothing more, on a way with one.
    guarded: bool,
}

/// How a match has to lie in the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Anywhere,
    /// At the position the search begins at.
    Prefix,
    /// From there to the end of the text.
    Entire,
}

enum Job {
    Branch { step: u32, at: u32 },
    Restore { slot: u32, value: usize },
}

enum Attempt {
    Found(usize),
    Missed,
    /// The marks are used up.
    Exhausted,
}

/// The memory of a search, kept between searches.
#[derive(Default)]
struct Scratch {
    marks: Vec<u64>,
    /// How many words of `marks` may be set.
    used: usize,
    /// The position of the first mark.
    base: usize,
    jobs: Vec<Job>,
    /// The last stretch every [`Step::Run`] went through: any place in it leads to the same end.
    runs: Vec<(usize, usize)>,
    /// How many bytes the runs have read.
    read: usize,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::default();
}

impl Scratch {
    fn clear(&mut self, base: usize) {
        self.marks[..self.used].fill(0);
        self.used = 0;
        self.base = base;
    }
}

impl Machine {
    pub(super) fn new(rules: &Rules, instructions: &[Instruction], start: usize, groups: usize) -> Machine {
        // A `Jump` is nothing but its target.
        let resolved = |mut at: i64| {
            while instructions[at as usize].op == Op::Jump {
                at = instructions[at as usize].out;
            }
            at as u32
        };
        let mut machine = Machine {
            steps: Vec::with_capacity(instructions.len()),
            start: resolved(start as i64),
            sets: Vec::new(),
            marks: 0,
            runs: 0,
            slots: groups * 2,
            tables: Vec::new(),
            begin: Begin::Anywhere,
        };
        for instruction in instructions {
            let next = if instruction.op == Op::Match || instruction.op == Op::Jump { 0 } else { resolved(instruction.out) };
            let step = match instruction.op {
                // Never reached; the place keeps the numbering.
                Op::Jump | Op::Match => Step::Match,
                Op::Save => Step::Save { slot: instruction.slot as u32, next },
                Op::Split => Step::Split { first: next, second: resolved(instruction.out1), mark: 0, table: u32::MAX, looped: false },
                Op::AssertStart => Step::Start { next },
                Op::AssertEnd => Step::End { next },
                Op::WordBoundary => Step::Word { negate: false, next },
                Op::NotWordBoundary => Step::Word { negate: true, next },
                Op::Consume => {
                    let matcher = instruction.matcher.as_ref().expect("consume matcher");
                    match matcher {
                        Matcher::Ranges(ranges)
                            if !rules.ignore_case && ranges.len() == 1 && ranges[0].0 == ranges[0].1 && ranges[0].0 < 0x80 =>
                        {
                            Step::Byte { byte: ranges[0].0 as u8, next }
                        }
                        _ => {
                            machine.sets.push(Set::new(rules, matcher));
                            Step::Set { set: machine.sets.len() as u32 - 1, next }
                        }
                    }
                }
            };
            machine.steps.push(step);
        }
        machine.find_runs(rules);
        machine.number_marks();
        machine.decide_choices();
        machine.begin = machine.beginning(rules);
        machine
    }

    /// A greedy loop over one set whose way on can read no character of the set is a [`Step::Run`]: at any earlier
    /// place the next character is one of the set, so nothing the loop gives back could help.
    fn find_runs(&mut self, rules: &Rules) {
        for at in 0..self.steps.len() {
            let Step::Split { first, second, .. } = self.steps[at] else { continue };
            let Step::Set { set, next } = self.steps[first as usize] else { continue };
            if next as usize != at {
                continue;
            }
            let firsts = self.firsts(second, Some((rules, set)));
            let looped = &self.sets[set as usize];
            let ascii_apart = (0..128).all(|byte| !looped.ascii[byte] || !firsts.bytes[byte]);
            if !firsts.guarded
                && ascii_apart
                && firsts.sets.iter().all(|other| looped.apart_past_ascii(&self.sets[*other as usize], rules))
            {
                self.steps[at] = Step::Run { set, run: self.runs as u32, next: second };
                self.runs += 1;
            }
        }
    }

    /// What can be read next from `from`. With `after`, the set of a loop that stands before it: an assertion that
    /// cannot hold between two characters of the set leads nowhere then.
    fn firsts(&self, from: u32, after: Option<(&Rules, u32)>) -> Firsts {
        let mut found = Firsts { bytes: [false; 256], sets: Vec::new(), ends: false, guarded: false };
        let mut seen = [vec![false; self.steps.len()], vec![false; self.steps.len()]];
        let mut stack = vec![(from, false)];
        while let Some((at, guarded)) = stack.pop() {
            if std::mem::replace(&mut seen[usize::from(guarded)][at as usize], true) {
                continue;
            }
            let read = |found: &mut Firsts, set: u32| {
                let holds = &self.sets[set as usize];
                for (byte, inside) in holds.ascii.iter().enumerate() {
                    found.bytes[byte] |= *inside;
                }
                if !matches!(holds.wide, Wide::Nothing) {
                    found.bytes[0xc0..].fill(true);
                }
                found.sets.push(set);
            };
            match self.steps[at as usize] {
                Step::Byte { byte, .. } => found.bytes[byte as usize] = true,
                Step::Set { set, .. } => read(&mut found, set),
                Step::Run { set, next, .. } => {
                    read(&mut found, set);
                    stack.push((next, guarded));
                }
                Step::Split { first, second, .. } => stack.extend([(second, guarded), (first, guarded)]),
                Step::Join { next, .. } | Step::Save { next, .. } => stack.push((next, guarded)),
                Step::Start { next } | Step::Word { next, .. } => stack.push((next, true)),
                Step::End { next } => {
                    let never = after.is_some_and(|(rules, set)| {
                        !rules.multiline || !self.sets[set as usize].ascii[b'\n' as usize]
                    });
                    if !never {
                        stack.push((next, true));
                    }
                }
                Step::Match if guarded => found.guarded = true,
                Step::Match => found.ends = true,
            }
        }
        found
    }

    /// A mark for every choice and for every step that more than one way leads to.
    fn number_marks(&mut self) {
        let mut ways = vec![0u32; self.steps.len()];
        let mut reached = vec![false; self.steps.len()];
        let mut stack = vec![self.start];
        ways[self.start as usize] = 1;
        while let Some(at) = stack.pop() {
            if std::mem::replace(&mut reached[at as usize], true) {
                continue;
            }
            for next in targets(self.steps[at as usize]).into_iter().flatten() {
                ways[next as usize] += 1;
                stack.push(next);
            }
        }
        let mut joined: Vec<u32> = (0..self.steps.len() as u32).collect();
        for at in 0..ways.len() {
            if !reached[at] {
                continue;
            }
            if let Step::Split { mark, .. } = &mut self.steps[at] {
                *mark = self.marks as u32;
                self.marks += 1;
            } else if ways[at] > 1 {
                joined[at] = self.steps.len() as u32;
                self.steps.push(Step::Join { mark: self.marks as u32, next: at as u32 });
                self.marks += 1;
            }
        }
        for step in &mut self.steps[..joined.len()] {
            match step {
                Step::Split { first, second, .. } => {
                    *first = joined[*first as usize];
                    *second = joined[*second as usize];
                }
                Step::Byte { next, .. }
                | Step::Set { next, .. }
                | Step::Run { next, .. }
                | Step::Save { next, .. }
                | Step::Start { next }
                | Step::End { next }
                | Step::Word { next, .. } => *next = joined[*next as usize],
                Step::Join { .. } | Step::Match => {}
            }
        }
        self.start = joined[self.start as usize];
    }

    /// The tables of the choices, when the pattern has few.
    fn decide_choices(&mut self) {
        let choices = self.steps.iter().filter(|step| matches!(step, Step::Split { .. })).count();
        if choices > DECIDED_CHOICES {
            return;
        }
        for at in 0..self.steps.len() {
            let Step::Split { first, second, .. } = self.steps[at] else { continue };
            let mut table = [0u8; END + 1];
            for (way, bit) in [(first, 1), (second, 2)] {
                let firsts = self.firsts(way, None);
                let ends = firsts.ends || firsts.guarded;
                for (byte, entry) in table[..END].iter_mut().enumerate() {
                    if ends || firsts.bytes[byte] {
                        *entry |= bit;
                    }
                }
                if ends {
                    table[END] |= bit;
                }
            }
            let back = self.leads(at as u32);
            if let Step::Split { table: number, looped, .. } = &mut self.steps[at] {
                *number = self.tables.len() as u32;
                *looped = back;
            }
            self.tables.push(table);
        }
    }

    /// Whether a way from `step` comes back to it.
    fn leads(&self, step: u32) -> bool {
        let mut seen = vec![false; self.steps.len()];
        let mut stack = vec![step];
        while let Some(at) = stack.pop() {
            for next in targets(self.steps[at as usize]).into_iter().flatten() {
                if next == step {
                    return true;
                }
                if !std::mem::replace(&mut seen[next as usize], true) {
                    stack.push(next);
                }
            }
        }
        false
    }

    fn beginning(&self, rules: &Rules) -> Begin {
        let mut literal = Vec::new();
        let mut at = self.start;
        loop {
            match self.steps[at as usize] {
                Step::Save { next, .. } => at = next,
                Step::Start { .. } if literal.is_empty() && !rules.multiline => return Begin::Text,
                Step::Byte { byte, next } => {
                    literal.push(byte);
                    at = next;
                }
                _ => break,
            }
        }
        if literal.len() > 1 {
            return Begin::Literal(Box::new(memchr::memmem::Finder::new(&literal).into_owned()));
        }
        let firsts = self.firsts(self.start, None);
        if firsts.ends || firsts.guarded {
            return Begin::Anywhere;
        }
        let bytes: Vec<u8> = (0..=255).filter(|byte| firsts.bytes[usize::from(*byte)]).collect();
        match bytes[..] {
            [one] => Begin::One(one),
            [one, two] => Begin::Two(one, two),
            [one, two, three] => Begin::Three(one, two, three),
            _ => Begin::Bytes(Box::new(firsts.bytes)),
        }
    }

    /// The first position from `from` on where a match can begin.
    #[inline]
    fn candidate(&self, text: &[u8], from: usize) -> Option<usize> {
        let rest = &text[from..];
        match &self.begin {
            Begin::Anywhere => Some(0),
            Begin::Text => (from == 0).then_some(0),
            Begin::Literal(finder) => finder.find(rest),
            Begin::One(one) => memchr::memchr(*one, rest),
            Begin::Two(one, two) => memchr::memchr2(*one, *two, rest),
            Begin::Three(one, two, three) => memchr::memchr3(*one, *two, *three, rest),
            Begin::Bytes(bytes) => rest.iter().position(|byte| bytes[usize::from(*byte)]),
        }
        .map(|offset| from + offset)
    }

    /// The bounds of the first match from byte `from` on, and, when `slots` is there, the bounds of its groups
    /// ([`UNSET`] for a group that took no part). `text` is the whole text: `^` and `\b` look at it, not at `from`.
    pub(super) fn search(
        &self,
        rules: &Rules,
        text: &[u8],
        from: usize,
        place: Place,
        mut slots: Option<&mut Vec<usize>>,
    ) -> Option<(usize, usize)> {
        assert!(text.len() < u32::MAX as usize, "a text of 4 GB");
        if let Some(slots) = &mut slots {
            slots.clear();
            slots.resize(self.slots, UNSET);
        }
        SCRATCH.with(|scratch| {
            let scratch = &mut *scratch.borrow_mut();
            scratch.clear(from);
            scratch.read = 0;
            scratch.runs.clear();
            scratch.runs.resize(self.runs, (1, 0));
            let mut start = from;
            loop {
                if place == Place::Anywhere {
                    start = self.candidate(text, start)?;
                }
                // Marks behind the start are of no use: before they fill the table they go.
                if (start - scratch.base) * self.marks > MARK_BITS / 2 {
                    scratch.clear(start);
                }
                match self.attempt(rules, text, start, place, scratch, slots.as_deref_mut()) {
                    Attempt::Found(end) => return Some((start, end)),
                    Attempt::Missed => {}
                    Attempt::Exhausted => {
                        if let Some(slots) = &mut slots {
                            slots.fill(UNSET);
                        }
                        return self.simulate(rules, text, start, place, slots);
                    }
                }
                if place != Place::Anywhere || start == text.len() {
                    return None;
                }
                start = after(text, start);
            }
        })
    }

    /// A match that begins at `start`.
    fn attempt(
        &self,
        rules: &Rules,
        text: &[u8],
        start: usize,
        place: Place,
        scratch: &mut Scratch,
        mut slots: Option<&mut Vec<usize>>,
    ) -> Attempt {
        let mut at = start;
        let mut step = self.start;
        let mut dirty = false;
        scratch.jobs.clear();
        macro_rules! first_visit {
            ($mark:expr) => {{
                let bit = (at - scratch.base) * self.marks + $mark as usize;
                let word = bit >> 6;
                if word >= scratch.used {
                    if bit >= MARK_BITS {
                        return Attempt::Exhausted;
                    }
                    if word >= scratch.marks.len() {
                        scratch.marks.resize((word + 1).next_power_of_two().max(64), 0);
                    }
                    scratch.used = word + 1;
                }
                let seen = scratch.marks[word] >> (bit & 63) & 1 != 0;
                scratch.marks[word] |= 1 << (bit & 63);
                !seen
            }};
        }
        loop {
            match self.steps[step as usize] {
                Step::Byte { byte, next } => {
                    if text.get(at) == Some(&byte) {
                        at += 1;
                        step = next;
                        continue;
                    }
                }
                Step::Set { set, next } => {
                    if let Some(past) = self.sets[set as usize].step(rules, text, at) {
                        at = past;
                        step = next;
                        continue;
                    }
                }
                Step::Run { set, run, next } => {
                    let (first, end) = scratch.runs[run as usize];
                    if first <= at && at <= end {
                        at = end;
                    } else {
                        let set = &self.sets[set as usize];
                        let begun = at;
                        while let Some(past) = set.step(rules, text, at) {
                            at = past;
                            // The rest of the way is known already.
                            if at == first && first <= end {
                                at = end;
                                break;
                            }
                        }
                        scratch.runs[run as usize] = (begun, at);
                        // Going back and forth between stretches could read one again and again.
                        scratch.read += at - begun;
                        if scratch.read > 8 * text.len() + 4096 {
                            return Attempt::Exhausted;
                        }
                    }
                    step = next;
                    continue;
                }
                Step::Split { first, second, mark, table, looped } => {
                    let ways = match self.tables.get(table as usize) {
                        Some(table) => table[text.get(at).map_or(END, |byte| usize::from(*byte))],
                        None => 3,
                    };
                    // A decided choice needs no mark, unless it is in a loop: the next start would go round it again.
                    if ways != 0 && ((ways != 3 && !looped) || first_visit!(mark)) {
                        if ways == 3 {
                            scratch.jobs.push(Job::Branch { step: second, at: at as u32 });
                        }
                        step = if ways == 2 { second } else { first };
                        continue;
                    }
                }
                Step::Join { mark, next } => {
                    if first_visit!(mark) {
                        step = next;
                        continue;
                    }
                }
                Step::Save { slot, next } => {
                    if let Some(slots) = &mut slots {
                        // With nothing to come back to, the next start cleans up.
                        if scratch.jobs.is_empty() {
                            dirty = true;
                        } else {
                            scratch.jobs.push(Job::Restore { slot, value: slots[slot as usize] });
                        }
                        slots[slot as usize] = at;
                    }
                    step = next;
                    continue;
                }
                Step::Start { next } => {
                    if rules.at_start(text, at) {
                        step = next;
                        continue;
                    }
                }
                Step::End { next } => {
                    if rules.at_end(text, at) {
                        step = next;
                        continue;
                    }
                }
                Step::Word { negate, next } => {
                    if rules.at_word_boundary(text, at) != negate {
                        step = next;
                        continue;
                    }
                }
                Step::Match => {
                    if place != Place::Entire || at == text.len() {
                        return Attempt::Found(at);
                    }
                }
            }
            loop {
                match scratch.jobs.pop() {
                    Some(Job::Branch { step: other, at: place }) => {
                        step = other;
                        at = place as usize;
                        break;
                    }
                    Some(Job::Restore { slot, value }) => {
                        if let Some(slots) = &mut slots {
                            slots[slot as usize] = value;
                        }
                    }
                    None => {
                        if dirty && let Some(slots) = &mut slots {
                            slots.fill(UNSET);
                        }
                        return Attempt::Missed;
                    }
                }
            }
        }
    }

    /// All the ways at once, from `from` on: a list of them in their order for every position, each step in it once.
    fn simulate(
        &self,
        rules: &Rules,
        text: &[u8],
        from: usize,
        place: Place,
        mut slots: Option<&mut Vec<usize>>,
    ) -> Option<(usize, usize)> {
        // A way keeps the start of its match before the bounds of its groups.
        let width = 1 + if slots.is_some() { self.slots } else { 0 };
        let mut ways: Ways = Ways::default();
        let mut later: Ways = Ways::default();
        let mut seen = Visited::new(self.steps.len());
        let mut blank = vec![UNSET; width];
        let mut found: Option<(Vec<usize>, usize)> = None;
        let mut at = from;
        loop {
            // A match that begins here comes after everything that began before.
            if found.is_none() && (at == from || place == Place::Anywhere) {
                blank[0] = at;
                blank[1..].fill(UNSET);
                self.enter(rules, text, at, self.start, &mut blank, &mut ways, &mut seen);
            }
            seen.next_generation();
            later.clear();
            let read = (at < text.len()).then(|| character(text, at));
            for (way, step) in ways.steps.iter().enumerate() {
                let bounds = &ways.bounds[way * width..(way + 1) * width];
                let next = match self.steps[*step as usize] {
                    Step::Match => {
                        if place == Place::Entire && at != text.len() {
                            continue;
                        }
                        found = Some((bounds.to_vec(), at));
                        // Every way after this one counts for less.
                        break;
                    }
                    Step::Byte { byte, next } if text.get(at) == Some(&byte) => next,
                    Step::Set { set, next } if self.sets[set as usize].step(rules, text, at).is_some() => next,
                    Step::Run { set, .. } if self.sets[set as usize].step(rules, text, at).is_some() => *step,
                    _ => continue,
                };
                let past = read.expect("a character was read").1;
                blank.copy_from_slice(bounds);
                self.enter(rules, text, past, next, &mut blank, &mut later, &mut seen);
            }
            std::mem::swap(&mut ways, &mut later);
            match read {
                Some((_, past)) if !ways.steps.is_empty() || (found.is_none() && place == Place::Anywhere) => at = past,
                _ => break,
            }
        }
        let (bounds, end) = found?;
        if let Some(slots) = &mut slots {
            slots.copy_from_slice(&bounds[1..]);
        }
        Some((bounds[0], end))
    }

    /// Adds to `ways` the steps that read a character, or match, reached from `step` without reading one.
    #[allow(clippy::too_many_arguments)] // The state of the traversal; no VM frame or callback.
    fn enter(
        &self,
        rules: &Rules,
        text: &[u8],
        at: usize,
        step: u32,
        bounds: &mut [usize],
        ways: &mut Ways,
        seen: &mut Visited,
    ) {
        let mut jobs = vec![Job::Branch { step, at: 0 }];
        while let Some(job) = jobs.pop() {
            let mut step = match job {
                Job::Restore { slot, value } => {
                    bounds[slot as usize] = value;
                    continue;
                }
                Job::Branch { step, .. } => step,
            };
            while seen.first_visit(step as usize) {
                step = match self.steps[step as usize] {
                    Step::Split { first, second, .. } => {
                        jobs.push(Job::Branch { step: second, at: 0 });
                        first
                    }
                    Step::Join { next, .. } => next,
                    Step::Save { slot, next } => {
                        let slot = slot as usize + 1;
                        if slot < bounds.len() {
                            jobs.push(Job::Restore { slot: slot as u32, value: bounds[slot] });
                            bounds[slot] = at;
                        }
                        next
                    }
                    Step::Start { next } if rules.at_start(text, at) => next,
                    Step::End { next } if rules.at_end(text, at) => next,
                    Step::Word { negate, next } if rules.at_word_boundary(text, at) != negate => next,
                    Step::Start { .. } | Step::End { .. } | Step::Word { .. } => break,
                    Step::Run { next, .. } => {
                        ways.push(step, bounds);
                        next
                    }
                    Step::Byte { .. } | Step::Set { .. } | Step::Match => {
                        ways.push(step, bounds);
                        break;
                    }
                };
            }
        }
    }
}

/// The ways a simulation is on: the step of each and its bounds, in a row.
#[derive(Default)]
struct Ways {
    steps: Vec<u32>,
    bounds: Vec<usize>,
}

impl Ways {
    fn clear(&mut self) {
        self.steps.clear();
        self.bounds.clear();
    }

    fn push(&mut self, step: u32, bounds: &[usize]) {
        self.steps.push(step);
        self.bounds.extend_from_slice(bounds);
    }
}

/// The steps a step leads to.
fn targets(step: Step) -> [Option<u32>; 2] {
    match step {
        Step::Split { first, second, .. } => [Some(first), Some(second)],
        Step::Byte { next, .. }
        | Step::Set { next, .. }
        | Step::Run { next, .. }
        | Step::Join { next, .. }
        | Step::Save { next, .. }
        | Step::Start { next }
        | Step::End { next }
        | Step::Word { next, .. } => [Some(next), None],
        Step::Match => [None, None],
    }
}

impl Rules {
    fn at_start(&self, text: &[u8], at: usize) -> bool {
        at == 0 || (self.multiline && text[at - 1] == b'\n')
    }

    fn at_end(&self, text: &[u8], at: usize) -> bool {
        at == text.len() || (self.multiline && text[at] == b'\n')
    }

    /// Whether exactly one of the characters around `at` is one of `\w`.
    fn at_word_boundary(&self, text: &[u8], at: usize) -> bool {
        let word = |point: u32| match u8::try_from(point) {
            Ok(byte) if byte < 0x80 => byte.is_ascii_alphanumeric() || byte == b'_',
            _ => self.matches_character(&Matcher::Shorthand { code: 'w', negate: false }, point),
        };
        (at > 0 && word(before(text, at))) != (at < text.len() && word(character(text, at).0))
    }
}

#[cfg(test)]
#[path = "machine_tests.rs"]
mod tests;
