//! Statements that do not say what they asked for: those of an earlier release, and those that somebody has recorded
//! without a look into the account of the patient. It is worked out from what had been entered by then.

use std::time::Duration;

use jiff::SignedDuration;
use openrunic_api_core::{PaymentAnswer, testing::Demo};
use openrunic_api_payments::{path, statements::StatementAnswer};
use openrunic_database::{
    Filter,
    audit::Entry,
    tables::{
        clinical::Encounter,
        financial::{
            ChargeItem, ClaimStatusHistory, Payment, PaymentAllocation, Remittance, Statement,
        },
        registration::Coverage,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use crate::{
    bills::{
        CHARGE, CLAIM, a_day_with, another, both_charges, charged_late, figures, gets_back,
        has_price, is_changed, is_claimed, is_corrected, is_decided, is_generated, is_given_up,
        is_gone, is_recorded, is_reminded, is_restored, is_reworded, is_voided, made_before,
        one_of_each, pays, pays_apart, says,
    },
    parts::takes,
    support::{
        alter, becomes, claim_of, clinic_day, days_ago, entries, owed, paid_towards, row, stranger,
        twenty_five_dollars, with,
    },
};

/// A bill that an earlier release has made so many days ago. Nobody has been reminded of it.
pub async fn made(demo: &Demo, like: &Statement, days: i64, except: Value) -> Statement {
    let then = days_ago(days);
    let own = json!({
        "createdAt": then, "updatedAt": then, "generatedAt": then, "lastNoticeAt": null,
    });
    made_before(demo, like, with(own, &except)).await
}

/// Makes a payment one that was posted so many days ago, and changed by nobody since.
async fn is_from(demo: &Demo, payment: Uuid, days: i64) {
    let then = days_ago(days);
    let posted = json!({ "postedAt": then, "updatedAt": then });
    alter::<Payment>(demo, &Filter::default().is("id", payment), posted).await;
    let parts = Filter::default().is("paymentId", payment);
    alter::<PaymentAllocation>(demo, &parts, json!({ "createdAt": then })).await;
}

/// Takes a payment back without a word to any bill. An earlier release writes down that it is back, and no counterpart of it.
async fn is_taken_back(demo: &Demo, payment: Uuid, is_earlier_release: bool) {
    if is_earlier_release {
        let this = Filter::default().is("id", payment);
        alter::<Payment>(demo, &this, json!({ "status": "REFUNDED" })).await;
        let was = json!({ "fields": ["status"], "statusFrom": "POSTED", "statusTo": "REFUNDED" });
        let entry = json!({
            "actorType": "user", "actorId": "biller-a", "action": "payment.updated",
            "targetType": "Payment", "targetId": payment, "breakglass": false, "outcome": "success",
            "patientId": row::<Payment>(demo, payment).await.patient_id, "metadata": was,
        });
        let entry: Entry = serde_json::from_value(entry).unwrap();
        let practice = demo.open().await.unwrap();
        practice.record([&entry]).await.unwrap();
        practice.commit().await.unwrap();
    } else {
        let address = path::refund_payment(payment);
        let answer = demo.signed_in_as("biller").post(&address, &json!({})).await;
        assert_eq!(answer.status, 200, "{answer}");
    }
}

/// Writes down that a claim has this state: it was entered so many days ago, and happened so many days ago.
pub async fn is_entered(demo: &Demo, claim: Uuid, status: &str, entered: i64, happened: i64) {
    let entry = json!({
        "claimId": claim, "status": status, "source": "277", "createdAt": days_ago(entered),
        "occurredAt": days_ago(happened),
    });
    demo.insert::<ClaimStatusHistory>(&entry).await.unwrap();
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

/// An earlier release generated a draft and left its balance as it was. So the bill is about what was there when it was drafted,
/// unless that comes to something else by then and what is there when it is generated comes to the same again.
#[tokio::test]
async fn an_older_bill_can_be_about_what_was_there_when_it_was_drafted() {
    // What was paid before it was generated and what came in by then, and what the bill says when so much is paid for one of
    // these.
    for (paid, came_in, (is_for_the_late_one, cents), says) in [
        (1_000, 0, (false, 600), 900),
        (0, 1_000, (true, 1_000), 2_500),
        (1_000, 1_000, (false, 500), 2_000),
    ] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let draft = json!({ "status": "DRAFT", "lastNoticeAt": null });
        let bill = made_before(&demo, &like, draft).await;
        if paid > 0 {
            pays_apart(&demo, &bill, CHARGE, charge, paid).await;
        }
        let mut pays_for = charge;
        if came_in > 0 {
            let late = charged_late(&demo, charge, came_in).await;
            if is_for_the_late_one {
                pays_for = late;
            }
        }
        let now = Instant::now();
        let generated = json!({ "status": "GENERATED", "generatedAt": now, "updatedAt": now });
        alter::<Statement>(&demo, &Filter::default().is("id", bill.id), generated).await;
        pays(&demo, &bill, CHARGE, &[(pays_for, cents)]).await;
        let open = i64::from(2_500 - paid + came_in - cents);
        assert_eq!(figures(&demo, &bill).await, (says, open));
    }
}

/// An earlier release took no payment off a bill. What came after it was generated is off it with the next one, also when
/// the bill was only sent after that.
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
    let sent = json!({ "status": "SENT", "updatedAt": Instant::now() });
    alter::<Statement>(&demo, &Filter::default().is("id", bill.id), sent).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_200));
    let paid = pays(&demo, &bill, CHARGE, &[(charge, 600)]).await;
    assert_eq!(figures(&demo, &bill).await, (600, 600));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (1_200, 1_200));
}

