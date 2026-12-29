//! What a statement says after a payment: what is left of what it asked for, whatever has happened since.
//!
//! The statements of the demo practice are like those of an earlier release: they do not say what they asked for. One whose
//! balance somebody has said through the API does.

use std::time::Duration;

use jiff::SignedDuration;
use openrunic_api_core::{PaymentAnswer, testing::Demo};
use openrunic_api_payments::{lines::StatementLineAnswer, path, statements::StatementAnswer};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{
            ChargeItem, Claim, ClaimLine, ClaimStatusHistory, Payment, Statement, StatementStatus,
        },
        practice::Facility,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Step, alter, becomes, biller_at, charges_of, claim_of, claimed_again, clinic_day, days_ago,
    entries, line, lines, owed, paid_towards, row, statement, stranger, twenty_five_dollars, with,
};

/// What a bill says.
async fn says(demo: &Demo, bill: Uuid) -> i32 {
    row::<Statement>(demo, bill).await.balance_cents
}

/// What a bill says, and what its lines come to.
async fn figures(demo: &Demo, bill: &Statement) -> (i32, i64) {
    let lines = lines(&demo.signed_in_as("biller"), bill.id).await;
    let open = lines.iter().map(|line| line.outstanding_cents).sum();
    (says(demo, bill.id).await, open)
}

/// Somebody corrects what a bill asks for, or the days it is about.
async fn is_corrected(demo: &Demo, bill: &Statement, change: Value) {
    let address = path::statement(bill.id);
    let answer = demo.signed_in_as("biller").patch(&address, &change).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Lets a bill say what it asks for, as one does that was made here. Nothing else changes.
async fn is_from_now(demo: &Demo, bill: &Statement) {
    let same = json!({ "balanceCents": bill.balance_cents });
    is_corrected(demo, bill, same).await;
}

/// Another bill about the same days, made here.
async fn another(demo: &Demo, like: &Statement, balance: i32, except: Value) -> Statement {
    let bill = json!({
        "patientId": like.patient_id, "balanceCents": balance, "status": "SENT",
        "periodStart": like.period_start, "periodEnd": like.period_end,
    });
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(path::STATEMENTS, &with(bill, &except)).await;
    assert_eq!(answer.status, 201, "{answer}");
    let bill = answer.json::<StatementAnswer>().unwrap().id;
    row(demo, bill).await
}

/// Another bill, as an earlier release has made it just now.
async fn made_before(demo: &Demo, like: &Statement, except: Value) -> Statement {
    let now = Instant::now();
    let own = json!({ "id": Uuid::now_v7(), "createdAt": now, "generatedAt": now });
    let bill = with(json!(like), &with(own, &except));
    demo.insert(&bill).await.unwrap()
}

/// Makes a bill of a draft.
async fn is_generated(demo: &Demo, draft: Uuid, said: Value) {
    let address = path::generate_statement(draft);
    let answer = demo.signed_in_as("biller").post(&address, &said).await;
    assert_eq!(answer.status, 200, "{answer}");
}

const CHARGE: &str = "chargeItemId";
const CLAIM: &str = "claimId";

/// Pays so much for each of these charges or claims, as the desk does.
async fn pays(demo: &Demo, bill: &Statement, what: &str, parts: &[(Uuid, i32)]) -> Uuid {
    let amount = parts.iter().map(|(_, cents)| cents).sum();
    let parts = parts
        .iter()
        .map(|(id, cents)| json!({ "patientId": bill.patient_id, what: id, "amountCents": cents }));
    let parts = json!({ "allocations": parts.collect::<Vec<_>>() });
    is_recorded(demo, &paid_towards(bill, Uuid::nil(), amount, &parts)).await
}

async fn is_recorded(demo: &Demo, payment: &Value) -> Uuid {
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(path::PAYMENTS, payment).await;
    assert_eq!(answer.status, 201, "{answer}");
    answer.json::<PaymentAnswer>().unwrap().id
}

/// Pays as with an earlier release: no bill hears of it.
async fn pays_apart(demo: &Demo, bill: &Statement, what: &str, id: Uuid, cents: i32) -> Uuid {
    let part = json!({ "patientId": bill.patient_id, what: id, "amountCents": cents });
    let apart = json!({ "settles": false, "allocations": [part] });
    is_recorded(demo, &paid_towards(bill, id, cents, &apart)).await
}

/// The practice asks for so much less for a charge.
async fn is_given_up(demo: &Demo, bill: &Statement, charge: Uuid, cents: i32) -> Uuid {
    let part = json!([{
        "patientId": bill.patient_id, "chargeItemId": charge, "amountCents": cents,
        "adjustmentGroupCode": "CO",
    }]);
    let adjustment = json!({ "source": "ADJUSTMENT", "allocations": part });
    is_recorded(demo, &paid_towards(bill, charge, cents, &adjustment)).await
}

/// Gives a payment back, as the receipt does.
async fn gets_back(demo: &Demo, payment: Uuid, how: Step) {
    let settles = json!({ "settles": true });
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(&how(payment), &settles).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// Another charge like this one. It comes in now and costs so much.
async fn charged_late(demo: &Demo, like: Uuid, cents: i32) -> Uuid {
    let now = Instant::now();
    let late = json!({
        "id": Uuid::now_v7(), "createdAt": now, "updatedAt": now, "status": "OPEN",
        "totalPriceCents": cents,
    });
    let late = with(json!(row::<ChargeItem>(demo, like).await), &late);
    demo.insert::<ChargeItem>(&late).await.unwrap().id
}

/// Takes a charge off the visit, as somebody does on the fee sheet.
async fn is_voided(demo: &Demo, charge: Uuid) {
    let charge = Filter::default().is("id", charge);
    alter::<ChargeItem>(demo, &charge, json!({ "status": "VOIDED" })).await;
}

/// Corrects the price of a charge: in its place, or by taking it off and entering another one, as on the fee sheet.
async fn has_price(demo: &Demo, charge: Uuid, cents: i32, is_replaced: bool) -> Uuid {
    if is_replaced {
        is_voided(demo, charge).await;
        charged_late(demo, charge, cents).await
    } else {
        let this = Filter::default().is("id", charge);
        alter::<ChargeItem>(demo, &this, json!({ "totalPriceCents": cents })).await;
        charge
    }
}

/// The two charges that are open on the only visit of a bill.
async fn both_charges(demo: &Demo, bill: &Statement) -> [Uuid; 2] {
    let open = line(demo, bill).await.open;
    [0, 1].map(|place| open[place].charge_item_id.unwrap())
}

/// Puts charges of a visit on a claim about which an insurer has still to decide.
async fn is_claimed(demo: &Demo, charges: &[Uuid]) -> Uuid {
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
async fn is_decided(demo: &Demo, claim: Uuid, cents: i32) {
    let decided = json!({ "status": "PAID", "patientResponsibilityCents": cents });
    becomes(demo, claim, decided).await;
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

#[tokio::test]
async fn a_statement_moves_with_a_payment_when_that_is_said() {
    for is_older in [true, false] {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        if !is_older {
            is_from_now(&demo, &bill).await;
        }
        let biller = demo.signed_in_as("biller");
        let record = async |except: Value| {
            let payment = paid_towards(&bill, charge, 500, &except);
            let answer = biller.post(path::PAYMENTS, &payment).await;
            assert_eq!(answer.status, 201, "{answer}");
            answer.json::<PaymentAnswer>().unwrap().id
        };
        let becomes = async |address: String, said: Value| {
            let answer = biller.post(&address, &said).await;
            assert_eq!(answer.status, 200, "{answer}");
        };
        let settles = || json!({ "settles": true });

        let apart = record(json!({ "settles": false })).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_000));
        // One that has still to come settles nothing yet.
        let pending = record(json!({ "status": "PENDING" })).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_000));
        // The first that settles takes the other one off as well, because that is what is left by then.
        let first = record(json!({})).await;
        assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
        becomes(path::post_payment(pending), settles()).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 1_000));

        becomes(path::void_payment(pending), settles()).await;
        assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
        becomes(path::refund_payment(first), settles()).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
        becomes(path::void_payment(apart), settles()).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));

        // Whoever does not say it leaves the balance as it is.
        let last = record(json!({})).await;
        becomes(path::void_payment(last), json!({})).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_500));
    }
}

