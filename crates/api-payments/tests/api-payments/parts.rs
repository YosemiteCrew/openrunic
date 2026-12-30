//! In which order a payment pays what is open: first what the statement asks for, and then what has come in since. So whoever
//! pays what the letter says has paid the letter.

use openrunic_api_core::testing::Demo;
use openrunic_api_payments::path;
use openrunic_database::tables::financial::{ChargeItem, Statement};
use openrunic_schema::Day;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bills::{
        CHARGE, CLAIM, a_day_with, also_done, another, both_charges, charged_late, figures,
        gets_back, has_price, is_changed, is_claimed, is_corrected, is_decided, is_from_now,
        is_given_up, is_recorded, is_restored, is_voided, made_before, one_of_each, pays, says,
    },
    older::{is_entered, made},
    support::{
        becomes, clinic_day, days_ago, line, lines, owed, paid_towards, row, twenty_five_dollars,
    },
};

/// What is open on the only visit of a bill, one after the other: what it is, which one, and how much.
pub async fn open(demo: &Demo, bill: &Statement) -> Vec<(&'static str, Uuid, i64)> {
    let parts = line(demo, bill).await.open.into_iter();
    let named = parts.map(|part| {
        let cents = part.outstanding_cents;
        match (part.claim_id, part.charge_item_id) {
            (Some(claim), None) => (CLAIM, claim, cents),
            (None, Some(charge)) => (CHARGE, charge, cents),
            neither_or_both => panic!("{neither_or_both:?}"),
        }
    });
    named.collect()
}

/// Pays so much for the visit, as the desk does: for one thing after the other, and for none of them more than is open on it.
pub async fn takes(demo: &Demo, bill: &Statement, cents: i32) {
    let mut left = cents;
    let mut parts: Vec<Value> = Vec::new();
    for (what, id, open) in open(demo, bill).await {
        let part = left.min(open.try_into().unwrap());
        if part > 0 {
            left -= part;
            parts.push(json!({ "patientId": bill.patient_id, what: id, "amountCents": part }));
        }
    }
    assert_eq!(left, 0);
    let parts = json!({ "allocations": parts });
    is_recorded(demo, &paid_towards(bill, Uuid::nil(), cents, &parts)).await;
}

/// An insurer decides about one of two services after the patient was told about the other one. They pay what they were told.
#[tokio::test]
async fn a_claim_that_was_decided_since_is_paid_last() {
    for is_older in [false, true] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let [told, other] = both_charges(&demo, &like).await;
        let claim = is_claimed(&demo, &[other]).await;
        let bill = if is_older {
            becomes(&demo, claim, json!({ "createdAt": days_ago(5) })).await;
            is_entered(&demo, claim, "SUBMITTED", 5, 5).await;
            is_entered(&demo, claim, "PAID", 1, 1).await;
            made(&demo, &like, 3, json!({ "balanceCents": 5_300 })).await
        } else {
            is_corrected(&demo, &like, json!({ "balanceCents": 5_300 })).await;
            like
        };
        assert_eq!(open(&demo, &bill).await, [(CHARGE, told, 5_300)]);
        is_decided(&demo, claim, 1_500).await;
        let after = [(CHARGE, told, 5_300), (CLAIM, claim, 1_500)];
        assert_eq!(open(&demo, &bill).await, after);

        takes(&demo, &bill, 300).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 6_500), "{is_older}");
        takes(&demo, &bill, 5_000).await;
        assert_eq!(figures(&demo, &bill).await, (0, 1_500), "{is_older}");
        assert_eq!(open(&demo, &bill).await, [(CLAIM, claim, 1_500)]);
    }
}

/// The first of two services costs more by now. What the price was before is paid first, then the other service, and then the
/// difference.
#[tokio::test]
async fn what_a_new_price_adds_is_paid_last() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [first, second] = both_charges(&demo, &bill).await;
    has_price(&demo, first, 8_500).await;
    let parts = [
        (CHARGE, first, 5_300),
        (CHARGE, second, 2_200),
        (CHARGE, first, 700),
    ];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 6_000).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 2_200));
    takes(&demo, &bill, 1_500).await;
    assert_eq!(figures(&demo, &bill).await, (0, 700));
    // With nothing else in between it is there once.
    has_price(&demo, second, 2_600).await;
    has_price(&demo, first, 7_800).await;
    assert_eq!(open(&demo, &bill).await, [(CHARGE, second, 400)]);
}

