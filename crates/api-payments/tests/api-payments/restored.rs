//! A service is taken off a visit after the patient was told what it costs. When it is restored it is the same as before then,
//! and so is the statement. Everything else that comes in is new to them, also the same service once more.

use std::{iter::once, time::Duration};

use openrunic_api_core::testing::Demo;
use openrunic_api_payments::path;
use openrunic_database::{
    Filter,
    tables::financial::{ChargeItem, Statement},
};
use serde_json::json;
use tokio::time::sleep;
use uuid::Uuid;

use crate::{
    bills::{
        CHARGE, CLAIM, a_day_with, also_done, another, both_charges, charged_late, figures,
        gets_back, has_price, insurer_pays, is_claimed, is_corrected, is_decided, is_from_now,
        is_given_up, is_recorded, is_reminded, is_restored, is_voided, pays, says,
    },
    own_day::{DAY, has_copay, is_void},
    parts::takes,
    support::{
        Step, becomes, clinic_day, days_ago, entries, noted, owed, paid_towards, row,
        twenty_five_dollars, with,
    },
};

/// Another service comes in late, before the one is taken off or after that. It was never on the bill, so nobody is asked for
/// it there, whatever is paid and given back. The same service once more is another one as well: only somebody who was there
/// knows whether it was given twice.
#[tokio::test]
async fn another_service_does_not_take_the_place_of_one_that_is_gone() {
    let services = [
        (json!({}), path::refund_payment as Step),
        (
            json!({ "code": "DEMO-VACCINE-1", "display": "Giving a vaccine" }),
            path::void_payment,
        ),
        // It has the same number in another list of services.
        (
            json!({ "codeSystem": "http://example.invalid/fs/other-procedures" }),
            path::refund_payment,
        ),
    ];
    for (service, take_back) in services {
        for comes_first in [false, true] {
            let demo = clinic_day().await;
            let bill = owed(&demo, 7_500).await;
            is_from_now(&demo, &bill).await;
            let [stays, goes] = both_charges(&demo, &bill).await;
            if !comes_first {
                is_voided(&demo, goes).await;
            }
            let late = also_done(&demo, goes, 3_000, service.clone()).await;
            if comes_first {
                is_voided(&demo, goes).await;
            }
            assert_eq!(figures(&demo, &bill).await, (7_500, 8_300));

            let first = pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
            assert_eq!(figures(&demo, &bill).await, (5_000, 8_000));
            let some = pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
            assert_eq!(figures(&demo, &bill).await, (5_000, 7_000));
            let rest = pays(&demo, &bill, CHARGE, &[(late, 2_000)]).await;
            assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
            for (payment, open) in [(some, 6_000), (rest, 8_000)] {
                gets_back(&demo, payment, take_back).await;
                assert_eq!(figures(&demo, &bill).await, (5_000, open));
            }
            gets_back(&demo, first, take_back).await;
            assert_eq!(figures(&demo, &bill).await, (5_300, 8_300));
            pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
            assert_eq!(figures(&demo, &bill).await, (0, 3_000));
        }
    }
}

/// They had paid for the service that is gone. That has paid for the rest of what the bill asks for, and not for what came in
/// late, also when that is the same service once more.
#[tokio::test]
async fn what_was_paid_for_a_service_that_is_gone_does_not_pay_for_another_one() {
    for late in [json!({}), json!({ "code": "DEMO-VACCINE-1" })] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        let [stays, goes] = both_charges(&demo, &bill).await;
        let paid = pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
        is_voided(&demo, goes).await;
        also_done(&demo, goes, 3_000, late).await;
        pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (3_000, 6_000));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (5_200, 8_200));
    }
}

