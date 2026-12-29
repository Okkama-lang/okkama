//! CSV (RFC 4180, #1714): a parser for whole texts and for streams, and the writer. `runtime/csv`'s natives
//! (`host/native_csv.rs`) use it.
//!
//! - **Grammar.** One delimiter and one quote, each one character; a quote inside a quoted field is doubled; a line
//!   ends with LF or CRLF, both at once if need be; a byte order mark before the first row is skipped. A quote
//!   inside a field that does not begin with one, text after a closing quote and a CR alone are failures.
//! - **Parsing** never looks at a byte twice, in whatever pieces the text comes, and never allocates by a promise of
//!   the input. A table holds the text of its rows once and the bounds of the fields in it; a field is copied when it
//!   is asked for.
//! - **Failures** name the byte offset, the line and the column. The rows before a failure stay in the table.
use memchr::{memchr, memchr_iter, memrchr};

/// How much a parser takes; every one is a number of bytes, rows or fields.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub total: usize,
    pub rows: usize,
    pub row: usize,
    pub columns: usize,
    pub field: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Quote,
    AfterQuote,
    Unclosed,
    Return,
    Encoding,
    Total,
    Rows,
    Row,
    Columns,
    Field,
}

impl Fault {
    /// Whether a limit was passed, rather than the text being wrong.
    pub fn limit(self) -> bool {
        matches!(self, Self::Total | Self::Rows | Self::Row | Self::Columns | Self::Field)
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Quote => "a quote inside a field that does not begin with one",
            Self::AfterQuote => "text after a closing quote",
            Self::Unclosed => "a quoted field is not closed",
            Self::Return => "a carriage return without a line feed",
            Self::Encoding => "the text is not UTF-8",
            Self::Total => "the text is too long",
            Self::Rows => "too many rows",
            Self::Row => "a row is too long",
            Self::Columns => "a row has too many fields",
            Self::Field => "a field is too long",
        }
    }
}

/// Where the text stops being CSV: the offset counts bytes from 0, the line and the column (in characters) from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    pub fault: Fault,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
}

/// A field's bounds in the text; its quotes are outside them.
#[derive(Debug, Clone, Copy)]
struct Span {
    start: u32,
    /// The top bit: the field has doubled quotes.
    end: u32,
}

const DOUBLED: u32 = 1 << 31;
/// The most bytes a table's text has, so that a span fits.
const MOST: usize = (DOUBLED - 1) as usize;

/// Rows read: the text they are in and the bounds of their fields.
#[derive(Debug, Default)]
pub struct Table {
    text: String,
    quote: Box<str>,
    fields: Vec<Span>,
    /// Past the last field of each row; a blank line has no fields.
    rows: Vec<u32>,
    pub failure: Option<Failure>,
}

impl Table {
    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    /// Rust memory it holds.
    pub fn footprint(&self) -> usize {
        self.text.capacity() + self.fields.capacity() * 8 + self.rows.capacity() * 4 + std::mem::size_of::<Self>()
    }

    fn bounds(&self, row: usize) -> (usize, usize) {
        let start = if row == 0 { 0 } else { self.rows[row - 1] as usize };
        (start, self.rows[row] as usize)
    }

    /// How many fields the row has; 0 for a blank line.
    pub fn width(&self, row: usize) -> usize {
        let (start, end) = self.bounds(row);
        end - start
    }

    /// The first row from `from` on that is not a blank line.
    pub fn filled(&self, from: usize) -> Option<usize> {
        (from..self.rows()).find(|row| self.width(*row) > 0)
    }

    /// The field, or none past the end of the row.
    pub fn field(&self, row: usize, column: usize) -> Option<std::borrow::Cow<'_, str>> {
        let (start, end) = self.bounds(row);
        (column < end - start).then(|| self.spanned(self.fields[start + column]))
    }

    pub fn fields(&self, row: usize) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
        let (start, end) = self.bounds(row);
        self.fields[start..end].iter().map(|span| self.spanned(*span))
    }

    fn spanned(&self, span: Span) -> std::borrow::Cow<'_, str> {
        let text = &self.text[span.start as usize..(span.end & !DOUBLED) as usize];
        if span.end & DOUBLED == 0 {
            return text.into();
        }
        text.replace(&format!("{0}{0}", self.quote), &self.quote).into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Before the first byte of a field.
    Start,
    Plain,
    Quoted,
    /// After a quote inside a quoted field: its end, or the first of two; the field's text ends at the offset.
    Closed(usize),
}