/// A service comes in late and belongs to a day before the others.
#[tokio::test]
async fn what_came_in_late_is_paid_last() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [first, second] = both_charges(&demo, &bill).await;
    let late = charged_late(&demo, first, 1_000).await;
    let day = row::<ChargeItem>(&demo, first).await.service_date;
    let before = Day::from(day.yesterday().unwrap());
    is_changed(&demo, late, json!({ "serviceDate": before })).await;
    let parts = [
        (CHARGE, first, 5_300),
        (CHARGE, second, 2_200),
        (CHARGE, late, 1_000),
    ];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 7_500).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_000));
}

/// They have paid a part of a claim, and the claim is voided. Their money is with the service that was on it.
#[tokio::test]
async fn money_for_a_claim_stays_with_what_was_on_it() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [first, second] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[second]).await;
    is_decided(&demo, claim, 1_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 6_300 })).await;
    pays(&demo, &bill, CLAIM, &[(claim, 400)]).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let parts = [(CHARGE, first, 5_300), (CHARGE, second, 1_800)];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 5_900).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_200));
}

/// They were told about two services on one claim together, and have paid a part of it. When it is voided, that part is paid of
/// the first service.
#[tokio::test]
async fn what_was_paid_for_a_claim_is_off_the_first_service_on_it() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, "2026-01-10", [1_000, 1_000]).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_decided(&demo, claim, 1_500).await;
    let bill = another(&demo, &about, 1_500, json!({})).await;
    pays(&demo, &bill, CLAIM, &[(claim, 400)]).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let parts = [(CHARGE, first, 600), (CHARGE, second, 1_000)];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 1_100).await;
    assert_eq!(figures(&demo, &bill).await, (0, 500));
}

/// They paid for a claim that came in late, and it is voided. One of the services on it is on the bill and costs more by now. That
/// is paid before the other one, about which nobody told them anything.
#[tokio::test]
async fn what_a_service_costs_more_by_now_is_paid_before_a_new_one() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, "2026-01-10", [2_500]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    has_price(&demo, told, 3_000).await;
    let late = charged_late(&demo, told, 2_000).await;
    let claim = is_claimed(&demo, &[told, late]).await;
    is_decided(&demo, claim, 5_000).await;
    pays(&demo, &bill, CLAIM, &[(claim, 2_700)]).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let parts = [(CHARGE, told, 300), (CHARGE, late, 2_000)];
    assert_eq!(open(&demo, &bill).await, parts);
}

/// A claim for two services is voided, and both cost less by now. They pay more for the first one than that, and what is left
/// of it is for the second one, before what the bill asks for beside the claim.
#[tokio::test]
async fn what_is_open_of_a_voided_claim_is_asked_for_on_the_service_that_costs_something() {
    let demo = clinic_day().await;
    let prices = [5_300, 2_200, 1_000];
    let (about, [first, second, beside]) = a_day_with(&demo, "2026-01-10", prices).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_decided(&demo, claim, 4_000).await;
    let bill = another(&demo, &about, 5_000, json!({})).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    has_price(&demo, first, 1_000).await;
    has_price(&demo, second, 1_500).await;
    pays(&demo, &bill, CHARGE, &[(first, 1_500)]).await;
    let parts = [(CHARGE, second, 1_000), (CHARGE, beside, 1_000)];
    assert_eq!(open(&demo, &bill).await, parts);
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
}

