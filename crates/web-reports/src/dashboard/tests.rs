use serde_json::{Value, json};

use super::*;

const NOBODY: &str = "00000000-0000-4000-8000-000000000001";

fn day(text: &str) -> Day {
    text.parse().unwrap()
}

/// A claim over $100.00 whose service was on this day, of which nothing is settled unless `totals` says so.
fn claim(service: &str, totals: Value) -> ClaimAnswer {
    let mut claim = json!({
        "id": NOBODY,
        "patientId": NOBODY,
        "encounterId": NOBODY,
        "coverageId": NOBODY,
        "payerId": NOBODY,
        "status": "SUBMITTED",
        "frequency": "ORIGINAL",
        "diagnosisCodes": [],
        "totals": {
            "chargedCents": 10_000,
            "paidCents": 0,
            "adjustedCents": 0,
            "patientResponsibilityCents": 0,
        },
        "secondaryOfId": null,
        "priorClaimId": null,
        "controlNumbers": null,
        "snapshot": null,
        "statusReason": null,
        "statusSince": "2026-08-01T00:00:00.000Z",
        "serviceDate": service,
        "submittedAt": null,
        "acknowledgedAt": null,
        "adjudicatedAt": null,
        "createdAt": "2026-08-12T09:00:00.000Z",
        "updatedAt": "2026-08-12T09:00:00.000Z",
    });
    for (name, cents) in totals.as_object().unwrap() {
        claim["totals"][name] = cents.clone();
    }
    serde_json::from_value(claim).unwrap()
}

fn statement(bucket: &str, cents: i32) -> WorklistEntry {
    statement_in("USD", bucket, cents)
}

fn statement_in(currency: &str, bucket: &str, cents: i32) -> WorklistEntry {
    let entry = json!({
        "statementId": NOBODY,
        "patientId": NOBODY,
        "status": "SENT",
        "balanceCents": cents,
        "currency": currency,
        "daysOverdue": 0,
        "bucket": bucket,
        "noticesSent": 0,
        "lastNoticeAt": null,
        "action": "wait",
        "actionableAt": null,
        "lastPaymentAt": null,
        "lastPaymentCents": null,
    });
    serde_json::from_value(entry).unwrap()
}

#[test]
fn a_payer_owes_what_nobody_has_paid_taken_off_or_left_to_the_patient() {
    let settled = json!({
        "paidCents": 6000,
        "adjustedCents": 1500,
        "patientResponsibilityCents": 2000,
    });
    // A payer can also add to what is owed, and that is an adjustment below nothing.
    let more = json!({ "adjustedCents": -250 });
    let claims = [claim("2026-08-10", settled), claim("2026-08-11", more)];
    let debts = Debts::of(&claims, &[], day("2026-08-12"));
    assert_eq!(debts.payers, [500 + 10_250, 0, 0, 0]);
    assert!(debts.patients.iter().all(Vec::is_empty));
}

#[test]
fn a_claim_is_as_old_as_its_service_and_no_day_is_counted_twice() {
    for (service, expected) in [
        ("2026-08-20", 0),
        ("2026-08-12", 0),
        ("2026-07-13", 0),
        ("2026-07-12", 1),
        ("2026-06-13", 1),
        ("2026-06-12", 2),
        ("2026-05-14", 2),
        ("2026-05-13", 3),
        ("2020-01-01", 3),
    ] {
        let claims = [claim(service, json!({}))];
        let debts = Debts::of(&claims, &[], day("2026-08-12"));
        let mut payers = [0; 4];
        payers[expected] = 10_000;
        assert_eq!(debts.payers, payers, "{service}");
    }
}

#[test]
fn a_claim_without_a_line_is_as_old_as_itself() {
    let mut claim = claim("2020-01-01", json!({}));
    claim.service_date = None;
    let debts = Debts::of(&[claim], &[], day("2026-09-15"));
    assert_eq!(debts.payers, [0, 10_000, 0, 0]);
}

#[test]
fn what_patients_owe_stands_where_the_collections_have_it() {
    let statements = [
        statement("current", 1),
        statement("1-30", 20),
        statement("31-60", 300),
        statement("61-90", 4000),
        statement("90+", 50_000),
        statement("90+", 5),
    ];
    let debts = Debts::of(&[], &statements, day("2026-08-12"));
    let dollars = |cents: &[i64]| cents.iter().map(|cents| ("USD", *cents)).collect();
    let expected: [Vec<_>; 4] = [&[1, 20][..], &[300], &[4000], &[50_000, 5]].map(dollars);
    assert_eq!(debts.patients, expected);
    assert_eq!(debts.payers, [0; 4]);
}

/// Two statements ask for the same visit. It is owed for as long as the older one says, and the newer one adds only the rest.
#[test]
fn what_two_statements_ask_for_is_owed_once() {
    let also = |bucket: &str, currency: &str, cents: i32, adds: i64| WorklistEntry {
        adds_cents: Some(adds),
        ..statement_in(currency, bucket, cents)
    };
    let statements = [
        statement("90+", 10_000),
        statement_in("EUR", "61-90", 2_000),
        also("31-60", "USD", 12_500, 2_500),
        also("1-30", "EUR", 2_000, 0),
    ];
    let debts = Debts::of(&[], &statements, day("2026-08-12"));
    let expected = [
        vec![],
        vec![("USD", 2_500)],
        vec![("EUR", 2_000)],
        vec![("USD", 10_000)],
    ];
    assert_eq!(debts.patients, expected);
    let tile = receivable(Language::En, &debts, 0);
    assert_eq!(tile.value, "€20.00 + $125.00");
    // Whoever adds up what the statements say comes to more, and reads why.
    let why = "When two statements of a patient ask for the same visit, it counts once";
    for (statements, is_said) in [(&statements[..], true), (&statements[..2], false)] {
        let debts = Debts::of(&[], statements, day("2026-08-12"));
        let card = ageing(Language::En, &debts, 0).into_string();
        assert_eq!(card.contains(why), is_said);
    }
}

