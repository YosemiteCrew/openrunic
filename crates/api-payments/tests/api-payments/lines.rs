//! What a statement is made of: what counts for the patient and what does not, and that it comes to what
//! the statement says.

use jiff::SignedDuration;
use openrunic_api_core::{
    Page, PaymentAnswer,
    testing::{Demo, Person},
};
use openrunic_api_payments::{
    lines::{OpenPart, StatementLineAnswer},
    path,
    payments::AllocationAnswer,
    routes,
    worklist::{NextAction, Worklist},
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{
            ChargeItem, Claim, ClaimLine, Payment, PaymentAllocation, Statement, StatementStatus,
        },
        practice::Facility,
    },
};
use openrunic_schema::{Day, Instant};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Step, alter, biller_at, days_ago, entries, fifty_dollars, in_the_portal, payment, row,
    statement, stranger, with,
};

/// The demo practice in the middle of a clinic day. Its patients have had bills for a while then.
async fn clinic_day() -> Demo {
    Demo::on(Instant::now().day(), routes()).await.unwrap()
}

async fn lines(person: &Person<'_>, statement: Uuid) -> Vec<StatementLineAnswer> {
    let answer = person.get(&path::statement_lines(statement)).await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json::<Page<_>>().unwrap().data
}

/// The only line of a statement, as the biller sees it.
async fn line(demo: &Demo, statement: &Statement) -> StatementLineAnswer {
    let mut lines = lines(&demo.signed_in_as("biller"), statement.id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines.remove(0)
}

/// The statement of the demo practice about which so much is still owed.
async fn owed(demo: &Demo, balance: i32) -> Statement {
    let filter = Filter::default().is("balanceCents", balance);
    demo.rows::<Statement>(&filter).await.unwrap().remove(0)
}

/// The claim about the only visit of a statement.
async fn claim_of(demo: &Demo, statement: &Statement) -> Claim {
    let visit = line(demo, statement).await.encounter_id;
    let filter = Filter::default().is("encounterId", visit);
    demo.rows::<Claim>(&filter).await.unwrap().remove(0)
}

/// The charges of a visit, in the order in which a line has them.
async fn charges_of(demo: &Demo, visit: Uuid) -> Vec<ChargeItem> {
    let filter = Filter::default().is("encounterId", visit);
    let mut charges = demo.rows::<ChargeItem>(&filter).await.unwrap();
    charges.sort_by_key(|charge| (charge.service_date, charge.id));
    charges
}

/// Another claim about the same charges, which says this besides.
async fn claimed_again(demo: &Demo, claim: &Claim, besides: Value) -> Uuid {
    let own = with(besides, &json!({ "id": Uuid::now_v7() }));
    let again: Claim = demo.insert(&with(json!(claim), &own)).await.unwrap();
    let lines = Filter::default().is("claimId", claim.id);
    for line in demo.rows::<ClaimLine>(&lines).await.unwrap() {
        let own = json!({ "id": Uuid::now_v7(), "claimId": again.id });
        let line = with(json!(line), &own);
        demo.insert::<ClaimLine>(&line).await.unwrap();
    }
    again.id
}

async fn becomes(demo: &Demo, claim: Uuid, change: Value) {
    alter::<Claim>(demo, &Filter::default().is("id", claim), change).await;
}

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
        outstanding_cents: cents,
    }
}

