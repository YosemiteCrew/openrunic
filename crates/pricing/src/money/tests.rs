use super::{round_half_up, times, to_cents};

#[test]
fn a_half_goes_up_on_both_sides_of_zero() {
    assert_eq!(to_cents(2.5), 3);
    assert_eq!(to_cents(-2.5), -2);
    assert_eq!(to_cents(2.499), 2);
}

#[test]
fn a_value_just_under_a_half_stays_down() {
    // Adding a half and taking the floor gets this one wrong.
    assert!(round_half_up(0.499_999_999_999_999_94).abs() < f64::EPSILON);
}

#[test]
fn what_is_not_an_amount_is_not_reported_as_zero() {
    assert_eq!(times(1, f64::NAN), None);
    assert_eq!(times(1, f64::INFINITY), None);
    assert_eq!(times(1, 1e300), None);
}