/// A service is taken off by mistake and restored, and somebody pays in between. The same service was given once more, and that
/// came in late. The bill asks for the first one as before, and never for the second one.
#[tokio::test]
async fn a_service_that_is_restored_is_on_a_bill_as_before() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    let late = charged_late(&demo, goes, 3_000).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 8_000));

    is_restored(&demo, goes).await;
    assert_eq!(figures(&demo, &bill).await, (7_200, 10_200));
    let some = pays(&demo, &bill, CHARGE, &[(goes, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (6_200, 9_200));
    let rest = pays(&demo, &bill, CHARGE, &[(goes, 1_200)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 8_000));
    let other = pays(&demo, &bill, CHARGE, &[(late, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 7_500));
    for (payment, take_back, says) in [
        (some, path::refund_payment as Step, (6_000, 8_500)),
        (rest, path::void_payment, (7_200, 9_700)),
        (other, path::refund_payment, (7_200, 10_200)),
    ] {
        gets_back(&demo, payment, take_back).await;
        assert_eq!(figures(&demo, &bill).await, says);
    }
}

/// They pay all that is left while a service is gone, so nobody reminds them any more. When it is restored the bill says at once
/// what it comes to, and somebody can ask for it.
#[tokio::test]
async fn a_bill_that_was_paid_asks_again_for_a_service_that_is_restored() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
    is_restored(&demo, goes).await;
    assert_eq!(figures(&demo, &bill).await, (2_200, 2_200));
    takes(&demo, &bill, 2_200).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// A price is too low for a while, and they pay what is left in the meantime. Once it is corrected the bill asks for the rest,
/// and for no more than they were told. What costs less waits for a payment.
#[tokio::test]
async fn a_bill_that_was_paid_asks_again_for_a_price_that_is_corrected() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, costs] = both_charges(&demo, &bill).await;
    has_price(&demo, costs, 200).await;
    assert_eq!(figures(&demo, &bill).await, (7_500, 5_500));
    let parts = [(stays, 5_300), (costs, 200)];
    pays(&demo, &bill, CHARGE, &parts).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
    for (price, says, open) in [
        (700, 500, 500),
        (3_000, 2_000, 2_800),
        (2_100, 2_000, 1_900),
    ] {
        has_price(&demo, costs, price).await;
        assert_eq!(figures(&demo, &bill).await, (says, open), "{price}");
    }
}

/// More than one thing can be wrong around a payment. Whatever comes back is on the bill again, in whatever order somebody
/// notices it, and also when they had paid too much for the rest in the meantime.
#[tokio::test]
async fn whatever_comes_back_is_on_a_bill_again() {
    let paid_without = async |demo: &Demo| {
        let bill = owed(demo, 7_500).await;
        is_from_now(demo, &bill).await;
        let [stays, goes] = both_charges(demo, &bill).await;
        is_voided(demo, goes).await;
        pays(demo, &bill, CHARGE, &[(stays, 5_300)]).await;
        assert_eq!(figures(demo, &bill).await, (0, 0));
        (bill, stays, goes)
    };

    // The other one is taken off as well, and that was a mistake too.
    for is_first in [true, false] {
        let demo = clinic_day().await;
        let (bill, stays, goes) = paid_without(&demo).await;
        is_voided(&demo, stays).await;
        let back = if is_first {
            [stays, goes]
        } else {
            [goes, stays]
        };
        for charge in back {
            is_restored(&demo, charge).await;
        }
        assert_eq!(figures(&demo, &bill).await, (2_200, 2_200), "{is_first}");
    }

    // The other one turns out to cost 3 dollars less, or the practice gives up 3 dollars of it and does not tell the bill.
    for costs_less in [true, false] {
        let demo = clinic_day().await;
        let (bill, stays, goes) = paid_without(&demo).await;
        if costs_less {
            has_price(&demo, stays, 7_500).await;
        } else {
            let gives_up = json!({ "source": "ADJUSTMENT", "settles": false });
            let gives_up = paid_towards(&bill, stays, 300, &gives_up);
            is_recorded(&demo, &gives_up).await;
        }
        assert_eq!(figures(&demo, &bill).await, (0, -300));
        is_restored(&demo, goes).await;
        assert_eq!(figures(&demo, &bill).await, (1_900, 1_900), "{costs_less}");
    }

    // A price is too low, and then it is corrected to one that is still lower.
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, costs] = both_charges(&demo, &bill).await;
    has_price(&demo, costs, 200).await;
    let parts = [(stays, 5_300), (costs, 200)];
    pays(&demo, &bill, CHARGE, &parts).await;
    for (price, says) in [(100, (0, -100)), (2_200, (2_000, 2_000))] {
        has_price(&demo, costs, price).await;
        assert_eq!(figures(&demo, &bill).await, says);
    }
}