/// They had paid for a claim, and it was void before an earlier release made the bill. Their money has paid for the visit as a
/// whole, and is off whatever is paid last.
#[tokio::test]
async fn what_was_paid_for_a_claim_that_was_void_by_then_is_off_the_whole_visit() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, "2026-01-10", [2_000, 2_000]).await;
    let claim = is_claimed(&demo, &[first]).await;
    pays(&demo, &about, CLAIM, &[(claim, 300)]).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let bill = made_before(&demo, &about, json!({ "balanceCents": 3_700 })).await;
    let parts = [(CHARGE, first, 2_000), (CHARGE, second, 1_700)];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 3_700).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// They have paid for a service, and it is taken off. As long as it is gone their money has paid for the rest of the visit, also
/// when the same service is entered once more. When it is restored their money is with it again, and only the other one is new.
#[tokio::test]
async fn money_for_a_service_is_with_it_again_when_it_is_restored() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [first, second] = both_charges(&demo, &bill).await;
    pays(&demo, &bill, CHARGE, &[(second, 1_000)]).await;
    is_voided(&demo, second).await;
    let another = charged_late(&demo, second, 2_600).await;
    let parts = [(CHARGE, first, 5_300), (CHARGE, another, 1_600)];
    assert_eq!(open(&demo, &bill).await, parts);
    let line = line(&demo, &bill).await;
    assert_eq!(
        (line.asked_for_cents, line.outstanding_cents),
        (4_300, 6_900)
    );

    is_restored(&demo, second).await;
    let parts = [
        (CHARGE, first, 5_300),
        (CHARGE, second, 1_200),
        (CHARGE, another, 2_600),
    ];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 6_500).await;
    assert_eq!(figures(&demo, &bill).await, (0, 2_600));
}

/// They have paid for a claim before it was decided, and it is voided. Nobody can tell which of the two services on it that was
/// for, so it is for the one that the bill asks for.
#[tokio::test]
async fn what_was_paid_for_two_services_is_for_the_one_that_was_asked_for() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [alone, first] = both_charges(&demo, &bill).await;
    let told = charged_late(&demo, first, 1_000).await;
    let waits = is_claimed(&demo, &[first]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 6_300 })).await;
    becomes(&demo, waits, json!({ "status": "VOID" })).await;
    let both = is_claimed(&demo, &[first, told]).await;
    pays(&demo, &bill, CLAIM, &[(both, 100)]).await;
    becomes(&demo, both, json!({ "status": "VOID" })).await;
    let parts = [
        (CHARGE, alone, 5_300),
        (CHARGE, told, 900),
        (CHARGE, first, 2_200),
    ];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 300).await;
    assert_eq!(figures(&demo, &bill).await, (5_900, 8_100));
    takes(&demo, &bill, 5_900).await;
    assert_eq!(figures(&demo, &bill).await, (0, 2_200));
}

/// A claim for two services is voided, and each of them is on a claim of its own by now. One of these two is decided, and the other
/// one waits for its insurer. What the bill asks for of the first claim beyond the one that is decided is open on the one that waits.
#[tokio::test]
async fn what_is_asked_for_ahead_is_open_on_the_claim_that_waits() {
    for [decided, waits] in [[0, 1], [1, 0]] {
        let demo = clinic_day().await;
        let (about, both) = a_day_with(&demo, "2026-01-10", [1_000, 2_500]).await;
        let claim = is_claimed(&demo, &both).await;
        is_decided(&demo, claim, 3_000).await;
        let bill = another(&demo, &about, 3_000, json!({})).await;
        becomes(&demo, claim, json!({ "status": "VOID" })).await;
        let [first, second] = both;
        let claims = [
            is_claimed(&demo, &[first]).await,
            is_claimed(&demo, &[second]).await,
        ];
        is_decided(&demo, claims[decided], 800).await;
        let mut parts = open(&demo, &bill).await;
        parts.sort_by_key(|part| part.2);
        let each = [(CLAIM, claims[decided], 800), (CLAIM, claims[waits], 2_200)];
        assert_eq!(parts, each);
    }
}

