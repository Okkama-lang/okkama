//! `runtime/x509`: строгий DER-конверт и факты сертификата, прочитанные
//! прямо из его байтов, расширения, системные корни и проверка цепочки. Декодирование ключа (`CertificateFactory` JDK) и построение пути
//! PKIX (`CertPathBuilder` JDK) — здесь же, подписи проверяет okkama-native.
use super::idna::{hostname_ascii, suffix_parts};
use super::net::{format as ip_text, parse_ipv4, parse_ipv6};
use super::support::{array, byte_array, bytes, failure, int_value, items, string, string_array};
use super::Error;
use crate::integer;
use crate::{IntValue, Value, abi::Native};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

const DOMAIN: &str = "core.x509";
const VERIFY: &str = "core.x509.verify";

fn raise(domain: &str, code: &str, operation: &str, message: &str) -> Error {
    Error::Failure(crate::abi::NativeFailure {
        domain: domain.into(),
        code: code.into(),
        operation: operation.into(),
        message: message.into(),
    })
}

/// Отказ разбора: `invalid`, `limit` или `unsupported`.
#[derive(Debug)]
struct Bad(&'static str);

fn bad<T>() -> Result<T, Bad> {
    Err(Bad("invalid"))
}

fn limit<T>() -> Result<T, Bad> {
    Err(Bad("limit"))
}

// ---- DER ----

#[derive(Debug, Clone)]
struct Node {
    tag: u8,
    number: u32,
    cls: u8,
    constructed: bool,
    from: usize,
    content: usize,
    length: usize,
    to: usize,
    children: Vec<Node>,
}

fn content<'a>(source: &'a [u8], node: &Node) -> &'a [u8] {
    &source[node.content..node.content + node.length]
}

fn encoded<'a>(source: &'a [u8], node: &Node) -> &'a [u8] {
    &source[node.from..node.to]
}

fn octet(source: &[u8], offset: usize, end: usize) -> Result<u8, Bad> {
    if offset >= end {
        return bad();
    }
    Ok(source[offset])
}

fn bit_string(s: &[u8]) -> Result<(), Bad> {
    if s.is_empty() {
        return bad();
    }
    let unused = s[0];
    if unused > 7 || (s.len() == 1 && unused != 0) {
        return bad();
    }
    if unused != 0 && (s[s.len() - 1] & ((1u8 << unused) - 1)) != 0 {
        return bad();
    }
    Ok(())
}

fn integer_bytes(s: &[u8]) -> Result<(), Bad> {
    if s.is_empty() {
        return bad();
    }
    if s.len() > 1 {
        let (a, b) = (s[0], s[1]);
        if (a == 0 && b & 128 == 0) || (a == 255 && b & 128 != 0) {
            return bad();
        }
    }
    Ok(())
}

/// The dotted text of an OID's DER content.
fn oid(s: &[u8]) -> Result<String, Bad> {
    use std::fmt::Write;
    if s.len() > SHORT_OID {
        return long_oid(s);
    }
    oid_shape(s)?;
    let mut out = String::with_capacity(4 * s.len());
    let mut value = 0u64;
    for &octet in s {
        if value >> 57 != 0 {
            return long_oid(s);
        }
        value = (value << 7) | u64::from(octet & 127);
        if octet & 128 != 0 {
            continue;
        }
        if out.is_empty() {
            let root = (value / 40).min(2);
            let _ = write!(out, "{root}.{}", value - 40 * root);
        } else {
            let _ = write!(out, ".{value}");
        }
        value = 0;
    }
    Ok(out)
}

/// An OID up to this many bytes cannot spell more than 1024 characters: a byte adds at most four.
const SHORT_OID: usize = 255;

/// Whether the bytes are an OID, without spelling it: every node of a certificate is checked, few are read.
fn oid_shape(s: &[u8]) -> Result<(), Bad> {
    if s.len() > SHORT_OID {
        return long_oid(s).map(|_| ());
    }
    let mut starting = true;
    let mut arcs = 0;
    for &octet in s {
        if starting && octet == 128 {
            return bad();
        }
        starting = octet & 128 == 0;
        if starting {
            arcs += 1;
        }
    }
    if s.is_empty() || !starting {
        return bad();
    }
    if arcs > 127 { limit() } else { Ok(()) }
}

/// An OID with arcs of any size.
fn long_oid(s: &[u8]) -> Result<String, Bad> {
    if s.is_empty() {
        return bad();
    }
    if s.len() > 1024 {
        return limit();
    }
    let mut arcs: Vec<IntValue> = Vec::new();
    let mut value = IntValue::from_i64(0);
    let mut starting = true;
    let shift = IntValue::from_i64(128);
    for &octet in s {
        if starting && octet == 128 {
            return bad();
        }
        value = integer::add(&integer::multiply(&value, &shift), &IntValue::from_i64(i64::from(octet & 127)));
        starting = false;
        if octet & 128 == 0 {
            arcs.push(value);
            if arcs.len() > 127 {
                return limit();
            }
            value = IntValue::from_i64(0);
            starting = true;
        }
    }
    if !starting {
        return bad();
    }
    let first = arcs.remove(0);
    let forty = IntValue::from_i64(40);
    let eighty = IntValue::from_i64(80);
    let root: i64 = if integer::compare(&first, &forty).is_lt() {
        0
    } else if integer::compare(&first, &eighty).is_lt() {
        1
    } else {
        2
    };
    let mut out = format!("{root}.{}", integer::subtract(&first, &IntValue::from_i64(40 * root)));
    for arc in arcs {
        out.push('.');
        out.push_str(&arc.to_string());
    }
    if out.len() > 1024 {
        return limit();
    }
    Ok(out)
}

fn node(source: &[u8], mut offset: usize, end: usize, depth: usize, budget: &mut usize) -> Result<Node, Bad> {
    if depth > 32 {
        return limit();
    }
    *budget += 1;
    if *budget > 8192 {
        return limit();
    }
    let from = offset;
    let tag = octet(source, offset, end)?;
    offset += 1;
    let mut number = u32::from(tag & 31);
    if number == 31 {
        number = 0;
        let mut first = true;
        loop {
            let part = octet(source, offset, end)?;
            offset += 1;
            if first && part & 127 == 0 {
                return bad();
            }
            if number > 0x1f_ffff {
                return limit();
            }
            number = (number << 7) | u32::from(part & 127);
            first = false;
            if part & 128 == 0 {
                break;
            }
        }
        if number < 31 {
            return bad();
        }
    }
    let mut length = u64::from(octet(source, offset, end)?);
    offset += 1;
    if length & 128 != 0 {
        let width = (length & 127) as usize;
        if width == 0 || width > 4 {
            return bad();
        }
        if octet(source, offset, end)? == 0 {
            return bad();
        }
        length = 0;
        for _ in 0..width {
            length = (length << 8) | u64::from(octet(source, offset, end)?);
            offset += 1;
        }
        if length < 128 {
            return bad();
        }
    }
    if length > (end - offset) as u64 {
        return bad();
    }
    let length = length as usize;
    let to = offset + length;
    let constructed = tag & 32 != 0;
    let cls = tag >> 6;
    if cls == 0 {
        if number == 0 {
            return bad();
        }
        if if number == 16 || number == 17 { !constructed } else { constructed } {
            return bad();
        }
    }
    let mut result = Node {
        tag,
        number,
        cls,
        constructed,
        from,
        content: offset,
        length,
        to,
        children: Vec::new(),
    };
    if constructed {
        let mut cursor = offset;
        while cursor < to {
            let child = node(source, cursor, to, depth + 1, budget)?;
            cursor = child.to;
            result.children.push(child);
        }
        if cls == 0 && number == 17 {
            for pair in result.children.windows(2) {
                if encoded(source, &pair[0]) > encoded(source, &pair[1]) {
                    return bad();
                }
            }
        }
    } else if cls == 0 {
        let s = &source[offset..to];
        if number == 1 && (length != 1 || (s[0] != 0 && s[0] != 0xff)) {
            return bad();
        }
        if number == 2 || number == 10 {
            integer_bytes(s)?;
        }
        if number == 3 {
            bit_string(s)?;
        }
        if number == 5 && length != 0 {
            return bad();
        }
        if number == 6 {
            oid_shape(s)?;
        }
    }
    Ok(result)
}

fn parse(source: &[u8]) -> Result<Node, Bad> {
    if source.len() > 1_048_576 {
        return limit();
    }
    let mut budget = 0;
    let root = node(source, 0, source.len(), 0, &mut budget)?;
    if root.to != source.len() {
        return bad();
    }
    Ok(root)
}

fn tag(node: Option<&Node>, tag: u8) -> Result<&Node, Bad> {
    match node {
        Some(node) if node.tag == tag => Ok(node),
        _ => bad(),
    }
}

fn sequence(node: &Node, size: Option<usize>) -> Result<&[Node], Bad> {
    tag(Some(node), 0x30)?;
    if size.is_some_and(|size| node.children.len() != size) {
        return bad();
    }
    Ok(&node.children)
}

fn algorithm(node: &Node) -> Result<(), Bad> {
    let fields = sequence(node, None)?;
    if fields.len() != 1 && fields.len() != 2 {
        return bad();
    }
    tag(fields.first(), 6)?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(2 * bytes.len());
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    out
}

/// A name's attribute: its OID, the tag of its value and the value's bytes.
type Attribute<'a> = (String, u8, &'a [u8]);
type Name<'a> = Vec<Vec<Attribute<'a>>>;

fn name<'a>(source: &'a [u8], node: &Node) -> Result<Name<'a>, Bad> {
    let groups = sequence(node, None)?;
    if groups.len() > 128 {
        return limit();
    }
    let mut result = Vec::new();
    for group in groups {
        tag(Some(group), 0x31)?;
        if group.children.is_empty() {
            return bad();
        }
        if group.children.len() > 32 {
            return limit();
        }
        let mut attributes = Vec::new();
        for member in &group.children {
            let parts = sequence(member, Some(2))?;
            tag(parts.first(), 6)?;
            if parts[1].constructed {
                return bad();
            }
            attributes.push((oid(content(source, &parts[0]))?, parts[1].tag, content(source, &parts[1])));
        }
        result.push(attributes);
    }
    Ok(result)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// A time of the validity, in seconds since 1970.
