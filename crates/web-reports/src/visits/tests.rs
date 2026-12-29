use super::*;

fn days(from: &str, to: &str, today: &str) -> (String, String) {
    let filters = Filters {
        from: from.to_owned(),
        to: to.to_owned(),
        ..Filters::default()
    };
    let Days { first, last } = Days::of(&filters, today.parse().unwrap());
    (first.to_string(), last.to_string())
}

#[test]
fn this_week_begins_on_monday_whatever_day_it_is() {
    for today in [
        "2026-08-10",
        "2026-08-11",
        "2026-08-12",
        "2026-08-15",
        "2026-08-16",
    ] {
        let expected = ("2026-08-10".to_owned(), today.to_owned());
        assert_eq!(days("", "", today), expected);
    }
    let expected = ("2026-08-17".to_owned(), "2026-08-17".to_owned());
    assert_eq!(days("", "", "2026-08-17"), expected);
}

#[test]
fn whatever_is_no_day_or_far_away_counts_as_not_said() {
    let expected = ("2026-08-10".to_owned(), "2026-08-12".to_owned());
    for odd in [
        "yesterday",
        "2026-02-30",
        "1899-12-31",
        "2201-01-01",
        "-009999-01-01",
    ] {
        assert_eq!(days(odd, odd, "2026-08-12"), expected, "{odd}");
    }
    let expected = ("1900-01-01".to_owned(), "2200-12-31".to_owned());
    assert_eq!(days("1900-01-01", "2200-12-31", "2026-08-12"), expected);
}

#[test]
fn a_report_is_at_most_a_quarter_of_a_year_long() {
    let are_too_many = |first: &str, last: &str| {
        let days = Days {
            first: first.parse().unwrap(),
            last: last.parse().unwrap(),
        };
        days.are_too_many()
    };
    // 92 days, with the first and the last.
    assert!(!are_too_many("2026-07-01", "2026-09-30"));
    assert!(are_too_many("2026-07-01", "2026-10-01"));
    assert!(!are_too_many("2026-07-01", "2026-06-01"));
}

#[test]
fn every_state_of_a_claim_has_a_name_of_its_own() {
    let states = [
        ClaimStatus::Draft,
        ClaimStatus::Scrubbed,
        ClaimStatus::Submitted,
        ClaimStatus::Acknowledged,
        ClaimStatus::Rejected,
        ClaimStatus::Denied,
        ClaimStatus::Paid,
        ClaimStatus::Partial,
        ClaimStatus::Rebilled,
        ClaimStatus::Void,
    ];
    let names = states.map(|status| Language::En.text(claim(status)));
    let different: std::collections::HashSet<_> = names.iter().collect();
    assert_eq!(different.len(), states.len(), "{names:?}");
}
