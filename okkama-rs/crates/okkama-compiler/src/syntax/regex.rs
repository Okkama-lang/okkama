//! Regex literals (#1546): `m/…/`, `s/…/…/` and `qr/…/`, each also with braces (`m{…}`, `s{…}{…}`, `qr{…}`).
//!
//! The lexer says where a literal starts; [`scan`] finds its end, checks its flags, its pattern (with the runtime's
//! own parser, `okkama_runtime_core::regex_dialect`) and its replacement. What it refuses it explains, and where the
//! program's own text can be mended it says how: the message ends with the text to write, and the diagnostic carries
//! it as a [`Fix`] for editors.

use okkama_runtime_core::regex_dialect;

use crate::diagnostics::{Diagnostic, Fix};
use crate::source::Span;

mod explain;
#[cfg(test)]
mod tests;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum RegexCommand {
    /// `m/…/`
    Match,
    /// `s/…/…/`
    Substitute,
    /// `qr/…/`
    Quote,
}

impl RegexCommand {
    pub fn as_str(self) -> &'static str {
        match self {
            RegexCommand::Match => "m",
            RegexCommand::Substitute => "s",
            RegexCommand::Quote => "qr",
        }
    }
}

/// The flags: one bit each.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RegexFlags(u8);

impl RegexFlags {
    /// Each flag's letter, in the order of the runtime's codes (std/regex.ok, `RegexFlag`); `g` is the last
    /// one and belongs to the command, not to the pattern.
    const LETTERS: &'static [u8; 6] = b"aimsxg";
    const GLOBAL: u8 = 1 << 5;

    pub fn global(self) -> bool {
        self.0 & Self::GLOBAL != 0
    }

    fn verbose(self) -> bool {
        self.0 & (1 << 4) != 0
    }

    /// The pattern's flags as the runtime's bits: 1 ASCII, 2 ignore case, 4 multiline, 8 dot all, 16 verbose.
    pub fn bits(self) -> u8 {
        self.0 & !Self::GLOBAL
    }
}

/// A capturing group of a pattern.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RegexGroup {
    pub name: Option<String>,
    /// Every match has it: its text is a `string`, otherwise a `Maybe<string>`.
    pub always: bool,
    /// The name, or the opening parenthesis of a group without one.
    pub span: Span,
}