fn time(source: &[u8], node: &Node) -> Result<i64, Bad> {
    let text = content(source, node);
    let digits = |range: std::ops::Range<usize>| -> i64 {
        text[range].iter().fold(0i64, |acc, b| acc * 10 + i64::from(b - b'0'))
    };
    let shape = |width: usize| text.len() == width + 1 && text[width] == b'Z' && text[..width].iter().all(u8::is_ascii_digit);
    let (year, at) = if node.tag == 23 && shape(12) {
        let year = digits(0..2);
        (year + if year >= 50 { 1900 } else { 2000 }, 2)
    } else if node.tag == 24 && shape(14) {
        (digits(0..4), 4)
    } else {
        return bad();
    };
    let month = digits(at..at + 2);
    let day = digits(at + 2..at + 4);
    let hour = digits(at + 4..at + 6);
    let minute = digits(at + 6..at + 8);
    let second = digits(at + 8..at + 10);
    if !(year >= 1 && (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 60) {
        return bad();
    }
    // LocalDateTime.of: день должен существовать в месяце.
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day > days[(month - 1) as usize] {
        return bad();
    }
    Ok(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Where the content of the field at `at` starts and where the field ends.
fn field(source: &[u8], at: usize, end: usize) -> Result<(usize, usize), Bad> {
    let first = usize::from(octet(source, at + 1, end)?);
    let mut from = at + 2;
    let mut length = first;
    if first & 128 != 0 {
        let width = first & 127;
        if width == 0 || width > 4 {
            return bad();
        }
        length = 0;
        for _ in 0..width {
            length = (length << 8) | usize::from(octet(source, from, end)?);
            from += 1;
        }
    }
    if length > end - from.min(end) {
        return bad();
    }
    Ok((from, from + length))
}

/// The subject of a certificate that was read before, without reading the rest of it again.
fn subject(source: &[u8]) -> Result<Name<'_>, Bad> {
    let (tbs, end) = field(source, 0, source.len())?;
    let (mut at, end) = field(source, tbs, end)?;
    if octet(source, at, end)? == 0xa0 {
        at = field(source, at, end)?.1;
    }
    // serialNumber, signature, issuer, validity.
    for _ in 0..4 {
        at = field(source, at, end)?.1;
    }
    name(source, &node(source, at, end, 0, &mut 0)?)
}

/// Факты сертификата; байты остаются в его DER.
#[derive(Debug, Clone)]
struct Facts<'a> {
    subject: Name<'a>,
    issuer: Name<'a>,
    /// notBefore и notAfter, секунды с 1970 года.
    times: [i64; 2],
    spki: &'a [u8],
    /// OID, critical, значение.
    extensions: Vec<(String, bool, &'a [u8])>,
}

/// Разобранный сертификат: факты и части для проверки подписи.
#[derive(Debug, Clone)]
struct Parsed<'a> {
    facts: Facts<'a>,
    version: u8,
    tbs: &'a [u8],
    algorithm: &'a [u8],
    signature: &'a [u8],
}

fn certificate(source: &[u8]) -> Result<Parsed<'_>, Bad> {
    let root = parse(source)?;
    let top = sequence(&root, Some(3))?;
    let (tbs, outer, signature) = (&top[0], &top[1], &top[2]);
    algorithm(outer)?;
    tag(Some(signature), 3)?;
    let sig = content(source, signature);
    if !(sig.len() > 1 && sig[0] == 0) {
        return bad();
    }
    let mut fields: Vec<&Node> = sequence(tbs, None)?.iter().collect();
    let mut version = 0;
    if fields.first().is_some_and(|field| field.tag == 0xa0) {
        let explicit = fields.remove(0);
        if explicit.children.len() != 1 {
            return bad();
        }
        let value = tag(explicit.children.first(), 2)?;
        let s = content(source, value);
        if !(s.len() == 1 && (s[0] == 1 || s[0] == 2)) {
            return bad();
        }
        version = s[0];
    }
    if fields.len() < 6 {
        return bad();
    }
    let (serial, inner, issuer, validity, subject, spki) = (fields[0], fields[1], fields[2], fields[3], fields[4], fields[5]);
    tag(Some(serial), 2)?;
    algorithm(inner)?;
    if encoded(source, outer) != encoded(source, inner) {
        return bad();
    }
    let issuer = name(source, issuer)?;
    if issuer.is_empty() {
        return bad();
    }
    let subject = name(source, subject)?;
    let period = sequence(validity, Some(2))?;
    let times = [time(source, &period[0])?, time(source, &period[1])?];
    if times[0] > times[1] {
        return bad();
    }
    let key = sequence(spki, Some(2))?;
    algorithm(&key[0])?;
    tag(Some(&key[1]), 3)?;
    if !(key[1].length > 1 && content(source, &key[1])[0] == 0) {
        return bad();
    }
    let mut extensions = Vec::new();
    let mut seen = HashSet::new();
    let mut previous = 0;
    for field in &fields[6..] {
        let order = match field.tag {
            0x81 => 1,
            0x82 => 2,
            0xa3 => 3,
            _ => 0,
        };
        if order <= previous {
            return bad();
        }
        previous = order;
        if order < 3 {
            if version == 0 {
                return bad();
            }
            bit_string(content(source, field))?;
            continue;
        }
        if version != 2 {
            return bad();
        }
        if field.children.len() != 1 {
            return bad();
        }
        let list = sequence(&field.children[0], None)?;
        if list.is_empty() {
            return bad();
        }
        if list.len() > 128 {
            return limit();
        }
        for item in list {
            let mut parts: Vec<&Node> = sequence(item, None)?.iter().collect();
            if parts.len() != 2 && parts.len() != 3 {
                return bad();
            }
            let identifier = parts.remove(0);
            tag(Some(identifier), 6)?;
            let identifier = oid(content(source, identifier))?;
            if !seen.insert(identifier.clone()) {
                return bad();
            }
            let mut critical = false;
            if parts.len() == 2 {
                let flag = parts.remove(0);
                tag(Some(flag), 1)?;
                if content(source, flag)[0] != 0xff {
                    return bad();
                }
                critical = true;
            }
            tag(parts.first().copied(), 4)?;
            extensions.push((identifier, critical, content(source, parts[0])));
        }
    }
    Ok(Parsed {
        facts: Facts {
            subject,
            issuer,
            times,
            spki: encoded(source, spki),
            extensions,
        },
        version,
        tbs: encoded(source, tbs),
        algorithm: encoded(source, outer),
        signature: &sig[1..],
    })
}

// ---- наблюдатели расширений ----

fn extension<'a>(facts: &Facts<'a>, oid: &str) -> Result<Option<&'a [u8]>, Bad> {
    let mut found = None;
    for (identifier, _, value) in &facts.extensions {
        if identifier == oid {
            if found.is_some() {
                return bad();
            }
            found = Some(*value);
        }
    }
    Ok(found)
}

fn san(facts: &Facts) -> Result<Vec<(String, String)>, Bad> {
    let mut names = Vec::new();
    let Some(source) = extension(facts, "2.5.29.17")? else {
        return Ok(names);
    };
    let node = parse(source)?;
    if node.tag != 48 || node.children.is_empty() {
        return bad();
    }
    if node.children.len() > 256 {
        return limit();
    }
    for name in &node.children {
        let number = name.number;
        if !(name.cls == 2 && number <= 8) {
            return bad();
        }
        let constructed = matches!(number, 0 | 3 | 4 | 5);
        if name.constructed != constructed {
            return bad();
        }
        let value = content(source, name);
        if number == 2 {
            if value.is_empty() || value.iter().any(|b| !(0x20..=0x7e).contains(b)) {
                return bad();
            }
            if value.len() > 253 {
                return limit();
            }
            names.push(("DNS".to_string(), value.iter().map(|b| char::from(*b)).collect()));
        } else if number == 7 {
            if value.len() != 4 && value.len() != 16 {
                return bad();
            }
            names.push(("IP".to_string(), ip_text(value)));
        }
    }
    Ok(names)
}

/// CA ли это и предел глубины пути.
fn constraints(facts: &Facts) -> Result<(bool, Option<i64>), Bad> {
    let Some(source) = extension(facts, "2.5.29.19")? else {
        return Ok((false, None));
    };
    let node = parse(source)?;
    if node.tag != 48 {
        return bad();
    }
    let mut fields: Vec<&Node> = node.children.iter().collect();
    let mut ca = false;
    let mut depth = None;
    if fields.first().is_some_and(|field| field.tag == 1) {
        let flag = fields.remove(0);
        if content(source, flag)[0] != 0xff {
            return bad();
        }
        ca = true;
    }
    if !fields.is_empty() {
        if !(fields.len() == 1 && fields[0].tag == 2 && ca) {
            return bad();
        }
        let encoded = content(source, fields[0]);
        if encoded[0] & 128 != 0 {
            return bad();
        }
        if encoded.len() > 8 {
            return limit();
        }
        let value = encoded.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b));
        if value > i64::MAX as u64 {
            return limit();
        }
        depth = Some(value as i64);
    }
    Ok((ca, depth))
}

fn usages(facts: &Facts) -> Result<Vec<u32>, Bad> {
    let mut bits = Vec::new();
    if let Some(source) = extension(facts, "2.5.29.15")? {
        let node = parse(source)?;
        if node.tag != 3 {
            return bad();
        }
        let value = content(source, &node);
        let unused = u32::from(value[0]);
        let count = (value.len() as i64 - 1) * 8 - i64::from(unused);
        if !(count > 0 && count <= 9 && (value[value.len() - 1] & (1u8 << unused)) != 0) {
            return bad();
        }
        for index in 0..count as usize {
            if value[1 + index / 8] & (128 >> (index % 8)) != 0 {
                bits.push(index as u32);
            }
        }
    }
    Ok(bits)
}

