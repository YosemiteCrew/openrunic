//! What a statement is made of: what counts for the patient and what does not, and that it comes to what
//! the statement says.

use openrunic_api_core::{Page, PaymentAnswer, testing::Demo};
use openrunic_api_payments::{
    lines::{OpenPart, StatementLineAnswer},
    path,
    payments::AllocationAnswer,
    worklist::{NextAction, Worklist},
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{ChargeItem, Claim, ClaimLine, PaymentAllocation, Statement, StatementStatus},
        practice::Facility,
    },
};
use openrunic_schema::Day;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::bills::{
    CLAIM, a_day_with, also_done, another, is_changed, is_claimed, is_from_now, is_recorded,
    is_voided, pays,
};
use crate::support::{
    alter, becomes, biller_at, charges_of, claim_of, claimed_again, clinic_day, days_ago, entries,
    fifty_dollars, in_the_portal, line, lines, owed, paid_towards, payment, row, statement,
    stranger, twenty_five_dollars, with,
};

/// Money for one thing. It is from the patient and posted, unless this says something else.
async fn pay(demo: &Demo, patient: Uuid, kind: Value, applied: Value) {
    let kind = with(json!({ "status": "POSTED" }), &kind);
    let payment = payment(demo, patient, kind).await.id;
    let part = with(
        json!({ "paymentId": payment, "patientId": patient }),
        &applied,
    );
    demo.insert::<PaymentAllocation>(&part).await.unwrap();
}

/// Charged, paid by insurers, adjusted, for the patient, paid by them, still open.
const fn sums(line: &StatementLineAnswer) -> [i64; 6] {
    [
        line.charged_cents,
        line.insurance_paid_cents,
        line.adjusted_cents,
        line.patient_share_cents,
        line.patient_paid_cents,
        line.outstanding_cents,
    ]
}

const fn open_claim(claim: Uuid, cents: i64) -> OpenPart {
    OpenPart {
        claim_id: Some(claim),
        charge_item_id: None,
        awaits_insurer: false,
        outstanding_cents: cents,
    }
}

const fn open_charge(charge: Uuid, cents: i64) -> OpenPart {
    OpenPart {
        claim_id: None,
        charge_item_id: Some(charge),
        awaits_insurer: false,
        outstanding_cents: cents,
    }
}

#[tokio::test]
async fn the_visits_of_the_demo_practice_come_to_what_its_statements_say() {
    let demo = clinic_day().await;
    let biller = demo.signed_in_as("biller");
    let owed = Filter::default().is_one_of("status", ["GENERATED", "SENT"]);
    let statements = demo.rows::<Statement>(&owed).await.unwrap();
    assert!(statements.len() > 10);
    for statement in statements {
        let lines = lines(&biller, statement.id).await;
        let open = lines.iter().flat_map(|line| &line.open);
        let open: i64 = open.map(|part| part.outstanding_cents).sum();
        let left: i64 = lines.iter().map(|line| line.outstanding_cents).sum();
        assert_eq!(left, i64::from(statement.balance_cents), "{lines:?}");
        assert_eq!(open, left, "{lines:?}");
        assert!(lines.is_sorted_by_key(|line| line.service_date));
    }
}