/// They pay the copay ahead while another service is gone, and the insurer leaves less than that to them. What is too much has
/// paid a part of the other service once it is restored.
#[tokio::test]
async fn what_comes_back_after_a_decision_is_on_the_bill_again() {
    let demo = clinic_day().await;
    let (about, [charge, goes]) = a_day_with(&demo, DAY, [12_000, 700]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    has_copay(&demo, claim, 2_500).await;
    let bill = another(&demo, &about, 3_200, json!({})).await;
    is_voided(&demo, goes).await;
    takes(&demo, &bill, 2_500).await;
    assert_eq!(says(&demo, bill.id).await, 0);
    is_decided(&demo, claim, 2_000).await;
    is_restored(&demo, goes).await;
    assert_eq!(figures(&demo, &bill).await, (200, 200));
}

/// A bill goes up by what comes back and by nothing else. What has become of a payment is told by whoever records it, and nobody
/// asks for anything on a bill that the practice has written off.
#[tokio::test]
async fn a_bill_goes_up_by_what_comes_back_alone() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    is_voided(&demo, goes).await;
    let paid = pays(&demo, &bill, CHARGE, &[(stays, 1_000)]).await;
    let apart = path::refund_payment(paid);
    let answer = demo.signed_in_as("biller").post(&apart, &json!({})).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(figures(&demo, &bill).await, (4_300, 5_300));
    is_restored(&demo, goes).await;
    assert_eq!(figures(&demo, &bill).await, (6_500, 7_500));
    // The patient was told that it costs 22 dollars.
    has_price(&demo, goes, 2_300).await;
    assert_eq!(figures(&demo, &bill).await, (6_500, 7_600));

    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
    let gives_up = path::write_off_statement(bill.id);
    let why = json!({ "reason": "Uncollectable." });
    let answer = demo.signed_in_as("biller").post(&gives_up, &why).await;
    assert_eq!(answer.status, 200, "{answer}");
    is_restored(&demo, goes).await;
    assert_eq!(says(&demo, bill.id).await, 5_000);
}

/// They had paid for it, all or a part. As long as it is gone that has paid for the rest of the visit, and when it is restored
/// it is for that service again.
#[tokio::test]
async fn what_was_paid_for_a_service_is_for_it_again_when_it_is_restored() {
    for cents in [1_000, 2_200] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        let [stays, goes] = both_charges(&demo, &bill).await;
        let paid = pays(&demo, &bill, CHARGE, &[(goes, cents)]).await;
        is_voided(&demo, goes).await;
        pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
        let left = 5_200 - cents;
        assert_eq!(figures(&demo, &bill).await, (left, left.into()));

        is_restored(&demo, goes).await;
        let left = 7_400 - cents;
        assert_eq!(figures(&demo, &bill).await, (left, left.into()));
        pays(&demo, &bill, CHARGE, &[(stays, 200)]).await;
        let left = 7_200 - cents;
        assert_eq!(figures(&demo, &bill).await, (left, left.into()));
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (7_200, 7_200));
    }
}

/// The same with a service that came in late, so the bill never asked for it. When it is entered once more instead, that is
/// another service, and nobody has paid for that one.
#[tokio::test]
async fn what_was_paid_for_a_late_service_is_for_it_again_when_it_is_restored() {
    for is_back in [true, false] {
        let demo = clinic_day().await;
        let (bill, told) = twenty_five_dollars(&demo).await;
        is_from_now(&demo, &bill).await;
        let vaccine = json!({ "code": "DEMO-VACCINE-1" });
        let late = also_done(&demo, told, 1_000, vaccine).await;
        pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
        is_voided(&demo, late).await;
        pays(&demo, &bill, CHARGE, &[(told, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 1_000));

        let left = if is_back {
            is_restored(&demo, late).await;
            2_000
        } else {
            charged_late(&demo, late, 1_000).await;
            1_000
        };
        assert_eq!(figures(&demo, &bill).await, (left, 2_000));
        pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (left - 100, 1_900));
    }
}

