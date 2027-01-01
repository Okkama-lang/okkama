//! `runtime/statistics`: means, medians, quantiles, variances and the moments of pairs, over the floats of an array
//! read from the heap as they are (#1840). The means are rounded once, from an exact sum.
use crate::host::*;
use okkama_runtime_abi::Native;

pub(crate) fn handles(native: Native) -> bool {
    use Native::*;
    matches!(
        native,
        StatisticsStatisticsMean
            | StatisticsStatisticsGeometricMean
            | StatisticsStatisticsHarmonicMean
            | StatisticsStatisticsMedian
            | StatisticsStatisticsQuantiles
            | StatisticsStatisticsVariance
            | StatisticsStatisticsPairedX
    )
}

impl Heap {
    pub(crate) fn native_statistics(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        use Native::*;
        let invalid = || Error(format!("Native invocation \"{}\" failed", native.symbol()));
        let values = self.floats(args[0])?;
        let least = if native == StatisticsStatisticsQuantiles { 2 } else { 1 };
        if values.len() < least {
            return Err(invalid());
        }
        let result = match native {
            StatisticsStatisticsMean => mean(&values),
            StatisticsStatisticsGeometricMean => geometric_mean(&values),
            StatisticsStatisticsHarmonicMean => harmonic_mean(&values),
            StatisticsStatisticsMedian => median(values, self.text(args[1])?).ok_or_else(invalid)?,
            StatisticsStatisticsVariance => {
                let sample = args[1].bits != 0;
                if sample && values.len() < 2 {
                    return Err(invalid());
                }
                variance(&values, sample)
            }
            StatisticsStatisticsQuantiles => {
                let count = self.int64(args[1])?.filter(|count| *count > 1).ok_or_else(invalid)?;
                let inclusive = self.text(args[2])? == "inclusive";
                return self.float_array(quantiles(values, count, inclusive));
            }
            StatisticsStatisticsPairedX => {
                let right = self.floats(args[1])?;
                if right.len() != values.len() {
                    return Err(invalid());
                }
                return self.float_array(paired(&values, &right).to_vec());
            }
            _ => return Err(invalid()),
        };
        finite(result).map(Outcome::Value)
    }

    fn float_array(&mut self, values: Vec<f64>) -> Result<Outcome, Error> {
        let slots = values.into_iter().map(finite).collect::<Result<Vec<_>, _>>()?;
        self.allocate_array(slots).map(Outcome::Value)
    }
}

fn finite(value: f64) -> Result<Slot, Error> {
    if !value.is_finite() {
        return Err(Error("Float value must contain a finite number".into()));
    }
    Ok(Slot { tag: FLOAT, bits: value.to_bits() })
}

/// Neumaier's compensated sum: the sum, rounded, and what the rounding lost.
#[derive(Default)]
struct Exact {
    sum: f64,
    correction: f64,
}

impl Exact {
    fn add(&mut self, value: f64) {
        let next = self.sum + value;
        self.correction +=
            if self.sum.abs() >= value.abs() { (self.sum - next) + value } else { (value - next) + self.sum };
        self.sum = next;
    }

    fn value(&self) -> f64 {
        self.sum + self.correction
    }
}

pub(crate) fn exact_sum(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let mut total = Exact::default();
    values.for_each(|value| total.add(value));
    (total.sum, total.correction)
}

/// The sum is divided once, and what the division leaves is divided again, so equal values have their value as the mean
/// (#1839). Each value is divided first only when the sum is past the float range.
fn mean(values: &[f64]) -> f64 {
    let count = values.len() as f64;
    let (sum, correction) = exact_sum(values.iter().copied());
    let quotient = (sum + correction) / count;
    if quotient.is_finite() {
        let rest = (-quotient).mul_add(count, sum) + correction;
        return quotient + rest / count;
    }
    let (sum, correction) = exact_sum(values.iter().map(|value| value / count));
    sum + correction
}

/// A mean of ratios known without computing: -1 with a negative value, which has none, and 0 with a zero.
fn known(values: &[f64]) -> Option<f64> {
    if values.iter().any(|value| *value < 0.0) {
        return Some(-1.0);
    }
    values.contains(&0.0).then_some(0.0)
}

fn geometric_mean(values: &[f64]) -> f64 {
    known(values).unwrap_or_else(|| {
        let logs: Vec<f64> = values.iter().map(|value| value.ln()).collect();
        mean(&logs).exp()
    })
}

fn harmonic_mean(values: &[f64]) -> f64 {
    known(values).unwrap_or_else(|| {
        let smallest = values.iter().copied().fold(f64::INFINITY, f64::min);
        let (sum, correction) = exact_sum(values.iter().map(|value| smallest / value));
        smallest * (values.len() as f64 / (sum + correction))
    })
}

/// The middle value, found without sorting; `None` for an unknown choice.
fn median(mut values: Vec<f64>, choice: &str) -> Option<f64> {
    let (middle, odd) = (values.len() / 2, values.len() % 2 == 1);
    let (below, high, _) = values.select_nth_unstable_by(middle, f64::total_cmp);
    if odd {
        return Some(*high);
    }
    let low = below.iter().copied().max_by(f64::total_cmp)?;
    match choice {
        "low" => Some(low),
        "high" => Some(*high),
        "middle" => Some(low / 2.0 + *high / 2.0),
        _ => None,
    }
}