/// One patient from the bill to the end. Every figure is added up by hand.
#[tokio::test]
async fn what_somebody_owes_adds_up_after_every_step() {
    let demo = clinic_day().await;
    let biller = demo.signed_in_as("biller");
    let bill = owed(&demo, 7_500).await;
    let patient = bill.patient_id;

    // 7,800 and 2,200 were charged, and 2,500 of the first have been paid.
    let start = line(&demo, &bill).await;
    let charges = charges_of(&demo, start.encounter_id).await;
    let (first, second) = (charges[0].id, charges[1].id);
    assert_eq!(sums(&start), [10_000, 0, 0, 10_000, 2_500, 7_500]);
    let unpaid = [open_charge(first, 5_300), open_charge(second, 2_200)];
    assert_eq!(start.open, unpaid);

    // 5,300 and 700 make 6,000, and 1,500 of the second are left.
    let paid = json!({
        "status": "POSTED", "amountCents": 6_000, "allocations": [
            { "patientId": patient, "chargeItemId": first, "amountCents": 5_300 },
            { "patientId": patient, "chargeItemId": second, "amountCents": 700 },
        ],
    });
    let paid = fifty_dollars(patient, &paid);
    let answer = biller.post(path::PAYMENTS, &paid).await;
    assert_eq!(answer.status, 201, "{answer}");
    let paid = answer.json::<PaymentAnswer>().unwrap().id;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [10_000, 0, 0, 10_000, 8_500, 1_500]);
    assert_eq!(found.open, [open_charge(second, 1_500)]);

    // The 6,000 are given back, and everything is as it was.
    let refund = path::refund_payment(paid);
    assert_eq!(biller.post(&refund, &json!({})).await.status, 200);
    assert_eq!(line(&demo, &bill).await, start);

    // The practice asks for 500 less.
    let less = json!({
        "source": "ADJUSTMENT", "method": "OTHER", "status": "POSTED", "amountCents": 500,
        "allocations": [{ "patientId": patient, "chargeItemId": second, "amountCents": 500 }],
    });
    let less = fifty_dollars(patient, &less);
    assert_eq!(biller.post(path::PAYMENTS, &less).await.status, 201);
    let owed = line(&demo, &bill).await;
    assert_eq!(sums(&owed), [10_000, 0, 500, 9_500, 2_500, 7_000]);

    // To wait, and to give up, changes what is done about a debt and not how much it is.
    let theirs = async || {
        let list = biller.get(path::WORKLIST).await.json::<Worklist>().unwrap();
        let mut found = list
            .items
            .into_iter()
            .filter(|one| one.statement_id == bill.id);
        found.next().map(|one| (one.action, one.balance_cents))
    };
    let wait = json!({ "reason": "Disputed.", "until": days_ago(-14) });
    let answer = biller.post(&path::hold_statement(bill.id), &wait).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(theirs().await, Some((NextAction::Held, 7_500)));
    assert_eq!(line(&demo, &bill).await, owed);
    let why = json!({ "reason": "Uncollectable." });
    let answer = biller.post(&path::write_off_statement(bill.id), &why).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(theirs().await, None);
    assert_eq!(line(&demo, &bill).await, owed);

    // 5,300 and the 1,700 that are left of the second make 7,000, and nothing is open any more.
    let rest = json!({
        "status": "POSTED", "amountCents": 7_000, "allocations": [
            { "patientId": patient, "chargeItemId": first, "amountCents": 5_300 },
            { "patientId": patient, "chargeItemId": second, "amountCents": 1_700 },
        ],
    });
    let rest = fifty_dollars(patient, &rest);
    assert_eq!(biller.post(path::PAYMENTS, &rest).await.status, 201);
    let end = line(&demo, &bill).await;
    assert_eq!(sums(&end), [10_000, 0, 500, 9_500, 9_500, 0]);
    assert_eq!(end.open, []);

    // The bill still says what the patient was told.
    let bill: Statement = row(&demo, bill.id).await;
    assert_eq!(bill.status, StatementStatus::WrittenOff);
    assert_eq!(bill.balance_cents, 7_500);
}

#[tokio::test]
async fn an_insurer_says_what_is_left_for_the_patient() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 14_200, 600, 3_800, 0, 3_800]);
    assert_eq!(found.open, [open_claim(claim.id, 3_800)]);
    assert!(!found.services.is_empty());

    let part = json!({ "claimId": claim.id, "amountCents": 1_000 });
    pay(&demo, bill.patient_id, json!({}), part).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 14_200, 600, 3_800, 1_000, 2_800]);
    assert_eq!(found.open, [open_claim(claim.id, 2_800)]);

    // Somebody may have named the charge, or the line of the claim. It is all the same money.
    let charge = charges_of(&demo, found.encounter_id).await[0].id;
    let part = json!({ "chargeItemId": charge, "amountCents": 300 });
    pay(&demo, bill.patient_id, json!({}), part).await;
    let of_it = Filter::default().is("claimId", claim.id);
    let claim_line = demo.rows::<ClaimLine>(&of_it).await.unwrap()[0].id;
    let part = json!({ "claimLineId": claim_line, "amountCents": 200 });
    pay(&demo, bill.patient_id, json!({}), part).await;
    assert_eq!(line(&demo, &bill).await.open, [open_claim(claim.id, 2_300)]);
}

