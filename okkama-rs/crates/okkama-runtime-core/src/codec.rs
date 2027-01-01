//! Text forms of bytes and bytes of text (#1721): the codecs of std `encoding`. No provider and no host.
//!
//! A decoder reads its input once and answers `None` for what is not in the encoding. Only then `*_fault` reads it again,
//! slowly and in order, for the place of the first error; `-1` is none. Offsets into text count characters.

use crate::charsets::TABLES;
use std::sync::OnceLock;

const REFUSED: u8 = u8::MAX;

/// The value of every symbol, `REFUSED` for a byte that is none.
const fn values(symbols: &[u8]) -> [u8; 256] {
    let mut values = [REFUSED; 256];
    let mut at = 0;
    while at < symbols.len() {
        values[symbols[at] as usize] = at as u8;
        at += 1;
    }
    values
}

const fn widened(symbols: &[u8]) -> [u8; 64] {
    let mut wide = [0; 64];
    let mut at = 0;
    while at < 64 {
        wide[at] = symbols[at % symbols.len()];
        at += 1;
    }
    wide
}

// ---- Base32 and Base64 (RFC 4648) ----

/// An alphabet of 32 or 64 symbols.
#[derive(Debug)]
pub struct Base {
    symbols: [u8; 64],
    values: [u8; 256],
    /// Bits of a symbol.
    width: usize,
    /// Symbols of a whole group.
    group: usize,
}

impl Base {
    const fn new(symbols: &[u8], width: usize, group: usize) -> Self {
        Self { symbols: widened(symbols), values: values(symbols), width, group }
    }

    pub fn text(&self, bytes: &[u8], padded: bool) -> String {
        let octets = self.group * self.width / 8;
        let mut out = vec![b'='; bytes.len().div_ceil(octets) * self.group];
        let symbol = |bits: u64| self.symbols[(bits & 63) as usize];
        let done = if self.width == 6 {
            let (groups, _) = bytes.as_chunks::<3>();
            for (to, from) in out.as_chunks_mut::<4>().0.iter_mut().zip(groups) {
                let bits = u64::from(u32::from_be_bytes([0, from[0], from[1], from[2]]));
                *to = [symbol(bits >> 18), symbol(bits >> 12), symbol(bits >> 6), symbol(bits)];
            }
            groups.len()
        } else {
            let (groups, _) = bytes.as_chunks::<5>();
            for (to, from) in out.as_chunks_mut::<8>().0.iter_mut().zip(groups) {
                let bits = from.iter().fold(0, |bits, byte| bits << 8 | u64::from(*byte));
                *to = std::array::from_fn(|at| symbol(bits >> (35 - 5 * at) & 31));
            }
            groups.len()
        };
        let rest = &bytes[done * octets..];
        let used = (rest.len() * 8).div_ceil(self.width);
        // The bits of the rest, from the top of 40.
        let bits = (0..5).fold(0, |bits, at| bits << 8 | u64::from(*rest.get(at).unwrap_or(&0)));
        for at in 0..used {
            out[done * self.group + at] = symbol(bits >> (40 - self.width * (at + 1)) & ((1 << self.width) - 1));
        }
        if !padded {
            out.truncate(done * self.group + used);
        }
        ascii(out)
    }

    /// How many `=` follow this many symbols of the last group; none for a number that whole bytes cannot give.
    fn padding(&self, symbols: usize) -> Option<usize> {
        // The bits past the last byte are fewer than a symbol has.
        (symbols * self.width % 8 < self.width).then(|| (self.group - symbols) % self.group)
    }

    pub fn bytes(&self, text: &str, padded: bool) -> Option<Vec<u8>> {
        let mut data = text.as_bytes();
        let mut padding = 0;
        if padded {
            if !data.len().is_multiple_of(self.group) {
                return None;
            }
            padding = data.iter().rev().take_while(|symbol| **symbol == b'=').count();
            data = &data[..data.len() - padding];
        }
        let expected = self.padding(data.len() % self.group)?;
        if padded && padding != expected {
            return None;
        }
        let mut out = vec![0; data.len() * self.width / 8];
        let mut refused = 0;
        let mut value = |symbol: u8| {
            let value = self.values[usize::from(symbol)];
            refused |= value;
            u64::from(value)
        };
        let done = if self.width == 6 {
            let (groups, _) = data.as_chunks::<4>();
            for (to, from) in out.as_chunks_mut::<3>().0.iter_mut().zip(groups) {
                let bits = value(from[0]) << 18 | value(from[1]) << 12 | value(from[2]) << 6 | value(from[3]);
                *to = [(bits >> 16) as u8, (bits >> 8) as u8, bits as u8];
            }
            groups.len()
        } else {
            let (groups, _) = data.as_chunks::<8>();
            for (to, from) in out.as_chunks_mut::<5>().0.iter_mut().zip(groups) {
                let bits = from.iter().fold(0, |bits, symbol| bits << 5 | value(*symbol));
                *to = std::array::from_fn(|at| (bits >> (32 - 8 * at)) as u8);
            }
            groups.len()
        };
        let rest = &data[done * self.group..];
        let bits = rest.iter().fold(0, |bits, symbol| bits << self.width | value(*symbol));
        let spare = rest.len() * self.width % 8;
        let from = done * self.group * self.width / 8;
        let count = out.len() - from;
        for (at, byte) in out[from..].iter_mut().enumerate() {
            *byte = (bits >> (spare + 8 * (count - 1 - at))) as u8;
        }
        (refused < 64 && bits & ((1 << spare) - 1) == 0).then_some(out)
    }