/// An earlier release has let them off 5 of the 25 dollars, and nobody took off the bill what they paid since. When it was
/// sent, its 20 dollars could as well have been the 15 that were open and 5 for something else. It is about what was there
/// when it was generated.
#[tokio::test]
async fn an_older_bill_lets_them_off_what_it_did_when_it_was_generated() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let own = json!({ "balanceCents": 2_000, "updatedAt": days_ago(4) });
    let bill = made(&demo, &like, 6, own).await;
    let paid = pays_apart(&demo, &bill, CHARGE, charge, 1_000).await;
    is_from(&demo, paid, 5).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 1_500));
    pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (500, 1_000));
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

/// A payment is for another visit than the one that an older bill is about. What that bill asked for is known from then on all
/// the same, and nothing else about it changes.
#[tokio::test]
async fn what_an_older_bill_asked_for_is_known_from_any_payment_on() {
    let demo = clinic_day().await;
    let (like, _) = twenty_five_dollars(&demo).await;
    let bill = made_before(&demo, &like, json!({})).await;
    assert!(bill.asked_for().is_none());
    let (about, [charge]) = a_day_with(&demo, "2026-01-10", [1_000]).await;
    pays(&demo, &about, CHARGE, &[(charge, 100)]).await;
    let now: Statement = row(&demo, bill.id).await;
    assert_eq!(now.asked_for().unwrap().balance_cents, 2_500);
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
}

/// A bill that an earlier release has drafted and generated, which says this. Something happens before it is a `DRAFT`, before it is
/// `GENERATED`, or after that.
async fn made_after(
    demo: &Demo,
    like: &Statement,
    told: i32,
    before: &str,
    it_happens: impl AsyncFn(),
) -> Statement {
    if before == "DRAFT" {
        it_happens().await;
    }
    let draft = json!({ "status": "DRAFT", "lastNoticeAt": null });
    let bill = made_before(demo, like, draft).await;
    if before == "GENERATED" {
        it_happens().await;
    }
    let now = Instant::now();
    let said = json!({
        "status": "GENERATED", "generatedAt": now, "updatedAt": now, "balanceCents": told,
    });
    alter::<Statement>(demo, &Filter::default().is("id", bill.id), said).await;
    sleep(Duration::from_millis(2)).await;
    if before.is_empty() {
        it_happens().await;
    }
    bill
}

