//! #1221: what `okkama check` says of literal Regex patterns, through `commands::check` with a small stand-in for
//! the standard `regex/pattern` (the CLI and okkama-wasm test the real one).

use super::*;
use crate::commands::{Report, check};
use crate::ide::Severity;
use crate::lowering::LoadedModule;

/// The standard module's shape: the one-argument constructor, the flags overload and a question; and another
/// object with a constructor of the same shape.
const STD_PATTERN: &str = "module regex/pattern v1.0.0;

// A compiled pattern.
object Regex {
    has source is string;

    // From an expression.
    Regex(expression is string) {
        source = expression;
    }

    // With flags.
    Regex(expression is string, flags is @int) {
        source = expression;
    }

    // Is there a match?
    found(origin is string) is bool {
        source == origin;
    }
}

// Another object of the module, with a constructor of the same shape.
object Other {
    has source is string;

    // From an expression.
    Other(expression is string) {
        source = expression;
    }
}
";

/// The standard library holds `std/regex/pattern.ok`; with `beside`, a module of that name beside the program
/// shadows it (the CLI's search order), as `app/regex/pattern.ok`.
#[derive(Debug)]
struct Std {
    beside: bool,
    test_mode: bool,
    /// The text of a module `lib` (`lib.ok`) the program may import.
    lib: Option<String>,
}

const STD_FILE: &str = "std/regex/pattern.ok";
const BESIDE_FILE: &str = "app/regex/pattern.ok";

impl Std {
    fn found(&self, path: &str) -> Option<&'static str> {
        (path == MODULE).then_some(if self.beside { BESIDE_FILE } else { STD_FILE })
    }
}

impl ModuleLoader for Std {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        if let (Some(lib), "lib") = (&self.lib, path) {
            return crate::commands::module("lib.ok".into(), "lib.ok".into(), lib.clone(), self.test_mode).map(Some);
        }
        let Some(file) = self.found(path) else { return Ok(None) };
        crate::commands::module(file.into(), file.into(), STD_PATTERN.into(), self.test_mode).map(Some)
    }

    fn resolve(&mut self, path: &str, _importer: &str) -> Result<Option<String>, String> {
        if self.lib.is_some() && path == "lib" {
            return Ok(Some("lib.ok".into()));
        }
        Ok(self.found(path).map(String::from))
    }

    fn resolve_std(&mut self, path: &str, _importer: &str) -> Result<Option<String>, String> {
        Ok((path == MODULE).then(|| STD_FILE.to_string()))
    }

    fn load_std(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        if path != MODULE {
            return Ok(None);
        }
        crate::commands::module(STD_FILE.into(), STD_FILE.into(), STD_PATTERN.into(), self.test_mode).map(Some)
    }
}

fn program(declarations: &str, body: &str) -> String {
    format!("module app v1.0.0;\n\nimport \"regex/pattern\" take Regex;\n{declarations}\nmain() is int {{\n{body}\n    0;\n}}\n")
}

fn checked_with(text: &str, beside: bool) -> Report {
    let source = SourceFile::new("app.ok", text).unwrap();
    check(&[source], false, &mut |test_mode| Std { beside, test_mode, lib: None })
}

fn checked(text: &str) -> Report {
    checked_with(text, false)
}

/// The one warning of `body`: its message and the bytes it points at, relative to `literal` in the text.
fn one_warning(body: &str, literal: &str) -> (String, (u32, u32)) {
    let text = program("", body);
    let report = checked(&text);
    assert!(!report.failed(), "{}", report.text);
    assert_eq!(report.findings.len(), 1, "{body}: {}", report.text);
    let found = &report.findings[0];
    assert_eq!(found.severity, Severity::Warning);
    assert_eq!(found.kind, "warning");
    let at = text.find(literal).expect("literal in the text") as u32;
    let span = found.span.expect("a place");
    (found.message.clone(), (span.start - at, span.end - at))
}

fn invalid(offset: usize) -> String {
    format!("Regex throws InvalidRegex at offset {offset}: {INVALID}")
}