const fn open_charge(charge: Uuid, cents: i64) -> OpenPart {
    OpenPart {
        claim_id: None,
        charge_item_id: Some(charge),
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

/// The figures of an earlier decision stay on a claim that goes out once more. They do not count until
/// the insurer has decided again.
#[tokio::test]
async fn as_long_as_an_insurer_has_not_decided_the_patient_is_asked_for_nothing() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await.id;
    for (status, share) in [
        ("DRAFT", 0),
        ("SCRUBBED", 0),
        ("SUBMITTED", 0),
        ("ACKNOWLEDGED", 0),
        ("REJECTED", 0),
        ("REBILLED", 0),
        ("DENIED", 3_800),
        ("PARTIAL", 3_800),
        ("PAID", 3_800),
    ] {
        becomes(&demo, claim, json!({ "status": status })).await;
        let found = line(&demo, &bill).await;
        let expected = [18_600, 14_200, 600, share, 0, share];
        assert_eq!(sums(&found), expected, "{status}");
        let open: Vec<_> = (share > 0)
            .then(|| open_claim(claim, share))
            .into_iter()
            .collect();
        assert_eq!(found.open, open, "{status}");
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
    assert_eq!(found.open, [open_charge(right, 4_700)]);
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
    let mut charges = charges_of(&demo, claim.encounter_id).await;
    // What was voided was not done, whatever the claim says that was sent before.
    let mut voided = json!(charges[0]);
    voided["id"] = json!(Uuid::now_v7());
    voided["status"] = json!("VOIDED");
    demo.insert::<ChargeItem>(&voided).await.unwrap();
    let charge = charges.remove(0);
    for (to, services) in [
        (json!({ "claimId": claim.id }), whole.services),
        (json!({ "chargeItemId": charge.id }), vec![charge.display]),
        (json!({}), vec![]),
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
        assert_eq!(part.services, services);
    }
}

/// So much for one charge on a statement, the way an app sends it, unless this says something else.
fn paid_towards(statement: &Statement, charge: Uuid, cents: i32, except: &Value) -> Value {
    let part = json!({
        "patientId": statement.patient_id, "chargeItemId": charge, "amountCents": cents,
    });
    let payment = json!({
        "id": Uuid::now_v7(), "patientId": statement.patient_id, "source": "PATIENT",
        "method": "CASH", "status": "POSTED", "amountCents": cents, "allocations": [part],
        "settles": true,
    });
    with(payment, except)
}

/// The statement about 25 dollars, and the charge on it that is open.
async fn twenty_five_dollars(demo: &Demo) -> (Statement, Uuid) {
    let statement = owed(demo, 2_500).await;
    let open = line(demo, &statement).await.open;
    (statement, open[0].charge_item_id.unwrap())
}

#[tokio::test]
async fn a_statement_moves_with_a_payment_when_that_is_said() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let biller = demo.signed_in_as("biller");
    let says = async || row::<Statement>(&demo, bill.id).await.balance_cents;
    let record = async |except: Value| {
        let payment = paid_towards(&bill, charge, 500, &except);
        let answer = biller.post(path::PAYMENTS, &payment).await;
        assert_eq!(answer.status, 201, "{answer}");
        answer.json::<PaymentAnswer>().unwrap().id
    };
    let becomes = async |address: String, said: Value| {
        let answer = biller.post(&address, &said).await;
        assert_eq!(answer.status, 200, "{answer}");
        answer.json::<PaymentAnswer>().unwrap()
    };
    let settles = || json!({ "settles": true });

    let apart = record(json!({ "settles": false })).await;
    assert_eq!(says().await, 2_500);
    // It says 5 dollars more than its visit from now on, and moves by what is paid all the same.
    let first = record(json!({})).await;
    assert_eq!(says().await, 2_000);
    let pending = record(json!({ "status": "PENDING" })).await;
    assert_eq!(says().await, 2_000);
    let posted = becomes(path::post_payment(pending), settles()).await;
    assert!(posted.settles, "{posted:?}");
    assert_eq!(says().await, 1_500);

    becomes(path::void_payment(pending), settles()).await;
    assert_eq!(says().await, 2_000);
    becomes(path::refund_payment(first), settles()).await;
    assert_eq!(says().await, 2_500);
    // It had lowered nothing, so there is nothing to raise again.
    becomes(path::void_payment(apart), settles()).await;
    assert_eq!(says().await, 2_500);
    assert_eq!(line(&demo, &bill).await.outstanding_cents, 2_500);

    // Whoever does not say it leaves the balance as it is, also after the payment had lowered it.
    let last = record(json!({})).await;
    becomes(path::void_payment(last), json!({})).await;
    assert_eq!(says().await, 2_000);
}

/// No release before 0.6.0 lowered a balance, and other programs may not. The patient would be asked for more than they
/// ever owed if such a payment raised it. A statement that was made afterwards is about what was left.
#[tokio::test]
async fn a_payment_that_lowered_nothing_raises_only_what_was_made_after_it() {
    let demo = clinic_day().await;
    let (before, charge) = twenty_five_dollars(&demo).await;
    let biller = demo.signed_in_as("biller");
    let another = async |except: Value| {
        let own = json!({ "id": Uuid::now_v7(), "createdAt": Instant::now() });
        let another = with(json!(before), &with(own, &except));
        demo.insert::<Statement>(&another).await.unwrap().id
    };
    let draft = another(json!({ "status": "DRAFT" })).await;
    // It was said while the money was still to come, and not when it came.
    let payment = json!({ "status": "PENDING" });
    let payment = paid_towards(&before, charge, 500, &payment);
    let payment = biller.post(path::PAYMENTS, &payment).await;
    let payment = payment.json::<PaymentAnswer>().unwrap();
    let meanwhile = another(json!({})).await;
    let posted = biller
        .post(&path::post_payment(payment.id), &json!({}))
        .await;
    assert_eq!(posted.status, 200, "{posted}");
    let posted: PaymentAnswer = posted.json().unwrap();
    assert!(!posted.settles, "{posted:?}");

    let later = Instant::from(*posted.posted_at.unwrap() + SignedDuration::from_mins(1));
    let after = another(json!({ "createdAt": later, "balanceCents": 2_000 })).await;
    let left = json!({ "balanceCents": 2_000 });
    let generated = biller.post(&path::generate_statement(draft), &left).await;
    assert_eq!(generated.status, 200, "{generated}");
    let back = json!({ "settles": true });
    let back = biller.post(&path::void_payment(payment.id), &back).await;
    assert_eq!(back.status, 200, "{back}");
    for bill in [before.id, meanwhile, after, draft] {
        assert_eq!(row::<Statement>(&demo, bill).await.balance_cents, 2_500);
    }
}

/// Nobody here knows what a euro is worth in dollars, so the balance cannot move by either of the two numbers.
#[tokio::test]
async fn a_payment_settles_no_statement_in_another_currency() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let biller = demo.signed_in_as("biller");
    let pays = async |except: Value| {
        let payment = paid_towards(&bill, charge, 500, &except);
        biller.post(path::PAYMENTS, &payment).await
    };
    let says = async || row::<Statement>(&demo, bill.id).await.balance_cents;
    let recorded = async || {
        let paid = Filter::default().is("patientId", bill.patient_id);
        demo.rows::<Payment>(&paid).await.unwrap().len()
    };
    let before = recorded().await;
    let answer = pays(json!({ "currency": "EUR" })).await;
    assert_eq!(answer.status, 409, "{answer}");
    let expected = "A payment in EUR cannot settle a statement in USD.";
    assert_eq!(answer.problem().unwrap().detail, expected);
    assert_eq!((says().await, recorded().await), (2_500, before));

    // Whoever does not ask for the balance to move can record it.
    let answer = pays(json!({ "currency": "EUR", "settles": false })).await;
    assert_eq!((answer.status, says().await), (201, 2_500), "{answer}");
    // Whichever way the three letters are written, they are the same money.
    let answer = pays(json!({ "currency": "usd" })).await;
    assert_eq!((answer.status, says().await), (201, 2_000), "{answer}");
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

/// A bill in dollars does not count what was paid in euros. So it stays as it is when that is given back, and it is no
/// reason to keep the money, whether the payment had lowered a bill in euros or none at all.
#[tokio::test]
async fn a_payment_can_be_given_back_beside_a_statement_in_another_currency() {
    for (lowers, other, before, after) in
        [(false, "USD", 2_500, 2_500), (true, "EUR", 2_000, 2_500)]
    {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        let id = Filter::default().is("id", bill.id);
        alter::<Statement>(&demo, &id, json!({ "currency": other })).await;
        let biller = demo.signed_in_as("biller");
        let euros = json!({ "currency": "EUR", "settles": lowers });
        let payment = paid_towards(&bill, charge, 500, &euros);
        let answer = biller.post(path::PAYMENTS, &payment).await;
        assert_eq!(answer.status, 201, "{answer}");
        let payment = answer.json::<PaymentAnswer>().unwrap().id;
        let next = json!({ "status": "GENERATED", "periodEnd": Instant::now().day() });
        let next = statement(&demo, bill.patient_id, next).await;
        let says = async || {
            let balance = async |id| row::<Statement>(&demo, id).await.balance_cents;
            (balance(bill.id).await, balance(next.id).await)
        };
        assert_eq!(says().await, (before, 2_500));
        let settles = json!({ "settles": true });
        let answer = biller.post(&path::void_payment(payment), &settles).await;
        assert_eq!(answer.status, 200, "{answer}");
        assert_eq!(says().await, (after, 2_500));
    }
}

/// What makes a visit one that nobody owes anything for.
async fn is_gone(demo: &Demo, visit: Uuid, how: &str) {
    if how == "VOIDED" {
        let charges = Filter::default().is("encounterId", visit);
        alter::<ChargeItem>(demo, &charges, json!({ "status": how })).await;
    } else {
        let visit = Filter::default().is("id", visit);
        alter::<Encounter>(demo, &visit, json!({ "status": how })).await;
    }
}

const GONE: [&str; 3] = ["CANCELLED", "ENTERED_IN_ERROR", "VOIDED"];

/// The bill has asked for that visit, so whatever is paid for it makes the bill smaller. Nobody owes the money any more, so
/// the patient is not asked for it again when they get it back.
#[tokio::test]
async fn money_for_a_visit_that_is_gone_is_not_asked_for_twice() {
    for how in GONE {
        for take_back in [path::refund_payment as Step, path::void_payment] {
            let demo = clinic_day().await;
            let (bill, charge) = twenty_five_dollars(&demo).await;
            let biller = demo.signed_in_as("biller");
            let says = async || row::<Statement>(&demo, bill.id).await.balance_cents;
            let pay = async |cents| {
                let payment = paid_towards(&bill, charge, cents, &json!({}));
                let answer = biller.post(path::PAYMENTS, &payment).await;
                assert_eq!(answer.status, 201, "{how}: {answer}");
                answer.json::<PaymentAnswer>().unwrap().id
            };
            let give_back = async |payment| {
                let settles = json!({ "settles": true });
                let answer = biller.post(&take_back(payment), &settles).await;
                assert_eq!(answer.status, 200, "{how}: {answer}");
            };

            // As long as it is owed the bill goes down and up again.
            let first = pay(700).await;
            assert_eq!(says().await, 1_800);
            give_back(first).await;
            assert_eq!(says().await, 2_500);

            let first = pay(1_000).await;
            is_gone(&demo, line(&demo, &bill).await.encounter_id, how).await;
            let now = async || (says().await, lines(&biller, bill.id).await);
            assert_eq!(now().await, (1_500, vec![]), "{how}");
            // They still have the letter that asks for the rest, and pay it.
            let second = pay(1_500).await;
            assert_eq!(now().await, (0, vec![]), "{how}");
            for payment in [first, second] {
                give_back(payment).await;
                assert_eq!(now().await, (0, vec![]), "{how}");
            }
        }
    }
}

/// A bill that was made afterwards never asked for that visit. So nothing about it moves the bill, neither what is paid
/// for it nor what is given back.
#[tokio::test]
async fn a_visit_that_was_gone_before_does_not_move_a_bill() {
    for how in GONE {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        let biller = demo.signed_in_as("biller");
        let everything = json!({ "periodEnd": Instant::now().day() });
        let drafted = statement(&demo, bill.patient_id, everything.clone())
            .await
            .id;
        is_gone(&demo, line(&demo, &bill).await.encounter_id, how).await;
        let generated = biller
            .post(&path::generate_statement(drafted), &json!({}))
            .await;
        assert_eq!(generated.status, 200, "{generated}");
        // One from another program keeps the day it had there.
        let brought = json!({ "status": "SENT", "generatedAt": days_ago(30) });
        let brought = with(everything, &brought);
        let brought = statement(&demo, bill.patient_id, brought).await.id;
        let says = async || {
            let mut balances = Vec::new();
            for bill in [bill.id, drafted, brought] {
                balances.push(row::<Statement>(&demo, bill).await.balance_cents);
            }
            balances
        };

        let payment = paid_towards(&bill, charge, 1_000, &json!({}));
        let answer = biller.post(path::PAYMENTS, &payment).await;
        assert_eq!(answer.status, 201, "{answer}");
        assert_eq!(says().await, [1_500, 2_500, 2_500], "{how}");
        let payment = answer.json::<PaymentAnswer>().unwrap().id;
        let settles = json!({ "settles": true });
        let answer = biller.post(&path::refund_payment(payment), &settles).await;
        assert_eq!(answer.status, 200, "{answer}");
        assert_eq!(says().await, [1_500, 2_500, 2_500], "{how}");
    }
}

/// The practice voids one of two charges and gives its price up on the bill as well. The other one is left on both.
#[tokio::test]
async fn a_bill_still_asks_for_a_charge_that_was_voided_since() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let other = json!({ "id": Uuid::now_v7(), "totalPriceCents": 600 });
    let other = with(json!(row::<ChargeItem>(&demo, charge).await), &other);
    let other = demo.insert::<ChargeItem>(&other).await.unwrap().id;
    let id = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &id, json!({ "balanceCents": 3_100 })).await;
    let voided = Filter::default().is("id", other);
    alter::<ChargeItem>(&demo, &voided, json!({ "status": "VOIDED" })).await;

    let biller = demo.signed_in_as("biller");
    let says = async || {
        let open = line(&demo, &bill).await.outstanding_cents;
        (row::<Statement>(&demo, bill.id).await.balance_cents, open)
    };
    assert_eq!(says().await, (3_100, 2_500));
    let part = json!([{
        "patientId": bill.patient_id, "chargeItemId": other, "amountCents": 600,
        "adjustmentGroupCode": "CO",
    }]);
    let given_up = json!({ "source": "ADJUSTMENT", "allocations": part });
    let given_up = paid_towards(&bill, other, 600, &given_up);
    let answer = biller.post(path::PAYMENTS, &given_up).await;
    assert_eq!(
        (answer.status, says().await),
        (201, (2_500, 2_500)),
        "{answer}"
    );
    // What the patient pays for it pays for the rest of the visit, and that is owed again when they get it back.
    let answer = biller
        .post(path::PAYMENTS, &paid_towards(&bill, other, 600, &json!({})))
        .await;
    assert_eq!(
        (answer.status, says().await),
        (201, (1_900, 1_900)),
        "{answer}"
    );
    let payment = answer.json::<PaymentAnswer>().unwrap().id;
    let back = json!({ "settles": true });
    let answer = biller.post(&path::refund_payment(payment), &back).await;
    assert_eq!(
        (answer.status, says().await),
        (200, (2_500, 2_500)),
        "{answer}"
    );
}