    /// Where `text` stops being this encoding: a wrong symbol first, then the length, the padding and the spare bits.
    pub fn fault(&self, text: &str, padded: bool) -> i64 {
        let (mut size, mut data, mut last) = (0, 0, 0);
        for (offset, symbol) in text.chars().enumerate() {
            size = offset + 1;
            if padded && symbol == '=' {
                continue;
            }
            let value = u8::try_from(symbol).map_or(REFUSED, |symbol| self.values[usize::from(symbol)]);
            if data != offset || value == REFUSED {
                return offset as i64;
            }
            data = size;
            last = value;
        }
        if padded && !size.is_multiple_of(self.group) {
            return size as i64;
        }
        match self.padding(data % self.group) {
            Some(padding) if !padded || padding == size - data => {}
            _ => return data as i64,
        }
        let spare = data % self.group * self.width % 8;
        if last & ((1 << spare) - 1) != 0 { data as i64 - 1 } else { -1 }
    }
}

pub static BASE32: Base = Base::new(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", 5, 8);
pub static BASE64: Base = Base::new(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", 6, 4);
pub static BASE64_URL: Base = Base::new(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_", 6, 4);

/// Text of symbols, all ASCII.
fn ascii(symbols: Vec<u8>) -> String {
    String::from_utf8(symbols).expect("symbols are ASCII")
}

// ---- hexadecimal ----

const HEX_VALUES: [u8; 256] = {
    let mut table = values(b"0123456789abcdef");
    let mut at = 0;
    while at < 6 {
        table[b'A' as usize + at] = 10 + at as u8;
        at += 1;
    }
    table
};
const HEX_PAIRS: [[u8; 2]; 256] = {
    let digits = b"0123456789abcdef";
    let mut pairs = [[0; 2]; 256];
    let mut at = 0;
    while at < 256 {
        pairs[at] = [digits[at >> 4], digits[at & 15]];
        at += 1;
    }
    pairs
};

pub fn hex_text(bytes: &[u8]) -> String {
    let mut out = vec![0; bytes.len() * 2];
    for (to, byte) in out.as_chunks_mut::<2>().0.iter_mut().zip(bytes) {
        *to = HEX_PAIRS[usize::from(*byte)];
    }
    ascii(out)
}

pub fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    let (pairs, []) = text.as_bytes().as_chunks::<2>() else { return None };
    let mut refused = 0;
    let out = pairs
        .iter()
        .map(|pair| {
            let (high, low) = (HEX_VALUES[usize::from(pair[0])], HEX_VALUES[usize::from(pair[1])]);
            refused |= high | low;
            high << 4 | low & 15
        })
        .collect();
    (refused < 16).then_some(out)
}

/// How many digits begin `text`.
pub fn hex_prefix(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_hexdigit).count()
}

// ---- Base85 ----

/// `z` stands for four zero bytes in Ascii85 only.
#[derive(Debug)]
pub struct Base85 {
    symbols: [u8; 85],
    values: [u8; 256],
    zeros: bool,
}

pub static ASCII85: Base85 = {
    let mut symbols = [0; 85];
    let mut at = 0;
    while at < 85 {
        symbols[at] = b'!' + at as u8;
        at += 1;
    }
    Base85 { values: values(&symbols), symbols, zeros: true }
};
pub static RFC1924: Base85 = {
    let symbols = *b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!#$%&()*+-;<=>?@^_`{|}~";
    Base85 { values: values(&symbols), symbols, zeros: false }
};

impl Base85 {
    fn digits(&self, mut word: u32) -> [u8; 5] {
        let mut digits = [0; 5];
        for digit in digits.iter_mut().rev() {
            *digit = self.symbols[(word % 85) as usize];
            word /= 85;
        }
        digits
    }

    pub fn text(&self, bytes: &[u8]) -> String {
        let mut out = Vec::with_capacity(bytes.len().div_ceil(4) * 5);
        let (groups, rest) = bytes.as_chunks::<4>();
        for group in groups {
            match u32::from_be_bytes(*group) {
                0 if self.zeros => out.push(b'z'),
                word => out.extend_from_slice(&self.digits(word)),
            }
        }
        if !rest.is_empty() {
            let mut group = [0; 4];
            group[..rest.len()].copy_from_slice(rest);
            out.extend_from_slice(&self.digits(u32::from_be_bytes(group))[..rest.len() + 1]);
        }
        ascii(out)
    }

    pub fn bytes(&self, text: &str) -> Option<Vec<u8>> {
        let mut rest = text.as_bytes();
        let mut out = Vec::with_capacity(rest.len().div_ceil(5) * 4);
        let word = |symbols: &[u8]| {
            let mut refused = 0;
            let word = symbols.iter().fold(0, |word, symbol| {
                let value = self.values[usize::from(*symbol)];
                refused |= value;
                word * 85 + u64::from(value)
            });
            if refused < 128 { u32::try_from(word).ok() } else { None }
        };
        while let Some((&first, after)) = rest.split_first() {
            if self.zeros && first == b'z' {
                out.extend_from_slice(&[0; 4]);
                rest = after;
            } else if let Some((group, after)) = rest.split_first_chunk::<5>() {
                out.extend_from_slice(&word(group)?.to_be_bytes());
                rest = after;
            } else {
                // The missing symbols are the highest, so the bytes that are there come out whole.
                let mut group = [self.symbols[84]; 5];
                group[..rest.len()].copy_from_slice(rest);
                let bytes = word(&group)?.to_be_bytes();
                let bytes = &bytes[..rest.len() - 1];
                if bytes.is_empty() || self.text(bytes).as_bytes() != rest && !(self.zeros && bytes == [0; 4]) {
                    return None;
                }
                out.extend_from_slice(bytes);
                break;
            }
        }
        Some(out)
    }

    pub fn fault(&self, text: &str) -> i64 {
        let (mut word, mut amount, mut size) = (0, 0, 0);
        let mut symbols = [0; 5];
        for (offset, symbol) in text.chars().enumerate() {
            size = offset as i64 + 1;
            if self.zeros && symbol == 'z' {
                if amount != 0 {
                    return offset as i64;
                }
                continue;
            }
            let Some(symbol) = u8::try_from(symbol).ok().filter(|symbol| self.values[usize::from(*symbol)] != REFUSED) else {
                return offset as i64;
            };
            symbols[amount] = symbol;
            amount += 1;
            word = word * 85 + u64::from(self.values[usize::from(symbol)]);
            if amount == 5 {
                if word > u64::from(u32::MAX) {
                    return offset as i64;
                }
                (word, amount) = (0, 0);
            }
        }
        match amount {
            0 => -1,
            1 => size,
            _ => {
                let tail = std::str::from_utf8(&symbols[..amount]).expect("symbols are ASCII");
                if self.bytes(tail).is_some() { -1 } else { size - 1 }
            }
        }
    }
}

// ---- quoted-printable (RFC 2045) ----

/// The bytes that may stand for themselves in a line: printable ASCII but `=`, a space and a tab.
const QP_LITERAL: [bool; 256] = {
    let mut literal = [false; 256];
    let mut at = 32;
    while at < 127 {
        literal[at] = at != 61;
        at += 1;
    }
    literal[9] = true;
    literal
};

fn blank(byte: u8) -> bool { byte == b' ' || byte == b'\t' }

pub fn qp_encoded(origin: &[u8]) -> Vec<u8> {
    // Never shorter than the input: plain text needs no growth at all.
    let mut out = Vec::with_capacity(origin.len());
    let mut column = 0;
    let mut rest = origin;
    while let Some((&byte, after)) = rest.split_first() {
        if let Some(next) = rest.strip_prefix(b"\r\n") {
            out.extend_from_slice(b"\r\n");
            column = 0;
            rest = next;
            continue;
        }
        let trailing = after.is_empty() || after.starts_with(b"\r\n");
        let plain = QP_LITERAL[usize::from(byte)] && byte != b'\t' && !(byte == b' ' && trailing);
        let width = if plain { 1 } else { 3 };
        // A line that goes on keeps a column for its soft break.
        if column + width > if trailing { 76 } else { 75 } {
            out.extend_from_slice(b"=\r\n");
            column = 0;
        }
        if plain {
            out.push(byte);
        } else {
            let [high, low] = HEX_PAIRS[usize::from(byte)];
            out.extend_from_slice(&[b'=', high.to_ascii_uppercase(), low.to_ascii_uppercase()]);
        }
        column += width;
        rest = after;
    }
    out
}

/// The decoded bytes, or the offset of the first violation.
pub fn qp_decoded(origin: &[u8]) -> Result<Vec<u8>, usize> {
    let mut out = Vec::with_capacity(origin.len());
    let mut column = 0;
    let mut offset = 0;
    while offset < origin.len() {
        let rest = &origin[offset..];
        let run = rest.iter().take_while(|byte| QP_LITERAL[usize::from(**byte)]).count();
        if run > 0 {
            if run > 76 - column {
                return Err(offset + 76 - column);
            }
            if blank(rest[run - 1]) && (rest.len() == run || rest[run..].starts_with(b"\r\n")) {
                return Err(offset + run - 1);
            }
            out.extend_from_slice(&rest[..run]);
            column += run;
            offset += run;
        } else if rest.starts_with(b"\r\n") {
            out.extend_from_slice(b"\r\n");
            column = 0;
            offset += 2;
        } else if rest.starts_with(b"=\r\n") {
            if column == 76 {
                return Err(offset);
            }
            column = 0;
            offset += 3;
        } else {
            let [b'=', high, low, ..] = *rest else { return Err(offset) };
            let (high, low) = (HEX_VALUES[usize::from(high)], HEX_VALUES[usize::from(low)]);
            if high == REFUSED || low == REFUSED {
                return Err(offset);
            }
            if column + 3 > 76 {
                return Err(offset + 76 - column);
            }
            out.push(high << 4 | low);
            column += 3;
            offset += 3;
        }
    }
    Ok(out)
}

// ---- ASCII and ISO-8859-1 ----

/// The characters as bytes, if none is past `last`.
pub fn narrow_bytes(text: &str, last: u8) -> Option<Vec<u8>> {
    if text.is_ascii() {
        return Some(text.as_bytes().to_vec());
    }
    text.chars().map(|character| u8::try_from(character).ok().filter(|byte| *byte <= last)).collect()
}

/// How many characters up to `last` begin `text`.
pub fn narrow_prefix(text: &str, last: u8) -> usize {
    text.chars().take_while(|character| *character <= char::from(last)).count()
}

/// Every byte as the character of its number.
pub fn latin1_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) if bytes.is_ascii() => text.to_owned(),
        _ => bytes.iter().copied().map(char::from).collect(),
    }
}

