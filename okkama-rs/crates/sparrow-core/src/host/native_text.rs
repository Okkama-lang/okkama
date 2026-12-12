//! Pure codecs and exact numeric parsing at the independent native boundary.
use crate::host::*;
use num_bigint::BigInt;
use okkama_runtime_abi::{Native, NativeFailure};

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        HexEncode
            | HexDecode
            | HexValidPrefix
            // `utf8_encode` is the core's own (`natives::supported`).
            | Utf8Decode
            | Utf8ValidPrefix
            | Utf16Encode
            | Utf16Decode
            | Utf16ValidPrefix
            | Utf32Encode
            | Utf32Decode
            | Utf32ValidPrefix
            | AsciiRepresentablePrefix
            | AsciiEncode
            | AsciiValidPrefix
            | AsciiDecode
            | Latin1RepresentablePrefix
            | Latin1Encode
            | Latin1Decode
            | NumberTextIntParse
            | NumberTextIntParseValid
            // Every log line's (#1180), written in runtime-core and called here directly.
            | UnicodeCharacterDisplayInvalidIndex
            | TimeZoneRfc3339Text
    )
}
fn failed(native: Native) -> Error {
    Error(format!("Native invocation \"{}\" failed", native.symbol()))
}
impl Heap {
    /// The bytes of a byte array (one copy; the array is packed in the core heap).
    pub(crate) fn native_bytes(&self, value: Slot) -> Result<Vec<u8>, Error> {
        Ok(self.byte_slice(value)?.to_vec())
    }
    pub(crate) fn native_byte_array(&mut self, bytes: Vec<u8>) -> Result<Slot, Error> {
        self.allocate_bytes(&bytes)
    }
    pub(crate) fn native_text(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        use Native::*;
        match native {
            HexEncode => {
                const DIGITS: &[u8; 16] = b"0123456789abcdef";
                let bytes = self.native_bytes(args[0])?;
                let mut text = String::with_capacity(bytes.len().saturating_mul(2));
                for byte in bytes {
                    text.push(DIGITS[(byte >> 4) as usize] as char);
                    text.push(DIGITS[(byte & 15) as usize] as char);
                }
                return self.allocate_text(text).map(Outcome::Value);
            }
            UnicodeCharacterDisplayInvalidIndex => {
                let index = okkama_runtime_core::native::display_invalid_index(self.text(args[0])?);
                return Ok(Outcome::Value(Slot::small(index)));
            }
            TimeZoneRfc3339Text => {
                let rat = |slot: Slot| match self.core().payload::<crate::ops::Rational>(slot.bits) {
                    Some(rational) => Ok(&rational.0),
                    None => Err(Error("expected a rat".into())),
                };
                let text = okkama_runtime_core::native::rfc3339_text(rat(args[0])?, rat(args[1])?).unwrap_or_default();
                return self.allocate_text(text).map(Outcome::Value);
            }
            HexValidPrefix => {
                return Ok(Outcome::Value(Slot::small(
                    self.text(args[0])?
                        .chars()
                        .take_while(|c| c.is_ascii_hexdigit())
                        .count() as i64,
                )));
            }
            HexDecode => {
                let text = self.text(args[0])?;
                if text.len() & 1 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(failed(native));
                }
                let bytes = text
                    .as_bytes()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| {
                        ((p[0] as char).to_digit(16).unwrap() * 16
                            + (p[1] as char).to_digit(16).unwrap()) as u8
                    })
                    .collect();
                return self.native_byte_array(bytes).map(Outcome::Value);
            }
            NumberTextIntParse | NumberTextIntParseValid => {
                let parsed = self
                    .int64(args[1])?
                    .and_then(|radix| int_parse(self.text(args[0]).ok()?, radix));
                if native == NumberTextIntParseValid {
                    return Ok(Outcome::Value(Slot::boolean(parsed.is_some())));
                }
                return self
                    .allocate(parsed.ok_or_else(|| failed(native))?)
                    .map(Outcome::Value);
            }
            AsciiRepresentablePrefix | Latin1RepresentablePrefix => {
                let max = if native == AsciiRepresentablePrefix {
                    0x7f
                } else {
                    0xff
                };
                return Ok(Outcome::Value(Slot::small(
                    self.text(args[0])?
                        .chars()
                        .take_while(|c| *c as u32 <= max)
                        .count() as i64,
                )));
            }
            AsciiEncode | Latin1Encode => {
                let bytes = self
                    .text(args[0])?
                    .chars()
                    .map(|c| c as u32 as u8)
                    .collect();
                return self.native_byte_array(bytes).map(Outcome::Value);
            }
            AsciiDecode | Latin1Decode => {
                let text = self
                    .native_bytes(args[0])?
                    .into_iter()
                    .map(char::from)
                    .collect();
                return self.allocate_text(text).map(Outcome::Value);
            }
            AsciiValidPrefix => {
                return Ok(Outcome::Value(Slot::small(
                    self.native_bytes(args[0])?
                        .iter()
                        .take_while(|b| **b < 0x80)
                        .count() as i64,
                )));
            }
            _ => {}
        }
        let width = match native {
            Utf8Decode | Utf8ValidPrefix => 1,
            Utf16Encode | Utf16Decode | Utf16ValidPrefix => 2,
            Utf32Encode | Utf32Decode | Utf32ValidPrefix => 4,
            _ => return Err(Error("invalid text provider".into())),
        };
        let big = if width == 1 {
            true
        } else {
            match self.text(args[1])? {
                "big" => true,
                "little" => false,
                _ => return Err(failed(native)),
            }
        };
        if matches!(native, Utf16Encode | Utf32Encode) {
            let bytes = encode(self.text(args[0])?, width, big);
            return self.native_byte_array(bytes).map(Outcome::Value);
        }
        let bytes = self.native_bytes(args[0])?;
        if matches!(
            native,
            Utf8ValidPrefix | Utf16ValidPrefix | Utf32ValidPrefix
        ) {
            let prefix = scan_prefix(&bytes, width, big, None);
            return Ok(Outcome::Value(Slot::small(prefix as i64)));
        }
        let (text, prefix) = decode_prefix(&bytes, width, big);
        if prefix != bytes.len() {
            let encoding = match (width, big) {
                (1, _) => "UTF-8",
                (2, true) => "UTF-16BE",
                (2, false) => "UTF-16LE",
                (4, true) => "UTF-32BE",
                _ => "UTF-32LE",
            };
            let payload = self.native_failure_new(NativeFailure {
                domain: "core.utf".into(),
                code: "invalid_data".into(),
                operation: native.symbol().into(),
                message: format!("Bytes are not valid {encoding}"),
            })?;
            return self
                .failure_new(crate::host::FailureKind::Native(payload))
                .map(Outcome::Failure);
        }
        self.allocate_text(text).map(Outcome::Value)
    }
}
fn int_parse(text: &str, radix: i64) -> Option<BigInt> {
    if radix != 0 && !(2..=36).contains(&radix) {
        return None;
    }
    let (negative, unsigned) = text.strip_prefix('-').map_or((false, text), |s| (true, s));
    let (base, digits) = if radix == 0 {
        match unsigned.get(..2) {
            Some("0b" | "0B") => (2, &unsigned[2..]),
            Some("0o" | "0O") => (8, &unsigned[2..]),
            Some("0x" | "0X") => (16, &unsigned[2..]),
            _ => (10, unsigned),
        }
    } else {
        (radix as u32, unsigned)
    };
    if digits.is_empty()
        || !digits
            .bytes()
            .all(|b| (b as char).to_digit(36).is_some_and(|d| d < base))
    {
        return None;
    }
    let value = BigInt::parse_bytes(digits.as_bytes(), base)?;
    Some(if negative { -value } else { value })
}