/// One payment for two visits. Only one of them took place, and only for that one the patient owes the money again.
#[tokio::test]
async fn a_visit_that_is_gone_does_not_hold_the_others_on_a_bill() {
    for how in GONE {
        let demo = clinic_day().await;
        let bill = owed(&demo, 31_000).await;
        let biller = demo.signed_in_as("biller");
        let says = async || row::<Statement>(&demo, bill.id).await.balance_cents;
        let visits = lines(&biller, bill.id).await;
        let part = |visit: &StatementLineAnswer, cents: i32| {
            let charge = visit.open[0].charge_item_id;
            json!({ "patientId": bill.patient_id, "chargeItemId": charge, "amountCents": cents })
        };
        let parts = json!([part(&visits[0], 300), part(&visits[1], 400)]);
        let payment = paid_towards(&bill, Uuid::nil(), 700, &json!({ "allocations": parts }));
        let answer = biller.post(path::PAYMENTS, &payment).await;
        assert_eq!((answer.status, says().await), (201, 30_300), "{answer}");
        let payment = answer.json::<PaymentAnswer>().unwrap().id;

        is_gone(&demo, visits[0].encounter_id, how).await;
        let back = json!({ "settles": true });
        let answer = biller.post(&path::refund_payment(payment), &back).await;
        assert_eq!(
            (answer.status, says().await),
            (200, 30_700),
            "{how}: {answer}"
        );
        assert_eq!(lines(&biller, bill.id).await, visits[1..], "{how}");
    }
}