/// The practice has asked for less for a service. That is off the bill again as soon as the service is restored.
#[tokio::test]
async fn what_was_given_up_for_a_service_is_off_it_again_when_it_is_restored() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    is_given_up(&demo, &bill, CHARGE, goes, 500).await;
    assert_eq!(figures(&demo, &bill).await, (7_000, 7_000));
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
    is_restored(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (6_600, 6_600));
}

/// The bill asks for what a claim has left to the patient. The claim is voided, and one of the services on it is taken off. All
/// that is left of it counts up to what they were told about the claim, and that is no more when the service is restored. The
/// same service once more is new to them.
#[tokio::test]
async fn a_service_from_a_claim_counts_with_the_others_when_it_is_restored() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[stays, goes]).await;
    is_decided(&demo, claim, 4_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 1_500 })).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_000, 4_800));

    is_restored(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(goes, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (700, 6_700));
    let late = charged_late(&demo, goes, 2_600).await;
    pays(&demo, &bill, CHARGE, &[(late, 600)]).await;
    assert_eq!(figures(&demo, &bill).await, (700, 8_700));
    pays(&demo, &bill, CHARGE, &[(stays, 700)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 8_000));
}

/// A reminder goes out while a service is gone, and somebody says the balance once more in the same way. Then they are told
/// about the visit without it, so it is new to them when it is restored. What they had paid for it has paid for the rest by
/// then. Without a reminder the bill asks for it again.
#[tokio::test]
async fn a_service_that_is_restored_after_a_reminder_waits_for_the_next_bill() {
    for (how, is_paid_first) in [
        ("reminder", false),
        ("reminder", true),
        ("said again", false),
        ("nothing", false),
    ] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let is_due = json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) });
        let [stays, goes] = both_charges(&demo, &like).await;
        let pays_for_it = async || pays(&demo, &like, CHARGE, &[(goes, 1_000)]).await;
        let (bill, paid) = if is_paid_first {
            let paid = pays_for_it().await;
            (another(&demo, &like, 6_500, is_due).await, paid)
        } else {
            let bill = another(&demo, &like, 7_500, is_due).await;
            (bill, pays_for_it().await)
        };
        is_voided(&demo, goes).await;
        pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (4_200, 4_200));
        match how {
            "reminder" => is_reminded(&demo, &bill, json!({})).await,
            "said again" => is_corrected(&demo, &bill, json!({ "balanceCents": 4_200 })).await,
            _ => {}
        }
        let asked = row::<Statement>(&demo, bill.id).await.asked.unwrap();
        let mut visits = asked.visits.values();
        assert!(visits.all(|visit| visit.paid.is_disjoint(&visit.for_others)));

        is_restored(&demo, goes).await;
        let new = if how == "nothing" { 0 } else { 2_200 };
        let left = 6_400 - new;
        assert_eq!(figures(&demo, &bill).await, (left, 6_400), "{how}");
        pays(&demo, &bill, CHARGE, &[(stays, 200)]).await;
        let left = left - 200;
        assert_eq!(figures(&demo, &bill).await, (left, 6_200), "{how}");
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (left + 1_000, 7_200), "{how}");
        pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 5_000), "{how}");
    }
}

