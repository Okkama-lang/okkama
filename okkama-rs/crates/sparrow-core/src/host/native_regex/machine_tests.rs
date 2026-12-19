//! The matcher (#1546) against fancy-regex, which hands patterns without lookaround to the `regex` crate's engines
//! (the same order of ways, written independently), and its two machines against each other.

use super::super::{Program, compile_pattern};
use super::*;

/// The bounds of a match and of its groups.
type Bounds = Vec<Option<(usize, usize)>>;

fn bounds(whole: Option<(usize, usize)>, slots: &[usize]) -> Option<Bounds> {
    let set = |&[start, end]: &[usize; 2]| (start != UNSET).then_some((start, end));
    whole.map(|whole| std::iter::once(Some(whole)).chain(slots.as_chunks().0.iter().map(set)).collect())
}

fn found(program: &Program, text: &str, from: usize, place: Place) -> Option<Bounds> {
    let mut slots = Vec::new();
    let whole = program.machine.search(&program.rules, text.as_bytes(), from, place, Some(&mut slots));
    let alone = program.machine.search(&program.rules, text.as_bytes(), from, place, None);
    assert_eq!(whole, alone, "the bounds of the match do not depend on the groups");
    bounds(whole, &slots)
}

fn simulated(program: &Program, text: &str, from: usize, place: Place) -> Option<Bounds> {
    let mut slots = vec![UNSET; program.machine.slots];
    let whole = program.machine.simulate(&program.rules, text.as_bytes(), from, place, Some(&mut slots));
    bounds(whole, &slots)
}

fn program(pattern: &str, flags: [bool; 5]) -> Program {
    compile_pattern(pattern, &flags).unwrap_or_else(|failure| panic!("{pattern:?}: {failure:?}"))
}

/// The text of the match and of its groups in `pattern` over `text`, `-` for an unset one.
fn shown(pattern: &str, text: &str) -> String {
    let program = program(pattern, [false; 5]);
    let Some(bounds) = found(&program, text, 0, Place::Anywhere) else { return "no".into() };
    let parts: Vec<&str> = bounds.iter().map(|part| part.map_or("-", |(first, last)| &text[first..last])).collect();
    parts.join("|")
}

#[test]
fn the_ways_are_tried_in_their_order_as_in_perl() {
    // Each answer is what Perl 5.42 gives.
    for (pattern, text, expected) in [
        ("a|ab", "ab", "a"),
        ("ab|a", "ab", "ab"),
        ("(a|ab)(c|bcd)(d*)", "abcd", "abcd|a|bcd|"),
        ("a+?", "aaa", "a"),
        ("a*?", "aaa", ""),
        ("a??b", "ab", "ab"),
        ("<.+?>", "<b>x</b>", "<b>"),
        ("<.+>", "<b>x</b>", "<b>x</b>"),
        ("a{2,3}", "aaaa", "aaa"),
        ("a{2,3}?", "aaaa", "aa"),
        ("a{2,}?b", "aaab", "aaab"),
        ("(a{0,2})(a*)", "aaaa", "aaaa|aa|aa"),
        ("(a{0,2}?)(a*)", "aaaa", "aaaa||aaaa"),
        ("(?:(a)|b)*", "ab", "ab|a"),
        ("(a*)+", "b", "|"),
        ("(a*)*", "b", "|"),
        ("(a|b)*c|(a|ab)*c", "abc", "abc|b|-"),
        ("\\bcat\\b", "concat cat", "cat"),
        ("\\Bcat", "cat concat", "cat"),
        ("\\b\\w+$", "one two", "two"),
        ("(\\w+)\\s+(\\w+)", " key   value ", "key   value|key|value"),
        ("(\\w+)=(\\w*)", "a b= c", "b=|b|"),
        ("^(\\w+)@(\\w+)\\.com$", "ada@example.com", "ada@example.com|ada|example"),
        ("\\bж\\w*", "ужи жук", "жук"),
        ("x*", "yx", ""),
        ("$", "ab", ""),
        ("[^,]*,", "ab,cd", "ab,"),
        ("(a){0}b", "ab", "b|-"),
        ("z", "ab", "no"),
    ] {
        assert_eq!(shown(pattern, text), expected, "{pattern:?} on {text:?}");
    }
}

