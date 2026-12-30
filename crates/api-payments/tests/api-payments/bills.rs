//! What happens to a bill in the tests: it is made and corrected, somebody pays it, and what it asked for changes.

use std::time::Duration;

use openrunic_api_core::{PaymentAnswer, testing::Demo};
use openrunic_api_payments::{path, statements::StatementAnswer};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{ChargeItem, Claim, ClaimLine, Remittance, Statement},
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use crate::support::{
    Step, alter, becomes, charges_of, line, lines, paid_towards, row, twenty_five_dollars, with,
};

/// What a bill says.
pub async fn says(demo: &Demo, bill: Uuid) -> i32 {
    row::<Statement>(demo, bill).await.balance_cents
}

/// What a bill says, and what its lines come to.
pub async fn figures(demo: &Demo, bill: &Statement) -> (i32, i64) {
    let lines = lines(&demo.signed_in_as("biller"), bill.id).await;
    let open = lines.iter().map(|line| line.outstanding_cents).sum();
    (says(demo, bill.id).await, open)
}

/// Somebody corrects what a bill asks for, or the days it is about.
pub async fn is_corrected(demo: &Demo, bill: &Statement, change: Value) {
    let address = path::statement(bill.id);
    let answer = demo.signed_in_as("biller").patch(&address, &change).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Lets a bill say what it asks for, as one does that was made here. Its balance is the same as before, but whoever says that
/// again says nothing new, so it has another one in between.
pub async fn is_from_now(demo: &Demo, bill: &Statement) {
    for balance in [bill.balance_cents + 1, bill.balance_cents] {
        is_corrected(demo, bill, json!({ "balanceCents": balance })).await;
    }
}

/// Another bill about the same days, made here.
pub async fn another(demo: &Demo, like: &Statement, balance: i32, except: Value) -> Statement {
    let bill = json!({
        "patientId": like.patient_id, "balanceCents": balance, "status": "SENT",
        "periodStart": like.period_start, "periodEnd": like.period_end,
    });
    let mut bill = with(bill, &except);
    // Whoever has nothing to say about something leaves it out.
    let said = bill.as_object_mut().unwrap();
    said.retain(|_, value| !value.is_null());
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(path::STATEMENTS, &bill).await;
    assert_eq!(answer.status, 201, "{answer}");
    let bill = answer.json::<StatementAnswer>().unwrap().id;
    row(demo, bill).await
}

/// Another bill, as an earlier release has made it just now. Nothing else happens in the same thousandth of a second, because
/// nobody could tell then what came first.
pub async fn made_before(demo: &Demo, like: &Statement, except: Value) -> Statement {
    let a_moment = Duration::from_millis(2);
    sleep(a_moment).await;
    let now = Instant::now();
    let own = json!({ "id": Uuid::now_v7(), "createdAt": now, "generatedAt": now });
    let bill = with(json!(like), &with(own, &except));
    let bill = demo.insert(&bill).await.unwrap();
    sleep(a_moment).await;
    bill
}

/// Makes a bill of a draft.
pub async fn is_generated(demo: &Demo, draft: Uuid, said: Value) {
    let address = path::generate_statement(draft);
    let answer = demo.signed_in_as("biller").post(&address, &said).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Sends a reminder about a bill by mail, which says this besides.
pub async fn is_reminded(demo: &Demo, bill: &Statement, said: Value) {
    let by_mail = with(said, &json!({ "deliveredVia": "PRINT" }));
    let address = path::send_notice(bill.id);
    let answer = demo.signed_in_as("biller").post(&address, &by_mail).await;
    assert_eq!(answer.status, 200, "{answer}");
}

pub const CHARGE: &str = "chargeItemId";
pub const CLAIM: &str = "claimId";

/// Pays so much for each of these charges or claims, as the desk does.
pub async fn pays(demo: &Demo, bill: &Statement, what: &str, parts: &[(Uuid, i32)]) -> Uuid {
    let amount = parts.iter().map(|(_, cents)| cents).sum();
    let parts = parts
        .iter()
        .map(|(id, cents)| json!({ "patientId": bill.patient_id, what: id, "amountCents": cents }));
    let parts = json!({ "allocations": parts.collect::<Vec<_>>() });
    is_recorded(demo, &paid_towards(bill, Uuid::nil(), amount, &parts)).await
}

pub async fn is_recorded(demo: &Demo, payment: &Value) -> Uuid {
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(path::PAYMENTS, payment).await;
    assert_eq!(answer.status, 201, "{answer}");
    answer.json::<PaymentAnswer>().unwrap().id
}

/// Pays as with an earlier release: no bill hears of it.
pub async fn pays_apart(demo: &Demo, bill: &Statement, what: &str, id: Uuid, cents: i32) -> Uuid {
    let part = json!({ "patientId": bill.patient_id, what: id, "amountCents": cents });
    let apart = json!({ "settles": false, "allocations": [part] });
    is_recorded(demo, &paid_towards(bill, id, cents, &apart)).await
}

/// An insurer pays so much for a charge or a claim.
pub async fn insurer_pays(demo: &Demo, bill: &Statement, what: &str, id: Uuid, cents: i32) -> Uuid {
    let advice = demo.rows::<Remittance>(&Filter::default()).await.unwrap();
    let part = json!([{ "patientId": bill.patient_id, what: id, "amountCents": cents }]);
    let from_it = json!({
        "source": "PAYER_ERA", "remittanceId": advice[0].id, "allocations": part,
    });
    is_recorded(demo, &paid_towards(bill, Uuid::nil(), cents, &from_it)).await
}

/// The practice asks for so much less for a charge or a claim.
pub async fn is_given_up(demo: &Demo, bill: &Statement, what: &str, id: Uuid, cents: i32) -> Uuid {
    let part = json!([{
        "patientId": bill.patient_id, what: id, "amountCents": cents, "adjustmentGroupCode": "CO",
    }]);
    let adjustment = json!({ "source": "ADJUSTMENT", "allocations": part });
    is_recorded(demo, &paid_towards(bill, Uuid::nil(), cents, &adjustment)).await
}

/// Gives a payment back, as the receipt does.
pub async fn gets_back(demo: &Demo, payment: Uuid, how: Step) {
    let settles = json!({ "settles": true });
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(&how(payment), &settles).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Another visit like this one, with nothing on it yet.
pub async fn another_visit(demo: &Demo, like: Uuid) -> Uuid {
    let visit = json!(row::<Encounter>(demo, like).await);
    let own = json!({ "id": Uuid::now_v7(), "appointmentId": null });
    let visit: Encounter = demo.insert(&with(visit, &own)).await.unwrap();
    visit.id
}

/// Another charge like this one. It comes in now and costs so much.
pub async fn charged_late(demo: &Demo, like: Uuid, cents: i32) -> Uuid {
    let now = Instant::now();
    let late = json!({
        "id": Uuid::now_v7(), "createdAt": now, "updatedAt": now, "status": "OPEN",
        "totalPriceCents": cents,
    });
    let late = with(json!(row::<ChargeItem>(demo, like).await), &late);
    demo.insert::<ChargeItem>(&late).await.unwrap().id
}

/// Another service on the same visit, which this says about it. It comes in now and costs so much.
pub async fn also_done(demo: &Demo, like: Uuid, cents: i32, service: Value) -> Uuid {
    let late = charged_late(demo, like, cents).await;
    is_changed(demo, late, service).await;
    late
}

/// Changes one charge behind the back of the API.
pub async fn is_changed(demo: &Demo, charge: Uuid, change: Value) {
    alter::<ChargeItem>(demo, &Filter::default().is("id", charge), change).await;
}

/// Takes a charge off the visit, as somebody does on the fee sheet.
pub async fn is_voided(demo: &Demo, charge: Uuid) {
    let address = openrunic_api_claims::path::void_charge(charge);
    let why = json!({ "voidReason": "Entered by mistake." });
    let answer = demo.signed_in_as("biller").post(&address, &why).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Takes that back on the fee sheet. It is the same charge as before.
pub async fn is_restored(demo: &Demo, charge: Uuid) {
    let address = openrunic_api_claims::path::restore_charge(charge);
    let answer = demo.signed_in_as("biller").post(&address, &json!({})).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Corrects the price of a charge in its place.
pub async fn has_price(demo: &Demo, charge: Uuid, cents: i32) {
    let address = openrunic_api_claims::path::charge(charge);
    is_edited(demo, &address, json!({ "totalPriceCents": cents })).await;
}

/// Corrects a word in a charge, a visit or a payment. Nothing says less about when it was voided than that.
pub async fn is_reworded(demo: &Demo, address: &str, field: &str) {
    is_edited(demo, address, json!({ field: "Said in other words" })).await;
}

async fn is_edited(demo: &Demo, address: &str, change: Value) {
    // The visits are with the clinicians, and everything about money is with the billers.
    let whose = if address.contains("/encounters/") {
        "clinician"
    } else {
        "biller"
    };
    let answer = demo.signed_in_as(whose).patch(address, &change).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// A visit on this day with a service for each of these prices, and nothing else. It comes with what a bill about that day
/// alone looks like, which nobody has made yet.
pub async fn a_day_with<const N: usize>(
    demo: &Demo,
    day: &str,
    prices: [i32; N],
) -> (Statement, [Uuid; N]) {
    let (like, charge) = twenty_five_dollars(demo).await;
    let theirs: ChargeItem = row(demo, charge).await;
    let visit = another_visit(demo, theirs.encounter_id).await;
    let mut charges = [Uuid::nil(); N];
    for (one, cents) in charges.iter_mut().zip(prices) {
        *one = charged_late(demo, charge, cents).await;
        is_changed(
            demo,
            *one,
            json!({ "encounterId": visit, "serviceDate": day }),
        )
        .await;
    }
    let of_that_day = json!({ "periodStart": day, "periodEnd": day });
    let about = serde_json::from_value(with(json!(like), &of_that_day)).unwrap();
    (about, charges)
}

/// The two charges that are open on the only visit of a bill.
pub async fn both_charges(demo: &Demo, bill: &Statement) -> [Uuid; 2] {
    let open = line(demo, bill).await.open;
    [0, 1].map(|place| open[place].charge_item_id.unwrap())
}

/// The charge that is open on each of the two visits of a bill.
pub async fn one_of_each(demo: &Demo, bill: &Statement) -> [Uuid; 2] {
    let visits = lines(&demo.signed_in_as("biller"), bill.id).await;
    [0, 1].map(|place| visits[place].open[0].charge_item_id.unwrap())
}

/// Puts charges of a visit on a claim about which an insurer has still to decide.
pub async fn is_claimed(demo: &Demo, charges: &[Uuid]) -> Uuid {
    let first: ChargeItem = row(demo, charges[0]).await;
    let like = demo.rows::<ClaimLine>(&Filter::default()).await.unwrap();
    let claim: Claim = row(demo, like[0].claim_id).await;
    let own = json!({
        "id": Uuid::now_v7(), "patientId": first.patient_id, "encounterId": first.encounter_id,
        "status": "SUBMITTED", "priorClaimId": null, "secondaryOfId": null, "totalPaidCents": 0,
        "totalAdjustedCents": 0, "patientResponsibilityCents": 0, "createdAt": Instant::now(),
    });
    let claim: Claim = demo.insert(&with(json!(claim), &own)).await.unwrap();
    for (sequence, charge) in (1..).zip(charges) {
        let own = json!({
            "id": Uuid::now_v7(), "claimId": claim.id, "chargeItemId": charge,
            "sequence": sequence,
        });
        let line = with(json!(like[0]), &own);
        demo.insert::<ClaimLine>(&line).await.unwrap();
    }
    claim.id
}

/// An insurer has decided that so much of a claim is for the patient.
pub async fn is_decided(demo: &Demo, claim: Uuid, cents: i32) {
    let decided = json!({ "status": "PAID", "patientResponsibilityCents": cents });
    becomes(demo, claim, decided).await;
}

/// What makes a visit one that nobody owes anything for.
pub async fn is_gone(demo: &Demo, visit: Uuid, how: &str) {
    if how == "VOIDED" {
        for charge in charges_of(demo, visit).await {
            is_voided(demo, charge.id).await;
        }
        return;
    }
    if how == "CANCELLED" {
        // One that is over already can only turn out to be a mistake.
        let this = Filter::default().is("id", visit);
        alter::<Encounter>(demo, &this, json!({ "status": "IN_PROGRESS" })).await;
    }
    let address = openrunic_api_clinical::path::encounter(visit);
    is_edited(demo, &address, json!({ "status": how })).await;
}

pub const GONE: [&str; 3] = ["CANCELLED", "ENTERED_IN_ERROR", "VOIDED"];
