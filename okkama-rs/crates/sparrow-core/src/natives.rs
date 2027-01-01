//! The natives the core serves itself, and the dispatch to the host's
//! providers (`host`). Arguments and results are words whose representation
//! follows the native's SPB signature.
use crate::runtime::{FailureKind, Runtime};
use crate::word::{Repr, Word};
use okkama_runtime_abi::Native;

#[derive(Debug)]
pub enum Refusal {
    Failure(FailureKind),
    /// An existing failure word (a provider's NativeFailure).
    Raise(Word),
    Fatal(String),
    /// A budget ran out (`budget`).
    Exhausted(crate::budget::Exhausted),
}

impl From<crate::Error> for Refusal {
    fn from(error: crate::Error) -> Self { Self::Failure(FailureKind::Program(error.0)) }
}

/// Natives this core provides.
pub fn supported(native: Native) -> bool {
    matches!(
        native,
        Native::Utf8Encode
            | Native::StdoutWrite
            | Native::StderrWrite
            | Native::StdioLogWrite
            | Native::StdioLogDropped
            | Native::StdioLogBufferLimit
            | Native::StdoutFlush
            | Native::NumberTextIntParse
            | Native::NumberTextIntParseValid
            | Native::NumberTextFloatParse
            | Native::NumberTextFloatParseValid
            | Native::TemplateTemplateOutputSize
            | Native::TimeSleepNanoseconds
            | Native::Utf8ValidPrefix
            | Native::Utf8Decode
            | Native::BytesBytesFind
            | Native::BytesBytesUtf8Invalid
            | Native::BytesBytesText
            | Native::BytesBytesDecimalInvalid
            | Native::BytesBytesDecimal
            | Native::BytesBytesEqual
            | Native::BytesBytesFloat
            | Native::BytesBytesInteger
            | Native::BytesBytesJoin
    ) || crate::host::supported(native)
}