fn purposes(facts: &Facts) -> Result<Vec<String>, Bad> {
    let mut oids = Vec::new();
    let Some(source) = extension(facts, "2.5.29.37")? else {
        return Ok(oids);
    };
    let node = parse(source)?;
    if node.tag != 48 || node.children.is_empty() {
        return bad();
    }
    if node.children.len() > 128 {
        return limit();
    }
    for child in &node.children {
        if child.tag != 6 {
            return bad();
        }
        oids.push(oid(content(source, child))?);
    }
    Ok(oids)
}

fn units(bytes: &[u8], width: usize) -> Vec<u32> {
    bytes
        .chunks(width)
        .map(|chunk| chunk.iter().fold(0u32, |acc, b| (acc << 8) | u32::from(*b)))
        .collect()
}

/// Текст значения атрибута имени по тегу строки DER.
fn attribute_text(tag: u8, s: &[u8]) -> Result<String, Bad> {
    match tag {
        12 => String::from_utf8(s.to_vec()).map_err(|_| Bad("invalid")),
        19 => {
            let printable = |b: &u8| b.is_ascii_alphanumeric() || b" '()+,-./:=?".contains(b);
            if s.iter().all(printable) {
                Ok(s.iter().map(|b| char::from(*b)).collect())
            } else {
                bad()
            }
        }
        22 => {
            if s.iter().any(|b| *b >= 128) {
                return bad();
            }
            Ok(s.iter().map(|b| char::from(*b)).collect())
        }
        30 => {
            if !s.len().is_multiple_of(2) {
                return bad();
            }
            units(s, 2)
                .into_iter()
                .map(|unit| char::from_u32(unit).ok_or(Bad("invalid")))
                .collect()
        }
        28 => {
            if !s.len().is_multiple_of(4) {
                return bad();
            }
            units(s, 4)
                .into_iter()
                .map(|point| char::from_u32(point).ok_or(Bad("invalid")))
                .collect()
        }
        // TeletexString and GeneralString read as Latin-1, as `canonical`
        // compares them: one table of string tags (#1014).
        20 | 27 => Ok(s.iter().map(|b| char::from(*b)).collect()),
        _ => Err(Bad("unsupported")),
    }
}

fn decoded_name(groups: &Name) -> Result<Value, Bad> {
    let mut result = Vec::new();
    let mut cost = 0usize;
    for group in groups {
        let mut members = Vec::new();
        for (identifier, tag, value) in group {
            let text = attribute_text(*tag, value)?;
            let length = text.chars().count();
            if length > 4096 {
                return limit();
            }
            cost += identifier.chars().count() + length;
            if cost > 65536 {
                return limit();
            }
            members.push(string_array([identifier.clone(), text]));
        }
        result.push(array(members));
    }
    Ok(array(result))
}

// ---- декодирование ключа (`CertificateFactory` + `getPublicKey` JDK) ----

/// Ключ сертификата: `rsa <bits>`, `ec <bits>`, `ed25519`, …
fn key_info(facts: &Facts) -> Result<String, ()> {
    okkama_native::call("x509-key", &[facts.spki])
        .map(|text| String::from_utf8_lossy(&text).into_owned())
        .map_err(|_| ())
}

// ---- системные корни ----

fn root_files(native: Native) -> Result<Vec<String>, Error> {
    let environment = crate::host::environment();
    let file_override = environment.get("SSL_CERT_FILE").filter(|v| !v.is_empty());
    let directory_override = environment.get("SSL_CERT_DIR").filter(|v| !v.is_empty());
    let mut files = Vec::new();
    if let Some(file) = file_override {
        files.push(file.clone());
    } else {
        for candidate in [
            "/etc/ssl/cert.pem",
            "/etc/ssl/certs/ca-certificates.crt",
            "/etc/pki/tls/certs/ca-bundle.crt",
            "/etc/ssl/ca-bundle.pem",
            "/usr/local/etc/openssl/cert.pem",
            "/opt/homebrew/etc/openssl@3/cert.pem",
        ] {
            if std::path::Path::new(candidate).is_file() {
                files.push(candidate.to_string());
                break;
            }
        }
    }
    let directories: Vec<String> = match directory_override {
        // String.split(":") Java отбрасывает хвостовые пустые части.
        Some(list) => {
            let mut parts: Vec<String> = list.split(':').map(str::to_string).collect();
            while parts.last().is_some_and(String::is_empty) {
                parts.pop();
            }
            parts
        }
        None if files.is_empty() && std::path::Path::new("/etc/ssl/certs").is_dir() => vec!["/etc/ssl/certs".to_string()],
        None => Vec::new(),
    };
    if directories.len() > 32 {
        return Err(failure(DOMAIN, "resource_exhausted", native, "CA directory count limit"));
    }
    for directory in directories {
        let Ok(listing) = std::fs::read_dir(&directory) else {
            return Err(failure(DOMAIN, "not_found", native, "cannot open default CA directory"));
        };
        let mut entries: Vec<String> = listing.filter_map(|entry| entry.ok()).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        entries.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        for entry in entries {
            let (stem, suffix) = entry.split_once('.').unwrap_or((&entry, ""));
            // `c_rehash` names in lower-case hex, as OpenSSL looks them up (#1014).
            let hashed = stem.len() == 8
                && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && !suffix.is_empty()
                && suffix.bytes().all(|b| b.is_ascii_digit());
            if hashed {
                files.push(format!("{directory}/{entry}"));
                if files.len() > 2048 {
                    return Err(failure(DOMAIN, "resource_exhausted", native, "CA file count limit"));
                }
            }
        }
    }
    Ok(files)
}

/// The value of every standard Base64 digit, 255 for any other byte.
const DIGITS: [u8; 256] = {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut table = [255; 256];
    let mut at = 0;
    while at < 64 {
        table[alphabet[at] as usize] = at as u8;
        at += 1;
    }
    table
};

/// The bytes of canonical padded Base64, with ASCII white space between its digits; what is wrong otherwise.
fn base64_decode(source: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::with_capacity(source.len() / 4 * 3 + 3);
    let (mut buffer, mut digits, mut padding) = (0u32, 0usize, 0usize);
    for &byte in source {
        let digit = DIGITS[usize::from(byte)];
        if digit == 255 {
            match byte {
                b' ' | b'\t' | b'\r' | b'\n' | 0x0c => continue,
                b'=' => padding += 1,
                _ => return Err("invalid"),
            }
            continue;
        }
        if padding > 0 {
            return Err("invalid");
        }
        buffer = (buffer << 6) | u32::from(digit);
        digits += 1;
        if digits.is_multiple_of(4) {
            out.extend_from_slice(&buffer.to_be_bytes()[1..]);
            buffer = 0;
        }
    }
    let left = digits % 4;
    if digits == 0 || padding > 2 || !(digits + padding).is_multiple_of(4) {
        return Err("invalid");
    }
    if left > 0 {
        let unused = if left == 2 { 4 } else { 2 };
        if buffer & ((1 << unused) - 1) != 0 {
            return Err("noncanonical");
        }
        let value = (buffer >> unused).to_be_bytes();
        out.extend_from_slice(&value[5 - left..]);
    }
    Ok(out)
}

/// `-----BEGIN ([A-Z0-9 -]+)-----` с позиции `from`: начало, метка, конец.
fn pem_begin(text: &[u8], from: usize) -> Option<(usize, String, usize)> {
    let marker = b"-----BEGIN ";
    let label = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ' || b == b'-';
    let mut at = from;
    while at + marker.len() <= text.len() {
        if text[at..].starts_with(marker) {
            let start = at + marker.len();
            let mut run = start;
            while run < text.len() && label(text[run]) {
                run += 1;
            }
            for end in (start + 1..=run).rev() {
                if text[end..].starts_with(b"-----") {
                    let kind = String::from_utf8_lossy(&text[start..end]).into_owned();
                    return Some((at, kind, end + 5));
                }
            }
        }
        at += 1;
    }
    None
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    (from..=haystack.len().saturating_sub(needle.len())).find(|&at| haystack[at..].starts_with(needle))
}

/// The roots macOS itself trusts (#1713), asked for once in a process: it takes tens of milliseconds. A root that cannot
/// be read is left out, a system that gives none is asked again.
#[cfg(target_os = "macos")]
fn platform_roots() -> Option<&'static [Vec<u8>]> {
    static ROOTS: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    if ROOTS.get().is_none() {
        let mut roots = okkama_native::roots::system_roots()?;
        roots.retain(|der| certificate(der).is_ok_and(|parsed| key_info(&parsed.facts).is_ok()));
        roots.sort_unstable();
        roots.dedup();
        if roots.is_empty() {
            return None;
        }
        let _ = ROOTS.set(roots);
    }
    ROOTS.get().map(Vec::as_slice)
}

/// Whether the environment names the roots, which goes before everything else.
#[cfg(target_os = "macos")]
fn roots_named() -> bool {
    let environment = crate::host::environment();
    ["SSL_CERT_FILE", "SSL_CERT_DIR"].iter().any(|name| environment.get(*name).is_some_and(|value| !value.is_empty()))
}