/// What a bill said besides its visits is no part of any of them: an older debt, something that the patient was let off, or
/// money of theirs that the practice still has. The visit comes to 25 dollars every time.
#[tokio::test]
async fn whatever_else_a_bill_asks_for_stays_on_it() {
    for (told, some, all, too_much) in [
        (2_500, 1_500, 0, -100),
        (3_000, 2_000, 500, 400),
        // Who was let off five dollars and pays them nevertheless has paid nothing too much.
        (2_000, 1_000, 0, -100),
        (0, 0, 0, -100),
        (-500, -1_500, -3_000, -3_100),
    ] {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        is_corrected(&demo, &bill, json!({ "balanceCents": told })).await;
        let mut payments = Vec::new();
        for (cents, left) in [(1_000, some), (1_500, all), (100, too_much)] {
            payments.push(pays(&demo, &bill, CHARGE, &[(charge, cents)]).await);
            assert_eq!(says(&demo, bill.id).await, left, "{told}: {cents}");
        }
        for left in [all, some, told] {
            let payment = payments.pop().unwrap();
            gets_back(&demo, payment, path::refund_payment).await;
            assert_eq!(says(&demo, bill.id).await, left, "{told}: given back");
        }
    }
}

/// No release before 0.6.0 took a payment off a balance, and other programs may not. The patient would be asked for more
/// than they ever owed if giving such a payment back raised it. A statement that was made afterwards is about what was left.
#[tokio::test]
async fn a_payment_that_was_never_taken_off_raises_only_what_was_made_after_it() {
    let demo = clinic_day().await;
    let (before, charge) = twenty_five_dollars(&demo).await;
    let biller = demo.signed_in_as("biller");
    let from_before = async |except: Value| {
        let own = json!({ "id": Uuid::now_v7(), "createdAt": Instant::now() });
        let another = with(json!(before), &with(own, &except));
        demo.insert::<Statement>(&another).await.unwrap().id
    };
    let draft = from_before(json!({ "status": "DRAFT" })).await;
    // It was said while the money was still to come, and not when it came.
    let payment = json!({ "status": "PENDING" });
    let payment = paid_towards(&before, charge, 500, &payment);
    let payment = biller.post(path::PAYMENTS, &payment).await;
    let payment = payment.json::<PaymentAnswer>().unwrap();
    let meanwhile = from_before(json!({})).await;
    let posted = biller
        .post(&path::post_payment(payment.id), &json!({}))
        .await;
    assert_eq!(posted.status, 200, "{posted}");
    let posted: PaymentAnswer = posted.json().unwrap();

    let later = Instant::from(*posted.posted_at.unwrap() + SignedDuration::from_mins(1));
    let after = from_before(json!({ "createdAt": later, "balanceCents": 2_000 })).await;
    is_generated(&demo, draft, json!({ "balanceCents": 2_000 })).await;
    gets_back(&demo, payment.id, path::void_payment).await;
    for bill in [before.id, meanwhile, after, draft] {
        assert_eq!(says(&demo, bill).await, 2_500);
    }
}

/// A draft is made at the beginning of the month, and somebody pays before it is sent. Whoever generates it then need not
/// work out again what is left.
#[tokio::test]
async fn a_draft_moves_with_a_payment_as_well() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let draft = json!({ "status": "DRAFT" });
    let draft = another(&demo, &bill, 2_500, draft).await;
    let paid = pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
    is_generated(&demo, draft.id, json!({})).await;
    assert_eq!(figures(&demo, &draft).await, (1_500, 1_500));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &draft).await, (2_500, 2_500));

    // Nothing is owed when the next one is drafted, and then the money is given back.
    let paid = pays(&demo, &bill, CHARGE, &[(charge, 2_500)]).await;
    let draft = json!({ "status": "DRAFT" });
    let draft = another(&demo, &bill, 0, draft).await;
    gets_back(&demo, paid, path::void_payment).await;
    is_generated(&demo, draft.id, json!({})).await;
    assert_eq!(figures(&demo, &draft).await, (2_500, 2_500));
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
    let recorded = async || {
        let paid = Filter::default().is("patientId", bill.patient_id);
        demo.rows::<Payment>(&paid).await.unwrap().len()
    };
    let before = recorded().await;
    let answer = pays(json!({ "currency": "EUR" })).await;
    assert_eq!(answer.status, 409, "{answer}");
    let expected = "A payment in EUR cannot settle a statement in USD.";
    assert_eq!(answer.problem().unwrap().detail, expected);
    assert_eq!(says(&demo, bill.id).await, 2_500);
    assert_eq!(recorded().await, before);

    // Whoever does not ask for the balance to move can record it.
    let answer = pays(json!({ "currency": "EUR", "settles": false })).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(says(&demo, bill.id).await, 2_500);
    // Whichever way the three letters are written, they are the same money.
    let answer = pays(json!({ "currency": "usd" })).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(says(&demo, bill.id).await, 2_000);

    // Euros for a visit that the statement is not about have nothing to do with it.
    let today = json!({ "periodStart": Instant::now().day(), "periodEnd": Instant::now().day() });
    is_corrected(&demo, &bill, today).await;
    let answer = pays(json!({ "currency": "EUR" })).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(says(&demo, bill.id).await, 2_000);
}

