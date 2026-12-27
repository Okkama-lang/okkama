//! Decimals (reading, spelling, order, nearest float), sums of arrays of floats, and the
//! two BigInt checks that stay native (`bigint_valid`, `bigint_bits`); exact
//! integer arithmetic is the VM's own since #13.
use crate::host::*;
use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};
use okkama_runtime_abi::Native;
pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        DecimalDecimalValid
            | DecimalDecimalCoefficient
            | DecimalDecimalExponent
            | DecimalDecimalZeros
            | DecimalDecimalText
            | DecimalDecimalOrder
            | DecimalDecimalFloat
            | MathAggregateAggregateSum
            | MathAggregateAggregateExactSum
            | MathAggregateAggregateProduct
            | MathAggregateAggregateNorm
            | MathAggregateAggregateDot
            | MathAggregateAggregateDistance
            | BigintValid
            | BigintBits
    )
}
fn parse(source: &str) -> Option<BigInt> {
    let digits = source.strip_prefix('-').unwrap_or(source);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    BigInt::parse_bytes(source.as_bytes(), 10)
}
impl Heap {
    pub(crate) fn native_numbers(
        &mut self,
        native: Native,
        args: &[Slot],
    ) -> Result<Outcome, Error> {
        use Native::*;
        let invalid = || Error(format!("Native invocation \"{}\" failed", native.symbol()));
        match native {
            DecimalDecimalValid => {
                let text = self.text(args[0])?;
                let valid = short(text).is_some() || components(text).is_some();
                return Ok(Outcome::Value(Slot::boolean(valid)));
            }
            DecimalDecimalCoefficient => {
                let text = self.text(args[0])?;
                if let Some((coefficient, _)) = short(text) {
                    return Ok(Outcome::Value(Slot::small(coefficient)));
                }
                let read = components(text).and_then(|parts| parse(&parts.coefficient)).ok_or_else(invalid)?;
                return self.allocate(read).map(Outcome::Value);
            }
            DecimalDecimalExponent => {
                let text = self.text(args[0])?;
                let exponent = match short(text) {
                    Some((_, exponent)) => exponent,
                    None => components(text).ok_or_else(invalid)?.exponent,
                };
                return Ok(Outcome::Value(Slot::small(exponent)));
            }
            DecimalDecimalZeros => {
                let zeros = match self.int64(args[0])? {
                    Some(0) => 0,
                    Some(value) => {
                        let (mut value, mut zeros) = (value, 0);
                        while value % 10 == 0 {
                            value /= 10;
                            zeros += 1;
                        }
                        zeros
                    }
                    None => {
                        let text = self.bigint(args[0])?.to_string();
                        (text.len() - text.trim_end_matches('0').len()) as i64
                    }
                };
                return Ok(Outcome::Value(Slot::small(zeros)));
            }
            DecimalDecimalText => {
                let parts = self.decimal(args[0], args[1])?;
                let mut out = String::new();
                push_number(&mut out, &parts);
                return self.allocate_text(out).map(Outcome::Value);
            }
            DecimalDecimalOrder => {
                let order = compared(&self.decimal(args[0], args[1])?, &self.decimal(args[2], args[3])?);
                return Ok(Outcome::Value(Slot::small(order as i64)));
            }
            DecimalDecimalFloat => {
                let parts = self.decimal(args[0], args[1])?;
                let nearest: f64 = format!("{}e{}", parts.coefficient, parts.exponent).parse().map_err(|_| invalid())?;
                return Ok(Outcome::Value(float(nearest.clamp(f64::MIN, f64::MAX))));
            }
            MathAggregateAggregateSum
            | MathAggregateAggregateExactSum
            | MathAggregateAggregateProduct
            | MathAggregateAggregateNorm
            | MathAggregateAggregateDot
            | MathAggregateAggregateDistance => return self.aggregate(native, args).map(Outcome::Value),
            _ => {}
        }
        let number = |slot| {
            parse(self.text(slot)?)
                .ok_or_else(|| Error(format!("Native invocation \"{}\" failed", native.symbol())))
        };
        if native == BigintValid {
            return Ok(Outcome::Value(Slot::boolean(
                parse(self.text(args[0])?).is_some(),
            )));
        }
        // BigInt arithmetic is the builtin's (#511); the bit length is all
        // that is left here (#13).
        let left = number(args[0])?;
        self.allocate(BigInt::from(left.bits())).map(Outcome::Value)
    }
}