/// A service is taken off after an earlier release has made the bill. The bill was about it, so it comes off with the next
/// payment, and it is on it again once somebody restores it. One that was gone before the bill was made is new to them then, so
/// what they pay for it is off nothing that the bill asks for, also when there was a draft of the bill with it. That somebody has
/// corrected a word of it since says nothing about when it was voided.
#[tokio::test]
async fn an_older_bill_was_about_what_was_voided_since() {
    for (told, goes_before_it_is, is_paid_first) in [
        (7_500, "", true),
        (7_500, "", false),
        (5_300, "DRAFT", true),
        (5_300, "DRAFT", false),
        (5_300, "GENERATED", true),
        (5_300, "GENERATED", false),
    ] {
        let is_gone_before = !goes_before_it_is.is_empty();
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let [stays, goes] = both_charges(&demo, &like).await;
        let is_gone = async || is_voided(&demo, goes).await;
        let bill = made_after(&demo, &like, told, goes_before_it_is, is_gone).await;
        is_reworded(&demo, &openrunic_api_claims::path::charge(goes), "display").await;
        assert_eq!(figures(&demo, &bill).await, (told, 5_300));
        let left = if is_paid_first { 5_000 } else { 5_300 };
        if is_paid_first {
            pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
            assert_eq!(figures(&demo, &bill).await, (left, 5_000));
        }
        is_restored(&demo, goes).await;
        let says = if is_gone_before { left } else { left + 2_200 };
        let open = i64::from(left);
        assert_eq!(figures(&demo, &bill).await, (says, open + 2_200));
        pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
        assert_eq!(figures(&demo, &bill).await, (left, open));
    }
}

/// The same about a whole visit that was cancelled, and takes place after all. In between somebody corrects a word of it, and
/// says that it was a mistake: when it was gone counts, and not what they say about it later.
#[tokio::test]
async fn an_older_bill_was_about_what_was_cancelled_since() {
    for (told, is_gone_before) in [(5_000, false), (3_000, true)] {
        let demo = clinic_day().await;
        let (first, [stays]) = a_day_with(&demo, "2026-01-10", [3_000]).await;
        let (second, [goes]) = a_day_with(&demo, "2026-01-12", [2_000]).await;
        let visit = row::<ChargeItem>(&demo, goes).await.encounter_id;
        let visit: Encounter = row(&demo, visit).await;
        let this = Filter::default().is("id", visit.id);
        let both = json!({
            "balanceCents": told, "periodStart": first.period_start, "periodEnd": second.period_end,
        });
        if is_gone_before {
            is_gone(&demo, visit.id, "CANCELLED").await;
        }
        let bill = made_before(&demo, &first, both).await;
        if !is_gone_before {
            is_gone(&demo, visit.id, "CANCELLED").await;
        }
        let address = openrunic_api_clinical::path::encounter(visit.id);
        is_reworded(&demo, &address, "reasonText").await;
        is_gone(&demo, visit.id, "ENTERED_IN_ERROR").await;
        pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_700, 2_700));
        alter::<Encounter>(&demo, &this, json!({ "status": visit.status })).await;
        pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
        let left = if is_gone_before { 2_600 } else { 4_600 };
        assert_eq!(figures(&demo, &bill).await, (left, 4_600));
        pays(&demo, &bill, CHARGE, &[(goes, 2_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_600, 2_600));
    }
}