/// The figures of an earlier decision stay on a claim that goes out once more. They do not count until the insurer has decided
/// again. A bill that asked for something of the claim goes on asking for that, and for no more.
#[tokio::test]
async fn as_long_as_an_insurer_has_not_decided_the_patient_is_asked_for_nothing_new() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await.id;
    is_from_now(&demo, &bill).await;
    becomes(&demo, claim, json!({ "status": "SUBMITTED" })).await;
    let nothing = another(&demo, &bill, 0, json!({})).await;
    let more = json!({ "patientResponsibilityCents": 4_000 });
    becomes(&demo, claim, more).await;
    for (status, is_decided) in [
        ("DRAFT", false),
        ("SCRUBBED", false),
        ("SUBMITTED", false),
        ("ACKNOWLEDGED", false),
        ("REJECTED", false),
        ("REBILLED", false),
        ("DENIED", true),
        ("PARTIAL", true),
        ("PAID", true),
    ] {
        becomes(&demo, claim, json!({ "status": status })).await;
        for (asks, bill) in [(3_800, &bill), (0, &nothing)] {
            let share = if is_decided { 4_000 } else { asks };
            let found = line(&demo, bill).await;
            let expected = [18_600, 14_200, 600, share, 0, share];
            assert_eq!(sums(&found), expected, "{status} {asks}");
            assert_eq!(found.asked_for_cents, asks, "{status} {asks}");
            let open = OpenPart {
                awaits_insurer: !is_decided,
                ..open_claim(claim, share)
            };
            let open: Vec<_> = (share > 0).then_some(open).into_iter().collect();
            assert_eq!(found.open, open, "{status} {asks}");
        }
    }
}

#[tokio::test]
async fn of_a_claim_and_the_one_that_replaces_it_only_the_second_counts() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let first = claim_of(&demo, &bill).await;
    let waiting = json!({
        "priorClaimId": first.id, "status": "SUBMITTED", "totalPaidCents": 0,
        "totalAdjustedCents": 0, "patientResponsibilityCents": 0,
    });
    let second = claimed_again(&demo, &first, waiting).await;
    for status in ["REBILLED", "DENIED", "PAID"] {
        becomes(&demo, first.id, json!({ "status": status })).await;
        let found = line(&demo, &bill).await;
        assert_eq!(sums(&found), [18_600, 0, 0, 0, 0, 0], "{status}");
    }
    let decided = json!({
        "status": "PAID", "totalPaidCents": 14_000, "totalAdjustedCents": 1_600,
        "patientResponsibilityCents": 3_000,
    });
    becomes(&demo, second, decided).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 14_000, 1_600, 3_000, 0, 3_000]);
    assert_eq!(found.open, [open_claim(second, 3_000)]);

    // One that was voided replaces nothing.
    becomes(&demo, second, json!({ "status": "VOID" })).await;
    assert_eq!(line(&demo, &bill).await.open, [open_claim(first.id, 3_800)]);
}

#[tokio::test]
async fn of_two_insurers_the_second_says_what_is_left() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let first = claim_of(&demo, &bill).await;
    // What was paid for the first claim before the second one was decided still counts.
    let part = json!({ "claimId": first.id, "amountCents": 200 });
    pay(&demo, bill.patient_id, json!({}), part).await;
    let second = json!({
        "secondaryOfId": first.id, "totalChargedCents": 3_800, "totalPaidCents": 2_900,
        "totalAdjustedCents": 100, "patientResponsibilityCents": 800,
    });
    let second = claimed_again(&demo, &first, second).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 17_100, 700, 800, 200, 600]);
    assert_eq!(found.open, [open_claim(second, 600)]);

    // When the first claim is corrected, the second insurer has still said what is left.
    let corrected = json!({
        "priorClaimId": first.id, "totalPaidCents": 14_500, "totalAdjustedCents": 300,
    });
    claimed_again(&demo, &first, corrected).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 17_400, 400, 800, 200, 600]);
    assert_eq!(found.open, [open_claim(second, 600)]);
}

