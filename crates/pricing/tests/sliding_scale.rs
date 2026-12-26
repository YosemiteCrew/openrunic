//! A sliding scale with a gap in it charges full price to somebody the policy meant to discount,
//! and nobody finds out unless they ask.

use openrunic_pricing::{
    Determination, DeterminationRefused, DiscountedCharge, HouseholdFinancials, SlidingScale,
    SlidingScaleBand, apply_scale, band_for, percent_of_guideline, validate_scale,
};

const GUIDELINE: i64 = 1_506_000;

fn band(from: f64, to: Option<f64>, label: &str) -> SlidingScaleBand {
    SlidingScaleBand {
        from_percent: from,
        to_percent: to,
        discount_percent: None,
        nominal_fee_cents: None,
        label: label.into(),
    }
}

fn off(from: f64, to: Option<f64>, discount: f64, label: &str) -> SlidingScaleBand {
    SlidingScaleBand {
        discount_percent: Some(discount),
        ..band(from, to, label)
    }
}

fn flat(from: f64, to: Option<f64>, fee: i64, label: &str) -> SlidingScaleBand {
    SlidingScaleBand {
        nominal_fee_cents: Some(fee),
        ..band(from, to, label)
    }
}

fn scale(bands: Vec<SlidingScaleBand>) -> SlidingScale {
    SlidingScale {
        id: "scale-2026".into(),
        name: "Discount Schedule 2026".into(),
        effective_from: "2026-01-01".into(),
        effective_to: None,
        bands,
    }
}

fn policy() -> SlidingScale {
    scale(vec![
        flat(0.0, Some(101.0), 2_000, "Nominal fee"),
        off(101.0, Some(134.0), 80.0, "Band A"),
        off(134.0, Some(167.0), 60.0, "Band B"),
        off(167.0, Some(201.0), 40.0, "Band C"),
        off(201.0, None, 0.0, "Full charge"),
    ])
}

fn household(annual_income_cents: i64) -> HouseholdFinancials {
    HouseholdFinancials {
        annual_income_cents,
        guideline_amount_cents: GUIDELINE,
    }
}

type Outcome = Result<DiscountedCharge, DeterminationRefused>;

fn owed(outcome: Outcome) -> Result<(i64, i64, String), String> {
    outcome
        .map(|charge| {
            (
                charge.patient_owes_cents,
                charge.discount_cents,
                charge.determination.band_label,
            )
        })
        .map_err(|refusal| refusal.to_string())
}

fn answer(patient_owes: i64, discount: i64, label: &str) -> Result<(i64, i64, String), String> {
    Ok((patient_owes, discount, label.into()))
}

#[test]
fn works_out_where_a_household_sits_against_the_guideline() {
    let near =
        |income, expected: f64| (percent_of_guideline(&household(income)) - expected).abs() < 1e-9;

    assert!(near(GUIDELINE, 100.0));
    assert!(near(2_259_000, 150.0));
    assert!(near(1_800_000, 119.5));
}

#[test]
fn applies_the_percentage_discount_of_the_band_it_lands_in_and_explains_itself() {
    assert_eq!(
        apply_scale(15_000, &policy(), &household(1_800_000)),
        Ok(DiscountedCharge {
            original_cents: 15_000,
            patient_owes_cents: 3_000,
            discount_cents: 12_000,
            determination: Determination {
                band_label: "Band A".into(),
                percent_of_guideline: 119.5,
                discount_percent: Some(80.0),
                nominal_fee_cents: None,
            },
        })
    );
    assert_eq!(
        owed(apply_scale(15_000, &policy(), &household(2_259_000))),
        answer(6_000, 9_000, "Band B")
    );
}

/// A nominal fee is not a large discount. A policy that says twenty dollars means twenty dollars,
/// and expressing it as a percentage would give a different number for every charge and none of them
/// twenty.
#[test]
fn charges_the_nominal_fee_flat_whatever_the_charge_was() {
    for charge in [15_000, 40_000, 2_500] {
        assert_eq!(
            owed(apply_scale(charge, &policy(), &household(500_000))),
            answer(2_000, charge - 2_000, "Nominal fee")
        );
    }
}

/// A twenty-dollar nominal fee against an eight-dollar charge would bill the patient more than the
/// service costs, which no policy intends and every patient notices.
#[test]
fn never_charges_a_nominal_fee_larger_than_the_charge_itself() {
    assert_eq!(
        owed(apply_scale(800, &policy(), &household(0))),
        answer(800, 0, "Nominal fee")
    );
}

#[test]
fn takes_the_nominal_fee_where_a_band_names_a_discount_as_well() {
    let both = scale(vec![SlidingScaleBand {
        discount_percent: Some(50.0),
        ..flat(0.0, None, 2_000, "Both")
    }]);

    assert_eq!(
        owed(apply_scale(10_000, &both, &household(0))),
        answer(2_000, 8_000, "Both")
    );
}

#[test]
fn charges_full_price_at_the_top_of_the_scale() {
    assert_eq!(
        owed(apply_scale(15_000, &policy(), &household(4_500_000))),
        answer(15_000, 0, "Full charge")
    );
}

#[test]
fn puts_a_household_exactly_on_a_boundary_in_the_upper_band() {
    assert_eq!(
        owed(apply_scale(10_000, &policy(), &household(3_027_060))),
        answer(10_000, 0, "Full charge")
    );
}

