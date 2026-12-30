//! Interpolated strings (#1811). The checker and Sparrow share the grammar.
//! The runtime receives the type tag and spec alongside the value's own text.

use crate::float::{exact_decimal, fixed_decimal};
use num_bigint::BigUint;
use num_integer::Integer;
use num_traits::Zero;

const WIDTH: usize = 10_000;
const PRECISION: usize = 100;
const BAD_NUMBER: &str = "Invalid numeric value for interpolation";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Int,
    Float,
    Rat,
    Decimal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alignment {
    Left,
    Right,
    Centre,
    Zero,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Plain,
    Hex,
    Fixed { precision: usize, percent: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    alignment: Alignment,
    width: usize,
    style: Style,
}

impl Spec {
    pub fn accepts(self, kind: Kind) -> bool {
        if self.alignment == Alignment::Zero || self.style == Style::Hex {
            kind == Kind::Int
        } else {
            self.style == Style::Plain || kind != Kind::Text
        }
    }
}

/// A canonical unsigned decimal field and the remaining spec.
fn field(text: &str) -> Option<(usize, &str)> {
    let end = text.bytes().take_while(u8::is_ascii_digit).count();
    if end > 1 && text.starts_with('0') {
        return None;
    }
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// Parse the part after a colon. A substitution with no colon needs no spec.
pub fn parse(spec: &str) -> Result<Spec, &'static str> {
    let alignment = match spec.as_bytes().first() {
        Some(b'<') => Some(Alignment::Left),
        Some(b'>') => Some(Alignment::Right),
        Some(b'^') => Some(Alignment::Centre),
        Some(b'0') => Some(Alignment::Zero),
        _ => None,
    };
    let (width, rest) = if alignment.is_some() {
        field(&spec[1..])
            .filter(|(w, _)| (1..=WIDTH).contains(w))
            .ok_or("Interpolation width must be 1 to 10000 without leading zeroes")?
    } else {
        (0, spec)
    };
    let style = match rest {
        "" if width != 0 => Style::Plain,
        "x" => Style::Hex,
        s if s.starts_with('.') && alignment != Some(Alignment::Zero) => {
            let (precision, suffix) = field(&s[1..])
                .filter(|(n, _)| *n <= PRECISION)
                .ok_or("Interpolation precision must be 0 to 100 without leading zeroes")?;
            if !matches!(suffix, "f" | "%") {
                return Err("Interpolation precision must be followed by f or %");
            }
            Style::Fixed {
                precision,
                percent: suffix == "%",
            }
        }
        _ => return Err("Invalid interpolation format specification"),
    };
    Ok(Spec {
        alignment: alignment.unwrap_or(Alignment::Right),
        width,
        style,
    })
}

/// A compiler-emitted tag followed by the source spec. Check both again
/// here so malformed bytecode cannot select an unbounded allocation.
pub fn format(value: &str, spec: &str) -> Result<String, &'static str> {
    let kind = match spec.as_bytes().first() {
        Some(b's') => Kind::Text,
        Some(b'i') => Kind::Int,
        Some(b'f') => Kind::Float,
        Some(b'r') => Kind::Rat,
        Some(b'd') => Kind::Decimal,
        _ => return Err("Invalid interpolation type"),
    };
    let spec = parse(&spec[1..])?;
    if !spec.accepts(kind) {
        return Err("Incompatible interpolation format");
    }
    let magnitude = value.strip_prefix('-').unwrap_or(value);
    let mut text = match spec.style {
        Style::Plain => value.to_owned(),
        Style::Hex => unsigned(magnitude)?.to_str_radix(16),
        Style::Fixed { precision, percent } => {
            let mut result = fixed(magnitude, kind, precision, percent)?;
            if percent {
                result.push('%');
            }
            result
        }
    };
    if spec.style != Style::Plain && value.starts_with('-') {
        text.insert(0, '-');
    }
    let padding = spec.width.saturating_sub(text.chars().count());
    if padding != 0 {
        match spec.alignment {
            Alignment::Zero => {
                text.insert_str(usize::from(text.starts_with('-')), &"0".repeat(padding))
            }
            alignment => {
                let left = match alignment {
                    Alignment::Left => 0,
                    Alignment::Centre => padding / 2,
                    _ => padding,
                };
                text.insert_str(0, &" ".repeat(left));
                text.extend(std::iter::repeat_n(' ', padding - left));
            }
        }
    }
    Ok(text)
}

fn unsigned(value: &str) -> Result<BigUint, &'static str> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD_NUMBER);
    }
    BigUint::parse_bytes(value.as_bytes(), 10).ok_or(BAD_NUMBER)
}

fn fixed(value: &str, kind: Kind, precision: usize, percent: bool) -> Result<String, &'static str> {
    let shift = if percent { 2 } else { 0 };
    let (digits, exponent) = match kind {
        Kind::Float => {
            // The shortest round-trip text restores the binary64 exactly.
            // Scale the exact decimal rather than multiplying a float by 100.
            let x = value
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or(BAD_NUMBER)?;
            let (digits, exponent) = exact_decimal(x);
            (digits, exponent + shift)
        }
        Kind::Decimal => decimal(value, shift)?,
        Kind::Rat if let Some((n, d)) = value.split_once('/') => {
            // Round the exact ratio once at the requested place.
            let denominator = unsigned(d)?;
            if denominator.is_zero() {
                return Err(BAD_NUMBER);
            }
            let scaled = unsigned(n)? * BigUint::from(10u8).pow(precision as u32 + shift as u32);
            let (mut quotient, remainder) = scaled.div_rem(&denominator);
            let twice = remainder << 1;
            if twice > denominator || (twice == denominator && quotient.is_odd()) {
                quotient += 1u8;
            }
            (quotient.to_string(), -(precision as i64))
        }
        Kind::Int | Kind::Rat if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
            (value.to_owned(), shift)
        }
        _ => return Err(BAD_NUMBER),
    };
    Ok(fixed_decimal(&digits, exponent, precision))
}