/// Reads rows from a text that comes whole or in pieces.
#[derive(Debug)]
pub struct Parser {
    delimiter: Box<str>,
    quote: Box<str>,
    limits: Limits,
    /// Bytes that end a run of plain text, or may.
    stops: [bool; 256],
    /// The text from the start of the unfinished row; checked UTF-8 up to `valid`.
    held: Vec<u8>,
    valid: usize,
    mode: Mode,
    /// Where the field at hand begins, and the next byte to look at.
    begin: usize,
    at: usize,
    doubled: bool,
    /// Where the row at hand begins in `held`, and its fields.
    row: usize,
    fields: Vec<Span>,
    /// Bytes, lines and rows before `held`.
    passed: usize,
    lines: usize,
    counted: usize,
    begun: bool,
    ended: bool,
    failure: Option<Failure>,
}

impl Parser {
    pub fn new(delimiter: &str, quote: &str, limits: Limits) -> Self {
        let mut stops = [false; 256];
        for byte in [delimiter.as_bytes()[0], quote.as_bytes()[0], b'\r', b'\n'] {
            stops[byte as usize] = true;
        }
        Self {
            delimiter: delimiter.into(),
            quote: quote.into(),
            limits,
            stops,
            held: Vec::new(),
            valid: 0,
            mode: Mode::Start,
            begin: 0,
            at: 0,
            doubled: false,
            row: 0,
            fields: Vec::new(),
            passed: 0,
            lines: 0,
            counted: 0,
            begun: false,
            ended: false,
            failure: None,
        }
    }

    /// The rows of a whole text.
    pub fn whole(mut self, text: &[u8]) -> Table {
        self.held.reserve_exact(text.len().min(MOST));
        self.piece(text, true)
    }