#[test]
fn valid_literals_are_not_reported() {
    let body = "    Regex(\"\\\\d+\").found(\"1\");
    Regex(expression: \"(?<year>\\\\d{4})-(?<month>\\\\d{2})\").found(\"x\");
    Regex(\"\").found(\"\");
    Regex(```[a-z]+(x|y)?```).found(\"\");
    Regex(endl).found(\"\");
    Regex(\"\\u{e9}\\t\\\\x{41}\").found(\"\");
    Regex(\"\\\\p{L}+\\\\P{sc=Greek}[\\\\p{Lu}\\\\pN_]\\\\p{white space}\").found(\"\");";
    let report = checked(&program("", body));
    assert_eq!(report.text, "", "{body}");
}

/// The warning points at the scalar the runtime's offset names: through escapes before it, at an escape that
/// spells it, at the closing quote when the offset is the end, in a fenced literal too.
#[test]
fn an_invalid_literal_is_one_warning_at_its_scalar() {
    let cases: [(&str, String, (u32, u32)); 9] = [
        // Unbalanced group: the offset is the end, the warning is at the closing quote.
        ("\"a(b\"", invalid(3), (4, 5)),
        ("\"a)\"", invalid(1), (2, 3)),
        // #1220: an unknown property is its whole name, `Foo` after `\p{`; spelled with an escape too.
        ("\"\\\\p{Foo}+\"", format!("Regex throws InvalidRegex at offset 3: {UNKNOWN_PROPERTY}Foo\""), (5, 8)),
        ("\"\\\\P{F\\u{6f}o}\"", format!("Regex throws InvalidRegex at offset 3: {UNKNOWN_PROPERTY}Foo\""), (5, 13)),
        // `\p{^L}`: negation is `\P` only, a syntax error at the `^`.
        ("\"\\\\p{^L}\"", invalid(3), (5, 6)),
        // A bad escape `\q` after a `\u{…}` escape and a group: offset 3 is the `q`, byte 10.
        ("\"\\u{e9}(\\\\q\"", invalid(3), (10, 11)),
        // The fault is spelled by an escape: `)` written `\u{29}`.
        ("\"a\\u{29}\"", invalid(1), (2, 8)),
        // A lone backslash: the escape is unfinished at the end.
        ("\"\\\\\"", invalid(1), (3, 4)),
        ("```a)```", invalid(1), (4, 5)),
    ];
    for (literal, message, span) in cases {
        let body = format!("    Regex({literal}).found(\"x\");");
        assert_eq!(one_warning(&body, literal), (message, span), "{literal}");
    }
}

#[test]
fn each_limit_is_one_warning_at_the_whole_literal() {
    let cases = [
        ("a".repeat(4097), "expression_size", 4096),
        (format!("{}{}", "(".repeat(257), ")".repeat(257)), "nesting", 256),
        ("()".repeat(1025), "groups", 1024),
        ("(a{4096}){4}".to_string(), "states", 16384),
    ];
    for (pattern, kind, limit) in cases {
        let literal = format!("\"{pattern}\"");
        let body = format!("    Regex({literal}).found(\"x\");");
        let message = format!("Regex throws RegexLimitExceeded: the {kind} limit is {limit}");
        assert_eq!(one_warning(&body, &literal), (message, (0, literal.len() as u32)), "{kind}");
    }
    // One below each bound compiles.
    let body = format!(
        "    Regex(\"{}\").found(\"\");\n    Regex(\"{}{}\").found(\"\");\n    Regex(\"{}\").found(\"\");",
        "a".repeat(4096),
        "(".repeat(256),
        ")".repeat(256),
        "()".repeat(1024)
    );
    assert_eq!(checked(&program("", &body)).text, "");
}

#[test]
fn a_named_argument_is_checked() {
    let (message, span) = one_warning("    Regex(expression: \"a(b\").found(\"x\");", "\"a(b\"");
    assert_eq!((message, span), (invalid(3), (4, 5)));
}

/// Only a literal passed straight to the standard one-argument constructor is known before the run.
#[test]
fn patterns_not_known_as_literals_are_not_checked() {
    let body = "    let dynamic = \"a(b\";
    Regex(dynamic).found(\"x\");
    Regex(BROKEN).found(\"x\");
    Regex(\"a(\" + \"b\").found(\"x\");
    Regex(\"a(b\", [1]).found(\"x\");
    Regex(expression: \"a(b\", flags: [1]).found(\"x\");";
    let report = checked(&program("\nconst BROKEN = \"a(b\";\n", body));
    assert_eq!(report.text, "", "{body}");
    // Another object of the standard module.
    let other = "module app v1.0.0;\n\nimport \"regex/pattern\" take Other;\n\nmain() is int {\n    Other(\"a(b\");\n    0;\n}\n";
    assert_eq!(checked(other).text, "");
    // A user's own `Regex`, with the same constructor.
    let own = "module app v1.0.0;\n\n// Mine.\nobject Regex {\n    has source is string;\n\n    // Mine.\n    Regex(expression is string) {\n        source = expression;\n    }\n}\n\nmain() is int {\n    Regex(\"a(b\");\n    0;\n}\n";
    assert_eq!(checked(own).text, "");
    // A module `regex/pattern` beside the program shadows the standard one: its `Regex` is not the standard's.
    assert_eq!(checked_with(&program("", "    Regex(\"a(b\").found(\"x\");"), true).text, "");
    // The same program with the standard module warns (the shadowing case is not passing for another reason).
    assert_eq!(checked_with(&program("", "    Regex(\"a(b\").found(\"x\");"), false).findings.len(), 1);
}

/// A literal in a `defer` (lowered twice), in production code that the test profile checks again, and in a
/// closure is reported once each; a literal only a test has is reported from the test profile.
#[test]
fn a_literal_is_reported_once() {
    let text = "module app v1.0.0;

import \"regex/pattern\" take Regex;

test \"t\" {
    test.ok(!Regex(\"t)\").found(\"x\"));
}

main() is int {
    defer Regex(\"d(\").found(\"x\");
    let each = (text is string) is bool {
        Regex(\"c)\").found(text);
    };
    each(\"x\");
    Regex(\"m(\").found(\"x\");
    0;
}
";
    let report = checked(text);
    assert!(!report.failed(), "{}", report.text);
    let lines: Vec<&str> = report.text.lines().collect();
    assert_eq!(lines.len(), 4, "{}", report.text);
    for literal in ["\"t)\"", "\"d(\"", "\"c)\"", "\"m(\""] {
        let at = text.find(literal).unwrap() as u32;
        let inside = |found: &&crate::commands::Finding| found.span.is_some_and(|span| span.start >= at && span.end <= at + 4);
        assert_eq!(report.findings.iter().filter(inside).count(), 1, "{literal}: {}", report.text);
    }
}

/// The line `okkama check` prints: file, line and column of the scalar, the kind `warning`, the message.
#[test]
fn the_warning_line() {
    let report = checked(&program("", "    Regex(\"a(b\").found(\"x\");"));
    assert_eq!(report.text, "app.ok:6:15: warning: Regex throws InvalidRegex at offset 3: invalid regex expression\n");
    assert!(!report.failed(), "a warning: check exits with 0");
}

/// The messages are `prepare()`'s words in std/regex/pattern.ok, and the limit names `RegexLimit`'s cases in the
/// order of the runtime's kinds.
#[test]
fn the_messages_are_the_words_of_prepare() {
    let text = include_str!("../../../../../../std/regex/pattern.ok");
    let start = text.find("hidden prepare() is void {").expect("prepare");
    let end = start + text[start..].find("\n    }\n").expect("end of prepare");
    let strings: Vec<String> = lexer::lex(&text[start..end])
        .tokens
        .into_iter()
        .filter_map(|token| match token.value {
            Some(crate::syntax::token::TokenValue::Str(literal)) => Some(literal.value),
            _ => None,
        })
        .collect();
    assert!(strings.contains(&INVALID.to_string()), "{strings:?}");
    assert!(strings.contains(&UNKNOWN_PROPERTY.to_string()), "{strings:?}");
    assert!(text[start..end].contains("throw InvalidRegex.located("));
    assert!(text[start..end].contains("throw RegexLimitExceeded.detailed("));
    let cases = format!("enum RegexLimit = ({});", LIMITS.join(", "));
    assert!(text.contains(&cases), "{cases}");
    let limit_kind = text.find("hidden limit_kind(code is int) is RegexLimit {").expect("limit_kind");
    let mapping = &text[limit_kind..];
    let mut from = 0;
    for name in LIMITS {
        let at = mapping[from..].find(&format!("RegexLimit.{name};")).expect(name);
        from += at + 1;
    }
}

/// A default value is checked where it is declared, once, however many calls leave it out.
#[test]
fn a_default_value_is_reported_once() {
    let text = "module app v1.0.0;

import \"regex/pattern\" take Regex;

// Probes.
object Probe {
    has unused is int;

    // Made.
    Probe() {
        unused = 0;
    }

    // Asks.
    ask(pattern is Regex = Regex(\"a(b\")) is bool {
        pattern.found(\"x\");
    }
}

main() is int {
    Probe().ask();
    Probe().ask();
    Probe().ask(Regex(\"x\"));
    0;
}
";
    let report = checked(text);
    assert!(!report.failed(), "{}", report.text);
    assert_eq!(report.findings.len(), 1, "{}", report.text);
    let at = text.find("\"a(b\"").unwrap() as u32;
    assert_eq!(report.findings[0].span, Some(Span::new(at + 4, at + 5)), "{}", report.text);
}

/// Warnings are listed by place: a default value's (analysed at the calls after it) comes before a later literal.
#[test]
fn warnings_are_listed_by_place() {
    let text = "module app v1.0.0;

import \"regex/pattern\" take Regex;

// Probes.
object Probe {
    has unused is int;

    // Made.
    Probe() {
        unused = 0;
    }

    // Asks.
    ask(pattern is Regex = Regex(\"a(b\")) is bool {
        pattern.found(\"x\");
    }
}

main() is int {
    Regex(\"m(\").found(\"x\");
    Probe().ask();
    Regex(\"n)\").found(\"x\");
    0;
}
";
    let report = checked(text);
    let starts: Vec<u32> = report.findings.iter().map(|found| found.span.unwrap().start).collect();
    let expected: Vec<u32> = ["\"a(b\"", "\"m(\"", "\"n)\""].iter().map(|literal| text.find(literal).unwrap() as u32).collect();
    assert_eq!(starts.len(), 3, "{}", report.text);
    assert_eq!(starts[0], expected[0] + 4, "{}", report.text);
    assert_eq!(starts[1], expected[1] + 3, "{}", report.text);
    assert_eq!(starts[2], expected[2] + 2, "{}", report.text);
    let lines: Vec<&str> = report.text.lines().map(|line| line.split(':').nth(1).unwrap()).collect();
    assert_eq!(lines, ["15", "21", "23"], "{}", report.text);
}

/// The module `lib`: a parameter whose default is an invalid literal pattern, and a call that leaves it out.
const LIB: &str = "module lib v1.0.0;

import \"regex/pattern\" take Regex;

// Probes.
object Probe {
    has unused is int;

    // Made.
    Probe() {
        unused = 0;
    }

    // Asks.
    ask(pattern is Regex = Regex(\"a(b\")) is bool {
        pattern.found(\"x\");
    }
}

main() is int {
    Probe().ask();
    0;
}
";

/// A default value written in another file is not checked from a call here, even when this file holds the same
/// literal at the very bytes the default's span names; it is checked when its own file is checked.
#[test]
fn a_default_value_is_checked_in_its_own_file_only() {
    let at = LIB.find("\"a(b\"").unwrap();
    let head = "module app v1.0.0;\n\nimport \"lib\" take Probe;\n\n";
    let body = "main() is int {\n    let text = ";
    let pad = at - head.len() - body.len();
    assert!(pad >= 3, "room for a comment");
    let app = format!("{head}//{}\n{body}\"a(b\";\n    Probe().ask();\n    text.length();\n}}\n", "x".repeat(pad - 3));
    assert_eq!(app.find("\"a(b\""), Some(at), "the same bytes in both files");
    let lib = || Some(LIB.to_string());
    let source = SourceFile::new("app.ok", app.clone()).unwrap();
    let report = check(&[source], false, &mut |test_mode| Std { beside: false, test_mode, lib: lib() });
    assert_eq!(report.text, "", "{app}");
    let source = SourceFile::new("lib.ok", LIB).unwrap();
    let report = check(&[source], false, &mut |test_mode| Std { beside: false, test_mode, lib: None });
    assert_eq!(report.text, "lib.ok:15:38: warning: Regex throws InvalidRegex at offset 3: invalid regex expression\n");
}
