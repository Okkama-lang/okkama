//! `runtime/base32`, `base64`, `base85`, `hex`, `quoted_printable`, `single_byte` and `utf`: the codecs of
//! `okkama_runtime_core::codec` over the heap (#1721).
use crate::host::*;
use okkama_runtime_abi::{Native, NativeFailure};
use okkama_runtime_core::codec;

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        Base32Base32Text
            | Base32Base32Bytes
            | Base32Base32Fault
            | Base64Base64Text
            | Base64Base64Bytes
            | Base64Base64Fault
            | Base85Base85Text
            | Base85Base85Bytes
            | Base85Base85Fault
            | HexEncode
            | HexDecode
            | HexValidPrefix
            | QuotedPrintableEncode
            | QuotedPrintableInvalidOffset
            | QuotedPrintableDecode
            | AsciiRepresentablePrefix
            | AsciiEncode
            | AsciiValidPrefix
            | AsciiDecode
            | Latin1RepresentablePrefix
            | Latin1Encode
            | Latin1Decode
            | TableRepresentablePrefix
            | TableEncode
            | TableValidPrefix
            | TableDecode
            // `utf8_encode` is the core's own (`natives::supported`).
            | Utf8Decode
            | Utf8ValidPrefix
            | UtfUtf8Lenient
            | UtfUtf16Encoded
            | UtfUtf16Text
            | UtfUtf16Prefix
            | UtfUtf32Encoded
            | UtfUtf32Text
            | UtfUtf32Prefix
    )
}

/// What a codec gives back; `None` is an input it refuses.
enum Coded {
    Text(Option<String>),
    Bytes(Option<Vec<u8>>),
    Offset(i64),
}

impl Heap {
    pub(crate) fn native_encoding(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        let (coded, name) = self.coded(native, args)?;
        let value = match coded {
            Coded::Text(Some(text)) => self.allocate_text(text)?,
            Coded::Bytes(Some(bytes)) => self.allocate_bytes(&bytes)?,
            Coded::Offset(offset) => Slot::small(offset),
            Coded::Text(None) => return self.refused(native, format!("Bytes are not valid {name}")),
            Coded::Bytes(None) if matches!(native, Native::AsciiEncode | Native::Latin1Encode | Native::TableEncode) => {
                return self.refused(native, format!("Text has a character that {name} lacks"));
            }
            Coded::Bytes(None) => return self.refused(native, format!("Input is not valid {name}")),
        };
        Ok(Outcome::Value(value))
    }

    /// `invalid_data` of the native's module.
    pub(crate) fn refused(&mut self, native: Native, message: String) -> Result<Outcome, Error> {
        let payload = self.native_failure_new(NativeFailure {
            domain: native.module().replace("runtime/", "core."),
            code: "invalid_data".into(),
            operation: native.symbol().into(),
            message,
        })?;
        self.failure_new(FailureKind::Native(payload)).map(Outcome::Failure)
    }