/// Without its claim a visit is for the patient, charge by charge. When there is another claim, what
/// they paid for the first one has paid for that. What an insurer paid for it is gone with it, and what
/// the practice took off goes on only with a claim that takes its place.
#[tokio::test]
async fn what_somebody_paid_is_not_lost_with_the_claim_they_paid_for() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let first = claim_of(&demo, &bill).await;
    for (source, amount) in [
        ("PATIENT", 1_000),
        ("PAYER_ERA", 14_200),
        ("ADJUSTMENT", 50),
    ] {
        let part = json!({ "claimId": first.id, "amountCents": amount });
        pay(&demo, bill.patient_id, json!({ "source": source }), part).await;
    }
    becomes(&demo, first.id, json!({ "status": "VOID" })).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 0, 0, 18_600, 1_000, 17_600]);
    let charge = charges_of(&demo, found.encounter_id).await[0].id;
    assert_eq!(found.open, [open_charge(charge, 17_600)]);

    for (link, less) in [(json!({}), 0), (json!({ "priorClaimId": first.id }), 50)] {
        let second = claimed_again(&demo, &first, link).await;
        let found = line(&demo, &bill).await;
        let (adjusted, share) = (600 + less, 3_800 - less);
        let expected = [18_600, 14_200, adjusted, share, 1_000, share - 1_000];
        assert_eq!(sums(&found), expected);
        assert_eq!(found.open, [open_claim(second, share - 1_000)]);
        becomes(&demo, second, json!({ "status": "VOID" })).await;
    }
}

/// A charge that was entered with the wrong code is voided, and the right one is entered in its place.
#[tokio::test]
async fn what_somebody_paid_is_not_lost_with_the_charge_they_paid_for() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let visit = line(&demo, &bill).await.encounter_id;
    let wrong = &charges_of(&demo, visit).await[0];
    let voided = json!({ "status": "VOIDED", "voidReason": "The wrong code." });
    let this = Filter::default().is("id", wrong.id);
    alter::<ChargeItem>(&demo, &this, voided).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [2_200, 0, 0, 2_200, 2_500, -300]);
    assert_eq!((found.services.len(), found.open), (1, vec![]));

    let right = json!({ "id": Uuid::now_v7(), "totalPriceCents": 5_000 });
    let right = with(json!(wrong), &right);
    let right = demo.insert::<ChargeItem>(&right).await.unwrap().id;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [7_200, 0, 0, 7_200, 2_500, 4_700]);
    let other = charges_of(&demo, visit).await[1].id;
    let open = [open_charge(other, 2_200), open_charge(right, 2_500)];
    assert_eq!(found.open, open);
}

#[tokio::test]
async fn only_a_posted_payment_makes_a_bill_smaller() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 2_500).await;
    let before = line(&demo, &bill).await;
    assert_eq!(sums(&before), [4_500, 0, 0, 4_500, 2_000, 2_500]);
    let charge = before.open[0].charge_item_id.unwrap();
    let to = json!({ "chargeItemId": charge, "amountCents": 100 });
    for status in ["PENDING", "FAILED", "VOIDED", "REFUNDED"] {
        let kind = json!({ "status": status });
        pay(&demo, bill.patient_id, kind, to.clone()).await;
        assert_eq!(line(&demo, &bill).await, before, "{status}");
    }
    for source in ["PATIENT", "ADAPTER"] {
        let kind = json!({ "source": source });
        pay(&demo, bill.patient_id, kind, to.clone()).await;
    }
    let after = line(&demo, &bill).await;
    assert_eq!(sums(&after), [4_500, 0, 0, 4_500, 2_200, 2_300]);
    assert_eq!(after.open, [open_charge(charge, 2_300)]);
}

/// An allocation says whose account it is. What was booked for somebody else makes nobody else's bill
/// smaller, and their chart is not opened for it.
#[tokio::test]
async fn what_is_for_somebody_elses_account_does_not_count() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await.id;
    let before = line(&demo, &bill).await;
    let part = json!({ "claimId": claim, "amountCents": 500 });
    pay(&demo, stranger(&demo).await, json!({}), part).await;
    assert_eq!(line(&demo, &bill).await, before);
    assert_eq!(entries(&demo, "chart.access.denied").await.len(), 0);
}

