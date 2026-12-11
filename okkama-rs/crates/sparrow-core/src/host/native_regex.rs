//! Regex policy bridge: pinned Unicode, leftmost-longest matching and scalar
//! offsets. Pure parser/NFA state owns Rust data, never VM objects or slots.
use crate::host::*;
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};
// One input preparation and one limit for both engines (#961).
use okkama_runtime_core::native::regex::{MAX_INPUT, input_scalars};
// The dialect's parser, NFA compiler and limits, shared with `okkama check` (#1221).
use okkama_runtime_core::regex_dialect::{CompileFailure, Compiled, Instruction, Matcher, Op, identifier};
use okkama_runtime_abi::{Native, NativeFailure};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
fn failure(domain: &str, code: &str, native: Native, message: &str) -> ProviderError {
    ProviderError::Native(NativeFailure {
        domain: domain.into(),
        code: code.into(),
        operation: native.symbol().into(),
        message: message.into(),
    })
}
const DOMAIN: &str = "core.regex";

#[derive(Debug)]
struct Program {
    instructions: Vec<Instruction>,
    start: usize,
    capture_count: usize,
    group_names: BTreeMap<String, usize>,
    ascii: bool,
    ignore_case: bool,
    multiline: bool,
    dot_all: bool,
}

/// Tagged state: instruction, captures and match start.
struct Tagged {
    index: usize,
    captures: Vec<i64>,
    match_start: usize,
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

impl Program {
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

    /// Epsilon closure in priority order (depth-first traversal).
    #[allow(clippy::too_many_arguments)] // Explicit NFA traversal state; no VM frame or callback.
    fn add_tagged(
        &self,
        states: &mut Vec<Tagged>,
        seen: &mut Visited,
        stack: &mut Vec<(i64, Vec<i64>)>,
        index: i64,
        captures: Vec<i64>,
        match_start: usize,
        position: usize,
        points: &[u32],
    ) {
        stack.clear();
        stack.push((index, captures));
        while let Some((at, tags)) = stack.pop() {
            if at < 0 || !seen.first_visit(at as usize) {
                continue;
            }
            let at = at as usize;
            let instruction = &self.instructions[at];
            match instruction.op {
                Op::Jump => stack.push((instruction.out, tags)),
                Op::Save => {
                    let mut updated = tags;
                    updated[instruction.slot] = position as i64;
                    stack.push((instruction.out, updated));
                }
                Op::Split => {
                    stack.push((instruction.out1, tags.clone()));
                    stack.push((instruction.out, tags));
                }
                Op::AssertStart => {
                    if position == 0 || (self.multiline && points[position - 1] == '\n' as u32) {
                        stack.push((instruction.out, tags));
                    }
                }
                Op::AssertEnd => {
                    if position == points.len()
                        || (self.multiline && points[position] == '\n' as u32)
                    {
                        stack.push((instruction.out, tags));
                    }
                }
                _ => states.push(Tagged {
                    index: at,
                    captures: tags,
                    match_start,
                }),
            }
        }
    }

    fn append_initial(
        &self,
        states: &mut Vec<Tagged>,
        seen: &mut Visited,
        stack: &mut Vec<(i64, Vec<i64>)>,
        position: usize,
        points: &[u32],
    ) {
        let captures = vec![-1; self.capture_count * 2];
        self.add_tagged(
            states,
            seen,
            stack,
            self.start as i64,
            captures,
            position,
            position,
            points,
        );
    }

    fn best_acceptance(
        &self,
        states: &[Tagged],
        position: usize,
        best: Option<Vec<i64>>,
    ) -> Option<Vec<i64>> {
        let mut best = best;
        if let Some(state) = states
            .iter()
            .find(|state| self.instructions[state.index].op == Op::Match)
        {
            let better = match &best {
                None => true,
                Some(best) => {
                    (state.match_start as i64) < best[0]
                        || (state.match_start as i64 == best[0] && position as i64 > best[1])
                }
            };
            if better {
                let mut next = vec![state.match_start as i64, position as i64];
                next.extend(&state.captures);
                best = Some(next);
            }
        }
        best
    }

    fn can_extend(&self, states: &[Tagged], match_start: i64) -> bool {
        states.iter().any(|state| {
            state.match_start as i64 <= match_start
                && self.instructions[state.index].op == Op::Consume
        })
    }