/// A claim and a service beside it were on the bill. The claim is voided, and what was on it costs more than its insurer had
/// left to the patient. Only as much as they were told about the claim is paid before the other service.
#[tokio::test]
async fn of_a_claim_that_was_voided_only_what_they_were_told_is_paid_first() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [first, second] = both_charges(&demo, &bill).await;
    let beside = charged_late(&demo, second, 1_000).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    // They had paid 25 dollars of these 40.
    is_decided(&demo, claim, 4_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 2_500 })).await;
    let parts = [(CLAIM, claim, 1_500), (CHARGE, beside, 1_000)];
    assert_eq!(open(&demo, &bill).await, parts);
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let parts = [
        (CHARGE, first, 1_500),
        (CHARGE, beside, 1_000),
        (CHARGE, first, 3_800),
        (CHARGE, second, 2_200),
    ];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 2_500).await;
    assert_eq!(figures(&demo, &bill).await, (0, 6_000));
}

/// The claim is voided, and they pay more for one service on it than that costs. It is there for the other one, and the bill
/// does not ask for more of the claim because of it.
#[tokio::test]
async fn what_is_paid_too_much_for_one_service_is_not_asked_for_again() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [first, second] = both_charges(&demo, &bill).await;
    let beside = charged_late(&demo, second, 1_000).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    // They had paid 25 dollars of these 40.
    is_decided(&demo, claim, 4_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 2_500 })).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    pays(&demo, &bill, CHARGE, &[(first, 5_800)]).await;
    let parts = [(CHARGE, beside, 1_000), (CHARGE, second, 1_700)];
    assert_eq!(open(&demo, &bill).await, parts);
    assert_eq!(figures(&demo, &bill).await, (1_000, 2_700));
}

/// They have paid for a claim that the bill does not ask for, and it is voided. Their money pays first for the service on it that
/// is on the bill, then for the one that has come in since. What is left after that has paid for the rest of the visit.
#[tokio::test]
async fn what_was_paid_for_a_claim_pays_first_for_what_the_bill_asks_for() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [beside, told] = both_charges(&demo, &bill).await;
    let vaccine = json!({ "code": "DEMO-VACCINE-1" });
    let late = also_done(&demo, told, 3_000, vaccine).await;
    let claim = is_claimed(&demo, &[late, told]).await;
    is_decided(&demo, claim, 5_200).await;
    pays(&demo, &bill, CLAIM, &[(claim, 4_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 6_500));

    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    pays(&demo, &bill, CHARGE, &[(beside, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_000, 6_200));
    let parts = [(CHARGE, beside, 5_000), (CHARGE, late, 1_200)];
    assert_eq!(open(&demo, &bill).await, parts);
    has_price(&demo, late, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (4_100, 4_100));
}

/// The same when the service on the bill costs more by now. They pay first for what they were told about it.
#[tokio::test]
async fn what_was_paid_for_a_claim_pays_for_a_higher_price_last() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [beside, told] = both_charges(&demo, &bill).await;
    let late = also_done(&demo, told, 3_000, json!({ "code": "DEMO-VACCINE-1" })).await;
    let claim = is_claimed(&demo, &[late, told]).await;
    is_decided(&demo, claim, 5_200).await;
    pays(&demo, &bill, CLAIM, &[(claim, 2_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_500, 8_500));
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    has_price(&demo, told, 2_500).await;
    pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_400, 8_700));
}

