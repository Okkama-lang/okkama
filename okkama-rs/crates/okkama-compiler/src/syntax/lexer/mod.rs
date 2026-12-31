//! The Okkama lexer.
//!
//! [`lex`] turns a source text into tokens plus lexical diagnostics. It never
//! panics and always terminates: every loop iteration consumes at least one
//! character, and every scanner for a multi-character construct (strings,
//! chars, fenced strings, comments) stops at the end of the input.
//!
//! The scanner follows the reference lexer (`okkama-pl/lib/Okkama/Lexer.pm`)
//! token for token. Notable rules:
//!
//! * operators use longest match with one character of lookahead, e.g.
//!   `<=`/`<-`/`<<`, `..`/`..=`/`...`, `>`/`>=`/`>>`/`>>>`;
//! * `endl` is an exact alias for the string literal `"\n"`;
//! * identifiers are ASCII; any other character outside literals and
//!   comments is an "unexpected character" error;
//! * integer literals keep their digits as text (see
//!   [`IntLiteral`](crate::syntax::token::IntLiteral)); no literal is
//!   range-checked: decimal, `0x` and `0b` literals are exact values of any
//!   width (#1433);
//! * a fenced raw string keeps every character between its delimiters,
//!   carriage returns included (#310, superseding D-030's Go rule); a CR
//!   between tokens is whitespace.
//! * a regex literal (#1546) starts after `=~` or `!~`, where nothing else can stand, and at `qr/` or `qr{`
//!   anywhere; `m/` and `m{` right after `case` start one too (#1580); elsewhere `/` divides.
//! * a word list (#1566) starts at `qw/` or `qw{` anywhere, as `qr` does: `qw//` is the empty list, and a name
//!   `qw` divided or followed by a comment needs a space (`qw / 2`).
//!
//! After an error the lexer resynchronises locally (it finishes the current
//! literal or skips the bad character) so one mistake produces one
//! diagnostic instead of a cascade.

use crate::diagnostics::{Diagnostic, Fix};
use crate::source::Span;
use crate::syntax::regex::{self, RegexCommand, RegexLiteral};
use crate::syntax::token::{
    FloatLiteral, IntLiteral, Radix, StrLiteral, StringForm, Token, TokenKind, TokenValue,
};

#[cfg(test)]
mod tests;

/// The result of lexing one source text.
#[derive(Clone, Debug, Default)]
pub struct LexOutput {
    /// All tokens, always terminated by exactly one `Eof` token.
    pub tokens: Vec<Token>,
    /// Lexical errors in source order. Empty for a valid source.
    pub diagnostics: Vec<Diagnostic>,
    /// The text ends inside a fenced or an interpolated string, its substitution, or a block comment: more text
    /// may complete it (#1813).
    pub unfinished: bool,
}

impl LexOutput {
    pub fn has_errors(&self) -> bool {
        !self.diagnostics.is_empty()
    }
}

/// Lexes `text`.
///
/// Texts longer than `u32::MAX` bytes cannot be addressed by spans; callers
/// create a [`SourceFile`](crate::source::SourceFile) first, which rejects
/// such texts. For robustness the lexer reports them as a diagnostic too.
pub fn lex(text: &str) -> LexOutput {
    if u32::try_from(text.len()).is_err() {
        return LexOutput {
            tokens: vec![Token::new(TokenKind::Eof, Span::empty(0))],
            diagnostics: vec![Diagnostic::lexical(
                "Source text is too large (more than 4 GiB).",
                Span::empty(0),
            )],
            unfinished: false,
        };
    }
    let mut lexer = Lexer {
        text,
        bytes: text.as_bytes(),
        start: 0,
        pos: 0,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
        substitutions: Vec::new(),
        starts: None,
        unfinished: false,
    };
    lexer.run();
    LexOutput {
        tokens: lexer.tokens,
        diagnostics: lexer.diagnostics,
        unfinished: lexer.unfinished,
    }
}

/// A string literal's decoded scalars and where the source spells each one (#1221).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringScalars {
    /// The decoded value, as the literal's token carries it.
    pub value: String,
    /// Per scalar of `value`, the byte offset in the literal's text where its spelling starts (an escape starts at
    /// its backslash); empty for `endl`, which has no spelling per scalar.
    pub starts: Vec<u32>,
    /// The literal's closing delimiter: `"` or the closing triple backtick; empty for `endl`.
    pub close: Span,
}