/// Somebody gets their money back after an earlier release has made the bill, so they owe it again. What they had back before
/// that had paid for nothing by then, also when somebody corrects the note of that payment later, and also when there was a draft
/// of the bill from before they had it back.
#[tokio::test]
async fn what_was_given_back_before_an_older_bill_had_paid_for_nothing() {
    for (told, is_back_before_it_is, by_an_earlier_release) in [
        (2_000, "", true),
        (2_000, "", false),
        (3_000, "DRAFT", true),
        (3_000, "DRAFT", false),
        (3_000, "GENERATED", true),
        (3_000, "GENERATED", false),
    ] {
        let demo = clinic_day().await;
        let (like, [service]) = a_day_with(&demo, "2026-01-10", [3_000]).await;
        let first = pays(&demo, &like, CHARGE, &[(service, 1_000)]).await;
        let is_back = async || is_taken_back(&demo, first, by_an_earlier_release).await;
        let bill = made_after(&demo, &like, told, is_back_before_it_is, is_back).await;
        is_reworded(&demo, &path::payment(first), "note").await;
        pays_apart(&demo, &bill, CHARGE, service, 500).await;
        pays(&demo, &bill, CHARGE, &[(service, 1_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 1_000));
    }
}

/// One payment can be for several people. From a mother it is in her own name, and from an insurer in that of nobody. Once it is
/// taken back, what it was for is owed again as well.
#[tokio::test]
async fn what_was_paid_for_several_people_counted_for_an_older_bill() {
    for (is_from_an_insurer, by_an_earlier_release) in
        [(false, true), (false, false), (true, true), (true, false)]
    {
        let demo = clinic_day().await;
        let (like, [service]) = a_day_with(&demo, "2026-01-10", [3_000]).await;
        let mother = owed(&demo, 7_500).await;
        let [hers, _] = both_charges(&demo, &mother).await;
        let parts = json!([
            { "patientId": like.patient_id, CHARGE: service, "amountCents": 1_000 },
            { "patientId": mother.patient_id, CHARGE: hers, "amountCents": 200 },
        ]);
        let mut paid = paid_towards(&mother, hers, 1_200, &json!({ "allocations": parts }));
        if is_from_an_insurer {
            let advice: Vec<Remittance> = demo.rows(&Filter::default()).await.unwrap();
            paid["source"] = json!("PAYER_ERA");
            paid["remittanceId"] = json!(advice[0].id);
            paid["payerId"] = json!(advice[0].payer_id);
            paid.as_object_mut().unwrap().remove("patientId");
        }
        let first = is_recorded(&demo, &paid).await;

        let bill = made_before(&demo, &like, json!({ "balanceCents": 2_000 })).await;
        is_taken_back(&demo, first, by_an_earlier_release).await;
        pays(&demo, &bill, CHARGE, &[(service, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
    }
}

/// Somebody was here for the last time years ago. Their chart is closed by now, and their account is not: an older bill can be read
/// and paid, and they can be reminded of it.
#[tokio::test]
async fn an_older_bill_can_be_paid_years_after_the_visit() {
    for is_reminded_first in [false, true] {
        let demo = clinic_day().await;
        let who = stranger(&demo).await;
        let (like, [service]) = a_day_with(&demo, "2024-10-10", [7_500]).await;
        let visit = row::<ChargeItem>(&demo, service).await.encounter_id;
        let visit = with(
            json!(row::<Encounter>(&demo, visit).await),
            &json!({
                "id": Uuid::now_v7(), "patientId": who, "startedAt": days_ago(800),
            }),
        );
        let visit = demo.insert::<Encounter>(&visit).await.unwrap().id;
        let theirs = json!({ "patientId": who, "encounterId": visit });
        is_changed(&demo, service, theirs).await;
        let due = json!({
            "patientId": who, "balanceCents": 7_500, "dunningCycle": 1, "lastNoticeAt": days_ago(90),
        });
        let bill = made_before(&demo, &like, due).await;

        if is_reminded_first {
            is_reminded(&demo, &bill, json!({})).await;
        }
        assert_eq!(figures(&demo, &bill).await, (7_500, 7_500));
        pays(&demo, &bill, CHARGE, &[(service, 2_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
        assert!(entries(&demo, "chart.access.denied").await.is_empty());
    }
}

/// A service on an older bill is voided or costs too little by mistake, and they pay for another visit before somebody notices.
/// Nothing is lost by that: whoever pays what the bill says has settled it.
#[tokio::test]
async fn an_older_bill_with_a_mistake_on_it_can_be_paid_once_that_is_corrected() {
    for is_the_price in [false, true] {
        let demo = clinic_day().await;
        let (like, [_, wrong]) = a_day_with(&demo, "2026-01-08", [5_300, 2_200]).await;
        let bill = made_before(&demo, &like, json!({ "balanceCents": 7_500 })).await;
        if is_the_price {
            has_price(&demo, wrong, 200).await;
        } else {
            is_voided(&demo, wrong).await;
        }
        let (about, [charge]) = a_day_with(&demo, "2026-01-10", [1_000]).await;
        pays(&demo, &about, CHARGE, &[(charge, 100)]).await;
        let now: Statement = row(&demo, bill.id).await;
        // What it cost before is not written down anywhere.
        assert_eq!(now.asked_for().is_none(), is_the_price);
        if is_the_price {
            has_price(&demo, wrong, 2_200).await;
        } else {
            is_restored(&demo, wrong).await;
        }
        assert_eq!(figures(&demo, &bill).await, (7_500, 7_500));
        takes(&demo, &bill, 7_500).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
    }
}

/// The other program has asked for 10 of the 25 dollars. That is less than half, and still it is for this visit.
#[tokio::test]
async fn an_older_bill_from_elsewhere_may_ask_for_less_than_half() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let years_ago = json!({ "generatedAt": days_ago(900), "balanceCents": 1_000 });
    let bill = made_before(&demo, &like, years_ago).await;
    let paid = pays(&demo, &bill, CHARGE, &[(charge, 600)]).await;
    assert_eq!(figures(&demo, &bill).await, (400, 1_900));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (1_000, 2_500));
}

/// Another program has taken off an older bill what was paid since: 25 dollars for the first charge. It knew that a late
/// charge is not on that bill, and that a claim about one of the charges is.
#[tokio::test]
async fn an_older_bill_that_another_program_kept_up_goes_on_from_there() {
    // The visit was 51 days ago. The bill was drafted before that, soon after it, or here years after that program had made it.
    for (drafted, generated) in [(60, 40), (40, 40), (40, 900)] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let [open, other] = both_charges(&demo, &like).await;
        let generated_then = json!({ "generatedAt": days_ago(generated) });
        let bill = made(&demo, &like, drafted, generated_then).await;
        let late = charged_late(&demo, open, 1_000).await;
        pays_apart(&demo, &bill, CHARGE, late, 1_000).await;
        let claim = is_claimed(&demo, &[other]).await;
        pays_apart(&demo, &bill, CLAIM, claim, 300).await;
        let kept_up = json!({ "balanceCents": 7_200, "updatedAt": Instant::now() });
        alter::<Statement>(&demo, &Filter::default().is("id", bill.id), kept_up).await;

        // The insurer has still to decide about 22 dollars, and the bill asks for them.
        let paid = pays(&demo, &bill, CHARGE, &[(open, 5_000)]).await;
        let which = format!("{drafted} {generated}");
        assert_eq!(figures(&demo, &bill).await, (2_200, 2_200), "{which}");
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (7_200, 7_200), "{which}");
    }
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

/// A claim for two services was made after an older bill. The practice gave up all of one of them and named the claim as well,
/// and another program has taken that off. It is not off the other one.
#[tokio::test]
async fn an_older_bill_knows_for_which_service_on_a_later_claim_something_was_given_up() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, "2026-01-10", [500, 3_000]).await;
    let bill = made_before(&demo, &about, json!({ "balanceCents": 3_500 })).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    let part = json!({
        "patientId": bill.patient_id, "claimId": claim, "chargeItemId": second,
        "amountCents": 3_000, "adjustmentGroupCode": "CO",
    });
    let given_up = json!({ "source": "ADJUSTMENT", "settles": false, "allocations": [part] });
    is_recorded(&demo, &paid_towards(&bill, second, 3_000, &given_up)).await;
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "balanceCents": 500 })).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    pays(&demo, &bill, CHARGE, &[(first, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (400, 400));
}

/// A claim about the second visit was made after the bill, and they have paid 4 dollars too much for it. Another program has
/// taken these off what they owe for the first visit. So they are not there once more for a charge that comes in late.
#[tokio::test]
async fn an_older_bill_knows_for_which_visit_too_much_was_paid() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 31_000).await;
    let [first, second] = one_of_each(&demo, &bill).await;
    let claim = is_claimed(&demo, &[second]).await;
    pays_apart(&demo, &bill, CLAIM, claim, 10_000).await;
    let late = charged_late(&demo, second, 1_000).await;
    pays_apart(&demo, &bill, CHARGE, late, 1_000).await;
    let this = Filter::default().is("id", bill.id);
    alter::<Statement>(&demo, &this, json!({ "balanceCents": 21_000 })).await;

    pays(&demo, &bill, CHARGE, &[(first, 1_000)]).await;
    assert_eq!(says(&demo, bill.id).await, 20_000);
    charged_late(&demo, second, 500).await;
    pays(&demo, &bill, CHARGE, &[(first, 1_000)]).await;
    assert_eq!(says(&demo, bill.id).await, 19_000);
}

