//! Okkama Regex Dialect 1, the front half of compiling a pattern (#1221): the pattern-length limit, the parser and
//! the Thompson NFA with its state limit, and the failures they report. One validator for two callers: Sparrow's
//! `runtime/regex` provider (`sparrow-core/src/host/native_regex.rs`) runs the program it returns, and `okkama
//! check` (`okkama-compiler/src/commands/regex.rs`) reports the failure of a literal pattern. Matching stays
//! Sparrow's. Pure Rust data: no value, slot or host call, so the compiler builds it for wasm32 too. Unicode
//! property classes (`\p{…}`, `\P{…}`, #1220) are resolved here against the generated Unicode 17.0.0 tables of
//! [`unicode`].

use std::collections::BTreeMap;

pub mod unicode;

pub const MAX_PATTERN: usize = 4096;
pub const MAX_STATES: usize = 16384;
pub const MAX_REPETITION: i64 = 4096;
pub const MAX_NESTING: usize = 256;
pub const MAX_GROUPS: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompileFailure {
    Syntax(i64),
    /// #1220: the name of a Unicode property class (`\p{NAME}`, `\pN`) that names no supported property, at the
    /// offset of its first scalar, and its length in scalars. A syntax error that quotes the name.
    UnknownProperty(i64, i64),
    /// Limit kind (0: pattern, 1: nesting, 2: groups, 3: states) and its bound.
    Limit(i64, i64),
}

pub type Compiled<T> = Result<T, CompileFailure>;

#[derive(Clone, Debug)]
pub enum Matcher {
    Ranges(Vec<(u32, u32)>),
    Class { negate: bool, members: Vec<Matcher> },
    Dot,
    Shorthand { code: char, negate: bool },
    /// `\p{…}` (`negate`: `\P{…}`), #1220. Matched as the property's set: ignore_case does not widen it, ascii
    /// cuts it to ASCII.
    Property { property: Property, negate: bool },
}

/// A Unicode property of a property class (#1220), resolved from its name when the pattern is parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// General_Category values: a mask of bits indexed like [`unicode::CATEGORIES`].
    Category(u32),
    /// Script, an index into [`unicode::SCRIPTS`].
    Script(u8),
    /// Script_Extensions containing the script, an index into [`unicode::SCRIPTS`].
    ScriptExtension(u8),
    /// A binary property, an index into [`unicode::BINARY`].
    Binary(u8),
}

/// Where `point` falls in the runs of `starts`, which begin at 0: the index of its run.
fn run(starts: &[u32], point: u32) -> usize {
    starts.partition_point(|start| *start <= point) - 1
}

fn in_ranges(ranges: &[(u32, u32)], point: u32) -> bool {
    let after = ranges.partition_point(|(first, _)| *first <= point);
    after > 0 && point <= ranges[after - 1].1
}

impl Property {
    /// The property a class names: General_Category values and groups and the binary properties by any UCD alias,
    /// `Script=`/`sc=` and `scx=` with a script's short or long name. Matched loosely (UTS #18, UAX44-LM3 without the
    /// `is` prefix): ASCII case, `_`, `-` and spaces do not count.
    pub fn named(name: &str) -> Option<Property> {
        let key: String = name
            .chars()
            .filter(|c| !matches!(c, '_' | '-' | ' '))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let find = |table: &[(&str, Property)], key: &str| {
            table.binary_search_by(|(name, _)| (*name).cmp(key)).ok().map(|at| table[at].1)
        };
        let Some((property, value)) = key.split_once('=') else {
            return find(&unicode::NAMES, &key);
        };
        let script = unicode::SCRIPT_NAMES
            .binary_search_by(|(name, _)| (*name).cmp(value))
            .ok()
            .map(|at| unicode::SCRIPT_NAMES[at].1)?;
        match property {
            "script" | "sc" => Some(Property::Script(script)),
            "scx" => Some(Property::ScriptExtension(script)),
            _ => None,
        }
    }

