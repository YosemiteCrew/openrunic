//! The LMS method, which is all a growth chart is.
//!
//! A growth reference is three numbers for each age and sex: L, M and S. `M` is the median, `S` the
//! coefficient of variation, and `L` the power that takes out the skew, because weight is not
//! normally distributed at any age, and treating it as if it were puts a healthy child at the 2nd
//! percentile.
//!
//! A measurement becomes a z-score, and a z-score becomes a percentile through the normal
//! distribution. That is the whole calculation, and it is written out here rather than taken from a
//! library because getting it subtly wrong gives a number that looks entirely plausible on a chart a
//! paediatrician is about to act on.

use std::f64::consts::SQRT_2;

/// The parameters of a chart at one age or length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lms {
    /// The power that takes out the skew.
    pub l: f64,
    /// The median.
    pub m: f64,
    /// The coefficient of variation.
    pub s: f64,
}

impl Lms {
    /// How far a measurement is from the median, in standard deviations.
    ///
    /// Nothing for a number that is no measurement. The formula would have a figure for a weight of
    /// zero at birth, and it looks like the figure of a very small child. And nothing for one so
    /// extreme that the formula has no finite figure for it.
    #[must_use]
    pub fn z(self, value: f64) -> Option<f64> {
        if !is_measurement(value) {
            return None;
        }
        let ratio = value / self.m;
        // The formula divides by L, and at exactly zero what it approaches is the logarithm.
        let z = if self.l == 0.0 {
            ratio.ln() / self.s
        } else {
            (ratio.powf(self.l) - 1.0) / (self.l * self.s)
        };
        z.is_finite().then_some(z)
    }

    /// The measurement at a z-score: the other way round, for drawing a line.
    ///
    /// Not a number where there is no such measurement. The more skewed a chart is, the sooner that
    /// comes: on the CDC's charts from 2.8 standard deviations above the median and from 3.6 below.
    #[must_use]
    pub fn value_at(self, z: f64) -> f64 {
        self.m
            * if self.l == 0.0 {
                (self.s * z).exp()
            } else {
                (1.0 + self.l * self.s * z).powf(1.0 / self.l)
            }
    }
}

/// Whether a number can be the measurement of a child at all.
pub(crate) fn is_measurement(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// The percentile a z-score stands for, from 0 to 100.
#[must_use]
pub fn percentile_of(z: f64) -> f64 {
    50.0 * (1.0 + erf(z / SQRT_2))
}

/// The z-score a percentile stands for, or nothing for one that no measurement has.
///
/// Found by halving with [`percentile_of`] and not with a formula of its own. A line needs it once,
/// and a second approximation would not quite agree with the first: the line drawn for the 50th
/// percentile would be one that a measurement on it did not read as the 50th.
#[must_use]
pub fn z_of(percentile: f64) -> Option<f64> {
    if !(percentile > 0.0 && percentile < 100.0) {
        return None;
    }
    let (mut low, mut high) = (-6.0, 6.0);
    // Enough halvings to come down to neighbouring numbers.
    for _ in 0..64 {
        let middle = f64::midpoint(low, high);
        if percentile_of(middle) < percentile {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(high)
}

/// The error function, by Abramowitz and Stegun 7.1.26. It is accurate to about 1.5e-7, which is
/// some thousands of times finer than the tenth of a percentile anybody reads off a chart.
fn erf(x: f64) -> f64 {
    let size = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * size);
    let series = [
        1.061_405_429,
        -1.453_152_027,
        1.421_413_741,
        -0.284_496_736,
        0.254_829_592,
    ]
    .into_iter()
    .fold(0.0, |sum, factor| t * (factor + sum));
    (1.0 - series * (-size * size).exp()).copysign(x)
}