#[test]
fn a_search_from_a_position_sees_the_text_before_it() {
    let from = |pattern: &str, text: &str, from: usize| {
        let program = program(pattern, [false; 5]);
        let answer = found(&program, text, from, Place::Anywhere).map(|bounds| bounds[0].unwrap());
        assert_eq!(answer, simulated(&program, text, from, Place::Anywhere).map(|bounds| bounds[0].unwrap()));
        answer
    };
    // #1560: the beginning of the text is not the position the search begins at.
    assert_eq!(from("^a", "aaa", 1), None);
    assert_eq!(from("^a", "aaa", 0), Some((0, 1)));
    assert_eq!(from("\\ba", "aa a", 1), Some((3, 4)));
    assert_eq!(from("\\Ba", "aa a", 1), Some((1, 2)));
    let lines = program("^b", [false, false, true, false, false]);
    assert_eq!(found(&lines, "a\nb", 1, Place::Anywhere), Some(vec![Some((2, 3))]));
}

#[test]
fn an_entire_match_tries_the_other_ways() {
    let program = program("a|ab", [false; 5]);
    for machine in [found, simulated] {
        assert_eq!(machine(&program, "ab", 0, Place::Entire), Some(vec![Some((0, 2))]));
        assert_eq!(machine(&program, "ab", 0, Place::Prefix), Some(vec![Some((0, 1))]));
        assert_eq!(machine(&program, "xab", 0, Place::Prefix), None);
        assert_eq!(machine(&program, "abx", 0, Place::Entire), None);
    }
}

/// A small generator (xorshift): the same cases in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }

    fn pattern(&mut self, depth: usize) -> String {
        match self.below(if depth == 0 { 4 } else { 10 }) {
            0..=2 => self
                .pick(&["a", "b", "é", "ж", ".", "\\w", "\\s", "\\W", "[ab]", "[^a]", "[a-cж]", "\\d", "\\n", "\\S", "1", "-"])
                .into(),
            3 => self.pick(&["\\b", "\\B", "^", "$", "a", "b", "ab", "\\w+", "\\w*", "a+"]).into(),
            4 | 5 => format!("{}{}", self.pattern(depth - 1), self.pattern(depth - 1)),
            6 => format!("(?:{}|{})", self.pattern(depth - 1), self.pattern(depth - 1)),
            7 => format!("({})", self.pattern(depth - 1)),
            _ => {
                let inner = format!("{}{}", self.pick(&["a", "b", "\\w", "[^a]", "ж"]), self.pattern(depth - 1));
                let times = self.pick(&["*", "+", "?", "{2}", "{0,2}", "{1,3}", "{2,}"]);
                format!("(?:{inner}){times}{}", self.pick(&["", "", "?"]))
            }
        }
    }

    fn text(&mut self) -> String {
        (0..self.below(12)).map(|_| self.pick(&["a", "b", "a", "b", "é", "ж", " ", "\n", "1", "-", "c", "😀"])).collect()
    }
}

/// Random patterns and texts with the answers of Perl 5.42.2 (`perl_cases.pl` wrote them). Every match is Perl's. Groups
/// differ in four of the 6,000: Perl goes round a loop once more when that reads nothing, which sets a group in it anew,
/// and it forgets a group of `(?:(x)|y){2}` but keeps the one of `(?:(x)|y)*`.
#[test]
fn random_patterns_match_as_perl_matches_them() {
    let plain = |text: &str| {
        let mut out = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            out.push(if c != '\\' {
                c
            } else if chars.next() == Some('n') {
                '\n'
            } else {
                '\\'
            });
        }
        out
    };
    let mut groups_differ = std::collections::BTreeSet::new();
    let mut different = Vec::new();
    for line in include_str!("perl_cases.txt").lines() {
        let [flags, pattern, text, expected] = line.split('\t').collect::<Vec<_>>()[..] else { panic!("{line}") };
        let (pattern, text) = (plain(pattern), plain(text));
        let program = program(&pattern, [false, flags.contains('i'), flags.contains('m'), false, false]);
        for machine in [found, simulated] {
            let offset = |at: usize| text[..at].chars().count();
            let mut answer = machine(&program, &text, 0, Place::Anywhere).map_or("no".into(), |bounds| {
                let parts = bounds.iter().map(|part| {
                    part.map_or("-".to_string(), |(first, last)| format!("{},{}", offset(first), offset(last)))
                });
                parts.collect::<Vec<_>>().join(" ")
            });
            // Perl's list of groups ends with the last one that is set.
            while let Some(shorter) = answer.strip_suffix(" -") {
                answer.truncate(shorter.len());
            }
            let whole = |answer: &str| answer.split(' ').next().map(String::from);
            if answer != expected && whole(&answer) == whole(expected) {
                groups_differ.insert(line);
            } else if answer != expected {
                different.push(format!("{line}\tours: {answer}"));
            }
        }
    }
    assert!(different.is_empty(), "{} differ:\n{}", different.len(), different[..different.len().min(40)].join("\n"));
    assert_eq!(groups_differ.len(), 4, "{groups_differ:#?}");
}

