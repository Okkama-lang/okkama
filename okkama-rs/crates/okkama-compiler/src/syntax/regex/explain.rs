//! Why a pattern or a replacement is refused, in words, and the text that mends it (#1546). The runtime's parser gives
//! the place; what stands there tells what was meant.

use okkama_runtime_core::regex_dialect::{CompileFailure, identifier};

use super::{RegexGroup, ReplacementPart};

/// The message, the scalars it is about (`None`: the whole pattern) and the pattern to write instead.
pub(super) type Reason = (String, Option<(usize, usize)>, Option<String>);

/// The offset of the `)` that closes the `(` at `opening`.
pub(super) fn closing(pattern: &[char], opening: usize) -> Option<usize> {
    let mut open = Vec::new();
    let mut class = false;
    let mut at = 0;
    while at < pattern.len() {
        match pattern[at] {
            '\\' => at += 1,
            '[' if !class => class = true,
            ']' if class => class = false,
            '(' if !class => open.push(at),
            ')' if !class && open.pop() == Some(opening) => return Some(at),
            _ => {}
        }
        at += 1;
    }
    None
}

/// Whether the group from `opening` to `end` can lose its parentheses: nothing repeats it and nothing in it needs them.
pub(super) fn plain_group(pattern: &[char], opening: usize, end: usize) -> bool {
    !matches!(pattern.get(end + 1), Some('*' | '+' | '?' | '{')) && !pattern[opening..end].contains(&'|')
}

/// The first bracket of `pattern` that nothing closes.
fn unclosed(pattern: &[char]) -> Option<usize> {
    let mut open = Vec::new();
    let mut class = None;
    let mut at = 0;
    while at < pattern.len() {
        match pattern[at] {
            '\\' => at += 1,
            '[' if class.is_none() => class = Some(at),
            ']' if class.is_some() => class = None,
            '(' if class.is_none() => open.push(at),
            ')' if class.is_none() => {
                open.pop();
            }
            _ => {}
        }
        at += 1;
    }
    class.or_else(|| open.pop())
}

/// Whether a `[` of `pattern` has no `]`.
pub(super) fn open_class(pattern: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    inside_class(&pattern, pattern.len())
}

fn inside_class(pattern: &[char], place: usize) -> bool {
    let mut class = false;
    let mut at = 0;
    while at < place.min(pattern.len()) {
        match pattern[at] {
            '\\' => at += 1,
            '[' => class = true,
            ']' => class = false,
            _ => {}
        }
        at += 1;
    }
    class
}

/// `pattern` with the scalars `from..to` replaced by `by`.
fn put(pattern: &[char], from: usize, to: usize, by: &str) -> Option<String> {
    let mut out: String = pattern[..from].iter().collect();
    out.push_str(by);
    out.extend(&pattern[to..]);
    Some(out)
}

pub(super) fn failure(text: &str, failure: &CompileFailure) -> Reason {
    let pattern: Vec<char> = text.chars().collect();
    match *failure {
        CompileFailure::Syntax(offset) => syntax(&pattern, offset as usize),
        CompileFailure::UnknownProperty(offset, length) => {
            let (from, to) = (offset as usize, (offset + length) as usize);
            let name: String = pattern[from..to].iter().collect();
            let message = format!(
                "There is no Unicode property \"{name}\". \\p{{…}} takes a category (Lu, Letter), a script (Greek, Cyrillic) or a property (Alphabetic, White_Space)."
            );
            (message, Some((from, to)), None)
        }
        CompileFailure::Limit(kind, limit) => {
            let message = match kind {
                0 => format!("The pattern is longer than {limit} characters. Build it from parts with Regex(\"…\"), or match in steps."),
                1 => format!("The pattern nests groups deeper than {limit} levels."),
                2 => format!("The pattern has more than {limit} groups. Parentheses that only group are written (?:…)."),
                _ => format!("The pattern is too large: its repetitions unfold to more than {limit} states. Use smaller counts in {{…}}."),
            };
            (message, None, None)
        }
    }
}

