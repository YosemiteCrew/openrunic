//! Pricing mistakes are expensive and invisible. A practice billing a payer its own contracted rate
//! forfeits the difference on every claim and the remittance balances perfectly, so these assert
//! the answers rather than the arithmetic.

use openrunic_pricing::{
    Allowance, ChargeLine, FeeSchedule, FeeScheduleItem, Price, item_for, price_for, schedule_on,
};

fn item(code: &str, modifiers: &[&str], amount_cents: i64) -> FeeScheduleItem {
    FeeScheduleItem {
        code: code.into(),
        modifiers: modifiers.iter().map(ToString::to_string).collect(),
        amount_cents,
    }
}

fn line(code: &str, modifiers: &[&str], units: f64) -> ChargeLine {
    ChargeLine {
        code: code.into(),
        modifiers: modifiers.iter().map(ToString::to_string).collect(),
        units,
    }
}

fn standard() -> FeeSchedule {
    FeeSchedule {
        id: "std-2026".into(),
        name: "Standard 2026".into(),
        payer_id: None,
        effective_from: "2026-01-01".into(),
        effective_to: None,
        items: vec![
            item("99213", &[], 15_000),
            item("71046", &[], 8_000),
            item("71046", &["26"], 3_000),
            item("99490", &[], 6_500),
        ],
    }
}

fn contracted() -> FeeSchedule {
    FeeSchedule {
        id: "ehp-2026".into(),
        name: "Example Health Plan 2026".into(),
        payer_id: Some("EHP".into()),
        items: vec![item("99213", &[], 9_200), item("71046", &["26"], 2_100)],
        ..standard()
    }
}

fn billed(line: &ChargeLine, schedule: &FeeSchedule) -> Option<i64> {
    price_for(line, schedule, None).map(|price| price.billed_cents)
}

#[test]
fn bills_the_standard_rate_allows_the_contracted_one_and_names_both_schedules() {
    assert_eq!(
        price_for(&line("99213", &[], 1.0), &standard(), Some(&contracted())),
        Some(Price {
            billed_cents: 15_000,
            billed_from: "std-2026".into(),
            allowance: Some(Allowance {
                allowed_cents: 9_200,
                expected_payment_cents: 9_200,
                contractual_adjustment_cents: 5_800,
                allowed_from: "ehp-2026".into(),
            }),
        })
    );
}

/// Absent is not zero. A contract that does not name a code has not agreed to pay nothing for it,
/// and a caller treating the two the same would write off the entire charge.
#[test]
fn leaves_the_allowance_absent_when_the_contract_does_not_name_the_code() {
    let expected = Some(Price {
        billed_cents: 6_500,
        billed_from: "std-2026".into(),
        allowance: None,
    });
    let charge = line("99490", &[], 1.0);

    assert_eq!(
        price_for(&charge, &standard(), Some(&contracted())),
        expected
    );
    assert_eq!(price_for(&charge, &standard(), None), expected);
}

#[test]
fn answers_nothing_for_a_code_no_schedule_prices() {
    let charge = line("00000", &[], 1.0);
    assert_eq!(price_for(&charge, &standard(), Some(&contracted())), None);
}

#[test]
fn multiplies_by_the_units_and_rounds_a_fractional_result_to_the_cent() {
    assert_eq!(billed(&line("99213", &[], 2.0), &standard()), Some(30_000));
    // Anaesthesia time and drug quantities are genuinely fractional.
    assert_eq!(billed(&line("99213", &[], 1.5), &standard()), Some(22_500));
    assert_eq!(billed(&line("99490", &[], 0.333), &standard()), Some(2_165));
}

/// A charge of nothing looks like an answer, so a unit count that is not a quantity gives none. Below
/// zero it would be a claim on which the practice owes the payer.
#[test]
fn does_not_price_a_unit_count_that_is_not_a_quantity() {
    for units in [f64::NAN, f64::INFINITY, -1.0, -0.000_01] {
        let charge = line("99213", &[], units);
        assert_eq!(
            price_for(&charge, &standard(), Some(&contracted())),
            None,
            "{units}"
        );
    }
}

/// Above this amount two that are a cent apart can be the same number to a multiplication.
const LARGEST: i64 = 9_007_199_254_740_991;

/// Whichever of the two schedules it is on: a contract with such an entry is not one that says nothing.
#[test]
fn does_not_price_an_amount_it_cannot_multiply_to_the_cent() {
    let at = |amount, schedule| FeeSchedule {
        items: vec![item("99213", &[], amount)],
        ..schedule
    };
    let exactly = line("99213", &[], 1.0);
    assert_eq!(billed(&exactly, &at(LARGEST, standard())), Some(LARGEST));

    for (amount, units) in [
        (LARGEST + 2, 0.5),
        (LARGEST, 2.0),
        (-15_000, 1.0),
        // What costs nothing has no price for a unit count below zero either.
        (0, -1.0),
    ] {
        let charge = line("99213", &[], units);
        assert_eq!(billed(&charge, &at(amount, standard())), None, "{amount}");
        let contract = at(amount, contracted());
        assert_eq!(
            price_for(&charge, &standard(), Some(&contract)),
            None,
            "{amount} under a contract"
        );
    }
}