/// They have paid for something that came in late. That is gone, so it has paid for the rest, and a payment has brought the bill up
/// to date with it. Then a service is gone by mistake, and a reminder asks for all that is left. So the service is on it again
/// when it is restored.
#[tokio::test]
async fn a_reminder_that_asks_for_all_that_is_left_is_about_all_of_that() {
    let demo = clinic_day().await;
    let (about, [stays, goes]) = a_day_with(&demo, DAY, [5_300, 2_200]).await;
    let is_due = json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) });
    let bill = another(&demo, &about, 7_500, is_due).await;
    let late = charged_late(&demo, stays, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
    is_voided(&demo, late).await;
    pays(&demo, &bill, CHARGE, &[(stays, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (6_000, 6_000));

    is_voided(&demo, goes).await;
    is_reminded(&demo, &bill, json!({})).await;
    is_restored(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 3_800)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_200, 2_200));
}

/// Something on a bill is gone or costs less by mistake. Nobody pays, and a reminder asks for all of it once more. So all of it is
/// on the bill when the mistake is corrected, as it is without the reminder. The bill may have let them off 5 dollars.
#[tokio::test]
async fn a_reminder_that_asks_for_all_of_it_is_about_all_of_it() {
    for how in ["voided", "priced", "decided"] {
        for (is_reminded_of_it, let_off) in [(false, 0), (true, 0), (true, 500)] {
            let demo = clinic_day().await;
            let (about, [stays, wrong]) = a_day_with(&demo, DAY, [5_300, 2_200]).await;
            let claim = if how == "decided" {
                is_claimed(&demo, &[wrong]).await
            } else {
                Uuid::nil()
            };
            let costs = async |cents: i32| match (how, cents) {
                ("voided", 200) => is_voided(&demo, wrong).await,
                ("voided", _) => is_restored(&demo, wrong).await,
                ("priced", _) => has_price(&demo, wrong, cents).await,
                _ => is_decided(&demo, claim, cents).await,
            };
            if how == "decided" {
                costs(2_200).await;
            }
            let is_due = json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) });
            let bill = another(&demo, &about, 7_500 - let_off, is_due).await;
            costs(200).await;
            if is_reminded_of_it {
                is_reminded(&demo, &bill, json!({})).await;
            }
            costs(2_200).await;
            assert_eq!(figures(&demo, &bill).await, (7_500 - let_off, 7_500));
            pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
            let left = (2_200 - let_off, 2_200);
            assert_eq!(figures(&demo, &bill).await, left, "{how} {let_off}");
        }
    }
}