fn syntax(pattern: &[char], at: usize) -> Reason {
    let before = |text: &str| {
        let text: Vec<char> = text.chars().collect();
        at >= text.len() && pattern[at - text.len()..at] == text[..]
    };
    let here = pattern.get(at).copied();
    let one = Some((at, (at + 1).min(pattern.len())));
    if before("(?<") {
        return group_name(pattern, at);
    }
    if before("(?") {
        return group_kind(pattern, at);
    }
    if before("\\") && here.is_some() {
        return escape(pattern, at);
    }
    if before("\\x") {
        let digits = pattern[at..].iter().take(2).filter(|ch| ch.is_ascii_hexdigit()).count();
        let code: String = pattern[at..at + digits].iter().collect();
        let mended = if digits > 0 { put(pattern, at - 2, at + digits, &format!("\\x{{{code}}}")) } else { None };
        return ("A character code is written in braces: \\x{41}.".into(), Some((at - 2, at + digits)), mended);
    }
    if let Some(open) = unclosed(pattern)
        && here.is_none()
    {
        let (bracket, close) = if pattern[open] == '[' { ('[', ']') } else { ('(', ')') };
        let message = format!("\"{bracket}\" has no closing \"{close}\". The character itself is \\{bracket}.");
        return (message, Some((open, open + 1)), None);
    }
    if inside_class(pattern, at) {
        return class(pattern, at);
    }
    match here {
        Some(')') => ("\")\" closes nothing. The character itself is \\).".into(), one, put(pattern, at, at, "\\")),
        Some(']') => bracket(pattern, at),
        Some('}') if count(pattern, at).is_some() => {
            ("A count in braces is {n}, {n,} or {n,m}.".into(), one, None)
        }
        Some('}') => ("\"}\" closes nothing. The character itself is \\}.".into(), one, put(pattern, at, at, "\\")),
        Some('*' | '+' | '?' | '{') => repeated(pattern, at),
        _ => {
            if let Some((open, minimum)) = count(pattern, at) {
                if let Some((end, mended)) = reversed_count(pattern, open) {
                    let message = "A count in braces goes from the smaller number to the larger one.";
                    return (message.into(), Some((open, end)), put(pattern, open, end, &mended));
                }
                if here == Some(',') && minimum.is_empty() {
                    return ("A count in braces starts with its least number.".into(), Some((open, at + 1)), put(pattern, at, at, "0"));
                }
                if minimum.chars().all(|ch| ch.is_ascii_digit()) && here.is_some_and(|ch| ch.is_ascii_digit()) {
                    let message = "A count in braces goes from the smaller number to the larger one, and neither is over 4096.";
                    return (message.into(), one, None);
                }
                let message = "After \"{\" comes a count: {2}, {2,} or {2,5}. The character itself is \\{.";
                return (message.into(), Some((open, open + 1)), put(pattern, open, open, "\\"));
            }
            ("The pattern is not valid here.".into(), one, None)
        }
    }
}

/// The end of the count `{5,2}` at `open`, and `{2,5}`.
fn reversed_count(pattern: &[char], open: usize) -> Option<(usize, String)> {
    let end = open + pattern[open..].iter().position(|ch| *ch == '}')?;
    let inner: String = pattern[open + 1..end].iter().collect();
    let (from, to) = inner.split_once(',')?;
    (from.parse::<u32>().ok()? > to.parse::<u32>().ok()?).then(|| (end + 1, format!("{{{to},{from}}}")))
}

/// The `{` whose count stands before `at`, and what is written between them.
fn count(pattern: &[char], at: usize) -> Option<(usize, String)> {
    let open = pattern[..at].iter().rposition(|ch| *ch == '{')?;
    let inner: String = pattern[open + 1..at].iter().collect();
    (inner.chars().all(|ch| ch.is_ascii_digit() || ch == ',') && (open == 0 || pattern[open - 1] != '\\')).then_some((open, inner))
}

fn group_name(pattern: &[char], at: usize) -> Reason {
    if matches!(pattern.get(at), Some('=' | '!')) {
        let message = "A pattern cannot look behind. Put that text into the match, and take the part you need with a group.";
        return (message.into(), Some((at - 3, at + 1)), None);
    }
    let length = pattern[at..].iter().take_while(|ch| !matches!(ch, '>' | ')' | '(')).count();
    let name: String = pattern[at..at + length].iter().collect();
    let place = Some((at, at + length));
    if pattern.get(at + length) != Some(&'>') {
        let mended = identifier(&name).then(|| put(pattern, at + length, at + length, ">")).flatten();
        return ("The name of a group ends with \">\": (?<name>…).".into(), place, mended);
    }
    if identifier(&name) {
        return (format!("The pattern has two groups named \"{name}\". Give them different names."), place, None);
    }
    let mut mended: String = name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }).collect();
    if !mended.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
        mended.insert_str(0, "group_");
    }
    let message = "The name of a group is a letter and then letters, digits and \"_\".";
    (message.into(), place, if name.is_ascii() && !name.is_empty() { put(pattern, at, at + length, &mended) } else { None })
}