/// Decimal.string() uses scientific notation. Account for the fraction
/// before bounding expansion, even for exponents at the ends of i64.
fn decimal(value: &str, shift: i64) -> Result<(String, i64), &'static str> {
    let (mantissa, exponent) = match value.split_once('e') {
        Some((m, e)) => (m, e.parse::<i128>().map_err(|_| BAD_NUMBER)?),
        None => (value, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    if whole.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(BAD_NUMBER);
    }
    let power = exponent.saturating_sub(fraction.len() as i128);
    if power > WIDTH as i128 {
        return Err("Interpolation would append more than 10000 whole digits");
    }
    // Any smaller power rounds to zero, even at maximum precision. Limit
    // the dropped digit count to a representable index on 32-bit hosts.
    let minimum = -(digits.len() as i128) - PRECISION as i128 - 1;
    Ok((digits, (power + i128::from(shift)).max(minimum) as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grammar_and_type_matrix() {
        for raw in [
            "", ">", "0", "00", "01x0", "^0", ">01", "<10001", "5", "5x", ".f", ".01f", ".101f",
            ".2", ".2F", ".2%%", "06.2f", ">+3", "🙂", "^1.🙂", "x ", ">>5", "0.0f",
        ] {
            assert!(parse(raw).is_err(), "{raw}");
        }
        for kind in [Kind::Text, Kind::Int, Kind::Float, Kind::Rat, Kind::Decimal] {
            for raw in ["^1", ">10000", "<20"] {
                assert!(parse(raw).unwrap().accepts(kind));
            }
            for raw in ["x", "<5x", "04", "010000x"] {
                assert_eq!(parse(raw).unwrap().accepts(kind), kind == Kind::Int);
            }
            for raw in [".0f", ".100%", "^5.1%", ">1.0f"] {
                assert_eq!(parse(raw).unwrap().accepts(kind), kind != Kind::Text);
            }
        }
    }

    #[test]
    fn width_counts_scalars_and_never_truncates() {
        assert_eq!(format("🧭é", "s^5"), Ok(" 🧭é  ".into()));
        assert_eq!(format("e\u{301}", "s>3"), Ok(" e\u{301}".into()));
        assert_eq!(format("a🌏", "s<4"), Ok("a🌏  ".into()));
        assert_eq!(format("-12345", "i03"), Ok("-12345".into()));
        assert_eq!(format("-15", "i06"), Ok("-00015".into()));
        assert_eq!(format("-255", "i06x"), Ok("-000ff".into()));
        assert_eq!(
            format("18446744073709551616", "ix"),
            Ok("10000000000000000".into())
        );
        assert_eq!(format("1.2e3", "d>7"), Ok("  1.2e3".into()));
    }

    #[test]
    fn exact_decimal_digits_and_half_even_rounding() {
        for (value, spec, expected) in [
            ("2.675", "d.2f", "2.68"),
            ("-2.665", "d.2f", "-2.66"),
            ("9.995", "d.2f", "10.00"),
            ("-5e-3", "d.2f", "-0.00"),
            ("1.2345e-1", "d>9.2%", "   12.34%"),
            (
                "1.234567890123456789012345678905e28",
                "d.2f",
                "12345678901234567890123456789.05",
            ),
            ("1e-9223372036854775808", "d.2%", "0.00%"),
            ("9e5", "d.2f", "900000.00"),
            ("1", "d.0f", "1"),
        ] {
            assert_eq!(format(value, spec).unwrap(), expected, "{value} {spec}");
        }
        assert_eq!(format("1e10000", "d.0f").unwrap().len(), 10001);
        assert!(format("1e10001", "d.0f").is_err());
        assert!(format("1e9223372036854775807", "d.2%").is_err());
    }

    #[test]
    fn exact_rationals_and_binary_floats_round_only_once() {
        for (value, spec, expected) in [
            ("1/8", "r.2f", "0.12"),
            ("-3/8", "r.2f", "-0.38"),
            ("1/3", "r.2%", "33.33%"),
            ("1/200", "r.0%", "0%"),
            ("3/200", "r.0%", "2%"),
            ("2", "r.1f", "2.0"),
            ("2.675", "f.2f", "2.67"),
            ("-0", "f.1f", "-0.0"),
            ("1e+06", "f.0f", "1000000"),
            ("0.125", "f.2%", "12.50%"),
            ("-2", "i.2%", "-200.00%"),
        ] {
            assert_eq!(format(value, spec).unwrap(), expected, "{value} {spec}");
        }
    }

    #[test]
    fn malformed_runtime_input_stays_fallible() {
        for (value, spec) in [
            ("9", ""),
            ("9", "🙂x"),
            ("1", "s.2f"),
            ("0", "s06"),
            ("1/0", "r.2f"),
            ("nan", "f.2f"),
            ("1e9999", "f.2%"),
            ("e", "d.2f"),
            ("é", "d.0f"),
            ("x", "ix"),
        ] {
            assert!(format(value, spec).is_err(), "{value} {spec}");
        }
    }
}