/// A piece of a replacement.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ReplacementPart {
    Text(String),
    /// The text of a group, counted from one; zero is the whole match.
    Group(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RegexLiteral {
    pub command: RegexCommand,
    /// Written between braces.
    pub braces: bool,
    /// The pattern as written.
    pub pattern: String,
    pub pattern_span: Span,
    /// The replacement of `s/…/…/`: as written, where, and its pieces.
    pub replacement: Option<(String, Span, Vec<ReplacementPart>)>,
    pub flags: RegexFlags,
    /// The flags as written.
    pub letters: String,
    pub groups: Vec<RegexGroup>,
    pub span: Span,
}

impl RegexLiteral {
    /// Stands for a refused literal, so that the mistake has no echo in the parser.
    pub(super) fn refused(command: RegexCommand, span: Span) -> Self {
        Self {
            command,
            braces: false,
            pattern: String::new(),
            pattern_span: span,
            replacement: None,
            flags: RegexFlags::default(),
            letters: String::new(),
            groups: Vec::new(),
            span,
        }
    }

    pub fn named(&self) -> impl Iterator<Item = &RegexGroup> {
        self.groups.iter().filter(|group| group.name.is_some())
    }

    /// The value of a match is the text of its one group.
    pub fn gives_text(&self) -> bool {
        matches!(&self.groups[..], [group] if group.name.is_none())
    }

    /// This literal with another pattern, command or flags, as it would be written.
    fn spelled(&self, command: RegexCommand, pattern: &str, letters: &str) -> String {
        let replacement = self.replacement.as_ref().map(|(text, ..)| text.as_str());
        spell(command, self.braces, pattern, replacement, letters)
    }

    /// The literal as written.
    pub fn text(&self) -> String {
        self.spelled(self.command, &self.pattern, &self.letters)
    }

    /// The same pattern and flags under `m`.
    pub fn as_match(&self) -> String {
        spell(RegexCommand::Match, self.braces, &self.pattern, None, &self.letters)
    }

    /// `pattern` under `m` with the flags of this literal.
    pub fn as_match_of(&self, pattern: &str) -> String {
        spell(RegexCommand::Match, self.braces, pattern, None, &self.letters)
    }

    /// This pattern replaced by the plain text `by`.
    pub fn as_substitution(&self, by: &str, every: bool) -> String {
        spell(RegexCommand::Substitute, self.braces, &self.pattern, Some(by), &format!("{}{}", self.letters, if every { "g" } else { "" }))
    }

    /// The whole pattern as one group.
    pub fn captured(&self) -> String {
        self.spelled(self.command, &format!("({})", self.pattern), &self.letters)
    }

    /// The pattern without the name of its one group.
    pub fn unnamed(&self) -> String {
        let name = self.groups[0].name.as_deref().unwrap_or_default();
        self.spelled(self.command, &self.pattern.replacen(&format!("(?<{name}>"), "(", 1), &self.letters)
    }

    /// The same pattern under `qr`, where `g` has no place.
    pub fn as_quote(&self) -> String {
        spell(RegexCommand::Quote, self.braces, &self.pattern, None, &self.letters.replace('g', ""))
    }

    pub fn without_flag(&self, flag: char) -> String {
        self.spelled(self.command, &self.pattern, &self.letters.replace(flag, ""))
    }

    pub fn with_flag(&self, flag: char) -> String {
        self.spelled(self.command, &self.pattern, &format!("{}{flag}", self.letters))
    }

    /// The literal with its unnamed groups only grouping, or without their parentheses where nothing needs them.
    pub fn without_captures(&self) -> String {
        let chars: Vec<char> = self.pattern.chars().collect();
        let mut skipped = Vec::new();
        let mut out = String::new();
        let mut openings = self.openings().into_iter().filter(|(index, _)| self.groups[*index].name.is_none());
        let mut next = openings.next();
        for (at, ch) in chars.iter().enumerate() {
            if next.is_some_and(|(_, start)| start == at) {
                next = openings.next();
                match explain::closing(&chars, at) {
                    Some(end) if explain::plain_group(&chars, at, end) => skipped.push(end),
                    _ => out.push_str("(?:"),
                }
                continue;
            }
            if !skipped.contains(&at) {
                out.push(*ch);
            }
        }
        self.spelled(self.command, &out, &self.letters)
    }

    /// The literal with a name for every unnamed group: `value` for a single one, else `first`, `second`, ….
    pub fn with_names(&self) -> String {
        let mut names = if self.groups.len() == 1 { vec!["value"] } else { vec!["first", "second", "third", "fourth", "fifth"] };
        names.retain(|name| self.groups.iter().all(|group| group.name.as_deref() != Some(name)));
        let mut names = names.into_iter().map(str::to_string).chain((6..).map(|index| format!("group{index}")));
        let openings = self.openings();
        let mut out = String::new();
        for (at, ch) in self.pattern.chars().enumerate() {
            out.push(ch);
            if openings.iter().any(|(index, start)| *start == at && self.groups[*index].name.is_none()) {
                out.push_str(&format!("?<{}>", names.next().expect("names never end")));
            }
        }
        self.spelled(self.command, &out, &self.letters)
    }

    /// The scalar offset in the pattern of each group's `(`.
    fn openings(&self) -> Vec<(usize, usize)> {
        let compiled = regex_dialect::compile_pattern(&self.pattern, self.flags.verbose());
        compiled.map(|nfa| nfa.group_starts.into_iter().enumerate().collect()).unwrap_or_default()
    }

    /// The replacement for the runtime: `$$` is a dollar, `$N;` the text of group N.
    pub fn template(&self) -> String {
        let mut out = String::new();
        for part in self.replacement.iter().flat_map(|(.., parts)| parts) {
            match part {
                ReplacementPart::Text(text) => out.push_str(&text.replace('$', "$$")),
                ReplacementPart::Group(group) => out.push_str(&format!("${group};")),
            }
        }
        out
    }
}

fn spell(command: RegexCommand, braces: bool, pattern: &str, replacement: Option<&str>, letters: &str) -> String {
    let command = command.as_str();
    match (braces, replacement) {
        (false, None) => format!("{command}/{pattern}/{letters}"),
        (false, Some(by)) => format!("{command}/{pattern}/{by}/{letters}"),
        (true, None) => format!("{command}{{{pattern}}}{letters}"),
        (true, Some(by)) => format!("{command}{{{pattern}}}{{{by}}}{letters}"),
    }
}

/// `message` and, when there is one, the text to write instead.
fn problem(message: impl Into<String>, span: Span, fix: Option<(Span, String)>) -> Diagnostic {
    let mut message = message.into();
    if let Some((_, text)) = &fix {
        message.push_str(&format!(" Write: {text}"));
    }
    Diagnostic::lexical(message, span).fixed_by(fix.map(|(span, text)| Fix { span, text }))
}

/// What is wrong with a literal: the message, its place and the text to write instead.
struct Refusal {
    message: String,
    span: Span,
    fix: Option<(Span, String)>,
}

impl Refusal {
    fn new(message: impl Into<String>, span: Span, fix: Option<(Span, String)>) -> Box<Self> {
        Box::new(Self { message: message.into(), span, fix })
    }

    /// The text to write instead has no other mistake: each next one is mended too, and a text that stays wrong is not
    /// shown.
    fn report(self, command: RegexCommand) -> Diagnostic {
        let mended = self.fix.and_then(|(span, mut text)| {
            for _ in 0..64 {
                match read(&text, 0, command.as_str().len(), command) {
                    Ok((_, end)) => return (end == text.len()).then_some((span, text)),
                    Err((next, _)) => text = next.fix?.1,
                }
            }
            None
        });
        problem(self.message, self.span, mended)
    }
}

/// What [`scan`] read.
#[derive(Debug)]
pub struct Scanned {
    /// `None` after an error.
    pub literal: Option<RegexLiteral>,
    /// The first byte after the literal.
    pub end: usize,
    pub problem: Option<Diagnostic>,
}

/// One part between its delimiters: its content and the first byte after it. `None` when it does not end.
fn part(text: &str, open: usize) -> Option<(Span, usize)> {
    let bytes = text.as_bytes();
    let braces = bytes[open] == b'{';
    let mut depth = 0usize;
    let mut at = open + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'/' if !braces => return Some((span(open + 1, at), at + 1)),
            b'{' if braces => depth += 1,
            b'}' if braces && depth == 0 => return Some((span(open + 1, at), at + 1)),
            b'}' if braces => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    None
}

fn span(start: usize, end: usize) -> Span {
    Span::new(start as u32, end as u32)
}

fn slice(text: &str, span: Span) -> &str {
    &text[span.start as usize..span.end as usize]
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |length| at + length)
}

