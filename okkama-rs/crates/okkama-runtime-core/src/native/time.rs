//! Time zones for `runtime/time_zone`: the bundled tzdb 2026c (`tzdb.dat`) with the POSIX rule that holds after the last
//! transition. Sparrow's calendar provider calls it.
use super::Error;
use super::calendar::{civil, month_days};
use std::collections::HashMap;
use std::rc::Rc;

pub const VERSION: &str = "2026c";

fn little16(bytes: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[at], bytes[at + 1]]))
}

fn little32(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize
}

/// Файлы архива tzdb: центральный каталог zip, deflate или без сжатия.
fn files() -> &'static HashMap<String, Vec<u8>> {
    static FILES: std::sync::OnceLock<HashMap<String, Vec<u8>>> = std::sync::OnceLock::new();
    FILES.get_or_init(|| {
        let archive = crate::data::time_zone_archive();
        let end = (0..archive.len() - 21)
            .rev()
            .find(|at| archive[*at..*at + 4] == [0x50, 0x4b, 0x05, 0x06])
            .expect("zip end record");
        let count = little16(archive, end + 10);
        let mut at = little32(archive, end + 16);
        let mut files = HashMap::new();
        for _ in 0..count {
            let method = little16(archive, at + 10);
            let compressed = little32(archive, at + 20);
            let name_length = little16(archive, at + 28);
            let extra = little16(archive, at + 30);
            let comment = little16(archive, at + 32);
            let local = little32(archive, at + 42);
            let name = String::from_utf8_lossy(&archive[at + 46..at + 46 + name_length]).to_string();
            at += 46 + name_length + extra + comment;
            if name.ends_with('/') {
                continue;
            }
            let data_at = local + 30 + little16(archive, local + 26) + little16(archive, local + 28);
            let data = &archive[data_at..data_at + compressed];
            let content = match method {
                0 => data.to_vec(),
                _ => miniz_oxide::inflate::decompress_to_vec(data).expect("deflate entry"),
            };
            let name = name.strip_prefix("./").unwrap_or(&name).to_string();
            files.insert(name, content);
        }
        files
    })
}

fn zone_name_valid(name: &str) -> bool {
    let part = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'))
    };
    name.split('/').all(part) && !name.split('/').any(|part| part == "..")
}

/// The TZif data of zone `name`. Only TZif files are zones (#990): the bundle also carries
/// metadata entries (`LICENSE`, version files), which are not.
fn zone_file(name: &str) -> Option<&'static Vec<u8>> {
    zone_name_valid(name)
        .then(|| files().get(name))
        .flatten()
        .filter(|bytes| bytes.starts_with(b"TZif"))
}

#[derive(Clone, Debug, Default)]
struct Type {
    offset: i64,
    daylight: bool,
    abbreviation: String,
}

#[derive(Debug)]
struct Rule {
    month: i64,
    week: i64,
    weekday: i64,
    seconds: i64,
}

#[derive(Debug)]
struct Footer {
    standard_name: String,
    standard_offset: i64,
    daylight_name: Option<String>,
    daylight_offset: i64,
    start: Option<Rule>,
    end: Option<Rule>,
}

#[derive(Debug)]
struct Zone {
    transitions: Vec<i64>,
    indices: Vec<usize>,
    types: Vec<Type>,
    footer: Option<Footer>,
}

type Checked<T> = Result<T, Error>;

fn trap(message: &str) -> Error {
    Error::Trap(message.into())
}

fn header(bytes: &[u8], offset: usize) -> Checked<[usize; 7]> {
    if bytes.get(offset..offset + 4) != Some(b"TZif") {
        return Err(trap("Invalid bundled TZif header"));
    }
    let mut counts = [0usize; 7];
    counts[0] = usize::from(bytes[offset + 4]);
    for index in 0..6 {
        let at = offset + 20 + index * 4;
        counts[index + 1] = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes")) as usize;
    }
    Ok(counts)
}

fn block_size(time_size: usize, counts: &[usize; 7]) -> usize {
    let [_, gmt, std, leap, time, kind, chars] = *counts;
    time * time_size + time + kind * 6 + chars + leap * (time_size + 4) + std + gmt
}