/// The scalars of `literal`, the whole text of one string literal (`"…"`, a fenced raw string or `endl`), decoded
/// by the lexer's own scanner, which records where each scalar is spelled: a position in the decoded value maps
/// back to the source without a second unescape. `None` when `literal` is not exactly one valid string literal.
pub fn string_scalars(literal: &str) -> Option<StringScalars> {
    u32::try_from(literal.len()).ok()?;
    let mut lexer = Lexer {
        text: literal,
        bytes: literal.as_bytes(),
        start: 0,
        pos: 0,
        tokens: Vec::new(),
        diagnostics: Vec::new(),
        substitutions: Vec::new(),
        starts: Some(Vec::new()),
        unfinished: false,
    };
    lexer.run();
    let end = literal.len() as u32;
    let [token, eof] = lexer.tokens.as_slice() else { return None };
    if !lexer.diagnostics.is_empty() || eof.kind != TokenKind::Eof || token.span != Span::new(0, end) {
        return None;
    }
    let Some(TokenValue::Str(StrLiteral { value, form })) = &token.value else { return None };
    let starts = lexer.starts.unwrap_or_default();
    let close = match form {
        StringForm::Quoted => Span::new(end - 1, end),
        StringForm::Fenced => Span::new(end - 3, end),
        StringForm::Endl => return Some(StringScalars { value: value.clone(), starts: Vec::new(), close: Span::empty(end) }),
    };
    (starts.len() == value.chars().count()).then(|| StringScalars { value: value.clone(), starts, close })
}

struct Lexer<'a> {
    text: &'a str,
    bytes: &'a [u8],
    /// Start of the token being scanned.
    start: usize,
    /// Next unread byte.
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
    /// Opening brace and depth of ordinary blocks for each suspended backtick
    /// string. A stack, not recursion: hostile nesting reaches the parser's limit.
    substitutions: Vec<(Span, usize)>,
    /// Where each scalar of the last string literal is spelled, kept only for [`string_scalars`] (#1221).
    starts: Option<Vec<u32>>,
    /// [`LexOutput::unfinished`].
    unfinished: bool,
}