/// `(?i)…`: the flags to write after the regex, whose own are `letters`, and the pattern without them.
pub(super) fn inline_flags<'p>(pattern: &'p str, letters: &str) -> Option<(String, &'p str)> {
    let (inline, rest) = pattern.strip_prefix("(?")?.split_once(')')?;
    let known = !inline.is_empty() && !rest.is_empty() && inline.chars().all(|letter| "imsxa".contains(letter));
    let mut all = letters.to_string();
    for letter in inline.chars().filter(|_| known) {
        if !all.contains(letter) {
            all.push(letter);
        }
    }
    known.then_some((all, rest))
}

/// `(?` and something that is not `:` or `<`.
fn group_kind(pattern: &[char], at: usize) -> Reason {
    let rest: String = pattern[at..].iter().take(2).collect();
    let place = Some((at - 2, (at + 1).min(pattern.len())));
    let message = match rest.chars().next() {
        Some('=' | '!') => {
            "A pattern cannot look ahead. Match the text and take the part you need with a group, or test two patterns: text =~ m/…/ && text !~ m/…/."
        }
        Some('P') if rest == "P<" => {
            return ("A named group is written (?<name>…).".into(), place, put(pattern, at, at + 1, ""));
        }
        Some('\'') => {
            let mended = pattern[at + 1..].iter().position(|ch| *ch == '\'').and_then(|length| {
                let name: String = pattern[at + 1..at + 1 + length].iter().collect();
                put(pattern, at, at + length + 2, &format!("<{name}>"))
            });
            return ("A named group is written (?<name>…).".into(), place, mended);
        }
        Some('>') => {
            return ("An atomic group is not needed: a match never goes back over the text.".into(), place, put(pattern, at, at + 1, ":"));
        }
        Some('#') => "A comment in a pattern needs the flag \"x\"; it runs from \"#\" to the end of the line.",
        Some('i' | 'm' | 's' | 'x' | 'a' | '^' | '-') => "Flags stand after the regex and hold for all of it: m/…/i.",
        _ => "After \"(?\" comes \":\" for a group without a capture, or \"<name>\".",
    };
    (message.into(), place, None)
}

/// A backslash before a character that has no such escape.
fn escape(pattern: &[char], at: usize) -> Reason {
    let ch = pattern[at];
    let place = Some((at - 1, at + 1));
    let instead = |message: &str, by: &str| (message.to_string(), place, put(pattern, at - 1, at + 1, by));
    match ch {
        '1'..='9' => (
            format!("A pattern cannot refer to its own group \\{ch}. Give both places a name, (?<first>…) and (?<second>…), and compare: first == second."),
            place,
            None,
        ),
        'A' => instead("The start of the text is \"^\" (without the flag \"m\").", "^"),
        'z' | 'Z' => instead("The end of the text is \"$\" (without the flag \"m\").", "$"),
        'h' => instead("There is no \\h. Spaces and tabs are a class.", if inside_class(pattern, at) { " \\t" } else { "[ \\t]" }),
        'R' => instead("There is no \\R. A line break is \\r?\\n.", "(?:\\r?\\n)"),
        'f' => instead("There is no \\f. A character by its code is \\x{…}.", "\\x{c}"),
        'v' => instead("There is no \\v. A character by its code is \\x{…}.", "\\x{b}"),
        'e' => instead("There is no \\e. A character by its code is \\x{…}.", "\\x{1b}"),
        '0' => instead("There is no \\0. A character by its code is \\x{…}.", "\\x{0}"),
        'b' if inside_class(pattern, at) => instead("In a class \\b would be a backspace, written by its code.", "\\x{8}"),
        'u' => {
            let braces = pattern.get(at + 1) == Some(&'{');
            let from = at + 1 + usize::from(braces);
            let digits = pattern[from..].iter().take(if braces { 6 } else { 4 }).take_while(|ch| ch.is_ascii_hexdigit()).count();
            let code: String = pattern[from..from + digits].iter().collect();
            let end = from + digits + usize::from(braces);
            let mended = (digits > 0 && end <= pattern.len()).then(|| put(pattern, at - 1, end, &format!("\\x{{{code}}}"))).flatten();
            ("A character code in a pattern is \\x{…}.".into(), Some((at - 1, end.min(pattern.len()))), mended)
        }
        'Q' | 'E' => ("There is no \\Q…\\E. Put a backslash before each special character, or build the pattern with EscapedRegex of \"regex\".".into(), place, None),
        'K' | 'G' => (format!("There is no \\{ch}. Take the part you need with a group."), place, None),
        _ => (
            format!("There is no escape \\{ch}. The character itself is written without the backslash."),
            place,
            put(pattern, at - 1, at + 1, &ch.to_string()),
        ),
    }
}

