//! Exact numeric parsing and small text work at the native boundary.
use crate::host::*;
use num_bigint::BigInt;
use okkama_runtime_core::data;
use okkama_runtime_core::native::{http, layout, percent, unicode, uuid};
use okkama_runtime_abi::{Native, NativeFailure};

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        NumberTextIntParse
            | NumberTextIntParseValid
            | UnicodeCharacterCharacterName
            | UnicodeCharacterCharacterCategory
            | UnicodeCharacterCharacterCombiningClass
            | UnicodeCharacterCharacterNumber
            | UnicodeCharacterDisplayColumns
            | UnicodeCharacterDisplayStart
            | UnicodeCharacterDisplayPieces
            | UnicodeNormalizationNormalizedText
            | HtmlHtmlEscaped
            | HttpFieldFault
            | LayoutIndented
            | LayoutDedented
            | LayoutWrapped
            | LayoutShortened
            | PercentPercentEncoded
            | PercentPercentNormalized
            | PercentPercentText
            | PercentPercentBytes
            | PercentPercentFault
            | UuidUuidFault
            | UuidUuidText
            | UuidUuidFields
            | UuidUuidNamed
            | UuidUuidBytes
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
    /// A failure of `runtime/percent`; `percent_fault` says where it is.
    fn percent_failure(&mut self, native: Native) -> Result<Outcome, Error> {
        let payload = self.native_failure_new(NativeFailure {
            domain: "core.percent".into(),
            code: "invalid_input".into(),
            operation: native.symbol().into(),
            message: "not percent-encoded as it should be".into(),
        })?;
        self.failure_new(FailureKind::Native(payload)).map(Outcome::Failure)
    }
    /// A number of `runtime/uuid`; `uuid` has checked its range.
    fn uuid_part(&self, native: Native, value: Slot) -> Result<u64, Error> {
        self.int64(value)?.and_then(|part| part.try_into().ok()).ok_or_else(|| failed(native))
    }
    fn percent_component(&self, value: Slot) -> Result<Option<percent::Component>, Error> {
        Ok(percent::Component::new(self.int64(value)?.unwrap_or(-1)))
    }
    pub(crate) fn native_text(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        use Native::*;
        match native {
            // A char is its code point.
            UnicodeCharacterCharacterName => self.allocate_text(unicode::name(args[0].bits as u32)).map(Outcome::Value),
            UnicodeCharacterCharacterCategory => Ok(Outcome::Value(Slot::small(unicode::category(args[0].bits as u32)))),
            UnicodeCharacterCharacterCombiningClass => {
                Ok(Outcome::Value(Slot::small(data::combining_class(args[0].bits as u32).into())))
            }
            UnicodeCharacterCharacterNumber => {
                let parts = unicode::number(args[0].bits as u32).map_or(Vec::new(), |(over, under)| vec![Slot::small(over), Slot::small(under)]);
                self.allocate_array(parts).map(Outcome::Value)
            }
            UnicodeNormalizationNormalizedText => match unicode::normalized(self.text(args[0])?, args[1].bits != 0, args[2].bits != 0) {
                Some(text) => self.allocate_text(text).map(Outcome::Value),
                None => Ok(Outcome::Value(args[0])),
            },
            UnicodeCharacterDisplayColumns => {
                let columns = okkama_runtime_core::native::display_columns(self.text(args[0])?);
                Ok(Outcome::Value(Slot::small(columns)))
            }
            UnicodeCharacterDisplayStart => {
                let columns = self.int64(args[1])?.unwrap_or(i64::MAX);
                let start = okkama_runtime_core::native::display_start(self.text(args[0])?, columns).to_owned();
                self.allocate_text(start).map(Outcome::Value)
            }
            UnicodeCharacterDisplayPieces => {
                let columns = self.int64(args[1])?.unwrap_or(i64::MAX);
                let pieces = okkama_runtime_core::native::display_pieces(self.text(args[0])?, columns);
                let pieces: Vec<String> = pieces.into_iter().map(str::to_owned).collect();
                let pieces = pieces.into_iter().map(|piece| self.allocate_text(piece)).collect::<Result<Vec<_>, _>>()?;
                self.allocate_array(pieces).map(Outcome::Value)
            }
            HtmlHtmlEscaped => {
                let text = html_escaped(self.text(args[0])?, args[1].bits != 0).unwrap_or_default();
                self.allocate_text(text).map(Outcome::Value)
            }
            HttpFieldFault => {
                let fault = http::field_fault(self.text(args[0])?, self.text(args[1])?);
                Ok(Outcome::Value(Slot::small(fault.into())))
            }
            LayoutIndented => {
                let text = layout::indented(self.text(args[0])?, self.text(args[1])?);
                self.allocate_text(text).map(Outcome::Value)
            }
            LayoutDedented => {
                let text = layout::dedented(self.text(args[0])?);
                self.allocate_text(text).map(Outcome::Value)
            }
            LayoutWrapped => {
                let width = self.int64(args[1])?.unwrap_or(i64::MAX);
                let text = layout::wrapped(self.text(args[0])?, width);
                self.allocate_text(text).map(Outcome::Value)
            }
            LayoutShortened => {
                let width = self.int64(args[1])?.unwrap_or(i64::MAX);
                let text = layout::shortened(self.text(args[0])?, width, self.text(args[2])?);
                self.allocate_text(text).map(Outcome::Value)
            }
            UuidUuidFault => {
                let fault = uuid::fault(self.text(args[0])?).map_or(-1, |at| at as i64);
                Ok(Outcome::Value(Slot::small(fault)))
            }
            UuidUuidText => {
                let bytes = self.byte_slice(args[0])?.as_ref().try_into().map_err(|_| failed(native))?;
                let text = uuid::text(bytes, self.uuid_part(native, args[1])? as u8);
                self.allocate_text(text).map(Outcome::Value)
            }
            UuidUuidFields => {
                let (high, middle) = (self.uuid_part(native, args[0])?, self.uuid_part(native, args[1])?);
                let (low, version) = (self.uuid_part(native, args[2])?, self.uuid_part(native, args[3])?);
                self.allocate_text(uuid::fields(high, middle, low, version as u8)).map(Outcome::Value)
            }
            UuidUuidNamed => {
                let namespace = uuid::bytes(self.text(args[0])?).ok_or_else(|| failed(native))?;
                let version = self.uuid_part(native, args[2])? as u8;
                let text = uuid::named(namespace, self.text(args[1])?, version);
                self.allocate_text(text).map(Outcome::Value)
            }
            UuidUuidBytes => {
                let bytes = uuid::bytes(self.text(args[0])?).ok_or_else(|| failed(native))?;
                self.allocate_bytes(&bytes).map(Outcome::Value)
            }
            PercentPercentEncoded => {
                let component = self.percent_component(args[1])?.ok_or_else(|| failed(native))?;
                match percent::encoded(self.text(args[0])?, component) {
                    Some(text) => self.allocate_text(text).map(Outcome::Value),
                    None => Ok(Outcome::Value(args[0])),
                }
            }
            PercentPercentNormalized => {
                let component = self.percent_component(args[1])?.ok_or_else(|| failed(native))?;
                match percent::normalized(self.text(args[0])?, component) {
                    Ok(Some(text)) => self.allocate_text(text).map(Outcome::Value),
                    Ok(None) => Ok(Outcome::Value(args[0])),
                    Err(_) => self.percent_failure(native),
                }
            }
            PercentPercentText => match percent::decoded_text(self.text(args[0])?, args[1].bits != 0) {
                Ok(Some(text)) => self.allocate_text(text).map(Outcome::Value),
                Ok(None) => Ok(Outcome::Value(args[0])),
                Err(_) => self.percent_failure(native),
            },
            PercentPercentBytes => {
                let text = self.text(args[0])?;
                match percent::decoded(text, false).map(|read| read.unwrap_or_else(|| text.as_bytes().to_vec())) {
                    Ok(bytes) => self.native_byte_array(bytes).map(Outcome::Value),
                    Err(_) => self.percent_failure(native),
                }
            }
            PercentPercentFault => {
                let text = self.text(args[0])?;
                let fault = match self.percent_component(args[1])? {
                    Some(component) => percent::normalized(text, component).err(),
                    None => percent::decoded_text(text, false).err(),
                };
                let parts = fault.map_or(Vec::new(), |fault| {
                    let (offset, reason) = fault.parts();
                    vec![Slot::small(offset as i64), Slot::small(reason)]
                });
                self.allocate_array(parts).map(Outcome::Value)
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
/// What stands for a byte in HTML, by the byte; "" for one that stands for itself.
static HTML_REFERENCES: [&str; 256] = {
    let mut references = [""; 256];
    references[b'&' as usize] = "&amp;";
    references[b'<' as usize] = "&lt;";
    references[b'>' as usize] = "&gt;";
    references[b'"' as usize] = "&quot;";
    references[b'\'' as usize] = "&#39;";
    references
};

/// `text` with the characters that mean something in HTML as references; `None` when it has none.
fn html_escaped(text: &str, quotes: bool) -> Option<String> {
    const CHUNK: usize = 32;
    let marked = |byte: u8| {
        (byte == b'&') | (byte == b'<') | (byte == b'>') | (quotes & ((byte == b'"') | (byte == b'\'')))
    };
    let mut escaped = String::new();
    let mut copied = 0;
    // A whole chunk is asked first: the compiler makes that one a few vector instructions.
    for (at, chunk) in text.as_bytes().chunks(CHUNK).enumerate() {
        if !chunk.iter().fold(false, |any, &byte| any | marked(byte)) {
            continue;
        }
        for (index, &byte) in chunk.iter().enumerate() {
            let reference = HTML_REFERENCES[usize::from(byte)];
            if reference.is_empty() || !marked(byte) {
                continue;
            }
            if escaped.is_empty() {
                escaped.reserve(text.len() + text.len() / 2 + 8);
            }
            let place = at * CHUNK + index;
            escaped.push_str(&text[copied..place]);
            escaped.push_str(reference);
            copied = place + 1;
        }
    }
    if copied == 0 {
        return None;
    }
    escaped.push_str(&text[copied..]);
    Some(escaped)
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
