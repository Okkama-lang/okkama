//! `runtime/unicode_character`: свойства символов (`unicode.dat`, Unicode
//! 17.0.0 из ICU4C 78, `tools/runtime-data/gen-unicode.c`) и ширина графем
//! для терминала. Кластеры даёт unicode-segmentation, тоже Unicode 17.0.0:
//! у кластеров и ширины одна версия (#1019), её закрепляет тест ниже.
use super::Error;
use super::support::{int_value, text};
use crate::data;
use crate::{Value, abi::Native};
use std::collections::HashMap;
use unicode_segmentation::UnicodeSegmentation;

struct Tables {
    properties: HashMap<&'static str, Vec<(u32, u32, &'static str)>>,
    algorithmic: Vec<(u32, u32, &'static str)>,
    hangul: Vec<(u32, u32)>,
    numeric: HashMap<u32, &'static str>,
    names: HashMap<u32, &'static str>,
}

fn tables() -> &'static Tables {
    static TABLES: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let mut tables = Tables {
            properties: HashMap::new(),
            algorithmic: data::ranges(data::unicode(), "A"),
            hangul: Vec::new(),
            numeric: HashMap::new(),
            names: HashMap::new(),
        };
        let hex = |text: &str| u32::from_str_radix(text, 16).expect("hex");
        for line in data::unicode().lines() {
            let mut parts = line.splitn(4, ' ');
            match parts.next() {
                Some("R") => {
                    let property = parts.next().expect("property");
                    let from = hex(parts.next().expect("from"));
                    let to = hex(parts.next().expect("to"));
                    tables.properties.entry(property).or_default().push((from, to, ""));
                }
                Some("H") => {
                    let from = hex(parts.next().expect("from"));
                    let to = hex(parts.next().expect("to"));
                    tables.hangul.push((from, to));
                }
                Some("N") => {
                    let point = hex(parts.next().expect("point"));
                    tables.numeric.insert(point, parts.next().expect("value"));
                }
                Some("M") => {
                    let mut name = line.splitn(3, ' ').skip(1);
                    let point = hex(name.next().expect("point"));
                    tables.names.insert(point, name.next().expect("name"));
                }
                _ => {}
            }
        }
        tables
    })
}

fn has(property: &str, point: u32) -> bool {
    tables()
        .properties
        .get(property)
        .is_some_and(|ranges| data::find(ranges, point).is_some())
}

const JAMO_L: [&str; 19] = [
    "G", "GG", "N", "D", "DD", "R", "M", "B", "BB", "S", "SS", "", "J", "JJ", "C", "K", "T", "P", "H",
];
const JAMO_V: [&str; 21] = [
    "A", "AE", "YA", "YAE", "EO", "E", "YEO", "YE", "O", "WA", "WAE", "OE", "YO", "U", "WEO", "WE",
    "WI", "YU", "EU", "YI", "I",
];
const JAMO_T: [&str; 28] = [
    "", "G", "GG", "GS", "N", "NJ", "NH", "D", "L", "LG", "LM", "LB", "LS", "LT", "LP", "LH", "M",
    "B", "BS", "S", "SS", "NG", "J", "C", "K", "T", "P", "H",
];

fn name(point: u32) -> String {
    let tables = tables();
    if let Some(name) = tables.names.get(&point) {
        return name.to_string();
    }
    if let Some(prefix) = data::find(&tables.algorithmic, point) {
        return format!("{}-{point:X}", prefix.replace('_', " "));
    }
    if tables.hangul.iter().any(|(from, to)| (*from..=*to).contains(&point)) {
        let index = (point - 0xAC00) as usize;
        return format!(
            "HANGUL SYLLABLE {}{}{}",
            JAMO_L[index / 588],
            JAMO_V[(index % 588) / 28],
            JAMO_T[index % 28]
        );
    }
    String::new()
}

fn numeric(point: u32) -> Option<f64> {
    let value = tables().numeric.get(&point)?;
    if let Some((numerator, denominator)) = value.split_once('/')
        && let (Ok(numerator), Ok(denominator)) = (numerator.parse::<f64>(), denominator.parse::<f64>()) {
            return Some(numerator / denominator);
        }
    value.parse().ok()
}