/// The DER of each root of the system, once; whoever makes a certificate of it checks it.
fn system_certificates(native: Native) -> Result<Value, Error> {
    #[cfg(target_os = "macos")]
    if !roots_named() && let Some(roots) = platform_roots() {
        return Ok(array(roots.iter().map(|der| byte_array(der.clone())).collect()));
    }
    let files = root_files(native)?;
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    let mut total = 0usize;
    for path in files {
        let file = crate::host::path(&path);
        if !file.is_file() {
            return Err(failure(DOMAIN, "invalid_input", native, "default CA source must be a regular file"));
        }
        let raw = std::fs::read(&file).map_err(|error| failure(DOMAIN, crate::host::code(&error), native, "cannot read default CA file"))?;
        total += raw.len();
        if raw.len() > 8_388_608 || total > 16_777_216 {
            return Err(failure(DOMAIN, "resource_exhausted", native, "CA source byte limit"));
        }
        let mut from = 0;
        while let Some((_, kind, end)) = pem_begin(&raw, from) {
            let closing = format!("-----END {kind}-----");
            let Some(close) = find(&raw, closing.as_bytes(), end) else {
                return Err(failure(DOMAIN, "invalid_data", native, "unclosed default CA PEM block"));
            };
            from = close + closing.len();
            if kind == "TRUSTED CERTIFICATE" {
                return Err(failure(DOMAIN, "unsupported", native, "auxiliary certificate trust cannot be flattened"));
            }
            if kind != "CERTIFICATE" && kind != "X509 CERTIFICATE" {
                continue;
            }
            let der = base64_decode(&raw[end..close]).map_err(|wrong| {
                let message = if wrong == "invalid" { "invalid default CA base64" } else { "noncanonical default CA base64" };
                failure(DOMAIN, "invalid_data", native, message)
            })?;
            if der.len() > 1_048_576 {
                return Err(failure(DOMAIN, "resource_exhausted", native, "CA certificate byte limit"));
            }
            if !seen.insert(der.clone()) {
                continue;
            }
            if roots.len() >= 1024 {
                return Err(failure(DOMAIN, "resource_exhausted", native, "CA certificate count limit"));
            }
            roots.push(byte_array(der));
        }
    }
    if roots.is_empty() {
        return Err(failure(DOMAIN, "not_found", native, "no actual default CA certificates"));
    }
    Ok(array(roots))
}

// ---- проверка цепочки ----

/// Исход проверки, не связанный с данными: `permission_denied`. Сообщение
/// отказа — код причины, за ним может идти `: ` и нарушенное правило (#1299);
/// в `CertificateError` его переводит `CertificateRefusal` из `crypto/x509`.
enum Stop {
    Rejected(&'static str),
    Bad(Bad),
    Unexpected,
}

impl From<Bad> for Stop {
    fn from(error: Bad) -> Self {
        Stop::Bad(error)
    }
}

/// Рациональное время `at`: числитель и положительный знаменатель.
fn rational(time: &str) -> (IntValue, IntValue) {
    let parse = |text: &str| IntValue::parse(text).unwrap_or_else(|| IntValue::from_i64(0));
    if let Some((numerator, denominator)) = time.split_once('/') {
        return (parse(numerator), parse(denominator));
    }
    if let Some((whole, fraction)) = time.split_once('.') {
        let mut scale = IntValue::from_i64(1);
        for _ in 0..fraction.len() {
            scale = integer::multiply(&scale, &IntValue::from_i64(10));
        }
        let whole_value = parse(whole);
        let part = parse(fraction);
        let part = if whole_value.is_negative() || time.starts_with('-') { part.negated() } else { part };
        return (integer::add(&integer::multiply(&whole_value, &scale), &part), scale);
    }
    (parse(time), IntValue::from_i64(1))
}

fn time_failure(facts: &Facts, at: &(IntValue, IntValue)) -> Option<&'static str> {
    let seconds = |time: i64| integer::multiply(&IntValue::from_i64(time), &at.1);
    if integer::compare(&at.0, &seconds(facts.times[0])).is_lt() {
        return Some("not_yet_valid");
    }
    if integer::compare(&at.0, &seconds(facts.times[1])).is_gt() {
        return Some("expired");
    }
    None
}

fn dns_matches(facts: &Facts, host: &str) -> Result<bool, Bad> {
    for (kind, value) in san(facts)? {
        if kind != "DNS" {
            continue;
        }
        let name = value.to_lowercase();
        if name == host {
            return Ok(true);
        }
        let Some(suffix) = name.strip_prefix("*.").filter(|suffix| !suffix.is_empty() && !suffix.contains('*')) else {
            continue;
        };
        let Ok((labels, width)) = suffix_parts(suffix) else {
            continue;
        };
        if labels.len() <= width || labels.join(".") != suffix {
            continue;
        }
        if let Some(dot) = host.find('.')
            && dot > 0 && host[dot + 1..] == *suffix {
                return Ok(true);
            }
    }
    Ok(false)
}

fn ip_matches(facts: &Facts, address: &[u8]) -> Result<bool, Bad> {
    let wanted = ip_text(address);
    Ok(san(facts)?.into_iter().any(|(kind, value)| kind == "IP" && value == wanted))
}

const KNOWN_CRITICAL: [&str; 11] = [
    "2.5.29.15", "2.5.29.17", "2.5.29.19", "2.5.29.37", "2.5.29.30", "2.5.29.32", "2.5.29.36", "2.5.29.54", "2.5.29.35",
    "2.5.29.14", "2.5.29.33",
];

fn critical(facts: &Facts) -> bool {
    facts.extensions.iter().any(|(oid, critical, _)| *critical && !KNOWN_CRITICAL.contains(&oid.as_str()))
}

fn present(facts: &Facts, oid: &str) -> bool {
    facts.extensions.iter().any(|(identifier, _, _)| identifier == oid)
}

fn critical_extension(facts: &Facts, oid: &str) -> bool {
    facts
        .extensions
        .iter()
        .find(|(identifier, _, _)| identifier == oid)
        .is_some_and(|(_, critical, _)| *critical)
}

/// Каноническое имя X500Principal (RFC 2253 canonical JDK): группы как
/// множества `oid=значение`, строки — NFKD, нижний регистр, пробелы свёрнуты.
fn canonical(name: &Name) -> Vec<Vec<String>> {
    name.iter()
        .map(|group| {
            let mut members: Vec<String> = group
                .iter()
                .map(|(identifier, tag, value)| {
                    let raw: &[u8] = value;
                    let text = attribute_text(*tag, raw).ok();
                    match text {
                        Some(text) => {
                            let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
                            if collapsed.is_ascii() {
                                return format!("{identifier}={}", collapsed.to_ascii_lowercase());
                            }
                            let lowered = collapsed.to_uppercase().to_lowercase();
                            format!("{identifier}={}", lowered.nfkd().collect::<String>())
                        }
                        None => {
                            let mut der = vec![*tag];
                            if raw.len() < 128 {
                                der.push(raw.len() as u8);
                            } else {
                                let length = (raw.len() as u32).to_be_bytes();
                                let skip = length.iter().take_while(|b| **b == 0).count();
                                der.push(0x80 | (4 - skip) as u8);
                                der.extend(&length[skip..]);
                            }
                            der.extend(raw);
                            format!("{identifier}=#{}", hex(&der))
                        }
                    }
                })
                .collect();
            members.sort();
            members
        })
        .collect()
}

/// Каноническое имя, по которому сертификаты находят издателей.
type Canonical = Vec<Vec<String>>;

/// Сертификат пути со всем, что нужно построителю.
struct Candidate<'a> {
    der: &'a [u8],
    parsed: Parsed<'a>,
    /// Ключ, как его называет `key_info`.
    key: String,
    subject: Canonical,
    issuer: Canonical,
    ski: Option<Vec<u8>>,
    aki: Option<Vec<u8>>,
}

impl<'a> Candidate<'a> {
    /// `invalid`, когда ключ сертификата не читается (`CertificateFactory` JDK).
    fn new(der: &'a [u8], parsed: Parsed<'a>) -> Result<Self, Bad> {
        let key = key_info(&parsed.facts).map_err(|()| Bad("invalid"))?;
        let subject = canonical(&parsed.facts.subject);
        let issuer = canonical(&parsed.facts.issuer);
        let ski = extension(&parsed.facts, "2.5.29.14")
            .ok()
            .flatten()
            .and_then(|source| parse(source).ok().filter(|node| node.tag == 4).map(|node| content(source, &node).to_vec()));
        let aki = extension(&parsed.facts, "2.5.29.35").ok().flatten().and_then(|source| {
            let node = parse(source).ok()?;
            let key = node.children.iter().find(|child| child.tag == 0x80)?;
            Some(content(source, key).to_vec())
        });
        Ok(Self {
            der,
            parsed,
            key,
            subject,
            issuer,
            ski,
            aki,
        })
    }

    fn self_issued(&self) -> bool {
        self.subject == self.issuer
    }

    fn facts(&self) -> &Facts<'a> {
        &self.parsed.facts
    }

    /// Подпись этого сертификата ключом `issuer` (`X509Certificate.verify`).
    fn signed_by(&self, issuer: &Candidate) -> bool {
        matches!(
            okkama_native::call(
                "x509-verify",
                &[issuer.parsed.facts.spki, self.parsed.algorithm, self.parsed.tbs, self.parsed.signature]
            ),
            Ok(result) if result == [1]
        )
    }
}

fn self_signed(candidate: &Candidate) -> bool {
    candidate.self_issued() && candidate.signed_by(candidate)
}

/// Ограничения AlgorithmChecker JDK (`jdk.certpath.disabledAlgorithms`).
fn algorithm_permitted(candidate: &Candidate) -> bool {
    let algorithm = signature_algorithm(candidate.parsed.algorithm);
    if matches!(algorithm.as_str(), "1.2.840.113549.1.1.2" | "1.2.840.113549.1.1.4") {
        return false;
    }
    key_permitted(candidate)
}

fn key_permitted(candidate: &Candidate) -> bool {
    let bits = |prefix: &str| candidate.key.strip_prefix(prefix).and_then(|bits| bits.parse::<u32>().ok());
    if let Some(size) = bits("rsa ") {
        return size >= 1024;
    }
    if let Some(size) = bits("ec ") {
        return size >= 224;
    }
    true
}

fn signature_algorithm(der: &[u8]) -> String {
    parse(der)
        .ok()
        .and_then(|node| node.children.first().cloned())
        .and_then(|first| oid(content(der, &first)).ok())
        .unwrap_or_default()
}

/// Расширения, которые понимают checkers PKIX JDK.
const PKIX_SUPPORTED: [&str; 9] = [
    "2.5.29.15", "2.5.29.37", "2.5.29.17", "2.5.29.19", "2.5.29.30", "2.5.29.32", "2.5.29.33", "2.5.29.36", "2.5.29.54",
];