/// Where to read on after a regex whose end is unknown: at the `;` or the `{` that ends its line.
pub(super) fn resume(text: &str, at: usize) -> usize {
    let line = text[at..line_end(text, at)].trim_end();
    at + line.strip_suffix([';', '{']).unwrap_or(line).len()
}

/// Reads the literal of `command` that starts at byte `start` with the delimiter at byte `open` (`/` or `{`).
pub fn scan(text: &str, start: usize, open: usize, command: RegexCommand) -> Scanned {
    match read(text, start, open, command) {
        Ok((literal, end)) => Scanned { literal: Some(literal), end, problem: None },
        Err((refusal, end)) => {
            let problem = refusal.report(command);
            let end = problem.fix.as_ref().map_or(end, |fix| end.min(fix.span.end as usize));
            Scanned { literal: None, end: end.max(open + 1), problem: Some(problem) }
        }
    }
}

type Failure = (Box<Refusal>, usize);

fn read(text: &str, start: usize, open: usize, command: RegexCommand) -> Result<(RegexLiteral, usize), Failure> {
    let bytes = text.as_bytes();
    let braces = bytes[open] == b'{';
    let close = if braces { "}" } else { "/" };
    let stop = line_end(text, open);
    let unfinished = |what: &str| {
        let mut message = format!("The {what} has no closing \"{close}\".");
        if braces {
            message.push_str(" A single brace inside it is written \\{ or \\}.");
        } else if command == RegexCommand::Quote {
            message.push_str(" To divide a variable named \"qr\", put a space before the \"/\".");
        }
        (Refusal::new(message, span(start, stop), None), resume(text, open + 1))
    };
    let (pattern_span, mut end) = part(text, open).ok_or_else(|| unfinished("pattern"))?;
    let mut replaced = None;
    if command == RegexCommand::Substitute {
        let opening = if braces {
            let at = end + text[end..].len() - text[end..].trim_start().len();
            if bytes.get(at) != Some(&b'{') {
                let message = "After the pattern in braces comes the replacement in braces: s{pattern}{replacement}.";
                return Err((Refusal::new(message, span(start, end), None), end));
            }
            at
        } else {
            end - 1
        };
        let (span, after) = part(text, opening).ok_or_else(|| unfinished("replacement"))?;
        replaced = Some(span);
        end = after;
    }
    let flags_start = end;
    while bytes.get(end).is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_') {
        end += 1;
    }
    let letters = &text[flags_start..end];
    let pattern = slice(text, pattern_span);
    let whole = span(start, end);
    if let Some(extra) = extra_slash(text, start, open, end, command) {
        return Err((extra, resume(text, end)));
    }
    let replacement = replaced.map(|span| slice(text, span));
    let spelled = |pattern: &str, letters: &str| spell(command, braces, pattern, replacement, letters);
    if let Some(cut) = cut_class(text, start, pattern_span, command) {
        return Err((cut, resume(text, end)));
    }
    let failed = |refusal: Box<Refusal>| (refusal, end);
    let flags = flags(letters, command)
        .map_err(|(message, letters)| failed(Refusal::new(message, span(flags_start, end), Some((whole, spelled(pattern, &letters))))))?;
    if text[open..flags_start].contains('\n') && !flags.verbose() {
        let message = format!(
            "The regex does not end on its line: the closing \"{close}\" is missing. Only a regex with the flag \"x\" may span lines."
        );
        return Err((Refusal::new(message, span(start, stop), None), resume(text, open + 1)));
    }
    if pattern.is_empty() {
        let message = "An empty pattern matches at every place. \"^$\" matches the empty text.";
        return Err(failed(Refusal::new(message, whole, Some((whole, spelled("^$", letters))))));
    }
    if let Some((letters, rest)) = explain::inline_flags(pattern, letters) {
        let message = "Flags stand after the regex and hold for all of it: m/…/i.";
        let place = span(pattern_span.start as usize, pattern_span.start as usize + pattern.len() - rest.len());
        return Err(failed(Refusal::new(message, place, Some((whole, spelled(rest, &letters))))));
    }
    let nfa = regex_dialect::compile_pattern(pattern, flags.verbose()).map_err(|failure| {
        let (message, at, mended) = explain::failure(pattern, &failure);
        let place = match at {
            Some((from, to)) => span(
                pattern_span.start as usize + byte_of(pattern, from),
                pattern_span.start as usize + byte_of(pattern, to),
            ),
            None => pattern_span,
        };
        failed(Refusal::new(message, place, mended.map(|pattern| (whole, spelled(&pattern, letters)))))
    })?;
    let mut groups: Vec<RegexGroup> = nfa
        .group_starts
        .iter()
        .zip(&nfa.participating)
        .map(|(opening, always)| {
            let at = pattern_span.start as usize + byte_of(pattern, *opening);
            RegexGroup { name: None, always: *always, span: span(at, at + 1) }
        })
        .collect();
    for (name, index) in &nfa.group_names {
        let group = &mut groups[index - 1];
        let at = group.span.start as usize + "(?<".len();
        group.span = span(at, at + name.len());
        group.name = Some(name.clone());
    }
    let replacement = match replaced {
        None => None,
        Some(place) => {
            let written = slice(text, place);
            let parts = explain::replacement(written, &groups).map_err(|(message, from, to, mended)| {
                let base = place.start as usize;
                let fix = mended.map(|by| (whole, spell(command, braces, pattern, Some(&by), letters)));
                failed(Refusal::new(message, span(base + from, base + to), fix))
            })?;
            Some((written.to_string(), place, parts))
        }
    };
    let literal = RegexLiteral {
        command,
        braces,
        pattern: pattern.to_string(),
        pattern_span,
        replacement,
        flags,
        letters: letters.to_string(),
        groups,
        span: whole,
    };
    Ok((literal, end))
}