/// Of the 45 dollars that the visit costs 20 were paid. A bill in euros asks for all of it, because nobody has paid any euros.
#[tokio::test]
async fn a_bill_in_another_currency_goes_by_what_was_paid_in_that_one() {
    let demo = clinic_day().await;
    let (dollars, charge) = twenty_five_dollars(&demo).await;
    let this = Filter::default().is("id", dollars.id);
    alter::<Statement>(&demo, &this, json!({ "status": "WRITTEN_OFF" })).await;
    let bill = another(&demo, &dollars, 4_500, json!({ "currency": "EUR" })).await;
    let euros = paid_towards(&bill, charge, 500, &json!({ "currency": "EUR" }));
    let paid = is_recorded(&demo, &euros).await;
    assert_eq!(figures(&demo, &bill).await, (4_000, 4_000));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (4_500, 4_500));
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
        let both = async || (says(&demo, bill.id).await, says(&demo, next.id).await);
        assert_eq!(both().await, (before, 2_500));
        gets_back(&demo, payment, path::void_payment).await;
        assert_eq!(both().await, (after, 2_500));
    }
}

/// The bill has asked for that visit, so whatever is paid for it makes the bill smaller. Nobody owes the money any more, so
/// the patient is not asked for it again when they get it back.
#[tokio::test]
async fn money_for_a_visit_that_is_gone_is_not_asked_for_twice() {
    for how in GONE {
        for take_back in [path::refund_payment as Step, path::void_payment] {
            let demo = clinic_day().await;
            let (bill, charge) = twenty_five_dollars(&demo).await;
            // As long as it is owed the bill goes down and up again.
            let first = pays(&demo, &bill, CHARGE, &[(charge, 700)]).await;
            assert_eq!(figures(&demo, &bill).await, (1_800, 1_800));
            gets_back(&demo, first, take_back).await;
            assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));

            let first = pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
            is_gone(&demo, line(&demo, &bill).await.encounter_id, how).await;
            assert_eq!(figures(&demo, &bill).await, (1_500, 0), "{how}");
            // They still have the letter that asks for the rest, and pay it.
            let second = pays(&demo, &bill, CHARGE, &[(charge, 1_500)]).await;
            assert_eq!(figures(&demo, &bill).await, (0, 0), "{how}");
            for payment in [first, second] {
                gets_back(&demo, payment, take_back).await;
                assert_eq!(figures(&demo, &bill).await, (0, 0), "{how}");
            }
        }
    }
}

/// A bill that was made after the visit was cancelled never asked for it. One from before did, and an earlier release has not
/// written down what a bill asked for. So that one stays what the patient was told until somebody corrects it.
#[tokio::test]
async fn a_visit_that_was_gone_before_does_not_move_a_bill() {
    for how in GONE {
        let demo = clinic_day().await;
        let (older, charge) = twenty_five_dollars(&demo).await;
        let everything = json!({ "periodEnd": Instant::now().day() });
        let drafted = statement(&demo, older.patient_id, everything.clone())
            .await
            .id;
        let told = another(&demo, &older, 2_500, json!({})).await.id;
        is_gone(&demo, line(&demo, &older).await.encounter_id, how).await;
        is_generated(&demo, drafted, json!({})).await;
        // One from another program keeps the day it had there.
        let brought = json!({ "status": "SENT", "generatedAt": days_ago(30) });
        let brought = with(everything.clone(), &brought);
        let brought = statement(&demo, older.patient_id, brought).await.id;
        let never_told = another(&demo, &older, 2_500, everything).await.id;
        let all = async || {
            let mut balances = Vec::new();
            for bill in [older.id, drafted, brought, never_told, told] {
                balances.push(says(&demo, bill).await);
            }
            balances
        };

        let left = [2_500, 2_500, 2_500, 2_500, 0];
        let paid = pays(&demo, &older, CHARGE, &[(charge, 1_000)]).await;
        assert_eq!(all().await, left, "{how}");
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(all().await, left, "{how}");
    }
}

/// What was cancelled or voided when a bill was made is not on it, also when somebody writes something about it afterwards.
/// Money that is taken and given back for the rest leaves the bill with what the rest comes to.
#[tokio::test]
async fn whoever_edits_what_was_gone_already_puts_nothing_on_a_bill() {
    for is_older in [true, false] {
        let demo = clinic_day().await;
        let like = owed(&demo, 31_000).await;
        let biller = demo.signed_in_as("biller");
        let [first, second] = lines(&biller, like.id).await.try_into().unwrap();
        let part = |line: &StatementLineAnswer| line.open[0].charge_item_id.unwrap();
        let (gone, stays) = (part(&first), part(&second));
        let extra = charged_late(&demo, stays, 700).await;
        is_voided(&demo, extra).await;
        is_gone(&demo, first.encounter_id, "CANCELLED").await;

        let bill = if is_older {
            made_before(&demo, &like, json!({ "balanceCents": 9_600 })).await
        } else {
            another(&demo, &like, 9_600, json!({})).await
        };
        let visit = Filter::default().is("id", first.encounter_id);
        let why = json!({ "reasonText": "Called to say that they cannot come." });
        alter::<Encounter>(&demo, &visit, why).await;
        for charge in [gone, extra] {
            let charge = Filter::default().is("id", charge);
            let why = json!({ "voidReason": "Entered twice." });
            alter::<ChargeItem>(&demo, &charge, why).await;
        }

        let paid = pays(&demo, &bill, CHARGE, &[(stays, 9_600)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (9_600, 9_600));
        // Money for the visit that nobody asked for has nothing to do with the bill.
        let paid = pays(&demo, &bill, CHARGE, &[(gone, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (9_600, 9_600));
        gets_back(&demo, paid, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (9_600, 9_600));
    }
}

/// The practice voids one of two charges and gives its price up on the bill as well. The other one is left on both.
#[tokio::test]
async fn a_bill_still_asks_for_a_charge_that_was_voided_since() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let other = charged_late(&demo, charge, 600).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 3_100 })).await;
    is_voided(&demo, other).await;
    assert_eq!(figures(&demo, &bill).await, (3_100, 2_500));

    let part = json!([{
        "patientId": bill.patient_id, "chargeItemId": other, "amountCents": 600,
        "adjustmentGroupCode": "CO",
    }]);
    let given_up = json!({ "source": "ADJUSTMENT", "allocations": part });
    let given_up = paid_towards(&bill, other, 600, &given_up);
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(path::PAYMENTS, &given_up).await;
    assert_eq!(answer.status, 201, "{answer}");
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
    // What the patient pays for it pays for the rest of the visit, and that is owed again when they get it back.
    let paid = pays(&demo, &bill, CHARGE, &[(other, 600)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_900, 1_900));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
}