impl Lexer<'_> {
    fn run(&mut self) {
        while !self.at_end() {
            self.start = self.pos;
            self.scan_token();
        }
        if let Some(&(open, _)) = self.substitutions.last() {
            self.unfinished = true;
            // A missing brace can make the closing backtick look like the
            // start of another string. Point first to the unclosed brace.
            let at = self.diagnostics.partition_point(|error| error.span.start < open.start);
            self.diagnostics.insert(at, Diagnostic::lexical("Unclosed interpolation. Expect '}' after the expression.", open));
        }
        let end = self.offset(self.text.len());
        self.tokens
            .push(Token::new(TokenKind::Eof, Span::empty(end)));
    }

    // ----- cursor helpers -------------------------------------------------

    fn at_end(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    /// The byte at `pos`, or 0 at the end. Every byte the scanner dispatches
    /// on is ASCII, so byte-level lookahead is enough; multi-byte characters
    /// are only ever consumed as a whole by `advance_char`.
    fn peek(&self) -> u8 {
        self.bytes.get(self.pos).copied().unwrap_or(0)
    }

    fn peek_next(&self) -> u8 {
        self.bytes.get(self.pos + 1).copied().unwrap_or(0)
    }

    fn eat(&mut self, expected: u8) -> bool {
        if self.peek() == expected && !self.at_end() {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// Consumes and returns one complete character (`None` at the end).
    fn advance_char(&mut self) -> Option<char> {
        let ch = self.text[self.pos..].chars().next()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn offset(&self, index: usize) -> u32 {
        // `lex` rejected texts whose length does not fit into u32.
        index as u32
    }

    fn span_from(&self, start: usize) -> Span {
        Span::new(self.offset(start), self.offset(self.pos))
    }

    fn add(&mut self, kind: TokenKind) {
        let span = self.span_from(self.start);
        self.tokens.push(Token::new(kind, span));
    }

    fn add_value(&mut self, kind: TokenKind, value: TokenValue) {
        let span = self.span_from(self.start);
        self.tokens.push(Token {
            kind,
            span,
            value: Some(value),
        });
    }

    fn error(&mut self, message: impl Into<String>, span: Span) {
        self.diagnostics.push(Diagnostic::lexical(message, span));
    }

    /// A string literal's scalar was decoded from the spelling that starts at byte `at` ([`string_scalars`]).
    fn spelled_at(&mut self, at: usize) {
        if let Some(starts) = &mut self.starts {
            starts.push(at as u32);
        }
    }

    // ----- dispatch -------------------------------------------------------

    fn scan_token(&mut self) {
        use TokenKind as K;
        let byte = self.peek();
        if self.tokens.last().is_some_and(|token| matches!(token.kind, K::Matches | K::NotMatches)) && self.regex_operand() {
            return;
        }
        // #1580: a match case may be a regex, `case m/…/`; a name `m` divided there needs a space (`case m / 2`).
        if self.tokens.last().is_some_and(|token| token.kind == K::Case) && matches!(&self.bytes[self.pos..], [b'm', b'/' | b'{', ..]) {
            self.regex(self.pos + 1, RegexCommand::Match);
            return;
        }
        if !byte.is_ascii() {
            // Non-ASCII text is only valid inside literals and comments.
            let ch = self.advance_char().unwrap_or('\u{fffd}');
            let span = self.span_from(self.start);
            self.error(
                format!(
                    "Unexpected character {} (U+{:04X}).",
                    describe(ch),
                    ch as u32
                ),
                span,
            );
            return;
        }
        self.pos += 1;
        match byte {
            b'+' => self.add(K::Plus),
            b'-' => {
                let kind = if self.eat(b'>') { K::Arrow } else { K::Minus };
                self.add(kind);
            }
            b'*' => {
                let kind = if self.eat(b'*') { K::StarStar } else { K::Star };
                self.add(kind);
            }
            b'%' => self.add(K::Percent),
            b'@' => self.add(K::At),
            b'#' => self.add(K::Hash),
            b'&' => {
                let kind = if self.eat(b'&') { K::AmpAmp } else { K::Amp };
                self.add(kind);
            }
            b'|' => {
                let kind = if self.eat(b'|') { K::PipePipe } else { K::Pipe };
                self.add(kind);
            }
            b'~' => self.add(K::Tilde),
            b'/' => {
                if self.eat(b'/') {
                    self.line_comment();
                } else if self.eat(b'*') {
                    self.block_comment();
                } else {
                    self.add(K::Slash);
                }
            }
            b'"' => self.string(false),
            b'\'' => self.char_literal(),
            b'`' => {
                if self.bytes[self.pos..].starts_with(b"``") {
                    self.pos += 2;
                    self.fenced_string();
                } else {
                    self.add(K::InterpolationStart);
                    self.string(true);
                }
            }
            b'(' => self.add(K::LeftParen),
            b')' => self.add(K::RightParen),
            b'{' => {
                self.add(K::LeftBrace);
                if let Some((_, depth)) = self.substitutions.last_mut() {
                    *depth += 1;
                }
            }
            b'}' => {
                self.add(K::RightBrace);
                if let Some((_, depth)) = self.substitutions.last_mut() {
                    if *depth == 0 {
                        self.substitutions.pop();
                        self.string(true);
                    } else {
                        *depth -= 1;
                    }
                }
            }
            b'[' => self.add(K::LeftBracket),
            b']' => self.add(K::RightBracket),
            b';' => self.add(K::Semicolon),
            b',' => self.add(K::Comma),
            b'.' => {
                let kind = if self.eat(b'.') {
                    if self.eat(b'.') {
                        K::Ellipsis
                    } else if self.eat(b'=') {
                        K::DotDotEqual
                    } else {
                        K::DotDot
                    }
                } else {
                    K::Dot
                };
                self.add(kind);
            }
            b':' => {
                let kind = if self.eat(b':') {
                    K::DoubleColon
                } else {
                    K::Colon
                };
                self.add(kind);
            }
            b'?' => {
                let kind = if self.eat(b'?') {
                    K::Choice
                } else if self.eat(b'.') {
                    K::QuestionDot
                } else {
                    K::Question
                };
                self.add(kind);
            }
            b'^' => self.add(K::Caret),
            b'!' => {
                let kind = if self.eat(b'=') {
                    K::BangEqual
                } else if self.eat(b'~') {
                    K::NotMatches
                } else {
                    K::Bang
                };
                self.add(kind);
            }
            b'=' => {
                let kind = if self.eat(b'>') {
                    K::KeyArrow
                } else if self.eat(b'=') {
                    K::EqualEqual
                } else if self.eat(b'~') {
                    K::Matches
                } else {
                    K::Equal
                };
                self.add(kind);
            }
            b'<' => {
                // The order matters only for documentation: each alternative
                // looks at a different second character.
                let kind = if self.eat(b'=') {
                    K::LessEqual
                } else if self.eat(b'-') {
                    K::StreamWrite
                } else if self.eat(b'<') {
                    K::ShiftLeft
                } else {
                    K::Less
                };
                self.add(kind);
            }
            b'>' => {
                // `>>` and `>>>` stay single tokens here; the type parser
                // splits them when it closes nested generic argument lists.
                let kind = if self.eat(b'=') {
                    K::GreaterEqual
                } else if self.eat(b'>') {
                    if self.eat(b'>') {
                        K::ShiftUnsigned
                    } else {
                        K::ShiftRight
                    }
                } else {
                    K::Greater
                };
                self.add(kind);
            }
            b' ' | b'\r' | b'\t' | b'\n' => {}
            b'0'..=b'9' => self.number(byte),
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.word(),
            b'\\' if self.lone_regex() => {}
            // #1570: leave an adjacent boolean operator to the normal scanner.
            b'$' if self.peek() == b'&' && self.peek_next() == b'&' => self.add(K::Dollar),
            b'$' if self.peek().is_ascii_alphanumeric() || matches!(self.peek(), b'_' | b'&' | b'{') => self.dollar(),
            b'$' => self.add(K::Dollar), // #1570: literals have their own scanners.
            other => {
                let span = self.span_from(self.start);
                self.error(
                    format!(
                        "Unexpected character {} (U+{:04X}).",
                        describe(other as char),
                        other
                    ),
                    span,
                );
            }
        }
    }

    // ----- regexes ----------------------------------------------------------

    /// What stands after `=~` or `!~`: a regex literal, or a mistake worth a name. `false` leaves the text to the
    /// ordinary rules and the parser.
    fn regex_operand(&mut self) -> bool {
        let rest = &self.bytes[self.pos..];
        let word = rest.iter().take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_').count();
        let Some(&delimiter) = rest.get(word) else { return false };
        let open = self.pos + word;
        match (&rest[..word], delimiter) {
            (b"", b'/') if !matches!(rest.get(1), Some(b'/' | b'*')) => {
                let found = regex::scan(self.text, self.pos, open, RegexCommand::Match);
                self.pos = found.end;
                let span = self.span_from(self.start);
                self.diagnostics.push(regex::no_command(found.literal.as_ref(), span));
                self.refused_regex(RegexCommand::Match);
            }
            (b"m", b'/' | b'{') => self.regex(open, RegexCommand::Match),
            (b"s", b'/' | b'{') => self.regex(open, RegexCommand::Substitute),
            (b"tr" | b"y", b'/' | b'{') => {
                self.pos = regex::resume(self.text, open + 1);
                let span = Span::new(self.offset(self.start), self.offset(open + 1));
                let message = "There is no tr/…/…/. Letters change case with upper() and lower(); s/…/…/g replaces what a pattern matches.";
                self.error(message, span);
                self.refused_regex(RegexCommand::Match);
            }
            (b"m" | b"s" | b"qr", b'!' | b'#' | b'|' | b',' | b'(' | b'[' | b'<' | b'"' | b'\'' | b'@' | b'%') => {
                let (end, fix) = regex::other_delimiter(self.text, self.start, open);
                self.pos = end;
                let span = Span::new(self.offset(self.start), self.offset(open + 1));
                self.diagnostics.push(regex::wrong_delimiter(span, fix));
                self.refused_regex(RegexCommand::Match);
            }
            _ => return false,
        }
        true
    }

    /// The literal of `command`, whose delimiter is at byte `open`.
    fn regex(&mut self, open: usize, command: RegexCommand) {
        let found = regex::scan(self.text, self.start, open, command);
        self.pos = found.end;
        self.diagnostics.extend(found.problem);
        match found.literal {
            Some(literal) => self.add_value(TokenKind::Regex, TokenValue::Regex(Box::new(literal))),
            None => self.refused_regex(command),
        }
    }

    /// `qw/…/` or `qw{…}` (#1566), whose delimiter is at byte `open`: the words between the delimiters, split on
    /// runs of ASCII whitespace. Only the delimiter and the backslash are escaped: `\/` in slashes, `\{` and `\}`
    /// in braces, `\\` in both; any other backslash stays as it is. Braces may nest in pairs, as in `m{…}`. Nothing
    /// else is read: no interpolation, quotes or comments.
    fn word_list(&mut self, open: usize) {
        let braces = self.bytes[open] == b'{';
        let close = if braces { b'}' } else { b'/' };
        let mut words = Vec::new();
        let mut word = String::new();
        let mut depth = 0usize;
        let mut at = open + 1;
        let end = loop {
            let Some(&byte) = self.bytes.get(at) else { break None };
            match byte {
                b'\\' => match self.bytes.get(at + 1).copied() {
                    Some(b'\\') => {
                        word.push('\\');
                        at += 2;
                    }
                    Some(b'/') if !braces => {
                        word.push('/');
                        at += 2;
                    }
                    Some(escaped @ (b'{' | b'}')) if braces => {
                        word.push(escaped as char);
                        at += 2;
                    }
                    _ => {
                        word.push('\\');
                        at += 1;
                    }
                },
                b'{' if braces => {
                    depth += 1;
                    word.push('{');
                    at += 1;
                }
                b'}' if braces && depth > 0 => {
                    depth -= 1;
                    word.push('}');
                    at += 1;
                }
                _ if byte == close => break Some(at),
                _ if byte.is_ascii_whitespace() => {
                    if !word.is_empty() {
                        words.push(std::mem::take(&mut word));
                    }
                    at += 1;
                }
                _ => {
                    let scalar = self.text[at..].chars().next().unwrap_or('\u{fffd}');
                    word.push(scalar);
                    at += scalar.len_utf8();
                }
            }
        };
        match end {
            Some(close_at) => {
                if !word.is_empty() {
                    words.push(word);
                }
                self.pos = close_at + 1;
            }
            None => {
                let closing = if braces { "}" } else { "/" };
                let span = Span::new(self.offset(self.start), self.offset(open + 1));
                self.error(format!("The word list has no closing \"{closing}\"."), span);
                // Resume after the line that opened it, so one mistake makes one diagnostic.
                self.pos = self.text[open..].find('\n').map_or(self.bytes.len(), |line| open + line);
                words.clear();
            }
        }
        self.add_value(TokenKind::WordList, TokenValue::Words(words));
    }

    /// The token of a literal with a mistake, which is reported.
    fn refused_regex(&mut self, command: RegexCommand) {
        let literal = RegexLiteral::refused(command, self.span_from(self.start));
        self.add_value(TokenKind::Regex, TokenValue::Regex(Box::new(literal)));
    }

    /// `$1`, `$name`: a habit of other languages.
    fn dollar(&mut self) {
        let digit = matches!(self.peek(), b'0'..=b'9' | b'&');
        if matches!(self.peek(), b'&' | b'{') {
            self.pos += 1;
        }
        while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
            self.pos += 1;
        }
        if self.text[self.start..].starts_with("${") && self.peek() == b'}' {
            self.pos += 1;
        }
        let span = self.span_from(self.start);
        let written = &self.text[self.start..self.pos];
        if digit {
            let message = format!(
                "There is no {written}. A group with a name is a variable: if text =~ m/(?<name>…)/ {{ … name … }}. The text of a single group is the value of the match: text =~ m/(…)/ else \"\"."
            );
            self.error(message, span);
            return self.refused_name();
        }
        let name = written.trim_matches(['$', '{', '}']).to_string();
        let message = format!("A variable is written without \"$\". Write: {name}");
        self.diagnostics.push(Diagnostic::lexical(message, span).fixed_by(Some(Fix { span, text: name })));
        self.refused_name();
    }

    /// A value in the place of a refused name, so that the mistake has no echo in the parser.
    fn refused_name(&mut self) {
        self.add_value(TokenKind::String, TokenValue::Str(StrLiteral { value: String::new(), form: StringForm::Quoted }));
    }

    /// `if m/\d+/ {`: a match without a text reads as a division by `m` until its first backslash, which is here.
    fn lone_regex(&mut self) -> bool {
        let line = self.text[..self.start].rfind('\n').map_or(0, |at| at + 1);
        let tokens = self.tokens.iter().rev().take_while(|token| token.span.start as usize >= line);
        let pairs: Vec<&Token> = tokens.collect();
        let Some(command) = pairs.windows(2).rev().find_map(|pair| {
            let [slash, word] = pair else { return None };
            let named = matches!(&self.text[word.span.start as usize..word.span.end as usize], "m" | "s");
            (slash.kind == TokenKind::Slash && named && word.span.end == slash.span.start).then_some(word.span.start)
        }) else {
            return false;
        };
        let found = regex::without_text(self.text, command as usize);
        while self.tokens.last().is_some_and(|token| token.span.start >= command) {
            self.tokens.pop();
        }
        self.start = command as usize;
        self.pos = found.end.max(self.pos);
        self.diagnostics.push(found.into_lexical());
        self.refused_regex(RegexCommand::Quote);
        true
    }

    // ----- comments -------------------------------------------------------

    fn line_comment(&mut self) {
        // The newline itself is left for the main loop.
        match self.bytes[self.pos..].iter().position(|&b| b == b'\n') {
            Some(length) => self.pos += length,
            None => self.pos = self.bytes.len(),
        }
    }

    fn block_comment(&mut self) {
        // Block comments do not nest: the first `*/` closes the comment.
        match find(&self.bytes[self.pos..], b"*/") {
            Some(length) => self.pos += length + 2,
            None => {
                self.pos = self.bytes.len();
                let span = self.span_from(self.start);
                self.error("Unterminated block comment.", span);
                self.unfinished = true;
            }
        }
    }

    // ----- numbers ----------------------------------------------------------

    fn number(&mut self, first: u8) {
        if first == b'0' && matches!(self.peek(), b'o' | b'O') {
            self.octal_number();
            return;
        }
        if first == b'0' && matches!(self.peek(), b'b' | b'B' | b'x' | b'X') {
            self.based_number();
            return;
        }
        self.pos = self.start;
        let (whole, mut valid) = self.digit_groups();

        // A float needs digits after the dot; `1.` and `1.x` leave the dot
        // for member access and ranges (`1..2`).
        let fraction = if self.peek() == b'.' && self.peek_next().is_ascii_digit() {
            self.pos += 1;
            let (fraction, groups) = self.digit_groups();
            valid &= groups;
            Some(fraction)
        } else {
            None
        };
        // `1e5`, `1.5E-3`, `2e+10`: an exponent makes a float (#57). It
        // needs a digit after `e` or after its sign; `1e_5` and `1.e5` are
        // not exponents.
        let exponent = if matches!(self.peek(), b'e' | b'E')
            && (self.peek_next().is_ascii_digit()
                || (matches!(self.peek_next(), b'+' | b'-')
                    && self.bytes.get(self.pos + 2).is_some_and(u8::is_ascii_digit)))
        {
            self.pos += 1;
            let sign = if matches!(self.peek(), b'+' | b'-') {
                self.pos += 1;
                self.text[self.pos - 1..self.pos].to_string()
            } else {
                String::new()
            };
            let (digits, groups) = self.digit_groups();
            valid &= groups;
            Some(sign + &digits)
        } else {
            None
        };
        let span = self.span_from(self.start);
        let text = self.text[self.start..self.pos].to_string();
        if !valid {
            let kind = if fraction.is_some() || exponent.is_some() { "float" } else { "integer" };
            self.error(
                format!("Invalid {kind} literal {text}: `_` may only separate two digits."),
                span,
            );
        }
        match (fraction, exponent) {
            (None, None) => self.add_value(
                TokenKind::Int,
                TokenValue::Int(IntLiteral {
                    radix: Radix::Decimal,
                    digits: whole,
                }),
            ),
            (fraction, exponent) => self.add_value(
                TokenKind::Float,
                TokenValue::Float(Box::new(FloatLiteral {
                    whole,
                    fraction: fraction.unwrap_or_else(|| "0".to_string()),
                    exponent: exponent.unwrap_or_default(),
                })),
            ),
        }
    }

    /// Consumes a run of `[0-9]` digits and `_` separators that starts with a
    /// digit; returns the digits and whether every `_` sits between two
    /// digits. `1__0` and `1_` are one malformed literal, not a number
    /// followed by the identifier `__0` or `_`.
    fn digit_groups(&mut self) -> (String, bool) {
        let mut digits = String::new();
        let mut valid = true;
        while self.peek().is_ascii_digit() || self.peek() == b'_' {
            let byte = self.peek();
            if byte == b'_' {
                valid &= self.peek_next().is_ascii_digit();
            } else {
                digits.push(byte as char);
            }
            self.pos += 1;
        }
        (digits, valid)
    }

    fn based_number(&mut self) {
        let marker = self.peek();
        self.pos += 1;
        // Like the reference lexer, consume the whole alphanumeric run first
        // and validate it afterwards, so `0b102` or `0xFG` is one bad token.
        while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
            self.pos += 1;
        }
        let text = &self.text[self.start..self.pos];
        let body = &text[2..];
        let (radix, valid_digit): (Radix, fn(u8) -> bool) = match marker {
            b'b' | b'B' => (Radix::Binary, |b| b == b'0' || b == b'1'),
            _ => (Radix::Hexadecimal, |b: u8| b.is_ascii_hexdigit()),
        };
        // `digit+ ( "_" digit+ )*`: no leading, trailing or doubled `_`.
        let well_formed = !body.is_empty()
            && body
                .split('_')
                .all(|group| !group.is_empty() && group.bytes().all(valid_digit));
        // `0x1.5` is not a based float; reject it instead of lexing `.5`.
        let float_like = self.peek() == b'.' && self.peek_next().is_ascii_digit();
        let digits: String = body.chars().filter(|&c| c != '_').collect();
        let literal = IntLiteral { radix, digits };
        let span = self.span_from(self.start);
        // Based literals are exact `int` values of any width, like decimal
        // ones (owner, 2026-12-07, #1433); only bitwise operations keep their
        // 64-bit window, at run time.
        if !well_formed || float_like {
            let text = text.to_string();
            self.error(format!("Invalid integer literal {text}."), span);
        }
        self.add_value(TokenKind::Int, TokenValue::Int(literal));
    }

    /// `0o17`: there are no octal literals (only `0b` and `0x`), but a reader
    /// may expect one, so the whole run is one bad literal at its own place,
    /// as `0b102` is, and the message gives the value in a form that exists
    /// (#968), instead of `0` followed by the identifier `o17`.
    fn octal_number(&mut self) {
        self.pos += 1;
        while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
            self.pos += 1;
        }
        let text = self.text[self.start..self.pos].to_string();
        let body = &text[2..];
        let well_formed = !body.is_empty()
            && body
                .split('_')
                .all(|group| !group.is_empty() && group.bytes().all(|b| (b'0'..=b'7').contains(&b)));
        let digits: String = body.chars().filter(|&c| c != '_').collect();
        let value = well_formed
            .then(|| i64::from_str_radix(&digits, 8).ok())
            .flatten();
        let span = self.span_from(self.start);
        let message = match value {
            Some(value) => format!(
                "Invalid integer literal {text}: octal literals are not supported; write {value} or 0x{value:X}."
            ),
            None => format!("Invalid integer literal {text}: octal literals are not supported."),
        };
        self.error(message, span);
        self.add_value(
            TokenKind::Int,
            TokenValue::Int(IntLiteral {
                radix: Radix::Decimal,
                digits: value.unwrap_or(0).to_string(),
            }),
        );
    }

    // ----- strings and chars -------------------------------------------------

    /// Decode a quoted string, or the text after an opening backtick or a
    /// substitution. The main scanner handles the expression, so braces in
    /// comments, regexes and other literals never affect the block depth.
    fn string(&mut self, interpolated: bool) {
        let mut value = String::new();
        let mut valid = true;
        if let Some(starts) = &mut self.starts {
            starts.clear();
        }
        loop {
            if self.at_end() {
                let span = self.span_from(self.start);
                if interpolated {
                    self.error("Unterminated interpolated string. Expect a closing backtick.", span);
                    self.unfinished = true;
                } else {
                    self.error("Unterminated string.", span);
                }
                return;
            }
            match self.peek() {
                brace @ (b'{' | b'}') if interpolated && self.peek_next() == brace => {
                    value.push(brace as char);
                    self.pos += 2;
                }
                b'}' if interpolated => {
                    let at = self.pos;
                    self.pos += 1;
                    self.error("Unmatched '}' in interpolated string. Write '}}' for a literal brace.", self.span_from(at));
                }
                delimiter @ (b'`' | b'{') if interpolated => {
                    self.start += 1; // exclude the preceding backtick or closing brace
                    if self.start < self.pos {
                        self.add_value(TokenKind::InterpolationText, TokenValue::Str(StrLiteral { value, form: StringForm::Quoted }));
                    }
                    self.start = self.pos;
                    self.pos += 1;
                    if delimiter == b'{' {
                        self.substitutions.push((self.span_from(self.start), 0));
                        self.add(TokenKind::LeftBrace);
                    } else {
                        self.add(TokenKind::InterpolationEnd);
                    }
                    return;
                }
                b'"' if !interpolated => {
                    self.pos += 1;
                    if valid {
                        self.add_value(
                            TokenKind::String,
                            TokenValue::Str(StrLiteral {
                                value,
                                form: StringForm::Quoted,
                            }),
                        );
                    }
                    return;
                }
                b'\\' => {
                    let escape_start = self.pos;
                    self.pos += 1;
                    match self.advance_char() {
                        None => {
                            let span = self.span_from(escape_start);
                            self.error("Unfinished escape sequence in string literal.", span);
                            return;
                        }
                        Some('u') => match self.unicode_escape() {
                            Ok(decoded) => {
                                value.push(decoded);
                                self.spelled_at(escape_start);
                            }
                            Err(problem) => {
                                valid = false;
                                let span = self.span_from(escape_start);
                                self.error(format!("{problem} in string literal."), span);
                            }
                        },
                        Some('`') if interpolated => value.push('`'),
                        Some(escape) => match decode_escape(escape, '"') {
                            Some(decoded) => {
                                value.push(decoded);
                                self.spelled_at(escape_start);
                            }
                            None => {
                                // Keep scanning to the closing quote so the
                                // rest of the literal is not lexed as code.
                                valid = false;
                                let span = self.span_from(escape_start);
                                self.error(
                                    format!(
                                        "Unknown escape sequence \\{escape} in string literal."
                                    ),
                                    span,
                                );
                            }
                        },
                    }
                }
                // Quoted strings may span lines; newlines are kept verbatim.
                _ => {
                    let at = self.pos;
                    if let Some(ch) = self.advance_char() {
                        value.push(ch);
                        self.spelled_at(at);
                    }
                }
            }
        }
    }

    fn char_literal(&mut self) {
        let mut value = String::new();
        let mut valid = true;
        loop {
            if self.at_end() {
                let span = self.span_from(self.start);
                self.error("Unterminated char.", span);
                return;
            }
            match self.peek() {
                b'\'' => {
                    self.pos += 1;
                    if !valid {
                        return;
                    }
                    // Escapes are decoded before the one-character rule, so
                    // '\n' is one character and 'ab' is two.
                    let mut chars = value.chars();
                    match (chars.next(), chars.next()) {
                        (Some(ch), None) => self.add_value(TokenKind::Char, TokenValue::Char(ch)),
                        _ => {
                            let span = self.span_from(self.start);
                            self.error("Char literal must contain exactly one character.", span);
                        }
                    }
                    return;
                }
                b'\n' => {
                    // The newline is left for the main loop: the next line
                    // lexes normally.
                    let span = self.span_from(self.start);
                    self.error("Unterminated char.", span);
                    return;
                }
                b'\\' => {
                    let escape_start = self.pos;
                    self.pos += 1;
                    match self.advance_char() {
                        None => {
                            let span = self.span_from(escape_start);
                            self.error("Unfinished escape sequence in char literal.", span);
                            return;
                        }
                        Some('u') => match self.unicode_escape() {
                            Ok(decoded) => value.push(decoded),
                            Err(problem) => {
                                valid = false;
                                let span = self.span_from(escape_start);
                                self.error(format!("{problem} in char literal."), span);
                            }
                        },
                        Some(escape) => match decode_escape(escape, '\'') {
                            Some(decoded) => value.push(decoded),
                            None => {
                                valid = false;
                                let span = self.span_from(escape_start);
                                self.error(
                                    format!("Unknown escape sequence \\{escape} in char literal."),
                                    span,
                                );
                            }
                        },
                    }
                }
                _ => {
                    if let Some(ch) = self.advance_char() {
                        value.push(ch);
                    }
                }
            }
        }
    }

    /// Decodes the rest of `\u{HEX}` after the `u`: one to six hexadecimal
    /// digits naming a Unicode scalar value. Only the braces and the digits
    /// are consumed, so a malformed escape never swallows the closing quote.
    fn unicode_escape(&mut self) -> Result<char, String> {
        const MALFORMED: &str = "Unicode escape must be \\u{HEX} with 1 to 6 hexadecimal digits";
        if !self.eat(b'{') {
            return Err(MALFORMED.into());
        }
        let digits_start = self.pos;
        while self.peek().is_ascii_hexdigit() {
            self.pos += 1;
        }
        let digits = &self.text[digits_start..self.pos];
        if digits.is_empty() || digits.len() > 6 || !self.eat(b'}') {
            return Err(MALFORMED.into());
        }
        let code = u32::from_str_radix(digits, 16).expect("hexadecimal digits");
        char::from_u32(code)
            .ok_or_else(|| format!("Unicode escape \\u{{{digits}}} is not a Unicode scalar value"))
    }

    fn fenced_string(&mut self) {
        let content_start = self.pos;
        // The first following exact triple backtick closes the literal.
        match find(&self.bytes[self.pos..], b"```") {
            Some(length) => {
                let content = &self.text[content_start..content_start + length];
                self.pos = content_start + length + 3;
                // Every character is kept, CR included (#310).
                let value = content.to_string();
                if let Some(starts) = &mut self.starts {
                    starts.clear();
                    starts.extend(content.char_indices().map(|(at, _)| (content_start + at) as u32));
                }
                self.add_value(
                    TokenKind::String,
                    TokenValue::Str(StrLiteral {
                        value,
                        form: StringForm::Fenced,
                    }),
                );
            }
            None => {
                self.pos = self.bytes.len();
                let span = self.span_from(self.start);
                self.error("Unterminated fenced raw string.", span);
                self.unfinished = true;
            }
        }
    }

    // ----- words --------------------------------------------------------------

    fn word(&mut self) {
        while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
            self.pos += 1;
        }
        let text = &self.text[self.start..self.pos];
        if text == "qr" && matches!(self.peek(), b'/' | b'{') {
            self.regex(self.pos, RegexCommand::Quote);
            return;
        }
        if text == "qw" && matches!(self.peek(), b'/' | b'{') {
            self.word_list(self.pos);
            return;
        }
        if text == "endl" {
            self.add_value(
                TokenKind::String,
                TokenValue::Str(StrLiteral {
                    value: "\n".to_string(),
                    form: StringForm::Endl,
                }),
            );
            return;
        }
        let kind = TokenKind::keyword(text).unwrap_or(TokenKind::Identifier);
        self.add(kind);
    }
}

/// Decodes the character after a backslash. `quote` is the delimiter of the
/// literal being scanned (`"` for strings, `'` for chars); the other quote
/// character is not an escape.
fn decode_escape(escape: char, quote: char) -> Option<char> {
    match escape {
        'n' => Some('\n'),
        'r' => Some('\r'),
        't' => Some('\t'),
        '\\' => Some('\\'),
        c if c == quote => Some(c),
        _ => None,
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn describe(ch: char) -> String {
    if ch.is_control() || ch.is_whitespace() {
        format!("{:?}", ch)
    } else {
        format!("\"{ch}\"")
    }
}