pub(crate) fn encode(text: &str, width: usize, big: bool) -> Vec<u8> {
    if width == 1 {
        return text.as_bytes().to_vec();
    }
    let mut out = Vec::new();
    if width == 2 {
        for unit in text.encode_utf16() {
            out.extend(if big {
                unit.to_be_bytes()
            } else {
                unit.to_le_bytes()
            });
        }
    } else {
        for value in text.chars() {
            let unit = value as u32;
            out.extend(if big {
                unit.to_be_bytes()
            } else {
                unit.to_le_bytes()
            });
        }
    }
    out
}

/// Return the first malformed scalar's starting BYTE offset, never replacement text.
pub(crate) fn decode_prefix(bytes: &[u8], width: usize, big: bool) -> (String, usize) {
    let mut text = String::new();
    let prefix = scan_prefix(bytes, width, big, Some(&mut text));
    (text, prefix)
}

// The borrowed sink is optional so validation shares scalar rules without text allocation (#459).
fn scan_prefix(bytes: &[u8], width: usize, big: bool, mut text: Option<&mut String>) -> usize {
    if width == 1 {
        let prefix =
            std::str::from_utf8(bytes).map_or_else(|error| error.valid_up_to(), |_| bytes.len());
        if let Some(text) = text {
            text.push_str(std::str::from_utf8(&bytes[..prefix]).expect("validated UTF-8 prefix"));
        }
        return prefix;
    }
    let unit = |offset: usize| -> Option<u32> {
        let data = bytes.get(offset..offset.checked_add(width)?)?;
        let mut value = 0u32;
        for index in 0..width {
            value = (value << 8) | u32::from(data[if big { index } else { width - 1 - index }]);
        }
        Some(value)
    };
    let mut offset = 0;
    while let Some(mut scalar) = unit(offset) {
        let mut length = width;
        if width == 2 && (0xd800..=0xdbff).contains(&scalar) {
            let Some(low) = unit(offset + 2).filter(|low| (0xdc00..=0xdfff).contains(low)) else {
                break;
            };
            scalar = 0x10000 + ((scalar - 0xd800) << 10) + low - 0xdc00;
            length = 4;
        }
        let Some(value) = char::from_u32(scalar) else {
            break;
        };
        if let Some(text) = text.as_mut() {
            text.push(value);
        }
        offset += length;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTF-16/32 output for ASCII, 2- and 3-byte (BMP) and 4-byte (surrogate
    /// pair) scalars, both byte orders, matches the standard encoders.
    #[test]
    fn utf16_and_utf32_match_the_standard_encoders() {
        for text in ["", "abc", "é", "дом", "€", "😀", "a😀é€\u{10ffff}z", "\u{7f}\u{80}\u{7ff}\u{800}\u{ffff}\u{10000}"] {
            for big in [false, true] {
                let utf16: Vec<u8> = text
                    .encode_utf16()
                    .flat_map(|unit| if big { unit.to_be_bytes() } else { unit.to_le_bytes() })
                    .collect();
                let utf32: Vec<u8> = text
                    .chars()
                    .flat_map(|c| if big { (c as u32).to_be_bytes() } else { (c as u32).to_le_bytes() })
                    .collect();
                assert_eq!(encode(text, 2, big), utf16, "{text:?}");
                assert_eq!(encode(text, 4, big), utf32, "{text:?}");
            }
        }
    }

    #[test]
    fn validity_459_utf_natives() {
        let program = okkama_sparrow::Program::default();
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        with_host(&mut runtime, false, |heap| {
            for (width, valid, decode) in [
                (1, Native::Utf8ValidPrefix, Native::Utf8Decode),
                (2, Native::Utf16ValidPrefix, Native::Utf16Decode),
                (4, Native::Utf32ValidPrefix, Native::Utf32Decode),
            ] {
                for big in [false, true] {
                    let bytes = encode("Aé🙂", width, big);
                    let input = heap.native_byte_array(bytes.clone()).unwrap();
                    let order = heap
                        .allocate_text(if big { "big" } else { "little" }.into())
                        .unwrap();
                    let args = [input, order];
                    let Outcome::Value(prefix) = heap.native_text(valid, &args).unwrap() else {
                        panic!("valid prefix failed");
                    };
                    assert_eq!(heap.int64(prefix).unwrap(), Some(bytes.len() as i64));
                    let Outcome::Value(text) = heap.native_text(decode, &args).unwrap() else {
                        panic!("decode failed");
                    };
                    assert_eq!(heap.text(text).unwrap(), "Aé🙂");
                }
            }
        });
    }

    fn validity_459_prefix(bytes: &[u8], width: usize, big: bool, text: &str, prefix: usize) {
        assert_eq!(decode_prefix(bytes, width, big), (text.into(), prefix));
        assert_eq!(scan_prefix(bytes, width, big, None), prefix);
    }

    #[test]
    fn validity_459_utf_prefixes() {
        for width in [1, 2, 4] {
            for big in [false, true] {
                for text in ["", "Aé🙂\u{10ffff}"] {
                    let bytes = encode(text, width, big);
                    validity_459_prefix(&bytes, width, big, text, bytes.len());
                }
                let bytes = encode("A🙂", width, big);
                for removed in 1..if width == 1 { 4 } else { width } {
                    validity_459_prefix(&bytes[..bytes.len() - removed], width, big, "A", width);
                }
            }
        }
        for bad in [
            &[0xff, b'B'][..],
            &[0xc0, 0x80],
            &[0xe0, 0x80, 0x80],
            &[0xed, 0xa0, 0x80],
            &[0xf4, 0x90, 0x80, 0x80],
            &[0xf0, 0x90],
        ] {
            validity_459_prefix(&[b"A", bad].concat(), 1, true, "A", 1);
        }
        for big in [false, true] {
            for units in [&[0xd800u16][..], &[0xdc00], &[0xd800, 65]] {
                let mut bytes = encode("A", 2, big);
                for unit in units {
                    bytes.extend(if big {
                        unit.to_be_bytes()
                    } else {
                        unit.to_le_bytes()
                    });
                }
                validity_459_prefix(&bytes, 2, big, "A", 2);
            }
            for scalar in [0xd800u32, 0xdc00, 0x110000, 0xffffffff] {
                let mut bytes = encode("A", 4, big);
                bytes.extend(if big {
                    scalar.to_be_bytes()
                } else {
                    scalar.to_le_bytes()
                });
                bytes.extend(encode("B", 4, big));
                validity_459_prefix(&bytes, 4, big, "A", 4);
            }
            validity_459_prefix(&[encode("A", 2, big), vec![0]].concat(), 2, big, "A", 2);
        }
    }
}