/// The practice has let the patient off a part of a price, or all of it, and the bill says what is left. When that was a
/// mistake and is taken back, the bill asks for the price again, as it does for money that is given back.
#[tokio::test]
async fn a_bill_asks_again_for_what_was_given_up_by_mistake() {
    // They have paid 20 dollars of the 45 that it costs.
    for (is_older, given_up) in [(true, 600), (true, 4_500), (false, 600), (false, 4_500)] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let adjustment = is_given_up(&demo, &like, charge, given_up).await;
        let left = 2_500 - given_up;
        let bill = if is_older {
            made_before(&demo, &like, json!({ "balanceCents": left })).await
        } else {
            another(&demo, &like, left, json!({})).await
        };
        assert_eq!(figures(&demo, &bill).await, (left, left.into()));
        gets_back(&demo, adjustment, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500), "{given_up}");
        pays(&demo, &bill, CHARGE, &[(charge, 2_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0), "{given_up}");
    }
}

/// A bill has asked for a visit, and the visit is cancelled. Whatever part of it the money is for, the bill does not go on
/// asking for the visit.
#[tokio::test]
async fn money_for_any_part_of_a_visit_that_is_gone_is_money_for_the_visit() {
    // A charge that was voided before anybody was asked for it.
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [_, voided] = both_charges(&demo, &bill).await;
    is_voided(&demo, voided).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 5_300 })).await;
    is_gone(&demo, line(&demo, &bill).await.encounter_id, "CANCELLED").await;
    pays(&demo, &bill, CHARGE, &[(voided, 700)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));

    // A line of the claim, and the claim that has taken its place.
    for is_replaced in [false, true] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 3_800).await;
        is_from_now(&demo, &bill).await;
        let claim = claim_of(&demo, &bill).await;
        let (what, id) = if is_replaced {
            let next = json!({ "priorClaimId": claim.id });
            (CLAIM, claimed_again(&demo, &claim, next).await)
        } else {
            let lines = Filter::default().is("claimId", claim.id);
            let lines = demo.rows::<ClaimLine>(&lines).await.unwrap();
            ("claimLineId", lines[0].id)
        };
        is_gone(&demo, claim.encounter_id, "CANCELLED").await;
        pays(&demo, &bill, what, &[(id, 700)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0), "{what}");
    }
}

/// Two services were paid, or only one of them, and then the practice takes that one off the bill. When everything was given
/// back the patient owes the other one and no more, whichever payment came first.
#[tokio::test]
async fn money_for_a_charge_that_is_gone_is_not_asked_for_twice() {
    for take_back in [path::refund_payment as Step, path::void_payment] {
        for (paid, after_each) in [
            (vec![[5_300, 2_200]], vec![5_300]),
            (vec![[0, 2_200], [5_300, 0]], vec![0, 5_300]),
            // What is left of the money has paid for the service that stays.
            (vec![[5_300, 0], [0, 2_200]], vec![3_100, 5_300]),
            (vec![[0, 2_200]], vec![5_300]),
        ] {
            let demo = clinic_day().await;
            let bill = owed(&demo, 7_500).await;
            let [stays, goes] = both_charges(&demo, &bill).await;
            let mut payments = Vec::new();
            for [one, other] in paid {
                let parts = [(stays, one), (goes, other)].into_iter();
                let parts: Vec<_> = parts.filter(|(_, cents)| *cents > 0).collect();
                payments.push(pays(&demo, &bill, CHARGE, &parts).await);
            }
            let (before, open) = figures(&demo, &bill).await;
            assert_eq!(i64::from(before), open);
            is_voided(&demo, goes).await;
            // It has paid for the rest of the visit by now, and the bill stays what the patient was told.
            assert_eq!(figures(&demo, &bill).await, (before, open - 2_200));

            for (payment, balance) in payments.into_iter().zip(after_each) {
                gets_back(&demo, payment, take_back).await;
                assert_eq!(figures(&demo, &bill).await, (balance, balance.into()));
            }
            pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
            assert_eq!(figures(&demo, &bill).await, (0, 0));
        }
    }
}

/// Nobody has paid for the service that was taken off, and the patient has the letter about both. The next payment leaves on
/// the bill what they owe. One from an earlier release goes on asking for it until somebody corrects that, because nothing
/// says any more what it asked for.
#[tokio::test]
async fn a_charge_that_is_gone_and_was_never_paid_leaves_a_bill_with_the_next_payment() {
    for (is_older, besides) in [(true, 2_200), (false, 0)] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        let [stays, goes] = both_charges(&demo, &bill).await;
        if is_older {
            // The 25 dollars that were paid since were never taken off it.
            let this = Filter::default().is("id", bill.id);
            alter::<Statement>(&demo, &this, json!({ "balanceCents": 10_000 })).await;
        } else {
            is_from_now(&demo, &bill).await;
        }
        is_voided(&demo, goes).await;
        let paid = pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
        assert_eq!(figures(&demo, &bill).await, (besides, 0));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (5_300 + besides, 5_300));

        // They pay for it because the letter says so. That has paid for the other one.
        let paid = pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
        assert_eq!(figures(&demo, &bill).await, (3_100 + besides, 3_100));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (5_300 + besides, 5_300));
    }
}

