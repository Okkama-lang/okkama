//! Regex policy bridge: pinned Unicode, the first match from the left with its ways tried in their order
//! ([`machine`], #1546), and scalar offsets. Patterns and matches own Rust data, never VM objects or slots.
use crate::host::*;
use num_bigint::BigInt;
// The dialect's parser, NFA compiler and limits, shared with `okkama check` (#1221).
use okkama_runtime_core::regex_dialect::{CompileFailure, Compiled, Matcher, identifier};
use okkama_runtime_abi::{Native, NativeFailure};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

pub(crate) mod cell;
mod machine;
use cell::Origin;
use machine::{Machine, Place, UNSET};

use crate::word::{Repr, Word};

fn failure(domain: &str, code: &str, native: Native, message: &str) -> ProviderError {
    ProviderError::Native(NativeFailure {
        domain: domain.into(),
        code: code.into(),
        operation: native.symbol().into(),
        message: message.into(),
    })
}
const DOMAIN: &str = "core.regex";

/// A compiled pattern.
#[derive(Debug)]
struct Program {
    rules: Rules,
    machine: Machine,
    capture_count: usize,
    group_names: BTreeMap<String, usize>,
}

/// The flags that say what a character of the pattern matches.
#[derive(Debug)]
struct Rules {
    ascii: bool,
    ignore_case: bool,
    multiline: bool,
    dot_all: bool,
}

fn is_letter(point: u32) -> bool {
    matches!(
        crate::host::native_data::category(point),
        "Lu" | "Ll" | "Lt" | "Lm" | "Lo"
    )
}

fn is_number(point: u32) -> bool {
    matches!(crate::host::native_data::category(point), "Nd" | "Nl" | "No")
}

fn single_scalar(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

// Sorted by fold key: members that upper1(key) cannot recover (#550).
const SIMPLE_FOLD_EXTRAS: &[(char, char)] = &[
    ('k', '\u{212a}'),
    ('s', '\u{17f}'),
    ('\u{df}', '\u{1e9e}'),
    ('\u{e5}', '\u{212b}'),
    ('\u{1c6}', '\u{1c5}'),
    ('\u{1c9}', '\u{1c8}'),
    ('\u{1cc}', '\u{1cb}'),
    ('\u{1f3}', '\u{1f2}'),
    ('\u{390}', '\u{1fd3}'),
    ('\u{3b0}', '\u{1fe3}'),
    ('\u{3b2}', '\u{3d0}'),
    ('\u{3b5}', '\u{3f5}'),
    ('\u{3b8}', '\u{3d1}'),
    ('\u{3b8}', '\u{3f4}'),
    ('\u{3b9}', '\u{345}'),
    ('\u{3b9}', '\u{1fbe}'),
    ('\u{3ba}', '\u{3f0}'),
    ('\u{3bc}', '\u{b5}'),
    ('\u{3c0}', '\u{3d6}'),
    ('\u{3c1}', '\u{3f1}'),
    ('\u{3c3}', '\u{3c2}'),
    ('\u{3c6}', '\u{3d5}'),
    ('\u{3c9}', '\u{2126}'),
    ('\u{432}', '\u{1c80}'),
    ('\u{434}', '\u{1c81}'),
    ('\u{43e}', '\u{1c82}'),
    ('\u{441}', '\u{1c83}'),
    ('\u{442}', '\u{1c84}'),
    ('\u{442}', '\u{1c85}'),
    ('\u{44a}', '\u{1c86}'),
    ('\u{463}', '\u{1c87}'),
    ('\u{1e61}', '\u{1e9b}'),
    ('\u{1f80}', '\u{1f88}'),
    ('\u{1f81}', '\u{1f89}'),
    ('\u{1f82}', '\u{1f8a}'),
    ('\u{1f83}', '\u{1f8b}'),
    ('\u{1f84}', '\u{1f8c}'),
    ('\u{1f85}', '\u{1f8d}'),
    ('\u{1f86}', '\u{1f8e}'),
    ('\u{1f87}', '\u{1f8f}'),
    ('\u{1f90}', '\u{1f98}'),
    ('\u{1f91}', '\u{1f99}'),
    ('\u{1f92}', '\u{1f9a}'),
    ('\u{1f93}', '\u{1f9b}'),
    ('\u{1f94}', '\u{1f9c}'),
    ('\u{1f95}', '\u{1f9d}'),
    ('\u{1f96}', '\u{1f9e}'),
    ('\u{1f97}', '\u{1f9f}'),
    ('\u{1fa0}', '\u{1fa8}'),
    ('\u{1fa1}', '\u{1fa9}'),
    ('\u{1fa2}', '\u{1faa}'),
    ('\u{1fa3}', '\u{1fab}'),
    ('\u{1fa4}', '\u{1fac}'),
    ('\u{1fa5}', '\u{1fad}'),
    ('\u{1fa6}', '\u{1fae}'),
    ('\u{1fa7}', '\u{1faf}'),
    ('\u{1fb3}', '\u{1fbc}'),
    ('\u{1fc3}', '\u{1fcc}'),
    ('\u{1ff3}', '\u{1ffc}'),
    ('\u{a64b}', '\u{1c88}'),
    ('\u{fb06}', '\u{fb05}'),
];

/// Visited marks of one NFA frontier, by instruction (#463): a mark is the generation that set it, so moving to
/// the next input position clears every mark at once.
struct Visited {
    marks: Vec<u32>,
    generation: u32,
}

impl Visited {
    fn new(instructions: usize) -> Self {
        Visited { marks: vec![0; instructions], generation: 1 }
    }

    /// Whether `at` is reached for the first time in this generation (and mark it).
    fn first_visit(&mut self, at: usize) -> bool {
        if self.marks[at] == self.generation {
            return false;
        }
        self.marks[at] = self.generation;
        true
    }

    fn next_generation(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            // After 2^32 positions the stamps wrap: start again from clean marks.
            self.marks.fill(0);
            self.generation = 1;
        }
    }
}

// Identifies C/S classes; Cherokee uses a lowercase representative (#550).
fn fold_key(c: char) -> char {
    match c {
        // Dotless i has no C/S mapping (#550).
        '\u{131}' => c,
        // Full uppercase expansions hide these simple aliases (#550).
        '\u{1fd3}' => '\u{390}',
        '\u{1fe3}' => '\u{3b0}',
        '\u{fb05}' => '\u{fb06}',
        _ => {
            let upper = single_scalar(c.to_uppercase()).unwrap_or(c);
            single_scalar(upper.to_lowercase()).unwrap_or(upper)
        }
    }
}