/// Имена сертификата для NameConstraints: тип GeneralName и значение.
#[derive(Debug, Clone)]
enum General {
    Dns(String),
    Ip(Vec<u8>),
    Directory(Vec<Vec<String>>),
    Email(String),
    /// uniformResourceIdentifier: the host of the URI (RFC 5280 §4.2.1.10).
    Uri(String),
    /// A name form the checker does not interpret (otherName, x400Address,
    /// ediPartyName, registeredID): a constraint on it can only reject (#1014).
    Other(u32),
}

#[derive(Debug, Clone, Default)]
struct Subtrees {
    permitted: Vec<General>,
    excluded: Vec<General>,
    /// Типы, у которых есть permitted-поддеревья (в т. ч. неподдержанные).
    permitted_kinds: HashSet<u32>,
    /// Types with excluded subtrees, unsupported ones included.
    excluded_kinds: HashSet<u32>,
}

/// The host of a URI as name constraints compare it: after `scheme://` and
/// any `userinfo@`, before a port, path, query or fragment; lower-cased.
fn uri_host(uri: &str) -> String {
    let rest = uri.split_once("://").map_or("", |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if let Some(bracketed) = host.strip_prefix('[') {
        bracketed.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    host.to_lowercase()
}

fn general_name(source: &[u8], node: &Node) -> Option<General> {
    let value = content(source, node);
    match (node.cls, node.number) {
        (2, 1) => Some(General::Email(String::from_utf8_lossy(value).to_lowercase())),
        (2, 2) => Some(General::Dns(String::from_utf8_lossy(value).to_lowercase())),
        (2, 7) => Some(General::Ip(value.to_vec())),
        (2, 6) => Some(General::Uri(String::from_utf8_lossy(value).into_owned())),
        (2, 0 | 3 | 5 | 8) => Some(General::Other(node.number)),
        (2, 4) => {
            let inner = node.children.first()?;
            let name = name(source, inner).ok()?;
            Some(General::Directory(canonical(&name)))
        }
        _ => None,
    }
}

fn name_constraints(facts: &Facts) -> Result<Option<Subtrees>, Bad> {
    let Some(source) = extension(facts, "2.5.29.30")? else {
        return Ok(None);
    };
    let node = parse(source)?;
    let mut trees = Subtrees::default();
    for part in &node.children {
        for subtree in &part.children {
            let Some(base) = subtree.children.first() else {
                return bad();
            };
            let general = general_name(source, base);
            if part.tag == 0xa0 {
                trees.permitted_kinds.insert(base.number);
                if let Some(general) = general {
                    trees.permitted.push(general);
                }
            } else {
                trees.excluded_kinds.insert(base.number);
                if let Some(general) = general {
                    trees.excluded.push(general);
                }
            }
        }
    }
    Ok(Some(trees))
}

fn dns_within(name: &str, base: &str) -> bool {
    name == base || (name.len() > base.len() && name.ends_with(base) && name.as_bytes()[name.len() - base.len() - 1] == b'.')
}

fn within(name: &General, base: &General) -> Option<bool> {
    match (name, base) {
        (General::Dns(name), General::Dns(base)) => Some(base.is_empty() || dns_within(name, base)),
        (General::Ip(address), General::Ip(range)) => {
            if range.len() != address.len() * 2 {
                return Some(false);
            }
            let (network, mask) = range.split_at(address.len());
            Some(address.iter().zip(network).zip(mask).all(|((a, n), m)| a & m == n & m))
        }
        // A URI constraint is a host or, with a leading dot, a domain; the
        // name compared is the URI's host (RFC 5280 §4.2.1.10).
        (General::Uri(uri), General::Uri(base)) => {
            let host = uri_host(uri);
            let base = base.to_lowercase();
            Some(if base.starts_with('.') { host.ends_with(&base) } else { host == base })
        }
        (General::Directory(name), General::Directory(base)) => Some(base.len() <= name.len() && name[..base.len()] == base[..]),
        (General::Email(mailbox), General::Email(base)) => {
            let host = mailbox.rsplit_once('@').map_or(mailbox.as_str(), |(_, host)| host);
            Some(if base.contains('@') {
                mailbox == base
            } else if base.starts_with('.') {
                host.ends_with(base.as_str())
            } else {
                host == base
            })
        }
        _ => None,
    }
}

fn kind_of(name: &General) -> u32 {
    match name {
        General::Email(_) => 1,
        General::Dns(_) => 2,
        General::Directory(_) => 4,
        General::Uri(_) => 6,
        General::Ip(_) => 7,
        General::Other(kind) => *kind,
    }
}

fn names_for_constraints(candidate: &Candidate) -> Vec<General> {
    let mut out = Vec::new();
    if !candidate.facts().subject.is_empty() {
        out.push(General::Directory(candidate.subject.clone()));
    }
    let mut has_dns = false;
    if let Ok(Some(source)) = extension(candidate.facts(), "2.5.29.17")
        && let Ok(node) = parse(source) {
            for child in &node.children {
                if let Some(general) = general_name(source, child) {
                    has_dns |= matches!(general, General::Dns(_));
                    out.push(general);
                }
            }
        }
    for group in &candidate.facts().subject {
        for (identifier, tag, value) in group {
            let Ok(text) = attribute_text(*tag, value) else {
                continue;
            };
            if identifier == "1.2.840.113549.1.9.1" {
                out.push(General::Email(text.to_lowercase()));
            }
            // Как JDK: без SAN dNSName имя хоста из CN проверяется как DNS/IP.
            if identifier == "2.5.4.3" && !has_dns {
                if let Some(address) = parse_ipv4(&text) {
                    out.push(General::Ip(address.to_vec()));
                } else if hostname_like(&text) {
                    out.push(General::Dns(text.to_lowercase()));
                }
            }
        }
    }
    out
}

fn hostname_like(text: &str) -> bool {
    !text.is_empty()
        && text.split('.').all(|label| {
            !label.is_empty()
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
}

fn satisfies(names: &[General], trees: &Subtrees) -> bool {
    for name in names {
        if trees.excluded.iter().any(|base| within(name, base) == Some(true)) {
            return false;
        }
        // A name form the checker cannot compare, under any constraint of
        // that form: process the constraint or reject, and it cannot process.
        if let General::Other(kind) = name
            && (trees.permitted_kinds.contains(kind) || trees.excluded_kinds.contains(kind))
        {
            return false;
        }
        if trees.permitted_kinds.contains(&kind_of(name)) && !trees.permitted.iter().any(|base| within(name, base) == Some(true)) {
            return false;
        }
    }
    true
}

/// Предел работы построителя пути: шаг — рассмотренный издатель-кандидат или
/// звено пути, проверяемого у якоря. Сверх предела — `resource_exhausted`:
/// неоднозначные издатели дают экспоненту путей (аудит S02).
const PATH_STEPS: usize = 1024;

/// Поиск пути от листа к якорю (`SunCertPathBuilder`) с общим бюджетом.
/// Отсечения не меняют найденный путь: ветка без достижимого якоря или со
/// звеном, подпись которого не сходится, не даёт верного пути.
struct Builder<'a> {
    pool: &'a [Candidate<'a>],
    anchor: Vec<bool>,
    /// Издатели-кандидаты: имя издателя и AKI/SKI, якоря первыми.
    issuers: Vec<Vec<usize>>,
    /// Якорь достижим по издателям-кандидатам.
    reaches: Vec<bool>,
    signatures: HashMap<(usize, usize), bool>,
    steps: usize,
}

impl<'a> Builder<'a> {
    fn new(pool: &'a [Candidate<'a>], anchors: &[usize], intermediates: &[usize]) -> Self {
        let mut anchor = vec![false; pool.len()];
        for &index in anchors {
            anchor[index] = true;
        }
        let mut subjects: HashMap<&Vec<Vec<String>>, Vec<usize>> = HashMap::new();
        for &index in anchors.iter().chain(intermediates) {
            subjects.entry(&pool[index].subject).or_default().push(index);
        }
        let issuers: Vec<Vec<usize>> = (0..pool.len())
            .map(|current| {
                if anchor[current] {
                    return Vec::new();
                }
                let aki = pool[current].aki.as_ref();
                subjects
                    .get(&pool[current].issuer)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|&index| {
                        index != current
                            && match (aki, &pool[index].ski) {
                                (Some(aki), Some(ski)) => aki == ski,
                                _ => true,
                            }
                    })
                    .collect()
            })
            .collect();
        let mut issued: Vec<Vec<usize>> = vec![Vec::new(); pool.len()];
        for (current, candidates) in issuers.iter().enumerate() {
            for &candidate in candidates {
                issued[candidate].push(current);
            }
        }
        let mut reaches = anchor.clone();
        let mut queue: Vec<usize> = anchors.to_vec();
        while let Some(index) = queue.pop() {
            for &subject in &issued[index] {
                if !reaches[subject] {
                    reaches[subject] = true;
                    queue.push(subject);
                }
            }
        }
        Self {
            pool,
            anchor,
            issuers,
            reaches,
            signatures: HashMap::new(),
            steps: 0,
        }
    }

    fn spend(&mut self, steps: usize) -> Result<(), Bad> {
        self.steps += steps;
        if self.steps > PATH_STEPS { limit() } else { Ok(()) }
    }

    fn signed(&mut self, subject: usize, issuer: usize) -> bool {
        let pool = self.pool;
        *self
            .signatures
            .entry((subject, issuer))
            .or_insert_with(|| pool[subject].signed_by(&pool[issuer]))
    }

    /// Поиск в глубину: найденный якорь, путь остаётся в `path`.
    fn search(&mut self, path: &mut Vec<usize>) -> Result<Option<usize>, Bad> {
        if path.len() > 30 {
            return Ok(None);
        }
        let current = *path.last().expect("leaf");
        for next in 0..self.issuers[current].len() {
            let candidate = self.issuers[current][next];
            if !self.reaches[candidate] {
                continue;
            }
            let anchor = self.anchor[candidate];
            if !anchor && path.iter().any(|&known| self.pool[known].der == self.pool[candidate].der) {
                continue;
            }
            self.spend(1)?;
            if !self.signed(current, candidate) {
                continue;
            }
            if anchor {
                self.spend(path.len())?;
                if self.valid(path, candidate)? {
                    return Ok(Some(candidate));
                }
                continue;
            }
            path.push(candidate);
            if let Some(found) = self.search(path)? {
                return Ok(Some(found));
            }
            path.pop();
        }
        Ok(None)
    }

    /// Проверка пути PKIX (BasicChecker, AlgorithmChecker, KeyChecker,
    /// ConstraintsChecker, критические расширения): `path` — от листа к якорю
    /// не включительно, `anchor` — якорь.
    fn valid(&mut self, path: &[usize], anchor: usize) -> Result<bool, Bad> {
        let pool = self.pool;
        if !key_permitted(&pool[anchor]) {
            return Ok(false);
        }
        let length = path.len();
        let mut maximum = length as i64;
        let mut constraints: Vec<Subtrees> = Vec::new();
        let mut previous = anchor;
        for step in 1..=length {
            let current = &pool[path[length - step]];
            if current.issuer != pool[previous].subject || !self.signed(path[length - step], previous) || !algorithm_permitted(current) {
                return Ok(false);
            }
            let facts = current.facts();
            if step < length {
                if let Ok(usage) = usages(facts) {
                    if present(facts, "2.5.29.15") && !usage.contains(&5) {
                        return Ok(false);
                    }
                } else {
                    return Ok(false);
                }
                let path_length = if current.parsed.version < 2 {
                    if step == 1 && current.self_issued() { i64::MAX } else { -1 }
                } else {
                    // `self::`: a local `constraints` (the name constraints) shadows the function.
                    match self::constraints(facts)? {
                        (true, Some(depth)) => depth,
                        (true, None) => i64::MAX,
                        (false, _) => -1,
                    }
                };
                if path_length == -1 {
                    return Ok(false);
                }
                if !current.self_issued() {
                    if maximum <= 0 {
                        return Ok(false);
                    }
                    maximum -= 1;
                }
                maximum = maximum.min(path_length);
            }
            if step == length || !current.self_issued() {
                let names = names_for_constraints(current);
                if constraints.iter().any(|trees| !satisfies(&names, trees)) {
                    return Ok(false);
                }
            }
            if let Some(trees) = name_constraints(facts)? {
                constraints.push(trees);
            }
            let unresolved = facts
                .extensions
                .iter()
                .any(|(oid, critical, _)| *critical && !PKIX_SUPPORTED.contains(&oid.as_str()));
            if unresolved {
                return Ok(false);
            }
            previous = path[length - step];
        }
        Ok(true)
    }

    /// Причина без пути: подпись найденного по имени издателя или недоверие.
    fn reason(&mut self, leaf: usize, all: &[usize]) -> &'static str {
        let pool = self.pool;
        let mut current = leaf;
        for _ in 0..32 {
            let mut named = false;
            let mut next = None;
            for &candidate in all {
                if candidate == current || pool[candidate].subject != pool[current].issuer {
                    continue;
                }
                named = true;
                if self.signed(current, candidate) {
                    next = Some(candidate);
                    break;
                }
            }
            let Some(next) = next else {
                return if named { "invalid_signature" } else { "untrusted" };
            };
            if self.anchor[next] {
                return "invalid_chain: no path to a trusted root keeps the path rules \
                        (issuer key identifiers, CA and keyUsage, path length, name constraints, critical extensions)";
            }
            current = next;
        }
        "invalid_chain: the issuers found by name lead to no trusted root within 32 certificates"
    }
}