/// The ranges that say how wide a character is when it stands alone.
struct Widths {
    /// Marks and the default ignorable: no column.
    none: Vec<(u32, u32)>,
    /// Emoji shown as such, and the East Asian wide and full-width: two.
    two: Vec<(u32, u32)>,
}

fn widths() -> &'static Widths {
    static WIDTHS: std::sync::OnceLock<Widths> = std::sync::OnceLock::new();
    WIDTHS.get_or_init(|| {
        let joined = |names: &[&str]| {
            let mut ranges: Vec<(u32, u32)> = names
                .iter()
                .filter_map(|name| tables().properties.get(name))
                .flat_map(|ranges| ranges.iter().map(|(from, to, _)| (*from, *to)))
                .collect();
            ranges.sort_unstable();
            let mut merged: Vec<(u32, u32)> = Vec::new();
            for (from, to) in ranges {
                match merged.last_mut() {
                    Some(last) if from <= last.1 + 1 => last.1 = last.1.max(to),
                    _ => merged.push((from, to)),
                }
            }
            merged
        };
        Widths { none: joined(&["M", "DI"]), two: joined(&["EPres", "W", "F"]) }
    })
}

fn within(ranges: &[(u32, u32)], point: u32) -> bool {
    let after = ranges.partition_point(|(from, _)| *from <= point);
    after > 0 && point <= ranges[after - 1].1
}

/// Whether `c` takes one column and joins no cluster with another such character: Latin, Greek and Cyrillic letters, digits
/// and signs. Text of them needs neither clusters nor tables; a test compares it with both.
fn plain(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{a0}'..='\u{ac}' | '\u{ae}'..='\u{2ff}' | '\u{370}'..='\u{482}' | '\u{48a}'..='\u{52f}')
}

fn width(cluster: &str) -> usize {
    let widths = widths();
    let mut characters = cluster.chars();
    if let (Some(alone), None) = (characters.next(), characters.next()) {
        let point = u32::from(alone);
        return if within(&widths.none, point) { 0 } else { 1 + usize::from(within(&widths.two, point)) };
    }
    let points: Vec<u32> = cluster.chars().map(u32::from).collect();
    if points.iter().all(|point| within(&widths.none, *point)) {
        return 0;
    }
    let regional = points.iter().filter(|point| has("RI", **point)).count();
    let fe0f = points.contains(&0xFE0F);
    let fe0e = points.contains(&0xFE0E);
    let zwj = points.contains(&0x200D);
    let emoji = points.iter().any(|point| has("E", *point));
    let pictographic = points.iter().any(|point| has("EP", *point));
    let presentation = points.iter().any(|point| has("EPres", *point));
    // (?s).*[0-9#*]\x{FE0F}?\x{20E3}.*
    let keycap = points.windows(2).enumerate().any(|(index, pair)| {
        let base = |point: u32| char::from_u32(point).is_some_and(|c| c.is_ascii_digit() || c == '#' || c == '*');
        (base(pair[0]) && pair[1] == 0x20E3)
            || (base(pair[0]) && pair[1] == 0xFE0F && points.get(index + 2) == Some(&0x20E3))
    });
    if regional >= 2 || keycap || (fe0f && emoji) || (zwj && pictographic) || (!fe0e && presentation) {
        return 2;
    }
    let wide = |point: &u32| !within(&widths.none, *point) && (has("W", *point) || has("F", *point));
    1 + usize::from(points.iter().any(wide))
}

/// The plain start of `text` as (bytes, columns), without its last character when more follows: a mark may join that one.
fn plain_start(text: &str) -> (usize, usize) {
    let (mut before, mut bytes, mut columns) = (0, 0, 0);
    for c in text.chars() {
        if !plain(c) {
            return (before, columns.max(1) - 1);
        }
        before = bytes;
        bytes += c.len_utf8();
        columns += 1;
    }
    (bytes, columns)
}

/// The columns `text` takes, or -1 - index for a control character at index (in characters).
pub fn display_columns(text: &str) -> i64 {
    let refused = display_invalid_index(text);
    if refused >= 0 {
        return -1 - refused;
    }
    if text.is_ascii() {
        return text.len() as i64;
    }
    let (bytes, columns) = plain_start(text);
    (columns + text[bytes..].graphemes(true).map(width).sum::<usize>()) as i64
}