/// Nobody owed anything for the claim yet when an earlier release made two of these bills. One asks for the copay, and the other
/// one for an older debt. The claim says by now what is for the patient, and only its history says that it did not then.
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
            "id": Uuid::now_v7(), "balanceCents": balance, "createdAt": at, "updatedAt": at,
            "generatedAt": at, "lastNoticeAt": null,
        });
        let bill = demo.insert::<Statement>(&with(json!(like), &own)).await;
        bill.unwrap()
    };
    let minutes = |at: Instant, minutes| Instant::from(*at + SignedDuration::from_mins(minutes));
    let waiting = minutes(paid.occurred_at, -1);
    let its_plan = Filter::default().is("id", claim.coverage_id);
    alter::<Coverage>(&demo, &its_plan, json!({ "copayCents": 1_200 })).await;
    let copay = from_then(waiting, 1_200).await;
    let debt = from_then(waiting, 1_300).await;
    let decided = from_then(paid.occurred_at, 5_000).await;
    // Before there was a claim, the whole price was for the patient.
    let charged = from_then(minutes(claim.created_at, -1), 18_600).await;

    let part = pays(&demo, &like, CLAIM, &[(claim.id, 1_000)]).await;
    let all = async || {
        let mut balances = Vec::new();
        for bill in [&copay, &debt, &decided, &charged] {
            balances.push(says(&demo, bill.id).await);
        }
        balances
    };
    assert_eq!(all().await, [200, 1_300, 4_000, 2_800]);
    let rest = pays(&demo, &like, CLAIM, &[(claim.id, 2_800)]).await;
    assert_eq!(all().await, [0, 1_300, 1_200, 0]);
    for payment in [part, rest] {
        gets_back(&demo, payment, path::refund_payment).await;
    }
    assert_eq!(all().await, [1_200, 1_300, 5_000, 3_800]);
}