/// Somebody at the desk of one site gives back what was paid for a visit at another. Nobody shows them that visit, and
/// the patient owes the money for it again all the same.
#[tokio::test]
async fn a_statement_moves_with_a_payment_for_a_visit_that_is_out_of_sight() {
    let demo = clinic_day().await;
    let elsewhere = json!({ "facilityId": demo.id_of::<Facility>("code", "RIV").await.unwrap() });
    let of_the_visit = |bill: &Statement, visit: Uuid| {
        Filter::default()
            .is("patientId", bill.patient_id)
            .is("encounterId", visit)
    };
    let (by_charge, charge) = twenty_five_dollars(&demo).await;
    let by_claim = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &by_claim).await.id;
    for (bill, towards) in [
        (by_charge, json!({ "chargeItemId": charge })),
        (by_claim, json!({ "claimId": claim })),
    ] {
        let visit = line(&demo, &bill).await.encounter_id;
        let charges = of_the_visit(&bill, visit);
        alter::<ChargeItem>(&demo, &charges, elsewhere.clone()).await;
        let near = biller_at(&demo, "CEDAR").await;
        assert_eq!(lines(&near, bill.id).await, []);
        let says = async || row::<Statement>(&demo, bill.id).await.balance_cents;

        let part = json!({ "patientId": bill.patient_id, "amountCents": 500 });
        let part = with(part, &towards);
        let payment = paid_towards(&bill, charge, 500, &json!({ "allocations": [part] }));
        let paid = near.post(path::PAYMENTS, &payment).await;
        assert_eq!(paid.status, 201, "{paid}");
        assert_eq!(says().await, bill.balance_cents - 500, "{towards}");
        let paid = paid.json::<PaymentAnswer>().unwrap().id;
        let back = json!({ "settles": true });
        let back = near.post(&path::refund_payment(paid), &back).await;
        assert_eq!(back.status, 200, "{back}");
        assert_eq!(says().await, bill.balance_cents, "{towards}");
    }
}

