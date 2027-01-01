//! Regex habits of other languages (#1546): `text.split(qr/,/)`, `text == qr/…/`, `regex.test(text)`, a match where
//! a string is wanted. Each gets the text to write in Okkama.

use super::{quote_of, written};
use crate::analysis::check::Checker;
use crate::analysis::ty::Ty;
use crate::source::Span;
use crate::syntax::ast;
use crate::syntax::regex::{RegexCommand, RegexLiteral, scan};

/// A match whose value may be taken for the text it found: its place, the match to write and whether it already
/// gives a `Maybe<string>`.
pub(in crate::analysis::check) struct Found {
    span: Span,
    captured: Option<String>,
    text: bool,
}

/// `by`, the source of a string literal, as a replacement between slashes, when it needs no escapes.
fn plain_text(by: &str) -> Option<&str> {
    let text = by.strip_prefix('"')?.strip_suffix('"')?;
    (!text.contains(['\\', '/', '$', '{', '}', '"', '\n'])).then_some(text)
}

impl Checker<'_, '_> {
    /// Keeps the match `expr` for [`Self::text_wanted`].
    pub(super) fn keep_match(&mut self, subject: Span, literal: &RegexLiteral, span: Span) {
        let text = literal.gives_text();
        let captured = match &literal.groups[..] {
            [group] if group.name.is_none() => Some(self.source_or(span, "text =~ m/(…)/").to_string()),
            [] => Some(literal.captured()),
            [_] => Some(literal.unnamed()),
            _ => None,
        };
        let captured = captured.map(|regex| if text { regex } else { format!("{} =~ {regex}", self.source_or(subject, "text")) });
        self.matches.push(Found { span, captured, text });
    }

    /// What to write where the match at `span` stands and a string is wanted: the message and the text.
    pub(in crate::analysis::check) fn text_wanted(&self, span: Span, expected: &Ty) -> Option<(String, String)> {
        let found = self.matches.iter().find(|found| found.span == span && *expected == Ty::Str)?;
        let mended = format!("{} else \"\"", found.captured.as_ref()?);
        let why = if found.text {
            "The text may have no match: say what to take then, or confirm the match first."
        } else {
            "A match is a bool; the text of one group is its value when the group has no name."
        };
        Some((format!("{why} Write: {mended}"), mended))
    }

    /// `text =~ m/(a)/ + "x"`, refused with `message`. `false` when no match stands at `place`.
    pub(in crate::analysis::check) fn match_in_sum(&mut self, place: Span, message: String) -> bool {
        let Some((_, mended)) = self.text_wanted(place, &Ty::Str) else { return false };
        let mended = format!("({mended})");
        let message = format!("{message}. A match may find no text: say what to take then. Write: {mended}");
        self.error_fixed(place, message, place, mended);
        true
    }

    /// `text =~ m/a/ else "x"`: the match gives no text.
    pub(in crate::analysis::check) fn fallback_of_match(&mut self, source: &ast::Expr) -> bool {
        let Some(found) = written(source) else { return false };
        let literal = found.literal;
        if found.negated || literal.command != RegexCommand::Match || literal.flags.global() {
            return false;
        }
        let Some(Found { captured: Some(mended), .. }) = self.matches.iter().rfind(|kept| kept.span == found.span) else {
            return false;
        };
        let mended = mended.clone();
        let why = if literal.groups.is_empty() { "has no group" } else { "names its group" };
        let message = format!(
            "This match {why}, so it is a bool, and \"else\" has nothing to replace. One group without a name gives its text. Write: {mended} else …"
        );
        self.error_fixed(found.span, message, found.span, mended);
        true
    }

    /// Whether `ty` is the `Regex` of `regex`.
    fn is_regex(&self, ty: &Ty) -> bool {
        let Ty::Object(object, _) = ty else { return false };
        let object = &self.reg.objects[object.0];
        object.name == "Regex" && self.reg.modules[object.module].is_std("regex")
    }