#[test]
fn finds_the_band_for_a_percentage_whatever_order_the_bands_are_in() {
    let mut shuffled = policy();
    shuffled.bands.reverse();

    for scale in [policy(), shuffled] {
        let label = |percent| band_for(&scale, percent).map(|found| found.label.as_str());
        assert_eq!(label(0.0), Some("Nominal fee"));
        assert_eq!(label(100.9), Some("Nominal fee"));
        assert_eq!(label(101.0), Some("Band A"));
        assert_eq!(label(9_999.0), Some("Full charge"));
        assert_eq!(label(-1.0), None);
    }
}

/// "We could not determine a discount" and "this patient does not qualify for one" are different
/// answers, and only one of them is something the front desk should act on without asking.
#[test]
fn refuses_rather_than_charging_full_price_when_there_is_no_guideline() {
    for guideline_amount_cents in [0, -1] {
        let unknown = HouseholdFinancials {
            guideline_amount_cents,
            ..household(2_000_000)
        };
        assert_eq!(
            owed(apply_scale(15_000, &policy(), &unknown)),
            Err("No poverty guideline amount was supplied for this household size, so income cannot be placed on the scale.".into())
        );
    }
}

#[test]
fn refuses_a_negative_income_rather_than_discounting_it() {
    assert_eq!(
        owed(apply_scale(15_000, &policy(), &household(-1))),
        Err("A household income cannot be negative.".into())
    );
}

/// The reason names where the household actually fell, so whoever fixes the scale knows which end
/// of it to extend.
#[test]
fn refuses_when_no_band_covers_the_household_naming_the_gap() {
    let gapped = scale(vec![off(0.0, Some(100.0), 50.0, "Low")]);

    assert_eq!(
        owed(apply_scale(15_000, &gapped, &household(3_000_000))),
        Err("No band on Discount Schedule 2026 covers 199.2% of the guideline. The scale has a gap or does not reach this far.".into())
    );
}

#[test]
fn refuses_a_discount_that_is_not_a_number() {
    let unusable = scale(vec![off(0.0, None, f64::NAN, "Broken")]);

    assert_eq!(
        owed(apply_scale(15_000, &unusable, &household(0))),
        Err("The discount on band \"Broken\" does not produce an amount of money.".into())
    );
}

#[test]
fn accepts_a_scale_that_covers_everything_without_overlapping() {
    assert_eq!(validate_scale(&policy()), Vec::<String>::new());
}

/// A gap found at the desk is a patient waiting while somebody edits a policy. The same gap found on
/// save is a validation message.
#[test]
fn reports_each_way_a_scale_can_be_wrong() {
    let cases: [(Vec<SlidingScaleBand>, &[&str]); 9] = [
        (vec![], &["A sliding scale must have at least one band."]),
        (
            vec![off(0.0, Some(100.0), 50.0, "A"), off(150.0, None, 0.0, "B")],
            &["Nothing covers 100% to 150%."],
        ),
        (
            vec![off(0.0, Some(150.0), 50.0, "A"), off(100.0, None, 0.0, "B")],
            &["\"A\" and \"B\" overlap, so the discount depends on order."],
        ),
        (
            vec![off(50.0, None, 50.0, "A")],
            &["The lowest band does not start at 0%, so the poorest households fall outside it."],
        ),
        (
            vec![off(0.0, Some(200.0), 50.0, "A")],
            &["The highest band is bounded, so a household above it falls outside the scale."],
        ),
        (
            vec![band(0.0, None, "A")],
            &["Band \"A\" says neither a discount nor a nominal fee."],
        ),
        (
            vec![
                off(0.0, Some(100.0), 150.0, "A"),
                off(100.0, None, -1.0, "B"),
            ],
            &[
                "Band \"A\" has a discount outside 0-100%.",
                "Band \"B\" has a discount outside 0-100%.",
            ],
        ),
        (
            // A negative nominal fee is the practice paying the patient to attend.
            vec![flat(0.0, None, -500, "A")],
            &["Band \"A\" has a nominal fee below zero."],
        ),
        (
            // The top-band check cannot see this one, because the last band is unbounded too.
            vec![
                flat(0.0, Some(100.0), 2_000, "A"),
                off(100.0, None, 50.0, "B"),
                off(200.0, None, 0.0, "C"),
            ],
            &[
                "Band \"B\" has no upper bound but is not the last, so \"C\" and everything above it is unreachable.",
            ],
        ),
    ];

    for (bands, problems) in cases {
        assert_eq!(validate_scale(&scale(bands)), problems);
    }
}

/// A visit that costs nothing is a policy, not a mistake.
#[test]
fn accepts_a_nominal_fee_of_nothing() {
    let free = scale(vec![flat(0.0, None, 0, "No charge")]);

    assert_eq!(validate_scale(&free), Vec::<String>::new());
}

#[test]
fn reports_a_band_that_ends_before_it_starts() {
    let backwards = scale(vec![
        off(0.0, Some(100.0), 50.0, "A"),
        off(100.0, Some(90.0), 10.0, "B"),
        off(100.0, None, 0.0, "C"),
    ]);

    assert_eq!(
        validate_scale(&backwards),
        [
            "Band \"B\" ends at or before it starts.",
            "Nothing covers 90% to 100%.",
        ]
    );
}

/// A household on six hundred per cent of the guideline, given the discount meant for one on
/// nothing. Validation is what stops this reaching a desk.
#[test]
fn shows_what_an_unbounded_lower_band_does_to_a_household_above_it() {
    let swallowing = scale(vec![
        off(0.0, None, 90.0, "A"),
        off(400.0, None, 0.0, "Full charge"),
    ]);

    assert_eq!(
        owed(apply_scale(10_000, &swallowing, &household(10_000_000))),
        answer(1_000, 9_000, "A")
    );
}