/// The patient has paid a price that was wrong. They get the money back, owe the right price then, and pay it.
#[tokio::test]
async fn after_a_corrected_price_a_bill_asks_for_the_right_one() {
    for is_replaced in [false, true] {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        let wrong = pays(&demo, &bill, CHARGE, &[(charge, 2_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));

        let charge = has_price(&demo, charge, 4_000, is_replaced).await;
        assert_eq!(figures(&demo, &bill).await, (0, -500));
        gets_back(&demo, wrong, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
        let paid = pays(&demo, &bill, CHARGE, &[(charge, 2_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        gets_back(&demo, paid, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
    }
}

/// A price was too low and is corrected. Whoever pays what the letter says has paid the letter, and what the correction adds
/// is open on the lines.
#[tokio::test]
async fn whoever_pays_what_a_bill_said_has_paid_it_whatever_it_costs_by_now() {
    for is_replaced in [false, true] {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        is_from_now(&demo, &bill).await;
        let charge = has_price(&demo, charge, 5_000, is_replaced).await;
        let paid = pays(&demo, &bill, CHARGE, &[(charge, 2_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 500));
        pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_500));
    }
}

/// One of two services was paid and is replaced by one that costs more. Whoever pays the difference as well has paid nothing
/// of the other one.
#[tokio::test]
async fn the_difference_to_a_new_price_pays_for_nothing_else_on_a_bill() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
    let new = has_price(&demo, goes, 3_000, true).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 6_100));
    let difference = pays(&demo, &bill, CHARGE, &[(new, 800)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
    pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
    gets_back(&demo, difference, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (0, 800));
}

/// A bill asked for two services, and a third one came in later. When one of the two costs less by now, the bill asks for that
/// much less. The third one does not take the place of what is not asked for any more.
#[tokio::test]
async fn what_costs_less_by_now_makes_no_room_for_what_came_in_later() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [open, other] = both_charges(&demo, &bill).await;
    charged_late(&demo, open, 1_000).await;

    let less = is_given_up(&demo, &bill, other, 1_200).await;
    assert_eq!(figures(&demo, &bill).await, (6_300, 7_300));
    // More can be taken off a price than there is of it. Nothing else costs less for that.
    let too_much = is_given_up(&demo, &bill, other, 1_800).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 6_300));
    for (adjustment, left) in [(too_much, (6_300, 7_300)), (less, (7_500, 8_500))] {
        gets_back(&demo, adjustment, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, left);
    }

    // It cost 78 dollars.
    has_price(&demo, open, 6_800, false).await;
    pays(&demo, &bill, CHARGE, &[(open, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (6_400, 7_400));
    has_price(&demo, open, 8_800, false).await;
    is_given_up(&demo, &bill, open, 500).await;
    assert_eq!(figures(&demo, &bill).await, (6_900, 8_900));
}

/// What was paid for a service that was gone before the bill had paid for the other one by then. It does not pay for
/// something that came in after the bill as well.
#[tokio::test]
async fn money_that_was_left_over_before_a_bill_pays_for_nothing_that_came_in_later() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
    is_voided(&demo, goes).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 3_100 })).await;
    charged_late(&demo, stays, 700).await;
    pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 3_700));
}

/// Two services were paid, and one of them is taken off the visit. What was paid for it has paid for the other one, and the
/// patient has the rest to come back. The bill says so like its lines.
#[tokio::test]
async fn a_bill_says_what_the_patient_has_to_come_back() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    pays(&demo, &bill, CHARGE, &[(stays, 4_300), (goes, 2_200)]).await;
    let last = pays(&demo, &bill, CHARGE, &[(stays, 1_000)]).await;
    is_voided(&demo, goes).await;
    assert_eq!(figures(&demo, &bill).await, (0, -2_200));
    gets_back(&demo, last, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (-1_200, -1_200));

    // It is the same with something that was never on the bill.
    let (bill, charge) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    let late = charged_late(&demo, charge, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(charge, 2_500), (late, 1_000)]).await;
    is_voided(&demo, late).await;
    assert_eq!(figures(&demo, &bill).await, (0, -1_000));
    pays(&demo, &bill, CHARGE, &[(charge, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (-1_100, -1_100));
}

/// A charge comes in late, when the patient has the bill already. It never asked for that one, so money for it leaves the
/// bill as it is, both when it is paid and when it is given back.
#[tokio::test]
async fn a_charge_that_was_added_since_is_not_on_a_bill() {
    for is_older in [true, false] {
        let demo = clinic_day().await;
        let (bill, told) = twenty_five_dollars(&demo).await;
        if !is_older {
            is_from_now(&demo, &bill).await;
        }
        let as_it_was: Statement = row(&demo, bill.id).await;
        let late = charged_late(&demo, told, 1_000).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 3_500));

        let paid = pays(&demo, &bill, CHARGE, &[(late, 400)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 3_100));
        // Nothing has happened to the bill, so nothing is written down about it either.
        assert_eq!(row::<Statement>(&demo, bill.id).await, as_it_was);
        let rest = pays(&demo, &bill, CHARGE, &[(told, 2_500), (late, 600)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        gets_back(&demo, rest, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 3_100));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 3_500));

        let paid = pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
        pays(&demo, &bill, CHARGE, &[(told, 2_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        gets_back(&demo, paid, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (0, 1_000));
    }
}

/// A visit comes in late as well, on a day that the bill is about.
#[tokio::test]
async fn a_visit_that_was_added_since_is_not_on_a_bill() {
    for is_older in [true, false] {
        let demo = clinic_day().await;
        let (bill, told) = twenty_five_dollars(&demo).await;
        if !is_older {
            is_from_now(&demo, &bill).await;
        }
        let visit = line(&demo, &bill).await.encounter_id;
        let visit = json!(row::<Encounter>(&demo, visit).await);
        let own = json!({ "id": Uuid::now_v7(), "appointmentId": null });
        let visit: Encounter = demo.insert(&with(visit, &own)).await.unwrap();
        let there = json!({ "encounterId": visit.id });
        let late = [1_000, 600];
        let [late, other] = [
            charged_late(&demo, told, late[0]).await,
            charged_late(&demo, told, late[1]).await,
        ];
        for id in [late, other] {
            alter::<ChargeItem>(&demo, &Filter::default().is("id", id), there.clone()).await;
        }
        assert_eq!(figures(&demo, &bill).await, (2_500, 4_100));
        // So euros for it have nothing to do with the bill either.
        let euros = paid_towards(&bill, late, 1_000, &json!({ "currency": "EUR" }));
        is_recorded(&demo, &euros).await;
        let paid = pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 3_100));
        // What was paid too much for that visit is not there for this one.
        is_voided(&demo, late).await;
        pays(&demo, &bill, CHARGE, &[(told, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 1_600));
        pays(&demo, &bill, CHARGE, &[(told, 2_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, -400));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (0, 600));
    }
}

/// Whoever says what is owed by now says it about everything that is there by now. That is how a late charge gets on a bill.
#[tokio::test]
async fn a_bill_asks_for_what_was_there_when_its_balance_was_said() {
    for how in ["corrected", "reminded", "generated"] {
        let demo = clinic_day().await;
        let (like, told) = twenty_five_dollars(&demo).await;
        let bill = match how {
            "generated" => another(&demo, &like, 2_500, json!({ "status": "DRAFT" })).await,
            _ => like,
        };
        let late = charged_late(&demo, told, 1_000).await;
        let now = json!({ "balanceCents": 3_500 });
        match how {
            "corrected" => is_corrected(&demo, &bill, now).await,
            "generated" => is_generated(&demo, bill.id, now).await,
            _ => {
                let this = Filter::default().is("id", bill.id);
                let long_ago = json!({ "lastNoticeAt": days_ago(90) });
                alter::<Statement>(&demo, &this, long_ago).await;
                let by_mail = with(now, &json!({ "deliveredVia": "PRINT" }));
                let address = path::send_notice(bill.id);
                let answer = demo.signed_in_as("biller").post(&address, &by_mail).await;
                assert_eq!(answer.status, 200, "{answer}");
            }
        }
        assert_eq!(figures(&demo, &bill).await, (3_500, 3_500), "{how}");
        let paid = pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500), "{how}");
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (3_500, 3_500), "{how}");
    }
}