    /// The rows that `bytes` complete; no bytes end the text. After a failure or the end there are none, and the
    /// failure stays.
    pub fn feed(&mut self, bytes: &[u8]) -> Table {
        self.piece(bytes, bytes.is_empty())
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    fn piece(&mut self, bytes: &[u8], last: bool) -> Table {
        if self.ended || self.failure.is_some() {
            return Table { failure: self.failure, ..Table::default() };
        }
        let total = self.passed + self.held.len();
        let room = self.limits.total.saturating_sub(total).min(MOST - self.held.len().min(MOST));
        let cut = bytes.len() > room;
        self.held.extend_from_slice(&bytes[..bytes.len().min(room)]);
        let mut fault = None;
        match std::str::from_utf8(&self.held[self.valid..]) {
            Ok(_) => self.valid = self.held.len(),
            Err(error) => {
                self.valid += error.valid_up_to();
                // A character may go on in the next piece; at a limit the limit is what is wrong.
                if !cut && (last || error.error_len().is_some()) {
                    fault = Some((Fault::Encoding, self.valid));
                }
            }
        }
        if cut {
            fault = Some((Fault::Total, self.valid));
        }
        if !self.begun && (self.valid >= 3 || last || fault.is_some()) {
            self.begun = true;
            if self.held.starts_with("\u{feff}".as_bytes()) {
                (self.begin, self.at, self.row) = (3, 3, 3);
            }
        }
        let mut rows = Vec::new();
        let mut fields = std::mem::take(&mut self.fields);
        if self.begun {
            let whole = last && fault.is_none();
            if let Err(found) = self.scan(&mut fields, &mut rows, whole) {
                // What the scan found comes before the end of the text.
                fault = Some(found);
            }
        }
        if let Some((fault, at)) = fault {
            self.failure = Some(self.located(fault, at));
        }
        self.ended = last && self.failure.is_none();
        self.table(fields, rows)
    }

    /// Reads on to the end of the checked text; at the end of the whole text the last row ends without a line end.
    fn scan(&mut self, fields: &mut Vec<Span>, rows: &mut Vec<u32>, whole: bool) -> Result<(), (Fault, usize)> {
        let held = std::mem::take(&mut self.held);
        let result = self.scan_in(&held[..self.valid], fields, rows, whole);
        self.held = held;
        result
    }

    fn scan_in(
        &mut self,
        text: &[u8],
        fields: &mut Vec<Span>,
        rows: &mut Vec<u32>,
        whole: bool,
    ) -> Result<(), (Fault, usize)> {
        let delimiter: Box<str> = self.delimiter.clone();
        let quote: Box<str> = self.quote.clone();
        let (delimiter, quote) = (delimiter.as_bytes(), quote.as_bytes());
        // The first field of the row at hand.
        let mut first = rows.last().map_or(0, |end| *end as usize);
        loop {
            // The end of the field at hand, when the byte there ends it.
            let end = match self.mode {
                Mode::Start => {
                    if self.at == text.len() {
                        if whole && fields.len() > first {
                            self.at
                        } else {
                            return Ok(());
                        }
                    } else if text[self.at] == quote[0] && text[self.at..].starts_with(quote) {
                        self.at += quote.len();
                        self.begin = self.at;
                        self.mode = Mode::Quoted;
                        continue;
                    } else {
                        self.begin = self.at;
                        self.mode = Mode::Plain;
                        continue;
                    }
                }
                Mode::Plain => {
                    match text[self.at..].iter().position(|byte| self.stops[*byte as usize]) {
                        Some(run) => self.at += run,
                        None => self.at = text.len(),
                    }
                    self.at
                }
                Mode::Quoted => {
                    match memchr(quote[0], &text[self.at..]) {
                        Some(run) if text[self.at + run..].starts_with(quote) => {
                            self.mode = Mode::Closed(self.at + run);
                            self.at += run + quote.len();
                        }
                        Some(run) => self.at += run + 1,
                        None => {
                            self.at = text.len();
                            if whole {
                                return Err((Fault::Unclosed, self.begin - quote.len()));
                            }
                            return self.unfinished(self.at - self.begin, text.len());
                        }
                    }
                    continue;
                }
                Mode::Closed(end) => {
                    if text[self.at..].starts_with(quote) {
                        self.doubled = true;
                        self.at += quote.len();
                        self.mode = Mode::Quoted;
                        continue;
                    }
                    end
                }
            };
            let rest = &text[self.at..];
            // 0: the field ends; otherwise the row ends too, and its line end takes so many bytes.
            let (ends_row, taken) = match rest.first() {
                None if whole => (true, 0),
                None => return self.unfinished(end - self.begin, text.len()),
                Some(b'\n') => (true, 1),
                Some(b'\r') if rest.get(1) == Some(&b'\n') => (true, 2),
                Some(b'\r') if rest.len() == 1 && !whole => return self.unfinished(end - self.begin, text.len()),
                Some(b'\r') => return Err((Fault::Return, self.at)),
                Some(_) if rest.starts_with(delimiter) => (false, delimiter.len()),
                Some(_) if matches!(self.mode, Mode::Closed(_)) => return Err((Fault::AfterQuote, self.at)),
                Some(_) if rest.starts_with(quote) => return Err((Fault::Quote, self.at)),
                // The first byte of the delimiter or the quote, in another character.
                Some(_) => {
                    self.at += 1;
                    continue;
                }
            };
            if self.counted + rows.len() >= self.limits.rows && fields.len() == first {
                return Err((Fault::Rows, self.row));
            }
            // A blank line, or the end of the text after a line end.
            let blank = self.mode == Mode::Plain && ends_row && end == self.begin && fields.len() == first;
            if blank && taken == 0 {
                return Ok(());
            }
            if !blank {
                if end - self.begin > self.limits.field {
                    return Err((Fault::Field, self.begin));
                }
                if fields.len() - first >= self.limits.columns {
                    return Err((Fault::Columns, self.begin));
                }
                let doubled = if self.doubled { DOUBLED } else { 0 };
                fields.push(Span { start: self.begin as u32, end: end as u32 | doubled });
            }
            if self.at - self.row > self.limits.row {
                return Err((Fault::Row, self.row));
            }
            self.at += taken;
            self.begin = self.at;
            self.doubled = false;
            self.mode = Mode::Start;
            if ends_row {
                rows.push(fields.len() as u32);
                first = fields.len();
                self.row = self.at;
                if taken == 0 {
                    return Ok(());
                }
            }
        }
    }

    /// The text ends inside a row that goes on; what there is of it is held, so it is bounded now.
    fn unfinished(&self, field: usize, length: usize) -> Result<(), (Fault, usize)> {
        if field > self.limits.field {
            return Err((Fault::Field, self.begin));
        }
        if length - self.row > self.limits.row {
            return Err((Fault::Row, self.row));
        }
        Ok(())
    }

    fn located(&self, fault: Fault, at: usize) -> Failure {
        let before = &self.held[..at];
        let line = memrchr(b'\n', before).map_or(0, |end| end + 1);
        // Characters, not counting the byte order mark.
        let text = String::from_utf8_lossy(&before[line..]);
        let column = text.trim_start_matches('\u{feff}').chars().count() + 1;
        let line = self.lines + memchr_iter(b'\n', before).count() + 1;
        Failure { fault, offset: self.passed + at, line, column }
    }

    /// The finished rows with their text; the unfinished one stays.
    fn table(&mut self, mut fields: Vec<Span>, rows: Vec<u32>) -> Table {
        let failure = self.failure;
        let quote = self.quote.clone();
        if rows.is_empty() {
            self.fields = fields;
            return Table { quote, failure, ..Table::default() };
        }
        let finished = rows[rows.len() - 1] as usize;
        let start = self.row;
        let rest = self.held.split_off(start);
        let held = std::mem::replace(&mut self.held, rest);
        self.valid -= start;
        self.at -= start;
        self.begin -= start;
        if let Mode::Closed(end) = &mut self.mode {
            *end -= start;
        }
        self.row = 0;
        self.passed += start;
        self.lines += if self.ended { 0 } else { memchr_iter(b'\n', &held).count() };
        self.counted += rows.len();
        self.fields = fields[finished..]
            .iter()
            .map(|span| Span { start: span.start - start as u32, end: span.end - start as u32 })
            .collect();
        fields.truncate(finished);
        // The finished rows are inside the checked text and end between characters.
        let text = String::from_utf8(held).expect("the rows are checked UTF-8");
        Table { text, quote, fields, rows, failure }
    }
}

/// Rows as text. A field is quoted when it has the delimiter, the quote or a line end in it, when it is the only one
/// of its row and empty (or the row would read as a blank line), and when it begins the text with a byte order mark.
#[derive(Debug)]
pub struct Writer<'a> {
    out: String,
    delimiter: &'a str,
    quote: &'a str,
    ending: &'a str,
    stops: [bool; 256],
    width: usize,
    /// Where the only field of the row at hand is empty.
    lone: bool,
}

