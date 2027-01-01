//! Числовые natives: генератор PCG `runtime/random` и `runtime/random_distribution`. Тексты отказов — как у Perl-provider.
//! Элементарные функции (`ln`, `exp`, `cos`, …) — libm хоста; контракт допускает
//! для `Math` погрешность в 1 ulp, так что последний бит может различаться.
use super::support::{byte_array, failed, failure, float, handle, int, new_handle};
use super::Error;
use crate::bignum::Big;
use crate::{IntValue, Value, abi::Native};
use std::cell::Cell;

fn operation(native: Native) -> &'static str {
    native.name()
}

// ---- runtime/random: PCG XSH-RR ----

#[derive(Debug)]
struct Pcg {
    state: Cell<u64>,
}

const MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const INCREMENT: u64 = 1_442_695_040_888_963_407;

impl Pcg {
    fn advance(&self) -> u64 {
        let old = self.state.get();
        self.state.set(old.wrapping_mul(MULTIPLIER).wrapping_add(INCREMENT));
        let shifted = (((old >> 18) ^ old) >> 27) as u32;
        let rotation = (old >> 59) as u32;
        u64::from(shifted.rotate_right(rotation))
    }
}

fn next_after(from: f64, toward: f64) -> f64 {
    if from == toward {
        return toward;
    }
    if from == 0.0 {
        return if toward > 0.0 { f64::from_bits(1) } else { -f64::from_bits(1) };
    }
    let bits = from.to_bits();
    let up = (toward > from) == (from > 0.0);
    f64::from_bits(if up { bits + 1 } else { bits - 1 })
}