// ---- The other charsets of one byte (#1886) ----

/// A charset whose bytes 0 to 127 are ASCII and the others have a table.
#[derive(Debug)]
pub struct Charset {
    pub name: &'static str,
    characters: &'static [u16; 128],
    /// The page of `bytes` for the upper half of a character; page 0 is empty.
    pages: [u8; 256],
    /// The byte for the lower half, 0 where there is none.
    bytes: Vec<[u8; 256]>,
}

/// The charset of `charsets::TABLES` with this name, letter for letter.
pub fn charset(name: &str) -> Option<&'static Charset> {
    static KNOWN: [OnceLock<Charset>; TABLES.len()] = [const { OnceLock::new() }; TABLES.len()];
    let at = TABLES.iter().position(|(known, _)| *known == name)?;
    Some(KNOWN[at].get_or_init(|| {
        let (name, characters) = &TABLES[at];
        let (mut pages, mut bytes) = ([0; 256], vec![[0; 256]]);
        for (byte, code) in (128..=255).zip(characters).filter(|(_, code)| **code != 0) {
            let [high, low] = code.to_be_bytes().map(usize::from);
            if pages[high] == 0 {
                pages[high] = bytes.len() as u8;
                bytes.push([0; 256]);
            }
            bytes[usize::from(pages[high])][low] = byte;
        }
        Charset { name, characters, pages, bytes }
    }))
}