/// A payer does not pay more than it was billed. The contract still says what it says - the
/// negative adjustment is how a stale fee schedule becomes visible - but nobody should expect the
/// contracted amount to arrive.
#[test]
fn reports_a_negative_adjustment_and_caps_the_expected_payment_at_the_amount_billed() {
    let generous = FeeSchedule {
        items: vec![item("99213", &[], 18_000)],
        ..contracted()
    };

    let allowance = price_for(&line("99213", &[], 1.0), &standard(), Some(&generous))
        .and_then(|price| price.allowance);

    assert_eq!(
        allowance,
        Some(Allowance {
            allowed_cents: 18_000,
            expected_payment_cents: 15_000,
            contractual_adjustment_cents: -3_000,
            allowed_from: "ehp-2026".into(),
        })
    );
}

/// `26` is the professional component - reading a film somebody else's machine produced. A schedule
/// that ignored the modifier would bill the global rate for it, which is roughly three times the
/// work.
#[test]
fn prefers_the_entry_that_names_the_modifiers_the_charge_carries() {
    assert_eq!(
        billed(&line("71046", &["26"], 1.0), &standard()),
        Some(3_000)
    );
    assert_eq!(billed(&line("71046", &[], 1.0), &standard()), Some(8_000));
}

#[test]
fn does_not_use_a_modified_entry_for_a_charge_that_does_not_carry_it() {
    let professional_only = FeeSchedule {
        items: vec![item("71046", &["26"], 3_000)],
        ..standard()
    };

    assert_eq!(item_for(&professional_only, &line("71046", &[], 1.0)), None);
}

/// Longest match rather than exact match: a schedule that prices `26` and says nothing about
/// `26,LT` still means to price a `26,LT` line, and demanding an exact match would leave it
/// unpriced.
#[test]
fn falls_back_to_a_shorter_match_when_there_is_no_exact_one() {
    assert_eq!(
        billed(&line("71046", &["26", "LT"], 1.0), &standard()),
        Some(3_000)
    );
}

/// Taking whichever the scan reached first made the price depend on row order, so the same charge
/// could be billed two different amounts on two different days with nothing in the data having
/// changed.
#[test]
fn takes_the_entry_naming_the_most_modifiers_whatever_the_order() {
    let mut schedule = standard();
    schedule.items.push(item("71046", &["26", "LT"], 3_500));
    let charge = line("71046", &["26", "LT"], 1.0);
    assert_eq!(billed(&charge, &schedule), Some(3_500));

    schedule.items.reverse();
    assert_eq!(billed(&charge, &schedule), Some(3_500));
}

#[test]
fn takes_the_first_listed_of_two_entries_that_match_equally_well() {
    let duplicated = FeeSchedule {
        items: vec![item("99213", &[], 100), item("99213", &[], 200)],
        ..standard()
    };

    assert_eq!(billed(&line("99213", &[], 1.0), &duplicated), Some(100));
}

fn year(id: &str, from: &str, to: Option<&str>) -> FeeSchedule {
    FeeSchedule {
        id: id.into(),
        effective_from: from.into(),
        effective_to: to.map(Into::into),
        ..standard()
    }
}

/// The end date is exclusive so a schedule ends the day its successor begins. Inclusive bounds are
/// how two schedules come to both claim a day, and the price then depends on which the code
/// happened to check first.
#[test]
fn ends_a_schedule_on_the_day_its_successor_starts_not_the_day_after() {
    let ended = year("std-2024", "2024-01-01", Some("2025-01-01"));

    assert!(ended.covers_date("2024-01-01"));
    assert!(ended.covers_date("2024-12-31"));
    assert!(!ended.covers_date("2025-01-01"));
    assert!(year("std-2025", "2025-01-01", None).covers_date("2025-01-01"));
}

#[test]
fn takes_the_latest_schedule_that_covers_the_date_and_keeps_payers_apart() {
    let schedules = [
        year("std-2025", "2025-01-01", None),
        standard(),
        year("std-2024", "2024-01-01", Some("2025-01-01")),
        contracted(),
    ];
    let on = |date, payer| schedule_on(&schedules, date, payer).map(|found| found.id.as_str());

    assert_eq!(on("2026-06-01", None), Some("std-2026"));
    assert_eq!(on("2025-06-01", None), Some("std-2025"));
    assert_eq!(on("2024-06-01", None), Some("std-2024"));
    assert_eq!(on("2026-06-01", Some("EHP")), Some("ehp-2026"));
    assert_eq!(on("2026-06-01", Some("OTHER")), None);
    assert_eq!(on("2023-01-01", None), None);
}