/// The days that a bill is about can be corrected without a word about its balance. It asks for the visits of these days
/// from then on, and for whatever it says besides them.
#[tokio::test]
async fn a_bill_about_other_days_is_about_other_visits() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 31_000).await;
    is_from_now(&demo, &bill).await;
    let visits = lines(&demo.signed_in_as("biller"), bill.id).await;
    let [first, second] = [0, 1].map(|place| visits[place].open[0].charge_item_id.unwrap());
    let from_the_second = json!({ "periodStart": bill.period_end });
    is_corrected(&demo, &bill, from_the_second).await;
    assert_eq!(figures(&demo, &bill).await, (31_000, 9_600));
    pays(&demo, &bill, CHARGE, &[(first, 21_400)]).await;
    assert_eq!(figures(&demo, &bill).await, (31_000, 9_600));
    pays(&demo, &bill, CHARGE, &[(second, 9_600)]).await;
    assert_eq!(figures(&demo, &bill).await, (21_400, 0));
}

/// The practice has corrected a bill by hand, so it asks for less than its visits come to, or for an older debt as well. No
/// payment undoes that, and money for a late charge has nothing to do with it.
#[tokio::test]
async fn a_bill_that_was_corrected_by_hand_stays_corrected() {
    for told in [3_000, 3_800, 4_800] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 3_800).await;
        let claim = claim_of(&demo, &bill).await;
        is_corrected(&demo, &bill, json!({ "balanceCents": told })).await;
        let there_and_back = async || {
            let paid = pays(&demo, &bill, CLAIM, &[(claim.id, 1_000)]).await;
            assert_eq!(figures(&demo, &bill).await, (told - 1_000, 2_800));
            gets_back(&demo, paid, path::refund_payment).await;
            assert_eq!(figures(&demo, &bill).await, (told, 3_800));
        };

        there_and_back().await;
        let charges = charges_of(&demo, claim.encounter_id).await;
        let late = charged_late(&demo, charges[0].id, 1_000).await;
        let paid = pays(&demo, &bill, CHARGE, &[(late, 400)]).await;
        assert_eq!(figures(&demo, &bill).await, (told, 4_400));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (told, 4_800));
        is_voided(&demo, late).await;
        there_and_back().await;
    }
}

/// A patient has paid too much for one visit. Only the balance says whether that was taken off the other one. When the money
/// is given back, they owe for the other visit what they owed before, either way.
#[tokio::test]
async fn a_balance_says_whether_money_that_was_left_over_is_in_it() {
    for (told, left) in [(9_300, 0), (9_600, 300)] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 31_000).await;
        let visits = lines(&demo.signed_in_as("biller"), bill.id).await;
        let [first, second] = [0, 1].map(|place| visits[place].open[0].charge_item_id.unwrap());
        pays(&demo, &bill, CHARGE, &[(first, 21_700)]).await;
        assert_eq!(figures(&demo, &bill).await, (9_300, 9_300));
        is_corrected(&demo, &bill, json!({ "balanceCents": told })).await;
        let paid = pays(&demo, &bill, CHARGE, &[(second, 9_300)]).await;
        assert_eq!(figures(&demo, &bill).await, (left, 0));
        gets_back(&demo, paid, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (told, 9_300));
        // Money goes back to them as a payment of less than nothing.
        pays(&demo, &bill, CHARGE, &[(first, -300)]).await;
        assert_eq!(figures(&demo, &bill).await, (9_600, 9_600));
    }
}

/// An insurer decides about a claim once more after the patient was told what is left for them. What they pay for the bill
/// pays the bill, and when they get it back they owe what they were told, or less when the insurer has left them less.
#[tokio::test]
async fn a_bill_follows_a_claim_that_was_decided_again_as_far_as_that_goes() {
    for is_older in [true, false] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 3_800).await;
        if !is_older {
            is_from_now(&demo, &bill).await;
        }
        let claim = claim_of(&demo, &bill).await.id;

        let paid = pays(&demo, &bill, CLAIM, &[(claim, 3_800)]).await;
        is_decided(&demo, claim, 1_000).await;
        assert_eq!(figures(&demo, &bill).await, (0, -2_800));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 1_000));

        is_decided(&demo, claim, 5_000).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 5_000));
        let some = pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_800, 4_000));
        let rest = pays(&demo, &bill, CLAIM, &[(claim, 4_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        // Whoever pays too much has something to come back.
        let too_much = pays(&demo, &bill, CLAIM, &[(claim, 300)]).await;
        assert_eq!(figures(&demo, &bill).await, (-300, -300));
        for (payment, left) in [
            (too_much, (0, 0)),
            (rest, (2_800, 4_000)),
            (some, (3_800, 5_000)),
        ] {
            gets_back(&demo, payment, path::refund_payment).await;
            assert_eq!(figures(&demo, &bill).await, left);
        }
    }
}

/// A claim goes out once more. Nobody knows what the patient will owe until the insurer has decided, so the bill asks for
/// what they were told, whether it is the same claim or one in its place.
#[tokio::test]
async fn while_an_insurer_decides_once_more_a_bill_asks_for_what_it_asked_for() {
    for is_replaced in [false, true] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 3_800).await;
        let first = claim_of(&demo, &bill).await;
        is_from_now(&demo, &bill).await;
        let claim = if is_replaced {
            let next = json!({ "priorClaimId": first.id, "status": "SUBMITTED" });
            claimed_again(&demo, &first, next).await
        } else {
            becomes(&demo, first.id, json!({ "status": "SUBMITTED" })).await;
            first.id
        };
        assert_eq!(figures(&demo, &bill).await, (3_800, 0));
        let paid = pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_800, -1_000));

        is_decided(&demo, claim, 1_500).await;
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
        pays(&demo, &bill, CLAIM, &[(claim, 1_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
    }
}

/// Both services of a visit went out on one claim after the bill. What the insurer leaves to the patient is for the two.
#[tokio::test]
async fn a_claim_counts_up_to_what_a_bill_asked_for_everything_on_it() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let claim = is_claimed(&demo, &both_charges(&demo, &bill).await).await;
    is_decided(&demo, claim, 9_000).await;
    assert_eq!(figures(&demo, &bill).await, (7_500, 6_500));
    pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (6_000, 6_000));
}