fn clock_seconds(text: &str) -> Checked<i64> {
    let (sign, text) = match text.strip_prefix(['+', '-']) {
        Some(rest) => (if text.starts_with('-') { -1 } else { 1 }, rest),
        None => (1, text),
    };
    let parts: Vec<&str> = text.split(':').collect();
    if parts.is_empty() || parts.len() > 3 || parts.iter().any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit())) {
        return Err(trap("Invalid bundled POSIX clock value"));
    }
    let number = |index: usize| parts.get(index).map_or(0, |part| part.parse::<i64>().unwrap_or(0));
    Ok(sign * (number(0) * 3600 + number(1) * 60 + number(2)))
}

fn take_name(text: &mut &str) -> Checked<String> {
    if let Some(rest) = text.strip_prefix('<')
        && let Some(end) = rest.find('>').filter(|end| *end > 0) {
            let name = rest[..end].to_string();
            *text = &rest[end + 1..];
            return Ok(name);
        }
    let length = text.bytes().take_while(u8::is_ascii_alphabetic).count();
    if length >= 3 {
        let name = text[..length].to_string();
        *text = &text[length..];
        return Ok(name);
    }
    Err(trap("Invalid bundled POSIX zone name"))
}

fn take_offset(text: &mut &str) -> Checked<i64> {
    // [+-]?[0-9]+(?::[0-9]+(?::[0-9]+)?)?
    let bytes = text.as_bytes();
    let mut end = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let digits = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_digit()).count();
    let first = digits(end);
    if first == 0 {
        return Err(trap("Invalid bundled POSIX offset"));
    }
    end += first;
    for _ in 0..2 {
        if bytes.get(end) == Some(&b':') && digits(end + 1) > 0 {
            end += 1 + digits(end + 1);
        } else {
            break;
        }
    }
    let value = clock_seconds(&text[..end])?;
    *text = &text[end..];
    Ok(-value)
}

fn parse_rule(text: &str) -> Checked<Rule> {
    let (date, time) = match text.split_once('/') {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let fields: Vec<&str> = date.strip_prefix('M').map(|rest| rest.split('.').collect()).unwrap_or_default();
    if fields.len() != 3 || fields.iter().any(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit())) {
        return Err(trap("Unsupported bundled POSIX transition rule"));
    }
    Ok(Rule {
        month: fields[0].parse().unwrap_or(0),
        week: fields[1].parse().unwrap_or(0),
        weekday: fields[2].parse().unwrap_or(0),
        seconds: match time {
            Some(time) => clock_seconds(time)?,
            None => 7200,
        },
    })
}

fn parse_posix(source: &str) -> Checked<Option<Footer>> {
    if source.is_empty() {
        return Ok(None);
    }
    let mut remaining = source;
    let standard_name = take_name(&mut remaining)?;
    let standard_offset = take_offset(&mut remaining)?;
    let mut footer = Footer {
        standard_name,
        standard_offset,
        daylight_name: None,
        daylight_offset: 0,
        start: None,
        end: None,
    };
    if remaining.is_empty() {
        return Ok(Some(footer));
    }
    footer.daylight_name = Some(take_name(&mut remaining)?);
    footer.daylight_offset = footer.standard_offset + 3600;
    if !remaining.starts_with(',') {
        footer.daylight_offset = take_offset(&mut remaining)?;
    }
    let Some(rules) = remaining.strip_prefix(',') else {
        return Err(trap("Invalid bundled POSIX transition list"));
    };
    let Some((start, end)) = rules.split_once(',') else {
        return Err(trap("Invalid bundled POSIX transition list"));
    };
    footer.start = Some(parse_rule(start)?);
    footer.end = Some(parse_rule(end)?);
    Ok(Some(footer))
}

