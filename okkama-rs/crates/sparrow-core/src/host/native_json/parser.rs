//! Iterative JSON parser. Completed nodes are emitted in postorder; child
//! indices are resolved into the native arena only after successful parsing.
use super::Node;
use num_bigint::BigInt;
use num_traits::ToPrimitive;
use std::{collections::HashSet, rc::Rc};

/// The deepest document the parser takes, whatever the program asks.
const MAXIMUM_DEPTH: usize = 100_000;
/// Below this many members a repeated name is found by a scan of the names, which beats hashing them.
const SCANNED_NAMES: usize = 16;
/// Slots of the names seen last: a document repeats the names of its objects, and one allocation serves them all.
const RECENT_NAMES: usize = 64;
#[derive(Debug)]
pub(super) struct ParseError {
    pub offset: usize,
    pub message: String,
    pub duplicate: Option<String>,
}
type Parsed<T> = Result<T, ParseError>;
/// A cursor over UTF-8 source (#468): positions are byte offsets. JSON's structure is ASCII, so every structural
/// step moves one byte; only string contents decode whole characters. Errors report byte offsets, which the
/// caller turns into character offsets.
struct Parser<'a> {
    source: &'a [u8],
    text: &'a str,
    position: usize,
    scratch: String,
    recent: [Option<Rc<str>>; RECENT_NAMES],
}
impl Parser<'_> {
    fn error(&self, message: &str) -> ParseError {
        ParseError {
            offset: self.position,
            message: message.into(),
            duplicate: None,
        }
    }

    /// The character starting at byte `position` (structural characters are single bytes).
    fn at(&self, position: usize) -> Option<char> {
        let byte = *self.source.get(position)?;
        if byte < 0x80 {
            return Some(byte as char);
        }
        self.text.get(position..).and_then(|rest| rest.chars().next())
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.source.get(self.position), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
    }

    fn hex4(&self, position: usize) -> Option<u32> {
        if position + 4 > self.source.len() {
            return None;
        }
        let mut value = 0;
        for &byte in &self.source[position..position + 4] {
            value = value * 16 + (byte as char).to_digit(16)?;
        }
        Some(value)
    }

    /// The contents of a string that has no escape, up to its closing quote; none leaves the position where it was.
    fn plain(&mut self) -> Option<&str> {
        if self.source.get(self.position) != Some(&b'"') {
            return None;
        }
        let start = self.position + 1;
        let size = self.source[start..].iter().position(|&byte| byte == b'"' || byte == b'\\' || byte < 0x20)?;
        if self.source[start + size] != b'"' {
            return None;
        }
        self.position = start + size + 1;
        Some(&self.text[start..start + size])
    }

    /// A member name, shared with the last one of the same text.
    fn name(&mut self) -> Parsed<Rc<str>> {
        let from = self.position;
        let Some(text) = self.plain() else {
            return self.string();
        };
        let bytes = text.as_bytes();
        let mixed = match (bytes.first(), bytes.last()) {
            (Some(&first), Some(&last)) => bytes.len() * 31 + first as usize * 7 + last as usize,
            _ => 0,
        };
        let slot = mixed % RECENT_NAMES;
        let (start, end) = (from + 1, self.position - 1);
        let text = &self.text[start..end];
        if let Some(name) = &self.recent[slot]
            && **name == *text
        {
            return Ok(name.clone());
        }
        let name: Rc<str> = text.into();
        self.recent[slot] = Some(name.clone());
        Ok(name)
    }

    fn string(&mut self) -> Parsed<Rc<str>> {
        if let Some(text) = self.plain() {
            return Ok(text.into());
        }
        let mut result = std::mem::take(&mut self.scratch);
        result.clear();
        let parsed = self.string_into(&mut result);
        self.scratch = result;
        parsed.map(|()| Rc::from(self.scratch.as_str()))
    }

    fn string_into(&mut self, result: &mut String) -> Parsed<()> {
        if self.at(self.position) != Some('"') {
            return Err(self.error("expected JSON string"));
        }
        self.position += 1;
        let fail = |offset, message: &str| ParseError {
            offset,
            message: message.into(),
            duplicate: None,
        };
        while self.position < self.source.len() {
            let offset = self.position;
            let character = self.at(self.position).expect("inside the source");
            self.position += character.len_utf8();
            if character == '"' {
                return Ok(());
            }
            if (character as u32) < 0x20 {
                return Err(fail(offset, "unescaped control character in JSON string"));
            }
            if character != '\\' {
                result.push(character);
                continue;
            }
            let Some(escape) = self.at(self.position) else {
                return Err(fail(offset, "unfinished JSON escape"));
            };
            self.position += 1;
            let simple = match escape {
                '"' => Some('"'),
                '\\' => Some('\\'),
                '/' => Some('/'),
                'b' => Some('\u{08}'),
                'f' => Some('\u{0c}'),
                'n' => Some('\n'),
                'r' => Some('\r'),
                't' => Some('\t'),
                'u' => None,
                _ => return Err(fail(offset, "invalid JSON escape")),
            };
            if let Some(simple) = simple {
                result.push(simple);
                continue;
            }
            if self.position + 4 > self.source.len() {
                return Err(fail(offset, "incomplete Unicode escape"));
            }
            let Some(mut codepoint) = self.hex4(self.position) else {
                return Err(fail(offset, "invalid Unicode escape"));
            };
            self.position += 4;
            if (0xD800..=0xDBFF).contains(&codepoint) {
                if !(self.at(self.position) == Some('\\')
                    && self.at(self.position + 1) == Some('u')
                    && self.position + 6 <= self.source.len())
                {
                    return Err(fail(offset, "unpaired UTF-16 high surrogate"));
                }
                let low = self.hex4(self.position + 2).unwrap_or(0);
                if !(0xDC00..=0xDFFF).contains(&low) {
                    return Err(fail(offset, "unpaired UTF-16 high surrogate"));
                }
                self.position += 6;
                codepoint = 0x10000 + ((codepoint - 0xD800) << 10) + (low - 0xDC00);
            } else if (0xDC00..=0xDFFF).contains(&codepoint) {
                return Err(fail(offset, "unpaired UTF-16 low surrogate"));
            }
            result.push(char::from_u32(codepoint).expect("scalar"));
        }
        Err(self.error("unterminated JSON string"))
    }

    fn digit(&self) -> bool {
        self.at(self.position).is_some_and(|c| c.is_ascii_digit())
    }

    fn number(&mut self) -> Parsed<Rc<str>> {
        let start = self.position;
        if self.at(self.position) == Some('-') {
            self.position += 1;
        }
        if !self.digit() {
            return Err(self.error("expected digit in JSON number"));
        }
        let whole_start = self.position;
        if self.at(self.position) == Some('0') {
            self.position += 1;
            if self.digit() {
                return Err(self.error("leading zero in JSON number"));
            }
        } else {
            while self.digit() {
                self.position += 1;
            }
        }
        let whole_end = self.position;
        let (mut fraction_start, mut fraction_end) = (self.position, self.position);
        if self.at(self.position) == Some('.') {
            self.position += 1;
            if !self.digit() {
                return Err(self.error("expected digit after decimal point"));
            }
            fraction_start = self.position;
            while self.digit() {
                self.position += 1;
            }
            fraction_end = self.position;
        }
        if matches!(self.at(self.position), Some('e' | 'E')) {
            self.position += 1;
            let exponent_start = self.position;
            if matches!(self.at(self.position), Some('+' | '-')) {
                self.position += 1;
            }
            if !self.digit() {
                return Err(self.error("expected digit in JSON exponent"));
            }
            while self.digit() {
                self.position += 1;
            }
            // An exponent this short is in range whatever the digits before it.
            if self.position - exponent_start > 15 {
                let digits =
                    [&self.text[whole_start..whole_end], &self.text[fraction_start..fraction_end]].concat();
                self.exponent_fits(start, exponent_start, &digits, fraction_end - fraction_start)?;
            }
        }
        Ok(self.text[start..self.position].into())
    }

    /// Whether the exponent of the number at `start`, with the `fraction` last of its `digits` made whole and the
    /// zeros at their end taken out, is a machine integer.
    fn exponent_fits(&self, start: usize, exponent_start: usize, digits: &str, fraction: usize) -> Parsed<()> {
        let written = &self.text[exponent_start..self.position];
        let written = written.strip_prefix('+').unwrap_or(written);
        let written = BigInt::parse_bytes(written.as_bytes(), 10).expect("exponent digits");
        let digits = digits.trim_start_matches('0');
        let zeros = digits.len() - digits.trim_end_matches('0').len();
        let exponent = written - BigInt::from(fraction) + BigInt::from(zeros);
        if exponent.to_i64().is_none() {
            return Err(ParseError {
                offset: start,
                message: "JSON number exponent is outside supported range".into(),
                duplicate: None,
            });
        }
        Ok(())
    }

    fn literal(&mut self, word: &str) -> bool {
        let end = self.position + word.len();
        if end > self.source.len() || &self.source[self.position..end] != word.as_bytes() {
            return false;
        }
        self.position = end;
        true
    }
    fn member_name(&mut self, names: &mut Vec<Rc<str>>, seen: &mut HashSet<Rc<str>>) -> Parsed<()> {
        let offset = self.position;
        let name = self.name()?;
        let repeated = if names.len() < SCANNED_NAMES {
            names.iter().any(|earlier| Rc::ptr_eq(earlier, &name) || **earlier == *name)
        } else {
            if seen.is_empty() {
                seen.extend(names.iter().cloned());
            }
            !seen.insert(name.clone())
        };
        if repeated {
            return Err(ParseError {
                offset,
                message: format!("duplicate JSON member \"{name}\""),
                duplicate: Some(name.to_string()),
            });
        }
        self.skip_whitespace();
        if self.at(self.position) != Some(':') {
            return Err(self.error("expected colon after JSON member name"));
        }
        self.position += 1;
        names.push(name);
        Ok(())
    }
}
enum Frame {
    Array(Vec<u64>),
    Object {
        names: Vec<Rc<str>>,
        values: Vec<u64>,
        seen: HashSet<Rc<str>>,
    },
}
pub(super) fn parse(text: &str, maximum_depth: &BigInt) -> Parsed<(Vec<Node>, u64)> {
    let source = text.as_bytes();
    let mut p = Parser {
        source,
        text,
        position: 0,
        scratch: String::new(),
        recent: [const { None }; RECENT_NAMES],
    };
    // The program's limit, capped by the parser's own (inherited from the
    // recursive twin); both fail alike, at the value that is too deep. Taken
    // as a machine number once, not per value (#1012).
    let limit = if maximum_depth.sign() == num_bigint::Sign::Minus {
        0
    } else {
        maximum_depth.to_usize().unwrap_or(usize::MAX)
    }
    .min(MAXIMUM_DEPTH);
    let mut nodes = Vec::new();
    let mut stack = Vec::new();
    'value: loop {
        p.skip_whitespace();
        let depth = stack.len() + 1;
        if depth > limit {
            return Err(p.error("maximum JSON depth exceeded"));
        }
        let Some(ch) = p.at(p.position) else {
            return Err(p.error("expected JSON value"));
        };
        let node = match ch {
            '"' => Node::Text(p.string()?),
            '[' => {
                p.position += 1;
                p.skip_whitespace();
                if p.at(p.position) == Some(']') {
                    p.position += 1;
                    Node::Array(vec![])
                } else {
                    stack.push(Frame::Array(vec![]));
                    continue 'value;
                }
            }
            '{' => {
                p.position += 1;
                p.skip_whitespace();
                if p.at(p.position) == Some('}') {
                    p.position += 1;
                    Node::Object(Vec::new().into(), vec![])
                } else {
                    let mut names = Vec::new();
                    let mut seen = HashSet::new();
                    p.member_name(&mut names, &mut seen)?;
                    stack.push(Frame::Object {
                        names,
                        values: Vec::new(),
                        seen,
                    });
                    continue 'value;
                }
            }
            '-' | '0'..='9' => Node::Number(p.number()?),
            _ if p.literal("null") => Node::Null,
            _ if p.literal("false") => Node::Boolean(false),
            _ if p.literal("true") => Node::Boolean(true),
            _ => return Err(p.error("expected JSON value")),
        };
        let mut value = nodes.len() as u64;
        nodes.push(node);
        loop {
            p.skip_whitespace();
            let Some(parent) = stack.last_mut() else {
                if p.position != source.len() {
                    return Err(p.error("trailing input after JSON value"));
                }
                return Ok((nodes, value));
            };
            let closing = match parent {
                Frame::Array(values) => {
                    values.push(value);
                    ']'
                }
                Frame::Object { values, .. } => {
                    values.push(value);
                    '}'
                }
            };
            if p.at(p.position) == Some(closing) {
                p.position += 1;
                let node = match stack.pop().expect("parent") {
                    Frame::Array(values) => Node::Array(values),
                    Frame::Object { names, values, .. } => Node::Object(names.into(), values),
                };
                value = nodes.len() as u64;
                nodes.push(node);
                continue;
            }
            if p.at(p.position) != Some(',') {
                return Err(p.error(if closing == ']' {
                    "expected comma or closing bracket in JSON array"
                } else {
                    "expected comma or closing brace in JSON object"
                }));
            }
            p.position += 1;
            p.skip_whitespace();
            if p.at(p.position) == Some(closing) {
                return Err(p.error(if closing == ']' {
                    "trailing comma in JSON array"
                } else {
                    "trailing comma in JSON object"
                }));
            }
            if let Frame::Object { names, seen, .. } = parent {
                p.member_name(names, seen)?;
            }
            continue 'value;
        }
    }
}