/// What an insurer or the practice takes off the price is no payment of anybody.
#[tokio::test]
async fn what_is_taken_off_the_price_is_not_what_the_patient_paid() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 2_500).await;
    let charge = line(&demo, &bill).await.open[0].charge_item_id.unwrap();
    for (source, amount, group) in [
        ("PAYER_ERA", 1_000, None),
        ("PAYER_ERA", 300, Some("CO")),
        ("ADJUSTMENT", 50, None),
        ("PATIENT", 5, Some("OA")),
    ] {
        let kind = json!({ "source": source });
        let applied = json!({
            "chargeItemId": charge, "amountCents": amount, "adjustmentGroupCode": group,
        });
        pay(&demo, bill.patient_id, kind, applied).await;
    }
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [4_500, 1_000, 355, 3_145, 2_000, 1_145]);

    // Whoever is asked for nothing gets back what they paid, and no more.
    let applied = json!({ "chargeItemId": charge, "amountCents": 5_000 });
    pay(
        &demo,
        bill.patient_id,
        json!({ "source": "ADJUSTMENT" }),
        applied,
    )
    .await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [4_500, 1_000, 5_355, 0, 2_000, -2_000]);
}

/// What an insurer paid for a claim is in the claim. The practice can still ask for less than the
/// insurer says is left.
#[tokio::test]
async fn what_an_insurer_paid_for_a_claim_is_counted_once() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await.id;
    for (source, amount, group) in [
        ("PAYER_ERA", 14_200, None),
        ("PAYER_ERA", 600, Some("CO")),
        ("ADJUSTMENT", 800, None),
    ] {
        let applied = json!({
            "claimId": claim, "amountCents": amount, "adjustmentGroupCode": group,
        });
        pay(&demo, bill.patient_id, json!({ "source": source }), applied).await;
    }
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 14_200, 1_400, 3_000, 0, 3_000]);
    assert_eq!(found.open, [open_claim(claim, 3_000)]);
}

/// A claim is voided when its insurer has paid it already, so the insurer gets the money back. The charge is open again, also
/// when the payment had named it besides the claim.
#[tokio::test]
async fn what_an_insurer_paid_for_a_claim_is_gone_with_the_claim() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await.id;
    let on_it = Filter::default().is("claimId", claim);
    let on_it = demo.rows::<ClaimLine>(&on_it).await.unwrap().remove(0);
    let charge = on_it.charge_item_id;
    let applied = json!({
        "claimId": claim, "claimLineId": on_it.id, "chargeItemId": charge, "amountCents": 14_200,
    });
    let from_it = json!({ "source": "PAYER_ERA" });
    pay(&demo, bill.patient_id, from_it, applied).await;
    let found = line(&demo, &bill).await;
    assert_eq!(found.open, [open_claim(claim, 3_800)]);

    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [18_600, 0, 0, 18_600, 0, 18_600]);
    assert_eq!(found.open, [open_charge(charge, 18_600)]);
}

/// Too much for one thing is there for the others of the same visit, so what is open is never more than
/// what is owed.
#[tokio::test]
async fn whoever_paid_too_much_has_nothing_open() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let open = line(&demo, &bill).await.open;
    let (first, second) = (open[0].charge_item_id, open[1].charge_item_id);
    let too_much = json!({ "chargeItemId": second, "amountCents": 3_000 });
    pay(&demo, bill.patient_id, json!({}), too_much).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [10_000, 0, 0, 10_000, 5_500, 4_500]);
    assert_eq!(found.open, [open_charge(first.unwrap(), 4_500)]);

    // The 800 that are too much are taken off once: 5,300 and 200 are the 5,500 that are owed.
    let charge = charges_of(&demo, found.encounter_id).await.remove(0);
    let third = json!({ "id": Uuid::now_v7(), "totalPriceCents": 1_000 });
    let third = with(json!(charge), &third);
    let third = demo.insert::<ChargeItem>(&third).await.unwrap().id;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [11_000, 0, 0, 11_000, 5_500, 5_500]);
    let open = [open_charge(first.unwrap(), 5_300), open_charge(third, 200)];
    assert_eq!(found.open, open);

    let rest = json!({ "chargeItemId": first, "amountCents": 6_000 });
    pay(&demo, bill.patient_id, json!({}), rest).await;
    let found = line(&demo, &bill).await;
    assert_eq!((found.outstanding_cents, found.open), (-500, vec![]));
}

