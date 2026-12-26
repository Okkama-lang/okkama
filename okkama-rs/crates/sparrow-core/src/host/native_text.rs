//! Exact numeric parsing and small text work at the native boundary.
use crate::host::*;
use num_bigint::BigInt;
use okkama_runtime_abi::Native;

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        NumberTextIntParse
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
            UnicodeCharacterDisplayInvalidIndex => {
                let index = okkama_runtime_core::native::display_invalid_index(self.text(args[0])?);
                Ok(Outcome::Value(Slot::small(index)))
            }
            TimeZoneRfc3339Text => {
                let rat = |slot: Slot| match self.core().payload::<crate::ops::Rational>(slot.bits) {
                    Some(rational) => Ok(&rational.0),
                    None => Err(Error("expected a rat".into())),
                };
                let text = okkama_runtime_core::native::rfc3339_text(rat(args[0])?, rat(args[1])?).unwrap_or_default();
                self.allocate_text(text).map(Outcome::Value)
            }
            NumberTextIntParse | NumberTextIntParseValid => {
                let parsed = self
                    .int64(args[1])?
                    .and_then(|radix| int_parse(self.text(args[0]).ok()?, radix));
                if native == NumberTextIntParseValid {
                    return Ok(Outcome::Value(Slot::boolean(parsed.is_some())));
                }
                self.allocate(parsed.ok_or_else(|| failed(native))?).map(Outcome::Value)
            }
            _ => Err(Error("invalid text provider".into())),
        }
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
