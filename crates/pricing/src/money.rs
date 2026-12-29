/// Cents, always. A price in floating point is a price that drifts.
pub type Cents = i64;

/// The largest amount that is multiplied, and the largest that may come of it: every whole number up
/// to here is exact in an `f64`, and above it a cent can disappear without anything saying so.
const LARGEST_EXACT: f64 = 9_007_199_254_740_991.0;

/// An amount times a unit count or a percentage, for [`to_cents`] to round.
///
/// `None` when an amount is above [`LARGEST_EXACT`], and when one of the two is below zero or not a
/// number. A cast on its own would turn a value that is not a number into zero, and a charge of
/// nothing looks like an answer.
pub(crate) fn times(cents: Cents, factor: f64) -> Option<f64> {
    let is_usable = |amount: f64| (0.0..=LARGEST_EXACT).contains(&amount);
    let amount = cents as f64;
    let product = amount * factor;
    (factor >= 0.0 && is_usable(amount) && is_usable(product)).then_some(product)
}

/// Money is integral. A fractional unit count produces a fractional cent, and the only question is
/// which way it goes - so it goes to the nearest, and it goes there in one place rather than at
/// every call site.
pub(crate) fn to_cents(value: f64) -> Cents {
    round_half_up(value) as Cents
}

/// The nearest whole number, with a half going up. `f64::round` sends a half away from zero, which
/// for a negative amount is the other direction.
pub(crate) fn round_half_up(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

#[cfg(test)]
mod tests;