    /// A string asked with a `Regex`: `text.split(qr/,/)`. `false` when it is another mistake.
    pub(in crate::analysis::check) fn string_asked_with_regex(
        &mut self,
        target: Span,
        action: &str,
        args: &[ast::Argument],
        given: &Ty,
        span: Span,
    ) -> bool {
        let Some(first) = args.first().filter(|_| self.is_regex(given)) else { return false };
        let text = self.source_or(target, "text");
        let regex = self.source_or(first.value.span, "regex");
        let literal = quote_of(&first.value);
        let by = args.get(1).map(|by| self.source_or(by.value.span, "\"\""));
        let simple = by.as_deref().and_then(plain_text);
        let anchored = |start: &str, end: &str| {
            literal.map(|literal| {
                let body = if literal.pattern.contains('|') { format!("(?:{})", literal.pattern) } else { literal.pattern.clone() };
                format!("{text} =~ {}", literal.as_match_of(&format!("{start}{body}{end}")))
            })
        };
        let mended = match action {
            "contains" => Some(literal.map_or_else(|| format!("{regex}.found({text})"), |literal| format!("{text} =~ {}", literal.as_match()))),
            "split" => Some(format!("{regex}.parts({text})")),
            "find" => Some(format!("{regex}.first({text})")),
            "replace" | "replace_first" => match (literal, simple, &by) {
                (Some(literal), Some(simple), _) => {
                    Some(format!("{text} =~ {}", literal.as_substitution(simple, action == "replace")))
                }
                (_, _, Some(by)) if action == "replace" => Some(format!("{regex}.replaced({text}, {by})")),
                _ => None,
            },
            "starts_with" => anchored("^", ""),
            "ends_with" => anchored("", "$"),
            _ => None,
        };
        let message = format!("The action \"{action}\" of a string takes a string, not a Regex.");
        match mended {
            Some(mended) => self.error_fixed(span, format!("{message} Write: {mended}"), span, mended),
            None => self.error(span, format!("{message} A regex stands after \"=~\": {text} =~ m/…/, {text} =~ s/…/…/.")),
        }
        true
    }

    /// `text == qr/…/`. `false` when neither side is a `Regex`.
    pub(in crate::analysis::check) fn regex_compared(&mut self, left: (Span, &Ty), right: (Span, &Ty), equal: bool, span: Span) -> bool {
        let (regex, text) = match (left, right) {
            ((regex, ty), (text, Ty::Str)) | ((text, Ty::Str), (regex, ty)) if self.is_regex(ty) => (regex, text),
            _ => return false,
        };
        let (text, regex) = (self.source_or(text, "text"), self.source_or(regex, "regex"));
        let literal = regex.starts_with("qr").then(|| scan(&regex, 0, 2, RegexCommand::Quote).literal).flatten();
        let mended = match literal {
            Some(literal) => format!("{text} {} {}", if equal { "=~" } else { "!~" }, literal.as_match()),
            None => format!("{}{regex}.found({text})", if equal { "" } else { "!" }),
        };
        let message = format!("A text is not compared with a regex, it matches one. Write: {mended}");
        self.error_fixed(span, message, span, mended);
        true
    }

    /// `regex.test(text)`: what other languages call the actions of `Regex`.
    pub(in crate::analysis::check) fn other_regex_action(&mut self, target: &Ty, name: &ast::Name) -> bool {
        if !self.is_regex(target) {
            return false;
        }
        let known = match name.text.as_str() {
            "test" | "match" | "matches" | "is_match" | "contains" => "found",
            "exec" | "find" | "search" | "captures" => "first",
            "fullmatch" | "full_match" => "entire",
            "find_all" | "findall" | "match_all" | "finditer" | "find_iter" | "scan" => "all",
            "replace" | "replace_all" | "sub" | "gsub" => "replaced",
            "split" => "parts",
            _ => return false,
        };
        let message = format!(
            "Object \"Regex\" has no action \"{}\". Its actions: found(text) tells whether it matches, first(text), entire(text) and all(text) give the matches, replaced(text, by) gives a new string, parts(text) splits. Write: {known}",
            name.text
        );
        self.error_fixed(name.span, message, name.span, known.into());
        true
    }

    /// A condition that is a `Regex`.
    pub(in crate::analysis::check) fn regex_condition(&mut self, expr: &ast::Expr, ty: &Ty, what: &str) -> bool {
        if !self.is_regex(ty) {
            return false;
        }
        let shown = quote_of(expr).map_or_else(|| format!("{}.found(text)", self.source_or(expr.span, "regex")), |literal| format!("text =~ {}", literal.as_match()));
        self.error(expr.span, format!("{what} must be bool, got Regex. A regex needs the text it looks at: {shown}"));
        true
    }
}
