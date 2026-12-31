use openrunic_inventory::{Balance, Quantity, QuantityError};
use serde_json::json;

use crate::support::units;

#[test]
fn carries_a_figure_exactly_or_refuses_it() {
    for figure in [0.0, 0.000001, 0.1, 20.0, 1_000_000.123456, 9_000_000_000.0] {
        assert_eq!(json!(units(figure)).as_f64(), Some(figure));
    }
    for (figure, why) in [
        (-1.0, QuantityError::NotAnAmount),
        (f64::NAN, QuantityError::NotAnAmount),
        (f64::NEG_INFINITY, QuantityError::NotAnAmount),
        (0.0000004, QuantityError::TooFine),
        (0.1 + 0.2, QuantityError::TooFine),
        (1e10, QuantityError::TooLarge),
        (f64::MAX, QuantityError::TooLarge),
        (f64::INFINITY, QuantityError::TooLarge),
    ] {
        assert_eq!(Quantity::exact(figure), Err(why), "{figure}");
    }
}

#[test]
fn says_what_is_wrong_with_a_figure() {
    assert_eq!(
        QuantityError::NotAnAmount.to_string(),
        "must be zero or more"
    );
    assert_eq!(
        QuantityError::TooFine.to_string(),
        "must be a whole number of six-decimal stock units"
    );
    assert_eq!(
        QuantityError::TooLarge.to_string(),
        "is too large to carry as a stock quantity at six decimal places"
    );
}

/// The most a browser can count to, and not one more.
#[test]
fn stops_at_the_largest_quantity_this_system_carries() {
    let most = Quantity::MAX.millionths();
    assert_eq!(most, 9_007_199_254_740_991);
    assert_eq!(Quantity::from_millionths(most), Ok(Quantity::MAX));
    assert_eq!(
        Quantity::from_millionths(most + 1),
        Err(QuantityError::TooLarge)
    );
    assert_eq!(
        Quantity::from_millionths(-1),
        Err(QuantityError::NotAnAmount)
    );
    assert_eq!(Quantity::from_millionths(0), Ok(Quantity::ZERO));
}

#[test]
fn rounds_a_count_to_the_nearest_millionth() {
    assert_eq!(Quantity::nearest(0.1 + 0.2), Ok(units(0.3)));
    assert_eq!(Quantity::nearest(0.0000005), Ok(units(0.000001)));
    assert_eq!(Quantity::nearest(0.0000004), Ok(Quantity::ZERO));
    assert_eq!(
        Quantity::nearest(-0.0000001),
        Err(QuantityError::NotAnAmount)
    );
}

#[test]
fn multiplies_exactly() {
    assert_eq!(units(0.1).times(units(3.0)), Ok(units(0.3)));
    assert_eq!(units(1.1).times(units(1.1)), Ok(units(1.21)));
    assert_eq!(
        units(0.000001).times(units(0.5)),
        Err(QuantityError::TooFine)
    );
    assert_eq!(Quantity::MAX.times(Quantity::units(1)), Ok(Quantity::MAX));
    assert_eq!(
        Quantity::MAX.times(units(1.000001)),
        Err(QuantityError::TooFine)
    );
    assert_eq!(
        Quantity::MAX.times(Quantity::units(2)),
        Err(QuantityError::TooLarge)
    );
    assert_eq!(
        Quantity::MAX.times(Quantity::MAX),
        Err(QuantityError::TooFine)
    );
    let most_whole = Quantity::units(u32::MAX);
    assert_eq!(most_whole.times(most_whole), Err(QuantityError::TooLarge));
}

#[test]
fn takes_away_down_to_nothing_and_no_further() {
    assert_eq!(units(0.3).less(units(0.1)), units(0.2));
    assert_eq!(units(1.0).less(units(2.0)), Quantity::ZERO);
}

/// Binary floating point makes these 0.30000000000000004 and 3637999291.67195.
#[test]
fn adds_up_exactly() {
    let sum = |figures: &[f64]| {
        figures
            .iter()
            .map(|figure| units(*figure))
            .sum::<Quantity>()
    };
    assert_eq!(sum(&[]), Quantity::ZERO);
    assert_eq!(sum(&[0.1, 0.2]), units(0.3));
    assert_eq!(
        sum(&[858_609_846.468067, 2_779_389_445.203882]).to_string(),
        "3637999291.671949"
    );
    // However much is added up, it never comes out below zero.
    let absurd: Quantity = std::iter::repeat_n(Quantity::MAX, 2000).sum();
    assert_eq!(absurd.millionths(), i64::MAX);
}

#[test]
fn reads_the_way_a_person_writes_it() {
    for (figure, text) in [
        (0.0, "0"),
        (20.0, "20"),
        (0.3, "0.3"),
        (12.05, "12.05"),
        (0.000001, "0.000001"),
    ] {
        assert_eq!(units(figure).to_string(), text);
    }
    assert_eq!(Balance::default().to_string(), "0");
    assert_eq!(Balance::default().minus(units(4.0)).to_string(), "-4");
    assert_eq!(Balance::default().minus(units(0.25)).to_string(), "-0.25");
    assert_eq!(Balance::from(units(68.0)).to_string(), "68");
}

#[test]
fn is_a_plain_number_in_json() {
    assert_eq!(json!([units(20.0), units(0.3)]).to_string(), "[20,0.3]");
    let owed = Balance::default().minus(units(4.0));
    assert_eq!(
        json!([owed, owed.minus(units(0.5))]).to_string(),
        "[-4,-4.5]"
    );
}

#[test]
fn a_balance_below_zero_has_nothing_to_take() {
    let balance = Balance::from(units(1.5));
    assert!(!balance.is_negative());
    assert_eq!(balance.available(), units(1.5));

    let empty = balance.minus(units(1.5));
    assert!(!empty.is_negative());
    assert_eq!(empty.available(), Quantity::ZERO);

    let owed = empty.minus(units(0.1));
    assert!(owed.is_negative());
    assert_eq!(owed.available(), Quantity::ZERO);
    assert_eq!(
        [balance, owed].into_iter().sum::<Balance>(),
        Balance::from(units(1.4))
    );
}
