//! Числовые natives: `runtime/statistics`, генератор PCG `runtime/random` и
//! `runtime/random_distribution`. Тексты отказов — как у Perl-provider.
//! Элементарные функции (`ln`, `exp`, `cos`, …) — libm хоста; контракт допускает
//! для `Math` погрешность в 1 ulp, так что последний бит может различаться.
use super::support::{
    array, byte_array, failed, failure, float, handle, int, items, new_handle, string,
};
use super::Error;
use crate::bignum::Big;
use crate::{IntValue, Value, abi::Native};
use std::cell::Cell;

fn operation(native: Native) -> &'static str {
    native.name()
}

// ---- runtime/statistics ----

fn numbers(value: &Value) -> Result<Vec<f64>, Error> {
    items(value)?.iter().map(|item| Ok(item.as_float()?)).collect()
}

fn sum(values: &[f64]) -> f64 {
    let (mut sum, mut correction) = (0.0f64, 0.0f64);
    for value in values {
        let revised = sum + value;
        correction += if sum.abs() >= value.abs() {
            (sum - revised) + value
        } else {
            (value - revised) + sum
        };
        sum = revised;
    }
    sum + correction
}

fn mean(values: &[f64]) -> f64 {
    let count = values.len() as f64;
    sum(&values.iter().map(|value| value / count).collect::<Vec<_>>())
}

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut copy = values.to_vec();
    copy.sort_by(f64::total_cmp);
    copy
}

fn interpolate(left: f64, right: f64, part: i64, whole: i64) -> f64 {
    let weight = part as f64 / whole as f64;
    left * (1.0 - weight) + right * weight
}