/// The byte offset of scalar `at` of `text`.
fn byte_of(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(byte, _)| byte)
}

/// `m/^/usr/bin/`: the first `/` inside the pattern ended it.
fn extra_slash(text: &str, start: usize, open: usize, end: usize, command: RegexCommand) -> Option<Box<Refusal>> {
    let bytes = text.as_bytes();
    if bytes[open] == b'{' || bytes.get(end) != Some(&b'/') || matches!(bytes.get(end + 1), Some(b'/' | b'*')) {
        return None;
    }
    let line = &text[open + 1..line_end(text, end)];
    let message = "A \"/\" inside a regex ends it: write it \\/ or put the regex between braces.";
    let last = line.rfind('/')?;
    let content = &line[..last];
    let balanced = part(&format!("{{{content}}}"), 0).is_some_and(|(_, after)| after == content.len() + 2);
    let fix = (command != RegexCommand::Substitute && balanced && !content.contains(char::is_whitespace)).then(|| {
        let letters = line[last + 1..].bytes().take_while(u8::is_ascii_alphanumeric).count();
        let mended = spell(command, true, &content.replace("\\/", "/"), None, &line[last + 1..last + 1 + letters]);
        (span(start, open + 1 + last + 1 + letters), mended)
    });
    Some(Refusal::new(message, span(start, end + 1), fix))
}