    /// `[start, end, captures…]`, or `None`.
    fn best_from(&self, points: &[u32], minimum_start: usize) -> Option<Vec<i64>> {
        let length = points.len();
        if minimum_start > length {
            return None;
        }
        // #463: one scratch per search, reused for every input position: two state frontiers swapped in turn,
        // visited marks stamped with a generation (cleared in O(1)), one ε-traversal stack.
        let mut states = Vec::new();
        let mut next = Vec::new();
        let mut seen = Visited::new(self.instructions.len());
        let mut stack = Vec::new();
        self.append_initial(&mut states, &mut seen, &mut stack, minimum_start, points);
        let mut best = self.best_acceptance(&states, minimum_start, None);
        if best
            .as_ref()
            .is_some_and(|best| !self.can_extend(&states, best[0]))
        {
            return best;
        }
        for index in minimum_start..length {
            next.clear();
            seen.next_generation();
            for state in &states {
                let instruction = &self.instructions[state.index];
                if instruction.op != Op::Consume
                    || !self.matches_character(
                        instruction.matcher.as_ref().expect("consume matcher"),
                        points[index],
                    )
                {
                    continue;
                }
                self.add_tagged(
                    &mut next,
                    &mut seen,
                    &mut stack,
                    instruction.out,
                    state.captures.clone(),
                    state.match_start,
                    index + 1,
                    points,
                );
            }
            self.append_initial(&mut next, &mut seen, &mut stack, index + 1, points);
            std::mem::swap(&mut states, &mut next);
            best = self.best_acceptance(&states, index + 1, best);
            if best
                .as_ref()
                .is_some_and(|best| !self.can_extend(&states, best[0]))
            {
                return best;
            }
        }
        best
    }

    /// Match in `[start, end)` in first/prefix/entire mode: spans or an empty vector.
    #[cfg(test)]
    fn selected_spans(
        &self,
        input: &str,
        start: &BigInt,
        end: &BigInt,
        mode: i64,
    ) -> Result<Vec<(i64, i64)>, &'static str> {
        self.spans_in(&input_scalars(input, MAX_INPUT)?, start, end, mode)
    }

    /// [`Self::selected_spans`] over the scalars of the text.
    fn spans_in(&self, all: &[u32], start: &BigInt, end: &BigInt, mode: i64) -> Result<Vec<(i64, i64)>, &'static str> {
        let length = BigInt::from(all.len());
        if start.is_negative() || end.cmp(start).is_lt() || end.cmp(&length).is_gt() {
            return Err("Invalid regex search range\n");
        }
        let start = start.to_i64().expect("bounded") as usize;
        let end = end.to_i64().expect("bounded") as usize;
        let selected = &all[start..end];
        let Some(best) = self.best_from(selected, 0) else {
            return Ok(Vec::new());
        };
        if (mode == 1 && best[0] != 0)
            || (mode == 2 && (best[0] != 0 || best[1] != selected.len() as i64))
        {
            return Ok(Vec::new());
        }
        let offset = start as i64;
        let mut spans = vec![(best[0] + offset, best[1] + offset)];
        for capture in 0..self.capture_count {
            let from = best[2 + capture * 2];
            let to = best[3 + capture * 2];
            let to = if to < 0 { -1 } else { to + offset };
            spans.push((if from < 0 { -1 } else { from + offset }, to));
        }
        Ok(spans)
    }
}

fn compile_pattern(pattern: &str, flags: &[bool; 5]) -> Compiled<Program> {
    let nfa = okkama_runtime_core::regex_dialect::compile_pattern(pattern, flags[4])?;
    Ok(Program {
        instructions: nfa.instructions,
        start: nfa.start,
        capture_count: nfa.capture_count,
        group_names: nfa.group_names,
        ascii: flags[0],
        ignore_case: flags[1],
        multiline: flags[2],
        dot_all: flags[3],
    })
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

/// Capture spans of one search: (start, end) per group, -1 when unmatched.
type Spans = Rc<[(i64, i64)]>;
/// A parsed replacement template: (failed, error offset, literal/group tokens).
type PreparedTemplate = Rc<(i64, i64, Vec<String>)>;

/// A text and its scalars.
type TextScalars = (Rc<str>, Rc<[u32]>);

thread_local! {
    /// The text the last query was made over and its scalars (#1012).
    static SCALARS: RefCell<Option<TextScalars>> = const { RefCell::new(None) };
}

/// The scalars of `text`, shared with the last query over the same text:
/// `Regex.all` and `parts` make a query per match over one text, and each
/// used to copy and convert the whole text again, which made them quadratic
/// (#1012). A query now costs one comparison of the text with the cached one.
fn shared_scalars(text: &str) -> Result<Rc<[u32]>, &'static str> {
    SCALARS.with(|cache| {
        if let Some((cached, points)) = cache.borrow().as_ref()
            && **cached == *text
        {
            return Ok(Rc::clone(points));
        }
        let points: Rc<[u32]> = input_scalars(text, MAX_INPUT)?.into();
        *cache.borrow_mut() = Some((Rc::from(text), Rc::clone(&points)));
        Ok(points)
    })
}