impl Charset {
    fn byte(&self, character: char) -> Option<u8> {
        if character.is_ascii() {
            return Some(character as u8);
        }
        let [high, low] = u16::try_from(character as u32).ok()?.to_be_bytes().map(usize::from);
        Some(self.bytes[usize::from(self.pages[high])][low]).filter(|byte| *byte != 0)
    }

    /// How many characters of `text`, from its start, the charset has.
    pub fn representable_prefix(&self, text: &str) -> usize {
        text.chars().take_while(|character| self.byte(*character).is_some()).count()
    }

    /// `text` in the charset; `None` when it lacks a character.
    pub fn bytes(&self, text: &str) -> Option<Vec<u8>> {
        if text.is_ascii() {
            return Some(text.as_bytes().to_vec());
        }
        let mut bytes = Vec::with_capacity(text.len());
        for character in text.chars() {
            bytes.push(self.byte(character)?);
        }
        Some(bytes)
    }

    /// How many of `bytes`, from their start, are characters.
    pub fn valid_prefix(&self, bytes: &[u8]) -> usize {
        bytes.iter().take_while(|byte| byte.is_ascii() || self.characters[usize::from(**byte & 0x7f)] != 0).count()
    }

    /// The text of `bytes`; `None` when one of them is no character.
    pub fn text(&self, bytes: &[u8]) -> Option<String> {
        let mut text = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            if byte.is_ascii() {
                text.push(char::from(*byte));
                continue;
            }
            match self.characters[usize::from(*byte & 0x7f)] {
                0 => return None,
                code => text.push(char::from_u32(u32::from(code))?),
            }
        }
        Some(text)
    }
}