/// `m/[/]/`: the `/` in the class ended the pattern.
fn cut_class(text: &str, start: usize, pattern: Span, command: RegexCommand) -> Option<Box<Refusal>> {
    let open = pattern.start as usize - 1;
    let written = slice(text, pattern);
    if command == RegexCommand::Substitute || text.as_bytes()[open] == b'{' || !explain::open_class(written) {
        return None;
    }
    let after = pattern.end as usize + 1;
    let rest = &text[after..line_end(text, after)];
    let last = rest.find('/').filter(|last| rest[..*last].contains(']'))?;
    let whole = format!("{written}/{}", &rest[..last]);
    let letters = rest[last + 1..].bytes().take_while(u8::is_ascii_alphanumeric).count();
    let mended = spell(command, true, &whole, None, &rest[last + 1..last + 1 + letters]);
    let place = span(pattern.end as usize, pattern.end as usize + 1);
    let end = pattern.end as usize + 1 + last + 1 + letters;
    let message = "A \"/\" inside a regex ends it: write it \\/ or put the regex between braces.";
    Some(Refusal::new(message, place, Some((span(start, end), mended))))
}

/// The flags, or what is wrong with them and the flags to write.
fn flags(letters: &str, command: RegexCommand) -> Result<RegexFlags, (String, String)> {
    let mut flags = RegexFlags::default();
    for letter in letters.chars() {
        let without = || letters.replace(letter, "");
        let Some(bit) = RegexFlags::LETTERS.iter().position(|known| char::from(*known) == letter) else {
            let message = match (letter, command) {
                ('r', RegexCommand::Substitute) => {
                    "The flag \"r\" is not needed: a substitution always returns a new string.".to_string()
                }
                ('e', RegexCommand::Substitute) => {
                    "There is no flag \"e\": a replacement is text with groups. To compute it, give qr/…/.replaced an action: qr/…/.replaced(text, (found is RegexMatch) is string { found.text().upper(); }).".to_string()
                }
                _ => format!(
                    "There is no flag \"{letter}\". The flags are i (ignore case), m (^ and $ at every line), s (. matches a line break), x (spaces and comments), a (ASCII) and g (every match)."
                ),
            };
            return Err((message, without()));
        };
        if flags.0 & (1 << bit) != 0 {
            let mut once = without();
            once.push(letter);
            return Err((format!("The flag \"{letter}\" is written twice."), once));
        }
        if letter == 'g' && command == RegexCommand::Quote {
            let message = "qr/…/ has no flag \"g\": whoever uses the Regex says how many matches it wants, with first(text), all(text) or replaced(text, by).";
            return Err((message.to_string(), without()));
        }
        flags.0 |= 1 << bit;
    }
    Ok(flags)
}