/// The longest start of `text`, in whole clusters, that takes at most `columns` columns.
pub fn display_start(text: &str, columns: i64) -> &str {
    let (mut end, plain) = plain_start(text);
    if let Ok(columns) = usize::try_from(columns)
        && columns < plain {
            let cut = text.char_indices().nth(columns).map_or(text.len(), |(at, _)| at);
            return &text[..cut];
        }
    let mut left = columns - plain as i64;
    if left < 0 {
        return "";
    }
    for cluster in text[end..].graphemes(true) {
        left -= width(cluster) as i64;
        if left < 0 {
            break;
        }
        end += cluster.len();
    }
    &text[..end]
}

/// `text` in pieces of whole clusters, each at most `columns` columns wide; a cluster wider than that is a piece of its own.
/// An empty text is one empty piece.
pub fn display_pieces(text: &str, columns: i64) -> Vec<&str> {
    let (mut pieces, mut start, mut end, mut used) = (Vec::new(), 0, 0, 0);
    for cluster in text.graphemes(true) {
        let size = width(cluster) as i64;
        if end > start && used + size > columns {
            pieces.push(&text[start..end]);
            (start, used) = (end, 0);
        }
        end += cluster.len();
        used += size;
    }
    if end > start || pieces.is_empty() {
        pieces.push(&text[start..end]);
    }
    pieces
}

fn character(value: &Value) -> Result<u32, Error> {
    Ok(u32::from(value.as_char()?))
}

/// The index in characters of the first character of category Cc, Zl or Zp (C0, DEL, C1, U+2028,
/// U+2029), or -1. Bytes are scanned, not characters, and not through the category table, which
/// cost 16 ns a character on every log line (#1180): C0 and DEL are single bytes, C1 is
/// `C2 80..9F` and U+2028/U+2029 are `E2 80 A8/A9`, and `C2`/`E2` only ever lead a character.
pub fn display_invalid_index(text: &str) -> i64 {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(step) = bytes[at..].iter().position(|&byte| byte < 0x20 || byte == 0x7f || byte == 0xc2 || byte == 0xe2) {
        at += step;
        let hit = match bytes[at] {
            0xc2 => matches!(bytes.get(at + 1), Some(0x80..=0x9f)),
            0xe2 => bytes.get(at + 1) == Some(&0x80) && matches!(bytes.get(at + 2), Some(0xa8 | 0xa9)),
            _ => true,
        };
        if hit {
            return text[..at].chars().count() as i64;
        }
        at += 1;
    }
    -1
}

