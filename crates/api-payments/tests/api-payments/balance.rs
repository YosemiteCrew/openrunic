//! What a statement says after a payment: what is left of what it asked for.
//!
//! The statements of the demo practice are like those of an earlier release: they do not say what they asked for. One whose
//! balance somebody has said through the API does.

use std::time::Duration;

use openrunic_api_core::{PaymentAnswer, testing::Demo};
use openrunic_api_payments::{
    lines::{StatementLineAnswer, StillOpen},
    path,
};
use openrunic_database::{
    Filter,
    tables::{
        financial::{ChargeItem, Payment, Statement, StatementStatus},
        practice::Facility,
    },
};
use openrunic_schema::{Day, Instant};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bills::{
        CHARGE, CLAIM, also_done, another, another_visit, charged_late, figures, gets_back,
        has_price, is_changed, is_corrected, is_decided, is_from_now, is_generated, is_gone,
        is_recorded, is_reminded, is_voided, made_before, one_of_each, pays, pays_apart, says,
    },
    support::{
        alter, becomes, biller_at, charges_of, claim_of, clinic_day, days_ago, line, lines, owed,
        paid_towards, row, statement, twenty_five_dollars, with,
    },
};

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

/// A draft that names no last day is about everything until it is generated, also about a visit that came after it was
/// written.
#[tokio::test]
async fn a_draft_without_a_last_day_asks_for_everything_until_it_is_generated() {
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let before = days_ago(100);
    let draft = json!({
        "status": "DRAFT", "periodStart": null, "periodEnd": null, "balanceCents": 0,
        "createdAt": before, "generatedAt": before,
    });
    let draft = made_before(&demo, &like, draft).await;
    assert_eq!(figures(&demo, &draft).await, (0, 0));
    // The insurer has left 25 dollars of another visit to the patient as well.
    is_generated(&demo, draft.id, json!({ "balanceCents": 5_000 })).await;
    pays(&demo, &like, CHARGE, &[(charge, 2_000)]).await;
    assert_eq!(figures(&demo, &draft).await, (3_000, 3_000));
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
                is_reminded(&demo, &bill, now).await;
            }
        }
        assert_eq!(figures(&demo, &bill).await, (3_500, 3_500), "{how}");
        let paid = pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500), "{how}");
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (3_500, 3_500), "{how}");
    }
}

/// Somebody says about a bill what it says already: a program that sends the whole form again, or a reminder with the
/// balance. That is nothing new about what the bill is for, whatever has come in or gone out once more since.
#[tokio::test]
async fn whoever_says_again_what_a_bill_says_changes_nothing_about_it() {
    for how in ["period", "balance", "reminder", "draft"] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let decided = owed(&demo, 3_800).await;
        let claim = claim_of(&demo, &decided).await.id;
        let own = match how {
            "draft" => json!({ "status": "DRAFT" }),
            _ => json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) }),
        };
        let bills = [
            another(&demo, &like, 2_500, own.clone()).await,
            another(&demo, &decided, 3_800, own).await,
        ];
        let late = charged_late(&demo, charge, 1_000).await;
        becomes(&demo, claim, json!({ "status": "SUBMITTED" })).await;
        for bill in &bills {
            let balance = json!({ "balanceCents": bill.balance_cents });
            match how {
                "period" => {
                    let whole = json!({
                        "periodStart": bill.period_start, "periodEnd": bill.period_end,
                        "pdfStorageKey": "bills/1.pdf",
                    });
                    is_corrected(&demo, bill, whole).await;
                }
                "balance" => is_corrected(&demo, bill, balance).await,
                "reminder" => is_reminded(&demo, bill, balance).await,
                _ => is_generated(&demo, bill.id, balance).await,
            }
        }

        let [first, second] = &bills;
        pays(&demo, first, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, first).await, (2_500, 2_500), "{how}");
        is_decided(&demo, claim, 3_800).await;
        pays(&demo, second, CLAIM, &[(claim, 3_800)]).await;
        assert_eq!(figures(&demo, second).await, (0, 0), "{how}");
    }
}