/// `count - 1` cut points. The inclusive ones lie between the ends; the exclusive ones of a sparse sample extrapolate
/// past them, as Python's statistics does (#990).
fn quantiles(mut values: Vec<f64>, count: i64, inclusive: bool) -> Vec<f64> {
    values.sort_unstable_by(f64::total_cmp);
    let length = values.len() as i64;
    let (span, first) = if inclusive { (length - 1, 0) } else { (length + 1, 1) };
    (1..count)
        .map(|index| {
            let scaled = index * span;
            let position = (scaled / count).clamp(first, length - 2 + first);
            let weight = (scaled - position * count) as f64 / count as f64;
            let (left, right) = (values[(position - first) as usize], values[(position - first) as usize + 1]);
            if left == right { left } else { left * (1.0 - weight) + right * weight }
        })
        .collect()
}

/// The sum of the products of the distances of left and right from their means; what rounding left in the means is
/// taken back.
fn products(left: &[f64], left_mean: f64, right: &[f64], right_mean: f64) -> f64 {
    let (mut total, mut left_rest, mut right_rest) = (Exact::default(), 0.0f64, 0.0f64);
    for (l, r) in left.iter().zip(right) {
        let (left_delta, right_delta) = (l - left_mean, r - right_mean);
        total.add(left_delta * right_delta);
        left_rest += left_delta;
        right_rest += right_delta;
    }
    total.add(-left_rest * right_rest / left.len() as f64);
    total.value()
}

fn variance(values: &[f64], sample: bool) -> f64 {
    let mean = mean(values);
    products(values, mean, values, mean) / (values.len() - usize::from(sample)) as f64
}

/// Of pairs: the two means, the sums of the squared distances from them and the sum of the products.
fn paired(left: &[f64], right: &[f64]) -> [f64; 5] {
    let (left_mean, right_mean) = (mean(left), mean(right));
    [
        left_mean,
        right_mean,
        products(left, left_mean, left, left_mean),
        products(right, right_mean, right, right_mean),
        products(left, left_mean, right, right_mean),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1839: the mean of equal values is the value, and a sum past the float range still has a mean.
    #[test]
    fn the_mean_of_equal_values_is_the_value() {
        for count in 1..=500 {
            for value in [1.0, 0.1, 1e300, -7.3] {
                assert_eq!(mean(&vec![value; count]), value, "{count} of {value}");
            }
            assert_eq!(harmonic_mean(&vec![0.1; count]), 0.1);
        }
        assert_eq!(mean(&[1.7e308, 1.7e308]), 1.7e308);
        assert_eq!(mean(&[f64::MAX, -f64::MAX, 3.0]), 1.0);
    }

    #[test]
    fn a_median_is_that_of_the_sorted_values() {
        for count in 1..60usize {
            let values: Vec<f64> = (0..count).map(|index| ((index * 7919) % 23) as f64).collect();
            let mut ordered = values.clone();
            ordered.sort_by(f64::total_cmp);
            let (low, high) = (ordered[(count - 1) / 2], ordered[count / 2]);
            assert_eq!(median(values.clone(), "high"), Some(high));
            assert_eq!(median(values.clone(), "low"), Some(low));
            assert_eq!(median(values, "middle"), Some((low + high) / 2.0));
        }
        assert_eq!(median(vec![1.0, 2.0], "other"), None);
    }

    #[test]
    fn a_variance_is_exact_where_the_distances_are() {
        let values = [12.0, 15.0, 11.0, 30.0, 14.0, 13.0, 15.0, 16.0];
        assert_eq!(variance(&values, false), 31.4375);
        assert_eq!(variance(&[1e9 + 4.0, 1e9 + 7.0, 1e9 + 13.0, 1e9 + 16.0], true), 30.0);
        assert_eq!(variance(&[0.1; 49], true), 0.0);
        assert_eq!(paired(&[1.0, 2.0, 3.0], &[5.0, 7.0, 9.0]), [2.0, 7.0, 2.0, 8.0, 4.0]);
    }

    /// #990: exclusive cut points of a sparse sample extrapolate past the ends and stay ordered, as Python's do.
    #[test]
    fn quantiles_are_those_of_python() {
        assert_eq!(quantiles(vec![2.0, 1.0], 8, false), [0.375, 0.75, 1.125, 1.5, 1.875, 2.25, 2.625]);
        let eight: Vec<f64> = (1..=8).map(f64::from).collect();
        assert_eq!(quantiles(eight.clone(), 4, false), [2.25, 4.5, 6.75]);
        assert_eq!(quantiles(eight, 4, true), [2.75, 4.5, 6.25]);
        assert_eq!(quantiles(vec![1.0, 2.0], 4, true), [1.25, 1.5, 1.75]);
        assert_eq!(quantiles(vec![0.1; 7], 9, true), [0.1; 8]);
    }
}
