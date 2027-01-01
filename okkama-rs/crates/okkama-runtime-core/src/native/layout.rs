//! Layout of plain text for `runtime/layout`: an indentation taken off, paragraphs filled, a text cut at a word. Widths
//! count characters, as `length()` of a string does; the columns of a terminal are in `unicode`.
use unicode_segmentation::UnicodeSegmentation;

fn length(text: &str) -> i64 {
    text.chars().count() as i64
}

/// White space a line may be broken at: all of it but the no-break spaces.
fn breaks(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2007}' | '\u{202f}')
}

fn indentation(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// The lines of `text` with what ends each: `\r\n`, `\n`, `\r`, or nothing for the last.
fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let body = rest.find(['\r', '\n']).unwrap_or(rest.len());
        let ending = if rest[body..].starts_with("\r\n") { 2 } else { usize::from(body < rest.len()) };
        let line = (&rest[..body], &rest[body..body + ending]);
        rest = &rest[body + ending..];
        Some(line)
    })
}

/// `text` without the spaces and tabs that every line with something in it starts with. A line of nothing else is left
/// empty.
pub fn dedented(text: &str) -> String {
    let mut margin: Option<&str> = None;
    for (line, _) in lines(text) {
        let body = line.trim_start_matches(indentation);
        if body.is_empty() {
            continue;
        }
        let own = &line[..line.len() - body.len()];
        margin = Some(match margin {
            None => own,
            Some(shared) => {
                let same = shared.bytes().zip(own.bytes()).take_while(|(a, b)| a == b).count();
                &shared[..same]
            }
        });
    }
    let margin = margin.map_or(0, str::len);
    let mut out = String::with_capacity(text.len());
    for (line, ending) in lines(text) {
        if !line.trim_start_matches(indentation).is_empty() {
            out.push_str(&line[margin..]);
        }
        out.push_str(ending);
    }
    out
}

/// `text` with `prefix` before every line with something in it; one of white space alone stays as it is.
pub fn indented(text: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4 + prefix.len());
    for (line, ending) in lines(text) {
        if !line.trim_start().is_empty() {
            out.push_str(prefix);
        }
        out.push_str(line);
        out.push_str(ending);
    }
    out
}

/// The words of `text`, each with its length and whether an empty line stands before it.
fn words(text: &str) -> impl Iterator<Item = (&str, i64, bool)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = rest.find(|c| !breaks(c))?;
        // One character is the common gap, and no empty line.
        let apart = start > 1 && lines(&rest[..start]).filter(|(_, ending)| !ending.is_empty()).nth(1).is_some();
        rest = &rest[start..];
        let mut size = 0;
        let end = rest.find(|c| {
            let ends = breaks(c);
            size += i64::from(!ends);
            ends
        });
        let end = end.unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        Some((word, size, apart))
    })
}

/// The paragraphs of `text` in lines of whole words, at most `width` characters long, with an empty line between two
/// paragraphs. A word longer than that stands on a line of its own.
pub fn wrapped(text: &str, width: i64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut used = 0;
    for (word, size, apart) in words(text) {
        if out.is_empty() {
            used = size;
        } else if apart {
            out.push_str("\n\n");
            used = size;
        } else if size < width - used {
            out.push(' ');
            used += 1 + size;
        } else {
            out.push('\n');
            used = size;
        }
        out.push_str(word);
    }
    out
}

/// `text` on one line of at most `width` characters, its words one space apart. One that is cut ends with `ellipsis`,
/// unless that alone is longer, and is cut after a word; only the first word is ever divided, between two clusters.
pub fn shortened(text: &str, width: i64, ellipsis: &str) -> String {
    let (mut line, mut used) = (String::new(), -1);
    for (word, size, _) in words(text) {
        if used >= 0 {
            line.push(' ');
        }
        line.push_str(word);
        used += 1 + size;
        if used > width {
            break;
        }
    }
    if used <= width {
        return line;
    }
    let ending = length(ellipsis);
    let (room, ellipsis) = if ending > width { (width, "") } else { (width - ending, ellipsis) };
    let full = line.char_indices().nth(room as usize).map_or(line.len(), |(at, _)| at);
    let end = if line[full..].starts_with(' ') { Some(full) } else { line[..full].rfind(' ') };
    let end = end.unwrap_or_else(|| {
        line.grapheme_indices(true).map(|(at, _)| at).take_while(|&at| at <= full).last().unwrap_or(0)
    });
    line.truncate(end);
    line.push_str(ellipsis);
    line
}