/// Профиль RFC 5280 под `X509_V_FLAG_X509_STRICT` OpenSSL; отказ называет
/// нарушенное правило (#1299).
fn strict(candidate: &Candidate, leaf: bool) -> Result<(), Stop> {
    let facts = candidate.facts();
    let (ca, _) = constraints(facts)?;
    if ca {
        if !critical_extension(facts, "2.5.29.19") {
            return Err(Stop::Rejected("invalid_chain: a CA certificate's basicConstraints is not critical (strict RFC 5280 profile)"));
        }
        if !present(facts, "2.5.29.15") {
            return Err(Stop::Rejected("invalid_chain: a CA certificate has no keyUsage (strict RFC 5280 profile)"));
        }
        if !present(facts, "2.5.29.14") {
            return Err(Stop::Rejected("invalid_chain: a CA certificate has no subjectKeyIdentifier (strict RFC 5280 profile)"));
        }
    }
    if !candidate.self_issued() && !present(facts, "2.5.29.35") {
        return Err(Stop::Rejected(if leaf {
            "invalid_chain: the leaf has no authorityKeyIdentifier (strict RFC 5280 profile)"
        } else {
            "invalid_chain: an intermediate has no authorityKeyIdentifier (strict RFC 5280 profile)"
        }));
    }
    if facts.subject.is_empty() && !critical_extension(facts, "2.5.29.17") {
        return Err(Stop::Rejected(
            "invalid_chain: a certificate with an empty subject has no critical subjectAltName (strict RFC 5280 profile)",
        ));
    }
    Ok(())
}

fn purpose(facts: &Facts, wanted: &str, leaf: bool) -> Result<(), Stop> {
    let eku = purposes(facts)?;
    if !eku.is_empty() && !eku.iter().any(|oid| oid == wanted || oid == "2.5.29.37.0") {
        return Err(Stop::Rejected("invalid_purpose"));
    }
    let usage = usages(facts)?;
    if leaf {
        if !usage.is_empty() {
            let signature = usage.contains(&0);
            let encipher = usage.contains(&2);
            let agreement = usage.contains(&4);
            let server = wanted == "1.3.6.1.5.5.7.3.1";
            if !(signature || (server && (encipher || agreement))) {
                return Err(Stop::Rejected("invalid_purpose"));
            }
        }
    } else {
        if !constraints(facts)?.0 {
            return Err(Stop::Rejected("invalid_chain: an issuing certificate is not a CA (basicConstraints)"));
        }
        if !usage.is_empty() && !usage.contains(&5) {
            return Err(Stop::Rejected("invalid_chain: an issuing certificate's keyUsage has no keyCertSign"));
        }
    }
    Ok(())
}

fn verify_failure(native: Native, code: &str, message: &str) -> Error {
    raise(VERIFY, code, native.symbol(), message)
}

fn time_shape(time: &str) -> bool {
    let body = time.strip_prefix('-').unwrap_or(time);
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if let Some((whole, fraction)) = body.split_once('.') {
        return digits(whole) && digits(fraction);
    }
    if let Some((whole, denominator)) = body.split_once('/') {
        return digits(whole) && digits(denominator) && !denominator.starts_with('0');
    }
    digits(body)
}

fn verify_chain(native: Native, args: &[Value]) -> Result<Value, Error> {
    let (chain, roots) = (items(&args[0])?, items(&args[1])?);
    let chain = chain.iter().map(bytes).collect::<Result<Vec<_>, Error>>()?;
    let roots = roots.iter().map(bytes).collect::<Result<Vec<_>, Error>>()?;
    let (kind, host, time, wanted) = (string(&args[2])?, string(&args[3])?, string(&args[4])?, string(&args[5])?);
    if chain.len() > 32 || roots.len() > 1024 {
        return Err(verify_failure(native, "resource_exhausted", "verification certificate count limit"));
    }
    let mut total = 0usize;
    for (group, cap) in [(&chain, 8_388_608usize), (&roots, 16_777_216usize)] {
        let mut sum = 0usize;
        for der in group {
            total += der.len();
            sum += der.len();
            if der.len() > 1_048_576 || total > 25_165_824 || sum > cap {
                return Err(verify_failure(native, "resource_exhausted", "verification DER byte limit"));
            }
        }
    }
    let host_shape = host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-'));
    if chain.is_empty()
        || time.encode_utf16().count() > 1024
        || !time_shape(time)
        || host.is_empty()
        || host.encode_utf16().count() > 253
        || !host_shape
        || !(kind == "DNS" || kind == "IP")
    {
        return Err(verify_failure(native, "invalid_input", "invalid verification inputs"));
    }
    if wanted != "1.3.6.1.5.5.7.3.1" && wanted != "1.3.6.1.5.5.7.3.2" {
        return Err(verify_failure(native, "unsupported", "unsupported certificate purpose"));
    }
    let mut reference = host.to_string();
    let mut address = Vec::new();
    if kind == "DNS" {
        reference = hostname_ascii(host).map_err(|_| verify_failure(native, "invalid_input", "invalid DNS reference identity"))?;
        if let Some(stripped) = reference.strip_suffix('.') {
            reference = stripped.to_string();
        }
    } else {
        let parsed = if host.contains(':') { parse_ipv6(host).map(|a| a.to_vec()) } else { parse_ipv4(host).map(|a| a.to_vec()) };
        address = parsed.ok_or_else(|| verify_failure(native, "invalid_input", "invalid IP reference identity"))?;
    }
    let at = rational(time);
    let chain: Vec<&[u8]> = chain.iter().map(AsRef::as_ref).collect();
    let roots: Vec<&[u8]> = roots.iter().map(AsRef::as_ref).collect();
    match verified(&chain, &roots, kind, &reference, &address, &at, wanted) {
        Ok(path) => Ok(array(path.into_iter().map(|der| byte_array(der.iter().copied())).collect())),
        Err(Stop::Rejected(reason)) => Err(verify_failure(native, "permission_denied", reason)),
        Err(Stop::Bad(error)) if error.0 == "limit" => Err(verify_failure(native, "resource_exhausted", "verification limit")),
        Err(Stop::Bad(_)) => Err(verify_failure(native, "invalid_data", "invalid certificate verification data")),
        Err(Stop::Unexpected) => Err(verify_failure(native, "unexpected", "verification backend failure")),
    }
}