// ---- UTF-16 and UTF-32 ----

/// `text` in units of `width` bytes: 1 for UTF-8, 2 for UTF-16, 4 for UTF-32.
pub fn utf_bytes(text: &str, width: usize, big: bool) -> Vec<u8> {
    match width {
        1 => text.as_bytes().to_vec(),
        2 if text.is_ascii() => {
            let mut out = vec![0; text.len() * 2];
            for (to, byte) in out.as_chunks_mut::<2>().0.iter_mut().zip(text.bytes()) {
                *to = if big { [0, byte] } else { [byte, 0] };
            }
            out
        }
        2 => {
            let mut out = Vec::with_capacity(text.len() * 2);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&if big { unit.to_be_bytes() } else { unit.to_le_bytes() });
            }
            out
        }
        _ => {
            let mut out = Vec::with_capacity(text.len() * 4);
            for character in text.chars() {
                let unit = u32::from(character);
                out.extend_from_slice(&if big { unit.to_be_bytes() } else { unit.to_le_bytes() });
            }
            out
        }
    }
}

/// The text of the whole of `bytes`.
pub fn utf_text(bytes: &[u8], width: usize, big: bool) -> Option<String> {
    if width == 2 {
        let (units, []) = bytes.as_chunks::<2>() else { return None };
        let units = units.iter().map(|unit| if big { u16::from_be_bytes(*unit) } else { u16::from_le_bytes(*unit) });
        if units.clone().fold(0, |all, unit| all | unit) < 0x80 {
            return String::from_utf8(units.map(|unit| unit as u8).collect()).ok();
        }
        let mut text = String::with_capacity(bytes.len());
        for character in char::decode_utf16(units) {
            text.push(character.ok()?);
        }
        return Some(text);
    }
    let (text, prefix) = utf_prefix(bytes, width, big);
    (prefix == bytes.len()).then_some(text)
}