/// Nobody asks for the money any more, so what the statement said last is what was given up.
#[tokio::test]
async fn a_statement_that_was_given_up_stays_as_it_was_written_down() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "status": "WRITTEN_OFF" })).await;
    let payment = paid_towards(&bill, charge, 500, &json!({}));
    let answer = demo
        .signed_in_as("biller")
        .post(path::PAYMENTS, &payment)
        .await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(row::<Statement>(&demo, bill.id).await.balance_cents, 2_500);
}

#[tokio::test]
async fn two_people_who_take_a_payment_at_the_same_moment_are_both_on_the_statement() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let (one, other) = (demo.signed_in_as("biller"), demo.signed_in_as("biller"));
    let pays = |cents| paid_towards(&bill, charge, cents, &json!({}));
    let (first, second) = (pays(300), pays(400));
    let (first, second) = tokio::join!(
        one.post(path::PAYMENTS, &first),
        other.post(path::PAYMENTS, &second)
    );
    assert_eq!([first.status, second.status], [201; 2], "{first}\n{second}");
    let bill: Statement = row(&demo, bill.id).await;
    assert_eq!(bill.balance_cents, 1_800);
}

#[tokio::test]
async fn a_payment_that_is_sent_twice_is_recorded_once() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let (one, other) = (demo.signed_in_as("biller"), demo.signed_in_as("biller"));
    let payment = paid_towards(&bill, charge, 500, &json!({}));
    let (first, second) = tokio::join!(
        one.post(path::PAYMENTS, &payment),
        other.post(path::PAYMENTS, &payment)
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409], "{first}\n{second}");
    let later = one.post(path::PAYMENTS, &payment).await;
    assert_eq!(later.status, 409, "{later}");
    let bill_now = line(&demo, &bill).await;
    assert_eq!(bill_now.outstanding_cents, 2_000);
    let bill: Statement = row(&demo, bill.id).await;
    assert_eq!(bill.balance_cents, 2_000);
}