impl Rules {
    fn matches_character(&self, matcher: &Matcher, point: u32) -> bool {
        match matcher {
            Matcher::Dot => self.dot_all || point != '\n' as u32,
            Matcher::Class { negate, members } => {
                let inside = members
                    .iter()
                    .any(|member| self.matches_character(member, point));
                *negate != inside
            }
            Matcher::Shorthand { code, negate } => {
                let inside = match code {
                    'd' => {
                        if self.ascii {
                            (('0' as u32)..=('9' as u32)).contains(&point)
                        } else {
                            crate::host::native_data::category(point) == "Nd"
                        }
                    }
                    'w' => {
                        if self.ascii {
                            char::from_u32(point)
                                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                        } else {
                            is_letter(point) || is_number(point) || point == '_' as u32
                        }
                    }
                    _ => {
                        (9..=13).contains(&point)
                            || point == 32
                            || (!self.ascii
                                && (point == 0x85
                                    || point == 0xa0
                                    || point == 0x1680
                                    || (0x2000..=0x200a).contains(&point)
                                    || point == 0x2028
                                    || point == 0x2029
                                    || point == 0x202f
                                    || point == 0x205f
                                    || point == 0x3000))
                    }
                };
                *negate != inside
            }
            // #1220: the property's own set; ignore_case leaves it as it is, ascii cuts it to ASCII.
            Matcher::Property { property, negate } => {
                let inside = (!self.ascii || point < 0x80) && property.contains(point);
                *negate != inside
            }
            Matcher::Ranges(ranges) => {
                if !self.ignore_case {
                    return ranges.iter().any(|(from, to)| (*from..=*to).contains(&point));
                }
                let candidates = self.candidates(point);
                ranges.iter().any(|(from, to)| {
                    candidates
                        .clone()
                        .any(|candidate| (*from..=*to).contains(&candidate))
                })
            }
        }
    }

    fn candidates(&self, point: u32) -> impl Iterator<Item = u32> + Clone {
        // Simple folding classes fit in four slots; tested exhaustively (#550).
        let mut out = [Some(point), None, None, None];
        if self.ignore_case {
            if self.ascii {
                out[1] = match char::from_u32(point) {
                    Some(c) if c.is_ascii_uppercase() => Some(point + 32),
                    Some(c) if c.is_ascii_lowercase() => Some(point - 32),
                    _ => None,
                };
            } else if let Some(c) = char::from_u32(point) {
                let key = fold_key(c);
                out[0] = Some(key as u32);
                let mut len = 1;
                if let Some(upper) = single_scalar(key.to_uppercase())
                    && upper != key
                    && fold_key(upper) == key
                {
                    out[len] = Some(upper as u32);
                    len += 1;
                }
                let start = SIMPLE_FOLD_EXTRAS.partition_point(|&(fold, _)| fold < key);
                for &(fold, extra) in &SIMPLE_FOLD_EXTRAS[start..] {
                    if fold != key {
                        break;
                    }
                    out[len] = Some(extra as u32);
                    len += 1;
                }
            }
        }
        out.into_iter().flatten()
    }
}

fn compile_pattern(pattern: &str, flags: &[bool; 5]) -> Compiled<Program> {
    let nfa = okkama_runtime_core::regex_dialect::compile_pattern(pattern, flags[4])?;
    let rules = Rules { ascii: flags[0], ignore_case: flags[1], multiline: flags[2], dot_all: flags[3] };
    let machine = Machine::new(&rules, &nfa.instructions, nfa.start, nfa.capture_count);
    Ok(Program { rules, machine, capture_count: nfa.capture_count, group_names: nfa.group_names })
}

#[derive(Debug)]
struct Prepared {
    program: Option<std::rc::Rc<Program>>,
    status: i64,
    offset: i64,
    kind: i64,
    limit: i64,
    /// The length in scalars of an unknown property's name (kind 0), else 0.
    length: i64,
}

#[derive(Debug)]
pub(crate) struct State {
    expression: String,
    flags: [bool; 5],
    prepared: RefCell<Option<std::rc::Rc<Prepared>>>,
}

/// Patterns kept compiled (#138): at most this many, then the table starts
/// afresh.
const PREPARED_PATTERNS: usize = 256;

/// Compiled patterns by expression and flags.
type PreparedTable = std::collections::HashMap<(String, [bool; 5]), std::rc::Rc<Prepared>>;

thread_local! {
    /// Compiled patterns by expression and flags, so a `Regex` built again
    /// (inside a method, per header or per line) compiles once (#138).
    static PREPARED: RefCell<PreparedTable> = RefCell::new(PreparedTable::new());
}

impl State {
    fn prepare(&self) -> std::rc::Rc<Prepared> {
        if let Some(prepared) = self.prepared.borrow().clone() {
            return prepared;
        }
        let key = (self.expression.clone(), self.flags);
        if let Some(prepared) = PREPARED.with(|table| table.borrow().get(&key).cloned()) {
            *self.prepared.borrow_mut() = Some(prepared.clone());
            return prepared;
        }
        let prepared = std::rc::Rc::new(match compile_pattern(&self.expression, &self.flags) {
            Ok(program) => Prepared {
                program: Some(std::rc::Rc::new(program)),
                status: 0,
                offset: -1,
                kind: -1,
                limit: 0,
                length: 0,
            },
            Err(CompileFailure::Syntax(offset)) => Prepared {
                program: None,
                status: 1,
                offset,
                kind: -1,
                limit: 0,
                length: 0,
            },
            // #1220: kind 0 is a syntax error that names an unknown Unicode property, `length` scalars from offset.
            Err(CompileFailure::UnknownProperty(offset, length)) => Prepared {
                program: None,
                status: 1,
                offset,
                kind: 0,
                limit: 0,
                length,
            },
            Err(CompileFailure::Limit(kind, limit)) => Prepared {
                program: None,
                status: 2,
                offset: -1,
                kind,
                limit,
                length: 0,
            },
        });
        PREPARED.with(|table| {
            let mut table = table.borrow_mut();
            if table.len() >= PREPARED_PATTERNS {
                table.clear();
            }
            table.insert(key, prepared.clone());
        });
        *self.prepared.borrow_mut() = Some(prepared.clone());
        prepared
    }
}

/// The last patterns of regex literals (#1546), by the place of their text in the heap. A place may serve another text
/// later, so an entry answers only for its own.
const LITERALS: usize = 64;

struct Literal {
    place: u64,
    flags: i64,
    pattern: Box<str>,
    program: Rc<Program>,
}

thread_local! {
    static LITERAL_PROGRAMS: RefCell<[Option<Literal>; LITERALS]> = const { RefCell::new([const { None }; LITERALS]) };
}

/// The program of the literal `pattern`, whose text is at `place`; `flags` has a bit per code of `RegexFlag`.
fn literal_program(place: u64, pattern: &str, flags: i64) -> Result<Rc<Program>, Refusal> {
    let slot = (place >> 3) as usize % LITERALS;
    let known = LITERAL_PROGRAMS.with_borrow(|programs| {
        let found = programs[slot].as_ref()?;
        (found.place == place && found.flags == flags && *found.pattern == *pattern).then(|| Rc::clone(&found.program))
    });
    if let Some(program) = known {
        return Ok(program);
    }
    let flag = |bit: i64| flags & (1 << bit) != 0;
    let state = State {
        expression: pattern.into(),
        flags: [flag(0), flag(1), flag(2), flag(3), flag(4)],
        prepared: RefCell::new(None),
    };
    let prepared = state.prepare();
    let Some(program) = &prepared.program else {
        return Err(if prepared.status == 2 { Refusal::PatternLimit } else { Refusal::Pattern });
    };
    let found = Literal { place, flags, pattern: pattern.into(), program: Rc::clone(program) };
    LITERAL_PROGRAMS.with_borrow_mut(|programs| programs[slot] = Some(found));
    Ok(Rc::clone(program))
}