/// A service is gone by mistake when a reminder goes out, and something else is not as they were told either. The reminder is not
/// about that service all the same. So it waits for the next bill when it is restored, and whoever pays what the reminder says
/// has settled it.
#[tokio::test]
async fn a_reminder_is_not_about_what_is_gone_whatever_else_has_changed() {
    let is_due = json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) });

    // The other service costs half a dollar less by now. The one with the mistake was 22 dollars, less what the practice had given up
    // of it before the bill.
    for (how, given_up, by_mistake) in [
        ("voided", 0, 0),
        ("priced", 0, 200),
        ("priced", 300, 2_100),
        ("decided", 0, 200),
        ("decided", 300, 2_100),
    ] {
        let demo = clinic_day().await;
        let (about, [stays, goes]) = a_day_with(&demo, DAY, [5_300, 2_200]).await;
        let (what, id) = if how == "decided" {
            let claim = is_claimed(&demo, &[goes]).await;
            is_decided(&demo, claim, 2_200).await;
            (CLAIM, claim)
        } else {
            (CHARGE, goes)
        };
        if given_up > 0 {
            is_given_up(&demo, &about, what, id, given_up).await;
        }
        let bill = another(&demo, &about, 7_500 - given_up, is_due.clone()).await;
        match how {
            "voided" => is_voided(&demo, goes).await,
            "priced" => has_price(&demo, goes, by_mistake).await,
            _ => is_decided(&demo, id, by_mistake).await,
        }
        pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
        let left = 5_000 + by_mistake - given_up;
        assert_eq!(says(&demo, bill.id).await, left, "{how} {given_up}");
        has_price(&demo, stays, 5_250).await;
        is_reminded(&demo, &bill, json!({})).await;
        match how {
            "voided" => is_restored(&demo, goes).await,
            "priced" => has_price(&demo, goes, 2_200).await,
            _ => is_decided(&demo, id, 2_200).await,
        }
        let open = 4_950 + 2_200 - i64::from(given_up);
        assert_eq!(
            figures(&demo, &bill).await,
            (left, open),
            "{how} {given_up}"
        );
        takes(&demo, &bill, left).await;
        let rest = open - i64::from(left);
        assert_eq!(figures(&demo, &bill).await, (0, rest), "{how} {given_up}");
    }

    // They had paid half of it, and another service has come in late on one of the two days. What they had paid is there for that
    // one when it is on the same day, and is off the bill when it is not. The bill may have let them off 3 dollars.
    for (is_same_day, left) in [(true, 3_000), (false, 2_000)] {
        for let_off in [0, 300] {
            let demo = clinic_day().await;
            let (first, [stays]) = a_day_with(&demo, "2026-01-10", [4_000]).await;
            let (second, [goes, _]) = a_day_with(&demo, "2026-01-12", [3_000, 500]).await;
            pays(&demo, &first, CHARGE, &[(goes, 1_500)]).await;
            let both = json!({ "periodStart": first.period_start, "periodEnd": second.period_end });
            let both = with(is_due.clone(), &both);
            let bill = another(&demo, &first, 6_000 - let_off, both).await;
            charged_late(&demo, if is_same_day { goes } else { stays }, 3_000).await;
            is_voided(&demo, goes).await;
            pays(&demo, &bill, CHARGE, &[(stays, 1_000)]).await;
            assert_eq!(says(&demo, bill.id).await, left);
            is_reminded(&demo, &bill, json!({})).await;
            is_restored(&demo, goes).await;
            assert_eq!(figures(&demo, &bill).await, (left, 8_000), "{let_off}");
            pays(&demo, &bill, CHARGE, &[(stays, left)]).await;
            assert_eq!(figures(&demo, &bill).await, (0, i64::from(8_000 - left)));
        }
    }
}