/// And when a part of what was on the claim was paid already. Nothing gets more of the money than is open on it, so all
/// the rest is there for the next one. Only what they had paid too much for one of them pays for the rest of the bill.
#[tokio::test]
async fn what_was_paid_for_a_claim_pays_for_each_service_on_it_what_is_open() {
    for (paid, left, open) in [(500, 2_200, 4_500), (1_200, 2_000, 3_800)] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        is_from_now(&demo, &bill).await;
        let [told, _] = both_charges(&demo, &bill).await;
        let late = also_done(&demo, told, 1_000, json!({ "code": "DEMO-VACCINE-1" })).await;
        let later = also_done(&demo, told, 3_000, json!({ "code": "DEMO-VACCINE-2" })).await;
        pays(&demo, &bill, CHARGE, &[(late, paid)]).await;
        let claim = is_claimed(&demo, &[late, later, told]).await;
        is_decided(&demo, claim, 11_800).await;
        becomes(&demo, claim, json!({ "status": "VOID" })).await;
        pays(&demo, &bill, CLAIM, &[(claim, 6_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (left, open), "{paid}");
    }
}

/// The practice gives up a part of a claim, and the claim is voided. That stays off what the bill asks for, whatever else was on
/// the claim before it, although the lines ask for it again. When the claim goes out once more and the practice gives up the
/// same for that one, it is off once and not twice.
#[tokio::test]
async fn what_was_given_up_of_a_claim_is_off_what_the_bill_asks_for() {
    let demo = clinic_day().await;
    let (bill, told) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    let late = charged_late(&demo, told, 1_000).await;
    let claim = is_claimed(&demo, &[late, told]).await;
    is_decided(&demo, claim, 5_500).await;
    is_given_up(&demo, &bill, CLAIM, claim, 500).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_900, 3_400));

    let claim = is_claimed(&demo, &[late, told]).await;
    is_decided(&demo, claim, 5_500).await;
    is_given_up(&demo, &bill, CLAIM, claim, 500).await;
    pays(&demo, &bill, CLAIM, &[(claim, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_800, 2_800));
}

/// They get money back that is written down for something they have never paid: a late service that is gone by now, or a claim
/// that was voided. So it was paid for what the bill asks for. They owe that again, and whoever pays it has paid the bill.
#[tokio::test]
async fn what_went_back_for_something_else_is_asked_for_again() {
    for what in [CHARGE, CLAIM] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        is_from_now(&demo, &bill).await;
        let [first, second] = both_charges(&demo, &bill).await;
        let vaccine = json!({ "code": "DEMO-VACCINE-1" });
        let late = also_done(&demo, second, 1_000, vaccine).await;
        takes(&demo, &bill, 1_000).await;
        assert_eq!(figures(&demo, &bill).await, (6_500, 7_500));
        let it = if what == CLAIM {
            let claim = is_claimed(&demo, &[second, late]).await;
            becomes(&demo, claim, json!({ "status": "VOID" })).await;
            claim
        } else {
            is_voided(&demo, late).await;
            late
        };
        pays(&demo, &bill, what, &[(it, -1_200)]).await;
        let still_there = if what == CLAIM { 1_000 } else { 0 };
        assert_eq!(figures(&demo, &bill).await, (7_700, 7_700 + still_there));
        assert_eq!(line(&demo, &bill).await.asked_for_cents, 7_700);
        let parts = open(&demo, &bill).await;
        assert_eq!(
            parts[..2],
            [(CHARGE, first, 5_500), (CHARGE, second, 2_200)]
        );
        takes(&demo, &bill, 7_700).await;
        assert_eq!(figures(&demo, &bill).await, (0, still_there));
    }
}

/// They had paid more for a claim than its insurer left to them, and got the rest back as a payment of less than nothing. It is as
/// if they had paid the right sum from the beginning: what the claim costs more since is paid after what the bill asks for.
#[tokio::test]
async fn what_went_back_for_a_claim_does_not_make_it_cost_more() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [first, second] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[first]).await;
    // They had paid 25 dollars of these 10.
    is_decided(&demo, claim, 1_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 700 })).await;
    pays(&demo, &bill, CLAIM, &[(claim, -1_500)]).await;
    is_decided(&demo, claim, 1_300).await;
    let parts = [(CHARGE, second, 2_200), (CLAIM, claim, 300)];
    assert_eq!(open(&demo, &bill).await, parts);
    takes(&demo, &bill, 2_200).await;
    assert_eq!(figures(&demo, &bill).await, (0, 300));
}

/// What a bill says, and for each visit how much it asks for and how much is open.
async fn each_asks(demo: &Demo, bill: &Statement) -> (i32, Vec<(i64, i64)>) {
    let lines = lines(&demo.signed_in_as("biller"), bill.id).await;
    let lines = lines.iter();
    let asks = lines.map(|line| (line.asked_for_cents, line.outstanding_cents));
    let asks = asks.collect();
    (says(demo, bill.id).await, asks)
}