#[cfg(test)]
thread_local! {
    /// Tests: the next native call on this thread panics (panic isolation).
    pub(crate) static PANIC_NEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Tests: the next call of the host on this thread panics while the host is out of the runtime (#1726).
    pub(crate) static PANIC_IN_HOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn call(runtime: &mut Runtime, function: usize, arguments: &[Word]) -> Result<(Word, Repr), Refusal> {
    #[cfg(test)]
    if PANIC_NEXT.with(|next| next.replace(false)) {
        panic!("provider failure");
    }
    if let Some(binding) = runtime.external[function].clone() {
        runtime.limits.permits_external(binding.symbol)
            .map_err(|message| Refusal::Failure(FailureKind::Program(message)))?;
        return crate::host::native_ext::call(runtime, &binding, arguments);
    }
    // A missing provider is a runtime error of the call, after earlier effects
    // (conformance L06.native.missing-provider).
    let native = runtime.natives[function].ok_or_else(|| {
        let symbol = runtime.loaded.program.functions[function].native.clone().unwrap_or_default();
        Refusal::Failure(FailureKind::Program(unregistered(runtime, &symbol)))
    })?;
    runtime.limits.permits(native).map_err(|message| Refusal::Failure(FailureKind::Program(message)))?;
    match native {
        Native::Utf8Encode => {
            let bytes = runtime.heap.text(arguments[0]).as_bytes().to_vec();
            Ok((runtime.heap.allocate_bytes(&bytes), Repr::Ref))
        }
        Native::StdoutWrite | Native::StderrWrite | Native::StdioLogWrite => {
            // Written straight from the array's bytes (#458): writing touches
            // no heap object, so the borrow outlives nothing it depends on.
            let bytes = runtime.heap.byte_view(arguments[0]);
            let length = bytes.len();
            if let Some(limit) = runtime.limits.output {
                let written = runtime.budget.written.saturating_add(length as u64);
                if written > limit {
                    return Err(Refusal::Exhausted(crate::budget::Exhausted::Output));
                }
                runtime.budget.written = written;
            }
            if native == Native::StdioLogWrite {
                okkama_runtime_core::log::write(&bytes);
                return Ok((0, Repr::Raw));
            }
            // Standard output is the process buffer (#132); it goes out before
            // standard error is written, so the two keep their order.
            let written = if native == Native::StdoutWrite {
                okkama_runtime_core::stdout::write(&bytes)
            } else {
                okkama_runtime_core::stdout::write_error(&bytes)
            };
            drop(bytes);
            match written {
                Ok(()) => Ok((runtime.heap.int(length as i64), Repr::Int)),
                Err(error) => Err(stream_failure(runtime, native, &error)),
            }
        }
        Native::StdioLogDropped => {
            let count = okkama_runtime_core::log::dropped().min(i64::MAX as u64) as i64;
            Ok((runtime.heap.int(count), Repr::Int))
        }
        Native::StdioLogBufferLimit => {
            use crate::heap::Integer;
            use num_traits::ToPrimitive;
            let capacity = match runtime.heap.integer(arguments[0]) {
                Integer::Small(n) => usize::try_from(n.max(0)).unwrap_or(usize::MAX),
                Integer::Big(n) if n.sign() == num_bigint::Sign::Minus => 0,
                Integer::Big(n) => n.to_usize().unwrap_or(usize::MAX),
            };
            okkama_runtime_core::log::set_capacity(capacity);
            Ok((0, Repr::Raw))
        }
        Native::StdoutFlush => match okkama_runtime_core::stdout::flush() {
            Ok(()) => Ok((1, Repr::Raw)),
            Err(error) => Err(stream_failure(runtime, native, &error)),
        },
        Native::NumberTextIntParse | Native::NumberTextIntParseValid => {
            let radix = runtime.small_or_big(arguments[1]);
            let text = runtime.heap.text(arguments[0]);
            // Decimal integers of up to 18 digits need no BigInt.
            if radix == Some(10)
                && let Some(value) = small_decimal(text) {
                    return Ok(if native == Native::NumberTextIntParseValid {
                        (1, Repr::Raw)
                    } else {
                        (runtime.heap.int(value), Repr::Int)
                    });
                }
            if native == Native::NumberTextIntParseValid {
                let valid = radix.is_some_and(|radix| int_digits(text, radix).is_some());
                return Ok((u64::from(valid), Repr::Raw));
            }
            match radix.and_then(|radix| int_parse(text, radix)) {
                Some(value) => Ok((runtime.heap.big(value), Repr::Int)),
                // The provider refuses it too: an engine error (`Native
                // invocation … failed`), not a NativeFailure; std asks
                // `int_parse_valid` first.
                None => host(runtime, native, arguments),
            }
        }
        Native::TemplateTemplateOutputSize => {
            let size = runtime.heap.text(arguments[0]).len() as i64;
            // A budget past i64 has room for any text.
            let fits = runtime.small_or_big(arguments[1]).is_none_or(|budget| size <= budget);
            Ok((runtime.heap.int(if fits { size } else { -1 }), Repr::Int))
        }
        Native::NumberTextFloatParseValid => {
            let parsed = float_parse(runtime.heap.text(arguments[0]));
            Ok((u64::from(parsed.is_some()), Repr::Raw))
        }
        Native::NumberTextFloatParse => match float_parse(runtime.heap.text(arguments[0])) {
            Some(value) => Ok((value.to_bits(), Repr::Raw)),
            // As for `int_parse`, an engine error: std asks `float_parse_valid` first.
            None => Err(Refusal::Failure(FailureKind::Program(format!("Native invocation \"{}\" failed", native.symbol())))),
        },
        Native::Utf8ValidPrefix | Native::Utf8Decode => {
            let array = arguments[0];
            if !runtime.heap.is_bytes(array) {
                return host(runtime, native, arguments);
            }
            if native == Native::Utf8ValidPrefix {
                let bytes = runtime.heap.bytes(array);
                let valid = std::str::from_utf8(bytes).map_or_else(|e| e.valid_up_to(), |_| bytes.len());
                return Ok((runtime.heap.int(valid as i64), Repr::Int));
            }
            // Bytes that are not UTF-8 are the host's to refuse.
            match runtime.heap.text_from_bytes(array) {
                Some(text) => Ok((text, Repr::Ref)),
                None => host(runtime, native, arguments),
            }
        }
        Native::BytesBytesFind
        | Native::BytesBytesUtf8Invalid
        | Native::BytesBytesText
        | Native::BytesBytesDecimalInvalid
        | Native::BytesBytesDecimal
        | Native::BytesBytesEqual
        | Native::BytesBytesFloat
        | Native::BytesBytesInteger
        | Native::BytesBytesJoin => bytes(runtime, native, arguments),
        // #1691: read where the bytes are. A seed out of range is the host's to refuse.
        Native::ChecksumChecksumCrc32 | Native::ChecksumChecksumCrc16 | Native::ChecksumChecksumAdler32 => {
            use okkama_runtime_core::checksum::{adler32, crc16, crc32};
            let seed = crate::word::small_value(arguments[1]).and_then(|seed| u32::try_from(seed).ok());
            let bytes = runtime.heap.byte_view(arguments[0]);
            let sum = match (native, seed) {
                (Native::ChecksumChecksumCrc32, Some(seed)) => crc32(seed, &bytes),
                (Native::ChecksumChecksumAdler32, Some(seed)) => adler32(seed, &bytes),
                (Native::ChecksumChecksumCrc16, Some(seed @ 0..=0xFFFF)) => u32::from(crc16(seed as u16, &bytes)),
                _ => {
                    drop(bytes);
                    return host(runtime, native, arguments);
                }
            };
            drop(bytes);
            Ok((runtime.heap.int(i64::from(sum)), Repr::Int))
        }
        _ if crate::host::native_regex::reads(native) => {
            let index = arguments.get(1).and_then(|&index| crate::word::small_value(index));
            // Failures and names are the host's.
            crate::host::native_regex::read(&mut runtime.heap, native, arguments[0], index, arguments.get(2).copied())
                .or_else(|_| host(runtime, native, arguments))
        }
        _ if crate::host::supported(native) => host(runtime, native, arguments),
        _ => Err(Refusal::Fatal(format!(
            "native provider {} is not available in sparrow-core yet",
            native.symbol()
        ))),
    }
}

/// `runtime/bytes`: a range of bytes read where it is (`encoding/binary` checks the range first; one outside the source
/// is refused here too).
fn bytes(runtime: &mut Runtime, native: Native, arguments: &[Word]) -> Result<(Word, Repr), Refusal> {
    let refuse = || Refusal::Failure(FailureKind::Program(format!("Native invocation \"{}\" failed", native.symbol())));
    let source = arguments[0];
    let length = runtime.heap.byte_view(source).len();
    let bound = |word: Word| runtime.small_or_big(word).and_then(|n| usize::try_from(n).ok()).filter(|&n| n <= length);
    if native == Native::BytesBytesFind {
        let start = bound(arguments[2]).ok_or_else(refuse)?;
        let found = {
            let (haystack, needle) = (runtime.heap.byte_view(source), runtime.heap.byte_view(arguments[1]));
            if needle.is_empty() {
                return Err(refuse());
            }
            find(&haystack[start..], &needle).map_or(-1, |at| (start + at) as i64)
        };
        return Ok((runtime.heap.int(found), Repr::Int));
    }
    if native == Native::BytesBytesJoin {
        let start = bound(arguments[1]).ok_or_else(refuse)?;
        let joined = {
            let (head, tail) = (runtime.heap.byte_view(source), runtime.heap.byte_view(arguments[2]));
            let mut joined = Vec::with_capacity(length - start + tail.len());
            joined.extend_from_slice(&head[start..]);
            joined.extend_from_slice(&tail);
            joined
        };
        return Ok((runtime.heap.allocate_bytes(&joined), Repr::Ref));
    }
    let (Some(start), Some(end)) = (bound(arguments[1]), bound(arguments[2])) else {
        return Err(refuse());
    };
    if start > end {
        return Err(refuse());
    }
    enum Read {
        Int(i64),
        Big(num_bigint::BigInt),
        Raw(u64),
        Refused(&'static str),
    }
    let read = {
        let view = runtime.heap.byte_view(source);
        let range = &view[start..end];
        match native {
            Native::BytesBytesUtf8Invalid => {
                Read::Int(std::str::from_utf8(range).err().map_or(-1, |error| error.valid_up_to() as i64))
            }
            Native::BytesBytesText => {
                drop(view);
                return match runtime.heap.text_from_byte_range(source, start, end) {
                    Some(text) => Ok((text, Repr::Ref)),
                    None => Err(refused(runtime, native, "Bytes are not valid UTF-8")),
                };
            }
            Native::BytesBytesDecimalInvalid => Read::Int(decimal_fault(range)),
            Native::BytesBytesDecimal if decimal_fault(range) >= 0 => Read::Refused("The range is not a decimal integer"),
            Native::BytesBytesDecimal => {
                let sign = usize::from(range[0] == b'-');
                // Up to 18 digits fit an i64 without a check.
                if range.len() - sign <= 18 {
                    let n = range[sign..].iter().fold(0, |n, digit| n * 10 + i64::from(digit - b'0'));
                    Read::Int(if sign == 1 { -n } else { n })
                } else {
                    Read::Big(num_bigint::BigInt::parse_bytes(range, 10).expect("ASCII decimal"))
                }
            }
            Native::BytesBytesEqual => Read::Raw(u64::from(*range == *runtime.heap.byte_view(arguments[3]))),
            Native::BytesBytesFloat => {
                let big = arguments[3] != 0;
                let value = if let Ok(bytes) = <[u8; 4]>::try_from(range) {
                    Some(f64::from(if big { f32::from_be_bytes(bytes) } else { f32::from_le_bytes(bytes) }))
                } else if let Ok(bytes) = <[u8; 8]>::try_from(range) {
                    Some(if big { f64::from_be_bytes(bytes) } else { f64::from_le_bytes(bytes) })
                } else {
                    None
                };
                match value.filter(|value| value.is_finite()) {
                    Some(value) => Read::Raw(value.to_bits()),
                    None => Read::Refused("The range is not a finite float"),
                }
            }
            _ => match fixed_integer(range, arguments[3] != 0, arguments[4] != 0) {
                Some(value) => Read::Int(value),
                None => Read::Refused("The integer is outside 64 bits"),
            },
        }
    };
    match read {
        Read::Int(value) => Ok((runtime.heap.int(value), Repr::Int)),
        Read::Big(value) => Ok((runtime.heap.big(value), Repr::Int)),
        Read::Raw(word) => Ok((word, Repr::Raw)),
        Read::Refused(message) => Err(refused(runtime, native, message)),
    }
}

/// `invalid_data` of `runtime/bytes`.
fn refused(runtime: &mut Runtime, native: Native, message: &str) -> Refusal {
    Refusal::Failure(runtime.native_failure("core.bytes", "invalid_data", native.symbol(), message))
}

/// Where the bytes stop being an ASCII decimal integer, or -1.
fn decimal_fault(bytes: &[u8]) -> i64 {
    let sign = usize::from(bytes.first() == Some(&b'-'));
    match bytes[sign..].iter().position(|byte| !byte.is_ascii_digit()) {
        Some(at) => (sign + at) as i64,
        None if bytes.len() == sign => sign as i64,
        None => -1,
    }
}

/// The integer of all the bytes, two's complement or magnitude, if it is one of 64 bits. Bytes past the eighth may only
/// repeat the sign.
fn fixed_integer(bytes: &[u8], signed: bool, big: bool) -> Option<i64> {
    let at = |index: usize| if big { bytes[bytes.len() - 1 - index] } else { bytes[index] };
    let top = at(bytes.len().checked_sub(1)?);
    let fill = if signed && top >= 128 { 255 } else { 0 };
    if (8..bytes.len()).any(|index| at(index) != fill) {
        return None;
    }
    let value = i64::from_le_bytes(std::array::from_fn(|index| if index < bytes.len() { at(index) } else { fill }));
    // The bit that is the sign here was a bit of the magnitude there, or the bytes past the eighth disagree with it.
    ((value < 0) == (fill == 255)).then_some(value)
}

/// First occurrence of a non-empty `needle`. Protocol delimiters are a byte
/// or two: scan for the first byte instead of building a `memmem` searcher.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > 8 {
        return memchr::memmem::find(haystack, needle);
    }
    let (first, rest) = (needle[0], &needle[1..]);
    let mut from = 0;
    while let Some(at) = memchr::memchr(first, &haystack[from..]) {
        let at = from + at;
        if haystack[at + 1..].starts_with(rest) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// #1199: a failed write or flush of a standard stream (EPIPE when the reader has gone, EBADF, a full disk) is a
/// `NativeFailure` of `core.stdio` with the I/O error's code, so a program can catch it as it catches any other I/O
/// failure. A program that declares no `NativeFailure` keeps the engine error.
fn stream_failure(runtime: &mut Runtime, native: Native, error: &std::io::Error) -> Refusal {
    let code = crate::host::io_code(error.kind());
    Refusal::Failure(runtime.native_failure("core.stdio", code, native.symbol(), &error.to_string()))
}

fn host(runtime: &mut Runtime, native: Native, arguments: &[Word]) -> Result<(Word, Repr), Refusal> {
    // A long host operation (PBKDF2) stops for the interrupt flag (#238), and
    // the run then ends interrupted whatever the operation answered.
    let flag = runtime.limits.interrupt.clone();
    let outcome = okkama_native::interruptible(flag, || crate::host::call(runtime, native, arguments));
    if runtime.limits.interrupted() {
        return Err(Refusal::Exhausted(crate::budget::Exhausted::Interrupted));
    }
    match outcome {
        crate::host::Result2::Value(word, repr) => Ok((word, repr)),
        crate::host::Result2::Raise(failure) => Err(Refusal::Raise(failure)),
        crate::host::Result2::Refused(message) => Err(Refusal::Failure(FailureKind::Program(message))),
    }
}

/// A decimal integer of at most 18 digits (optional `-`), exactly as
/// `int_parse` with radix 10 reads it.
fn small_decimal(text: &str) -> Option<i64> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    if digits.is_empty() || digits.len() > 18 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = digits.bytes().fold(0i64, |n, b| n * 10 + i64::from(b - b'0'));
    Some(if negative { -value } else { value })
}

/// The sign, the base and the digits of integer text in `radix` (2..=36), or with a 0b/0o/0x prefix when radix is 0.
fn int_digits(text: &str, radix: i64) -> Option<(bool, u32, &str)> {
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
    if digits.is_empty() || !digits.bytes().all(|b| (b as char).to_digit(36).is_some_and(|d| d < base)) {
        return None;
    }
    Some((negative, base, digits))
}

/// The integer that `int_digits` finds.
fn int_parse(text: &str, radix: i64) -> Option<num_bigint::BigInt> {
    let (negative, base, digits) = int_digits(text, radix)?;
    let value = num_bigint::BigInt::parse_bytes(digits.as_bytes(), base)?;
    Some(if negative { -value } else { value })
}

/// A float as `strings::Number.float` reads it: an optional `-`, digits, then
/// `.` with digits and an exponent, each optional. No `+` before the number.
/// The nearest `f64`.
fn float_parse(text: &str) -> Option<f64> {
    let unsigned = text.strip_prefix('-').unwrap_or(text).as_bytes();
    let digits = |from: usize| unsigned[from..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    let mut at = digits(0);
    if at == 0 {
        return None;
    }
    if unsigned.get(at) == Some(&b'.') {
        let fraction = digits(at + 1);
        if fraction == 0 {
            return None;
        }
        at += 1 + fraction;
    }
    if matches!(unsigned.get(at), Some(b'e' | b'E')) {
        at += 1 + usize::from(matches!(unsigned.get(at + 1), Some(b'+' | b'-')));
        let exponent = digits(at);
        if exponent == 0 {
            return None;
        }
        at += exponent;
    }
    if at != unsigned.len() {
        return None;
    }
    // Language floats are finite (#986): a number past f64::MAX is the nearest
    // finite float, never infinity, in every spelling (#1841).
    text.parse::<f64>().ok().map(|value| value.clamp(f64::MIN, f64::MAX))
}

// Restricted runs keep their refusal even when they skipped loading the library.
pub(crate) fn unregistered(runtime: &Runtime, symbol: &str) -> String {
    if !runtime.limits.no_native && !symbol.starts_with("runtime/")
        && let Err(message) = runtime.limits.permits_external(symbol) { return message; }
    missing_native(symbol)
}

/// A runtime symbol without a provider is not implemented; a program's own symbol is not registered.
pub(crate) fn missing_native(symbol: &str) -> String {
    if symbol.starts_with("runtime/") {
        format!("native provider is not implemented: {symbol}")
    } else {
        format!("Native symbol \"{symbol}\" is not registered")
    }
}

#[cfg(test)]
mod tests {
    use num_bigint::{BigInt, Sign};
    use num_traits::ToPrimitive;

    /// A fixed-width integer is what the big integers read, at every edge and in both orders.
    #[test]
    fn fixed_integers_are_the_exact_ones() {
        for size in 1..=11 {
            for fill in [0, 1, 127, 128, 254, 255] {
                for edge in 0..size {
                    for byte in [0, 1, 127, 128, 255] {
                        let mut bytes = vec![fill; size];
                        bytes[edge] = byte;
                        let read = [
                            (true, true, BigInt::from_signed_bytes_be(&bytes)),
                            (true, false, BigInt::from_signed_bytes_le(&bytes)),
                            (false, true, BigInt::from_bytes_be(Sign::Plus, &bytes)),
                            (false, false, BigInt::from_bytes_le(Sign::Plus, &bytes)),
                        ];
                        for (signed, big, expected) in read {
                            assert_eq!(super::fixed_integer(&bytes, signed, big), expected.to_i64(), "{bytes:?} {signed} {big}");
                        }
                    }
                }
            }
        }
        assert_eq!(super::fixed_integer(&[], true, true), None);
    }
}

#[cfg(test)]
mod number_text_tests {
    use super::*;

    /// #986: a float literal past f64::MAX saturates to the nearest finite float.
    #[test]
    fn float_literals_parse_only_to_finite_values() {
        assert_eq!(float_parse(&format!("{}.0", "9".repeat(400))), Some(f64::MAX));
        assert_eq!(float_parse(&format!("-{}.0", "9".repeat(400))), Some(f64::MIN));
        assert_eq!(float_parse("1.5"), Some(1.5));
        assert_eq!(float_parse(&"9".repeat(400)), Some(f64::MAX));
        assert_eq!(float_parse("-1e999"), Some(f64::MIN));
        assert_eq!(float_parse("1e-999"), Some(0.0));
        assert!(float_parse(&format!("{}.0", "9".repeat(300))).is_some_and(f64::is_finite));
    }

    #[test]
    fn float_spellings() {
        for (text, value) in [("42", 42.0), ("-0.5", -0.5), ("1e3", 1000.0), ("2.5E-1", 0.25), ("1e+20", 1e20)] {
            assert_eq!(float_parse(text), Some(value), "{text}");
        }
        for text in ["", "-", ".5", "1.", "+1", "1e", "1e+", "1e1.5", "1.e3", "1e5x", " 1", "1 ", "inf", "NaN", "1_0", "--1"] {
            assert_eq!(float_parse(text), None, "{text}");
        }
    }
}