#[tokio::test]
async fn a_visit_belongs_to_the_period_in_which_it_began() {
    let demo = clinic_day().await;
    let biller = demo.signed_in_as("biller");
    let days = async |statement: Uuid| -> Vec<Day> {
        let lines = lines(&biller, statement).await;
        lines.iter().map(|line| line.service_date).collect()
    };
    let bill = owed(&demo, 31_000).await;
    // It begins on the day of the first of its two visits and ends on the day of the second.
    let both = [bill.period_start.unwrap(), bill.period_end.unwrap()];
    assert_eq!(days(bill.id).await, both);

    // A charge that was added on a later day of the same visit moves nothing, and neither does one that
    // was voided.
    let visit = lines(&biller, bill.id).await[0].encounter_id;
    let charge = json!(charges_of(&demo, visit).await[0]);
    let after = |day: Day| Day::from(day.tomorrow().unwrap());
    let before = |day: Day| Day::from(day.yesterday().unwrap());
    for (day, status) in [(after(both[1]), "OPEN"), (before(both[0]), "VOIDED")] {
        let another = json!({ "id": Uuid::now_v7(), "serviceDate": day, "status": status });
        let another = with(charge.clone(), &another);
        demo.insert::<ChargeItem>(&another).await.unwrap();
        assert_eq!(days(bill.id).await, both, "{status}");
    }

    let until = before(both[1]);
    for (period, visits) in [
        (
            json!({ "periodStart": after(both[0]), "periodEnd": both[1] }),
            &both[1..],
        ),
        (
            json!({ "periodStart": both[0], "periodEnd": until }),
            &both[..1],
        ),
        // One that says no period is about everything until it was generated.
        (json!({ "generatedAt": until.begins() }), &both[..1]),
    ] {
        let part = statement(&demo, bill.patient_id, period).await.id;
        assert_eq!(days(part).await, visits);
    }
}

#[tokio::test]
async fn a_charge_that_was_voided_is_not_there() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 2_500).await;
    let charge = line(&demo, &bill).await.open[0].charge_item_id.unwrap();
    let voided = json!({ "status": "VOIDED", "voidReason": "Entered twice." });
    alter::<ChargeItem>(&demo, &Filter::default().is("id", charge), voided).await;
    let left = lines(&demo.signed_in_as("biller"), bill.id).await;
    assert_eq!(left, []);
    // The bill itself says what it said.
    assert_eq!(row::<Statement>(&demo, bill.id).await.balance_cents, 2_500);
}

/// Its charges stay open until somebody voids them. Nobody asks the patient to pay for them.
#[tokio::test]
async fn a_visit_that_did_not_take_place_is_not_there() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 31_000).await;
    let everything = lines(&demo.signed_in_as("biller"), bill.id).await;
    let first = Filter::default().is("id", everything[0].encounter_id);
    for (status, there) in [
        ("CANCELLED", &everything[1..]),
        ("ENTERED_IN_ERROR", &everything[1..]),
        ("PLANNED", &everything[..]),
        ("IN_PROGRESS", &everything[..]),
        ("ON_HOLD", &everything[..]),
        ("COMPLETED", &everything[..]),
    ] {
        alter::<Encounter>(&demo, &first, json!({ "status": status })).await;
        for reader in [
            demo.signed_in_as("biller"),
            in_the_portal(&demo, bill.patient_id),
        ] {
            assert_eq!(lines(&reader, bill.id).await, there, "{status}");
        }
    }
}

/// Like every list, this one has nothing from a site that the reader has no grant for. Patients see all
/// of their own.
#[tokio::test]
async fn a_visit_at_a_closed_site_is_left_out() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 31_000).await;
    let everything = lines(&demo.signed_in_as("biller"), bill.id).await;
    let first = Filter::default().is("encounterId", everything[0].encounter_id);
    let elsewhere = json!({ "facilityId": demo.id_of::<Facility>("code", "RIV").await.unwrap() });
    alter::<ChargeItem>(&demo, &first, elsewhere).await;
    let near = biller_at(&demo, "CEDAR").await;
    assert_eq!(lines(&near, bill.id).await, everything[1..]);
    let own = in_the_portal(&demo, bill.patient_id);
    assert_eq!(lines(&own, bill.id).await, everything);
}