/// They were let off a part, and nobody has said for which visit. Later they pay too much for one of the visits. The bill asks
/// for no more than it says, and for the oldest visit first.
#[tokio::test]
async fn all_lines_together_ask_for_what_the_bill_says() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, "2026-01-10", [10_000]).await;
    let (_, [last]) = a_day_with(&demo, "2026-01-11", [5_000]).await;
    let two_days = json!({ "periodEnd": "2026-01-11" });
    let bill = another(&demo, &about, 13_000, two_days).await;
    let asks = async || each_asks(&demo, &bill).await;
    let let_off = vec![(10_000, 10_000), (3_000, 5_000)];
    assert_eq!(asks().await, (13_000, let_off));
    pays(&demo, &bill, CHARGE, &[(last, 5_600)]).await;
    assert_eq!(asks().await, (7_400, vec![(7_400, 10_000), (0, -600)]));
}

/// A bill asks for two visits. On the first one a service comes in late and another costs more. On the second one a service is
/// gone, and what they had paid for it has paid for the rest. Each line says how much of what is open the bill asks for.
/// Together that is the balance, so whoever divides a payment over several visits pays this first.
#[tokio::test]
async fn every_line_says_how_much_of_it_the_bill_asks_for() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 31_000).await;
    let [first, second] = one_of_each(&demo, &bill).await;
    let goes = charged_late(&demo, second, 1_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 32_000 })).await;
    let asks = async || each_asks(&demo, &bill).await;
    assert_eq!(
        asks().await,
        (32_000, vec![(21_400, 21_400), (10_600, 10_600)])
    );

    has_price(&demo, first, 21_900).await;
    charged_late(&demo, first, 3_000).await;
    let vaccine = json!({ "code": "DEMO-VACCINE-1" });
    also_done(&demo, second, 700, vaccine).await;
    pays(&demo, &bill, CHARGE, &[(goes, 400)]).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(first, 1_400)]).await;
    assert_eq!(
        asks().await,
        (29_200, vec![(20_000, 23_500), (9_200, 9_900)])
    );

    let parts = [(first, 20_000), (second, 9_200)];
    let paid = pays(&demo, &bill, CHARGE, &parts).await;
    assert_eq!(asks().await, (0, vec![(0, 3_500), (0, 700)]));
    // They pay more than there is for the second visit. The bill asks for nothing of it then, and says what is theirs.
    pays(&demo, &bill, CHARGE, &[(second, 1_000)]).await;
    assert_eq!(asks().await, (-300, vec![(0, 3_500), (0, -300)]));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(
        asks().await,
        (28_200, vec![(20_000, 23_500), (8_200, 8_900)])
    );
}

/// An insurer has to decide again about one of two services on the bill, and then about both. The bill goes on asking for what
/// it asked for, and whoever wants to pay that can.
#[tokio::test]
async fn a_line_goes_on_asking_for_what_waits_for_an_insurer() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [first, second] = both_charges(&demo, &bill).await;
    is_from_now(&demo, &bill).await;
    let of_first = is_claimed(&demo, &[first]).await;
    let asks = async || {
        let line = line(&demo, &bill).await;
        (line.asked_for_cents, line.outstanding_cents)
    };
    assert_eq!(asks().await, (7_500, 7_500));
    let parts = [(CLAIM, of_first, 5_300), (CHARGE, second, 2_200)];
    assert_eq!(open(&demo, &bill).await, parts);

    let vaccine = json!({ "code": "DEMO-VACCINE-1" });
    let late = also_done(&demo, second, 3_000, vaccine).await;
    let of_second = is_claimed(&demo, &[second]).await;
    assert_eq!(asks().await, (7_500, 10_500));
    let parts = [
        (CLAIM, of_first, 5_300),
        (CLAIM, of_second, 2_200),
        (CHARGE, late, 3_000),
    ];
    assert_eq!(open(&demo, &bill).await, parts);
    assert_eq!(says(&demo, bill.id).await, 7_500);
    takes(&demo, &bill, 7_500).await;
    assert_eq!(says(&demo, bill.id).await, 0);
    assert_eq!(asks().await, (0, 3_000));
}