    /// Whether `point` has the property. A value past U+10FFFF has none.
    pub fn contains(self, point: u32) -> bool {
        if point > 0x10ffff {
            return false;
        }
        match self {
            Property::Category(mask) => {
                mask & (1 << unicode::CATEGORY_OF[run(&unicode::CATEGORY_STARTS, point)]) != 0
            }
            Property::Script(script) => unicode::SCRIPT_OF[run(&unicode::SCRIPT_STARTS, point)] == script,
            Property::ScriptExtension(script) => {
                let after = unicode::EXTENSIONS.partition_point(|(first, _, _)| *first <= point);
                match after.checked_sub(1).map(|at| unicode::EXTENSIONS[at]) {
                    Some((_, last, set)) if point <= last => unicode::EXTENSION_SETS[set as usize].contains(&script),
                    _ => unicode::SCRIPT_OF[run(&unicode::SCRIPT_STARTS, point)] == script,
                }
            }
            Property::Binary(index) => in_ranges(unicode::BINARY[index as usize], point),
        }
    }
}

/// A matcher of one scalar.
pub fn literal(value: u32) -> Matcher {
    Matcher::Ranges(vec![(value, value)])
}

/// A `Split` tries `out` first and `out1` second: the first way that matches is the match, as in Perl (#1546).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Jump,
    Save,
    Split,
    AssertStart,
    AssertEnd,
    /// `\b`: between a word character (`\w`) and another character or an edge of the text.
    WordBoundary,
    /// `\B`: everywhere else.
    NotWordBoundary,
    Consume,
    Match,
}

#[derive(Clone, Debug)]
pub struct Instruction {
    pub op: Op,
    pub out: i64,
    pub out1: i64,
    pub slot: usize,
    pub matcher: Option<Matcher>,
}

fn instruction(op: Op) -> Instruction {
    Instruction {
        op,
        out: -1,
        out1: -1,
        slot: 0,
        matcher: None,
    }
}

enum Node {
    Empty,
    Consume(Matcher),
    Anchor(Op),
    Capture(usize, Box<Node>),
    Concat(Vec<Node>),
    Alternate(Box<Node>, Box<Node>),
    Repeat { body: Box<Node>, minimum: i64, maximum: i64, lazy: bool },
}

impl Node {
    /// Whether the node can match the empty text.
    fn nullable(&self) -> bool {
        match self {
            Node::Empty | Node::Anchor(_) => true,
            Node::Consume(_) => false,
            Node::Capture(_, inner) => inner.nullable(),
            Node::Concat(children) => children.iter().all(Node::nullable),
            Node::Alternate(left, right) => left.nullable() || right.nullable(),
            Node::Repeat { body, minimum, .. } => *minimum == 0 || body.nullable(),
        }
    }

    /// Marks in `groups` the groups that take part in every match of the node (#1546).
    fn participating(&self, groups: &mut [bool]) {
        match self {
            Node::Empty | Node::Anchor(_) | Node::Consume(_) => {}
            Node::Capture(index, inner) => {
                groups[index - 1] = true;
                inner.participating(groups);
            }
            Node::Concat(children) => children.iter().for_each(|child| child.participating(groups)),
            Node::Alternate(left, right) => {
                let mut in_left = vec![false; groups.len()];
                let mut in_right = vec![false; groups.len()];
                left.participating(&mut in_left);
                right.participating(&mut in_right);
                for (at, group) in groups.iter_mut().enumerate() {
                    *group |= in_left[at] && in_right[at];
                }
            }
            Node::Repeat { body, minimum, .. } => {
                if *minimum > 0 {
                    body.participating(groups);
                }
            }
        }
    }
}

const META: &str = "\\.^$|()[]{}?*+";

fn meta(point: u32) -> bool {
    point < 128 && META.contains(char::from_u32(point).expect("ascii"))
}

/// A group name: an ASCII letter or `_`, then letters, digits and `_` (named groups and replacement templates).
pub fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