/// A receipt says for which visit the money was, and an allocation names only a charge or a claim.
#[tokio::test]
async fn a_part_of_a_payment_says_which_visit_it_was_for() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await;
    let whole = line(&demo, &bill).await;
    let charges = charges_of(&demo, claim.encounter_id).await;
    // What was voided was not done, whatever the claim says that was sent before.
    let mut voided = json!(charges[0]);
    voided["id"] = json!(Uuid::now_v7());
    voided["status"] = json!("VOIDED");
    demo.insert::<ChargeItem>(&voided).await.unwrap();
    let all: Vec<_> = charges
        .iter()
        .map(|done| (done.id, &done.display))
        .collect();
    assert!(whole.services.iter().eq(all.iter().map(|(_, name)| *name)));
    for (to, services) in [
        (json!({ "claimId": claim.id }), &all[..]),
        (json!({ "chargeItemId": charges[0].id }), &all[..1]),
        (json!({}), &[]),
    ] {
        let payment = payment(&demo, bill.patient_id, json!({})).await.id;
        let part = json!({ "paymentId": payment, "patientId": bill.patient_id, "amountCents": 5 });
        let part = with(part, &to);
        demo.insert::<PaymentAllocation>(&part).await.unwrap();
        let answer = demo
            .signed_in_as("biller")
            .get(&path::allocations(payment))
            .await;
        let parts = answer.json::<Page<AllocationAnswer>>().unwrap().data;
        let visit = (!services.is_empty()).then_some((claim.encounter_id, whole.service_date));
        let part = &parts[0];
        assert_eq!(part.encounter_id.zip(part.service_date), visit);
        let told = part.services.iter();
        let told: Vec<_> = told
            .map(|done| (done.charge_item_id, &done.display))
            .collect();
        assert_eq!(told, services);
    }
}

/// A payment for a claim says what is on that claim, and not what came in late beside it. What was taken off the visit since is
/// named only when nothing else is left. An old claim can say nothing about what it is about, and that is its whole visit then, and
/// no other one that the payment is for as well.
#[tokio::test]
async fn a_payment_for_a_claim_says_what_is_on_it() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, "2026-01-10", [2_000, 1_000]).await;
    let (_, [elsewhere]) = a_day_with(&demo, "2026-01-12", [700]).await;
    for (charge, name) in [
        (first, "Heart tracing"),
        (second, "Blood count"),
        (elsewhere, "Stitches"),
    ] {
        is_changed(&demo, charge, json!({ "display": name })).await;
    }
    let vaccine = json!({ "display": "Vaccine" });
    also_done(&demo, first, 500, vaccine).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    let old = json!({ "id": Uuid::now_v7() });
    let old = with(json!(row::<Claim>(&demo, claim).await), &old);
    let old = demo.insert::<Claim>(&old).await.unwrap().id;
    let other = is_claimed(&demo, &[elsewhere]).await;
    let parts = [(claim, 300), (old, 200), (other, 100)];
    let paid = pays(&demo, &about, CLAIM, &parts).await;
    let named = async || {
        let biller = demo.signed_in_as("biller");
        let answer = biller.get(&path::allocations(paid)).await;
        let mut parts = answer.json::<Page<AllocationAnswer>>().unwrap().data;
        assert!(parts.iter().all(|part| part.encounter_id.is_some()));
        parts.sort_by_key(|part| part.amount_cents);
        let named = parts.iter().map(|part| {
            let names = part.services.iter().map(|done| done.display.as_str());
            names.collect::<Vec<_>>().join(", ")
        });
        named.collect::<Vec<_>>()
    };
    let (both, all) = (
        "Heart tracing, Blood count",
        "Heart tracing, Blood count, Vaccine",
    );
    assert_eq!(named().await, ["Stitches", all, both]);
    is_voided(&demo, first).await;
    let (all, one) = ("Blood count, Vaccine", "Blood count");
    assert_eq!(named().await, ["Stitches", all, one]);
    is_voided(&demo, second).await;
    assert_eq!(named().await, ["Stitches", "Vaccine", both]);
}

