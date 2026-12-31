use super::*;

fn finding(code: Option<&str>, text: &str) -> Finding {
    Finding {
        code: code.map(str::to_owned),
        text: text.to_owned(),
    }
}

#[test]
fn a_state_is_asked_for_in_the_word_of_the_api() {
    for state in STATES {
        assert_eq!(serde_json::json!(state), stage(state).word);
    }
}

#[test]
fn a_day_counts_when_it_is_over() {
    let at = |text: &str| text.parse::<Timestamp>().unwrap();
    let now = at("2026-08-12T10:20:00Z");
    for (since, days) in [
        ("2026-08-12T10:20:00Z", 0),
        ("2026-08-11T10:21:00Z", 0),
        ("2026-08-11T10:20:00Z", 1),
        ("2026-07-10T10:20:00Z", 33),
        // The clock of whoever moved it may be ahead of this one.
        ("2026-08-14T10:20:00Z", 0),
    ] {
        assert_eq!(whole_days(at(since), now), days, "{since}");
    }
}

#[test]
fn a_reason_falls_apart_at_its_codes() {
    let one = "CO-16: The claim is missing the referring provider NPI. Add it and rebill.";
    assert_eq!(
        findings(one),
        [finding(
            Some("CO-16"),
            "The claim is missing the referring provider NPI. Add it and rebill."
        )]
    );
    let two = "MOD-59: Modifier 59 is required. AUTH-EXHAUSTED: No visits remain.";
    assert_eq!(
        findings(two),
        [
            finding(Some("MOD-59"), "Modifier 59 is required."),
            finding(Some("AUTH-EXHAUSTED"), "No visits remain."),
        ]
    );
}

#[test]
fn a_reason_without_a_code_is_one_finding() {
    assert_eq!(
        findings("Note: the office faxed it. See PO-7 for more."),
        [finding(
            None,
            "Note: the office faxed it. See PO-7 for more."
        )]
    );
    assert_eq!(findings("  "), []);
}

#[test]
fn a_fortnight_a_month_and_two_months_are_where_a_claim_gets_older() {
    let ages: Vec<_> = [-1, 0, 13, 14, 29, 30, 59, 60, 400].map(age).into();
    assert_eq!(ages, [0, 0, 0, 1, 1, 2, 2, 3, 3]);
}
