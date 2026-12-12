//! Точное рациональное `rat` (OIR-1 §16.2): несократимая дробь с
//! положительным знаменателем. Текст — `n/d`, у целого — `n`. Ошибки и
//! преобразования с едиными правилами округления.

use crate::IntValue;
use crate::integer::{add, compare, divide, gcd, multiply, subtract};
use std::cmp::Ordering;
use std::fmt;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rat {
    num: IntValue,
    den: IntValue,
}

fn one() -> IntValue {
    IntValue::from_i64(1)
}

fn pow10(exponent: u32) -> IntValue {
    IntValue::from_big(crate::bignum::Big::from_u64(10).power(exponent))
}

/// Both parts of a fraction as machine words, when they fit (#1180): the
/// arithmetic below then runs in `i128` and reduces with `u64` gcds, as Knuth
/// 4.5.1 does, instead of going through `Big`. A time is such a fraction
/// (nanoseconds over 10⁹), and one multiplication by 10⁹ took 0.5 µs.
fn small_parts(value: &Rat) -> Option<(i64, i64)> {
    Some((value.num.to_i64()?, value.den.to_i64()?))
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A reduced fraction from parts already in lowest terms, `den > 0`.
fn from_reduced(num: i128, den: i128) -> Rat {
    if num == 0 {
        return Rat {
            num: IntValue::from_i64(0),
            den: one(),
        };
    }
    Rat {
        num: IntValue::from_i128(num),
        den: IntValue::from_i128(den),
    }
}

/// `a/b * c/d` for reduced fractions with `b, d > 0`: cancel across first,
/// then the products are already in lowest terms.
fn small_mul(a: i64, b: i64, c: i64, d: i64) -> Rat {
    let g1 = gcd_u64(a.unsigned_abs(), d as u64).max(1) as i128;
    let g2 = gcd_u64(c.unsigned_abs(), b as u64).max(1) as i128;
    let num = (i128::from(a) / g1) * (i128::from(c) / g2);
    let den = (i128::from(b) / g2) * (i128::from(d) / g1);
    from_reduced(num, den)
}

/// `a/b ± c/d` for reduced fractions with `b, d > 0` (Knuth 4.5.1).
fn small_add(a: i64, b: i64, c: i64, d: i64, subtract: bool) -> Rat {
    let c = if subtract { -i128::from(c) } else { i128::from(c) };
    let d1 = gcd_u64(b as u64, d as u64);
    if d1 == 1 {
        // |a·d| and |c·b| are below 2¹²⁶, so their sum fits.
        let num = i128::from(a) * i128::from(d) + c * i128::from(b);
        return from_reduced(num, i128::from(b) * i128::from(d));
    }
    let d1 = i128::from(d1);
    let t = i128::from(a) * (i128::from(d) / d1) + c * (i128::from(b) / d1);
    // gcd(t, d1) through t mod d1; it is d1 itself when t is a multiple.
    let d2 = i128::from(gcd_u64((t.unsigned_abs() % d1 as u128) as u64, d1 as u64));
    from_reduced(t / d2, (i128::from(b) / d1) * (i128::from(d) / d2))
}

impl Rat {
    fn normalized(mut num: IntValue, mut den: IntValue) -> Self {
        if den.is_negative() {
            num = num.negated();
            den = den.negated();
        }
        let common = gcd(&num, &den);
        if !common.is_zero() && common != one() {
            num = divide(&num, &common).expect("non-zero gcd").0;
            den = divide(&den, &common).expect("non-zero gcd").0;
        }
        if num.is_zero() {
            den = one();
        }
        Self { num, den }
    }

    /// `rat(n, d)` и `n / d` над целыми.
    pub fn new(num: &IntValue, den: &IntValue) -> Result<Self> {
        if den.is_zero() {
            return Err("Division by zero".into());
        }
        if let (Some(n), Some(d)) = (num.to_i64(), den.to_i64()) {
            // Words: one u64 gcd, no IntValue arithmetic (a clock reading is rat(ns, 10⁹)).
            let g = i128::from(gcd_u64(n.unsigned_abs(), d.unsigned_abs()));
            let (n, d) = if d < 0 { (-i128::from(n), -i128::from(d)) } else { (i128::from(n), i128::from(d)) };
            return Ok(from_reduced(n / g, d / g));
        }
        Ok(Self::normalized(num.clone(), den.clone()))
    }

    pub fn from_int(value: &IntValue) -> Self {
        Self {
            num: value.clone(),
            den: one(),
        }
    }

    /// `float.rat()`: точная дробь канонической десятичной записи float.
    pub fn from_float(value: f64) -> Self {
        let text = crate::float::text(value);
        let (mantissa, exponent) = match text.split_once('e') {
            Some((mantissa, exponent)) => (
                mantissa.to_string(),
                exponent.parse::<i32>().expect("float text exponent"),
            ),
            None => (text.clone(), 0),
        };
        let (negative, mantissa) = match mantissa.strip_prefix('-') {
            Some(rest) => (true, rest.to_string()),
            None => (false, mantissa),
        };
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((&mantissa, ""));
        let digits = IntValue::from_decimal_digits(&format!("{whole}{fraction}"))
            .expect("float text digits");
        let digits = if negative { digits.negated() } else { digits };
        let scale = fraction.len() as i32 - exponent;
        if scale <= 0 {
            Self {
                num: multiply(&digits, &pow10(scale.unsigned_abs())),
                den: one(),
            }
        } else {
            Self::normalized(digits, pow10(scale as u32))
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        if let (Some((a, b)), Some((c, d))) = (small_parts(self), small_parts(other)) {
            return small_add(a, b, c, d, false);
        }
        Self::normalized(
            add(
                &multiply(&self.num, &other.den),
                &multiply(&other.num, &self.den),
            ),
            multiply(&self.den, &other.den),
        )
    }

    pub fn sub(&self, other: &Self) -> Self {
        if let (Some((a, b)), Some((c, d))) = (small_parts(self), small_parts(other)) {
            return small_add(a, b, c, d, true);
        }
        Self::normalized(
            subtract(
                &multiply(&self.num, &other.den),
                &multiply(&other.num, &self.den),
            ),
            multiply(&self.den, &other.den),
        )
    }

    pub fn mul(&self, other: &Self) -> Self {
        if let (Some((a, b)), Some((c, d))) = (small_parts(self), small_parts(other)) {
            return small_mul(a, b, c, d);
        }
        Self::normalized(
            multiply(&self.num, &other.num),
            multiply(&self.den, &other.den),
        )
    }

    pub fn div(&self, other: &Self) -> Result<Self> {
        if other.num.is_zero() {
            return Err("Division by zero".into());
        }
        if let (Some((a, b)), Some((c, d))) = (small_parts(self), small_parts(other)) {
            // The reciprocal d/c with a positive denominator; -i64::MIN does not fit.
            if c != i64::MIN {
                return Ok(if c < 0 { small_mul(a, b, -d, -c) } else { small_mul(a, b, d, c) });
            }
        }
        Ok(Self::normalized(
            multiply(&self.num, &other.den),
            multiply(&self.den, &other.num),
        ))
    }

    /// Остаток со знаком делимого: `a - b * trunc(a / b)` (D-031).
    pub fn modulo(&self, other: &Self) -> Result<Self> {
        if other.num.is_zero() {
            return Err("Modulo by zero".into());
        }
        let quotient = divide(
            &multiply(&self.num, &other.den),
            &multiply(&self.den, &other.num),
        )
        .expect("non-zero divisor")
        .0;
        Ok(self.sub(&other.mul(&Self::from_int(&quotient))))
    }

    pub fn neg(&self) -> Self {
        Self {
            num: self.num.negated(),
            den: self.den.clone(),
        }
    }

    pub fn abs(&self) -> Self {
        if self.num.is_negative() {
            self.neg()
        } else {
            self.clone()
        }
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        if let (Some((a, b)), Some((c, d))) = (small_parts(self), small_parts(other)) {
            return (i128::from(a) * i128::from(d)).cmp(&(i128::from(c) * i128::from(b)));
        }
        compare(
            &multiply(&self.num, &other.den),
            &multiply(&other.num, &self.den),
        )
    }

    pub fn sign(&self) -> i64 {
        self.num.signum()
    }

    pub fn numerator(&self) -> &IntValue {
        &self.num
    }

    pub fn denominator(&self) -> &IntValue {
        &self.den
    }

    /// Усечение к нулю.
    pub fn to_int(&self) -> IntValue {
        divide(&self.num, &self.den).expect("positive denominator").0
    }

    /// The nearest binary64 to the exact fraction, ties to even (#1474):
    /// one rounding, never through an intermediate decimal. Below half the
    /// smallest subnormal the result is a zero with the fraction's sign; at
    /// or past `f64::MAX` plus half its ulp there is no finite value, and
    /// that is the error.
    pub fn to_float(&self) -> Result<f64> {
        nearest_binary64(self).ok_or_else(|| "Cannot convert rat to float: expected a finite binary64 value".into())
    }

    /// Усечение к нулю, затем 0..255; `context` — номер операнда `@byte()`.
    pub fn to_byte(&self, context: Option<&str>) -> Result<u8> {
        let truncated = self.to_int();
        truncated
            .to_i64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(|| {
                let message = format!("Cannot convert rat value {self} to byte: expected 0..255");
                match context {
                    Some(context) => format!("{context}: {message}"),
                    None => message,
                }
            })
    }
}

/// `num/den` rounded once to binary64, ties to even; `None` when it rounds
/// to infinity.
///
/// When both parts are exact in binary64 (|n|, d ≤ 2⁵³) their IEEE quotient is
/// already the correctly rounded one. Otherwise the magnitude is scaled by
/// `2^shift` so that the integer quotient `q` has 55 or 56 bits; `q`, the
/// sticky bit (a nonzero remainder) and the exponent then decide the one
/// rounding, at the precision of a normal number (53 bits) or of a
/// subnormal (fewer, the last bit worth 2⁻¹⁰⁷⁴).
fn nearest_binary64(value: &Rat) -> Option<f64> {
    use num_bigint::BigUint;
    use num_traits::{ToPrimitive, Zero};
    const EXACT: u64 = 1 << 53;
    if value.num.is_zero() {
        return Some(0.0);
    }
    if let Some((n, d)) = small_parts(value)
        && n.unsigned_abs() <= EXACT
        && d.unsigned_abs() <= EXACT
    {
        return Some(n as f64 / d as f64);
    }
    let negative = value.num.is_negative();
    let num = value.num.as_big();
    let den = value.den.as_big();
    let (num, den): (&BigUint, &BigUint) = (num.as_bigint().magnitude(), den.as_bigint().magnitude());
    // 2^(e-1) < num/den < 2^(e+1).
    let e = num.bits() as i64 - den.bits() as i64;
    let sign = if negative { 1u64 << 63 } else { 0 };
    // At or past 2^1024 (e - 1 >= 1024): no finite value.
    if e > 1024 {
        return None;
    }
    if e < -1075 {
        // Below 2⁻¹⁰⁷⁵ (e + 1 <= -1075), half the smallest subnormal: a signed zero.
        return Some(f64::from_bits(sign));
    }
    let shift = 55 - e;
    let (q, rest) = if shift >= 0 {
        let scaled: BigUint = num << shift as usize;
        (&scaled / den, scaled % den)
    } else {
        let scaled: BigUint = den << (-shift) as usize;
        (num / &scaled, num % &scaled)
    };
    let q = q.to_u64().expect("the quotient has at most 56 bits");
    let sticky = !rest.is_zero();
    let width = 64 - i64::from(q.leading_zeros());
    // num/den lies in [2^top, 2^(top+1)).
    let top = width - 1 - shift;
    // The exponent of the result's last bit: 52 below the top for a normal
    // number, never below the subnormals' 2⁻¹⁰⁷⁴.
    let last = (top - 52).max(-1074);
    let drop = last + shift;
    debug_assert!(drop >= 2);
    if drop > width {
        // Below half the last bit (q < 2^width <= half): a signed zero.
        return Some(f64::from_bits(sign));
    }
    // 2 <= drop <= width <= 56.
    let drop = drop as u32;
    let mut mantissa = q >> drop;
    let rest_bits = q & ((1u64 << drop) - 1);
    let half = 1u64 << (drop - 1);
    let up = rest_bits > half || (rest_bits == half && (sticky || mantissa & 1 == 1));
    if up {
        mantissa += 1;
    }
    let mut last = last;
    if mantissa == EXACT {
        // The carry made it 2^53 ulps: one bit wider, the next exponent.
        mantissa >>= 1;
        last += 1;
    }
    let bits = if mantissa < 1 << 52 {
        // A subnormal: the exponent field is zero.
        debug_assert_eq!(last, -1074);
        mantissa
    } else {
        let biased = last + 52 + 1023;
        if biased >= 2047 {
            return None;
        }
        ((biased as u64) << 52) | (mantissa - (1 << 52))
    };
    Some(f64::from_bits(sign | bits))
}

impl fmt::Display for Rat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.den == one() {
            write!(f, "{}", self.num)
        } else {
            write!(f, "{}/{}", self.num, self.den)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rat(n: i64, d: i64) -> Rat {
        Rat::new(&IntValue::from_i64(n), &IntValue::from_i64(d)).unwrap()
    }

    #[test]
    fn fractions_are_reduced_with_positive_denominators() {
        assert_eq!(rat(6, -4).to_string(), "-3/2");
        assert_eq!(rat(0, -5).to_string(), "0");
        assert_eq!(rat(1, 2).add(&rat(1, 3)).to_string(), "5/6");
        assert_eq!(rat(-7, 2).modulo(&rat(1, 1)).unwrap().to_string(), "-1/2");
        assert_eq!(rat(-7, 2).to_int(), IntValue::from_i64(-3));
        assert!(rat(1, 3).div(&rat(0, 1)).is_err());
    }

    #[test]
    fn float_conversions_use_canonical_decimal_text() {
        assert_eq!(Rat::from_float(0.1).to_string(), "1/10");
        assert_eq!(Rat::from_float(1e21).to_string(), "1000000000000000000000");
        assert_eq!(Rat::from_float(-2.5e-7).to_string(), "-1/4000000");
        assert_eq!(rat(1, 3).to_float().unwrap(), 1.0 / 3.0);
        assert_eq!(rat(-2, 3).to_float().unwrap(), -2.0 / 3.0);
        assert_eq!(rat(1, 10).to_float().unwrap(), 0.1);
        assert_eq!(
            rat(300, 1).to_byte(None).unwrap_err(),
            "Cannot convert rat value 300 to byte: expected 0..255"
        );
    }
    /// The word fast paths (#1180) agree with the general arithmetic over
    /// `Big` on edge values and on a deterministic spread of fractions.
    #[test]
    fn word_fast_paths_agree_with_big_arithmetic() {
        fn reference(op: usize, x: &Rat, y: &Rat) -> Option<Rat> {
            let (a, b, c, d) = (&x.num, &x.den, &y.num, &y.den);
            match op {
                0 => Some(Rat::normalized(add(&multiply(a, d), &multiply(c, b)), multiply(b, d))),
                1 => Some(Rat::normalized(subtract(&multiply(a, d), &multiply(c, b)), multiply(b, d))),
                2 => Some(Rat::normalized(multiply(a, c), multiply(b, d))),
                _ if c.is_zero() => None,
                _ => Some(Rat::normalized(multiply(a, d), multiply(b, c))),
            }
        }
        let edges = [
            0,
            1,
            -1,
            2,
            -2,
            7,
            1_000_000_000,
            -1_000_000_000,
            1_700_000_000_123_456_789,
            i64::MAX,
            i64::MIN,
            i64::MIN + 1,
            i64::MAX - 1,
            3_037_000_499,
            4_611_686_018_427_387_904,
        ];
        let mut values: Vec<Rat> = Vec::new();
        for &n in &edges {
            for &d in &[1, 2, 3, 10, 1_000_000_000, i64::MAX, 4_611_686_018_427_387_904, 999_999_937] {
                values.push(rat_parts(n, d));
            }
        }
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            state
        };
        for _ in 0..150 {
            let n = (next() as i64) >> (next() % 63);
            let d = ((next() >> 1) as i64 >> (next() % 62)).max(1);
            values.push(rat_parts(n, d));
        }
        for &n in &edges {
            for &d in &edges {
                if d != 0 {
                    let made = Rat::new(&IntValue::from_i64(n), &IntValue::from_i64(d)).unwrap();
                    assert_eq!(made, Rat::normalized(IntValue::from_i64(n), IntValue::from_i64(d)), "rat({n}, {d})");
                }
            }
        }
        for x in &values {
            for y in &values {
                assert_eq!(x.add(y), reference(0, x, y).unwrap(), "{x} + {y}");
                assert_eq!(x.sub(y), reference(1, x, y).unwrap(), "{x} - {y}");
                assert_eq!(x.mul(y), reference(2, x, y).unwrap(), "{x} * {y}");
                match reference(3, x, y) {
                    Some(quotient) => assert_eq!(x.div(y).unwrap(), quotient, "{x} / {y}"),
                    None => assert!(x.div(y).is_err()),
                }
                let expected = compare(&multiply(&x.num, &y.den), &multiply(&y.num, &x.den));
                assert_eq!(x.compare(y), expected, "{x} <=> {y}");
            }
        }
    }

    fn big_rat(num: &str, den: &str) -> Rat {
        Rat::new(&IntValue::parse(num).unwrap(), &IntValue::parse(den).unwrap()).unwrap()
    }

    fn two_pow(exponent: u32) -> IntValue {
        IntValue::from_big(crate::bignum::Big::from_u64(2).power(exponent))
    }

    /// `2^exponent` as a fraction, for either sign of the exponent.
    fn pow2(exponent: i32) -> Rat {
        if exponent >= 0 {
            Rat::normalized(two_pow(exponent as u32), one())
        } else {
            Rat::normalized(one(), two_pow(exponent.unsigned_abs()))
        }
    }

    /// The exact value of a finite float, as a fraction (not through text).
    fn exact(value: f64) -> Rat {
        let bits = value.to_bits();
        let biased = ((bits >> 52) & 0x7ff) as i32;
        let fraction = bits & ((1 << 52) - 1);
        let (mantissa, exponent) =
            if biased == 0 { (fraction, -1074) } else { (fraction | (1 << 52), biased - 1075) };
        let magnitude = Rat::normalized(IntValue::from_i128(i128::from(mantissa)), one()).mul(&pow2(exponent));
        if value.is_sign_negative() { magnitude.neg() } else { magnitude }
    }

    fn distance(a: &Rat, b: &Rat) -> Rat {
        let d = a.sub(b);
        if d.sign() < 0 { d.neg() } else { d }
    }

    /// An independent check of the conversion (#1474): `got` is no farther
    /// from `r` than either neighbour, and a tie keeps the even mantissa;
    /// an error means `r` is at least `f64::MAX` plus half its ulp.
    fn check_nearest(r: &Rat) {
        let got = r.to_float();
        let negative = r.sign() < 0;
        let magnitude = if negative { r.neg() } else { r.clone() };
        let limit = exact(f64::MAX).add(&pow2(970));
        let Ok(got) = got else {
            assert!(magnitude.compare(&limit).is_ge(), "{r}: error below the overflow limit");
            return;
        };
        assert!(magnitude.compare(&limit).is_lt(), "{r}: {got} past the overflow limit");
        assert_eq!(got.is_sign_negative(), negative, "{r}: sign of {got}");
        let got = got.abs();
        let here = distance(&magnitude, &exact(got));
        let bits = got.to_bits();
        let mut neighbours = vec![if got == f64::MAX { pow2(1024) } else { exact(f64::from_bits(bits + 1)) }];
        if bits > 0 {
            neighbours.push(exact(f64::from_bits(bits - 1)));
        }
        for neighbour in neighbours {
            let there = distance(&magnitude, &neighbour);
            match here.compare(&there) {
                Ordering::Less => {}
                Ordering::Equal => assert_eq!(bits & 1, 0, "{r}: a tie must keep the even mantissa, got {got:e}"),
                Ordering::Greater => panic!("{r}: {got:e} is not the nearest (neighbour {neighbour})"),
            }
        }
    }

    /// #1474: the exact quotient, rounded once. The ticket's value is just
    /// above the midpoint between 1 and 1 + 2⁻⁵²; through 34 decimal digits it
    /// rounded to 1.0.
    #[test]
    fn rat_to_float_rounds_once_to_the_nearest_binary64() {
        let ticket = big_rat("9007199254740993", "9007199254740992")
            .add(&Rat::normalized(one(), pow10(40)));
        assert_eq!(ticket.to_float().unwrap(), 1.000_000_000_000_000_2);
        check_nearest(&ticket);
        // Ties to even around 1: (2⁵³ + 1)/2⁵³ stays 1, (2⁵³ + 3)/2⁵³ goes up.
        let ulp = f64::EPSILON;
        assert_eq!(big_rat("9007199254740993", "9007199254740992").to_float().unwrap(), 1.0);
        assert_eq!(big_rat("9007199254740995", "9007199254740992").to_float().unwrap(), 1.0 + 2.0 * ulp);
        assert_eq!(big_rat("-9007199254740993", "9007199254740992").to_float().unwrap(), -1.0);
        // Just below the tie goes down; just above goes up.
        let below = big_rat("9007199254740993", "9007199254740992").sub(&Rat::normalized(one(), pow10(60)));
        assert_eq!(below.to_float().unwrap(), 1.0);
        // Below a power of two the ulp is half as wide: 1 - 2⁻⁵⁴ is a tie
        // between 1 - 2⁻⁵³ (odd) and 1 (even).
        assert_eq!(one_minus(54).to_float().unwrap(), 1.0);
        assert_eq!(one_minus(53).to_float().unwrap(), 1.0 - ulp / 2.0);
        assert_eq!(one_minus(55).to_float().unwrap(), 1.0);
        // Subnormals: 2⁻¹⁰⁷⁴ is the smallest; half of it ties to zero, just
        // above half rounds up, 3/4 of it rounds up, 3/2 of it ties to 2.
        let tiny = f64::from_bits(1);
        assert_eq!(pow2(-1074).to_float().unwrap(), tiny);
        assert_eq!(pow2(-1075).to_float().unwrap().to_bits(), 0);
        assert_eq!(pow2(-1075).neg().to_float().unwrap().to_bits(), (-0.0f64).to_bits());
        assert_eq!(pow2(-1075).add(&pow2(-1200)).to_float().unwrap(), tiny);
        assert_eq!(pow2(-1076).mul(&Rat::normalized(IntValue::from_i64(3), one())).to_float().unwrap(), tiny);
        assert_eq!(pow2(-1075).mul(&Rat::normalized(IntValue::from_i64(3), one())).to_float().unwrap(), 2.0 * tiny);
        assert_eq!(pow2(-5000).to_float().unwrap().to_bits(), 0);
        assert_eq!(pow2(-1022).to_float().unwrap(), f64::MIN_POSITIVE);
        // The largest subnormal plus half its ulp ties up to the smallest normal.
        let carry = exact(f64::from_bits((1 << 52) - 1)).add(&pow2(-1075));
        assert_eq!(carry.to_float().unwrap(), f64::MIN_POSITIVE);
        // The top: f64::MAX, then MAX + half ulp is a tie that rounds to
        // infinity (the odd mantissa goes up), which is the error.
        assert_eq!(exact(f64::MAX).to_float().unwrap(), f64::MAX);
        let half_past = exact(f64::MAX).add(&pow2(970));
        assert!(half_past.to_float().is_err());
        assert_eq!(half_past.sub(&pow2(-10)).to_float().unwrap(), f64::MAX);
        assert!(half_past.neg().sub(&pow2(-10)).to_float().is_err());
        assert_eq!(half_past.neg().add(&pow2(-10)).to_float().unwrap(), -f64::MAX);
        assert!(pow2(5000).to_float().is_err());
        assert_eq!(pow2(1023).to_float().unwrap(), 2f64.powi(1023));
        for r in [ticket, below, carry, half_past, pow2(-1075), pow2(1023)] {
            check_nearest(&r);
            check_nearest(&r.neg());
        }
    }

    fn one_minus(exponent: i32) -> Rat {
        Rat::normalized(one(), one()).sub(&pow2(-exponent))
    }

    /// #1474, differential: a decimal `D·10^k` built as a fraction converts
    /// exactly as Rust's `f64` parse of the same text (correctly rounded);
    /// any fraction passes the big-integer nearest check.
    #[test]
    fn rat_to_float_agrees_with_independent_conversions() {
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for round in 0..4000 {
            let length = 1 + (next() % 40) as usize;
            let mut digits: String = (0..length).map(|_| char::from(b'0' + (next() % 10) as u8)).collect();
            if round % 5 == 0 {
                // A run of nines or zeros sits on or near a halfway point.
                let filler = if next() % 2 == 0 { '9' } else { '0' };
                digits.push_str(&filler.to_string().repeat(20));
                digits.push(char::from(b'1' + (next() % 9) as u8));
            }
            let exponent = (next() % 700) as i32 - 350 - if round % 7 == 0 { 600 } else { 0 };
            let negative = next() % 2 == 0;
            let text = format!("{}{digits}e{exponent}", if negative { "-" } else { "" });
            // A rational zero has no sign.
            let expected = if text.parse::<f64>().unwrap() == 0.0 && digits.bytes().all(|b| b == b'0') {
                0.0
            } else {
                text.parse::<f64>().unwrap()
            };
            let digits = IntValue::from_decimal_digits(&digits).unwrap();
            let digits = if negative { digits.negated() } else { digits };
            let r = if exponent >= 0 {
                Rat::normalized(multiply(&digits, &pow10(exponent as u32)), one())
            } else {
                Rat::normalized(digits, pow10(exponent.unsigned_abs()))
            };
            match r.to_float() {
                Ok(got) => assert_eq!(got.to_bits(), expected.to_bits(), "{text}"),
                Err(_) => assert!(expected.is_infinite(), "{text}"),
            }
        }
        // Halfway points of random floats, exactly: m·2^e + 2^(e-1).
        for _ in 0..2000 {
            let bits = next() & !(1 << 63);
            let value = f64::from_bits(bits);
            if !value.is_finite() || value == f64::MAX {
                continue;
            }
            let next_up = f64::from_bits(bits + 1);
            let middle = exact(value).add(&exact(next_up)).mul(&Rat::normalized(one(), IntValue::from_i64(2)));
            let even = if bits & 1 == 0 { value } else { next_up };
            assert_eq!(middle.to_float().unwrap().to_bits(), even.to_bits(), "{middle}");
            check_nearest(&middle);
            let nudge = pow2(-1200);
            assert_eq!(middle.add(&nudge).to_float().unwrap(), next_up);
            assert_eq!(middle.sub(&nudge).to_float().unwrap(), value);
        }
        // Arbitrary fractions with big parts, checked against the neighbours.
        for _ in 0..1500 {
            let (a, b) = (1 + next() % 20, 1 + next() % 20);
            let mut part = |words: u64| {
                let mut v = IntValue::from_i64(0);
                for _ in 0..words {
                    v = add(&multiply(&v, &IntValue::from_i128(1 << 64)), &IntValue::from_i128(i128::from(next())));
                }
                if v.is_zero() { one() } else { v }
            };
            let r = Rat::normalized(part(a), part(b));
            check_nearest(&r);
            check_nearest(&r.neg());
        }
        for &(n, d) in &[(1, 3), (2, 3), (1, 10), (i64::MAX, 3), (i64::MIN, 7), (9_007_199_254_740_993, 1)] {
            check_nearest(&rat_parts(n, d));
        }
    }

    fn rat_parts(n: i64, d: i64) -> Rat {
        Rat::new(&IntValue::from_i64(n), &IntValue::from_i64(d)).unwrap()
    }
}
