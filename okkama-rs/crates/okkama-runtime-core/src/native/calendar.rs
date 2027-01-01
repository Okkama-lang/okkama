//! Dates, times and durations as text for `runtime/calendar`: patterns of fields read and written, an instant in RFC 3339,
//! a length of time in units. Sparrow's text provider calls these where the text is. Offsets count characters.

/// The fields of a pattern in this order; the offset from UTC is in seconds.
pub const YEAR: usize = 0;
pub const MONTH: usize = 1;
pub const DAY: usize = 2;
const HOUR: usize = 3;
const MINUTE: usize = 4;
const SECOND: usize = 5;
const NANOSECOND: usize = 6;
const OFFSET: usize = 7;
pub const FIELDS: usize = 8;

/// What a pattern may speak of.
pub const DATE: i64 = 1;
pub const TIME: i64 = 2;
pub const ZONE: i64 = 4;

/// Why nothing was read or written, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Pattern(usize),
    Text(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Piece {
    Literal(char),
    /// A field of so many digits; an unpadded one (`%-d`) has one to so many.
    Number { field: usize, width: usize, padded: bool },
    /// The first digits of the nanosecond.
    Fraction(usize),
    /// A point and one to nine digits, or nothing for a whole second.
    Point,
    /// `Z`, or a sign, hours and minutes, and seconds when there are any.
    Offset,
}

impl Piece {
    fn part(self) -> i64 {
        match self {
            Piece::Literal(_) => 0,
            Piece::Number { field: YEAR | MONTH | DAY, .. } => DATE,
            Piece::Number { .. } | Piece::Fraction(_) | Piece::Point => TIME,
            Piece::Offset => ZONE,
        }
    }

    fn field(self) -> Option<usize> {
        match self {
            Piece::Literal(_) => None,
            Piece::Number { field, .. } => Some(field),
            Piece::Fraction(_) | Piece::Point => Some(NANOSECOND),
            Piece::Offset => Some(OFFSET),
        }
    }
}

/// The piece `pattern` starts with and the rest; `None` for a `%` that begins no field.
fn piece(pattern: &str) -> Option<(Piece, &str)> {
    let mut rest = pattern.chars();
    let first = rest.next()?;
    if first != '%' {
        return Some((Piece::Literal(first), rest.as_str()));
    }
    let number = |field, padded| Some(Piece::Number { field, width: if field == YEAR { 4 } else { 2 }, padded });
    let named = |letter, padded| match letter {
        'Y' if padded => number(YEAR, padded),
        'm' => number(MONTH, padded),
        'd' => number(DAY, padded),
        'H' => number(HOUR, padded),
        'M' if padded => number(MINUTE, padded),
        'S' if padded => number(SECOND, padded),
        _ => None,
    };
    let found = match rest.next()? {
        '%' => Some(Piece::Literal('%')),
        'f' => Some(Piece::Fraction(9)),
        'z' => Some(Piece::Offset),
        '-' => named(rest.next()?, false),
        '.' => (rest.next()? == 'f').then_some(Piece::Point),
        digits @ ('3' | '6' | '9') => (rest.next()? == 'f').then_some(Piece::Fraction(digits as usize - '0' as usize)),
        letter => named(letter, true),
    };
    Some((found?, rest.as_str()))
}

/// The pieces of `pattern`, each with its place. A field that is not among `parts` is refused.
fn pieces(pattern: &str, parts: i64) -> impl Iterator<Item = Result<(Piece, usize), Fault>> {
    let (mut rest, mut at) = (pattern, 0);
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let Some((found, left)) = piece(rest).filter(|(found, _)| found.part() & !parts == 0) else {
            rest = "";
            return Some(Err(Fault::Pattern(at)));
        };
        let here = at;
        at += rest[..rest.len() - left.len()].chars().count();
        rest = left;
        Some(Ok((found, here)))
    })
}