/// What somebody has paid is on the list as well. It is nothing, and nothing is in no currency.
#[test]
fn a_statement_that_is_settled_brings_no_currency_along() {
    let statements = [
        statement_in("EUR", "current", 0),
        statement("current", 100_000),
        statement_in("EUR", "90+", 0),
    ];
    let debts = Debts::of(&[], &statements, day("2026-08-12"));
    let tile = receivable(Language::En, &debts, 0);
    assert_eq!(tile.value, "$1,000.00");
    assert_eq!(tile.detail, "$1,000.00 is patient responsibility");
    assert_eq!(bars(&[], &statements)[3], bar("1.0%", false));
}

/// What payers owe has no currency of its own, so it is added to what patients owe in dollars, and to nothing else.
#[test]
fn what_payers_owe_counts_in_dollars() {
    let claims = [claim("2026-08-10", json!({}))];
    let statements = [
        statement("current", 5_000),
        statement_in("EUR", "current", 2_000),
    ];
    let debts = Debts::of(&claims, &statements, day("2026-08-12"));
    let tile = receivable(Language::En, &debts, 0);
    assert_eq!(tile.value, "€20.00 + $150.00");
    assert_eq!(tile.detail, "€20.00 + $50.00 is patient responsibility");
    let drawn = ageing(Language::En, &debts, 0).into_string();
    assert!(drawn.contains("€20.00 + $150.00"), "{drawn}");
    let split = "Payer $100.00, patient €20.00 + $50.00";
    assert!(drawn.contains(split), "{drawn}");
}

/// How long the bar of each age is, and whether somebody has to do something about it.
fn bars(claims: &[ClaimAnswer], statements: &[WorklistEntry]) -> Vec<(String, bool)> {
    let debts = Debts::of(claims, statements, day("2026-08-12"));
    let drawn = ageing(Language::En, &debts, 0).into_string();
    let rows = drawn.split("<li class=\"").skip(1);
    let rows = rows.map(|row| {
        let width = row.split(" width=\"").nth(1).unwrap();
        let width = width.split('"').next().unwrap();
        (width.to_owned(), row.contains("or-meter__row--urgent"))
    });
    rows.collect()
}

fn bar(width: &str, is_urgent: bool) -> (String, bool) {
    (width.to_owned(), is_urgent)
}

#[test]
fn a_debt_in_one_currency_is_not_hidden_by_a_credit_in_another() {
    let statements = [
        statement("31-60", 10_000),
        statement("90+", 5_000),
        statement_in("EUR", "90+", -20_000),
    ];
    assert_eq!(
        bars(&[], &statements),
        [
            bar("1.0%", false),
            bar("100.0%", false),
            bar("1.0%", false),
            bar("50.0%", true)
        ]
    );
    // A credit is no debt, in whichever currency.
    let credits = [statement("90+", -5_000), statement_in("EUR", "90+", -1)];
    assert_eq!(bars(&[], &credits)[3], bar("1.0%", false));
}

#[test]
fn a_bar_is_as_long_as_the_largest_amount_in_one_currency() {
    // The claim is over $100.00, and what a payer owes counts in dollars like the statement beside it.
    let claims = [claim("2026-08-10", json!({}))];
    let statements = [
        statement("current", 2_000),
        statement_in("EUR", "current", 9_000),
        statement("31-60", 6_000),
        statement_in("EUR", "31-60", 3_000),
    ];
    assert_eq!(
        bars(&claims, &statements)[..2],
        [bar("100.0%", false), bar("50.0%", false)]
    );
}

#[test]
fn a_claim_that_went_back_to_be_put_right_has_come_as_far_as_before() {
    let mut claim = claim("2026-08-10", json!({}));
    claim.status = ClaimStatus::Draft;
    let stages = |claim: &ClaimAnswer| {
        let drawn = funnel(Language::En, std::slice::from_ref(claim), 0).into_string();
        drawn.matches("1 claim<").count()
    };
    assert_eq!(stages(&claim), 1, "captured");
    claim.submitted_at = Some(claim.created_at);
    assert_eq!(stages(&claim), 3, "captured, scrubbed and submitted");
}

#[test]
fn a_claim_that_was_rejected_needs_somebody_as_one_that_was_denied_does() {
    let with = |status| {
        let mut claim = claim("2026-08-10", json!({}));
        claim.status = status;
        claim
    };
    let mut failed = with(ClaimStatus::Draft);
    failed.status_reason = Some("The payer needs a referral.".to_owned());
    let drafts = [failed, with(ClaimStatus::Draft)];
    let said = |owed: &[ClaimAnswer]| {
        let tile = attention(Language::En, owed, &drafts, 0);
        (tile.value, tile.detail, tile.state.is_some())
    };
    let (rejected, sent) = (with(ClaimStatus::Rejected), with(ClaimStatus::Submitted));
    let detail = "0 denied, 1 rejected, 1 failed to scrub".to_owned();
    assert_eq!(said(&[rejected, sent]), ("2".to_owned(), detail, true));
    let detail = "0 denied, 0 rejected, 1 failed to scrub".to_owned();
    assert_eq!(said(&[]), ("1".to_owned(), detail, false));
}