fn load_zone(name: &str) -> Checked<Zone> {
    let bytes = zone_file(name).ok_or_else(|| trap("No such time zone"))?;
    let mut counts = header(bytes, 0)?;
    let mut offset = 44;
    let mut time_size = 4;
    if counts[0] != 0 {
        offset += block_size(4, &counts);
        counts = header(bytes, offset)?;
        offset += 44;
        time_size = 8;
    }
    let (time_count, type_count, char_count) = (counts[4], counts[5], counts[6]);
    let mut transitions = Vec::with_capacity(time_count);
    for _ in 0..time_count {
        transitions.push(if time_size == 8 {
            i64::from_be_bytes(bytes[offset..offset + 8].try_into().expect("eight bytes"))
        } else {
            i64::from(i32::from_be_bytes(bytes[offset..offset + 4].try_into().expect("four bytes")))
        });
        offset += time_size;
    }
    let indices = bytes[offset..offset + time_count].iter().map(|b| usize::from(*b)).collect();
    offset += time_count;
    let mut raw = Vec::with_capacity(type_count);
    for _ in 0..type_count {
        raw.push((
            i64::from(i32::from_be_bytes(bytes[offset..offset + 4].try_into().expect("four bytes"))),
            bytes[offset + 4] != 0,
            usize::from(bytes[offset + 5]),
        ));
        offset += 6;
    }
    // ISO-8859-1: байт — символ.
    let abbreviations: String = bytes[offset..offset + char_count].iter().map(|b| char::from(*b)).collect();
    offset += char_count;
    let types = raw
        .into_iter()
        .map(|(gmt_offset, daylight, start)| {
            let tail: String = abbreviations.chars().skip(start).collect();
            let abbreviation = tail.split('\0').next().unwrap_or("").to_string();
            Type {
                offset: gmt_offset,
                daylight,
                abbreviation,
            }
        })
        .collect();
    offset += counts[3] * (time_size + 4) + counts[2] + counts[1];
    let mut footer = None;
    if time_size == 8 && offset < bytes.len() {
        let remaining: String = bytes[offset..].iter().map(|b| char::from(*b)).collect();
        if let Some(rest) = remaining.strip_prefix('\n')
            && let Some(line) = rest.split_once('\n').map(|(line, _)| line) {
                footer = parse_posix(line)?;
            }
    }
    Ok(Zone {
        transitions,
        indices,
        types,
        footer,
    })
}

fn zone(name: &str) -> Checked<Rc<Zone>> {
    thread_local! {
        static CACHE: std::cell::RefCell<HashMap<String, Rc<Zone>>> = std::cell::RefCell::new(HashMap::new());
    }
    if let Some(zone) = CACHE.with(|cache| cache.borrow().get(name).cloned()) {
        return Ok(zone);
    }
    let zone = Rc::new(load_zone(name)?);
    CACHE.with(|cache| cache.borrow_mut().insert(name.to_string(), zone.clone()));
    Ok(zone)
}

/// The day number of a date, counted from 0001-01-01 (day 1).
fn ordinal(year: i64, month: i64, day: i64) -> i64 {
    let previous = year - 1;
    let before = (1..month).map(|month| month_days(year, month)).sum::<i64>();
    previous * 365 + previous / 4 - previous / 100 + previous / 400 + before + day
}

fn rule_day(year: i64, rule: &Rule) -> i64 {
    let first_monday = (ordinal(year, rule.month, 1) - 1).rem_euclid(7);
    let first_sunday_number = (first_monday + 1) % 7;
    let mut day = 1 + (rule.weekday - first_sunday_number + 7).rem_euclid(7) + (rule.week - 1) * 7;
    if day > month_days(year, rule.month) {
        day -= 7;
    }
    day
}

fn transition(year: i64, rule: &Rule, offset_before: i64) -> i64 {
    let day = rule_day(year, rule);
    (ordinal(year, rule.month, day) - 719_163) * 86_400 + rule.seconds - offset_before
}

impl Zone {
    /// The offset `seconds` after 1970, whether daylight saving time is in effect then, and what it is called.
    fn at(&self, seconds: i64) -> (i64, bool, &str) {
        if let (Some(last), Some(footer)) = (self.transitions.last(), &self.footer)
            && seconds > *last {
                let standard = (footer.standard_offset, false, footer.standard_name.as_str());
                let (Some(name), Some(start), Some(end)) = (&footer.daylight_name, &footer.start, &footer.end) else {
                    return standard;
                };
                let year = civil(seconds.div_euclid(86_400)).0;
                let start = transition(year, start, footer.standard_offset);
                let end = transition(year, end, footer.daylight_offset);
                let daylight = if start < end {
                    seconds >= start && seconds < end
                } else {
                    seconds >= start || seconds < end
                };
                return if daylight { (footer.daylight_offset, true, name) } else { standard };
            }
        let found = self.transitions.partition_point(|transition| *transition <= seconds);
        let kind = &self.types[if found > 0 { self.indices[found - 1] } else { 0 }];
        (kind.offset, kind.daylight, &kind.abbreviation)
    }
}