/// Whether `pattern` can be read into `parts`: a date needs its three fields, a time its hour, an offset itself.
fn readable(pattern: &str, parts: i64) -> Result<(), Fault> {
    let mut seen = 0u32;
    for found in pieces(pattern, parts) {
        if let Some(field) = found?.0.field() {
            seen |= 1 << field;
        }
    }
    let mut needed = 0;
    for (part, fields) in [(DATE, 1 << YEAR | 1 << MONTH | 1 << DAY), (ZONE, 1 << OFFSET)] {
        if parts & part != 0 {
            needed |= fields;
        }
    }
    if parts == TIME {
        needed = 1 << HOUR;
    }
    if seen & needed == needed { Ok(()) } else { Err(Fault::Pattern(pattern.chars().count())) }
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 => 28 + i64::from(leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The number that `digits` ASCII digits at the start of `text` make.
fn number(text: &str, digits: usize) -> Option<i64> {
    let digits = text.as_bytes().get(..digits)?;
    digits.iter().try_fold(0, |value, digit| digit.is_ascii_digit().then(|| value * 10 + i64::from(digit - b'0')))
}

fn digits(text: &str, most: usize) -> usize {
    text.bytes().take(most).take_while(u8::is_ascii_digit).count()
}

/// An offset at the start of `text` in seconds, and its size.
fn offset(text: &str) -> Option<(i64, usize)> {
    if text.starts_with('Z') {
        return Some((0, 1));
    }
    let sign = match text.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let part = |at: usize, mark: bool, limit: i64| {
        let digits = if mark { text.get(at..)?.strip_prefix(':')? } else { text.get(at..)? };
        number(digits, 2).filter(|&value| value < limit)
    };
    let whole = part(1, false, 24)? * 3600 + part(3, true, 60)? * 60;
    Some(match part(6, true, 60) {
        Some(seconds) => (sign * (whole + seconds), 9),
        None => (sign * whole, 6),
    })
}

/// The fields of `text`, which is written as `pattern` says. What the pattern does not have is zero. A field that comes
/// twice must say the same, and the date must be in the calendar.
pub fn read(text: &str, pattern: &str, parts: i64) -> Result<[i64; FIELDS], Fault> {
    readable(pattern, parts)?;
    let mut fields = [0; FIELDS];
    // Where each field stands, in bytes.
    let mut places = [None; FIELDS];
    let mut at = 0;
    let fault = |at: usize| Fault::Text(text[..at].chars().count());
    for found in pieces(pattern, parts) {
        let (found, _) = found?;
        let rest = &text[at..];
        let (value, size) = match found {
            Piece::Literal(c) => {
                if !rest.starts_with(c) {
                    return Err(fault(at));
                }
                at += c.len_utf8();
                continue;
            }
            Piece::Number { width, padded, .. } => {
                let size = if padded { width } else { digits(rest, width).max(1) };
                (number(rest, size).ok_or_else(|| fault(at))?, size)
            }
            Piece::Fraction(size) => (number(rest, size).ok_or_else(|| fault(at))? * 10i64.pow(9 - size as u32), size),
            Piece::Point => match rest.strip_prefix('.') {
                Some(rest) => {
                    let size = digits(rest, 9);
                    if size == 0 {
                        return Err(fault(at + 1));
                    }
                    (number(rest, size).unwrap_or(0) * 10i64.pow(9 - size as u32), size + 1)
                }
                None => (0, 0),
            },
            Piece::Offset => offset(rest).ok_or_else(|| fault(at))?,
        };
        let field = found.field().expect("a field");
        if places[field].is_some() && fields[field] != value {
            return Err(fault(at));
        }
        places[field].get_or_insert(at);
        fields[field] = value;
        at += size;
    }
    if at < text.len() {
        return Err(fault(at));
    }
    let [year, month, day, hour, minute, second, ..] = fields;
    let sound = [
        (YEAR, year >= 1),
        (MONTH, (1..=12).contains(&month)),
        (DAY, day >= 1 && day <= month_days(year, month)),
        (HOUR, hour < 24),
        (MINUTE, minute < 60),
        (SECOND, second < 60),
    ];
    match sound.iter().find_map(|&(field, sound)| places[field].filter(|_| !sound)) {
        Some(place) => Err(fault(place)),
        None => Ok(fields),
    }
}

// Digits by hand: format! with widths cost more than the whole calendar.
fn push(mut value: i64, width: usize, out: &mut String) {
    let mut digits = [b'0'; 9];
    for digit in digits[..width].iter_mut().rev() {
        *digit = b'0' + (value % 10) as u8;
        value /= 10;
    }
    out.push_str(std::str::from_utf8(&digits[..width]).expect("ASCII digits"));
}

fn push_point(nanosecond: i64, out: &mut String) {
    if nanosecond != 0 {
        out.push('.');
        push(nanosecond, 9, out);
        out.truncate(out.trim_end_matches('0').len());
    }
}

fn push_offset(offset: i64, out: &mut String) {
    if offset == 0 {
        out.push('Z');
        return;
    }
    out.push(if offset < 0 { '-' } else { '+' });
    let size = offset.abs();
    push(size / 3600, 2, out);
    out.push(':');
    push(size / 60 % 60, 2, out);
    if size % 60 != 0 {
        out.push(':');
        push(size % 60, 2, out);
    }
}

/// `fields`, which are in their ranges, written as `pattern` says.
pub fn written(pattern: &str, parts: i64, fields: &[i64; FIELDS]) -> Result<String, Fault> {
    let mut out = String::with_capacity(pattern.len() + 12);
    for found in pieces(pattern, parts) {
        match found?.0 {
            Piece::Literal(c) => out.push(c),
            Piece::Number { field, padded: false, .. } if fields[field] < 10 => push(fields[field], 1, &mut out),
            Piece::Number { field, width, .. } => push(fields[field], width, &mut out),
            Piece::Fraction(size) => push(fields[NANOSECOND] / 10i64.pow(9 - size as u32), size, &mut out),
            Piece::Point => push_point(fields[NANOSECOND], &mut out),
            Piece::Offset => push_offset(fields[OFFSET], &mut out),
        }
    }
    Ok(out)
}

/// Days since 1970-01-01 to a proleptic Gregorian (year, month, day) (H. Hinnant, civil_from_days).
pub fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

const BILLION: i128 = 1_000_000_000;
/// The nanoseconds from 1970 to 0001-01-01T00:00:00Z and to 10000-01-01T00:00:00Z.
const YEARS: std::ops::Range<i128> = -62_135_596_800 * BILLION..253_402_300_800 * BILLION;

/// The moment `nanoseconds` after 1970 in UTC, as RFC 3339 writes it at an offset of so many seconds, less than a day.
/// `None` when the year there is not 1 to 9999.
pub fn instant_text(nanoseconds: i128, offset: i64) -> Option<String> {
    let local = nanoseconds.checked_add(i128::from(offset) * BILLION)?;
    if !YEARS.contains(&local) {
        return None;
    }
    let day = 86_400 * BILLION;
    let (days, within) = (local.div_euclid(day) as i64, local.rem_euclid(day) as i64);
    let (year, month, day) = civil(days);
    let (seconds, nanosecond) = (within / 1_000_000_000, within % 1_000_000_000);
    let mut out = String::with_capacity(36);
    for (value, width, mark) in
        [(year, 4, '-'), (month, 2, '-'), (day, 2, 'T'), (seconds / 3600, 2, ':'), (seconds / 60 % 60, 2, ':')]
    {
        push(value, width, &mut out);
        out.push(mark);
    }
    push(seconds % 60, 2, &mut out);
    push_point(nanosecond, &mut out);
    push_offset(offset, &mut out);
    Some(out)
}

/// The nanoseconds of a length of time such as `1h30m`, `1.5s`, `250ms` or `-2d`: numbers with their units, one after
/// another. The error is where it stops being one.
pub fn duration(text: &str) -> Result<i128, usize> {
    let (negative, body) = text.strip_prefix('-').map_or((false, text), |body| (true, body));
    let (mut rest, mut total) = (body, 0i128);
    let fault = |rest: &str| text[..text.len() - rest.len()].chars().count();
    loop {
        let whole = digits(rest, usize::MAX);
        let fraction = match rest[whole..].strip_prefix('.') {
            Some(rest) if whole > 0 => digits(rest, usize::MAX),
            _ => 0,
        };
        let size = if fraction > 0 { whole + 1 + fraction } else { whole };
        let unit = &rest[size..];
        let (name, nanoseconds) = [
            ("ns", 1),
            ("us", 1000),
            ("µs", 1000),
            ("ms", 1_000_000),
            ("s", 1_000_000_000),
            ("m", 60 * BILLION),
            ("h", 3600 * BILLION),
            ("d", 86_400 * BILLION),
        ]
        .into_iter()
        .find(|(name, _)| unit.starts_with(name))
        .ok_or_else(|| fault(unit))?;
        let number = |text: &str| text.parse::<i128>().ok().filter(|&value| value < 1 << 80);
        // A part of a nanosecond is no length, and no unit has one in more than sixteen digits.
        let part = match &rest[whole..size] {
            "" => Some(0),
            point => {
                let point = point[1..].trim_end_matches('0');
                let scale = 10i128.pow(point.len().min(20) as u32);
                let value = if point.is_empty() { Some(0) } else { number(point) };
                value.map(|value| value * nanoseconds).filter(|value| point.len() <= 20 && value % scale == 0).map(|value| value / scale)
            }
        };
        let (Some(whole), Some(part)) = (number(&rest[..whole]), part) else {
            return Err(fault(rest));
        };
        total += whole * nanoseconds + part;
        rest = &unit[name.len()..];
        if rest.is_empty() {
            return Ok(if negative { -total } else { total });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: i64 = DATE | TIME | ZONE;

    /// Every day of years 1..9999 against a counter that steps the calendar one day at a time.
    #[test]
    fn civil_dates_follow_the_calendar_day_by_day() {
        let (mut year, mut month, mut day) = (1, 1, 1);
        for days in -719_162..2_932_897 {
            assert_eq!(civil(days), (year, month, day), "day {days}");
            day += 1;
            if day > month_days(year, month) {
                (month, day) = (month + 1, 1);
                if month > 12 {
                    (year, month) = (year + 1, 1);
                }
            }
        }
        assert_eq!((year, month, day), (10_000, 1, 1));
    }

    #[test]
    fn instants_are_written_in_rfc_3339() {
        let text = |seconds: i128, nanosecond: i128, offset| instant_text(seconds * BILLION + nanosecond, offset);
        assert_eq!(text(1_700_000_000, 0, 0).as_deref(), Some("2023-11-14T22:13:20Z"));
        assert_eq!(text(1_700_000_000, 123_456_789, 0).as_deref(), Some("2023-11-14T22:13:20.123456789Z"));
        assert_eq!(text(1_700_000_000, 500_000_000, 19_800).as_deref(), Some("2023-11-15T03:43:20.5+05:30"));
        assert_eq!(text(-1, -1, -28_800).as_deref(), Some("1969-12-31T15:59:58.999999999-08:00"));
        assert_eq!(text(951_782_400, 0, 60).as_deref(), Some("2000-02-29T00:01:00+00:01"));
        assert_eq!(text(0, 0, 3208).as_deref(), Some("1970-01-01T00:53:28+00:53:28"));
        assert_eq!(text(-62_135_596_800, 0, 0).as_deref(), Some("0001-01-01T00:00:00Z"));
        assert_eq!(text(253_402_300_799, 0, -86_340).as_deref(), Some("9999-12-31T00:00:59-23:59"));
        assert_eq!(text(-62_135_596_800, 0, -60), None);
        assert_eq!(text(253_402_300_800, 0, 0), None);
        assert_eq!(instant_text(i128::MAX, 1), None);
    }

    #[test]
    fn a_pattern_is_read_and_written() {
        let fields = [2026, 8, 1, 7, 5, 3, 42_000_000, -3600];
        for (pattern, text) in [
            ("%Y-%m-%dT%H:%M:%S%.f%z", "2026-08-01T07:05:03.042-01:00"),
            ("%-d.%-m.%Y %-H:%M:%S %f%z", "1.8.2026 7:05:03 042000000-01:00"),
            ("%%%Y年%m %d %H %M,%S,%3f %6f%z", "%2026年08 01 07 05,03,042 042000-01:00"),
        ] {
            assert_eq!(written(pattern, ALL, &fields).as_deref(), Ok(text));
            assert_eq!(read(text, pattern, ALL), Ok(fields));
        }
        assert_eq!(read("12/31/2026", "%-m/%-d/%Y", DATE), Ok([2026, 12, 31, 0, 0, 0, 0, 0]));
        assert_eq!(read("09:30", "%H:%M", TIME), Ok([0, 0, 0, 9, 30, 0, 0, 0]));
    }

    #[test]
    fn faults_have_their_places() {
        for (pattern, parts, at) in [
            ("%q", ALL, 0), ("é%Y %", ALL, 4), ("%Y-%m-%d %H", DATE, 9), ("%Y-%m", DATE, 5), ("%M", TIME, 2), ("%-Y", ALL, 0),
            ("%2f", ALL, 0), ("%.", ALL, 0), ("%Y-%m-%d %H", ALL, 11),
        ] {
            assert_eq!(read("", pattern, parts), Err(Fault::Pattern(at)), "{pattern}");
        }
        assert_eq!(written("%d %q", DATE, &[1; FIELDS]), Err(Fault::Pattern(3)));
        for (text, at) in [
            ("2026-08-1", 8), ("2026-08-11 ", 10), ("2026/08/11", 4), ("2026-13-11", 5), ("2026-02-29", 8), ("0000-01-01", 0),
            ("2026-08-00", 8), ("２026-08-11", 0), ("2026-0８-11", 5), ("", 0),
        ] {
            assert_eq!(read(text, "%Y-%m-%d", DATE), Err(Fault::Text(at)), "{text}");
        }
        assert_eq!(read("2026-08-11 2027", "%Y-%m-%d %Y", DATE), Err(Fault::Text(11)));
        for (text, at) in [
            ("2026-08-11T12:30:45", 19), ("2026-08-11T12:30:45.Z", 20), ("2026-08-11T24:00:00Z", 11), ("2026-08-11T12:30:45+5:00", 19),
            ("2026-08-11T12:30:45+05:60", 19), ("2026-08-11T12:30:45.1234567890Z", 29), ("2026-08-11T12:30:60Z", 17),
        ] {
            assert_eq!(read(text, "%Y-%m-%dT%H:%M:%S%.f%z", ALL), Err(Fault::Text(at)), "{text}");
        }
    }

    #[test]
    fn durations_are_numbers_with_units() {
        for (text, nanoseconds) in [
            ("1h30m", 5400 * BILLION), ("1.5s", 1_500_000_000), ("250ms", 250_000_000), ("-2d", -172_800 * BILLION), ("0s", 0),
            ("1m1s1ms1us1µs1ns", 61_001_002_001), ("0.000000001s", 1), ("1.50000000000000000000000s", 1_500_000_000), ("1.0ns", 1),
        ] {
            assert_eq!(duration(text), Ok(nanoseconds), "{text}");
        }
        for (text, at) in [
            ("", 0), ("-", 1), ("5", 1), ("h", 0), ("1h 5m", 2), ("1,5s", 1), (".5s", 0), ("1.s", 1), ("1.5ns", 0), ("1h0.1ns", 2), ("5x", 1),
            ("99999999999999999999999999999999999999999s", 0),
        ] {
            let expected = if text == ".5s" || text == "h" { 0 } else { at };
            assert_eq!(duration(text), Err(expected), "{text}");
        }
    }
}