impl<'a> Writer<'a> {
    pub fn new(delimiter: &'a str, quote: &'a str, ending: &'a str) -> Self {
        let mut stops = [false; 256];
        for byte in [delimiter.as_bytes()[0], quote.as_bytes()[0], b'\r', b'\n'] {
            stops[byte as usize] = true;
        }
        Self { out: String::new(), delimiter, quote, ending, stops, width: 0, lone: false }
    }

    pub fn field(&mut self, value: &str) {
        if self.width > 0 {
            self.out.push_str(self.delimiter);
        }
        self.lone = self.width == 0 && value.is_empty();
        self.width += 1;
        // A stop byte alone may be a part of another character; quoting then does no harm to the value.
        let quoted = value.bytes().any(|byte| self.stops[byte as usize])
            || (self.out.is_empty() && value.starts_with('\u{feff}'));
        if !quoted {
            self.out.push_str(value);
            return;
        }
        self.out.push_str(self.quote);
        let mut rest = value;
        while let Some(at) = rest.find(self.quote) {
            let (before, after) = rest.split_at(at + self.quote.len());
            self.out.push_str(before);
            self.out.push_str(self.quote);
            rest = after;
        }
        self.out.push_str(rest);
        self.out.push_str(self.quote);
    }

    pub fn end_row(&mut self) {
        if self.lone {
            self.out.push_str(self.quote);
            self.out.push_str(self.quote);
        }
        self.out.push_str(self.ending);
        self.width = 0;
        self.lone = false;
    }

    pub fn finish(self) -> String {
        self.out
    }
}