fn class(pattern: &[char], at: usize) -> Reason {
    let one = Some((at, (at + 1).min(pattern.len())));
    if pattern.get(at) == Some(&']') {
        let message = "A class has at least one character. \"]\" inside it is written \\].";
        return (message.into(), one, put(pattern, at, at, "\\").filter(|_| pattern[at + 1..].contains(&']')));
    }
    let end = at + 1;
    let simple = |ch: Option<&char>| ch.is_some_and(|ch| ch.is_alphanumeric());
    if at >= 2 && pattern[at - 1] == '-' && simple(pattern.get(at)) && simple(pattern.get(at - 2)) {
        let mended = put(pattern, at - 2, end, &format!("{}-{}", pattern[at], pattern[at - 2]));
        return ("A range in a class goes from the smaller character to the larger one.".into(), Some((at - 2, end)), mended);
    }
    ("A range in a class stands between two characters. \"-\" itself is written \\-.".into(), one, None)
}

/// A `]` outside a class: the end of `[[:alpha:]]`, or a character.
fn bracket(pattern: &[char], at: usize) -> Reason {
    let text: String = pattern[..at].iter().collect();
    for (name, class) in [
        ("alpha", "\\p{Alphabetic}"),
        ("digit", "\\d"),
        ("alnum", "\\p{Alphabetic}\\d"),
        ("upper", "\\p{Uppercase}"),
        ("lower", "\\p{Lowercase}"),
        ("space", "\\s"),
        ("punct", "\\p{Punctuation}"),
        ("word", "\\w"),
    ] {
        let posix = format!("[:{name}:]");
        if let Some(byte) = text.find(&posix) {
            let from = text[..byte].chars().count();
            let to = from + posix.len();
            return (format!("There is no class {posix}."), Some((from, to)), put(pattern, from, to, class));
        }
    }
    ("\"]\" closes nothing. The character itself is \\].".into(), Some((at, at + 1)), put(pattern, at, at, "\\"))
}

/// A quantifier with nothing before it, or after another one.
fn repeated(pattern: &[char], at: usize) -> Reason {
    let ch = pattern[at];
    let place = Some((at, at + 1));
    let quantified = at > 0 && matches!(pattern[at - 1], '*' | '+' | '?' | '}') && (at < 2 || pattern[at - 2] != '\\');
    if quantified && ch == '+' {
        return ("\"+\" after a quantifier is not needed: a match never goes back over the text.".into(), place, put(pattern, at, at + 1, ""));
    }
    if quantified {
        return (format!("\"{ch}\" repeats a quantifier. The character itself is \\{ch}."), place, put(pattern, at, at, "\\"));
    }
    (format!("There is nothing before \"{ch}\" to repeat. The character itself is \\{ch}."), place, put(pattern, at, at, "\\"))
}

/// The message, its bytes in the replacement and the replacement to write instead.
type Refused = (String, usize, usize, Option<String>);