/// Whether the database has zone `name`.
pub fn zone_known(name: &str) -> bool {
    zone_file(name).is_some()
}

/// What `read` makes of the offset in zone `name`, whether daylight saving time is in effect, and the abbreviation,
/// `seconds` after 1970.
pub fn zone_at<R>(name: &str, seconds: i64, read: impl FnOnce(i64, bool, &str) -> R) -> Result<R, Error> {
    let zone = zone(name)?;
    let (offset, daylight, abbreviation) = zone.at(seconds);
    Ok(read(offset, daylight, abbreviation))
}

/// The moments, in seconds after 1970, at which the clocks of zone `name` show `local`, the earlier first: none when they skip
/// it, two when they go back over it. `local` is counted as if the clocks showed UTC.
pub fn zone_instants(name: &str, local: i64) -> Result<Vec<i64>, Error> {
    let zone = zone(name)?;
    // No offset is as long as a day, so the clocks showed `local` within a day of it. Offsets that come between are tried too.
    let (first, last) = (local - 86_400, local + 86_400);
    let (from, to) = (zone.transitions.partition_point(|t| *t <= first), zone.transitions.partition_point(|t| *t <= last));
    let mut offsets = vec![zone.at(first).0, zone.at(last).0];
    offsets.extend(zone.transitions[from..to].iter().map(|&transition| zone.at(transition).0));
    // Largest offset first: the earlier moment.
    offsets.sort_unstable_by(|a, b| b.cmp(a));
    offsets.dedup();
    Ok(offsets.into_iter().filter(|offset| zone.at(local - offset).0 == *offset).map(|offset| local - offset).collect())
}

#[cfg(test)]
mod zone_tests {
    use super::{files, ordinal, zone, zone_file, zone_instants};

    /// #990: only TZif files of the bundle are zones; its metadata entries are not.
    #[test]
    fn metadata_entries_of_the_bundle_are_not_zones() {
        let metadata: Vec<&String> = files().iter().filter(|(_, bytes)| !bytes.starts_with(b"TZif")).map(|(name, _)| name).collect();
        assert!(!metadata.is_empty(), "the bundle is expected to carry metadata entries");
        for name in metadata {
            assert!(zone_file(name).is_none(), "{name}");
        }
        assert!(zone_file("LICENSE").is_none());
        assert!(zone_file("Europe/Berlin").is_some());
        assert!(zone_file("America/New_York").is_some());
    }

    /// Every half hour around each change of the clocks, and the years after the last one: the moments found are those whose
    /// clocks show the time.
    #[test]
    fn local_times_are_found_among_the_moments_that_show_them() {
        for name in ["Europe/Berlin", "America/New_York", "Australia/Lord_Howe", "Pacific/Apia", "Africa/Casablanca", "Asia/Tokyo", "Europe/Dublin"] {
            let zone = zone(name).unwrap();
            let day = |year, month, day| (ordinal(year, month, day) - 719_163) * 86_400;
            let after = (2030..2034).flat_map(|year| (1..=12).map(move |month| day(year, month, 28)));
            for around in zone.transitions.iter().copied().chain(after) {
                for step in -60..60 {
                    let local = around + step * 1800;
                    // Offsets are whole minutes since 1972 in these zones; older ones are left to the changes themselves.
                    let mut expected: Vec<i64> = (-56..=56)
                        .map(|quarter| local - quarter * 900)
                        .filter(|&moment| moment + zone.at(moment).0 == local)
                        .collect();
                    expected.sort_unstable();
                    let found = zone_instants(name, local).unwrap();
                    assert!(found.iter().all(|&moment| moment + zone.at(moment).0 == local), "{name} {local}");
                    assert!(expected.iter().all(|moment| found.contains(moment)), "{name} {local} {expected:?} {found:?}");
                    assert!(found.is_sorted(), "{name} {local}");
                }
            }
        }
    }
}
