/// Cents, always. A price in floating point is a price that drifts.
pub type Cents = i64;

/// The largest amount a multiplication may produce: every whole number up to here is exact in an
/// `f64`, and above it a cent can disappear without anything saying so.
const LARGEST_EXACT: f64 = 9_007_199_254_740_991.0;

/// An amount as a floating-point number, for multiplying by a unit count or a percentage.
#[allow(clippy::cast_precision_loss)]
pub(crate) const fn as_float(cents: Cents) -> f64 {
    cents as f64
}

/// Money is integral. A fractional unit count produces a fractional cent, and the only question is
/// which way it goes - so it goes to the nearest, and it goes there in one place rather than at
/// every call site.
///
/// `None` for anything that is not a usable amount. A cast on its own would turn a value that is
/// not a number into zero, and a charge of nothing looks like an answer.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn to_cents(value: f64) -> Option<Cents> {
    let rounded = round_half_up(value);
    // The range check is what makes the cast exact.
    (rounded.abs() <= LARGEST_EXACT).then_some(rounded as Cents)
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
mod tests {
    use super::{round_half_up, to_cents};

    #[test]
    fn a_half_goes_up_on_both_sides_of_zero() {
        assert_eq!(to_cents(2.5), Some(3));
        assert_eq!(to_cents(-2.5), Some(-2));
        assert_eq!(to_cents(2.499), Some(2));
    }

    #[test]
    fn a_value_just_under_a_half_stays_down() {
        // Adding a half and taking the floor gets this one wrong.
        assert!(round_half_up(0.499_999_999_999_999_94).abs() < f64::EPSILON);
    }

    #[test]
    fn what_is_not_an_amount_is_not_reported_as_zero() {
        assert_eq!(to_cents(f64::NAN), None);
        assert_eq!(to_cents(f64::INFINITY), None);
        assert_eq!(to_cents(1e300), None);
    }
}