struct Parser {
    source: Vec<u32>,
    index: usize,
    capture_count: usize,
    group_names: BTreeMap<String, usize>,
    group_starts: Vec<usize>,
    nesting: usize,
    verbose: bool,
}

impl Parser {
    fn invalid(&self) -> CompileFailure {
        CompileFailure::Syntax(self.index as i64)
    }

    fn at_end(&self) -> bool {
        self.index >= self.source.len()
    }

    fn peek(&self) -> Option<u32> {
        self.source.get(self.index).copied()
    }

    fn advance(&mut self) -> Compiled<u32> {
        let point = self.peek().ok_or_else(|| self.invalid())?;
        self.index += 1;
        Ok(point)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected as u32) {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn skip_ignored(&mut self) {
        if !self.verbose {
            return;
        }
        while let Some(next) = self.peek() {
            if matches!(next, 0x20 | 0x09 | 0x0a | 0x0d | 0x0c | 0x0b) {
                self.index += 1;
                continue;
            }
            if next == '#' as u32 {
                self.index += 1;
                while !self.at_end() && self.peek() != Some('\n' as u32) {
                    self.index += 1;
                }
                continue;
            }
            break;
        }
    }

    fn hex(point: u32) -> Option<u32> {
        char::from_u32(point).and_then(|c| c.to_digit(16))
    }

    fn shorthand(point: u32) -> Option<Matcher> {
        let (lower, negate) = match char::from_u32(point)? {
            'D' => ('d', true),
            'W' => ('w', true),
            'S' => ('s', true),
            c @ ('d' | 'w' | 's') => (c, false),
            _ => return None,
        };
        Some(Matcher::Shorthand {
            code: lower,
            negate,
        })
    }

    /// An escape: its matcher and whether it is a shorthand character class.
    fn escaped(&mut self, allow_shorthand: bool) -> Compiled<(Matcher, bool)> {
        if !self.eat('\\') {
            return Err(self.invalid());
        }
        let escaped = self.advance()?;
        match char::from_u32(escaped) {
            Some('n') => return Ok((literal('\n' as u32), false)),
            Some('r') => return Ok((literal('\r' as u32), false)),
            Some('t') => return Ok((literal('\t' as u32), false)),
            Some(letter @ ('p' | 'P')) => return self.property(letter == 'P'),
            Some('x') => {
                if !self.eat('{') {
                    return Err(self.invalid());
                }
                let value_offset = self.index;
                let mut value: u32 = 0;
                let mut digits = 0;
                while !self.at_end() && self.peek() != Some('}' as u32) {
                    let digit_offset = self.index;
                    let digit = Self::hex(self.advance()?)
                        .ok_or(CompileFailure::Syntax(digit_offset as i64))?;
                    value = value * 16 + digit;
                    digits += 1;
                    if value > 0x10ffff {
                        return Err(CompileFailure::Syntax(digit_offset as i64));
                    }
                }
                if digits == 0 || !self.eat('}') {
                    return Err(self.invalid());
                }
                if (0xd800..=0xdfff).contains(&value) {
                    return Err(CompileFailure::Syntax(value_offset as i64));
                }
                return Ok((literal(value), false));
            }
            _ => {}
        }
        if allow_shorthand
            && let Some(matcher) = Self::shorthand(escaped) {
                return Ok((matcher, true));
            }
        // As in Perl, a backslash before punctuation is that character: `\/`, `\"`, `\-` (#1546). A letter or a digit
        // would promise a meaning it does not have here.
        if !(escaped == ' ' as u32 || char::from_u32(escaped).is_some_and(|c| c.is_ascii_punctuation())) {
            return Err(CompileFailure::Syntax(self.index as i64 - 1));
        }
        Ok((literal(escaped), false))
    }

    /// A Unicode property class after its `\p` or `\P` (`negate`), #1220: `{NAME}` or one ASCII letter. An empty
    /// or unclosed name, a name after `^` (negation is `\P` only) or a `\p` before anything but a letter is a syntax
    /// error; a name of no supported property is [`CompileFailure::UnknownProperty`].
    fn property(&mut self, negate: bool) -> Compiled<(Matcher, bool)> {
        let (start, end) = if self.eat('{') {
            let start = self.index;
            while !self.at_end() && self.peek() != Some('}' as u32) {
                self.index += 1;
            }
            if self.at_end() || self.index == start {
                return Err(self.invalid());
            }
            if self.source[start] == '^' as u32 {
                return Err(CompileFailure::Syntax(start as i64));
            }
            self.index += 1;
            (start, self.index - 1)
        } else {
            let start = self.index;
            let letter = self.advance()?;
            if !char::from_u32(letter).is_some_and(|c| c.is_ascii_alphabetic()) {
                return Err(CompileFailure::Syntax(start as i64));
            }
            (start, self.index)
        };
        let name: String = self.source[start..end].iter().filter_map(|point| char::from_u32(*point)).collect();
        let property = Property::named(&name)
            .ok_or(CompileFailure::UnknownProperty(start as i64, (end - start) as i64))?;
        Ok((Matcher::Property { property, negate }, true))
    }

    fn number(&mut self) -> Compiled<i64> {
        let mut value: i64 = 0;
        let mut digits = 0;
        while let Some(point) = self.peek() {
            if !(('0' as u32)..=('9' as u32)).contains(&point) {
                break;
            }
            self.index += 1;
            value = value * 10 + i64::from(point - '0' as u32);
            digits += 1;
            if value > MAX_REPETITION {
                return Err(CompileFailure::Syntax(self.index as i64 - 1));
            }
        }
        if digits == 0 {
            return Err(self.invalid());
        }
        Ok(value)
    }

    fn class_item(&mut self) -> Compiled<(Matcher, bool)> {
        if self.peek() == Some('\\' as u32) {
            return self.escaped(true);
        }
        let value = self.advance()?;
        if value == ']' as u32 {
            return Err(self.invalid());
        }
        Ok((literal(value), false))
    }

    fn first_point(matcher: &Matcher) -> u32 {
        match matcher {
            Matcher::Ranges(ranges) => ranges[0].0,
            _ => unreachable!("class range endpoints are literals"),
        }
    }

    fn character_class(&mut self) -> Compiled<Matcher> {
        if !self.eat('[') {
            return Err(self.invalid());
        }
        let negate = self.eat('^');
        let mut members = Vec::new();
        let mut items = 0;
        while !self.at_end() && self.peek() != Some(']' as u32) {
            let (first, short) = self.class_item()?;
            items += 1;
            if !short
                && self.peek() == Some('-' as u32)
                && self.index + 1 < self.source.len()
                && self.source[self.index + 1] != ']' as u32
            {
                self.advance()?;
                let (last, short) = self.class_item()?;
                if short {
                    return Err(self.invalid());
                }
                let (from, to) = (Self::first_point(&first), Self::first_point(&last));
                if from > to {
                    return Err(CompileFailure::Syntax(self.index as i64 - 1));
                }
                members.push(Matcher::Ranges(vec![(from, to)]));
                continue;
            }
            members.push(first);
        }
        if items == 0 || !self.eat(']') {
            return Err(self.invalid());
        }
        Ok(Matcher::Class { negate, members })
    }

    fn primary(&mut self) -> Compiled<Node> {
        self.skip_ignored();
        let next = self.peek().ok_or_else(|| self.invalid())?;
        if next == '(' as u32 {
            let opening = self.index;
            self.advance()?;
            let mut capturing = true;
            let mut name = None;
            if self.eat('?') {
                if self.eat(':') {
                    capturing = false;
                } else if self.eat('<') {
                    let start = self.index;
                    let mut text = String::new();
                    while !self.at_end() && self.peek() != Some('>' as u32) {
                        text.push(char::from_u32(self.advance()?).expect("scalar"));
                    }
                    if text.is_empty() || !self.eat('>') {
                        return Err(CompileFailure::Syntax(start as i64));
                    }
                    if !identifier(&text) || self.group_names.contains_key(&text) {
                        return Err(CompileFailure::Syntax(start as i64));
                    }
                    name = Some(text);
                } else {
                    return Err(self.invalid());
                }
            }
            if capturing && self.capture_count >= MAX_GROUPS {
                return Err(CompileFailure::Limit(2, MAX_GROUPS as i64));
            }
            let capture_index = if capturing {
                self.group_starts.push(opening);
                self.capture_count += 1;
                self.capture_count
            } else {
                0
            };
            if let Some(name) = name {
                self.group_names.insert(name, capture_index);
            }
            self.nesting += 1;
            if self.nesting > MAX_NESTING {
                return Err(CompileFailure::Limit(1, MAX_NESTING as i64));
            }
            let inner = self.alternation()?;
            self.nesting -= 1;
            if !self.eat(')') {
                return Err(self.invalid());
            }
            if !capturing {
                return Ok(inner);
            }
            return Ok(Node::Capture(capture_index, Box::new(inner)));
        }
        if next == '[' as u32 {
            return Ok(Node::Consume(self.character_class()?));
        }
        if next == '\\' as u32 {
            // Word boundaries stand in a pattern, never in a class.
            let boundary = match self.source.get(self.index + 1).and_then(|point| char::from_u32(*point)) {
                Some('b') => Some(Op::WordBoundary),
                Some('B') => Some(Op::NotWordBoundary),
                _ => None,
            };
            if let Some(op) = boundary {
                self.index += 2;
                return Ok(Node::Anchor(op));
            }
            return Ok(Node::Consume(self.escaped(true)?.0));
        }
        if next == '.' as u32 {
            self.advance()?;
            return Ok(Node::Consume(Matcher::Dot));
        }
        if next == '^' as u32 || next == '$' as u32 {
            self.advance()?;
            return Ok(Node::Anchor(if next == '^' as u32 {
                Op::AssertStart
            } else {
                Op::AssertEnd
            }));
        }
        if meta(next) {
            return Err(self.invalid());
        }
        self.advance()?;
        Ok(Node::Consume(literal(next)))
    }

    fn repetition(&mut self) -> Compiled<Node> {
        let inner = self.primary()?;
        self.skip_ignored();
        if self.at_end() {
            return Ok(inner);
        }
        let (minimum, maximum) = if self.eat('?') {
            (0, 1)
        } else if self.eat('*') {
            (0, -1)
        } else if self.eat('+') {
            (1, -1)
        } else if self.eat('{') {
            let minimum = self.number()?;
            if self.eat('}') {
                (minimum, minimum)
            } else {
                if !self.eat(',') {
                    return Err(self.invalid());
                }
                let mut maximum_offset = -1;
                let maximum = if self.peek() == Some('}' as u32) {
                    -1
                } else {
                    maximum_offset = self.index as i64;
                    self.number()?
                };
                if !self.eat('}') {
                    return Err(self.invalid());
                }
                if maximum >= 0 && maximum < minimum {
                    return Err(CompileFailure::Syntax(maximum_offset));
                }
                (minimum, maximum)
            }
        } else {
            return Ok(inner);
        };
        // `*?`, `+?`, `??`, `{m,n}?`: as few repetitions as possible first.
        let lazy = self.eat('?');
        if let Some(next) = self.peek()
            && ['?', '*', '+', '{'].iter().any(|c| *c as u32 == next) {
                return Err(self.invalid());
            }
        Ok(Node::Repeat { body: Box::new(inner), minimum, maximum, lazy })
    }

    fn concatenation(&mut self) -> Compiled<Node> {
        let mut children = Vec::new();
        while !self.at_end() {
            self.skip_ignored();
            let Some(next) = self.peek() else {
                break;
            };
            if next == '|' as u32 || next == ')' as u32 {
                break;
            }
            children.push(self.repetition()?);
        }
        Ok(match children.len() {
            0 => Node::Empty,
            1 => children.pop().expect("one child"),
            _ => Node::Concat(children),
        })
    }

    fn alternation(&mut self) -> Compiled<Node> {
        let mut result = self.concatenation()?;
        self.skip_ignored();
        while self.eat('|') {
            let right = self.concatenation()?;
            result = Node::Alternate(Box::new(result), Box::new(right));
            self.skip_ignored();
        }
        Ok(result)
    }

    fn parse(&mut self) -> Compiled<Node> {
        self.skip_ignored();
        let result = self.alternation()?;
        self.skip_ignored();
        if !self.at_end() {
            return Err(self.invalid());
        }
        Ok(result)
    }
}

/// NFA fragment: start and unpatched outputs (index * 2 + field).
struct Fragment {
    start: usize,
    outs: Vec<usize>,
}

fn emit(instructions: &mut Vec<Instruction>, instruction: Instruction) -> Compiled<usize> {
    if instructions.len() >= MAX_STATES {
        return Err(CompileFailure::Limit(3, MAX_STATES as i64));
    }
    instructions.push(instruction);
    Ok(instructions.len() - 1)
}

fn patch(instructions: &mut [Instruction], outs: &[usize], target: usize) {
    for out in outs {
        let instruction = &mut instructions[out >> 1];
        if out & 1 == 0 {
            instruction.out = target as i64;
        } else {
            instruction.out1 = target as i64;
        }
    }
}

fn single(instructions: &mut Vec<Instruction>, instruction: Instruction) -> Compiled<Fragment> {
    let index = emit(instructions, instruction)?;
    Ok(Fragment {
        start: index,
        outs: vec![index * 2],
    })
}

fn concat(instructions: &mut [Instruction], left: Fragment, right: Fragment) -> Fragment {
    patch(instructions, &left.outs, right.start);
    Fragment {
        start: left.start,
        outs: right.outs,
    }
}

fn compile(node: &Node, instructions: &mut Vec<Instruction>) -> Compiled<Fragment> {
    match node {
        Node::Empty => single(instructions, instruction(Op::Jump)),
        Node::Consume(matcher) => {
            let mut consume = instruction(Op::Consume);
            consume.matcher = Some(matcher.clone());
            single(instructions, consume)
        }
        Node::Anchor(op) => single(instructions, instruction(*op)),
        Node::Capture(index, child) => {
            let fragment = compile(child, instructions)?;
            let mut open = instruction(Op::Save);
            open.slot = (index - 1) * 2;
            open.out = fragment.start as i64;
            let start = emit(instructions, open)?;
            let mut close = instruction(Op::Save);
            close.slot = (index - 1) * 2 + 1;
            let end = emit(instructions, close)?;
            patch(instructions, &fragment.outs, end);
            Ok(Fragment {
                start,
                outs: vec![end * 2],
            })
        }
        Node::Concat(children) => {
            let mut fragment = compile(&children[0], instructions)?;
            for child in &children[1..] {
                let next = compile(child, instructions)?;
                fragment = concat(instructions, fragment, next);
            }
            Ok(fragment)
        }
        Node::Alternate(left, right) => {
            let left = compile(left, instructions)?;
            let right = compile(right, instructions)?;
            let mut split = instruction(Op::Split);
            split.out = left.start as i64;
            split.out1 = right.start as i64;
            let index = emit(instructions, split)?;
            let mut outs = left.outs;
            outs.extend(right.outs);
            Ok(Fragment { start: index, outs })
        }
        Node::Repeat { body, minimum, maximum, lazy } => repeat(body, *minimum, *maximum, *lazy, instructions),
    }
}

/// A `Split` into `body` or past it: the body first, unless `lazy`. Returns its index and the way past it, unpatched.
fn choice(instructions: &mut Vec<Instruction>, body: usize, lazy: bool) -> Compiled<(usize, usize)> {
    let mut split = instruction(Op::Split);
    if lazy {
        split.out1 = body as i64;
    } else {
        split.out = body as i64;
    }
    let index = emit(instructions, split)?;
    Ok((index, if lazy { index * 2 } else { index * 2 + 1 }))
}

/// `body{minimum,maximum}` (`maximum` -1: no bound). The required copies stand in a row. Without a bound the last copy
/// repeats: `x*` is `x+` or nothing when `x` can match the empty text, so a group in it is set by the empty repetition,
/// as in Perl. With a bound the optional copies nest: `x{0,2}` is `(?:x(?:x)?)?`.
fn repeat(body: &Node, minimum: i64, maximum: i64, lazy: bool, instructions: &mut Vec<Instruction>) -> Compiled<Fragment> {
    let mut fragment: Option<Fragment> = None;
    let append = |instructions: &mut Vec<Instruction>, fragment: Option<Fragment>, next: Fragment| match fragment {
        None => next,
        Some(fragment) => concat(instructions, fragment, next),
    };
    let unbounded = maximum < 0;
    let single_copies = if unbounded && minimum > 0 { minimum - 1 } else { minimum };
    for _ in 0..single_copies {
        let copy = compile(body, instructions)?;
        fragment = Some(append(instructions, fragment, copy));
    }
    if unbounded {
        let copy = compile(body, instructions)?;
        let (again, past) = choice(instructions, copy.start, lazy)?;
        patch(instructions, &copy.outs, again);
        let repeated = if minimum > 0 {
            Fragment { start: copy.start, outs: vec![past] }
        } else if body.nullable() {
            let (start, skipped) = choice(instructions, copy.start, lazy)?;
            Fragment { start, outs: vec![past, skipped] }
        } else {
            Fragment { start: again, outs: vec![past] }
        };
        return Ok(append(instructions, fragment, repeated));
    }
    let mut skipped = Vec::new();
    for _ in 0..(maximum - minimum) {
        let copy = compile(body, instructions)?;
        let (start, past) = choice(instructions, copy.start, lazy)?;
        skipped.push(past);
        fragment = Some(append(instructions, fragment, Fragment { start, outs: copy.outs }));
    }
    match fragment {
        Some(mut fragment) => {
            fragment.outs.extend(skipped);
            Ok(fragment)
        }
        None => single(instructions, instruction(Op::Jump)),
    }
}

/// A pattern compiled to its NFA: the instructions, the start, the capture groups and their names. Sparrow's
/// program adds the flags that only matching reads.
#[derive(Debug)]
pub struct Nfa {
    pub instructions: Vec<Instruction>,
    pub start: usize,
    pub capture_count: usize,
    pub group_names: BTreeMap<String, usize>,
    /// Whether the group, counted from zero, takes part in every match (#1546).
    pub participating: Vec<bool>,
    /// The scalar offset of each group's `(`, counted the same way.
    pub group_starts: Vec<usize>,
}

/// Compiles `pattern` (`verbose` skips white space and `#` comments), or says why it is not Dialect 1: the
/// pattern-length limit (scalars), a syntax error or an unsupported construct at its scalar offset, or a passed
/// limit of nesting, groups or states.
pub fn compile_pattern(pattern: &str, verbose: bool) -> Compiled<Nfa> {
    if pattern.chars().count() > MAX_PATTERN {
        return Err(CompileFailure::Limit(0, MAX_PATTERN as i64));
    }
    let mut parser = Parser {
        source: pattern.chars().map(u32::from).collect(),
        index: 0,
        capture_count: 0,
        group_names: BTreeMap::new(),
        group_starts: Vec::new(),
        nesting: 0,
        verbose,
    };
    let tree = parser.parse()?;
    let mut participating = vec![false; parser.capture_count];
    tree.participating(&mut participating);
    let mut instructions = Vec::new();
    let fragment = compile(&tree, &mut instructions)?;
    let matched = emit(&mut instructions, instruction(Op::Match))?;
    patch(&mut instructions, &fragment.outs, matched);
    Ok(Nfa {
        instructions,
        start: fragment.start,
        capture_count: parser.capture_count,
        group_names: parser.group_names,
        participating,
        group_starts: parser.group_starts,
    })
}

#[cfg(test)]
mod tests;
