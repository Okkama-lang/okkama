//! `runtime/binary`: numbers as bytes (#1721), and the mask of WebSocket.
use crate::host::*;
use num_bigint::BigInt;
use num_traits::Signed;
use okkama_runtime_abi::{Native, NativeFailure};

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(native, BinaryBinaryInteger | BinaryBinaryFloat | BinaryBinaryMaskedSlice)
}

/// `value` in `size` bytes, big-endian, if they hold it.
fn integer(value: &BigInt, size: usize, signed: bool) -> Option<Vec<u8>> {
    let (fill, digits) = match (signed, value.is_negative()) {
        (false, true) => return None,
        (false, false) => (0, value.magnitude().to_bytes_be()),
        (true, negative) => (if negative { 255 } else { 0 }, value.to_signed_bytes_be()),
    };
    // Zero is one byte of zero.
    let mut bytes = vec![fill; size.checked_sub(digits.len())?];
    bytes.extend(digits);
    Some(bytes)
}

/// The same for the numbers and sizes of ordinary formats, with no big integer.
fn small_integer(value: i64, size: usize, signed: bool) -> Option<Vec<u8>> {
    let spare = 64 - 8 * size as u32;
    let fits = if signed { value << spare >> spare == value } else { value >= 0 && value.leading_zeros() >= spare };
    fits.then(|| value.to_be_bytes()[8 - size..].to_vec())
}

impl Heap {
    pub(crate) fn native_binary(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        use Native::*;
        match native {
            BinaryBinaryInteger => {
                // A size past this is a mistake, not a format.
                let size = self.int64(args[1])?.filter(|size| (1..=1 << 20).contains(size));
                let signed = args[2].bits != 0;
                let bytes = match (size, self.int64(args[0])?) {
                    (Some(size @ 1..=8), Some(value)) => small_integer(value, size as usize, signed),
                    (Some(size), _) => integer(self.bigint(args[0])?.as_ref(), size as usize, signed),
                    (None, _) => None,
                };
                let Some(mut bytes) = bytes else {
                    return self.refused(native, "The integer does not fit".into());
                };
                if args[3].bits == 0 {
                    bytes.reverse();
                }
                self.native_byte_array(bytes).map(Outcome::Value)
            }
            BinaryBinaryFloat => {
                if args[0].kind() != FLOAT {
                    return Err(Error("expected float slot".into()));
                }
                let value = f64::from_bits(args[0].bits);
                let mut bytes = if args[1].bits != 0 {
                    value.to_be_bytes().to_vec()
                } else if (value as f32).is_finite() {
                    (value as f32).to_be_bytes().to_vec()
                } else {
                    return self.refused(native, "The float does not fit".into());
                };
                if args[2].bits == 0 {
                    bytes.reverse();
                }
                self.native_byte_array(bytes).map(Outcome::Value)
            }
            BinaryBinaryMaskedSlice => {
                let bytes = self.native_bytes(args[0])?;
                let mask = self.native_bytes(args[1])?;
                let phase = self
                    .int64(args[2])?
                    .filter(|n| (0..=3).contains(n));
                let begin = self
                    .int64(args[3])?
                    .filter(|n| *n >= 0 && *n as usize <= bytes.len());
                let count = self
                    .int64(args[4])?
                    .filter(|n| (0..=65536).contains(n));
                if let (Some(phase), Some(begin), Some(count)) = (phase, begin, count)
                    && mask.len() == 4 && count as usize <= bytes.len() - begin as usize {
                        let rotation = (phase as usize + begin as usize) % 4;
                        let result = (0..count as usize)
                            .map(|i| bytes[begin as usize + i] ^ mask[(rotation + i) % 4])
                            .collect();
                        return self.native_byte_array(result).map(Outcome::Value);
                    }
                let payload = self.native_failure_new(NativeFailure {
                    domain: "core.binary".into(),
                    code: "invalid_input".into(),
                    operation: native.symbol().into(),
                    message: "invalid bounded byte mask coordinates".into(),
                })?;
                self.failure_new(crate::host::FailureKind::Native(payload))
                    .map(Outcome::Failure)
            }
            _ => Err(Error("invalid binary provider".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The short way and the exact one agree at every edge of every size.
    #[test]
    fn small_integers_are_the_exact_ones() {
        for size in 1..=8usize {
            for shift in 0..64 {
                for edge in [1i64 << shift, i64::MIN >> shift, i64::MAX >> shift] {
                    for value in [edge.wrapping_sub(1), edge, edge.wrapping_add(1), -edge.max(-i64::MAX)] {
                        for signed in [true, false] {
                            assert_eq!(
                                small_integer(value, size, signed),
                                integer(&BigInt::from(value), size, signed),
                                "{value} {size} {signed}"
                            );
                        }
                    }
                }
            }
        }
        assert_eq!(small_integer(0, 1, false).unwrap(), [0]);
        assert_eq!(integer(&(BigInt::from(1) << 64), 9, false).unwrap(), [1, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(integer(&(BigInt::from(1) << 64), 8, false), None);
        assert_eq!(integer(&BigInt::from(-2), 10, true).unwrap(), [255, 255, 255, 255, 255, 255, 255, 255, 255, 254]);
    }
}