pub fn execute(native: Native, args: &[Value]) -> Result<Value, Error> {
    let name = operation(native);
    match name {
        "pcg_state" => {
            let pcg = Pcg { state: Cell::new(0) };
            pcg.advance();
            let seed = crate::integer::divide(
                int(&args[0])?,
                &IntValue::from_big(Big::from_u64(2).power(64)),
            )
            .expect("non-zero")
            .1;
            let seed = if seed.is_negative() {
                crate::integer::add(&seed, &IntValue::from_big(Big::from_u64(2).power(64)))
            } else {
                seed
            };
            let low = u64::try_from(
                seed.to_string().parse::<u128>().expect("bounded seed"),
            )
            .expect("64-bit seed");
            pcg.state.set(pcg.state.get().wrapping_add(low));
            pcg.advance();
            Ok(new_handle(pcg))
        }
        "pcg_integer" => {
            let pcg = handle::<Pcg>(&args[0])?;
            let (start, stop) = (int(&args[1])?, int(&args[2])?);
            if crate::integer::compare(start, stop).is_ge() {
                return Err(failure(
                    "core.random",
                    "invalid_input",
                    native,
                    "Random range must be non-empty",
                ));
            }
            let span = crate::integer::subtract(stop, start);
            // Выборка — пара выходов (старший, младший) на каждое 64-битное
            // слово, которое нужно числу span - 1; до 2^64 это одна пара, как
            // всегда. Выборка ниже 2^(64·слов) mod span тянется заново (#507).
            if let Some(small) = span.to_i64() {
                // span < 2^63: та же выборка и тот же ответ без больших чисел.
                let small = small.unsigned_abs();
                let threshold = small.wrapping_neg() % small;
                loop {
                    let high = pcg.advance();
                    let low = pcg.advance();
                    let sample = (high << 32) | low;
                    if sample >= threshold {
                        let offset = IntValue::from_u128(u128::from(sample % small));
                        return Ok(Value::Int(crate::integer::add(start, &offset)));
                    }
                }
            }
            let largest = crate::integer::subtract(&span, &IntValue::from_i64(1));
            let words = largest.to_big().bits().div_ceil(64).max(1);
            let exponent = u32::try_from(64 * words).map_err(|_| {
                failure("core.random", "resource_exhausted", native, "Random range is too wide")
            })?;
            let modulus = IntValue::from_big(Big::from_u64(2).power(exponent));
            let threshold = crate::integer::divide(&modulus, &span).expect("non-zero").1;
            let word = Big::from_u64(2).power(64);
            loop {
                let mut sample = Big::zero();
                for _ in 0..words {
                    let high = pcg.advance();
                    let low = pcg.advance();
                    sample = sample.multiply(&word).add(&Big::from_u64((high << 32) | low));
                }
                let sample = IntValue::from_big(sample);
                if crate::integer::compare(&sample, &threshold).is_ge() {
                    let offset = crate::integer::divide(&sample, &span).expect("non-zero").1;
                    return Ok(Value::Int(crate::integer::add(start, &offset)));
                }
            }
        }
        "pcg_float" => {
            let pcg = handle::<Pcg>(&args[0])?;
            let high = pcg.advance() >> 5;
            let low = pcg.advance() >> 6;
            Ok(Value::Float(
                (high as f64 * 67_108_864.0 + low as f64) / 9_007_199_254_740_992.0,
            ))
        }
        "pcg_bytes" => {
            let pcg = handle::<Pcg>(&args[0])?;
            let size = int(&args[1])?;
            if size.is_negative() {
                return Err(failure(
                    "core.random",
                    "invalid_input",
                    native,
                    "Random byte size must be non-negative",
                ));
            }
            let count = size.to_i64().map_or(i32::MAX as usize, |n| n.min(i64::from(i32::MAX)) as usize);
            let mut out = Vec::with_capacity(count);
            while out.len() < count {
                let word = pcg.advance();
                let mut shift = 0;
                while shift < 32 && out.len() < count {
                    out.push((word >> shift) as u8);
                    shift += 8;
                }
            }
            Ok(byte_array(out))
        }
        "distribution_uniform" => {
            let (start, stop, fraction) = (float(&args[0])?, float(&args[1])?, float(&args[2])?);
            let mut result = start * (1.0 - fraction) + stop * fraction;
            if result < start {
                result = start;
            }
            if result >= stop {
                result = next_after(stop, start);
            }
            Ok(Value::Float(result))
        }
        "distribution_log" => {
            let value = float(&args[0])?;
            if value <= 0.0 {
                return Err(failed(native));
            }
            Ok(Value::Float(value.ln()))
        }
        "distribution_exp" => {
            // Language floats are finite: an overflowing exp is refused (#990).
            let value = float(&args[0])?.exp();
            if !value.is_finite() {
                return Err(failed(native));
            }
            Ok(Value::Float(value))
        }
        "distribution_sqrt" => {
            let value = float(&args[0])?;
            if value.is_nan() || value < 0.0 {
                return Err(failed(native));
            }
            Ok(Value::Float(value.sqrt()))
        }
        "distribution_cos" => Ok(Value::Float(float(&args[0])?.cos())),
        "distribution_acos" => {
            let value = float(&args[0])?;
            if !(-1.0..=1.0).contains(&value) {
                return Err(failed(native));
            }
            Ok(Value::Float(value.acos()))
        }
        "distribution_power" => {
            let base = float(&args[0])?;
            if base < 0.0 {
                return Err(failed(native));
            }
            Ok(Value::Float(base.powf(float(&args[1])?)))
        }
        "distribution_angle" => {
            let mut angle = float(&args[0])? % std::f64::consts::TAU;
            if angle < 0.0 {
                angle += std::f64::consts::TAU;
            }
            Ok(Value::Float(angle))
        }
        _ => Err(Error::Unsupported(format!(
            "native provider is not implemented: {}",
            native.symbol()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #990: exp past the float range is refused rather than infinite.
    #[test]
    fn overflowing_exp_is_refused() {
        assert!(execute(Native::RandomDistributionDistributionExp, &[Value::Float(1000.0)]).is_err());
        assert!(execute(Native::RandomDistributionDistributionExp, &[Value::Float(1.0)]).is_ok());
    }
}