/// The roots that may end or extend a path of `pool`: those named as an issuer by a certificate of the chain, or by a root
/// so named, and valid at the moment. Only the names of the rest of a system's hundred roots are read. The second list is
/// the rest.
#[allow(clippy::type_complexity)]
fn named_roots<'a>(
    pool: &[Candidate],
    roots: &[&'a [u8]],
    at: &(IntValue, IntValue),
) -> Result<(Vec<(&'a [u8], Parsed<'a>)>, Vec<&'a [u8]>), Bad> {
    let mut subjects: HashMap<Canonical, Vec<usize>> = HashMap::new();
    for (index, der) in roots.iter().enumerate() {
        subjects.entry(canonical(&subject(der)?)).or_default().push(index);
    }
    let mut named: Vec<Option<Parsed>> = vec![None; roots.len()];
    let mut wanted: Vec<Canonical> = pool.iter().map(|candidate| candidate.issuer.clone()).collect();
    while let Some(name) = wanted.pop() {
        // A name is followed once: its roots leave the map.
        for index in subjects.remove(&name).unwrap_or_default() {
            let parsed = certificate(roots[index])?;
            if time_failure(&parsed.facts, at).is_none() {
                wanted.push(canonical(&parsed.facts.issuer));
                named[index] = Some(parsed);
            }
        }
    }
    let (mut found, mut rest) = (Vec::new(), Vec::new());
    for (der, parsed) in roots.iter().zip(named) {
        match parsed {
            Some(parsed) => found.push((*der, parsed)),
            None => rest.push(*der),
        }
    }
    Ok((found, rest))
}

fn verified<'a>(
    chain: &[&'a [u8]],
    roots: &[&'a [u8]],
    kind: &str,
    host: &str,
    address: &[u8],
    at: &(IntValue, IntValue),
    wanted: &str,
) -> Result<Vec<&'a [u8]>, Stop> {
    let mut pool: Vec<Candidate> = Vec::new();
    let mut intermediates = Vec::new();
    for (index, der) in chain.iter().enumerate() {
        let parsed = certificate(der)?;
        if let Some(failed) = time_failure(&parsed.facts, at) {
            if index == 0 {
                return Err(Stop::Rejected(failed));
            }
            continue;
        }
        let candidate = Candidate::new(der, parsed)?;
        if index == 0 {
            let matched = if kind == "DNS" { dns_matches(candidate.facts(), host)? } else { ip_matches(candidate.facts(), address)? };
            if !matched {
                return Err(Stop::Rejected("invalid_name"));
            }
            if critical(candidate.facts()) {
                return Err(Stop::Rejected("unknown_critical_extension"));
            }
        } else {
            intermediates.push(pool.len());
        }
        pool.push(candidate);
    }
    if pool.is_empty() {
        return Err(Stop::Unexpected);
    }
    let leaf = 0;
    let mut seen = HashSet::new();
    let roots: Vec<&[u8]> = roots.iter().copied().filter(|der| seen.insert(*der)).collect();
    let (named, others) = named_roots(&pool, &roots, at)?;
    let mut anchors = Vec::new();
    for (der, parsed) in named {
        let candidate = Candidate::new(der, parsed)?;
        // OpenSSL без PARTIAL_CHAIN: якорь — самоподписанный корень; прочие корни лишь достраивают путь.
        if self_signed(&candidate) {
            anchors.push(pool.len());
        } else {
            intermediates.push(pool.len());
        }
        pool.push(candidate);
    }
    let trusts = |der| {
        certificate(der)
            .and_then(|parsed| if time_failure(&parsed.facts, at).is_none() { Candidate::new(der, parsed) } else { bad() })
            .is_ok_and(|root| self_signed(&root))
    };
    if anchors.is_empty() && !others.into_iter().any(trusts) {
        return Err(Stop::Rejected("untrusted"));
    }
    let mut path: Vec<usize> = Vec::new();
    if anchors.iter().any(|&anchor| pool[anchor].der == pool[leaf].der) {
        path.push(leaf);
    } else {
        let mut builder = Builder::new(&pool, &anchors, &intermediates);
        path.push(leaf);
        match builder.search(&mut path)? {
            Some(anchor) => path.push(anchor),
            None => {
                let all: Vec<usize> = intermediates.iter().chain(&anchors).copied().collect();
                return Err(Stop::Rejected(builder.reason(leaf, &all)));
            }
        }
    }
    if path.len() > 32 {
        return Err(Stop::Bad(Bad("limit")));
    }
    let mut out = Vec::new();
    let mut path_bytes = 0usize;
    for (index, &position) in path.iter().enumerate() {
        let candidate = &pool[position];
        path_bytes += candidate.der.len();
        if path_bytes > 8_388_608 {
            return Err(Stop::Bad(Bad("limit")));
        }
        if let Some(failed) = time_failure(candidate.facts(), at) {
            return Err(Stop::Rejected(failed));
        }
        if index < path.len() - 1 {
            let facts = candidate.facts();
            constraints(facts)?;
            usages(facts)?;
            purposes(facts)?;
            san(facts)?;
            if critical(facts) {
                return Err(Stop::Rejected("unknown_critical_extension"));
            }
            strict(candidate, index == 0)?;
            purpose(facts, wanted, index == 0)?;
        }
        out.push(candidate.der);
    }
    Ok(out)
}

/// What a question about a part of a certificate answers when the part is not readable.
fn part<T>(native: Native, answer: Result<T, Bad>, message: &str) -> Result<T, Error> {
    answer.map_err(|error| {
        let code = match error.0 {
            "unsupported" => "unsupported",
            "limit" => "resource_exhausted",
            _ => "invalid_data",
        };
        failure(DOMAIN, code, native, message)
    })
}

/// The DER of every certificate of strict PEM text, which holds nothing else.
fn pem_certificates(native: Native, source: &str) -> Result<Value, Error> {
    let refused = |message: String| failure(DOMAIN, "invalid_data", native, message);
    if source.len() > 8_388_608 {
        return Err(failure(DOMAIN, "resource_exhausted", native, "the PEM text is larger than 8 MiB"));
    }
    let blocks = super::formats::pem_blocks(source).map_err(|offset| refused(format!("the text is not PEM at {offset}")))?;
    let mut out = Vec::with_capacity(blocks.len());
    for (kind, base64) in blocks {
        if kind != "CERTIFICATE" {
            return Err(refused(format!("a PEM block is {kind}, not CERTIFICATE")));
        }
        out.push(byte_array(base64_decode(base64.as_bytes()).map_err(|_| refused("a PEM block holds no certificate".into()))?));
    }
    Ok(array(out))
}