/// A visit that a bill asks for begins on another day by now, and one that costs as much has come in on the day of the bill.
/// Whoever sends the bill again with the balance that it has still means the first.
#[tokio::test]
async fn a_bill_that_goes_out_again_is_still_about_a_visit_that_has_moved() {
    for is_older in [false, true] {
        let demo = clinic_day().await;
        let (like, told) = twenty_five_dollars(&demo).await;
        let visit = line(&demo, &like).await;
        let day = visit.service_date;
        let before = json!({ "serviceDate": Day::from(day.yesterday().unwrap()) });
        let that_day = json!({ "periodStart": day, "periodEnd": day });
        let mut open = 5_000;
        let bill = if is_older {
            let then = json!({ "createdAt": days_ago(1), "generatedAt": days_ago(1) });
            let bill = made_before(&demo, &like, with(that_day, &then)).await;
            let of_the_day_before = charged_late(&demo, told, 1_000).await;
            is_changed(&demo, of_the_day_before, before).await;
            open += 1_000;
            bill
        } else {
            let bill = another(&demo, &like, 2_500, that_day).await;
            is_changed(&demo, told, before).await;
            bill
        };
        let other = charged_late(&demo, told, 2_500).await;
        let on_another = another_visit(&demo, visit.encounter_id).await;
        let on_another = json!({ "encounterId": on_another, "serviceDate": day });
        is_changed(&demo, other, on_another).await;

        is_corrected(&demo, &bill, json!({ "balanceCents": 2_500 })).await;
        pays(&demo, &bill, CHARGE, &[(other, 1_000)]).await;
        let now = figures(&demo, &bill).await;
        assert_eq!(now, (2_500, open - 1_000), "{is_older}");
        pays(&demo, &bill, CHARGE, &[(told, 500)]).await;
        let now = figures(&demo, &bill).await;
        assert_eq!(now, (2_000, open - 1_500), "{is_older}");
    }
}

/// A wrong code is taken off a visit and the right one is entered, before a bill goes out. When both cost the same, the balance
/// that it has is about the right one, whether somebody says it again or not. At another price it is not, and nobody is told
/// about that one until somebody says what it comes to.
#[tokio::test]
async fn a_bill_that_goes_out_asks_for_what_is_on_it_by_then() {
    for how in [
        "draft",
        "same draft",
        "reminder",
        "same reminder",
        "balance",
    ] {
        for (price, after) in [(4_500, (1_500, 1_500)), (5_000, (0, 2_000))] {
            let demo = clinic_day().await;
            let (like, wrong) = twenty_five_dollars(&demo).await;
            let own = if how.ends_with("draft") {
                json!({ "status": "DRAFT" })
            } else {
                json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) })
            };
            let bill = another(&demo, &like, 2_500, own).await;
            is_voided(&demo, wrong).await;
            let right = also_done(&demo, wrong, price, json!({ "code": "DEMO-FORM-2" })).await;

            let balance = json!({ "balanceCents": 2_500 });
            match how {
                "draft" => is_generated(&demo, bill.id, json!({})).await,
                "same draft" => is_generated(&demo, bill.id, balance).await,
                "reminder" => is_reminded(&demo, &bill, json!({})).await,
                "same reminder" => is_reminded(&demo, &bill, balance).await,
                _ => is_corrected(&demo, &bill, balance).await,
            }
            assert_eq!(says(&demo, bill.id).await, 2_500);
            pays(&demo, &bill, CHARGE, &[(right, 1_000)]).await;
            assert_eq!(figures(&demo, &bill).await, after, "{how}: {price}");
        }
    }
}

/// The days that a bill is about can be corrected without a word about its balance. It asks for the visits of these days
/// from then on, and for whatever it says besides them. What it says besides them can be for what was open before, but not for
/// a visit that comes after its last day.
#[tokio::test]
async fn a_bill_about_other_days_is_about_other_visits() {
    for is_later in [false, true] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 31_000).await;
        is_from_now(&demo, &bill).await;
        let [first, second] = one_of_each(&demo, &bill).await;
        let days = if is_later {
            json!({ "periodStart": bill.period_end })
        } else {
            json!({ "periodEnd": bill.period_start })
        };
        is_corrected(&demo, &bill, days).await;
        let of_the_second = if is_later { 9_600 } else { 0 };
        let open = 21_400 + of_the_second;
        assert_eq!(figures(&demo, &bill).await, (31_000, open));
        pays(&demo, &bill, CHARGE, &[(second, 9_600)]).await;
        let left = if is_later { 21_400 } else { 31_000 };
        assert_eq!(figures(&demo, &bill).await, (left, 21_400));
        pays(&demo, &bill, CHARGE, &[(first, 21_400)]).await;
        assert_eq!(figures(&demo, &bill).await, (left - 21_400, 0));
    }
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
    // The one about both visits goes on without the one that was cancelled.
    assert_eq!(all().await, (21_000, (21_000, 9_600)));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(all().await, (21_400, (21_400, 9_600)));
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