/// A claim was still a draft when the bill was made. Nobody writes that down, only that it was sent later. So the bill did not
/// ask for what an insurer has left to the patient since, neither for this claim nor for one that was made in its place.
#[tokio::test]
async fn an_older_bill_did_not_ask_for_a_claim_that_was_a_draft() {
    for is_replaced in [false, true] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let [open, other] = both_charges(&demo, &like).await;
        let draft = is_claimed(&demo, &[other]).await;
        becomes(&demo, draft, json!({ "createdAt": days_ago(8) })).await;
        let bill = made(&demo, &like, 7, json!({ "balanceCents": 5_300 })).await;
        let claim = if is_replaced {
            is_entered(&demo, draft, "VOID", 6, 6).await;
            becomes(&demo, draft, json!({ "status": "VOID" })).await;
            is_claimed(&demo, &[other]).await
        } else {
            is_entered(&demo, draft, "SUBMITTED", 6, 6).await;
            is_entered(&demo, draft, "PAID", 5, 5).await;
            draft
        };
        is_decided(&demo, claim, 1_000).await;
        pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
        pays(&demo, &bill, CHARGE, &[(open, 5_300)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
    }
}

/// An insurer says itself on which day it has decided, and that can be long before anybody here hears of it. A bill went by
/// what had been entered.
#[tokio::test]
async fn an_older_bill_goes_by_when_something_was_entered() {
    let demo = clinic_day().await;
    let like = owed(&demo, 7_500).await;
    let [_, other] = both_charges(&demo, &like).await;
    let claim = is_claimed(&demo, &[other]).await;
    becomes(&demo, claim, json!({ "createdAt": days_ago(9) })).await;
    is_decided(&demo, claim, 1_000).await;
    is_entered(&demo, claim, "ACKNOWLEDGED", 5, 5).await;
    is_entered(&demo, claim, "PAID", 4, 8).await;
    let before = made(&demo, &like, 6, json!({ "balanceCents": 5_300 })).await;
    let after = made(&demo, &like, 3, json!({ "balanceCents": 6_300 })).await;
    pays(&demo, &after, CLAIM, &[(claim, 1_000)]).await;
    assert_eq!(figures(&demo, &before).await, (5_300, 5_300));
    assert_eq!(figures(&demo, &after).await, (5_300, 5_300));
}

/// A claim that was decided already when it was entered has no history. So an older bill has asked for what it left to the
/// patient.
#[tokio::test]
async fn an_older_bill_asked_for_a_claim_that_was_entered_when_it_was_decided() {
    let demo = clinic_day().await;
    let like = owed(&demo, 7_500).await;
    let [_, other] = both_charges(&demo, &like).await;
    let claim = is_claimed(&demo, &[other]).await;
    becomes(&demo, claim, json!({ "createdAt": days_ago(9) })).await;
    is_decided(&demo, claim, 1_000).await;
    let bill = made(&demo, &like, 6, json!({ "balanceCents": 6_300 })).await;
    pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
}

/// A bill had counted something that was taken back since, and an earlier release did not raise the bill for that. The next
/// payment does.
#[tokio::test]
async fn an_older_bill_asks_again_for_what_was_taken_back_since() {
    for is_earlier_release in [true, false] {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        let for_it = Filter::default().is("chargeItemId", charge);
        let counted = demo.rows::<PaymentAllocation>(&for_it).await.unwrap();
        is_taken_back(&demo, counted[0].payment_id, is_earlier_release).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 4_500));
        let paid = pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (4_000, 4_000));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (4_500, 4_500));

        // The same with something that the patient was let off.
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let let_off = is_given_up(&demo, &like, CHARGE, charge, 1_000).await;
        is_from(&demo, let_off, 5).await;
        let bill = made(&demo, &like, 4, json!({ "balanceCents": 1_500 })).await;
        is_taken_back(&demo, let_off, is_earlier_release).await;
        pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
    }
}