#[derive(Debug)]
pub(crate) struct Query {
    pattern: std::rc::Rc<State>,
    /// The scalars of the text, or why the text is refused (on search).
    points: Result<Rc<[u32]>, &'static str>,
    start: BigInt,
    end: BigInt,
    mode: i64,
    /// The search result, computed once and shared with the match it produces (#464).
    spans: RefCell<Option<Spans>>,
}

#[derive(Debug)]
pub(crate) struct Match {
    spans: Spans,
    names: BTreeMap<String, usize>,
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

fn prepare_query(native: Native, query: &Query) -> Result<Spans, ProviderError> {
    if let Some(spans) = query.spans.borrow().as_ref() {
        return Ok(Rc::clone(spans));
    }
    let prepared = query.pattern.prepare();
    let result = match prepared.status {
        2 => Err("Regex pattern resource limit exceeded\n"),
        0 => query.points.clone().and_then(|points| {
            prepared
                .program
                .as_ref()
                .expect("valid pattern has a program")
                .spans_in(&points, &query.start, &query.end, query.mode)
        }),
        _ => Err("Invalid regex pattern\n"),
    };
    match result {
        Ok(spans) => {
            let spans: Spans = spans.into();
            *query.spans.borrow_mut() = Some(Rc::clone(&spans));
            Ok(spans)
        }
        Err("Invalid regex pattern\n") => Err(invalid_input(native, "Invalid regex pattern")),
        Err(
            "Regex pattern resource limit exceeded\n" | "Regex input resource limit exceeded\n",
        ) => Err(failure(
            DOMAIN,
            "resource_exhausted",
            native,
            "Regex resource limit exceeded",
        )),
        Err(_) => Err(failure(
            DOMAIN,
            "unexpected",
            native,
            "Regex provider failed",
        )),
    }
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
    Query(Rc<Query>),
    Match(Rc<Match>),
    Replacement(Rc<Replacement>),
    Substitution(Rc<Substitution>),
}
pub(crate) fn handles(native: Native) -> bool {
    native.symbol().starts_with("runtime/regex@1::")
}
impl Heap {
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
        let operation = native.name();
        match operation {
            "regex_state_create" => {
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
            "regex_state_prepare" | "regex_state_group_count" | "regex_state_group_names" => {
                let RegexHandle::Pattern(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let prepared = state.prepare();
                if operation == "regex_state_prepare" {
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
                if operation == "regex_state_group_count" {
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
            "regex_query_create" => {
                let mode = self
                    .int64(args[4])?
                    .filter(|n| (0..=2).contains(n))
                    .ok_or_else(|| invalid("Unknown regex query mode"))?;
                let RegexHandle::Pattern(pattern) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let query = Query {
                    pattern,
                    points: shared_scalars(self.text(args[1])?),
                    start: self.regex_int(args[2])?,
                    end: self.regex_int(args[3])?,
                    mode,
                    spans: RefCell::new(None),
                };
                Ok(self.regex_new(RegexHandle::Query(Rc::new(query)))?)
            }
            "regex_query_found" | "regex_query_match" => {
                let RegexHandle::Query(query) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let spans = prepare_query(native, &query)?;
                if operation == "regex_query_found" {
                    return Ok(Slot::boolean(!spans.is_empty()));
                }
                if spans.is_empty() {
                    return Err(failure(DOMAIN, "not_found", native, "No regex match"));
                }
                let names = query
                    .pattern
                    .prepare()
                    .program
                    .as_ref()
                    .expect("matched pattern")
                    .group_names
                    .clone();
                Ok(self.regex_new(RegexHandle::Match(Rc::new(Match { spans, names })))?)
            }
            "regex_match_capture_count"
            | "regex_match_capture_name"
            | "regex_match_capture_span"
            | "regex_match_capture_index" => {
                let RegexHandle::Match(found) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                if operation == "regex_match_capture_count" {
                    return Ok(Slot::small(found.spans.len() as i64 - 1));
                }
                if operation == "regex_match_capture_index" {
                    return Ok(Slot::small(
                        found
                            .names
                            .get(self.text(args[1])?)
                            .map_or(-1, |n| *n as i64),
                    ));
                }
                let index = self
                    .int64(args[1])?
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n < found.spans.len())
                    .ok_or_else(|| invalid("Missing regex capture"))?;
                if operation == "regex_match_capture_name" {
                    Ok(self.allocate_text(
                        found
                            .names
                            .iter()
                            .find(|(_, n)| **n == index)
                            .map_or("", |(name, _)| name.as_str())
                            .into(),
                    )?)
                } else {
                    let (start, end) = found.spans[index];
                    Ok(self.regex_map([("start".into(), start), ("end".into(), end)])?)
                }
            }
            "regex_replacement_state" => {
                let template = self.text(args[0])?.into();
                Ok(
                    self.regex_new(RegexHandle::Replacement(Rc::new(Replacement {
                        template,
                        prepared: RefCell::new(None),
                    })))?,
                )
            }
            "regex_replacement_prepare" | "regex_replacement_tokens" => {
                let RegexHandle::Replacement(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                let prepared = prepare_replacement(&state);
                let (status, offset, tokens) = (prepared.0, prepared.1, &prepared.2);
                if operation == "regex_replacement_prepare" {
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
            "regex_escape" => Ok(self.allocate_text(escape(self.text(args[0])?))?),
            "regex_substitution_state" => {
                Ok(self.regex_new(RegexHandle::Substitution(Rc::new(Substitution::default())))?)
            }
            "regex_substitution_ready"
            | "regex_substitution_store"
            | "regex_substitution_string"
            | "regex_substitution_amount" => {
                let RegexHandle::Substitution(state) = self.regex(args[0])? else {
                    return Err(kind().into());
                };
                if operation == "regex_substitution_ready" {
                    return Ok(Slot::boolean(state.stored.borrow().is_some()));
                }
                if operation == "regex_substitution_store" {
                    *state.stored.borrow_mut() =
                        Some((self.text(args[1])?.into(), self.regex_int(args[2])?));
                    return Ok(Slot::boolean(true));
                }
                let stored = state.stored.borrow();
                let Some((text, amount)) = stored.as_ref() else {
                    return Err(invalid("Regex substitution is not ready"));
                };
                if operation == "regex_substitution_string" {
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
            let end = input.chars().count() as i64;
            let expected = if found { vec![(0, end)] } else { Vec::new() };
            assert_eq!(
                regex_spans(&program, input, 0, end, 2),
                Ok(expected),
                "{pattern:?}, {input:?}, ascii={ascii}, ignore_case={ignore_case}"
            );
        }
    }

    /// #1012: queries over the same text share its scalars instead of
    /// converting the whole text again for every match of `Regex.all`.
    #[test]
    fn queries_over_one_text_share_its_scalars() {
        let text = "a1 b22 c333 ".repeat(100);
        let first = shared_scalars(&text).unwrap();
        let again = shared_scalars(&text.clone()).unwrap();
        assert!(Rc::ptr_eq(&first, &again), "the same text converts once");
        assert_eq!(first.len(), text.chars().count());
        let other = shared_scalars("é1").unwrap();
        assert_eq!(&*other, &[0xe9, u32::from('1')]);
        assert!(!Rc::ptr_eq(&first, &shared_scalars(&text).unwrap()), "a new text replaces the cache");
        let long = "x".repeat(MAX_INPUT + 1);
        assert_eq!(shared_scalars(&long), Err("Regex input resource limit exceeded\n"));
        let program = regex_program("[0-9]+", false, false);
        let points = shared_scalars(&text).unwrap();
        assert_eq!(program.spans_in(&points, &BigInt::from(3), &BigInt::from(points.len()), 0), Ok(vec![(4, 6)]));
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
                        sorted_candidates(program.candidates(point as u32)),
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
                    sorted_candidates(program.candidates(point)),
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
                    sorted_candidates(program.candidates(c as u32)),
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
                    assert_eq!(sorted_candidates(program.candidates(point)), vec![point]);
                    assert!(program.matches_character(&literal(point), point));
                    assert!(!program.matches_character(&literal('A' as u32), point));
                }
            }
        }
    }

    fn regex_spans(
        program: &Program,
        input: &str,
        start: i64,
        end: i64,
        mode: i64,
    ) -> Result<Vec<(i64, i64)>, &'static str> {
        program.selected_spans(input, &BigInt::from(start), &BigInt::from(end), mode)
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
            let end = input.chars().count() as i64;
            let expected = if found { vec![(0, end)] } else { Vec::new() };
            assert_eq!(
                regex_spans(&program, input, 0, end, 2),
                Ok(expected),
                "{pattern:?}, {input:?}, ascii={ascii}, ignore_case={ignore_case}"
            );
        }
    }

    #[test]
    fn regex_case_captures_offsets_and_errors() {
        let program = regex_program("(Σ|ΣΣ)([a-z])?(𐐀)", false, true);
        for mode in 0..=2 {
            assert_eq!(
                regex_spans(&program, "🙂ςσK𐐨!", 1, 5, mode),
                Ok(vec![(1, 5), (1, 3), (3, 4), (4, 5)])
            );
            assert_eq!(
                regex_spans(&program, "🙂ςσ𐐨!", 1, 4, mode),
                Ok(vec![(1, 4), (1, 3), (-1, -1), (3, 4)])
            );
        }
        let program = regex_program("(Σ)|(σ)", false, true);
        assert_eq!(
            regex_spans(&program, "ς", 0, 1, 0),
            Ok(vec![(0, 1), (0, 1), (-1, -1)])
        );
        let program = regex_program("(Σ|ΣΣ)", false, true);
        assert_eq!(
            regex_spans(&program, "🙂ςσ", 0, 3, 0),
            Ok(vec![(1, 3), (1, 3)])
        );
        for mode in 1..=2 {
            assert_eq!(regex_spans(&program, "🙂ςσ", 0, 3, mode), Ok(vec![]));
        }
        assert_eq!(
            regex_spans(&program, "ς", 0, 2, 0),
            Err("Invalid regex search range\n")
        );
    }

    /// #961: Sparrow prepares input with the shared runtime-core helper, so a
    /// search admits exactly `MAX_INPUT` scalars and refuses one more with the
    /// same diagnostic, before storing it.
    #[test]
    fn regex_search_input_stops_at_the_shared_limit() {
        let program = regex_program("x", false, false);
        let at = "\u{e9}".repeat(MAX_INPUT);
        let end = BigInt::from(MAX_INPUT);
        assert_eq!(program.selected_spans(&at, &BigInt::from(0), &end, 0), Ok(Vec::new()));
        let beyond = format!("{at}\u{e9}");
        assert_eq!(
            program.selected_spans(&beyond, &BigInt::from(0), &end, 0),
            Err("Regex input resource limit exceeded\n")
        );
    }

    /// #961: offsets of admitted inputs stay scalar offsets, with multibyte
    /// text before and inside the match.
    #[test]
    fn regex_spans_of_admitted_inputs_count_scalars() {
        let program = regex_program("b+(\u{e9})", false, false);
        let input = "\u{e4}\u{1d11e}bb\u{e9}c";
        let spans = program
            .selected_spans(input, &BigInt::from(0), &BigInt::from(6), 0)
            .expect("admitted");
        assert_eq!(spans, vec![(2, 5), (4, 5)]);
        assert_eq!(
            program.selected_spans(input, &BigInt::from(0), &BigInt::from(7), 0),
            Err("Invalid regex search range\n")
        );
    }

    /// What `prepare` records for `pattern` with and without `verbose`: status, offset, kind, limit and a digest of
    /// the compiled program (FNV-1a of its `Debug`).
    fn dialect_record(pattern: &str) -> String {
        let one = |verbose: bool| {
            let state = State {
                expression: pattern.to_string(),
                flags: [false, false, false, false, verbose],
                prepared: RefCell::new(None),
            };
            let prepared = state.prepare();
            let digest = prepared.program.as_ref().map_or(0u64, |program| {
                format!("{program:?}").bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
                })
            });
            format!("{} {} {} {} {digest:016x}", prepared.status, prepared.offset, prepared.kind, prepared.limit)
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

    /// #1221: the dialect's front half moved to okkama-runtime-core unchanged. `native_regex_dialect.txt` was
    /// recorded by the code before the move over every literal pattern of the regex tests (std/regex, t/, the
    /// examples and the Bible, this module's tests) and the bounds of each limit: status, offset, kind, limit and
    /// the compiled program are the same, with and without `verbose`. #1220 rerecorded only the three property
    /// classes #1197 refused, which compile now; every other pattern keeps its record.
    #[test]
    fn regex_dialect_matches_the_record_made_before_the_move() {
        let record = include_str!("native_regex_dialect.txt");
        let mut statuses = std::collections::BTreeSet::new();
        for line in record.lines() {
            let (expected, pattern) = line.split_once('\t').expect("record\tpattern");
            assert_eq!(dialect_record(&recorded_pattern(pattern)), expected, "{pattern:?}");
            statuses.insert(expected.split(' ').take(4).collect::<Vec<_>>().join(" "));
        }
        assert!(record.lines().count() > 100);
        for limit in ["2 -1 0 4096", "2 -1 1 256", "2 -1 2 1024", "2 -1 3 16384"] {
            assert!(statuses.contains(limit), "the record reaches limit {limit}");
        }
    }
}