/// The pieces of a literal's replacement as the compiler writes it: `$$` is a dollar, `$N;` the group N.
fn replacement_pieces(template: &str) -> Option<Vec<Result<String, usize>>> {
    let mut pieces = Vec::new();
    let mut parts = template.split('$');
    let mut plain = parts.next()?.to_string();
    while let Some(part) = parts.next() {
        if part.is_empty() {
            plain.push('$');
            plain.push_str(parts.next()?);
            continue;
        }
        let (number, rest) = part.split_once(';')?;
        if !plain.is_empty() {
            pieces.push(Ok(std::mem::take(&mut plain)));
        }
        pieces.push(Err(number.parse().ok()?));
        plain = rest.to_string();
    }
    if !plain.is_empty() {
        pieces.push(Ok(plain));
    }
    Some(pieces)
}

/// `text` with the first match of `program`, or with every one, replaced; `None` when nothing matches.
fn literal_replaced(program: &Program, text: &str, pieces: &[Result<String, usize>], every: bool) -> Option<String> {
    let bytes = text.as_bytes();
    let mut slots = Vec::new();
    let mut out: Option<String> = None;
    let (mut kept, mut from) = (0, 0);
    while from <= bytes.len() {
        let Some((start, end)) = program.machine.search(&program.rules, bytes, from, Place::Anywhere, Some(&mut slots)) else { break };
        let out = out.get_or_insert_with(|| String::with_capacity(text.len()));
        out.push_str(&text[kept..start]);
        for piece in pieces {
            match piece {
                Ok(plain) => out.push_str(plain),
                Err(0) => out.push_str(&text[start..end]),
                Err(group) => {
                    let (first, last) = (slots[group * 2 - 2], slots[group * 2 - 1]);
                    if first != UNSET && last != UNSET {
                        out.push_str(&text[first..last]);
                    }
                }
            }
        }
        kept = end;
        if !every {
            break;
        }
        // After an empty match the search goes on one character later.
        from = if start < end { end } else { end + text[end..].chars().next().map_or(1, char::len_utf8) };
    }
    out.map(|mut out| {
        out.push_str(&text[kept..]);
        out
    })
}

/// A parsed replacement template: (failed, error offset, literal/group tokens).
type PreparedTemplate = Rc<(i64, i64, Vec<String>)>;

/// Why a query has no answer.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Refusal {
    Pattern,
    PatternLimit,
    Range,
}

/// The room of one search, kept for the next: the bounds of the groups, then those of the whole match in bytes and in
/// scalars.
#[derive(Debug, Default)]
pub(crate) struct Room {
    slots: Vec<usize>,
    bytes: Vec<i64>,
    scalars: Vec<i64>,
}

/// Why a cell does not answer a native by itself.
pub(crate) enum Unread {
    /// The cell was never assigned.
    Unassigned,
    Refused(Refusal),
    NoMatch,
    MissingGroup,
    UnmatchedGroup,
    /// The answer takes the names of the groups, which the host has.
    Names,
}

/// Whether [`read`] serves `native`.
#[inline]
pub(crate) fn reads(native: Native) -> bool {
    matches!(
        native,
        Native::RegexRegexQueryFound
            | Native::RegexRegexQueryMatch
            | Native::RegexRegexQueryGroup
            | Native::RegexRegexQueryText
            | Native::RegexRegexMatchCaptureCount
            | Native::RegexRegexMatchCaptureName
            | Native::RegexRegexMatchCaptureIndex
            | Native::RegexRegexMatchCaptureStart
            | Native::RegexRegexMatchCaptureEnd
            | Native::RegexRegexMatchCaptureText
    )
}