/// Somebody had paid and got the money back before the bill was made. An earlier release only says that it was taken back, so
/// the bill must not seem to have counted it.
#[tokio::test]
async fn an_older_bill_did_not_count_what_had_been_taken_back_before_it() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let gone = pays_apart(&demo, &like, CHARGE, charge, 300).await;
    is_taken_back(&demo, gone, true).await;
    let bill = made_before(&demo, &like, json!({})).await;
    // Nobody took this off the bill, so it cannot be about what was paid until now.
    pays_apart(&demo, &like, CHARGE, charge, 100).await;
    pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_900, 1_900));
}

/// Somebody has said another balance later on, with a reminder or as a correction, when a charge had come in and something was
/// paid. So the bill asks for that charge as well, and not for one that has come in since.
#[tokio::test]
async fn an_older_bill_asks_for_what_was_there_when_its_balance_was_said_last() {
    for said in ["lastNoticeAt", "updatedAt"] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let [late, later] = [
            charged_late(&demo, charge, 1_000).await,
            charged_late(&demo, charge, 700).await,
        ];
        for (charge, days) in [(late, 8), (later, 4)] {
            is_changed(&demo, charge, json!({ "createdAt": days_ago(days) })).await;
        }
        for (cents, days) in [(200, 7), (300, 3)] {
            let paid = pays_apart(&demo, &like, CHARGE, charge, cents).await;
            is_from(&demo, paid, days).await;
        }
        let own = json!({ "balanceCents": 3_300, "updatedAt": days_ago(1) });
        let own = with(own, &json!({ said: days_ago(6) }));
        let bill = made(&demo, &like, 10, own).await;
        assert_eq!(figures(&demo, &bill).await, (3_300, 3_700));
        pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_700), "{said}");
        pays(&demo, &bill, CHARGE, &[(charge, 2_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 700), "{said}");
    }
}

