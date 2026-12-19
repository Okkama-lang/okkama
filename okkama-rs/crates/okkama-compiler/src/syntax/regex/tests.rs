use super::*;

fn read(text: &str) -> RegexLiteral {
    let (command, open) = match text.as_bytes()[0] {
        b'm' => (RegexCommand::Match, 1),
        b's' => (RegexCommand::Substitute, 1),
        _ => (RegexCommand::Quote, 2),
    };
    let found = scan(text, 0, open, command);
    let literal = found.literal.unwrap_or_else(|| panic!("{text}: {:?}", found.problem));
    assert_eq!(literal.span, Span::new(0, found.end as u32), "{text}");
    literal
}

#[test]
fn a_literal_ends_at_its_delimiter_and_flags() {
    for (text, pattern, letters) in [
        ("m/a/ + b", "a", ""),
        (r"m/a\/b/i;", r"a\/b", "i"),
        ("m{^/usr/(a{2,3})}x)", "^/usr/(a{2,3})", "x"),
        (r"m{\}}", r"\}", ""),
        ("qr/ё+/ims,", "ё+", "ims"),
        ("m/a/gi", "a", "gi"),
    ] {
        let literal = read(text);
        assert_eq!((literal.pattern.as_str(), literal.letters.as_str()), (pattern, letters), "{text}");
        assert!(text.starts_with(&literal.text()), "{text}");
    }
    let spaced = read("m{\n  a  # one\n  b\n}x");
    assert_eq!(spaced.flags.bits(), 1 << 4);
    assert!(read("m/a/g").flags.global() && !read("m/a/i").flags.global());
}

#[test]
fn groups_know_their_names_places_and_presence() {
    let literal = read("m/é(?<year>\\d+)(-(\\d))?(?:x)/");
    let groups: Vec<_> = literal.groups.iter().map(|group| (group.name.as_deref(), group.always)).collect();
    assert_eq!(groups, [(Some("year"), true), (None, false), (None, false)]);
    let text = literal.text();
    let name = literal.groups[0].span;
    assert_eq!(&text[name.range()], "year");
    assert_eq!(&text[literal.groups[1].span.range()], "(");
}

#[test]
fn a_replacement_is_text_and_groups() {
    let literal = read(r"s/(?<a>x)(y)?/$2-${a}$0 $$5 \/\n\u{41}/g");
    assert_eq!(literal.template(), "$2;-$1;$0; $$5 /\nA");
    assert!(literal.flags.global());
    let braces = read("s{a} {b}g");
    assert_eq!((braces.template().as_str(), braces.text().as_str()), ("b", "s{a}{b}g"));
    assert_eq!(read("s/a//").template(), "");
}

/// The spellings the suggestions are made of.
#[test]
fn a_literal_spells_its_variants() {
    let literal = read("m/(?<a>x)(y|z)(w)/gi");
    assert_eq!(literal.without_captures(), "m/(?<a>x)(?:y|z)w/gi");
    assert_eq!(literal.with_names(), "m/(?<a>x)(?<first>y|z)(?<second>w)/gi");
    assert_eq!(literal.as_quote(), "qr/(?<a>x)(y|z)(w)/i");
    assert_eq!(literal.without_flag('g'), "m/(?<a>x)(y|z)(w)/i");
    assert_eq!(read("m/(a)+/").without_captures(), "m/(?:a)+/");
    assert_eq!(read("m/(a)/").with_names(), "m/(?<value>a)/");
    assert_eq!(read("m/(?<a>x)/").unnamed(), "m/(x)/");
    assert_eq!(quoted_pattern("a/b").as_deref(), Some("m{a/b}"));
    assert_eq!(quoted_pattern("a(b"), None);
}

/// No text breaks the scanner, and a refused literal says why and moves on.
#[test]
fn every_text_ends() {
    let pieces = ["(", ")", "[", "]", "{", "}", "/", "\\", "$", "?", "<a>", "*", "é", "\n", "g", "|", "^", "-", "1"];
    for first in pieces {
        for second in pieces {
            for third in pieces {
                for (command, name) in [(RegexCommand::Match, "m/"), (RegexCommand::Substitute, "s{"), (RegexCommand::Quote, "qr/")] {
                    let text = format!("{name}{first}{second}{third}");
                    let found = scan(&text, 0, name.len() - 1, command);
                    assert!(text.is_char_boundary(found.end) && found.end >= name.len(), "{text:?}");
                    assert_ne!(found.literal.is_some(), found.problem.is_some(), "{text:?}");
                }
            }
        }
    }
}