pub fn execute(native: Native, args: &[Value]) -> Result<Value, Error> {
    match native.name() {
        "system_certificates" => return system_certificates(native),
        "verify_chain" => return verify_chain(native, args),
        "pem_certificates" => return pem_certificates(native, string(&args[0])?),
        _ => {}
    }
    let der = bytes(&args[0])?;
    let parsed = part(native, certificate(&der), "the bytes are not a DER certificate")?;
    let facts = &parsed.facts;
    match native.name() {
        "certificate_period" => {
            key_info(facts).map_err(|()| failure(DOMAIN, "invalid_data", native, "the certificate's public key is not valid"))?;
            Ok(array(facts.times.map(int_value).into()))
        }
        "certificate_key" => Ok(byte_array(facts.spki.iter().copied())),
        "certificate_name" => {
            let groups = if args[1].as_bool()? { &facts.issuer } else { &facts.subject };
            part(native, decoded_name(groups), "the certificate's name cannot be decoded")
        }
        "certificate_alternative_names" => {
            let (kind, names) = (string(&args[1])?, part(native, san(facts), "the certificate's subjectAltName is not valid")?);
            Ok(string_array(names.into_iter().filter(|name| name.0 == kind).map(|name| name.1)))
        }
        "certificate_authority" => {
            let (ca, depth) = part(native, constraints(facts), "the certificate's basicConstraints is not valid")?;
            Ok(array([i64::from(ca)].into_iter().chain(depth).map(int_value).collect()))
        }
        "certificate_usages" => {
            let bits = part(native, usages(facts), "the certificate's keyUsage is not valid")?;
            Ok(array(bits.into_iter().map(|bit| int_value(i64::from(bit))).collect()))
        }
        "certificate_extended_usages" => Ok(string_array(part(native, purposes(facts), "the certificate's extendedKeyUsage is not valid")?)),
        "certificate_extension_marks" => {
            Ok(array(facts.extensions.iter().map(|(oid, critical, _)| string_array([oid.as_str(), if *critical { "1" } else { "0" }])).collect()))
        }
        "certificate_extension_values" => Ok(array(facts.extensions.iter().map(|(_, _, value)| byte_array(value.iter().copied())).collect())),
        _ => Err(Error::Unsupported(format!("native provider is not implemented: {}", native.symbol()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Сертификаты `okkama-runtime-core/tests/x509-search` (`gen.sh`).
    fn der(name: &str) -> Vec<u8> {
        let path = format!("{}/../okkama-runtime-core/tests/x509-search/{name}.der", env!("CARGO_MANIFEST_DIR"));
        std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn ders(names: &[String]) -> Vec<Vec<u8>> {
        names.iter().map(|name| der(name)).collect()
    }

    fn numbered(prefix: &str, count: usize) -> Vec<String> {
        (0..count).map(|index| format!("{prefix}{index:02}")).collect()
    }

    /// Проверка на сервер `host` в момент `at` с якорем `root`; отказ — его код
    /// без нарушенного правила.
    fn verify(chain: &[String], root: &str, host: &str, at: &str) -> (Result<Vec<String>, &'static str>, Duration) {
        let (result, spent) = explained(chain, root, host, at);
        (result.map_err(|message| message.split(':').next().unwrap_or(message)), spent)
    }

    /// То же, но отказ — сообщение целиком, с нарушенным правилом (#1299).
    fn explained(chain: &[String], root: &str, host: &str, at: &str) -> (Result<Vec<String>, &'static str>, Duration) {
        let start = Instant::now();
        let all = ders(chain);
        let roots = ders(&[root.to_string()]);
        let names: Vec<(Vec<u8>, String)> = all.iter().cloned().zip(chain.iter().cloned()).chain([(roots[0].clone(), root.to_string())]).collect();
        let chained: Vec<&[u8]> = all.iter().map(Vec::as_slice).collect();
        let result = match verified(&chained, &[&roots[0]], "DNS", host, &[], &rational(at), "1.3.6.1.5.5.7.3.1") {
            Ok(path) => Ok(path.iter().map(|der| names.iter().find(|(known, _)| known.as_slice() == *der).expect("known").1.clone()).collect()),
            Err(Stop::Rejected(reason)) => Err(reason),
            Err(Stop::Bad(Bad(kind))) => Err(kind),
            Err(Stop::Unexpected) => Err("unexpected"),
        };
        (result, start.elapsed())
    }

    fn check(chain: &[String], host: &str, at: &str) -> (Result<Vec<String>, &'static str>, Duration) {
        verify(chain, "root", host, at)
    }

    const AT: &str = "1893456000";

    /// #1014: TeletexString reads as Latin-1, as names are compared.
    #[test]
    fn teletex_names_read_as_latin_1() {
        assert_eq!(attribute_text(20, b"caf\xe9").ok().as_deref(), Some("caf\u{e9}"));
    }

    /// The quick spelling of an OID and its shape agree with the one that takes arcs of any size.
    #[test]
    fn an_oid_is_spelled_the_same_however_large_its_arcs() {
        let samples: [&[u8]; 9] = [
            &[0x55, 4, 3], &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 1], &[0], &[39], &[79], &[80], &[0x88, 0x37],
            &[0x2a, 0x81, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f],
            &[0x2a, 0x83, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 5],
        ];
        for sample in samples {
            assert_eq!(oid(sample).unwrap(), long_oid(sample).unwrap());
            assert!(oid_shape(sample).is_ok());
        }
        assert_eq!(oid(&[0x88, 0x37]).unwrap(), "2.999");
        for wrong in [&[][..], &[0x80, 1], &[0x2a, 0x86], &[0x2a, 0x80, 1]] {
            assert!(oid(wrong).is_err() && long_oid(wrong).is_err() && oid_shape(wrong).is_err(), "{wrong:?}");
        }
        assert!(matches!(oid_shape(&[1; 128]), Err(Bad("limit"))) && matches!(long_oid(&[1; 128]), Err(Bad("limit"))));
    }

    #[test]
    fn base64_is_canonical_and_padded() {
        let read = |text: &str| base64_decode(text.as_bytes());
        assert_eq!(read("QUJD\r\nREU=\n").unwrap(), b"ABCDE");
        assert_eq!(read("QQ==").unwrap(), b"A");
        assert_eq!(read("+/8=").unwrap(), [0xfb, 0xff]);
        for wrong in ["", "=", "QUJ", "QQ=", "Q===", "QQ==QQ==", "QU!D", "QUJD===="] {
            assert_eq!(read(wrong), Err("invalid"), "{wrong}");
        }
        assert_eq!(read("QR=="), Err("noncanonical"));
        assert_eq!(read("QUF="), Err("noncanonical"));
    }

    /// The quick reading of a subject agrees with the whole one.
    #[test]
    fn a_subject_is_read_alone_as_with_the_rest() {
        for name in ["ca-leaf", "ca", "strict/root", "nc/root", "root", "audit/leaf"] {
            let source = der(name);
            let whole = certificate(&source).expect(name).facts.subject;
            assert_eq!(canonical(&subject(&source).expect(name)), canonical(&whole), "{name}");
            for end in 0..source.len().min(400) {
                let _ = subject(&source[..end]);
            }
        }
    }

    /// The roots no certificate names change nothing: neither the path nor why there is none.
    #[test]
    fn unrelated_roots_do_not_change_the_answer() {
        let files = [der("ca-leaf"), der("ca"), der("strict/root"), der("nc/root"), der("root")];
        let [leaf, ca, strict, constrained, root] = &files;
        let ask = |roots: &[&Vec<u8>]| {
            let roots: Vec<&[u8]> = roots.iter().map(|root| root.as_slice()).collect();
            match verified(&[leaf, ca], &roots, "DNS", "search.invalid", &[], &rational(AT), "1.3.6.1.5.5.7.3.1") {
                Ok(path) => Ok(path.len()),
                Err(Stop::Rejected(reason)) => Err(reason),
                Err(_) => Err("other"),
            }
        };
        assert_eq!(ask(&[strict, constrained, root, root]), Ok(3));
        assert_eq!(ask(&[strict, constrained]), Err("untrusted"));
        assert_eq!(ask(&[]), Err("untrusted"));
    }

    /// #1014: a URI under a URI constraint is compared by its host, and a name
    /// form the checker does not interpret is rejected under a constraint of
    /// its form (OpenSSL agrees on all three).
    #[test]
    fn name_constraints_cover_uris_and_reject_uninterpreted_forms() {
        let chain = |leaf: &str| vec![format!("nc/{leaf}"), "nc/inter".to_string()];
        let (inside, _) = verify(&chain("uri-in"), "nc/root", "a.nc.invalid", AT);
        assert!(inside.is_ok(), "{inside:?}");
        let (outside, _) = verify(&chain("uri-out"), "nc/root", "a.nc.invalid", AT);
        assert!(outside.is_err(), "{outside:?}");
        let (other, _) = verify(&chain("other"), "nc/root", "a.nc.invalid", AT);
        assert!(other.is_err(), "{other:?}");
        assert_eq!(uri_host("https://user@WWW.nc.invalid:8443/x?q#f"), "www.nc.invalid");
        assert_eq!(uri_host("ldap://[::1]:389/"), "::1");
    }

    #[test]
    fn ambiguous_issuers_end_in_a_defined_refusal_within_the_budget() {
        // Аудит S02: 11 самовыпущенных с общим ключом и недостижимым якорем
        // раньше перебирались больше 8 с; якорь недостижим — отказ сразу.
        let mut audit = vec!["audit/leaf".to_string()];
        audit.extend((0..12).map(|index| format!("audit/i{index}")));
        let (result, spent) = verify(&audit, "audit/root", "audit.invalid", "1793600000");
        assert_eq!(result, Err("invalid_chain"));
        assert!(spent < Duration::from_secs(1), "{spent:?}");

        let mut peers = vec!["leaf".to_string()];
        peers.extend(numbered("peer-", 12));
        let (result, spent) = check(&peers, "search.invalid", AT);
        assert_eq!(result, Err("invalid_chain"));
        assert!(spent < Duration::from_secs(1), "{spent:?}");

        // Якорь достижим через тупик без keyCertSign: каждый путь неверен,
        // перестановки издателей исчерпывают бюджет — определённый отказ.
        peers.push("dead-end".to_string());
        let (result, spent) = check(&peers, "search.invalid", AT);
        assert_eq!(result, Err("limit"));
        assert!(spent < Duration::from_secs(2), "{spent:?}");

        // Без перестановок тот же тупик — обычный отказ цепочки.
        let (result, _) = check(&["leaf".into(), "peer-00".into(), "dead-end".into()], "search.invalid", AT);
        assert_eq!(result, Err("invalid_chain"));
    }

    #[test]
    fn valid_alternative_chains_still_pass() {
        let expected = Ok(vec!["ca-leaf".to_string(), "ca".to_string(), "root".to_string()]);
        let mut chain = vec!["ca-leaf".to_string()];
        chain.extend(numbered("ca-forged-", 8));
        chain.push("ca".to_string());
        let (result, spent) = check(&chain, "search.invalid", AT);
        assert_eq!(result, expected);
        assert!(spent < Duration::from_secs(1), "{spent:?}");

        let mut first = vec!["ca-leaf".to_string(), "ca".to_string()];
        first.extend(numbered("ca-forged-", 8));
        assert_eq!(check(&first, "search.invalid", AT).0, expected);
        assert_eq!(check(&["ca-leaf".into(), "ca-forged-00".into()], "search.invalid", AT).0, Err("invalid_signature"));
    }

    /// #1299: the strict profile refuses a leaf without authorityKeyIdentifier
    /// (OpenSSL's `-x509_strict` agrees, its default does not) and an issuing
    /// CA without keyUsage, and each refusal names the rule; the same leaf with
    /// the identifier verifies.
    #[test]
    fn a_strict_refusal_names_the_rule_it_broke() {
        let names = |list: &[&str]| list.iter().map(|name| format!("strict/{name}")).collect::<Vec<_>>();
        let (with_identifier, _) = verify(&names(&["leaf-aki"]), "strict/root", "strict.invalid", AT);
        assert_eq!(with_identifier, Ok(vec!["strict/leaf-aki".to_string(), "strict/root".to_string()]));
        let (bare, _) = explained(&names(&["leaf-bare"]), "strict/root", "strict.invalid", AT);
        assert_eq!(bare, Err("invalid_chain: the leaf has no authorityKeyIdentifier (strict RFC 5280 profile)"));
        let (code, _) = verify(&names(&["leaf-bare"]), "strict/root", "strict.invalid", AT);
        assert_eq!(code, Err("invalid_chain"));
        let (inter, _) = explained(&names(&["inter-leaf", "inter-noku"]), "strict/root", "strict.invalid", AT);
        assert_eq!(inter, Err("invalid_chain: a CA certificate has no keyUsage (strict RFC 5280 profile)"));
        let dead_end = ["leaf".to_string(), "peer-00".to_string(), "dead-end".to_string()];
        let message = explained(&dead_end, "root", "search.invalid", AT).0.expect_err("no valid path");
        assert!(message.starts_with("invalid_chain: no path to a trusted root keeps the path rules"), "{message}");
        let mut peers = vec!["leaf".to_string()];
        peers.extend(numbered("peer-", 12));
        let message = explained(&peers, "root", "search.invalid", AT).0.expect_err("no path");
        assert!(message.starts_with("invalid_chain: the issuers found by name lead to no trusted root"), "{message}");
    }
}