impl Heap {
    /// A coefficient without zeros at its end and an exponent, as `math/decimal` keeps them.
    fn decimal(&self, coefficient: Slot, exponent: Slot) -> Result<Decimal, Error> {
        let coefficient = self.integer_view(coefficient)?.to_string();
        let exponent = self.int64(exponent)?.ok_or_else(|| Error("decimal exponent out of range".into()))?;
        let digits = coefficient.trim_start_matches('-').to_string();
        let sign = if digits == "0" { 0 } else if coefficient.starts_with('-') { -1 } else { 1 };
        Ok(Decimal { coefficient, exponent, digits, sign })
    }
    fn floats(&self, array: Slot) -> Result<Vec<f64>, Error> {
        let mut values = Vec::with_capacity(self.array_length(array)?);
        self.core().each_element(array.bits, &mut |word| values.push(f64::from_bits(word)));
        Ok(values)
    }
    fn aggregate(&self, native: Native, args: &[Slot]) -> Result<Slot, Error> {
        use Native::*;
        let left = self.floats(args[0])?;
        let result = match native {
            MathAggregateAggregateSum => left.iter().fold(0.0, |sum, value| sum + value),
            MathAggregateAggregateExactSum => exact_sum(&left),
            MathAggregateAggregateProduct => left.iter().fold(1.0, |product, value| product * value),
            MathAggregateAggregateNorm => norm(left.into_iter()),
            _ => {
                let right = self.floats(args[1])?;
                if left.len() != right.len() {
                    return Err(Error("vectors of different sizes".into()));
                }
                let pairs = left.into_iter().zip(right);
                if native == MathAggregateAggregateDot {
                    pairs.fold(0.0, |sum, (left, right)| sum + left * right)
                } else {
                    norm(pairs.map(|(left, right)| left - right))
                }
            }
        };
        if !result.is_finite() {
            return Err(Error("Float value must contain a finite number".into()));
        }
        Ok(float(result))
    }
}

fn float(value: f64) -> Slot {
    Slot { tag: FLOAT, bits: value.to_bits() }
}

/// Neumaier's compensated sum.
fn exact_sum(values: &[f64]) -> f64 {
    let (mut sum, mut correction) = (0.0f64, 0.0f64);
    for &value in values {
        let next = sum + value;
        correction += if sum.abs() >= value.abs() { (sum - next) + value } else { (value - next) + sum };
        sum = next;
    }
    sum + correction
}

/// The square root of the sum of squares. The plain sum answers unless it left the range in which squares are exact
/// enough; then the values are scaled by the largest.
fn norm(values: impl Iterator<Item = f64> + Clone) -> f64 {
    let squares: f64 = values.clone().map(|value| value * value).sum();
    if (1e-280..1e300).contains(&squares) {
        return squares.sqrt();
    }
    let largest = values.clone().fold(0.0f64, |most, value| most.max(value.abs()));
    if largest == 0.0 || !largest.is_finite() {
        return largest;
    }
    largest * values.map(|value| (value / largest) * (value / largest)).sum::<f64>().sqrt()
}

/// How two decimals stand to each other, without lining their exponents up.
fn compared(left: &Decimal, right: &Decimal) -> std::cmp::Ordering {
    let order = left.sign.cmp(&right.sign);
    if order.is_ne() || left.sign == 0 {
        return order;
    }
    let point = |number: &Decimal| number.digits.len() as i128 + number.exponent as i128;
    // Neither ends with a zero, so a longer text that starts with the other is the greater.
    let order = point(left).cmp(&point(right)).then_with(|| left.digits.cmp(&right.digits));
    if left.sign < 0 { order.reverse() } else { order }
}

/// The coefficient, without zeros at its end, and the exponent of a plain number of at most 18 digits; `None` for
/// any other text, valid or not.
fn short(text: &str) -> Option<(i64, i64)> {
    let digits = text.strip_prefix('-').unwrap_or(text).as_bytes();
    // 18 digits and a point: a nineteenth digit may not fit in an i64.
    if digits.is_empty() || digits.len() > 19 || (digits.len() == 19 && !digits.contains(&b'.')) {
        return None;
    }
    let (mut value, mut point) = (0i64, None);
    for (at, byte) in digits.iter().enumerate() {
        match byte {
            b'0'..=b'9' => value = value * 10 + i64::from(byte - b'0'),
            b'.' if point.is_none() && at > 0 && at + 1 < digits.len() => point = Some(at),
            _ => return None,
        }
    }
    if value == 0 {
        return Some((0, 0));
    }
    let mut exponent = point.map_or(0, |at| at as i64 + 1 - digits.len() as i64);
    while value % 10 == 0 {
        value /= 10;
        exponent += 1;
    }
    Some((if text.starts_with('-') { -value } else { value }, exponent))
}