    fn coded(&self, native: Native, args: &[Slot]) -> Result<(Coded, &'static str), Error> {
        use Coded::{Bytes, Offset, Text};
        use Native::*;
        let flag = |at: usize| args[at].bits != 0;
        let base64 = || if flag(1) { &codec::BASE64_URL } else { &codec::BASE64 };
        let base85 = || if flag(1) { &codec::ASCII85 } else { &codec::RFC1924 };
        let wide = |width: usize| match (width, flag(1)) {
            (2, true) => "UTF-16BE",
            (2, false) => "UTF-16LE",
            (_, true) => "UTF-32BE",
            (_, false) => "UTF-32LE",
        };
        Ok(match native {
            Base32Base32Text => (Text(Some(codec::BASE32.text(&self.byte_slice(args[0])?, flag(1)))), "Base32"),
            Base32Base32Bytes => (Bytes(codec::BASE32.bytes(self.text(args[0])?, flag(1))), "Base32"),
            Base32Base32Fault => (Offset(codec::BASE32.fault(self.text(args[0])?, flag(1))), "Base32"),
            Base64Base64Text => (Text(Some(base64().text(&self.byte_slice(args[0])?, flag(2)))), "Base64"),
            Base64Base64Bytes => (Bytes(base64().bytes(self.text(args[0])?, flag(2))), "Base64"),
            Base64Base64Fault => (Offset(base64().fault(self.text(args[0])?, flag(2))), "Base64"),
            Base85Base85Text => (Text(Some(base85().text(&self.byte_slice(args[0])?))), "Base85"),
            Base85Base85Bytes => (Bytes(base85().bytes(self.text(args[0])?)), "Base85"),
            Base85Base85Fault => (Offset(base85().fault(self.text(args[0])?)), "Base85"),
            HexEncode => (Text(Some(codec::hex_text(&self.byte_slice(args[0])?))), "hex"),
            HexDecode => (Bytes(codec::hex_bytes(self.text(args[0])?)), "hex"),
            HexValidPrefix => (Offset(codec::hex_prefix(self.text(args[0])?) as i64), "hex"),
            QuotedPrintableEncode => (Bytes(Some(codec::qp_encoded(&self.byte_slice(args[0])?))), "quoted-printable"),
            QuotedPrintableDecode => (Bytes(codec::qp_decoded(&self.byte_slice(args[0])?).ok()), "quoted-printable"),
            QuotedPrintableInvalidOffset => {
                let fault = codec::qp_decoded(&self.byte_slice(args[0])?).err();
                (Offset(fault.map_or(-1, |offset| offset as i64)), "quoted-printable")
            }
            AsciiRepresentablePrefix => (Offset(codec::narrow_prefix(self.text(args[0])?, 0x7f) as i64), "ASCII"),
            AsciiEncode => (Bytes(codec::narrow_bytes(self.text(args[0])?, 0x7f)), "ASCII"),
            AsciiValidPrefix => {
                (Offset(self.byte_slice(args[0])?.iter().take_while(|byte| byte.is_ascii()).count() as i64), "ASCII")
            }
            AsciiDecode => {
                let bytes = self.byte_slice(args[0])?;
                (Text(bytes.is_ascii().then(|| codec::latin1_text(&bytes))), "ASCII")
            }
            Latin1RepresentablePrefix => (Offset(codec::narrow_prefix(self.text(args[0])?, 0xff) as i64), "ISO-8859-1"),
            Latin1Encode => (Bytes(codec::narrow_bytes(self.text(args[0])?, 0xff)), "ISO-8859-1"),
            Latin1Decode => (Text(Some(codec::latin1_text(&self.byte_slice(args[0])?))), "ISO-8859-1"),
            TableRepresentablePrefix | TableEncode | TableValidPrefix | TableDecode => {
                let table = codec::charset(self.text(args[0])?).ok_or_else(|| Error("no such charset".into()))?;
                let coded = match native {
                    TableRepresentablePrefix => Offset(table.representable_prefix(self.text(args[1])?) as i64),
                    TableEncode => Bytes(table.bytes(self.text(args[1])?)),
                    TableValidPrefix => Offset(table.valid_prefix(&self.byte_slice(args[1])?) as i64),
                    _ => Text(table.text(&self.byte_slice(args[1])?)),
                };
                (coded, table.name)
            }
            Utf8Decode => (Text(String::from_utf8(self.native_bytes(args[0])?).ok()), "UTF-8"),
            Utf8ValidPrefix => (Offset(codec::utf_prefix(&self.byte_slice(args[0])?, 1, true).1 as i64), "UTF-8"),
            UtfUtf8Lenient => (Text(Some(String::from_utf8_lossy(&self.byte_slice(args[0])?).into_owned())), "UTF-8"),
            UtfUtf16Encoded | UtfUtf32Encoded => {
                let width = if native == UtfUtf16Encoded { 2 } else { 4 };
                (Bytes(Some(codec::utf_bytes(self.text(args[0])?, width, flag(1)))), wide(width))
            }
            UtfUtf16Text | UtfUtf32Text => {
                let width = if native == UtfUtf16Text { 2 } else { 4 };
                (Text(codec::utf_text(&self.byte_slice(args[0])?, width, flag(1))), wide(width))
            }
            UtfUtf16Prefix | UtfUtf32Prefix => {
                let width = if native == UtfUtf16Prefix { 2 } else { 4 };
                (Offset(codec::utf_prefix(&self.byte_slice(args[0])?, width, flag(1)).1 as i64), wide(width))
            }
            _ => return Err(Error("invalid encoding provider".into())),
        })
    }
}