pub fn execute(native: Native, args: &[Value]) -> Result<Value, Error> {
    let operation = native.name();
    match operation {
        "character_name" => Ok(text(name(character(&args[0])?))),
        "category_code" => Ok(text(data::category(character(&args[0])?))),
        "character_combining_class" => Ok(int_value(i64::from(data::combining_class(character(&args[0])?)))),
        "character_is_numeric" => Ok(Value::Bool(numeric(character(&args[0])?).is_some())),
        "character_numeric_value" => Ok(Value::Float(numeric(character(&args[0])?).unwrap_or(0.0))),
        _ => Err(Error::Unsupported(format!(
            "native provider is not implemented: {}",
            native.symbol()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths(text: &str) -> Vec<usize> {
        text.graphemes(true).map(width).collect()
    }

    #[test]
    fn the_byte_scan_finds_the_first_breaking_character() {
        let breaks = |c: char| matches!(data::category(u32::from(c)), "Cc" | "Zl" | "Zp");
        let reference = |text: &str| text.chars().position(breaks).map_or(-1, |at| at as i64);
        for code in 0..=0x10ffff_u32 {
            if let Some(c) = char::from_u32(code) {
                for text in [format!("{c}"), format!("aж{c}b"), format!("ж🙂{c}\u{7f}"), format!("{c}\u{2029}")] {
                    assert_eq!(display_invalid_index(&text), reference(&text), "U+{code:04X} in {text:?}");
                }
            }
        }
        assert_eq!(display_invalid_index(""), -1);
        assert_eq!(display_invalid_index("plain ж 🙂"), -1);
        assert_eq!(display_invalid_index("\u{a0}\u{2027}\u{202a}\u{c2}\u{e2}"), -1);
    }

    /// Plain characters stand alone beside one another, one column each, and a lone character is as wide as the properties say.
    #[test]
    fn the_short_ways_agree_with_the_clusters_and_the_tables() {
        let all: Vec<char> = (0..=0x10ffff_u32).filter_map(char::from_u32).collect();
        for &c in &all {
            let point = u32::from(c);
            let expected = if has("M", point) || has("DI", point) {
                0
            } else if has("EPres", point) || has("W", point) || has("F", point) {
                2
            } else {
                1
            };
            let alone = c.to_string();
            assert_eq!(width(&alone), expected, "U+{point:04X}");
            if plain(c) {
                assert_eq!(expected, 1, "U+{point:04X}");
            }
        }
        let plain: String = all.iter().copied().filter(|c| plain(*c)).collect();
        assert_eq!(plain.graphemes(true).count(), plain.chars().count());
        for &c in &all {
            for text in [format!("aЯ{c}"), format!("é{c}Ω")] {
                if display_invalid_index(&text) < 0 {
                    let sum: usize = text.graphemes(true).map(width).sum();
                    assert_eq!(display_columns(&text), sum as i64, "U+{:04X}", u32::from(c));
                }
            }
        }
    }

    #[test]
    fn a_text_is_cut_at_clusters() {
        assert_eq!(display_columns(""), 0);
        assert_eq!(display_columns("é界👩\u{200d}💻"), 5);
        assert_eq!(display_columns("界\n"), -2);
        assert_eq!(display_columns("\u{301}"), 0);
        assert_eq!(display_start("a界b", 2), "a");
        assert_eq!(display_start("a界b", 3), "a界");
        assert_eq!(display_start("界", 1), "");
        assert_eq!(display_start("a\u{301}b", 1), "a\u{301}");
        assert_eq!(display_start("ab", -1), "");
        assert_eq!(display_start("", -1), "");
        assert_eq!(display_start("жук", 2), "жу");
        assert_eq!(display_start("жук\u{301}a", 3), "жук\u{301}");
        assert_eq!(display_start("ab", 0), "");
        assert_eq!(display_pieces("", 3), [""]);
        assert_eq!(display_pieces("a界bcd", 3), ["a界", "bcd"]);
        assert_eq!(display_pieces("a界", 1), ["a", "界"]);
        assert_eq!(display_pieces("\u{301}ab", 1), ["\u{301}a", "b"]);
    }

    #[test]
    fn widths_and_clusters_follow_one_unicode_version() {
        // unicode.dat names its version; unicode-segmentation is "1" in
        // Cargo.toml, so an update to a newer Unicode must regenerate the table.
        let table = data::unicode()
            .lines()
            .find_map(|line| line.strip_prefix("V "))
            .expect("unicode.dat names its Unicode version");
        let (major, minor, update) = unicode_segmentation::UNICODE_VERSION;
        assert_eq!(table, format!("{major}.{minor}.{update}"));
    }

    #[test]
    fn a_mark_of_unicode_17_takes_no_column() {
        // U+1ADD COMBINING DOT-AND-RING BELOW, Unicode 17.0, ccc 220.
        assert_eq!(widths("\u{1ADD}"), [0]);
        assert_eq!(widths("\u{1ADD}\u{1ADD}"), [0]);
        assert_eq!(widths("a\u{1ADD}b"), [1, 1]);
        assert_eq!(
            "a\u{1ADD}b".graphemes(true).collect::<Vec<_>>(),
            ["a\u{1ADD}", "b"]
        );
        assert_eq!(data::combining_class(0x1ADD), 220);
        assert_eq!(data::category(0x1ADD), "Mn");
    }

    #[test]
    fn an_emoji_of_unicode_17_takes_two_columns() {
        // U+1FACD ORCA, Unicode 17.0, Emoji_Presentation.
        assert_eq!(widths("\u{1FACD}"), [2]);
        assert_eq!(widths("\u{1FACD}a"), [2, 1]);
        assert_eq!(name(0x1FACD), "ORCA");
        // U+16FF2 CHINESE SMALL SIMPLIFIED ER, Unicode 17.0, East Asian Wide.
        assert_eq!(widths("\u{16FF2}"), [2]);
    }
}