/// What `native` reads out of a query or a match (#1561): no host, no search. `index` is the group it asks for, and
/// `origin` the text of the search.
pub(crate) fn read(
    heap: &mut crate::heap::Heap,
    native: Native,
    cell: Word,
    index: Option<i64>,
    origin: Option<Word>,
) -> Result<(Word, Repr), Unread> {
    let found = cell::outcome(heap, cell).ok_or(Unread::Unassigned)?.map_err(Unread::Refused)?;
    if native == Native::RegexRegexQueryFound {
        return Ok((u64::from(found.is_some()), Repr::Raw));
    }
    let index = index.and_then(|index| usize::try_from(index).ok()).ok_or(Unread::MissingGroup);
    if native == Native::RegexRegexQueryGroup {
        let index = index?;
        let bounds = found.and_then(|found| found.bytes(heap, index));
        return Ok((u64::from(bounds.is_some_and(|bounds| bounds.0 >= 0)), Repr::Raw));
    }
    let found = found.ok_or(Unread::NoMatch)?;
    match native {
        Native::RegexRegexQueryMatch => return Ok((cell, Repr::Ref)),
        Native::RegexRegexMatchCaptureCount => return Ok((heap.int(found.groups() as i64), Repr::Int)),
        Native::RegexRegexMatchCaptureIndex => return Err(Unread::Names),
        _ => {}
    }
    let index = index?;
    let bounds = found.scalars(heap, index).ok_or(Unread::MissingGroup)?;
    match native {
        Native::RegexRegexMatchCaptureStart => Ok((heap.int(bounds.0), Repr::Int)),
        Native::RegexRegexMatchCaptureEnd => Ok((heap.int(bounds.1), Repr::Int)),
        Native::RegexRegexMatchCaptureName if index == 0 || !found.named() => Ok((heap.allocate_text(""), Repr::Ref)),
        Native::RegexRegexMatchCaptureName => Err(Unread::Names),
        _ => {
            let origin = origin.ok_or(Unread::UnmatchedGroup)?;
            let (start, end) = found.bytes(heap, index).ok_or(Unread::MissingGroup)?;
            let part = usize::try_from(start).ok().zip(usize::try_from(end).ok());
            // Another text than that of the search has other bytes there.
            let part = part.filter(|(start, end)| heap.text(origin).get(*start..*end).is_some());
            let (start, end) = part.ok_or(Unread::UnmatchedGroup)?;
            Ok((heap.substring(origin, start, end), Repr::Ref))
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Replacement {
    template: String,
    /// The parsed template, computed once; readers share it (#464).
    prepared: RefCell<Option<PreparedTemplate>>,
}

#[derive(Debug, Default)]
pub(crate) struct Substitution {
    stored: RefCell<Option<(String, BigInt)>>,
}

fn invalid_input(native: Native, message: &str) -> ProviderError {
    failure(DOMAIN, "invalid_input", native, message)
}

fn refused(native: Native, refusal: Refusal) -> ProviderError {
    match refusal {
        Refusal::Pattern => invalid_input(native, "Invalid regex pattern"),
        Refusal::PatternLimit => failure(DOMAIN, "resource_exhausted", native, "Regex resource limit exceeded"),
        Refusal::Range => failure(DOMAIN, "unexpected", native, "Regex provider failed"),
    }
}

/// The slot of a word the engine already holds: a cell, or an answer of [`read`].
fn query(cell: Word) -> Slot {
    Slot { bits: cell, tag: OBJECT }
}

/// The part of a text a search takes for the whole text, and the place in it the search begins at, in scalars.
struct Window {
    start: usize,
    end: usize,
    from: usize,
}

fn prepare_replacement(state: &Replacement) -> PreparedTemplate {
    if let Some(prepared) = state.prepared.borrow().as_ref() {
        return Rc::clone(prepared);
    }
    let source: Vec<char> = state.template.chars().collect();
    let mut tokens = Vec::new();
    let mut literal = String::new();
    let mut index = 0;
    let result = 'parse: {
        while index < source.len() {
            if source[index] != '$' {
                literal.push(source[index]);
                index += 1;
                continue;
            }
            let offset = index as i64;
            index += 1;
            if index >= source.len() {
                break 'parse (1, offset, Vec::new());
            }
            if source[index] == '$' {
                literal.push('$');
                index += 1;
                continue;
            }
            if !literal.is_empty() {
                tokens.push("literal".to_string());
                tokens.push(std::mem::take(&mut literal));
            }
            if source[index].is_ascii_digit() {
                let mut digits = String::new();
                while index < source.len() && source[index].is_ascii_digit() {
                    digits.push(source[index]);
                    index += 1;
                }
                tokens.push("index".into());
                tokens.push(digits);
                continue;
            }
            if source[index] == '{' {
                index += 1;
                let mut name = String::new();
                while index < source.len() && source[index] != '}' {
                    name.push(source[index]);
                    index += 1;
                }
                if index >= source.len() || !identifier(&name) {
                    break 'parse (1, offset, Vec::new());
                }
                index += 1;
                tokens.push("name".into());
                tokens.push(name);
                continue;
            }
            break 'parse (1, offset, Vec::new());
        }
        if !literal.is_empty() {
            tokens.push("literal".into());
            tokens.push(literal);
        }
        (0, -1, tokens)
    };
    let result = Rc::new(result);
    *state.prepared.borrow_mut() = Some(Rc::clone(&result));
    result
}

fn escape(origin: &str) -> String {
    let mut escaped = String::new();
    for c in origin.chars() {
        match c {
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '\u{0c}' | '\u{0b}' => escaped.push_str(&format!("\\x{{{:x}}}", u32::from(c))),
            c if "\\.^$|()[]{}?*+ #".contains(c) => {
                escaped.push('\\');
                escaped.push(c);
            }
            c => escaped.push(c),
        }
    }
    escaped
}

#[derive(Debug, Clone)]
pub(crate) enum RegexHandle {
    Pattern(Rc<State>),
    Replacement(Rc<Replacement>),
    Substitution(Rc<Substitution>),
}
pub(crate) fn handles(native: Native) -> bool {
    native.symbol().starts_with("runtime/regex@1::")
}
impl Heap {
    /// The query for the first match of `pattern` at `place` in a `window` of `origin`.
    fn regex_find(&mut self, pattern: Slot, origin: Slot, window: Option<Window>, place: Place) -> Result<Slot, ProviderError> {
        let RegexHandle::Pattern(state) = self.regex(pattern)? else {
            return Err(Error("wrong native regex handle kind".into()).into());
        };
        let prepared = state.prepare();
        let names = Origin {
            pattern: self.handle_object(pattern.bits),
            flags: 0,
            named: prepared.program.as_ref().is_some_and(|program| !program.group_names.is_empty()),
        };
        self.text(origin)?;
        let heap = self.core_mut();
        let Some(program) = &prepared.program else {
            let refusal = if prepared.status == 2 { Refusal::PatternLimit } else { Refusal::Pattern };
            return Ok(query(cell::allocate(heap, names, Err(refusal))));
        };
        let length = heap.char_count(origin.bits);
        let Some(window) = window.filter(|it| it.start <= it.from && it.from <= it.end && it.end <= length) else {
            return Ok(query(cell::allocate(heap, names, Err(Refusal::Range))));
        };
        let end = heap.char_offset(origin.bits, window.end);
        let start = heap.char_offset(origin.bits, window.start);
        let from = heap.char_offset(origin.bits, window.from);
        Ok(self.regex_search(program, names, origin, (start, end, from), window.from, place))
    }
    /// The same over bytes: the part `start..end` of the text and the place `from` in it, which is scalar `scalars`.
    fn regex_search(
        &mut self,
        program: &Program,
        names: Origin,
        origin: Slot,
        (start, end, from): (usize, usize, usize),
        scalars: usize,
        place: Place,
    ) -> Slot {
        let mut room = std::mem::take(&mut self.regex_room);
        let heap = self.core_mut();
        let text = &heap.text(origin.bits).as_bytes()[start..end];
        let found = program.machine.search(&program.rules, text, from - start, place, Some(&mut room.slots));
        let found = found.map(|whole| {
            // A group took part when it has both bounds.
            let groups = room.slots.as_chunks().0.iter().map(|&[first, last]| (first, last));
            let bounds = std::iter::once(whole).chain(groups);
            let set = |(first, last): (usize, usize)| first != UNSET && last != UNSET;
            room.bytes.clear();
            for each in bounds.clone() {
                let placed = |at: usize| (start + at) as i64;
                room.bytes.extend(if set(each) { [placed(each.0), placed(each.1)] } else { [-1, -1] });
            }
            room.scalars.clear();
            if !heap.is_ascii_text(origin.bits) {
                let count = |part: &[u8]| part.iter().filter(|byte| **byte & 0xc0 != 0x80).count();
                let first = scalars + count(&text[from - start..whole.0]);
                let placed = |at: usize| (first + count(&text[whole.0..at])) as i64;
                for each in bounds {
                    room.scalars.extend(if set(each) { [placed(each.0), placed(each.1)] } else { [-1, -1] });
                }
            }
            cell::Bounds { bytes: &room.bytes, scalars: &room.scalars }
        });
        let cell = cell::allocate(heap, names, Ok(found));
        self.regex_room = room;
        query(cell)
    }
    /// The program of a literal's pattern and flags.
    fn regex_literal(&self, native: Native, pattern: Slot, flags: Slot) -> Result<Rc<Program>, ProviderError> {
        let flags = self.int64(flags)?.ok_or_else(|| invalid_input(native, "Unknown regex flag"))?;
        literal_program(pattern.bits, self.text(pattern)?, flags).map_err(|refusal| refused(native, refusal))
    }
    /// The pattern of a match, for the names of its groups.
    fn regex_names(&self, native: Native, cell: Word) -> Result<Rc<Program>, ProviderError> {
        let heap = self.core();
        let Some(Ok(Some(found))) = cell::outcome(heap, cell) else {
            return Err(Error("expected a regex match".into()).into());
        };
        let names = found.origin(heap);
        if crate::heap::kind(heap.header_of(names.pattern)) == crate::heap::STRING {
            return literal_program(names.pattern, heap.text(names.pattern), names.flags).map_err(|refusal| refused(native, refusal));
        }
        match self.regex(Slot { bits: heap.field(names.pattern, 0), tag: HANDLE })? {
            RegexHandle::Pattern(state) => state.prepare().program.clone().ok_or_else(|| refused(native, Refusal::Pattern)),
            _ => Err(Error("wrong native regex handle kind".into()).into()),
        }
    }
    /// The natives of a query and of a match, with their failures and the names of groups; [`read`] does the rest.
    fn regex_read(&mut self, native: Native, args: &[Slot]) -> Result<Slot, ProviderError> {
        let named = native == Native::RegexRegexMatchCaptureIndex;
        let index = match args.get(1) {
            Some(index) if !named => self.int64(*index)?,
            _ => None,
        };
        let failed = |code: &str, text: &str| failure(DOMAIN, code, native, text);
        match read(self.core_mut(), native, args[0].bits, index, args.get(2).map(|origin| origin.bits)) {
            Ok((word, _)) => Ok(query(word)),
            Err(Unread::Unassigned) => Err(Error("expected native regex handle".into()).into()),
            Err(Unread::Refused(refusal)) => Err(refused(native, refusal)),
            Err(Unread::NoMatch) if native == Native::RegexRegexQueryMatch => Err(failed("not_found", "No regex match")),
            Err(Unread::NoMatch | Unread::UnmatchedGroup) => Err(failed("not_found", "Unmatched regex capture")),
            Err(Unread::MissingGroup) if native == Native::RegexRegexQueryText && index.is_some_and(|index| index >= 0) => {
                Err(failed("not_found", "Unmatched regex capture"))
            }
            Err(Unread::MissingGroup) => Err(invalid_input(native, "Missing regex capture")),
            Err(Unread::Names) => {
                let program = self.regex_names(native, args[0].bits)?;
                if named {
                    let index = program.group_names.get(self.text(args[1])?).map_or(-1, |index| *index as i64);
                    return Ok(Slot::small(index));
                }
                let index = index.and_then(|index| usize::try_from(index).ok());
                let name = program.group_names.iter().find(|(_, at)| Some(**at) == index);
                Ok(self.allocate_text(name.map_or("", |(name, _)| name.as_str()).into())?)
            }
        }
    }
    /// A scalar offset of a program: `None` for one no text can have.
    fn regex_offset(&self, value: Slot) -> Result<Option<usize>, Error> {
        Ok(self.int64(value)?.and_then(|offset| usize::try_from(offset).ok()))
    }
    fn regex(&self, value: Slot) -> Result<RegexHandle, Error> {
        if value.kind() != HANDLE {
            return Err(Error("expected native regex handle".into()));
        }
        match self.handles.get(value.bits)? {
            Handle::Regex(state) => Ok(state.clone()),
            _ => Err(Error("expected native regex handle".into())),
        }
    }
    fn regex_new(&mut self, state: RegexHandle) -> Result<Slot, Error> {
        Ok(Slot {
            tag: HANDLE,
            bits: self.handles.allocate(Handle::Regex(state))?,
        })
    }
    fn regex_int(&self, value: Slot) -> Result<BigInt, Error> {
        Ok(self.bigint(value)?.into_owned())
    }
    fn regex_map(
        &mut self,
        entries: impl IntoIterator<Item = (String, i64)>,
    ) -> Result<Slot, Error> {
        let entries = entries
            .into_iter()
            .map(|(k, v)| Ok((self.allocate_text(k)?, Slot::small(v))))
            .collect::<Result<Vec<_>, Error>>()?;
        self.map_new(entries.into_iter())
    }
    pub(crate) fn native_regex(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        match self.regex_invoke(native, args) {
            Ok(value) => Ok(Outcome::Value(value)),
            Err(ProviderError::Engine(error)) => Err(error),
            Err(ProviderError::Native(failure)) => {
                let payload = self.native_failure_new(failure)?;
                self.failure_new(crate::host::FailureKind::Native(payload))
                    .map(Outcome::Failure)
            }
        }
    }
    fn regex_invoke(&mut self, native: Native, args: &[Slot]) -> Result<Slot, ProviderError> {
        let invalid = |text| invalid_input(native, text);
        let kind = || Error("wrong native regex handle kind".into());
        match native {
            Native::RegexRegexStateCreate => {
                let mut flags = [false; 5];
                for code in self.elements(args[1])? {
                    let index = self
                        .int64(code)?
                        .filter(|n| (0..=4).contains(n))
                        .ok_or_else(|| invalid("Unknown regex flag"))?;
                    flags[index as usize] = true;
                }
                let state = State {
                    expression: self.text(args[0])?.into(),
                    flags,
                    prepared: RefCell::new(None),
                };
                Ok(self.regex_new(RegexHandle::Pattern(Rc::new(state)))?)
            }
            Native::RegexRegexStatePrepare | Native::RegexRegexStateValid | Native::RegexRegexStateGroupCount | Native::RegexRegexStateGroupNames => {
                let RegexHandle::Pattern(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let prepared = state.prepare();
                if native == Native::RegexRegexStateValid {
                    return Ok(Slot::boolean(prepared.status == 0));
                }
                if native == Native::RegexRegexStatePrepare {
                    return Ok(self.regex_map(
                        [
                            ("status", prepared.status),
                            ("offset", prepared.offset),
                            ("kind", prepared.kind),
                            ("limit", prepared.limit),
                            ("length", prepared.length),
                        ]
                        .map(|(k, v)| (k.into(), v)),
                    )?);
                }
                let Some(program) = prepared.program.as_ref().filter(|_| prepared.status == 0)
                else {
                    return Err(invalid("Regex pattern is not valid"));
                };
                if native == Native::RegexRegexStateGroupCount {
                    Ok(Slot::small(program.capture_count as i64))
                } else {
                    Ok(self.regex_map(
                        program
                            .group_names
                            .iter()
                            .map(|(k, v)| (k.clone(), *v as i64)),
                    )?)
                }
            }
            Native::RegexRegexStateTest => {
                let RegexHandle::Pattern(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let prepared = state.prepare();
                let Some(program) = &prepared.program else {
                    let refusal = if prepared.status == 2 { Refusal::PatternLimit } else { Refusal::Pattern };
                    return Err(refused(native, refusal));
                };
                let text = self.text(args[1])?.as_bytes();
                let found = program.machine.search(&program.rules, text, 0, Place::Anywhere, None);
                Ok(Slot::boolean(found.is_some()))
            }
            Native::RegexRegexLiteralTest => {
                let program = self.regex_literal(native, args[0], args[1])?;
                let text = self.text(args[2])?.as_bytes();
                let found = program.machine.search(&program.rules, text, 0, Place::Anywhere, None);
                Ok(Slot::boolean(found.is_some()))
            }
            Native::RegexRegexLiteralQuery => {
                let program = self.regex_literal(native, args[0], args[1])?;
                let length = self.text(args[2])?.len();
                let flags = self.int64(args[1])?.unwrap_or(0);
                let names = Origin { pattern: args[0].bits, flags, named: !program.group_names.is_empty() };
                Ok(self.regex_search(&program, names, args[2], (0, length, 0), 0, Place::Anywhere))
            }
            Native::RegexRegexLiteralReplaced => {
                let program = self.regex_literal(native, args[0], args[1])?;
                let pieces = replacement_pieces(self.text(args[2])?)
                    .filter(|pieces| pieces.iter().all(|piece| !matches!(piece, Err(group) if *group > program.capture_count)))
                    .ok_or_else(|| invalid("Invalid regex replacement"))?;
                let every = args[3].bits != 0;
                match literal_replaced(&program, self.text(args[4])?, &pieces, every) {
                    Some(text) => Ok(self.allocate_text(text)?),
                    None => Ok(args[4]),
                }
            }
            // A query takes its range for the whole text; `regex_query_continue` goes on in it from a position.
            Native::RegexRegexQueryCreate | Native::RegexRegexQueryContinue => {
                let (place, from) = if native == Native::RegexRegexQueryContinue {
                    (Place::Anywhere, args[4])
                } else {
                    let place = match self.int64(args[4])? {
                        Some(0) => Place::Anywhere,
                        Some(1) => Place::Prefix,
                        Some(2) => Place::Entire,
                        _ => return Err(invalid("Unknown regex query mode")),
                    };
                    (place, args[2])
                };
                let window = match (self.regex_offset(args[2])?, self.regex_offset(args[3])?, self.regex_offset(from)?) {
                    (Some(start), Some(end), Some(from)) => Some(Window { start, end, from }),
                    _ => None,
                };
                self.regex_find(args[0], args[1], window, place)
            }
            _ if reads(native) => self.regex_read(native, args),
            Native::RegexRegexReplacementState => {
                let template = self.text(args[0])?.into();
                Ok(
                    self.regex_new(RegexHandle::Replacement(Rc::new(Replacement {
                        template,
                        prepared: RefCell::new(None),
                    })))?,
                )
            }
            Native::RegexRegexReplacementPrepare | Native::RegexRegexReplacementTokens => {
                let RegexHandle::Replacement(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let prepared = prepare_replacement(&state);
                let (status, offset, tokens) = (prepared.0, prepared.1, &prepared.2);
                if native == Native::RegexRegexReplacementPrepare {
                    return Ok(
                        self.regex_map([("status".into(), status), ("offset".into(), offset)])?
                    );
                }
                if status != 0 {
                    return Err(invalid("Invalid regex replacement"));
                }
                // Only the strings that cross into the program are copied.
                let values = tokens
                    .iter()
                    .map(|s| self.allocate_text(s.clone()))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(self.allocate_array(values)?)
            }
            Native::RegexRegexEscape => Ok(self.allocate_text(escape(self.text(args[0])?))?),
            Native::RegexRegexSubstitutionState => {
                Ok(self.regex_new(RegexHandle::Substitution(Rc::new(Substitution::default())))?)
            }
            Native::RegexRegexSubstitutionReady
            | Native::RegexRegexSubstitutionStore
            | Native::RegexRegexSubstitutionString
            | Native::RegexRegexSubstitutionAmount => {
                let RegexHandle::Substitution(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                if native == Native::RegexRegexSubstitutionReady {
                    return Ok(Slot::boolean(state.stored.borrow().is_some()));
                }
                if native == Native::RegexRegexSubstitutionStore {
                    *state.stored.borrow_mut() =
                        Some((self.text(args[1])?.into(), self.regex_int(args[2])?));
                    return Ok(Slot::boolean(true));
                }
                let stored = state.stored.borrow();
                let Some((text, amount)) = stored.as_ref() else {
                    return Err(invalid("Regex substitution is not ready"));
                };
                if native == Native::RegexRegexSubstitutionString {
                    Ok(self.allocate_text(text.clone())?)
                } else {
                    Ok(self.allocate(amount.clone())?)
                }
            }
            _ => Err(Error("invalid regex provider".into()).into()),
        }
    }
}

#[cfg(test)]
mod tests {
    /// #463: a visited mark lasts one generation, and the generation after the last one starts clean.
    #[test]
    fn visited_marks_clear_with_each_generation() {
        let mut seen = super::Visited::new(3);
        assert!(seen.first_visit(1));
        assert!(!seen.first_visit(1));
        seen.next_generation();
        assert!(seen.first_visit(1));
        seen.generation = u32::MAX;
        assert!(seen.first_visit(2));
        seen.next_generation();
        assert!(seen.first_visit(2), "wrapping clears the marks");
    }

    use super::*;
    use okkama_runtime_core::regex_dialect::literal;

    /// #1220: what `prepare` records of a property class's failure: an unknown name is kind 0 with the name's offset
    /// and length; a malformed one (`^` negation, no name, no `}`) is plain syntax, kind -1; a known one compiles.
    #[test]
    fn a_property_class_failure_names_the_property() {
        let record = |pattern: &str| {
            let state = State { expression: pattern.into(), flags: [false; 5], prepared: RefCell::new(None) };
            let prepared = state.prepare();
            (prepared.status, prepared.offset, prepared.kind, prepared.length)
        };
        assert_eq!(record("\\p{L}+"), (0, -1, -1, 0));
        assert_eq!(record("[a\\P{Lu}]"), (0, -1, -1, 0));
        assert_eq!(record("x\\p{Foo bar}"), (1, 4, 0, 7));
        assert_eq!(record("[\\pX]"), (1, 3, 0, 1));
        assert_eq!(record("\\p{^L}"), (1, 3, -1, 0));
        assert_eq!(record("\\p{L"), (1, 4, -1, 0));
        assert_eq!(record("\\q"), (1, 1, -1, 0));
        assert_eq!(record("(a"), (1, 2, -1, 0));
        assert_eq!(record(&"a".repeat(4097)), (2, -1, 0, 0));
    }

    /// #1220: a property class matches its set, alone, in a class and negated; ignore_case leaves the set as it is
    /// (a case-folded literal beside it still folds) and ascii cuts it to ASCII, so its negation takes the rest.
    #[test]
    fn unicode_property_classes_match_their_sets_under_every_flag() {
        let cases = [
            ("\\p{L}+", "\u{395}\u{3bb}\u{3bb}\u{3ac}\u{3b4}\u{3b1}", false, false, true),
            ("\\p{L}+", "Ab1", false, false, false),
            ("\\pL\\pN", "\u{4e2d}\u{2163}", false, false, true),
            ("[\\p{Lu}\\p{Nd}_]+", "A\u{411}_\u{663}9", false, false, true),
            ("[\\p{Lu}\\p{Nd}_]+", "Ab", false, false, false),
            ("\\P{Script=Latin}+", "\u{391}\u{411}1 ", false, false, true),
            ("\\P{Script=Latin}", "a", false, false, false),
            ("\\p{sc=Greek}+", "\u{3b1}\u{1f00}", false, false, true),
            ("\\p{scx=Hira}\\p{scx=Kana}", "\u{30fc}\u{30fc}", false, false, true),
            ("\\p{sc=Hira}", "\u{30fc}", false, false, false),
            ("\\p{Emoji}+", "\u{1f600}#", false, false, true),
            ("\\p{White_Space}", "\u{2028}", false, false, true),
            ("[^\\p{L}]", "1", false, false, true),
            ("[^\\p{L}]", "a", false, false, false),
            ("[^\\P{L}]", "a", false, false, true),
            ("[^\\P{L}]", "1", false, false, false),
            // ignore_case does not widen the set.
            ("\\p{Lu}", "A", false, true, true),
            ("\\p{Lu}", "a", false, true, false),
            ("\\p{Uppercase}", "\u{2170}", false, true, false),
            ("\\p{Lowercase}", "\u{212a}", false, true, false),
            ("\\P{Lu}", "A", false, true, false),
            ("\\P{Lu}", "a", false, true, true),
            ("[\\p{Lu}x]", "X", false, true, true),
            ("[\\p{Lu}x]", "b", false, true, false),
            ("(?:\\p{sc=Greek}|k)+", "\u{3a3}K\u{212a}", false, true, true),
            // ascii cuts it to ASCII.
            ("\\p{L}", "e", true, false, true),
            ("\\p{L}", "\u{e9}", true, false, false),
            ("\\P{L}", "\u{e9}", true, false, true),
            ("\\P{L}", "e", true, false, false),
            ("[^\\p{L}]", "\u{e9}", true, false, true),
            ("\\p{sc=Greek}", "\u{3b1}", true, false, false),
            ("\\p{White_Space}", "\u{a0}", true, false, false),
            ("\\p{White_Space}", "\t", true, false, true),
            ("\\p{Emoji}", "#", true, false, true),
            ("\\p{Emoji}", "\u{1f600}", true, false, false),
            ("\\p{Lu}", "a", true, true, false),
            ("\\p{Lu}", "A", true, true, true),
        ];
        for (pattern, input, ascii, ignore_case, found) in cases {
            let program = regex_program(pattern, ascii, ignore_case);
            let end = input.chars().count();
            let expected = if found { vec![(0, end as i64)] } else { Vec::new() };
            assert_eq!(
                regex_spans(&program, input, 0, end, 2),
                expected,
                "{pattern:?}, {input:?}, ascii={ascii}, ignore_case={ignore_case}"
            );
        }
    }

    fn regex_program(pattern: &str, ascii: bool, ignore_case: bool) -> Program {
        compile_pattern(pattern, &[ascii, ignore_case, false, false, false])
            .unwrap_or_else(|_| panic!("invalid test pattern: {pattern}"))
    }

    fn sorted_candidates(candidates: impl IntoIterator<Item = u32>) -> Vec<u32> {
        let mut points: Vec<_> = candidates.into_iter().collect();
        points.sort_unstable();
        points.dedup();
        points
    }

    #[test]
    fn regex_candidates_characterisation() {
        let cases = [
            ('A', "Aa"),
            ('a', "Aa"),
            ('7', "7"),
            ('ß', "ßẞ"),
            ('ẞ', "ßẞ"),
            ('İ', "İ"),
            ('ı', "ı"),
            ('Σ', "Σςσ"),
            ('σ', "Σςσ"),
            ('ς', "Σςσ"),
            ('K', "KkK"),
            ('Å', "ÅåÅ"),
            ('ﬀ', "ﬀ"),
            ('ŉ', "ŉ"),
            ('ά', "Άά"),
            ('ΐ', "ΐΐ"),
            ('𐐀', "𐐀𐐨"),
            ('𐐨', "𐐀𐐨"),
        ];
        for ascii in [false, true] {
            for ignore_case in [false, true] {
                let program = regex_program("", ascii, ignore_case);
                for (point, unicode) in cases {
                    let expected = if !ignore_case || (ascii && !point.is_ascii_alphabetic()) {
                        vec![point as u32]
                    } else if ascii {
                        vec!['A' as u32, 'a' as u32]
                    } else {
                        sorted_candidates(unicode.chars().map(u32::from))
                    };
                    assert_eq!(
                        sorted_candidates(program.rules.candidates(point as u32)),
                        expected,
                        "{point:?}, ascii={ascii}, ignore_case={ignore_case}"
                    );
                }
            }
        }
    }

    fn regex_fold_points() -> &'static [(char, u32)] {
        static POINTS: std::sync::OnceLock<Vec<(char, u32)>> = std::sync::OnceLock::new();
        POINTS.get_or_init(|| {
            let mut points: Vec<_> = (0..=0x10ffff)
                .filter_map(char::from_u32)
                .map(|c| (fold_key(c), c as u32))
                .collect();
            points.sort_unstable();
            points
        })
    }

    #[test]
    fn regex_candidates_exhaustive() {
        let program = regex_program("", false, true);
        for class in regex_fold_points().chunk_by(|a, b| a.0 == b.0) {
            let expected: Vec<_> = class.iter().map(|&(_, point)| point).collect();
            assert!(expected.len() <= 4, "class exceeds storage: {expected:x?}");
            for &point in &expected {
                assert_eq!(
                    sorted_candidates(program.rules.candidates(point)),
                    expected,
                    "U+{point:04X}"
                );
            }
        }
    }

    #[test]
    fn regex_candidates_class_bound() {
        let largest = regex_fold_points()
            .chunk_by(|a, b| a.0 == b.0)
            .map(<[_]>::len)
            .max();
        assert_eq!(largest, Some(4));
        assert!(SIMPLE_FOLD_EXTRAS.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn regex_fold_key_simple_folding_reference() {
        // fancy-regex uses CaseFolding.txt C/S classes, independently of our key (#550).
        // Its Unicode version may lag Rust; compare characters it knows.
        let assigned = fancy_regex::Regex::new(r"\p{Assigned}").unwrap();
        let mut classes: BTreeMap<char, Vec<u32>> = BTreeMap::new();
        let mut corpus = String::new();
        for c in (0..=0x10ffff).filter_map(char::from_u32) {
            if c.to_lowercase().eq(std::iter::once(c))
                && c.to_uppercase().eq(std::iter::once(c))
                && fold_key(c) == c
            {
                continue;
            }
            let mut encoded = [0; 4];
            if assigned.is_match(c.encode_utf8(&mut encoded)).unwrap() {
                corpus.push(c);
                classes.entry(fold_key(c)).or_default().push(c as u32);
            }
        }
        assert!(corpus.chars().count() > 2800);
        for expected in classes.values() {
            let reference =
                fancy_regex::Regex::new(&format!(r"(?i:\x{{{:X}}})", expected[0])).unwrap();
            let actual: Vec<_> = reference
                .find_iter(&corpus)
                .map(|found| found.unwrap().as_str().chars().next().unwrap() as u32)
                .collect();
            assert_eq!(actual, *expected, "reference class for U+{:04X}", expected[0]);
        }
    }

    #[test]
    fn regex_candidates_specific_classes() {
        let program = regex_program("", false, true);
        for class in [
            "KkK",
            "ÅåÅ",
            "ΩωΩ",
            "Ssſ",
            "Σσς",
            "Θθϑϴ",
            "ßẞ",
            "\u{345}Ιι\u{1fbe}",
            "µμΜ",
            "\u{13a0}\u{ab70}",
            "\u{10d0}\u{1c90}",
            "ı",
            "İ",
            "iI",
            "\u{390}\u{1fd3}",
            "\u{3b0}\u{1fe3}",
            "\u{fb05}\u{fb06}",
            "Ǆǅǆ",
            "\u{1f80}\u{1f88}",
            "\u{422}\u{442}\u{1c84}\u{1c85}",
        ] {
            let expected = sorted_candidates(class.chars().map(u32::from));
            for c in class.chars() {
                assert_eq!(
                    sorted_candidates(program.rules.candidates(c as u32)),
                    expected,
                    "U+{:04X}",
                    c as u32
                );
            }
        }
    }

    #[test]
    fn regex_candidates_invalid_scalars() {
        for ascii in [false, true] {
            for ignore_case in [false, true] {
                let program = regex_program("", ascii, ignore_case);
                for point in [0xd800, 0xdfff, 0x110000, u32::MAX] {
                    assert_eq!(sorted_candidates(program.rules.candidates(point)), vec![point]);
                    assert!(program.rules.matches_character(&literal(point), point));
                    assert!(!program.rules.matches_character(&literal('A' as u32), point));
                }
            }
        }
    }

    /// The scalar spans of the first match of `start..end`: mode 0 anywhere, 1 at the start, 2 the whole range.
    fn regex_spans(program: &Program, input: &str, start: usize, end: usize, mode: usize) -> Vec<(i64, i64)> {
        let byte = |index: usize| input.char_indices().map(|(at, _)| at).chain([input.len()]).nth(index).expect("in the text");
        let part = &input[byte(start)..byte(end)];
        let place = [Place::Anywhere, Place::Prefix, Place::Entire][mode];
        let mut slots = Vec::new();
        let Some(whole) = program.machine.search(&program.rules, part.as_bytes(), 0, place, Some(&mut slots)) else {
            return Vec::new();
        };
        let scalar = |at: usize| if at == UNSET { -1 } else { (start + part[..at].chars().count()) as i64 };
        std::iter::once(whole)
            .chain(slots.as_chunks().0.iter().map(|&[start, end]| (start, end)))
            .map(|(first, last)| (scalar(first), scalar(last)))
            .collect()
    }

    #[test]
    fn regex_case_matching() {
        let cases = [
            ("a", "A", false, true, true),
            ("a", "A", true, true, true),
            ("a", "A", false, false, false),
            ("Σ", "ς", false, true, true),
            ("ς", "Σ", false, true, true),
            ("Σ", "ς", true, true, false),
            ("Σ", "ς", false, false, false),
            ("ß", "ẞ", false, true, true),
            ("ẞ", "ß", false, true, true),
            ("SS", "ß", false, true, false),
            ("i", "İ", false, true, false),
            ("I", "ı", false, true, false),
            ("i", "ı", false, true, false),
            ("K", "K", false, true, true),
            ("K", "K", true, true, false),
            ("K", "K", false, false, false),
            ("k", "K", false, true, true),
            ("K", "K", false, true, true),
            ("K", "k", false, true, true),
            ("Å", "Å", false, true, true),
            ("å", "Å", false, true, true),
            ("Å", "Å", false, true, true),
            ("ff", "ﬀ", false, true, false),
            ("F", "ﬀ", false, true, false),
            ("N", "ŉ", false, true, false),
            ("ŉ", "ŉ", false, true, true),
            ("[Σß]", "ς", false, true, true),
            ("[Σß]", "ẞ", false, true, true),
            ("[^Σ]", "ς", false, true, false),
            ("[^Σ]", "ς", true, true, true),
            ("[A-Z]", "K", false, true, true),
            ("[a-z]", "K", false, true, true),
            ("[a-z]", "ſ", false, true, true),
            ("[a-z]", "ſ", true, true, false),
            ("[a-z]", "ſ", false, false, false),
            ("[A-Z]", "ı", false, true, false),
            ("[A-Z]", "ı", true, true, false),
            ("[A-Z]", "İ", false, true, false),
            ("[Α-Ω]", "ς", false, true, true),
            ("[Ά-Ώ]", "ά", false, true, true),
            ("[Ι]", "ΐ", false, true, false),
            ("[𐐀-𐐧]", "𐐨", false, true, true),
            ("[𐐀-𐐧]", "𐐨", true, true, false),
            ("[𐐀-𐐧]", "𐐨", false, false, false),
        ];
        for (pattern, input, ascii, ignore_case, found) in cases {
            let program = regex_program(pattern, ascii, ignore_case);
            let end = input.chars().count();
            let expected = if found { vec![(0, end as i64)] } else { Vec::new() };
            assert_eq!(
                regex_spans(&program, input, 0, end, 2),
                expected,
                "{pattern:?}, {input:?}, ascii={ascii}, ignore_case={ignore_case}"
            );
        }
    }

    #[test]
    fn regex_case_captures_and_offsets() {
        let program = regex_program("(Σ|ΣΣ)([a-z])?(𐐀)", false, true);
        for mode in 0..=2 {
            assert_eq!(
                regex_spans(&program, "🙂ςσK𐐨!", 1, 5, mode),
                vec![(1, 5), (1, 3), (3, 4), (4, 5)]
            );
            assert_eq!(
                regex_spans(&program, "🙂ςσ𐐨!", 1, 4, mode),
                vec![(1, 4), (1, 3), (-1, -1), (3, 4)]
            );
        }
        let program = regex_program("(Σ)|(σ)", false, true);
        assert_eq!(
            regex_spans(&program, "ς", 0, 1, 0),
            vec![(0, 1), (0, 1), (-1, -1)]
        );
        // The first way that matches, not the longest (#1546).
        let program = regex_program("(Σ|ΣΣ)", false, true);
        assert_eq!(
            regex_spans(&program, "🙂ςσ", 0, 3, 0),
            vec![(1, 2), (1, 2)]
        );
        for mode in 1..=2 {
            assert_eq!(regex_spans(&program, "🙂ςσ", 0, 3, mode), vec![]);
        }
    }

    /// What `prepare` records for `pattern` with and without `verbose`: status, offset, kind and limit.
    fn dialect_record(pattern: &str) -> String {
        let one = |verbose: bool| {
            let state = State {
                expression: pattern.to_string(),
                flags: [false, false, false, false, verbose],
                prepared: RefCell::new(None),
            };
            let prepared = state.prepare();
            format!("{} {} {} {}", prepared.status, prepared.offset, prepared.kind, prepared.limit)
        };
        format!("{} ; {}", one(false), one(true))
    }

    /// A pattern of the record: `\n`, `\r`, `\t` and `\\` escaped, everything else as it is.
    fn recorded_pattern(line: &str) -> String {
        let mut out = String::new();
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            out.push(match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('\\') => '\\',
                other => panic!("bad escape {other:?} in {line:?}"),
            });
        }
        out
    }

    /// `native_regex_dialect.txt` was recorded before the dialect's front half moved to okkama-runtime-core (#1221)
    /// over every literal pattern of the regex tests (std/regex, t/, the examples and the Bible, this module's tests)
    /// and the bounds of each limit: status, offset, kind and limit, with and without `verbose`. #1220 rerecorded the property
    /// classes, which compile since.
    #[test]
    fn regex_dialect_matches_its_record() {
        let record = include_str!("native_regex_dialect.txt");
        let mut statuses = std::collections::BTreeSet::new();
        let mut different = Vec::new();
        for line in record.lines() {
            let (expected, pattern) = line.split_once('\t').expect("record\tpattern");
            let now = dialect_record(&recorded_pattern(pattern));
            if now != expected {
                different.push(format!("{now}\t{pattern}"));
            }
            statuses.insert(expected.split(' ').take(4).collect::<Vec<_>>().join(" "));
        }
        assert!(different.is_empty(), "now:\n{}", different.join("\n"));
        assert!(record.lines().count() > 100);
        for limit in ["2 -1 0 4096", "2 -1 1 256", "2 -1 2 1024", "2 -1 3 16384"] {
            assert!(statuses.contains(limit), "the record reaches limit {limit}");
        }
    }
}