/// Reads the replacement `text` of a pattern with `groups`.
pub(super) fn replacement(text: &str, groups: &[RegexGroup]) -> Result<Vec<ReplacementPart>, Refused> {
    let mut parts = Vec::new();
    let mut plain = String::new();
    let mut at = 0;
    let instead = |from: usize, to: usize, by: &str| Some(format!("{}{by}{}", &text[..from], &text[to..]));
    while let Some(ch) = text[at..].chars().next() {
        let start = at;
        at += ch.len_utf8();
        match ch {
            '\\' => {
                let Some(escaped) = text[at..].chars().next() else { unreachable!("a part ends at an unescaped delimiter") };
                at += escaped.len_utf8();
                plain.push(match escaped {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    '\\' | '/' | '{' | '}' | '"' => escaped,
                    'u' if text[at..].starts_with('{') => {
                        let digits: String = text[at + 1..].chars().take_while(char::is_ascii_hexdigit).collect();
                        let end = at + 1 + digits.len();
                        let found = u32::from_str_radix(&digits, 16).ok().filter(|_| digits.len() <= 6).and_then(char::from_u32);
                        let (Some(found), true) = (found, text[end..].starts_with('}')) else {
                            let message = "A character code is \\u{…} with 1 to 6 hexadecimal digits of a Unicode character.";
                            return Err((message.into(), start, end, None));
                        };
                        at = end + 1;
                        found
                    }
                    '0'..='9' => {
                        let message = "A group in a replacement is written with a dollar sign.";
                        return Err((message.into(), start, at, instead(start, at, &format!("${escaped}"))));
                    }
                    '$' => return Err(("A dollar sign in a replacement is written twice.".into(), start, at, instead(start, at, "$$"))),
                    'U' | 'L' | 'E' | 'u' | 'l' => {
                        let message = "A replacement does not change the case of letters. Compute it from the match: qr/…/.replaced(text, (found is RegexMatch) is string { found.text().upper(); }).";
                        return Err((message.into(), start, at, None));
                    }
                    _ => {
                        let message = format!("There is no escape \\{escaped} in a replacement. The character itself is written without the backslash.");
                        return Err((message, start, at, instead(start, at, &escaped.to_string())));
                    }
                });
            }
            '$' => {
                let rest = &text[at..];
                if rest.starts_with('$') {
                    at += 1;
                    plain.push('$');
                    continue;
                }
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                let word = rest.bytes().take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_').count();
                let group = if digits > 0 {
                    at += digits;
                    let number = rest[..digits].parse::<usize>().ok().filter(|number| *number <= groups.len());
                    number.ok_or_else(|| missing_number(&rest[..digits], text, start, at, groups))?
                } else if rest.starts_with('{') {
                    let Some(length) = rest.find('}') else {
                        return Err(("A named group in a replacement is ${name}.".into(), start, text.len(), None));
                    };
                    let name = &rest[1..length];
                    at += length + 1;
                    if let Ok(number) = name.parse::<usize>() {
                        (number <= groups.len()).then_some(number).ok_or_else(|| missing_number(name, text, start, at, groups))?
                    } else {
                        let found = groups.iter().position(|group| group.name.as_deref() == Some(name));
                        found.map(|index| index + 1).ok_or_else(|| missing_name(name, text, start, at, groups))?
                    }
                } else if word > 0 {
                    let message = "A named group in a replacement is written in braces; a dollar sign itself is $$.";
                    let name = &rest[..word];
                    let known = groups.iter().any(|group| group.name.as_deref() == Some(name));
                    let by = if known { format!("${{{name}}}") } else { format!("$${name}") };
                    return Err((message.into(), start, at + word, instead(start, at + word, &by)));
                } else if rest.starts_with('&') {
                    return Err(("The whole match in a replacement is $0.".into(), start, at + 1, instead(start, at + 1, "$0")));
                } else {
                    return Err(("A dollar sign in a replacement is written twice.".into(), start, at, instead(start, at, "$$")));
                };
                if !plain.is_empty() {
                    parts.push(ReplacementPart::Text(std::mem::take(&mut plain)));
                }
                parts.push(ReplacementPart::Group(group));
            }
            _ => plain.push(ch),
        }
    }
    if !plain.is_empty() {
        parts.push(ReplacementPart::Text(plain));
    }
    Ok(parts)
}

fn missing_number(number: &str, text: &str, from: usize, to: usize, groups: &[RegexGroup]) -> Refused {
    let have = match groups.len() {
        0 => "the pattern has no groups. $0 is the whole match, and a dollar sign itself is $$.".to_string(),
        1 => "the pattern has one group, $1.".to_string(),
        count => format!("the pattern has {count} groups, $1 to ${count}."),
    };
    let mended = groups.is_empty().then(|| format!("{}$${number}{}", &text[..from], &text[to..]));
    (format!("There is no group ${number}: {have}"), from, to, mended)
}

fn missing_name(name: &str, text: &str, from: usize, to: usize, groups: &[RegexGroup]) -> Refused {
    let names: Vec<&str> = groups.iter().filter_map(|group| group.name.as_deref()).collect();
    if names.is_empty() {
        let message = format!("There is no group \"{name}\": the pattern has no named groups. Name one with (?<{name}>…). A replacement holds groups only, never variables.");
        return (message, from, to, None);
    }
    let near = names.iter().find(|known| crate::diagnostics::edit_distance(known, name) <= 2);
    let mended = near.map(|known| format!("{}${{{known}}}{}", &text[..from], &text[to..]));
    (format!("There is no group \"{name}\". The pattern names {}.", names.join(", ")), from, to, mended)
}