/// The text before the first malformed character, and the offset of the byte that character begins at.
pub fn utf_prefix(bytes: &[u8], width: usize, big: bool) -> (String, usize) {
    if width == 1 {
        let prefix = std::str::from_utf8(bytes).map_or_else(|error| error.valid_up_to(), |text| text.len());
        return (String::from_utf8_lossy(&bytes[..prefix]).into_owned(), prefix);
    }
    let unit = |offset: usize| -> Option<u32> {
        let unit = bytes.get(offset..offset + width)?;
        let joined = |value, byte: &u8| value << 8 | u32::from(*byte);
        Some(if big { unit.iter().fold(0, joined) } else { unit.iter().rev().fold(0, joined) })
    };
    let mut text = String::new();
    let mut offset = 0;
    while let Some(mut scalar) = unit(offset) {
        let mut length = width;
        if width == 2 && (0xd800..=0xdbff).contains(&scalar) {
            let Some(low) = unit(offset + 2).filter(|low| (0xdc00..=0xdfff).contains(low)) else { break };
            scalar = 0x10000 + ((scalar - 0xd800) << 10) + low - 0xdc00;
            length = 4;
        }
        let Some(character) = char::from_u32(scalar) else { break };
        text.push(character);
        offset += length;
    }
    (text, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small generator, so a failure repeats.
    struct Bytes(u64);
    impl Bytes {
        fn next(&mut self) -> u8 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as u8
        }
        fn take(&mut self, count: usize) -> Vec<u8> { (0..count).map(|_| self.next()).collect() }
    }

    /// A decoder and its fault agree, and the padding is the only difference between the two forms.
    fn base(base: &Base, text: &str, padded: bool) -> Result<Vec<u8>, i64> {
        let (bytes, fault) = (base.bytes(text, padded), base.fault(text, padded));
        assert_eq!(bytes.is_some(), fault == -1, "{text:?} {padded}: {fault}");
        bytes.ok_or(fault)
    }

    fn base85(base: &Base85, text: &str) -> Result<Vec<u8>, i64> {
        let (bytes, fault) = (base.bytes(text), base.fault(text));
        assert_eq!(bytes.is_some(), fault == -1, "{text:?}: {fault}");
        bytes.ok_or(fault)
    }

    #[test]
    fn rfc_4648_vectors() {
        for (input, b64, b32) in [
            ("", "", ""),
            ("f", "Zg==", "MY======"),
            ("fo", "Zm8=", "MZXQ===="),
            ("foo", "Zm9v", "MZXW6==="),
            ("foob", "Zm9vYg==", "MZXW6YQ="),
            ("fooba", "Zm9vYmE=", "MZXW6YTB"),
            ("foobar", "Zm9vYmFy", "MZXW6YTBOI======"),
        ] {
            for (alphabet, text) in [(&BASE64, b64), (&BASE64_URL, b64), (&BASE32, b32)] {
                let bare = text.trim_end_matches('=');
                assert_eq!(alphabet.text(input.as_bytes(), true), text);
                assert_eq!(alphabet.text(input.as_bytes(), false), bare);
                assert_eq!(base(alphabet, text, true).unwrap(), input.as_bytes());
                assert_eq!(base(alphabet, bare, false).unwrap(), input.as_bytes());
                if bare != text {
                    assert!(base(alphabet, bare, true).is_err());
                    assert_eq!(base(alphabet, text, false), Err(bare.len() as i64));
                }
            }
        }
        for (alphabet, text) in [(&BASE64, "+/8="), (&BASE64_URL, "-_8=")] {
            assert_eq!(alphabet.text(&[251, 255], true), text);
            assert_eq!(base(alphabet, text, true).unwrap(), [251, 255]);
        }
    }

    #[test]
    fn base_faults_are_the_first_in_order() {
        for (alphabet, other) in [(&BASE64, "-_8="), (&BASE64_URL, "+/8=")] {
            assert_eq!(base(alphabet, other, true), Err(0));
            for (text, offset) in [
                ("Zm!v", 2),
                ("Zm é", 2),
                ("Zm9vé", 4),
                ("Zm9v😀", 4),
                ("Z=g=", 2),
                ("=AAA", 1),
                ("====", 0),
                ("Z===", 1),
                ("Zg======", 2),
                ("Zh==", 1),
                ("Zm9=", 2),
                ("Zh=", 3),
                ("Zh==!", 4),
                ("Z", 1),
                ("Zg", 2),
                ("Zm8", 3),
                ("Zg==\n", 4),
            ] {
                assert_eq!(base(alphabet, text, true), Err(offset), "{text}");
            }
            for (text, offset) in [("Z", 1), ("Zh", 1), ("Zm9", 2), ("Zg=", 2), ("Zm9vZ", 5), ("Zé", 1)] {
                assert_eq!(base(alphabet, text, false), Err(offset), "{text}");
            }
        }
        for (text, offset) in [
            ("M!======", 1),
            ("MYé=====", 2),
            ("MY😀=====", 2),
            ("My======", 1),
            ("M=Y=====", 2),
            ("=AAAAAAA", 1),
            ("========", 0),
            ("M=======", 1),
            ("MY==============", 2),
            ("MZ======", 1),
            ("MZXR====", 3),
            ("MZXW7===", 4),
            ("MZXW6YR=", 6),
            ("MZ=====", 7),
            ("MZ======!", 8),
        ] {
            assert_eq!(base(&BASE32, text, true), Err(offset), "{text}");
        }
        for size in 1..8 {
            let text = "A".repeat(size);
            assert_eq!(base(&BASE32, &text, true), Err(size as i64));
            assert_eq!(base(&BASE32, &text, false).is_ok(), [2, 4, 5, 7].contains(&size));
        }
    }

    /// Every codec gives back what it took, and one changed symbol never makes a decoder and its fault disagree.
    #[test]
    fn random_bytes_round_trip_and_damage_is_found() {
        let mut random = Bytes(1721);
        for size in (0..70).chain([1000, 4099]) {
            let bytes = random.take(size);
            assert_eq!(hex_bytes(&hex_text(&bytes)).unwrap(), bytes);
            assert_eq!(qp_decoded(&qp_encoded(&bytes)).unwrap(), bytes);
            for alphabet in [&ASCII85, &RFC1924] {
                assert_eq!(base85(alphabet, &alphabet.text(&bytes)).unwrap(), bytes);
            }
            for alphabet in [&BASE32, &BASE64, &BASE64_URL] {
                for padded in [true, false] {
                    let text = alphabet.text(&bytes, padded);
                    assert_eq!(base(alphabet, &text, padded).unwrap(), bytes);
                }
            }
            for _ in 0..40 {
                let at = usize::from(random.next()) | usize::from(random.next()) << 8;
                let symbol = [char::from(random.next() & 127), 'z', '=', '~', 'é'][usize::from(random.next()) % 5];
                let damaged = |text: String| {
                    let mut symbols: Vec<char> = text.chars().collect();
                    if !symbols.is_empty() {
                        let at = at % symbols.len();
                        symbols[at] = symbol;
                    }
                    symbols.into_iter().collect::<String>()
                };
                for alphabet in [&ASCII85, &RFC1924] {
                    let _ = base85(alphabet, &damaged(alphabet.text(&bytes)));
                }
                for alphabet in [&BASE32, &BASE64, &BASE64_URL] {
                    for padded in [true, false] {
                        let _ = base(alphabet, &damaged(alphabet.text(&bytes, padded)), padded);
                    }
                }
                let hex = damaged(hex_text(&bytes));
                assert_eq!(hex_bytes(&hex).is_some(), hex_prefix(&hex) == hex.len());
            }
        }
    }

    #[test]
    fn base85_symbols_and_groups() {
        for alphabet in [&ASCII85, &RFC1924] {
            for (value, symbol) in alphabet.symbols.iter().enumerate() {
                let mut digits = [alphabet.symbols[0]; 5];
                digits[4] = *symbol;
                let text = std::str::from_utf8(&digits).unwrap();
                assert_eq!(base85(alphabet, text).unwrap(), (value as u32).to_be_bytes());
                let zeros = alphabet.zeros && value == 0;
                assert_eq!(alphabet.text(&(value as u32).to_be_bytes()), if zeros { "z" } else { text });
            }
            let zero = char::from(alphabet.symbols[0]);
            let high = char::from(alphabet.symbols[84]);
            for (text, offset) in [
                (format!("{zero}"), 1),
                (format!("{zero}é"), 1),
                (format!("{zero}😀"), 1),
                (format!("{high}{high}{high}{high}{high}é"), 4),
                (format!("{high}{high}"), 1),
                (format!("{zero}{high}"), 1),
                (format!("{zero}{zero}{zero}{zero}{zero}😀"), 5),
                (format!("{zero}{high}é"), 2),
                (format!("{zero}{zero}{zero}{zero}{zero}{zero}"), 6),
                (format!("{zero}{zero}{zero}{zero}{zero}{high}{high}"), 6),
            ] {
                assert_eq!(base85(alphabet, &text), Err(offset), "{text}");
            }
        }
        assert_eq!(base85(&ASCII85, "z").unwrap(), [0; 4]);
        for (text, offset) in [("y", 0), ("!z", 1), ("z!", 2), ("zz!!😀", 4), ("z!!z", 3), ("zz!", 3), ("z!u", 2)] {
            assert_eq!(base85(&ASCII85, text), Err(offset), "{text}");
        }
        for text in ["z", "y"] {
            assert_eq!(base85(&RFC1924, text), Err(1));
            assert!(base85(&RFC1924, &format!("0000{text}")).is_ok());
        }
    }

    #[test]
    fn hexadecimal_takes_either_case() {
        assert_eq!(hex_text(&[0, 171, 255]), "00abff");
        assert_eq!(hex_bytes("00ABff").unwrap(), [0, 171, 255]);
        for text in ["0", "0x", "0é", "g0", "0G", "@0", "`0", "00 "] {
            assert_eq!(hex_bytes(text), None, "{text}");
        }
        assert_eq!((hex_prefix("12xz"), hex_prefix("1é"), hex_prefix("abc")), (2, 1, 3));
    }

    #[test]
    fn quoted_printable_lines_and_faults() {
        for size in [75, 76] {
            let line = "a".repeat(size);
            for text in [line.clone(), line + "\r\n"] {
                assert_eq!(qp_encoded(text.as_bytes()), text.as_bytes());
            }
        }
        let a = |count| "a".repeat(count);
        for (input, expected) in [
            (a(77), a(75) + "=\r\naa"),
            (a(73) + "=", a(73) + "=3D"),
            (a(73) + "=b", a(73) + "=\r\n=3Db"),
            (a(74) + "=", a(74) + "=\r\n=3D"),
            (a(75) + "=", a(75) + "=\r\n=3D"),
            (a(74) + "  b", a(74) + " =\r\n b"),
            ("a b\tc".into(), "a b=09c".into()),
            ("a  ".into(), "a =20".into()),
            ("a \t".into(), "a =09".into()),
            ("a  \r\n".into(), "a =20\r\n".into()),
            ("a\t\r\n".into(), "a=09\r\n".into()),
            ("\r\na\r\n\r\nb".into(), "\r\na\r\n\r\nb".into()),
            ("a\nb\rc".into(), "a=0Ab=0Dc".into()),
            ("\r\r\n\n".into(), "=0D\r\n=0A".into()),
        ] {
            assert_eq!(qp_encoded(input.as_bytes()), expected.as_bytes());
            assert_eq!(qp_decoded(expected.as_bytes()).unwrap(), input.as_bytes());
        }
        for byte in 0..=255 {
            let expected = match byte {
                33..=60 | 62..=126 => char::from(byte).to_string(),
                _ => format!("={byte:02X}"),
            };
            assert_eq!(qp_encoded(&[byte]), expected.as_bytes());
        }
        for (text, expected) in [("=ff", vec![255]), ("a=\r\nb", b"ab".to_vec()), ("a\tb", b"a\tb".to_vec())] {
            assert_eq!(qp_decoded(text.as_bytes()).unwrap(), expected);
        }
        for (text, offset) in [
            ("a=Q0".to_owned(), 1),
            ("a=".into(), 1),
            ("a=0".into(), 1),
            ("a\r".into(), 1),
            ("a\n".into(), 1),
            ("a ".into(), 1),
            ("a  ".into(), 2),
            ("a\t".into(), 1),
            ("a \r\n".into(), 1),
            ("é".into(), 0),
            (a(77), 76),
            (a(74) + "=FF", 76),
            (a(75) + "=Q0", 75),
            (a(76) + "=\r\n", 76),
            (a(76) + "=41", 76),
        ] {
            assert_eq!(qp_decoded(text.as_bytes()), Err(offset), "{text:?}");
        }
    }

    #[test]
    fn ascii_and_latin1() {
        assert_eq!(narrow_bytes("café", 0xff).unwrap(), b"caf\xe9");
        assert_eq!((narrow_bytes("café", 0x7f), narrow_prefix("café", 0x7f)), (None, 3));
        assert_eq!((narrow_bytes("a€", 0xff), narrow_prefix("a€", 0xff)), (None, 1));
        assert_eq!(narrow_bytes("plain", 0x7f).unwrap(), b"plain");
        let every: Vec<u8> = (0..=255).collect();
        assert_eq!(narrow_bytes(&latin1_text(&every), 0xff).unwrap(), every);
        // Valid UTF-8 past ASCII is still one character for a byte.
        assert_eq!(latin1_text("é".as_bytes()), "Ã©");
        assert_eq!(latin1_text(b"plain"), "plain");
    }

    #[test]
    fn wide_units_match_the_standard_encoders() {
        for text in ["", "abc", "é", "дом", "€", "😀", "a😀é€\u{10ffff}z", "\u{7f}\u{80}\u{7ff}\u{800}\u{ffff}\u{10000}"] {
            for big in [false, true] {
                let utf16: Vec<u8> =
                    text.encode_utf16().flat_map(|unit| if big { unit.to_be_bytes() } else { unit.to_le_bytes() }).collect();
                assert_eq!(utf_bytes(text, 2, big), utf16, "{text:?}");
                for width in [1, 2, 4] {
                    let bytes = utf_bytes(text, width, big);
                    assert_eq!(utf_text(&bytes, width, big).unwrap(), text);
                    assert_eq!(utf_prefix(&bytes, width, big), (text.to_owned(), bytes.len()));
                }
            }
        }
    }

    #[test]
    fn a_malformed_character_ends_the_prefix() {
        let refused = |bytes: &[u8], width, big, text: &str, offset| {
            assert_eq!(utf_prefix(bytes, width, big), (text.to_owned(), offset), "{bytes:?}");
            assert_eq!(utf_text(bytes, width, big), None, "{bytes:?}");
        };
        for bad in [&[0xff, b'B'][..], &[0xc0, 0x80], &[0xe0, 0x80, 0x80], &[0xed, 0xa0, 0x80], &[0xf4, 0x90, 0x80, 0x80], &[0xf0, 0x90]] {
            refused(&[b"A", bad].concat(), 1, true, "A", 1);
        }
        for big in [false, true] {
            for width in [2, 4] {
                let bytes = utf_bytes("A🙂", width, big);
                for removed in 1..width {
                    refused(&bytes[..bytes.len() - removed], width, big, "A", width);
                }
                refused(&[utf_bytes("A", width, big), vec![0]].concat(), width, big, "A", width);
            }
            let pair = |unit: u16| if big { unit.to_be_bytes() } else { unit.to_le_bytes() };
            for units in [&[0xd800][..], &[0xdc00], &[0xd800, 65]] {
                let units: Vec<u8> = units.iter().flat_map(|unit| pair(*unit)).collect();
                refused(&[utf_bytes("A", 2, big), units].concat(), 2, big, "A", 2);
            }
            for scalar in [0xd800u32, 0xdc00, 0x110000, 0xffff_ffff] {
                let unit = if big { scalar.to_be_bytes() } else { scalar.to_le_bytes() };
                refused(&[&utf_bytes("A", 4, big)[..], &unit, &utf_bytes("B", 4, big)].concat(), 4, big, "A", 4);
            }
        }
    }
}