/// What somebody who takes a payment sees now, to be said with the payment later.
async fn is_open(demo: &Demo, bill: &Statement) -> Value {
    let lines = lines(&demo.signed_in_as("biller"), bill.id).await;
    json!([StillOpen::on(bill.id, &lines)])
}

/// A payment in cash for a charge that goes by this being open.
fn agreed_on(bill: &Statement, charge: Uuid, cents: i32, open: &Value) -> Value {
    paid_towards(bill, charge, cents, &json!({ "stillOpen": open }))
}

#[tokio::test]
async fn of_two_people_who_take_the_same_money_at_the_same_moment_one_is_told() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let (one, other) = (demo.signed_in_as("biller"), demo.signed_in_as("biller"));
    let open = is_open(&demo, &bill).await;
    let pays = || agreed_on(&bill, charge, 2_500, &open);
    let (first, second) = (pays(), pays());
    let practice = demo.open().await.unwrap();
    let this = Filter::default().is("id", bill.id);
    let on_paper = json!({ "deliveredVia": "PRINT" });
    practice
        .update::<Statement>(&this, &on_paper)
        .await
        .unwrap();
    let (first, second, ()) = tokio::join!(
        one.post(path::PAYMENTS, &first),
        other.post(path::PAYMENTS, &second),
        async {
            // Both are under way by then, and wait until the statement is free.
            tokio::time::sleep(Duration::from_millis(500)).await;
            practice.commit().await.unwrap();
        }
    );
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409], "{first}\n{second}");
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

#[tokio::test]
async fn a_payment_can_go_by_what_was_open_when_it_was_agreed_on() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let biller = demo.signed_in_as("biller");
    let takes = async |open: &Value| {
        let payment = agreed_on(&bill, charge, 500, open);
        let answer = biller.post(path::PAYMENTS, &payment).await;
        // Of one that is refused nothing stays behind.
        let address = path::payment(payment["id"].as_str().unwrap());
        let is_there = biller.get(&address).await.status == 200;
        assert_eq!(is_there, answer.status == 201, "{answer}");
        answer.status
    };
    let before = is_open(&demo, &bill).await;
    assert_eq!(takes(&before).await, 201);
    assert_eq!(takes(&before).await, 409);
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));

    // What is done later is open as well, although the balance does not ask for it.
    let before = is_open(&demo, &bill).await;
    let late = charged_late(&demo, charge, 1_000).await;
    assert_eq!(takes(&before).await, 409);
    let before = is_open(&demo, &bill).await;
    assert_eq!(takes(&before).await, 201);
    assert_eq!(figures(&demo, &bill).await, (1_500, 2_500));

    // One costs less by now and the other as much more. Nobody has agreed on that either.
    let before = is_open(&demo, &bill).await;
    has_price(&demo, charge, 4_000).await;
    has_price(&demo, late, 1_500).await;
    assert_eq!(figures(&demo, &bill).await.1, 2_500);
    assert_eq!(takes(&before).await, 409);
    assert_eq!(takes(&is_open(&demo, &bill).await).await, 201);
}

#[tokio::test]
async fn only_a_posted_payment_that_settles_goes_by_what_was_open() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let biller = demo.signed_in_as("biller");
    let open = is_open(&demo, &bill).await;
    for except in [json!({ "settles": false }), json!({ "status": "PENDING" })] {
        let payment = with(agreed_on(&bill, charge, 500, &open), &except);
        let answer = biller.post(path::PAYMENTS, &payment).await;
        assert_eq!(answer.status, 422, "{answer}");
        assert!(answer.to_string().contains("stillOpen"), "{answer}");
    }
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
}

#[tokio::test]
async fn nobody_pays_for_a_statement_that_has_been_given_up_since() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    let open = is_open(&demo, &bill).await;
    let given_up = json!({ "status": "WRITTEN_OFF" });
    alter::<Statement>(&demo, &Filter::default().is("id", bill.id), given_up).await;
    let payment = agreed_on(&bill, charge, 500, &open);
    let answer = demo
        .signed_in_as("biller")
        .post(path::PAYMENTS, &payment)
        .await;
    assert_eq!(answer.status, 409, "{answer}");
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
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