/// Моменты пары: число, средние, суммы квадратов и произведений.
fn paired(left: &[f64], right: &[f64]) -> [f64; 6] {
    let mut count = 0.0;
    let (mut left_mean, mut right_mean) = (0.0, 0.0);
    let (mut left_squares, mut right_squares, mut products) = (0.0, 0.0, 0.0);
    for (l, r) in left.iter().zip(right) {
        count += 1.0;
        let left_delta = l - left_mean;
        let right_delta = r - right_mean;
        left_mean += left_delta / count;
        right_mean += right_delta / count;
        left_squares += left_delta * (l - left_mean);
        right_squares += right_delta * (r - right_mean);
        products += left_delta * (r - right_mean);
    }
    [count, left_mean, right_mean, left_squares, right_squares, products]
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
        "statistics_mean" => {
            let values = numbers(&args[0])?;
            if values.is_empty() {
                return Err(failed(native));
            }
            Ok(Value::Float(mean(&values)))
        }
        "statistics_geometric_mean" => {
            let values = numbers(&args[0])?;
            if values.contains(&0.0) {
                return Ok(Value::Float(0.0));
            }
            let logs: Vec<f64> = values.iter().map(|value| value.ln()).collect();
            Ok(Value::Float(mean(&logs).exp()))
        }
        "statistics_harmonic_mean" => {
            let values = numbers(&args[0])?;
            if values.contains(&0.0) {
                return Ok(Value::Float(0.0));
            }
            let smallest = sorted(&values)[0];
            let ratios: Vec<f64> = values.iter().map(|value| smallest / value).collect();
            Ok(Value::Float(smallest * values.len() as f64 / sum(&ratios)))
        }
        "statistics_median" => {
            let ordered = sorted(&numbers(&args[0])?);
            if ordered.is_empty() {
                return Err(failed(native));
            }
            let middle = ordered.len() / 2;
            if ordered.len() % 2 == 1 {
                return Ok(Value::Float(ordered[middle]));
            }
            Ok(Value::Float(match string(&args[1])? {
                "low" => ordered[middle - 1],
                "high" => ordered[middle],
                "middle" => ordered[middle - 1] / 2.0 + ordered[middle] / 2.0,
                _ => return Err(failed(native)),
            }))
        }
        "statistics_quantiles" => {
            let ordered = sorted(&numbers(&args[0])?);
            let count = int(&args[1])?.to_i64().unwrap_or(0);
            let method = string(&args[2])?;
            let length = ordered.len() as i64;
            if length < 2 {
                return Err(failed(native));
            }
            let mut result = Vec::new();
            match method {
                "inclusive" => {
                    let span = length - 1;
                    for index in 1..count {
                        let scaled = index * span;
                        let position = (scaled / count) as usize;
                        result.push(Value::Float(interpolate(
                            ordered[position],
                            ordered[position + 1],
                            scaled % count,
                            count,
                        )));
                    }
                }
                "exclusive" => {
                    let span = length + 1;
                    for index in 1..count {
                        let scaled = index * span;
                        let position = (scaled / count).clamp(1, length - 1);
                        // Past the ends the weight leaves [0, 1] and the cut
                        // extrapolates, as Python's statistics does; the
                        // remainder of the unclamped position is wrong there (#990).
                        let part = scaled - position * count;
                        let position = position as usize;
                        result.push(Value::Float(interpolate(
                            ordered[position - 1],
                            ordered[position],
                            part,
                            count,
                        )));
                    }
                }
                _ => return Err(failed(native)),
            }
            Ok(array(result))
        }
        "statistics_variance" => {
            let values = numbers(&args[0])?;
            let sample = args[1].as_bool()?;
            let (mut count, mut mean, mut squares) = (0.0f64, 0.0f64, 0.0f64);
            for value in &values {
                count += 1.0;
                let delta = value - mean;
                mean += delta / count;
                squares += delta * (value - mean);
            }
            Ok(Value::Float(squares / if sample { count - 1.0 } else { count }))
        }
        "statistics_paired_valid" | "statistics_paired" => {
            let moments = paired(&numbers(&args[0])?, &numbers(&args[1])?);
            let result = string(&args[2])?;
            if name == "statistics_paired_valid" {
                return Ok(Value::Bool(match result {
                    "covariance" => true,
                    "correlation" => moments[3] > 0.0 && moments[4] > 0.0,
                    "slope" | "intercept" => moments[3] > 0.0,
                    _ => return Err(failed(native)),
                }));
            }
            Ok(Value::Float(match result {
                "covariance" => moments[5] / (moments[0] - 1.0),
                "correlation" => moments[5] / moments[3].sqrt() / moments[4].sqrt(),
                "slope" => moments[5] / moments[3],
                "intercept" => moments[2] - moments[5] / moments[3] * moments[1],
                _ => return Err(failed(native)),
            }))
        }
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
mod statistics_tests {
    use super::*;

    fn floats(value: Value) -> Vec<f64> {
        match value {
            Value::Array(array) => (0..array.len())
                .map(|index| match array.get(index) {
                    Some(Value::Float(value)) => value,
                    other => panic!("not a float: {other:?}"),
                })
                .collect(),
            other => panic!("not an array: {other:?}"),
        }
    }

    /// #990: exclusive cut points of a sparse sample extrapolate past the ends
    /// and stay ordered, as Python's statistics.quantiles gives them.
    #[test]
    fn exclusive_quantiles_of_a_sparse_sample_are_ordered() {
        let call = |values: Vec<f64>, count: i64| {
            let values = array(values.into_iter().map(Value::Float).collect());
            execute(
                Native::StatisticsStatisticsQuantiles,
                &[values, Value::Int(IntValue::from_i64(count)), Value::Str("exclusive".into())],
            )
        };
        assert_eq!(
            floats(call(vec![1.0, 2.0], 8).expect("quantiles")),
            vec![0.375, 0.75, 1.125, 1.5, 1.875, 2.25, 2.625]
        );
        assert_eq!(floats(call(vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], 4).expect("quantiles")), vec![2.25, 4.5, 6.75]);
        assert!(call(vec![1.0], 4).is_err());
    }

    /// #990: an empty sample has no mean or median, and exp past the float
    /// range is refused rather than infinite.
    #[test]
    fn empty_samples_and_overflowing_exp_are_refused() {
        let empty = || array(Vec::new());
        assert!(execute(Native::StatisticsStatisticsMean, &[empty()]).is_err());
        assert!(execute(Native::StatisticsStatisticsMedian, &[empty(), Value::Str("middle".into())]).is_err());
        assert!(execute(Native::RandomDistributionDistributionExp, &[Value::Float(1000.0)]).is_err());
        assert!(execute(Native::RandomDistributionDistributionExp, &[Value::Float(1.0)]).is_ok());
    }
}