/// The same service was done twice, and an insurer had still to decide about one of them when the patient was told about the
/// other one. When that is taken off, the first one does not take its place.
#[tokio::test]
async fn what_was_there_already_takes_the_place_of_nothing() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    let waits = charged_late(&demo, goes, 1_000).await;
    let claim = is_claimed(&demo, &[waits]).await;
    is_from_now(&demo, &bill).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 6_000));
    pays(&demo, &bill, CHARGE, &[(waits, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
}

/// A service costs less by now, and another one has come in late. Both went to an insurer on one claim, and that was voided. The
/// patient was never told about the claim, so the late service does not make up for the lower price, whoever has paid something
/// for the claim. What the patient has paid is for what the bill asks for.
#[tokio::test]
async fn a_claim_that_nobody_was_told_about_does_not_tie_its_services_together() {
    for payer in ["nobody", "insurer", "patient"] {
        let demo = clinic_day().await;
        let (bill, told) = twenty_five_dollars(&demo).await;
        is_from_now(&demo, &bill).await;
        let vaccine = json!({ "code": "DEMO-VACCINE-1" });
        let late = also_done(&demo, told, 3_000, vaccine).await;
        let claim = is_claimed(&demo, &[told, late]).await;
        is_decided(&demo, claim, 6_500).await;
        if payer == "insurer" {
            insurer_pays(&demo, &bill, CLAIM, claim, 1_000).await;
        }
        if payer == "patient" {
            let paid = pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
            becomes(&demo, claim, json!({ "status": "VOID" })).await;
            has_price(&demo, told, 3_500).await;
            pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
            assert_eq!(figures(&demo, &bill).await, (900, 3_900));
            gets_back(&demo, paid, path::refund_payment).await;
        } else {
            becomes(&demo, claim, json!({ "status": "VOID" })).await;
            has_price(&demo, told, 3_500).await;
            pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
        }
        assert_eq!(figures(&demo, &bill).await, (1_400, 4_400), "{payer}");
        pays(&demo, &bill, CHARGE, &[(told, 1_400)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 3_000), "{payer}");
    }
}

/// A vaccine comes in late, and it is taken off and entered again. It goes out on one claim with what the bill asks for, and
/// then a second one is given. Nobody was told about any of them, so the second one is not on the bill because of the first.
#[tokio::test]
async fn a_late_service_that_is_entered_again_brings_no_other_one_onto_a_bill() {
    let demo = clinic_day().await;
    let (bill, told) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    let vaccine = json!({ "code": "DEMO-VACCINE-1" });
    let wrong = also_done(&demo, told, 3_000, vaccine).await;
    is_voided(&demo, wrong).await;
    let first = charged_late(&demo, wrong, 3_000).await;
    let claim = is_claimed(&demo, &[told, first]).await;
    // They had paid the 20 dollars that the insurer leaves to them.
    is_decided(&demo, claim, 2_000).await;
    let second = charged_late(&demo, wrong, 3_000).await;
    pays(&demo, &bill, CHARGE, &[(second, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 2_900));
}

/// Somebody takes a payment for a service while somebody else changes it. A payment holds the statements first and names the
/// service after that. Whoever changes the service does it in the same order, so neither has what the other one waits for.
#[tokio::test]
async fn whoever_changes_a_service_is_not_in_the_way_of_a_payment_for_it() {
    for is_gone in [false, true] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        is_from_now(&demo, &bill).await;
        let [_, changes] = both_charges(&demo, &bill).await;
        if is_gone {
            is_voided(&demo, changes).await;
        }
        let payment = demo.open().await.unwrap();
        let theirs = Filter::default().is("id", bill.id);
        assert!(payment.hold::<Statement>(&theirs).await.unwrap().is_some());
        let changed = async {
            if is_gone {
                is_restored(&demo, changes).await;
            } else {
                has_price(&demo, changes, 2_300).await;
            }
        };
        tokio::join!(changed, async {
            // Whoever changes it has found the statement by then and waits.
            sleep(Duration::from_millis(500)).await;
            let service = Filter::default().is("id", changes);
            let held = payment.hold::<ChargeItem>(&service).await;
            assert!(held.unwrap().is_some(), "{is_gone}");
            payment.commit().await.unwrap();
        });
    }
}

/// They paid too much for the only service of a visit, which is taken off then. The practice says once more how much it owes them,
/// and gives that back. The bill knows what that was for, so it does not go on saying the same. Neither does it when it asked for
/// what a claim had left to them, and that is void as well.
#[tokio::test]
async fn a_bill_knows_what_a_credit_was_for_when_nothing_is_left_of_the_visit() {
    let (corrects, follows) = ("priorClaimId", "secondaryOfId");
    for links in [
        None,
        Some(vec![]),
        Some(vec![corrects]),
        Some(vec![follows]),
        Some(vec![corrects, follows]),
    ] {
        for (is_said_again, all_go) in [(false, false), (true, false), (true, true)] {
            let demo = clinic_day().await;
            let (like, [service]) = a_day_with(&demo, DAY, [1_000]).await;
            let mut claims = Vec::new();
            for link in links.iter().flat_map(|links| once(&"").chain(links)) {
                let claim = is_claimed(&demo, &[service]).await;
                if let Some(first) = claims.first() {
                    becomes(&demo, claim, json!({ *link: first })).await;
                }
                is_decided(
                    &demo,
                    claim,
                    600 - 100 * i32::try_from(claims.len()).unwrap(),
                )
                .await;
                claims.push(claim);
            }
            let left_by = |claims: usize| match claims {
                0 => 1_000,
                these => 700 - 100 * i32::try_from(these).unwrap(),
            };
            let asks = left_by(claims.len());
            let bill = another(&demo, &like, asks, json!({})).await;
            assert_eq!(figures(&demo, &bill).await, (asks, asks.into()));
            pays(&demo, &bill, CHARGE, &[(service, asks)]).await;
            let too_much = pays(&demo, &bill, CHARGE, &[(service, 200)]).await;

            let stay = if all_go {
                0
            } else {
                claims.len().saturating_sub(1)
            };
            for gone in claims.split_off(stay) {
                is_void(&demo, gone).await;
            }
            is_voided(&demo, service).await;
            if is_said_again {
                is_corrected(&demo, &bill, json!({ "balanceCents": -200 })).await;
            }
            assert_eq!(figures(&demo, &bill).await, (-200, 0), "{links:?}");
            gets_back(&demo, too_much, path::refund_payment).await;
            assert_eq!(figures(&demo, &bill).await, (0, 0), "{links:?}");
            // It was taken off by mistake. What it costs without that claim is more, and nobody has told them that.
            is_restored(&demo, service).await;
            let more = i64::from(left_by(claims.len()) - asks);
            assert_eq!(figures(&demo, &bill).await, (0, more), "{links:?}");
        }
    }
}

/// A claim is void when a reminder goes out, and what the bill says is not what was told at first. That claim has nothing to do
/// with it when nobody was told about it, and neither when its service has gone out on another one since. So a service that was
/// gone by then waits for the next bill.
#[tokio::test]
async fn a_reminder_is_about_no_other_claim_that_is_gone() {
    // The insurer had left nothing to them, and the practice has given up a part of the claim nevertheless.
    let demo = clinic_day().await;
    let (like, [service]) = a_day_with(&demo, DAY, [4_500]).await;
    is_recorded(&demo, &paid_towards(&like, service, 300, &json!({}))).await;
    let bill = another(&demo, &like, 4_200, json!({})).await;
    let claim = is_claimed(&demo, &[service]).await;
    is_decided(&demo, claim, 0).await;
    is_given_up(&demo, &bill, CLAIM, claim, 100).await;
    assert_eq!(says(&demo, bill.id).await, -300);
    is_void(&demo, claim).await;
    is_voided(&demo, service).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": -300 })).await;
    is_restored(&demo, service).await;
    assert_eq!(figures(&demo, &bill).await, (-300, 4_200));

    // They have paid the whole price of the first service by themselves before that goes to an insurer once more.
    let demo = clinic_day().await;
    let (like, [paid, gone]) = a_day_with(&demo, DAY, [4_500, 2_200]).await;
    let claim = is_claimed(&demo, &[paid]).await;
    is_decided(&demo, claim, 600).await;
    let bill = another(&demo, &like, 2_800, json!({})).await;
    is_voided(&demo, gone).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(paid, 4_500)]).await;
    is_given_up(&demo, &bill, CHARGE, paid, 300).await;
    assert_eq!(says(&demo, bill.id).await, -300);
    is_claimed(&demo, &[paid]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": -300 })).await;
    is_restored(&demo, gone).await;
    assert_eq!(says(&demo, bill.id).await, -300);
}

/// What a statement asks for is worked out from the whole account. Nobody is shown that, so nobody is said to have read it.
#[tokio::test]
async fn whoever_changes_a_balance_has_not_read_the_whole_account() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    let read = async || {
        let entries = entries(&demo, "phi.read").await;
        let mut read = Vec::new();
        for entry in &entries {
            for target in noted(entry)["targets"].as_array().unwrap() {
                read.push(target["type"].as_str().unwrap().to_owned());
            }
        }
        read
    };
    let mut before = read().await.len();
    let mut news = async || {
        let news = read().await.split_off(before);
        before += news.len();
        news
    };

    for cents in [7_400, 7_500, 7_500] {
        is_corrected(&demo, &bill, json!({ "balanceCents": cents })).await;
        assert_eq!(news().await, ["Statement"]);
    }
    let paid = pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
    assert_eq!(news().await, [""; 0]);
    has_price(&demo, goes, 2_300).await;
    assert_eq!(news().await, ["ChargeItem"]);
    is_voided(&demo, goes).await;
    assert_eq!(news().await, ["ChargeItem"]);
    is_restored(&demo, goes).await;
    assert_eq!(news().await, ["ChargeItem"]);
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(news().await, ["Payment", "PaymentAllocation"]);
}