/// An insurer had still to decide about one of two services, so the bill asked for the other one.
#[tokio::test]
async fn a_claim_that_was_decided_since_is_not_on_a_bill() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[other]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 5_300 })).await;
    is_decided(&demo, claim, 1_000).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 6_300));
    let paid = pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
    pays(&demo, &bill, CHARGE, &[(open, 5_300)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_000));
}

/// A patient pays something for a claim before the insurer has decided, and the bill says what is left of the rest. Once it is
/// decided more is owed than the bill has asked for. What was paid ahead was off the bill from the beginning, so it is not
/// asked for as well.
#[tokio::test]
async fn what_was_paid_ahead_for_a_claim_is_off_a_bill_once() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[other]).await;
    let ahead = pays(&demo, &bill, CLAIM, &[(claim, 300)]).await;
    // Of 7,800 the patient has paid 2,500, and 300 for the claim.
    is_corrected(&demo, &bill, json!({ "balanceCents": 5_000 })).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
    is_decided(&demo, claim, 1_000).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 6_000));
    let paid = pays(&demo, &bill, CHARGE, &[(open, 2_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 4_000));
    // Without the 300 there is as much more to pay for what they were told.
    gets_back(&demo, ahead, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (3_300, 4_300));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 6_300));
}

/// An earlier release drafted a bill, and the patient has paid a part of it before it was generated. Only its balance says
/// whether somebody has looked again by then.
#[tokio::test]
async fn an_older_bill_says_what_was_open_when_it_was_drafted_or_when_it_was_generated() {
    for (told, some) in [(2_500, 900), (1_500, 900), (3_000, 1_400), (1_600, 1_000)] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let drafted = json!({ "status": "DRAFT", "balanceCents": told });
        let bill = made_before(&demo, &like, drafted).await;
        pays_apart(&demo, &bill, CHARGE, charge, 1_000).await;
        is_generated(&demo, bill.id, json!({})).await;
        assert_eq!(figures(&demo, &bill).await, (told, 1_500));
        let paid = pays(&demo, &bill, CHARGE, &[(charge, 600)]).await;
        assert_eq!(figures(&demo, &bill).await, (some, 900), "{told}");
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (some + 600, 1_500), "{told}");
    }
}

/// An earlier release took no payment off a bill. What came after it was generated is off it with the next one.
#[tokio::test]
async fn an_older_bill_hears_with_the_next_payment_of_those_before() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let bill = made_before(&demo, &like, json!({ "status": "DRAFT" })).await;
    pays_apart(&demo, &bill, CHARGE, charge, 1_000).await;
    let generated = json!({
        "status": "GENERATED", "generatedAt": Instant::now(), "balanceCents": 1_500,
    });
    alter::<Statement>(&demo, &Filter::default().is("id", bill.id), generated).await;
    pays_apart(&demo, &bill, CHARGE, charge, 300).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_200));
    let paid = pays(&demo, &bill, CHARGE, &[(charge, 600)]).await;
    assert_eq!(figures(&demo, &bill).await, (600, 600));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (1_200, 1_200));
}

/// They had paid 12 dollars too much, and the bill says 10. So it asked for 2 dollars besides.
#[tokio::test]
async fn an_older_bill_may_say_that_the_practice_owes_something() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let bill = made_before(&demo, &like, json!({ "status": "DRAFT" })).await;
    let paid = pays_apart(&demo, &bill, CHARGE, charge, 3_700).await;
    let generated = json!({
        "status": "GENERATED", "generatedAt": Instant::now(), "balanceCents": -1_000,
    });
    alter::<Statement>(&demo, &Filter::default().is("id", bill.id), generated).await;
    assert_eq!(figures(&demo, &bill).await, (-1_000, -1_200));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (2_700, 2_500));
}

/// A practice that comes from another program brings its bills along. They are older than anything that is written down here.
#[tokio::test]
async fn an_older_bill_may_be_from_before_the_practice_was_here() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let years_ago = json!({ "generatedAt": days_ago(900) });
    let bill = made_before(&demo, &like, years_ago).await;
    pays_apart(&demo, &bill, CHARGE, charge, 1_000).await;
    // That program goes on keeping the balance.
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "balanceCents": 1_500 })).await;
    let paid = pays(&demo, &bill, CHARGE, &[(charge, 600)]).await;
    assert_eq!(figures(&demo, &bill).await, (900, 900));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
}

/// Another program has taken off an older bill what was paid since: 25 dollars for the first charge. It knew that a late
/// charge is not on that bill, and that a claim about one of the charges is.
#[tokio::test]
async fn an_older_bill_that_another_program_kept_up_goes_on_from_there() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let late = charged_late(&demo, open, 1_000).await;
    pays_apart(&demo, &bill, CHARGE, late, 1_000).await;
    let claim = is_claimed(&demo, &[other]).await;
    pays_apart(&demo, &bill, CLAIM, claim, 300).await;
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "balanceCents": 7_200 })).await;

    // The insurer has still to decide about 22 dollars.
    let paid = pays(&demo, &bill, CHARGE, &[(open, 5_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_200, 0));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (7_200, 5_000));
}

/// An insurer had still to decide about the first charge of a visit when an older bill was made, so the bill asks for the other one.
/// That one went out on a claim of its own later. What was paid for this claim is for the charge on it.
#[tokio::test]
async fn an_older_bill_knows_what_a_later_claim_is_about() {
    let demo = clinic_day().await;
    let (like, first) = twenty_five_dollars(&demo).await;
    is_claimed(&demo, &[first]).await;
    let other = charged_late(&demo, first, 5_000).await;
    // They have paid 20 dollars ahead.
    let bill = made_before(&demo, &like, json!({ "balanceCents": 3_000 })).await;
    let claim = is_claimed(&demo, &[other]).await;
    pays_apart(&demo, &bill, CLAIM, claim, 300).await;
    let late = charged_late(&demo, first, 1_000).await;
    pays_apart(&demo, &bill, CHARGE, late, 1_000).await;
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "balanceCents": 2_700 })).await;

    let paid = pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
    assert_eq!(says(&demo, bill.id).await, 2_200);
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(says(&demo, bill.id).await, 2_700);
}