/// A line of a claim says which claim and which charge it is about. So money for one is for that service on that visit, also when
/// the claim is named as well. A charge that is named besides the line goes before the one on it, as it does when a statement
/// counts the money.
#[tokio::test]
async fn a_payment_for_a_line_of_a_claim_says_what_is_on_that_line() {
    let demo = clinic_day().await;
    let (about, charges) = a_day_with(&demo, "2026-01-10", [2_000, 1_000]).await;
    let visit = row::<ChargeItem>(&demo, charges[0]).await.encounter_id;
    let claim = is_claimed(&demo, &charges).await;
    let on_it = Filter::default().is("claimId", claim);
    for line in demo.rows::<ClaimLine>(&on_it).await.unwrap() {
        let other = charges.into_iter().find(|id| *id != line.charge_item_id);
        for (besides, service) in [
            (json!({}), Some(line.charge_item_id)),
            (json!({ "claimId": claim }), Some(line.charge_item_id)),
            (json!({ "chargeItemId": other }), other),
        ] {
            let part = json!({
                "patientId": about.patient_id, "claimLineId": line.id, "amountCents": 300,
            });
            let parts = json!({ "allocations": [with(part, &besides)] });
            let paid = paid_towards(&about, Uuid::nil(), 300, &parts);
            let paid = path::allocations(is_recorded(&demo, &paid).await);
            let answer = demo.signed_in_as("biller").get(&paid).await;
            let parts = answer.json::<Page<AllocationAnswer>>().unwrap().data;
            let part = &parts[0];
            let day = part.service_date.map(|day| day.to_string());
            assert_eq!(
                (part.encounter_id, day.as_deref()),
                (Some(visit), Some("2026-01-10"))
            );
            let named = part.services.iter().map(|done| Some(done.charge_item_id));
            assert_eq!(named.collect::<Vec<_>>(), [service]);
        }
    }
}

/// Five euros are five of something, and the bill is in dollars. So they neither pay for the visit nor leave less open on
/// it, whoever they are from. The desk goes by what is open when it takes the next payment.
#[tokio::test]
async fn what_was_paid_in_another_currency_is_not_on_the_lines() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let before = line(&demo, &bill).await;
    assert_eq!(sums(&before), [4_500, 0, 0, 4_500, 2_000, 2_500]);
    let given_up = json!([{
        "patientId": bill.patient_id, "chargeItemId": charge, "amountCents": 500,
        "adjustmentGroupCode": "CO",
    }]);
    let euros = |except: Value| {
        let euros = json!({ "currency": "EUR", "settles": false });
        paid_towards(&bill, charge, 500, &with(euros, &except))
    };
    let biller = demo.signed_in_as("biller");
    for paid in [
        euros(json!({})),
        euros(json!({ "currency": "eur" })),
        euros(json!({ "source": "ADJUSTMENT", "allocations": given_up })),
    ] {
        let answer = biller.post(path::PAYMENTS, &paid).await;
        assert_eq!(answer.status, 201, "{answer}");
        assert_eq!(line(&demo, &bill).await, before, "{paid}");
    }

    // On a bill in euros it is the other way round: these count, and the twenty dollars from before do not.
    let in_euros = json!({ "currency": "EUR" });
    alter::<Statement>(&demo, &Filter::default().is("id", bill.id), in_euros).await;
    let found = line(&demo, &bill).await;
    assert_eq!(sums(&found), [4_500, 0, 500, 4_000, 1_000, 3_000]);
    let paid = euros(json!({ "currency": "eur", "settles": true }));
    let answer = biller.post(path::PAYMENTS, &paid).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(line(&demo, &bill).await.outstanding_cents, 2_500);
    assert_eq!(row::<Statement>(&demo, bill.id).await.balance_cents, 2_000);
    let payment = answer.json::<PaymentAnswer>().unwrap().id;
    let settles = json!({ "settles": true });
    let answer = biller.post(&path::refund_payment(payment), &settles).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(line(&demo, &bill).await, found);
    assert_eq!(row::<Statement>(&demo, bill.id).await.balance_cents, 2_500);
}