/// Canonical decimal components shared with JSON; exponents remain exact during
/// parsing, then checked against the language's i64 exponent contract.
pub(crate) struct Decimal {
    pub(crate) coefficient: String,
    pub(crate) exponent: i64,
    pub(crate) digits: String,
    pub(crate) sign: i64,
}
pub(crate) fn components(source: &str) -> Option<Decimal> {
    let (negative, rest) = source
        .strip_prefix('-')
        .map_or((false, source), |s| (true, s));
    let integer_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if integer_end == 0 {
        return None;
    }
    let integer = &rest[..integer_end];
    let mut tail = &rest[integer_end..];
    let mut fraction = "";
    if let Some(after) = tail.strip_prefix('.') {
        let end = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        if end == 0 {
            return None;
        }
        fraction = &after[..end];
        tail = &after[end..];
    }
    let mut written = BigInt::zero();
    if let Some(after) = tail.strip_prefix(['e', 'E']) {
        let (negative, digits) = match after.as_bytes().first() {
            Some(b'+') => (false, &after[1..]),
            Some(b'-') => (true, &after[1..]),
            _ => (false, after),
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        written = BigInt::parse_bytes(digits.as_bytes(), 10)?;
        if negative {
            written = -written;
        }
        tail = "";
    }
    if !tail.is_empty() {
        return None;
    }
    let all = format!("{integer}{fraction}");
    let digits = all.trim_start_matches('0');
    if digits.is_empty() {
        return Some(Decimal {
            coefficient: "0".into(),
            digits: "0".into(),
            exponent: 0,
            sign: 0,
        });
    }
    let trimmed = digits.trim_end_matches('0');
    let exponent = (written - BigInt::from(fraction.len())
        + BigInt::from(digits.len() - trimmed.len()))
    .to_i64()?;
    Some(Decimal {
        coefficient: format!("{}{trimmed}", if negative { "-" } else { "" }),
        exponent,
        digits: trimmed.into(),
        sign: if negative { -1 } else { 1 },
    })
}
pub(crate) fn canonical(parts: &Decimal) -> String {
    if parts.sign == 0 {
        return "0".into();
    }
    let mut out = String::new();
    if parts.sign < 0 {
        out.push('-');
    }
    out.push_str(&parts.digits[..1]);
    if parts.digits.len() > 1 {
        out.push('.');
        out.push_str(&parts.digits[1..]);
    }
    let exponent = parts.exponent as i128 + parts.digits.len() as i128 - 1;
    if exponent != 0 {
        out.push_str(&format!("e{exponent}"));
    }
    out
}

/// The JSON spelling of an exact decimal (as `json.Json` and `math/decimal` write it):
/// positional while that stays short — integers up to 21 digits, fractions
/// down to 1e-6, the thresholds of JavaScript's `Number#toString` — and the
/// canonical scientific form beyond them, so the value is never expanded.
pub(crate) fn push_number(out: &mut String, parts: &Decimal) {
    let digits = parts.digits.as_str();
    let length = digits.len() as i128;
    let point = length + parts.exponent as i128;
    let positional = if parts.exponent >= 0 { point <= 21 } else { point > -6 };
    if !positional {
        out.push_str(&canonical(parts));
        return;
    }
    if parts.sign < 0 {
        out.push('-');
    }
    if parts.exponent >= 0 {
        out.push_str(digits);
        out.extend(std::iter::repeat_n('0', parts.exponent as usize));
    } else if point > 0 {
        let (whole, fraction) = digits.split_at(point as usize);
        out.push_str(whole);
        out.push('.');
        out.push_str(fraction);
    } else {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-point) as usize));
        out.push_str(digits);
    }
}

#[cfg(test)]
mod decimal_tests {
    use super::*;

    /// The quick reading of a plain number says what the full one says, or nothing.
    #[test]
    fn a_short_number_reads_as_the_full_reading_has_it() {
        let texts = [
            "0", "-0", "0.00", "7", "-7", "10", "-1200", "007", "0.5", "-0.50", "19.99", "100.010", "123456789012345678",
            "999999999999999999", "0.99999999999999999", "12345678901234567.8", "1000000000000000000", "0.123456789012345678",
        ];
        for text in texts {
            let full = components(text).unwrap();
            if let Some((coefficient, exponent)) = short(text) {
                assert_eq!((coefficient.to_string(), exponent), (full.coefficient, full.exponent), "{text}");
            }
        }
        assert_eq!(short("19.90"), Some((199, -1)));
        assert_eq!(short("-1200"), Some((-12, 2)));
        for text in ["", "-", "+1", ".5", "1.", "1..2", "1.2.3", "1e3", " 1", "1 ", "--1", "1234567890123456789", "9223372036854775808", "-9999999999999999999"] {
            assert_eq!(short(text), None, "{text}");
        }
    }

    #[test]
    fn a_norm_is_the_same_on_both_ways() {
        for scale in [1e-200, 1e-150, 1.0, 1e150, 1e200] {
            let length = norm([3.0 * scale, -4.0 * scale].into_iter());
            assert!((length / (5.0 * scale) - 1.0).abs() < 1e-15, "{scale}");
        }
        assert_eq!(norm([0.0, -0.0].into_iter()), 0.0);
        assert_eq!(norm([f64::MAX, f64::MAX].into_iter()), f64::INFINITY);
    }
}