/// Nobody owed anything for the claim yet when an earlier release made this bill about an older debt. The claim says by now
/// what is for the patient, and only its history says that it did not then.
#[tokio::test]
async fn an_older_bill_did_not_ask_for_what_was_decided_after_it() {
    let demo = clinic_day().await;
    let like = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &like).await;
    let states = Filter::default().is("claimId", claim.id);
    let states = demo.rows::<ClaimStatusHistory>(&states).await.unwrap();
    let paid = states
        .iter()
        .find(|entry| entry.status == claim.status)
        .unwrap();
    let from_then = async |at: Instant, balance: i32| {
        let own = json!({
            "id": Uuid::now_v7(), "balanceCents": balance, "createdAt": at, "generatedAt": at,
        });
        let bill = demo.insert::<Statement>(&with(json!(like), &own)).await;
        bill.unwrap()
    };
    let minutes = |at: Instant, minutes| Instant::from(*at + SignedDuration::from_mins(minutes));
    let waiting = from_then(minutes(paid.occurred_at, -1), 1_200).await;
    let decided = from_then(paid.occurred_at, 5_000).await;
    // Before there was a claim, the whole price was for the patient.
    let charged = from_then(minutes(claim.created_at, -1), 18_600).await;

    let part = pays(&demo, &like, CLAIM, &[(claim.id, 1_000)]).await;
    let all = async || {
        let mut balances = Vec::new();
        for bill in [&waiting, &decided, &charged] {
            balances.push(says(&demo, bill.id).await);
        }
        balances
    };
    assert_eq!(all().await, [1_200, 4_000, 2_800]);
    let rest = pays(&demo, &like, CLAIM, &[(claim.id, 2_800)]).await;
    assert_eq!(all().await, [1_200, 1_200, 0]);
    for payment in [part, rest] {
        gets_back(&demo, payment, path::refund_payment).await;
    }
    assert_eq!(all().await, [1_200, 5_000, 3_800]);
}

/// One payment for two visits. Only one of them took place, and only for that one the patient owes the money again.
#[tokio::test]
async fn a_visit_that_is_gone_does_not_hold_the_others_on_a_bill() {
    for how in GONE {
        let demo = clinic_day().await;
        let bill = owed(&demo, 31_000).await;
        let biller = demo.signed_in_as("biller");
        let visits = lines(&biller, bill.id).await;
        let charge = |place: usize| visits[place].open[0].charge_item_id.unwrap();
        let parts = [(charge(0), 300), (charge(1), 400)];
        let payment = pays(&demo, &bill, CHARGE, &parts).await;
        assert_eq!(says(&demo, bill.id).await, 30_300);

        is_gone(&demo, visits[0].encounter_id, how).await;
        gets_back(&demo, payment, path::refund_payment).await;
        assert_eq!(lines(&biller, bill.id).await, visits[1..], "{how}");
        assert_eq!(figures(&demo, &bill).await, (9_600, 9_600), "{how}");
    }
}

/// A payment has to do with the bills about what it pays. Another one stays what the patient was told, also when something on
/// it has changed since.
#[tokio::test]
async fn a_payment_leaves_the_bills_about_other_visits_alone() {
    let demo = clinic_day().await;
    let both = owed(&demo, 31_000).await;
    let visits = lines(&demo.signed_in_as("biller"), both.id).await;
    let about = async |visit: &StatementLineAnswer, cents| {
        let day = visit.service_date;
        let period = json!({ "periodStart": day, "periodEnd": day });
        another(&demo, &both, cents, period).await
    };
    let first = about(&visits[0], 21_400).await;
    let second = about(&visits[1], 9_600).await;
    let [charge, other] = [0, 1].map(|place| visits[place].open[0].charge_item_id.unwrap());
    pays_apart(&demo, &both, CHARGE, other, 600).await;
    is_gone(&demo, visits[1].encounter_id, "CANCELLED").await;
    let paid = pays(&demo, &both, CHARGE, &[(charge, 400)]).await;
    let all = async || {
        let two = (says(&demo, first.id).await, says(&demo, second.id).await);
        (says(&demo, both.id).await, two)
    };
    // From the one that an earlier release made nothing says that it asked for the other visit.
    assert_eq!(all().await, (30_600, (21_000, 9_600)));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(all().await, (31_000, (21_400, 9_600)));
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

        let part = json!({ "patientId": bill.patient_id, "amountCents": 500 });
        let part = with(part, &towards);
        let payment = paid_towards(&bill, charge, 500, &json!({ "allocations": [part] }));
        let paid = near.post(path::PAYMENTS, &payment).await;
        assert_eq!(paid.status, 201, "{paid}");
        let left = bill.balance_cents - 500;
        assert_eq!(says(&demo, bill.id).await, left, "{towards}");
        let paid = paid.json::<PaymentAnswer>().unwrap().id;
        let back = json!({ "settles": true });
        let back = near.post(&path::refund_payment(paid), &back).await;
        assert_eq!(back.status, 200, "{back}");
        assert_eq!(says(&demo, bill.id).await, bill.balance_cents, "{towards}");
    }
}

/// Anybody at the billing desk can record a statement for anybody. What it is made of is in the account of the patient, and
/// they may have no reason to open that. So the statement does not say it, and is like one from an earlier release.
#[tokio::test]
async fn a_statement_can_be_recorded_without_a_look_into_the_account() {
    let demo = clinic_day().await;
    let patient = stranger(&demo).await;
    let looked = async || {
        let looks = entries(&demo, "chart.access").await.len();
        (looks, entries(&demo, "chart.access.denied").await.len())
    };
    let before = looked().await;
    let bill = json!({ "patientId": patient, "balanceCents": 2_500 });
    let answer = demo
        .signed_in_as("biller")
        .post(path::STATEMENTS, &bill)
        .await;
    assert_eq!(answer.status, 201, "{answer}");
    let bill = answer.json::<StatementAnswer>().unwrap().id;
    assert_eq!(row::<Statement>(&demo, bill).await.asked, None);
    assert_eq!(looked().await, before);
}

/// Nobody asks for the money any more, so what the statement said last is what was given up.
#[tokio::test]
async fn a_statement_that_was_given_up_stays_as_it_was_written_down() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "status": "WRITTEN_OFF" })).await;
    pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
    assert_eq!(says(&demo, bill.id).await, 2_500);
}

/// The debt is given up while somebody takes a payment for it, and that has to wait for it.
#[tokio::test]
async fn a_statement_that_is_being_given_up_is_not_changed_any_more() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let practice = demo.open().await.unwrap();
    let this = Filter::default().is("id", bill.id);
    let given_up = json!({ "status": "WRITTEN_OFF" });
    practice
        .update::<Statement>(&this, &given_up)
        .await
        .unwrap();
    let parts = [(charge, 500)];
    tokio::join!(pays(&demo, &bill, CHARGE, &parts), async {
        // The payment has found the statement by then and waits.
        tokio::time::sleep(Duration::from_millis(500)).await;
        practice.commit().await.unwrap();
    });
    let bill: Statement = row(&demo, bill.id).await;
    assert_eq!(bill.status, StatementStatus::WrittenOff);
    assert_eq!(bill.balance_cents, 2_500);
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
    assert_eq!(figures(&demo, &bill).await, (1_800, 1_800));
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
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
}