/// Every match of random patterns, from every position, as the `regex` crate finds it; and both machines agree.
/// A loop reads at least one character here: around one that can read nothing the crate differs from Perl.
#[test]
fn random_patterns_match_as_the_regex_crate_matches_them() {
    let mut random = Random(0x1546_2026_1217_0001);
    let mut compared = 0;
    for _ in 0..if cfg!(debug_assertions) { 3_000 } else { 60_000 } {
        let pattern = random.pattern(4);
        let multiline = random.below(4) == 0;
        let ignore_case = random.below(4) == 0;
        let ours = program(&pattern, [false, ignore_case, multiline, false, false]);
        let flags = format!("(?{}{}u)", if multiline { "m" } else { "" }, if ignore_case { "i" } else { "" });
        let Ok(theirs) = fancy_regex::Regex::new(&format!("{flags}{pattern}")) else { continue };
        for _ in 0..4 {
            let text = random.text();
            for from in (0..=text.len()).filter(|at| text.is_char_boundary(*at)) {
                let expected: Option<Bounds> = theirs
                    .captures_from_pos(&text, from)
                    .unwrap()
                    .map(|groups| (0..groups.len()).map(|at| groups.get(at).map(|part| (part.start(), part.end()))).collect());
                assert_eq!(found(&ours, &text, from, Place::Anywhere), expected, "{flags}{pattern} on {text:?} from {from}");
                assert_eq!(
                    simulated(&ours, &text, from, Place::Anywhere),
                    expected,
                    "all ways at once: {flags}{pattern} on {text:?} from {from}"
                );
                compared += 1;
            }
            for place in [Place::Prefix, Place::Entire] {
                assert_eq!(found(&ours, &text, 0, place), simulated(&ours, &text, 0, place), "{pattern} on {text:?}, {place:?}");
            }
        }
    }
    assert!(compared > 30_000, "{compared}");
}

/// Patterns that take a backtracking engine exponential or quadratic time, on texts long enough to show it.
#[test]
fn no_pattern_is_slower_than_linear() {
    let many = "a".repeat(200_000);
    let pairs = "ab".repeat(100_000);
    for (pattern, text) in [
        ("(a+)+$", format!("{many}b")),
        ("(?:a|a)*b", many.clone()),
        ("(a*)*c", many.clone()),
        ("\\w+=", many.clone()),
        ("\\w+\\b=", many.clone()),
        ("(?:ab)*c", pairs.clone()),
        ("(?:\\w+;|\\w+,)*x", many.clone()),
        ("(?:a?){30}a{30}b", many[..20_000].to_string()),
        (".*.*=.*", many.clone()),
        ("(?:\\w+-?)*\\.", pairs),
    ] {
        let program = program(pattern, [false; 5]);
        assert_eq!(found(&program, &text, 0, Place::Anywhere), None, "{pattern}");
    }
}

/// When the marks run out the other machine goes on from the same start.
#[test]
fn a_search_goes_on_when_the_marks_run_out() {
    let text = format!("-{}!", "ab".repeat(MARK_BITS));
    let program = program("(?:(a)|(b))+!", [false; 5]);
    let end = text.len();
    assert_eq!(
        found(&program, &text, 0, Place::Anywhere),
        Some(vec![Some((1, end)), Some((end - 3, end - 2)), Some((end - 2, end - 1))])
    );
}