/// Somebody says about an older bill what it says already, when something was paid that no earlier release took off it, and a
/// charge has come in. That is nothing new about what the bill is for.
#[tokio::test]
async fn an_older_bill_that_says_again_what_it_said_is_for_the_same() {
    for how in ["balance", "reminder", "draft"] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let own = match how {
            "draft" => json!({ "status": "DRAFT" }),
            _ => json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(70) }),
        };
        let bill = made(&demo, &like, 80, own).await;
        let before = pays_apart(&demo, &like, CHARGE, charge, 1_000).await;
        is_from(&demo, before, 5).await;
        charged_late(&demo, charge, 700).await;

        let balance = json!({ "balanceCents": 2_500 });
        match how {
            "balance" => is_corrected(&demo, &bill, balance).await,
            "reminder" => is_reminded(&demo, &bill, balance).await,
            _ => is_generated(&demo, bill.id, balance).await,
        }
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_200));
        pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 1_700), "{how}");
    }
}

/// What an older bill asked for is worked out with the first payment for one of its visits, or when it goes out again. It is
/// known from then on, also when that payment was for something that the bill did not ask for.
#[tokio::test]
async fn what_an_older_bill_asked_for_is_known_from_its_first_payment_or_reminder_on() {
    for how in ["payment", "reminder", "balance", "draft"] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let own = match how {
            "draft" => json!({ "status": "DRAFT" }),
            _ => json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(70) }),
        };
        let bill = made(&demo, &like, 7, own).await;
        let [open, other] = both_charges(&demo, &bill).await;
        let late = charged_late(&demo, open, 1_000).await;
        match how {
            "payment" => drop(pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await),
            "reminder" => is_reminded(&demo, &bill, json!({})).await,
            "balance" => is_corrected(&demo, &bill, json!({ "balanceCents": 7_500 })).await,
            _ => is_generated(&demo, bill.id, json!({})).await,
        }
        let of_the_late_one = if how == "payment" { 0 } else { 1_000 };
        assert_eq!(
            figures(&demo, &bill).await,
            (7_500, 7_500 + of_the_late_one)
        );
        is_voided(&demo, other).await;
        pays(&demo, &bill, CHARGE, &[(open, 5_300)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, of_the_late_one), "{how}");
    }
}

/// A practice goes back to release 0.5.0 for a while, and somebody says another balance there. That release knows nothing of
/// what a bill asks for, so what is written down about that is about the balance from before.
#[tokio::test]
async fn a_balance_that_was_said_with_an_earlier_release_counts() {
    // The patient was let off 15 dollars, or there is an older debt of 15 dollars as well.
    for told in [1_000, 4_000] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let bill = another(&demo, &like, 2_500, json!({})).await;
        let this = Filter::default().is("id", bill.id);
        alter::<Statement>(&demo, &this, json!({ "balanceCents": told })).await;
        let paid = pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (told - 500, 2_000));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (told, 2_500));
    }

    // A draft was generated there, about something that has come in since as well.
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let bill = another(&demo, &like, 2_500, json!({ "status": "DRAFT" })).await;
    let late = charged_late(&demo, charge, 1_000).await;
    let generated = json!({
        "status": "GENERATED", "generatedAt": Instant::now(), "balanceCents": 3_500,
    });
    alter::<Statement>(&demo, &Filter::default().is("id", bill.id), generated).await;
    pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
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