/// `text =~ /…/`.
pub(super) fn no_command(literal: Option<&RegexLiteral>, span: Span) -> Diagnostic {
    let message = "A regex starts with its command: m/…/ looks for a match, s/…/…/ replaces.";
    problem(message, span, literal.map(|literal| (literal.span, literal.text())))
}

/// What is said where a regex stands without a text.
pub(super) struct WithoutText {
    pub message: String,
    pub span: Span,
    pub fix: Option<(Span, String)>,
    /// The first byte after the regex.
    pub end: usize,
}

impl WithoutText {
    pub(super) fn into_lexical(self) -> Diagnostic {
        problem(self.message, self.span, self.fix)
    }
}

/// `m/…/`, `s/…/…/` or `/…/` at byte `start` with nothing to look at: after `==` a match was meant, and as an
/// argument or a value `qr/…/`.
pub(super) fn without_text(text: &str, start: usize) -> WithoutText {
    let (command, open) = match text.as_bytes()[start] {
        b'm' => (RegexCommand::Match, start + 1),
        b's' => (RegexCommand::Substitute, start + 1),
        _ => (RegexCommand::Match, start),
    };
    let found = scan(text, start, open, command);
    let whole = span(start, found.end);
    let before = text[..start].trim_end();
    let matched = found.literal.as_ref().map(|literal| spell(command, literal.braces, &literal.pattern, literal.replacement.as_ref().map(|(by, ..)| by.as_str()), &literal.letters));
    let fix = match before.as_bytes() {
        [.., sign @ (b'=' | b'!'), b'='] => {
            let sign = if *sign == b'=' { "=~" } else { "!~" };
            matched.map(|matched| (span(before.len() - 2, found.end), format!("{sign} {matched}")))
        }
        [.., b'(' | b',' | b'=' | b'['] if command == RegexCommand::Match => found.literal.map(|literal| (whole, literal.as_quote())),
        _ => None,
    };
    let message = "A regex needs the text it looks at: text =~ m/…/. A regex to keep or to pass on is qr/…/.";
    WithoutText { message: message.into(), span: span(start, open + 1), fix, end: found.end }
}

/// `m!…!`, `s(…)(…)`, with the command at byte `start`: the first byte after it and, for a match, the same regex
/// between braces.
pub(super) fn other_delimiter(text: &str, start: usize, open: usize) -> (usize, Option<(Span, String)>) {
    let stop = line_end(text, open);
    let close = match text.as_bytes()[open] {
        b'(' => ')',
        b'[' => ']',
        b'<' => '>',
        other => char::from(other),
    };
    let line = &text[open + 1..stop];
    let fix = line.find(close).filter(|_| &text[start..open] == "m").and_then(|length| {
        let content = &line[..length];
        let letters = line[length + close.len_utf8()..].bytes().take_while(u8::is_ascii_alphanumeric).count();
        let end = open + 1 + length + 1 + letters;
        let mended = format!("m{{{content}}}{}", &text[end - letters..end]);
        scan(&mended, 0, 1, RegexCommand::Match).literal.map(|_| (span(start, end), mended))
    });
    (fix.as_ref().map_or_else(|| resume(text, open + 1), |(place, _)| place.end as usize), fix)
}

pub(super) fn wrong_delimiter(span: Span, fix: Option<(Span, String)>) -> Diagnostic {
    problem("A regex stands between slashes, m/…/, or braces, m{…}.", span, fix)
}

/// The string `text` as a match, when it is a pattern: `m/…/`, or between braces when it has a slash.
pub(super) fn quoted_pattern(text: &str) -> Option<String> {
    let mended = if text.contains('/') { format!("m{{{text}}}") } else { format!("m/{text}/") };
    let found = scan(&mended, 0, 1, RegexCommand::Match);
    found.literal.filter(|_| found.end == mended.len()).map(|_| mended)
}
