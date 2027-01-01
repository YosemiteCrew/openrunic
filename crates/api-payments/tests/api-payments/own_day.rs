//! Bills about a day on which nothing was done but what a test says. What becomes of its claims, its prices and what the
//! practice gives up is easy to follow there, and so is what the patient still owes.

use openrunic_api_core::testing::Demo;
use openrunic_api_payments::path;
use openrunic_database::{
    Filter,
    tables::{
        financial::{Claim, ClaimLine, Statement},
        registration::Coverage,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bills::{
        CHARGE, CLAIM, a_day_with, another, charged_late, figures, gets_back, has_price,
        insurer_pays, is_changed, is_claimed, is_corrected, is_decided, is_generated, is_given_up,
        is_recorded, is_reminded, is_restored, is_voided, made_before, pays, says,
    },
    older::{is_entered, made},
    parts::{open, takes},
    support::{Step, alter, becomes, clinic_day, days_ago, line, lines, paid_towards, row, with},
};

pub const DAY: &str = "2026-01-10";

/// What a bill has to say about itself so that the next reminder is due.
fn long_ago() -> Value {
    json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) })
}

/// Takes a claim back.
pub async fn is_void(demo: &Demo, claim: Uuid) {
    becomes(demo, claim, json!({ "status": "VOID" })).await;
}

/// What a bill about one day asks for, and what is open on that day.
async fn asks(demo: &Demo, bill: &Statement) -> (i64, i64) {
    let mut lines = lines(&demo.signed_in_as("biller"), bill.id).await;
    assert_eq!(lines.len(), 1);
    let line = lines.remove(0);
    (line.asked_for_cents, line.outstanding_cents)
}

/// The practice had put something on top of a price, or on top of a claim that leaves nothing, before the bill went out. They
/// pay it with the rest. What is put on top after that is for the next bill.
#[tokio::test]
async fn what_was_put_on_top_by_then_is_on_the_bill() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    is_given_up(&demo, &about, CHARGE, charge, -1_000).await;
    let bill = another(&demo, &about, 5_500, json!({})).await;
    assert_eq!(asks(&demo, &bill).await, (5_500, 5_500));
    is_given_up(&demo, &about, CHARGE, charge, -300).await;
    pays(&demo, &bill, CHARGE, &[(charge, 5_500)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 300));

    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    is_decided(&demo, claim, 0).await;
    is_given_up(&demo, &about, CLAIM, claim, -500).await;
    let bill = another(&demo, &about, 500, json!({})).await;
    pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// The practice had given up a part of a claim, and the claim was void before the bill went out. So the bill asks for the whole
/// price, and that part is not taken off it once somebody pays.
#[tokio::test]
async fn what_was_given_up_of_a_claim_that_was_void_by_then_is_not_off_the_bill() {
    for is_older in [false, true] {
        let demo = clinic_day().await;
        let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
        let claim = is_claimed(&demo, &[charge]).await;
        is_decided(&demo, claim, 4_500).await;
        let adjustment = is_given_up(&demo, &about, CLAIM, claim, 500).await;
        is_void(&demo, claim).await;
        let bill = if is_older {
            made_before(&demo, &about, json!({ "balanceCents": 4_500 })).await
        } else {
            another(&demo, &about, 4_500, json!({})).await
        };
        pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (3_500, 3_500), "{is_older}");
        gets_back(&demo, adjustment, path::void_payment).await;
        pays(&demo, &bill, CHARGE, &[(charge, 3_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0), "{is_older}");
    }
}

/// An insurer says for which charge it pays, and not for which claim. What the claim leaves to the patient says that already,
/// whether the money came before the bill or after it.
#[tokio::test]
async fn what_an_insurer_pays_for_a_charge_on_a_claim_is_in_what_the_claim_leaves() {
    for is_paid_first in [true, false] {
        let demo = clinic_day().await;
        let (about, [charge]) = a_day_with(&demo, DAY, [10_000]).await;
        let claim = is_claimed(&demo, &[charge]).await;
        is_decided(&demo, claim, 2_000).await;
        if is_paid_first {
            insurer_pays(&demo, &about, CHARGE, charge, 8_000).await;
        }
        let bill = another(&demo, &about, 2_000, json!({})).await;
        if !is_paid_first {
            insurer_pays(&demo, &about, CHARGE, charge, 8_000).await;
        }
        assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
        pays(&demo, &bill, CLAIM, &[(claim, 1_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (500, 500), "{is_paid_first}");
    }
}

/// They got back more than they had paid for a claim that waits, and owe that. The bill asks for it, and whoever pays it has
/// paid the bill.
#[tokio::test]
async fn what_went_back_too_much_for_a_claim_that_waits_can_be_paid() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    pays(&demo, &about, CLAIM, &[(claim, -2_000)]).await;
    let bill = another(&demo, &about, 2_000, json!({})).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
    pays(&demo, &bill, CLAIM, &[(claim, 1_500)]).await;
    assert_eq!(figures(&demo, &bill).await, (500, 500));
    pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// Writes down what whoever has this plan pays for a visit themselves.
pub async fn has_copay(demo: &Demo, claim: Uuid, cents: i32) {
    let plan = Filter::default().is("id", row::<Claim>(demo, claim).await.coverage_id);
    alter::<Coverage>(demo, &plan, json!({ "copayCents": cents })).await;
}

/// Another plan for a claim than for the others, with this copay.
pub async fn has_plan_with(demo: &Demo, claim: Uuid, cents: i32) {
    let theirs: Coverage = row(demo, row::<Claim>(demo, claim).await.coverage_id).await;
    let own = json!({ "id": Uuid::now_v7(), "copayCents": cents, "rank": "TERTIARY" });
    let plan: Coverage = demo.insert(&with(json!(theirs), &own)).await.unwrap();
    becomes(demo, claim, json!({ "coverageId": plan.id })).await;
}

/// The practice asks for the copay while the insurer still has to decide. It is a part of what the claim leaves in the end, so
/// nobody is asked for it twice, whether they pay it before the decision or after it.
#[tokio::test]
async fn a_copay_is_a_part_of_what_the_claim_leaves() {
    for is_older in [false, true] {
        // What the claim leaves, and what is open once they have paid the copay.
        for (left, open) in [(2_500, 0), (3_000, 500), (2_000, -500)] {
            for is_paid_first in [true, false] {
                let demo = clinic_day().await;
                let (about, [charge]) = a_day_with(&demo, DAY, [12_000]).await;
                let claim = is_claimed(&demo, &[charge]).await;
                has_copay(&demo, claim, 2_500).await;
                let bill = if is_older {
                    // Only the history of a claim says that it waited when an older bill was made.
                    let long_ago = json!({ "createdAt": days_ago(5) });
                    is_changed(&demo, charge, long_ago.clone()).await;
                    becomes(&demo, claim, long_ago).await;
                    is_entered(&demo, claim, "SUBMITTED", 5, 5).await;
                    made(&demo, &about, 3, json!({ "balanceCents": 2_500 })).await
                } else {
                    another(&demo, &about, 2_500, json!({})).await
                };
                let copay = [(claim, 2_500)];
                if is_paid_first {
                    pays(&demo, &bill, CLAIM, &copay).await;
                    assert_eq!(figures(&demo, &bill).await, (0, 0));
                    is_decided(&demo, claim, left).await;
                } else {
                    is_decided(&demo, claim, left).await;
                    is_entered(&demo, claim, "PAID", 0, 0).await;
                    pays(&demo, &bill, CLAIM, &copay).await;
                }
                let paid_too_much = open.min(0).try_into().unwrap();
                let says = if is_paid_first { 0 } else { paid_too_much };
                assert_eq!(figures(&demo, &bill).await, (says, open), "{left}");
            }
        }
    }
}

/// Whoever is asked for a copay can pay it while the claim waits, also in parts. It is open on the visit like everything else
/// that the bill asks for. What the claim leaves beyond that has come in since.
#[tokio::test]
async fn a_copay_is_open_while_the_claim_waits() {
    let demo = clinic_day().await;
    let (about, [charge, besides]) = a_day_with(&demo, DAY, [12_000, 700]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    has_copay(&demo, claim, 2_500).await;
    let bill = another(&demo, &about, 3_200, json!({})).await;
    let found = line(&demo, &bill).await;
    assert_eq!(found.patient_share_cents, 3_200);
    assert_eq!(asks(&demo, &bill).await, (3_200, 3_200));
    let parts = [(CLAIM, claim, 2_500), (CHARGE, besides, 700)];
    assert_eq!(open(&demo, &bill).await, parts);
    let waits = async || {
        let open = line(&demo, &bill).await.open.into_iter();
        open.map(|part| part.awaits_insurer).collect::<Vec<_>>()
    };
    assert_eq!(waits().await, [true, false]);

    takes(&demo, &bill, 1_000).await;
    assert_eq!(figures(&demo, &bill).await, (2_200, 2_200));
    takes(&demo, &bill, 2_200).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
    is_decided(&demo, claim, 3_000).await;
    assert_eq!(asks(&demo, &bill).await, (0, 500));
    assert_eq!(waits().await, [false]);
}

/// They had paid a part of the copay before the bill went out, or too much for something else on that day. The bill asks for
/// what is left of it.
#[tokio::test]
async fn a_bill_asks_for_what_is_left_of_a_copay() {
    // What they had paid for, and what the bill asks for.
    for (is_for_the_claim, left) in [(true, 800), (false, 1_500)] {
        let demo = clinic_day().await;
        let (about, [charge, other]) = a_day_with(&demo, DAY, [12_000, 700]).await;
        let claim = is_claimed(&demo, &[charge]).await;
        has_copay(&demo, claim, 2_500).await;
        let (what, id) = if is_for_the_claim {
            is_voided(&demo, other).await;
            (CLAIM, claim)
        } else {
            (CHARGE, other)
        };
        pays(&demo, &about, what, &[(id, 1_700)]).await;
        let bill = another(&demo, &about, left, json!({})).await;
        is_decided(&demo, claim, 3_500).await;
        let left = i64::from(left);
        assert_eq!(asks(&demo, &bill).await, (left, left + 1_000));
        pays(&demo, &bill, CLAIM, &[(claim, 600)]).await;
        assert_eq!(asks(&demo, &bill).await, (left - 600, left + 400));
        assert_eq!(i64::from(says(&demo, bill.id).await), left - 600);
    }
}

/// They had paid too much for something, and that is off a bill for a copay and another service. Whoever pays what the bill says
/// has paid it, whichever visit they had paid too much for.
#[tokio::test]
async fn what_was_paid_too_much_is_off_a_bill_for_a_copay() {
    for (copay, too_much) in [(2_500, 300), (300, 100), (300, 1_500)] {
        for is_same_visit in [true, false] {
            let demo = clinic_day().await;
            let (about, [other]) = a_day_with(&demo, DAY, [500]).await;
            let second = a_day_with(&demo, "2026-01-12", [12_000, 2_000, 500]).await;
            let (second, [on_claim, beside, also]) = second;
            let claim = is_claimed(&demo, &[on_claim]).await;
            has_copay(&demo, claim, copay).await;
            let (one, just) = if is_same_visit {
                (also, other)
            } else {
                (other, also)
            };
            let before = [(one, 500 + too_much), (just, 500)];
            pays(&demo, &about, CHARGE, &before).await;
            let both = json!({ "periodEnd": second.period_end });
            let balance = 2_000 + copay - too_much;
            let bill = another(&demo, &about, balance, both).await;
            let each = lines(&demo.signed_in_as("biller"), bill.id).await;
            let asked: i64 = each.iter().map(|line| line.asked_for_cents).sum();
            assert_eq!(asked, i64::from(balance), "{copay}");

            let for_the_service = balance.min(2_000);
            pays(&demo, &bill, CHARGE, &[(beside, for_the_service)]).await;
            if balance > for_the_service {
                let rest = balance - for_the_service;
                assert_eq!(says(&demo, bill.id).await, rest);
                pays(&demo, &bill, CLAIM, &[(claim, rest)]).await;
            }
            assert_eq!(figures(&demo, &bill).await, (0, 0), "{copay}");
            // The insurer leaves just that, and another payment comes in and goes back.
            is_decided(&demo, claim, copay).await;
            let more = pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
            gets_back(&demo, more, path::void_payment).await;
            assert_eq!(figures(&demo, &bill).await, (0, 0), "{copay}");
        }
    }
}

/// They had paid too much for one day, and that is off a bill about two of them. What they had paid ahead for a claim is not off
/// it, so it changes nothing about the rest: neither when a service costs less in the end, nor when the first money goes back.
#[tokio::test]
async fn what_was_paid_too_much_is_off_a_bill_whatever_was_paid_ahead() {
    for ahead in [0, 1_000] {
        for costs_less in [true, false] {
            let demo = clinic_day().await;
            let (about, [first]) = a_day_with(&demo, DAY, [500]).await;
            let second = a_day_with(&demo, "2026-01-12", [12_000, 2_000]).await;
            let (second, [on_claim, beside]) = second;
            let claim = is_claimed(&demo, &[on_claim]).await;
            let too_much = pays(&demo, &about, CHARGE, &[(first, 800)]).await;
            if ahead > 0 {
                pays(&demo, &second, CLAIM, &[(claim, ahead)]).await;
            }
            let both = json!({ "periodEnd": second.period_end });
            let bill = another(&demo, &about, 1_700, both).await;
            if costs_less {
                has_price(&demo, beside, 1_700).await;
                pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
                assert_eq!(says(&demo, bill.id).await, 1_300, "{ahead}");
                continue;
            }
            gets_back(&demo, too_much, path::refund_payment).await;
            assert_eq!(says(&demo, bill.id).await, 2_500, "{ahead}");
            pays(&demo, &bill, CHARGE, &[(first, 500)]).await;
            assert_eq!(says(&demo, bill.id).await, 2_000, "{ahead}");
            pays(&demo, &bill, CHARGE, &[(beside, 2_000)]).await;
            assert_eq!(says(&demo, bill.id).await, 0, "{ahead}");
        }
    }
}

/// Claims on two days wait, and one that is decided is beside them. A bill can ask for both copays, or for one of them. When it says
/// anything else besides what is open, nobody can tell what that is for, and it stays on the bill.
#[tokio::test]
async fn a_bill_can_ask_for_several_copays() {
    // What the bill says, and what it says after they have paid each of the two claims.
    for (balance, after_the_first, after_both) in [
        (4_700, 2_200, 1_200),
        (3_700, 1_200, 1_200),
        (2_200, 2_200, 1_200),
        (3_699, 3_699, 3_699),
        (4_701, 4_701, 4_701),
    ] {
        let demo = clinic_day().await;
        let prices = [12_000, 1_200];
        let (about, [first, beside]) = a_day_with(&demo, DAY, prices).await;
        let (_, [second]) = a_day_with(&demo, "2026-01-11", [9_000]).await;
        let decided = is_claimed(&demo, &[beside]).await;
        is_decided(&demo, decided, 1_200).await;
        let [first, second] = [
            is_claimed(&demo, &[first]).await,
            is_claimed(&demo, &[second]).await,
        ];
        has_copay(&demo, first, 2_500).await;
        has_plan_with(&demo, second, 1_000).await;
        let two_days = json!({ "periodEnd": "2026-01-11" });
        let bill = another(&demo, &about, balance, two_days).await;
        for claim in [first, second] {
            is_decided(&demo, claim, 5_000).await;
        }
        pays(&demo, &bill, CLAIM, &[(first, 2_500)]).await;
        assert_eq!(says(&demo, bill.id).await, after_the_first, "{balance}");
        pays(&demo, &bill, CLAIM, &[(second, 1_000)]).await;
        assert_eq!(says(&demo, bill.id).await, after_both, "{balance}");
    }
}

/// Two bills are about one visit, and only one of them asks for the copay of a claim that waits. It is paid for that claim, so the
/// other bill goes on asking for the rest. After the decision both say what is left of that.
#[tokio::test]
async fn a_copay_is_off_no_bill_that_does_not_ask_for_it() {
    // What the claim leaves, and what both bills say once a dollar of the rest is paid. What is more than the copay is new to them.
    for (leaves, left) in [(2_500, 600), (4_000, 600), (1_000, -900)] {
        let demo = clinic_day().await;
        let (about, [on_claim, beside]) = a_day_with(&demo, DAY, [12_000, 700]).await;
        let claim = is_claimed(&demo, &[on_claim]).await;
        has_copay(&demo, claim, 2_500).await;
        let one = another(&demo, &about, 700, json!({})).await;
        let other = another(&demo, &about, 3_200, json!({})).await;
        takes(&demo, &other, 2_500).await;
        for bill in [&one, &other] {
            assert_eq!(figures(&demo, bill).await, (700, 700));
        }
        is_decided(&demo, claim, leaves).await;
        pays(&demo, &one, CHARGE, &[(beside, 100)]).await;
        for bill in [&one, &other] {
            assert_eq!(says(&demo, bill.id).await, left, "{leaves}");
        }
    }
}

/// They had paid a dollar too much for a claim when the bill was made, and that is off it. When the claim goes to the insurer
/// once more, all of that stays as they were told until there is another decision.
#[tokio::test]
async fn what_was_paid_too_much_is_off_a_bill_while_a_claim_waits_again() {
    let demo = clinic_day().await;
    let (about, [on_claim, beside]) = a_day_with(&demo, DAY, [5_000, 2_000]).await;
    let claim = is_claimed(&demo, &[on_claim]).await;
    is_decided(&demo, claim, 3_000).await;
    pays(&demo, &about, CLAIM, &[(claim, 3_100)]).await;
    let bill = another(&demo, &about, 1_900, json!({})).await;
    becomes(&demo, claim, json!({ "status": "SUBMITTED" })).await;
    pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_800, 1_800));
    is_decided(&demo, claim, 2_500).await;
    pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_200, 1_200));
}

/// Two services were on a claim that is void by now. One of them is with the insurer again on a claim of its own, and the other
/// one with nobody. All of that one is open then, also when it costs more than they were told about both.
#[tokio::test]
async fn what_no_insurer_decides_about_is_open_beside_what_one_does() {
    let demo = clinic_day().await;
    let (about, [again, alone]) = a_day_with(&demo, DAY, [3_000, 2_000]).await;
    let both = is_claimed(&demo, &[again, alone]).await;
    is_decided(&demo, both, 1_000).await;
    let bill = another(&demo, &about, 1_000, json!({})).await;
    is_void(&demo, both).await;
    is_claimed(&demo, &[again]).await;
    pays(&demo, &bill, CHARGE, &[(alone, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (900, 1_900));
}

/// They have paid ahead for a claim that waits, and get a bill about another service of that visit. It can ask for all of this
/// one, or only for what is left when that money is taken off. Either way it goes on from there, and what the claim leaves in the
/// end is new to them.
#[tokio::test]
async fn whoever_makes_a_bill_says_whether_money_paid_ahead_is_off_it() {
    for told in [2_000, 1_000] {
        let demo = clinic_day().await;
        let (about, [on_claim, beside]) = a_day_with(&demo, DAY, [12_000, 2_000]).await;
        let claim = is_claimed(&demo, &[on_claim]).await;
        pays(&demo, &about, CLAIM, &[(claim, 1_000)]).await;
        let bill = another(&demo, &about, told, json!({})).await;
        assert_eq!(figures(&demo, &bill).await, (told, told.into()));
        pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
        assert_eq!(
            figures(&demo, &bill).await,
            (told - 100, (told - 100).into())
        );
        is_decided(&demo, claim, 1_500).await;
        pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (told - 200, 2_300));
    }
}

/// A plan may have no copay, or one of nothing. What the bill says besides is for something else then, and so it is when the claim
/// was decided before the bill.
#[tokio::test]
async fn without_a_copay_nobody_asks_ahead() {
    for (copay, is_decided_before) in [(json!(null), false), (json!(0), false), (json!(500), true)]
    {
        let demo = clinic_day().await;
        let (about, [charge]) = a_day_with(&demo, DAY, [12_000]).await;
        let claim = is_claimed(&demo, &[charge]).await;
        let plan = Filter::default().is("id", row::<Claim>(&demo, claim).await.coverage_id);
        alter::<Coverage>(&demo, &plan, json!({ "copayCents": copay })).await;
        if is_decided_before {
            is_decided(&demo, claim, 0).await;
        }
        let bill = another(&demo, &about, 500, json!({})).await;
        is_decided(&demo, claim, 500).await;
        pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
        assert_eq!(figures(&demo, &bill).await, (500, 0), "{copay}");
    }
}

/// They got back more than they had paid for a claim that waits. The bill asks for that, for the copay of the claim and for another
/// service of that day, and whoever pays it has paid all three.
#[tokio::test]
async fn a_bill_asks_for_a_copay_and_for_what_went_back_too_much() {
    let demo = clinic_day().await;
    let (about, [first, _]) = a_day_with(&demo, DAY, [12_000, 3_000]).await;
    let claim = is_claimed(&demo, &[first]).await;
    has_copay(&demo, claim, 2_500).await;
    pays(&demo, &about, CLAIM, &[(claim, -500)]).await;
    let bill = another(&demo, &about, 6_000, json!({})).await;
    is_decided(&demo, claim, 4_000).await;
    takes(&demo, &bill, 6_000).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_500));
}

/// A copay is ahead of a decision. So a claim that was decided before the bill and left nothing is not on it, also when the copay of
/// another claim is. When the insurer decides once more, what it leaves to them then has come in since.
#[tokio::test]
async fn nobody_is_asked_for_the_copay_of_a_claim_that_was_decided() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, DAY, [12_000, 9_000]).await;
    let waits = is_claimed(&demo, &[first]).await;
    let decided = is_claimed(&demo, &[second]).await;
    has_copay(&demo, waits, 2_500).await;
    has_plan_with(&demo, decided, 1_000).await;
    is_decided(&demo, decided, 0).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    is_decided(&demo, decided, 1_000).await;
    is_decided(&demo, waits, 2_500).await;
    pays(&demo, &bill, CLAIM, &[(waits, 2_500)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_000));
}

/// A bill for a copay is a draft until the insurer has decided. It goes out with the balance that it has, and is about the claim.
#[tokio::test]
async fn a_draft_for_a_copay_goes_out_after_the_decision() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [12_000]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    has_copay(&demo, claim, 2_500).await;
    let draft = json!({ "status": "DRAFT" });
    let bill = another(&demo, &about, 2_500, draft).await;
    is_decided(&demo, claim, 2_500).await;
    is_generated(&demo, bill.id, json!({})).await;
    assert_eq!(asks(&demo, &bill).await, (2_500, 2_500));
    pays(&demo, &bill, CLAIM, &[(claim, 2_500)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// What was still open from before is in the balance of the next bill. When the two come to the same, that bill is about the
/// earlier visits as well, and whoever pays for all of them owes nothing on either. An earlier visit that they had paid by then, or
/// paid too much for, is not on it, also when they get that back. One from its own days is.
#[tokio::test]
async fn a_bill_that_asks_for_what_was_open_before_is_about_that_as_well() {
    for is_older in [false, true] {
        let demo = clinic_day().await;
        let (december, [open]) = a_day_with(&demo, "2025-12-10", [3_000]).await;
        let (_, [settled]) = a_day_with(&demo, "2025-12-20", [800]).await;
        let too_much = pays(&demo, &december, CHARGE, &[(settled, 1_000)]).await;
        let (january, [new]) = a_day_with(&demo, DAY, [2_500]).await;
        let (_, [paid]) = a_day_with(&demo, DAY, [600]).await;
        let paid = pays(&demo, &january, CHARGE, &[(paid, 600)]).await;
        a_day_with(&demo, "2026-02-10", [3_000]).await;
        let earlier = another(&demo, &december, 3_000, json!({})).await;
        let bill = async |balance: i32| {
            if is_older {
                made_before(&demo, &january, json!({ "balanceCents": balance })).await
            } else {
                another(&demo, &january, balance, json!({})).await
            }
        };
        let bills = [bill(5_500).await, bill(5_600).await];
        let all = async || {
            let mut all = vec![figures(&demo, &earlier).await];
            for bill in &bills {
                all.push(figures(&demo, bill).await);
            }
            all
        };
        // Nobody can tell what the last one is about besides that day.
        let before = [(3_000, 3_000), (5_500, 5_500), (5_600, 2_500)];
        assert_eq!(all().await, before, "{is_older}");
        pays(&demo, &january, CHARGE, &[(open, 3_000)]).await;
        assert_eq!(all().await, [(0, 0), (2_500, 2_500), (5_600, 2_500)]);
        pays(&demo, &january, CHARGE, &[(new, 2_500)]).await;
        assert_eq!(all().await, [(0, 0), (0, 0), (3_100, 0)]);
        gets_back(&demo, too_much, path::refund_payment).await;
        assert_eq!(all().await, [(0, 0), (0, 0), (3_100, 0)]);
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(all().await, [(0, 0), (600, 600), (3_700, 600)]);
    }
}

/// A claim leaves less than they were told, or a price is lower by now, and they get a reminder about what is left of it. When
/// it comes to as much as before, the difference is new to them.
#[tokio::test]
async fn a_reminder_tells_them_what_it_costs_by_then() {
    for is_on_a_claim in [true, false] {
        let demo = clinic_day().await;
        let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
        let bill = another(&demo, &about, 4_500, long_ago()).await;
        let (what, id) = if is_on_a_claim {
            (CLAIM, is_claimed(&demo, &[charge]).await)
        } else {
            (CHARGE, charge)
        };
        let costs = async |cents: i32| {
            if is_on_a_claim {
                is_decided(&demo, id, cents).await;
            } else {
                has_price(&demo, id, cents).await;
            }
        };
        costs(2_500).await;
        pays(&demo, &bill, what, &[(id, 1_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_000, 1_000));
        is_reminded(&demo, &bill, json!({})).await;
        costs(4_500).await;
        assert_eq!(asks(&demo, &bill).await, (1_000, 3_000));
        pays(&demo, &bill, what, &[(id, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 2_000));
    }
}

/// They have paid for a claim with two services on it, and it is voided. Their money has paid for both, and when one of them
/// costs more by now that is new.
#[tokio::test]
async fn what_was_paid_for_a_claim_pays_what_they_were_told_of_each_service_first() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, DAY, [2_500, 2_200]).await;
    let bill = another(&demo, &about, 4_700, json!({})).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_decided(&demo, claim, 4_700).await;
    pays(&demo, &bill, CLAIM, &[(claim, 4_600)]).await;
    assert_eq!(figures(&demo, &bill).await, (100, 100));
    is_void(&demo, claim).await;
    has_price(&demo, first, 4_000).await;
    pays(&demo, &bill, CHARGE, &[(second, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_500));
}

/// The practice gives up a part of a claim with two services on it, and the claim is voided. That stays off both together,
/// whichever was entered first. When it is given up again for the services themselves, that is once.
#[tokio::test]
async fn what_was_given_up_of_a_claim_is_off_all_that_was_on_it() {
    for is_turned in [false, true] {
        let demo = clinic_day().await;
        let (about, [first, second]) = a_day_with(&demo, DAY, [2_500, 2_200]).await;
        let bill = another(&demo, &about, 4_700, json!({})).await;
        let both = if is_turned {
            [second, first]
        } else {
            [first, second]
        };
        let claim = is_claimed(&demo, &both).await;
        is_decided(&demo, claim, 4_700).await;
        is_given_up(&demo, &bill, CLAIM, claim, 3_000).await;
        assert_eq!(figures(&demo, &bill).await, (1_700, 1_700));

        is_void(&demo, claim).await;
        pays(&demo, &bill, CHARGE, &[(second, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_600, 4_600));
        is_given_up(&demo, &bill, CHARGE, second, 2_200).await;
        assert_eq!(figures(&demo, &bill).await, (1_600, 2_400));
        is_given_up(&demo, &bill, CHARGE, first, 800).await;
        assert_eq!(figures(&demo, &bill).await, (1_600, 1_600));
    }
}

/// They pay for one of two services, all of it or a part. The practice has given up something of the claim for both, and that is
/// voided. It stays off the bill all the same, whichever they pay for and when, because it is off what is still to be paid. When
/// more is given up than that, they have paid for what the lines ask for again, so it is no credit.
#[tokio::test]
async fn what_was_given_up_of_a_claim_is_off_what_is_still_to_be_paid() {
    let stories = [
        ([0, 0], [1_000, 0]),
        ([1_000, 0], [0, 0]),
        ([0, 800], [0, 100]),
        ([400, 2_000], [600, 0]),
        ([0, 2_150], [0, 0]),
    ];
    for ((before, after), given_up) in stories.into_iter().flat_map(|it| [(it, 100), (it, 1_500)]) {
        let demo = clinic_day().await;
        let (about, both) = a_day_with(&demo, DAY, [1_000, 2_200]).await;
        let bill = another(&demo, &about, 3_200, json!({})).await;
        let pay = async |cents: [i32; 2]| {
            for part in both.into_iter().zip(cents).filter(|(_, cents)| *cents > 0) {
                pays(&demo, &bill, CHARGE, &[part]).await;
            }
        };
        pay(before).await;
        let claim = is_claimed(&demo, &both).await;
        is_given_up(&demo, &bill, CLAIM, claim, given_up).await;
        is_void(&demo, claim).await;
        pay(after).await;
        pay([0, 50]).await;
        let paid: i32 = before.into_iter().chain(after).sum();
        let left = (3_200 - given_up - paid - 50).max(0);
        let story = format!("{before:?} {after:?} {given_up}");
        assert_eq!(says(&demo, bill.id).await, left, "{story}");
    }

    // They had got back 3 dollars that they had not paid. More is given up than the first service costs, so the rest is off the other.
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, DAY, [1_000, 2_200]).await;
    let bill = another(&demo, &about, 3_200, json!({})).await;
    pays(&demo, &bill, CHARGE, &[(first, -300)]).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_given_up(&demo, &bill, CLAIM, claim, 1_200).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(second, 100)]).await;
    assert_eq!(says(&demo, bill.id).await, 3_200 + 300 - 1_200 - 100);

    // A claim had left more to them than its service costs by itself. What they had not paid of that and of another service was
    // given up. So nothing is left of what the bill asks for, and the rest of both prices is new to them.
    let demo = clinic_day().await;
    let (about, [other, service]) = a_day_with(&demo, DAY, [1_000, 1_000]).await;
    let claim = is_claimed(&demo, &[service]).await;
    is_decided(&demo, claim, 1_500).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    pays(&demo, &bill, CLAIM, &[(claim, 900)]).await;
    is_void(&demo, claim).await;
    let claim = is_claimed(&demo, &[other, service]).await;
    is_given_up(&demo, &bill, CLAIM, claim, 1_600).await;
    is_void(&demo, claim).await;
    let rest = pays(&demo, &bill, CHARGE, &[(service, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_000));
    gets_back(&demo, rest, path::void_payment).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_100));
}

/// The same when a part of one service was given up before the bill went out. The bill has that off already, so it has nothing to
/// do with what is given up of the claim.
#[tokio::test]
async fn what_was_off_the_bill_by_then_is_not_given_up_again() {
    for of_which in [0, 1] {
        let demo = clinic_day().await;
        let (about, both) = a_day_with(&demo, DAY, [2_500, 2_200]).await;
        is_given_up(&demo, &about, CHARGE, both[of_which], 500).await;
        let bill = another(&demo, &about, 4_200, json!({})).await;
        let claim = is_claimed(&demo, &both).await;
        is_decided(&demo, claim, 4_700).await;
        is_given_up(&demo, &bill, CLAIM, claim, 3_000).await;
        assert_eq!(figures(&demo, &bill).await, (1_200, 1_200));
        is_void(&demo, claim).await;
        pays(&demo, &bill, CHARGE, &[(both[1], 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_100, 4_100));
    }
}

/// More is given up of two claims than there was on them for the patient. That is off what they were told about these, and
/// nothing else. What is put on top of a claim that is gone counts for nothing.
#[tokio::test]
async fn no_more_is_given_up_than_they_were_told() {
    for (given_up, left) in [(3_000, 1_000), (-3_000, 3_500)] {
        let demo = clinic_day().await;
        let prices = [1_000, 1_500, 1_000];
        let (about, [first, second, beside]) = a_day_with(&demo, DAY, prices).await;
        let bill = another(&demo, &about, 3_500, json!({})).await;
        for on_it in [[first, second], [second, first]] {
            let claim = is_claimed(&demo, &on_it).await;
            is_given_up(&demo, &bill, CLAIM, claim, given_up).await;
            is_void(&demo, claim).await;
        }
        pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
        let after = (left - 100, 3_400);
        assert_eq!(figures(&demo, &bill).await, after, "{given_up}");
    }
}

/// They had paid for one of two services. By the time of a reminder that one costs nothing, because an insurer has decided so or
/// its price is nothing, so the money has paid for the other one. The first costs something again after that, which the reminder
/// says nothing about. Whoever pays what it says has settled it.
#[tokio::test]
async fn a_reminder_is_not_about_what_costs_nothing_by_then() {
    for (how, new) in [("void", 4_500), ("decided", 3_800), ("price", 4_500)] {
        let demo = clinic_day().await;
        let (about, [first, second]) = a_day_with(&demo, DAY, [1_000, 2_500]).await;
        let claim = if how == "price" {
            pays(&demo, &about, CHARGE, &[(first, 1_000)]).await;
            None
        } else {
            has_price(&demo, first, 4_500).await;
            let claim = is_claimed(&demo, &[first]).await;
            is_decided(&demo, claim, 1_000).await;
            pays(&demo, &about, CLAIM, &[(claim, 1_000)]).await;
            Some(claim)
        };
        let bill = another(&demo, &about, 2_500, long_ago()).await;
        match claim {
            Some(claim) => is_decided(&demo, claim, 0).await,
            None => has_price(&demo, first, 0).await,
        }
        pays(&demo, &bill, CHARGE, &[(second, 1_250)]).await;
        assert_eq!(figures(&demo, &bill).await, (250, 250), "{how}");
        is_reminded(&demo, &bill, json!({})).await;
        match claim {
            Some(claim) if how == "void" => is_void(&demo, claim).await,
            Some(claim) => is_decided(&demo, claim, new).await,
            None => has_price(&demo, first, new).await,
        }
        let open = i64::from(new);
        assert_eq!(asks(&demo, &bill).await, (250, open + 250), "{how}");
        takes(&demo, &bill, 250).await;
        assert_eq!(figures(&demo, &bill).await, (0, open), "{how}");
    }
}

/// They have paid a part of something that came in later, and that is still for this when a reminder goes out. So the reminder says
/// what is left of the bill without the service that is gone, and nobody is asked for that one when it is restored.
#[tokio::test]
async fn what_was_paid_for_something_new_is_still_for_that_after_a_reminder() {
    let demo = clinic_day().await;
    let (about, [goes, stays]) = a_day_with(&demo, DAY, [1_000, 2_500]).await;
    let bill = another(&demo, &about, 3_500, long_ago()).await;
    is_voided(&demo, goes).await;
    let late = charged_late(&demo, stays, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(stays, 500), (late, 400)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_600));
    is_reminded(&demo, &bill, json!({})).await;
    is_restored(&demo, goes).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 3_600));
    assert_eq!(asks(&demo, &bill).await, (2_000, 3_600));
}

/// They had paid for the first of two services before the bill. That is still for this one after a reminder, so all that is left to
/// pay is for the second one.
#[tokio::test]
async fn what_was_paid_for_one_service_is_still_for_that_after_a_reminder() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, DAY, [1_000, 2_500]).await;
    pays(&demo, &about, CHARGE, &[(first, 1_000)]).await;
    let bill = another(&demo, &about, 2_500, long_ago()).await;
    is_reminded(&demo, &bill, json!({})).await;
    assert_eq!(open(&demo, &bill).await, [(CHARGE, second, 2_500)]);
}

/// A claim for two services is voided, and so is one of these two, for which the practice had given up a part. That part is still off
/// what the bill asks for of the claim when a reminder goes out. So this says the same as the lines, and a service that was gone by
/// then waits for the next bill when it is restored.
#[tokio::test]
async fn what_was_given_up_for_a_service_of_a_claim_is_off_after_a_reminder_as_well() {
    let demo = clinic_day().await;
    let prices = [1_000, 2_500, 700];
    let (about, [given_up, stands, beside]) = a_day_with(&demo, DAY, prices).await;
    let claim = is_claimed(&demo, &[given_up, stands]).await;
    is_decided(&demo, claim, 1_500).await;
    let bill = another(&demo, &about, 2_200, long_ago()).await;
    is_void(&demo, claim).await;
    for gone in [given_up, beside] {
        is_voided(&demo, gone).await;
    }
    is_given_up(&demo, &bill, CHARGE, given_up, 500).await;
    assert_eq!(figures(&demo, &bill).await.0, 1_000);
    is_reminded(&demo, &bill, json!({})).await;
    is_restored(&demo, beside).await;
    assert_eq!(figures(&demo, &bill).await.0, 1_000);
    assert_eq!(asks(&demo, &bill).await.0, 1_000);
}

/// A claim for two services is voided, and each of them is on a claim of its own by now that waits for its insurer. What the bill
/// asks for of the first claim is asked for once.
#[tokio::test]
async fn what_is_asked_for_of_one_claim_is_asked_for_once_when_two_wait_for_it() {
    let demo = clinic_day().await;
    let (about, both) = a_day_with(&demo, DAY, [1_000, 2_500]).await;
    let claim = is_claimed(&demo, &both).await;
    is_decided(&demo, claim, 1_500).await;
    let bill = another(&demo, &about, 1_500, json!({})).await;
    is_void(&demo, claim).await;
    for charge in both {
        is_claimed(&demo, &[charge]).await;
    }
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
    takes(&demo, &bill, 1_500).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// A claim goes out once more, and a service besides it costs less for a while, in which a reminder goes out. What that one
/// costs more afterwards is not on the reminder, and what was said about the claim stays.
#[tokio::test]
async fn a_reminder_that_goes_out_while_a_claim_waits_says_the_same_about_it() {
    let demo = clinic_day().await;
    let (about, [claimed, besides]) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let claim = is_claimed(&demo, &[claimed]).await;
    is_decided(&demo, claim, 1_500).await;
    let bill = another(&demo, &about, 2_500, long_ago()).await;
    becomes(&demo, claim, json!({ "status": "REBILLED" })).await;
    has_price(&demo, besides, 500).await;
    pays(&demo, &bill, CHARGE, &[(besides, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_900, 1_900));
    is_reminded(&demo, &bill, json!({})).await;
    has_price(&demo, besides, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(besides, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_800, 2_300));
}

/// The practice gives up all of a service that came in late, and a reminder tells them nothing about it. So when it is asked for
/// after all, it is as new to them as before.
#[tokio::test]
async fn what_was_given_up_of_a_late_service_is_new_when_it_is_asked_for() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, DAY, [2_500]).await;
    let bill = another(&demo, &about, 2_500, long_ago()).await;
    let late = charged_late(&demo, told, 700).await;
    let all_of_it = is_given_up(&demo, &bill, CHARGE, late, 700).await;
    is_reminded(&demo, &bill, json!({})).await;
    gets_back(&demo, all_of_it, path::void_payment).await;
    pays(&demo, &bill, CHARGE, &[(told, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_700));
}

/// The practice gives up a part of two claims that are voided, and then as much for a service that was on both of them. That is
/// one of these parts once more, and not both.
#[tokio::test]
async fn what_was_given_up_of_two_claims_is_given_up_again_only_once() {
    let demo = clinic_day().await;
    let (about, [both, other]) = a_day_with(&demo, DAY, [2_500, 2_200]).await;
    let bill = another(&demo, &about, 4_700, json!({})).await;
    for on_it in [vec![both], vec![both, other]] {
        let claim = is_claimed(&demo, &on_it).await;
        is_given_up(&demo, &bill, CLAIM, claim, 500).await;
        is_void(&demo, claim).await;
    }
    is_given_up(&demo, &bill, CHARGE, both, 500).await;
    assert_eq!(figures(&demo, &bill).await, (3_700, 4_200));
}

/// The practice puts something on top of a claim and gives up more than that on the next one, which has a late service on it as
/// well. Both are voided. What is left of it is off what they were told, and only that.
#[tokio::test]
async fn what_was_put_on_top_counts_against_what_was_given_up() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, DAY, [2_500]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    let claim = is_claimed(&demo, &[told]).await;
    is_given_up(&demo, &bill, CLAIM, claim, -500).await;
    is_void(&demo, claim).await;
    let late = charged_late(&demo, told, 2_000).await;
    let claim = is_claimed(&demo, &[told, late]).await;
    is_given_up(&demo, &bill, CLAIM, claim, 800).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_100, 4_400));
}

/// Something was given up for one service on a claim. The claim is voided, and then that service. It is off the rest of the
/// claim, because nobody was told how much of the claim was for which service.
#[tokio::test]
async fn what_was_given_up_for_a_service_that_is_gone_is_off_its_claim() {
    let demo = clinic_day().await;
    let (about, [goes, stays]) = a_day_with(&demo, DAY, [2_500, 4_500]).await;
    let claim = is_claimed(&demo, &[goes, stays]).await;
    is_decided(&demo, claim, 3_000).await;
    is_given_up(&demo, &about, CHARGE, goes, 1_000).await;
    let bill = another(&demo, &about, 2_000, json!({})).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_900, 5_900));
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_800, 4_300));
}

/// A part of a claim was given up, the claim is voided, and the price is corrected to what they were asked for. A reminder is
/// about that price, so nothing is taken off it any more, also when another service has come in by then. When that part is asked
/// for after all it is no more than what they were told.
#[tokio::test]
async fn what_was_given_up_before_a_reminder_is_off_it_once() {
    for late in [0, 700] {
        let demo = clinic_day().await;
        let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
        let bill = another(&demo, &about, 4_500, long_ago()).await;
        let claim = is_claimed(&demo, &[charge]).await;
        is_decided(&demo, claim, 4_500).await;
        let part = is_given_up(&demo, &bill, CLAIM, claim, 500).await;
        is_void(&demo, claim).await;
        has_price(&demo, charge, 4_000).await;
        if late > 0 {
            charged_late(&demo, charge, late).await;
        }
        is_reminded(&demo, &bill, json!({})).await;
        has_price(&demo, charge, 5_000).await;
        pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
        let after = (3_000, i64::from(4_000 + late));
        assert_eq!(figures(&demo, &bill).await, after);
        gets_back(&demo, part, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, after);
    }
}

/// The same when that service costs more by now. The reminder goes on asking for what it asked for, so that part is still off
/// it. The other service costs less, and that is what they are told about it, so more than that is new to them later on. When
/// the part is asked for after all, they owe all of it except what they were let off.
#[tokio::test]
async fn what_was_given_up_is_off_a_service_that_costs_more_by_a_reminder() {
    for let_off in [0, 300] {
        let demo = clinic_day().await;
        let (about, [more, less]) = a_day_with(&demo, DAY, [4_500, 1_000]).await;
        let bill = another(&demo, &about, 5_500 - let_off, long_ago()).await;
        let claim = is_claimed(&demo, &[more]).await;
        is_decided(&demo, claim, 4_500).await;
        let part = is_given_up(&demo, &bill, CLAIM, claim, 500).await;
        is_void(&demo, claim).await;
        has_price(&demo, more, 5_000).await;
        has_price(&demo, less, 500).await;
        pays(&demo, &bill, CHARGE, &[(more, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (4_400, 5_400));

        is_reminded(&demo, &bill, json!({})).await;
        has_price(&demo, less, 1_000).await;
        pays(&demo, &bill, CHARGE, &[(more, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (4_300, 5_800));
        gets_back(&demo, part, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (4_800 - let_off, 5_800));
    }
}

/// A payment names a line of a claim and nothing else. It is for the service on that line.
#[tokio::test]
async fn money_for_a_line_of_a_claim_is_for_the_service_on_it() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, DAY, [2_500]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    let late = charged_late(&demo, told, 3_000).await;
    let claim = is_claimed(&demo, &[told, late]).await;
    is_decided(&demo, claim, 5_500).await;
    let line_of = async |charge: Uuid| {
        let these = Filter::default()
            .is("claimId", claim)
            .is("chargeItemId", charge);
        demo.rows::<ClaimLine>(&these).await.unwrap()[0].id
    };
    let line = line_of(late).await;
    pays(&demo, &bill, "claimLineId", &[(line, 3_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
    let line = line_of(told).await;
    pays(&demo, &bill, "claimLineId", &[(line, 2_400)]).await;
    assert_eq!(figures(&demo, &bill).await, (100, 100));
}

/// They had paid too much for a claim with two services on it, and that is off the bill. The claim is voided, and both cost more
/// than what they were told about it. Their money is spent by then, so it pays for nothing of that.
#[tokio::test]
async fn money_that_was_too_much_by_then_does_not_pay_for_what_was_on_a_claim() {
    let demo = clinic_day().await;
    let (about, [first, second, beside]) = a_day_with(&demo, DAY, [2_500, 2_200, 800]).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_decided(&demo, claim, 1_000).await;
    pays(&demo, &about, CLAIM, &[(claim, 1_500)]).await;
    let bill = another(&demo, &about, 300, json!({})).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(beside, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (200, 3_900));
}

/// A claim with two services is voided, and one of them waits on another claim. The other one costs more than what they were told
/// about both, and they pay more than that. The rest is there for the claim that waits. Once its insurer has decided, whatever
/// is too much by then is theirs.
#[tokio::test]
async fn money_that_is_more_than_all_that_is_asked_for_waits_for_the_insurer() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, DAY, [2_500, 2_200]).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_decided(&demo, claim, 1_000).await;
    let bill = another(&demo, &about, 1_000, json!({})).await;
    is_void(&demo, claim).await;
    let waits = is_claimed(&demo, &[first]).await;
    pays(&demo, &bill, CHARGE, &[(second, 2_700)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
    is_decided(&demo, waits, 300).await;
    assert_eq!(figures(&demo, &bill).await, (0, -200));
    pays(&demo, &bill, CHARGE, &[(second, -100)]).await;
    assert_eq!(figures(&demo, &bill).await, (-100, -100));
}

/// They had paid too much for a service, and that is off the bill. They pay for another one that came in late, and get a part of
/// that back. Both are on one claim, and the bill asks for no more because of that.
#[tokio::test]
async fn money_that_goes_back_for_a_late_service_is_not_for_the_others_on_its_claim() {
    let demo = clinic_day().await;
    let (about, [told, _]) = a_day_with(&demo, DAY, [2_500, 800]).await;
    pays(&demo, &about, CHARGE, &[(told, 3_000)]).await;
    let bill = another(&demo, &about, 300, json!({})).await;
    let late = charged_late(&demo, told, 2_000).await;
    let claim = is_claimed(&demo, &[told, late]).await;
    is_decided(&demo, claim, 4_500).await;
    pays(&demo, &bill, CHARGE, &[(late, 2_000)]).await;
    pays(&demo, &bill, CHARGE, &[(late, -500)]).await;
    assert_eq!(figures(&demo, &bill).await, (300, 800));
}

/// They have paid for a service that costs more by now, also a part of the difference. Then they pay for a claim about it and
/// another one, and that is voided. Of this money the first gets no more than is still open on it, and the rest is for the other.
#[tokio::test]
async fn money_for_two_services_is_for_what_is_still_open_on_each() {
    let demo = clinic_day().await;
    let (about, [one, other, third]) = a_day_with(&demo, DAY, [2_500, 1_500, 1_000]).await;
    let bill = another(&demo, &about, 5_000, json!({})).await;
    has_price(&demo, one, 3_000).await;
    has_price(&demo, other, 2_000).await;
    pays(&demo, &bill, CHARGE, &[(one, 2_800)]).await;
    let claim = is_claimed(&demo, &[one, other]).await;
    is_decided(&demo, claim, 5_000).await;
    pays(&demo, &bill, CLAIM, &[(claim, 1_900)]).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(third, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (900, 1_200));
}

/// A claim goes out once more without one of its services, and more is left to them for the other one. They pay all of that, and
/// the payment names the first claim as well. Nothing of it is for the service that was left out.
#[tokio::test]
async fn money_that_names_a_service_on_a_claim_is_only_for_that() {
    let demo = clinic_day().await;
    let (about, [stays, left_out]) = a_day_with(&demo, DAY, [2_500, 1_500]).await;
    let bill = another(&demo, &about, 4_000, json!({})).await;
    let claim = is_claimed(&demo, &[stays, left_out]).await;
    let again = is_claimed(&demo, &[stays]).await;
    becomes(&demo, again, json!({ "priorClaimId": claim })).await;
    is_decided(&demo, again, 3_000).await;
    let part = json!({
        "patientId": bill.patient_id, "claimId": claim, "chargeItemId": stays, "amountCents": 3_000,
    });
    let payment = json!({ "allocations": [part] });
    is_recorded(&demo, &paid_towards(&bill, stays, 3_000, &payment)).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
}

/// A service is on two claims at once, and one of them can have gone to a second insurer. That one leaves more to them by now
/// than the bill says. Whoever pays all of it has paid nothing of the other claim.
#[tokio::test]
async fn money_for_one_of_two_claims_about_a_service_is_only_for_that() {
    for has_second_insurer in [false, true] {
        let demo = clinic_day().await;
        let (about, [on_both, other]) = a_day_with(&demo, DAY, [2_500, 1_500]).await;
        let first = is_claimed(&demo, &[on_both]).await;
        is_decided(&demo, first, 1_000).await;
        let second = is_claimed(&demo, &[on_both, other]).await;
        is_decided(&demo, second, 3_000).await;
        let mut last = second;
        if has_second_insurer {
            last = is_claimed(&demo, &[on_both, other]).await;
            becomes(&demo, last, json!({ "secondaryOfId": second })).await;
            is_decided(&demo, last, 3_000).await;
        }
        let bill = another(&demo, &about, 4_000, json!({})).await;
        is_decided(&demo, last, 3_500).await;
        pays(&demo, &bill, CLAIM, &[(second, 3_500)]).await;
        let left = figures(&demo, &bill).await;
        assert_eq!(left, (1_000, 1_000), "{has_second_insurer}");
    }
}

/// They paid for one of two services on a claim that came in late. That one is voided, and the claim too. The money is for the other
/// late one then, and nothing of it is for what the bill asks for.
#[tokio::test]
async fn money_for_a_late_service_that_is_gone_is_for_another_late_one() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, DAY, [4_500]).await;
    let bill = another(&demo, &about, 4_500, json!({})).await;
    let stays = charged_late(&demo, told, 2_000).await;
    let goes = charged_late(&demo, told, 1_000).await;
    let claim = is_claimed(&demo, &[told, stays, goes]).await;
    let part = json!({
        "patientId": bill.patient_id, "claimId": claim, "chargeItemId": goes, "amountCents": 1_000,
    });
    let payment = json!({ "allocations": [part] });
    is_recorded(&demo, &paid_towards(&bill, goes, 1_000, &payment)).await;
    is_voided(&demo, goes).await;
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(told, 4_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (500, 1_500));
}

/// A claim with two services goes out once more with only one of them. The bill was about both, and still is.
#[tokio::test]
async fn a_service_that_a_new_claim_leaves_out_is_still_on_the_bill() {
    let demo = clinic_day().await;
    let (about, [stays, left_out]) = a_day_with(&demo, DAY, [2_500, 1_500]).await;
    let claim = is_claimed(&demo, &[stays, left_out]).await;
    is_decided(&demo, claim, 4_000).await;
    let bill = another(&demo, &about, 4_000, json!({})).await;
    let again = is_claimed(&demo, &[stays]).await;
    becomes(&demo, again, json!({ "priorClaimId": claim })).await;
    is_decided(&demo, again, 2_500).await;
    assert_eq!(asks(&demo, &bill).await, (4_000, 4_000));
    pays(&demo, &bill, CLAIM, &[(claim, 3_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_000, 1_000));
    pays(&demo, &bill, CHARGE, &[(left_out, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// Two claims were on a bill, and each comes to be on others. One of these is about a service of each, so what they were told
/// about both belongs together from then on.
#[tokio::test]
async fn two_claims_that_have_something_in_common_are_told_together() {
    let demo = clinic_day().await;
    let prices = [1_000, 500, 1_000, 500];
    let (about, [one, shared, other, shared_too]) = a_day_with(&demo, DAY, prices).await;
    let first = is_claimed(&demo, &[one, shared]).await;
    is_decided(&demo, first, 900).await;
    let second = is_claimed(&demo, &[other, shared_too]).await;
    is_decided(&demo, second, 800).await;
    let bill = another(&demo, &about, 1_700, json!({})).await;
    is_void(&demo, first).await;
    is_void(&demo, second).await;
    let of_the_second = is_claimed(&demo, &[other]).await;
    let of_the_first = is_claimed(&demo, &[one]).await;
    let of_both = is_claimed(&demo, &[shared, shared_too]).await;
    for claim in [of_the_second, of_the_first, of_both] {
        is_decided(&demo, claim, 1_000).await;
    }
    pays(&demo, &bill, CLAIM, &[(of_the_second, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (700, 2_000));
}

/// The bill asks for less than the day comes to, because something will come off it. When that is entered it is the same, and
/// not once more. What comes off beyond that does.
#[tokio::test]
async fn what_comes_off_later_is_what_they_were_let_off() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    is_given_up(&demo, &bill, CHARGE, charge, 1_500).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 3_000));
    is_given_up(&demo, &bill, CHARGE, charge, 500).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
    pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
    is_given_up(&demo, &bill, CHARGE, charge, 300).await;
    assert_eq!(figures(&demo, &bill).await, (1_200, 1_200));

    // They were asked for a copay before there was a claim.
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [12_000]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    let claim = is_claimed(&demo, &[charge]).await;
    is_decided(&demo, claim, 2_500).await;
    pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));

    // A service was a mistake, or a visit on another day.
    for is_another_visit in [false, true] {
        let demo = clinic_day().await;
        let (about, [stays, mut goes]) = a_day_with(&demo, DAY, [2_500, 2_000]).await;
        let mut said = json!({});
        if is_another_visit {
            is_voided(&demo, goes).await;
            (_, [goes]) = a_day_with(&demo, "2026-01-11", [2_000]).await;
            said = json!({ "periodEnd": "2026-01-11" });
        }
        let bill = another(&demo, &about, 2_500, said).await;
        is_voided(&demo, goes).await;
        pays(&demo, &bill, CHARGE, &[(stays, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
    }
}

/// They were let off a part of a price, and the price becomes much lower. A reminder is about what is left then. When it was a
/// mistake and the price is back, the difference is new to them.
#[tokio::test]
async fn a_reminder_lets_them_off_only_what_is_left_of_it() {
    // The price in between, and what the bill says about it once they have paid a dollar.
    for (price, says) in [(1_000, 900), (3_000, 2_400)] {
        let demo = clinic_day().await;
        let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
        let bill = another(&demo, &about, 2_500, long_ago()).await;
        has_price(&demo, charge, price).await;
        pays(&demo, &bill, CHARGE, &[(charge, 100)]).await;
        let open = i64::from(price) - 100;
        assert_eq!(figures(&demo, &bill).await, (says, open));
        is_reminded(&demo, &bill, json!({})).await;
        has_price(&demo, charge, 4_500).await;
        pays(&demo, &bill, CHARGE, &[(charge, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (says - 100, 4_300));
    }
}

/// They were let off a part, and something waits for an insurer when the reminder goes out. What had come off that is what they
/// were let off, also after the reminder.
#[tokio::test]
async fn what_they_were_let_off_outlasts_a_reminder_while_a_claim_waits() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    let bill = another(&demo, &about, 2_500, long_ago()).await;
    let given_up = is_given_up(&demo, &bill, CHARGE, charge, 1_500).await;
    let claim = is_claimed(&demo, &[charge]).await;
    is_reminded(&demo, &bill, json!({})).await;
    is_decided(&demo, claim, 4_500).await;
    pays(&demo, &bill, CLAIM, &[(claim, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_400, 2_900));
    gets_back(&demo, given_up, path::void_payment).await;
    assert_eq!(figures(&demo, &bill).await, (2_400, 4_400));
}

/// Everything on the bill was paid, and the practice gives it up. The bill says how much is theirs.
#[tokio::test]
async fn a_bill_says_what_is_theirs_when_a_paid_service_is_given_up() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    pays(&demo, &about, CHARGE, &[(charge, 2_000)]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    is_given_up(&demo, &bill, CHARGE, charge, 4_500).await;
    assert_eq!(figures(&demo, &bill).await, (-2_000, -2_000));
}

/// They had paid too much for something of which a part was given up. That is there for what comes in late, and what was given
/// up is no money of theirs.
#[tokio::test]
async fn what_was_given_up_by_then_has_paid_for_nothing() {
    let demo = clinic_day().await;
    let (about, [paid, open]) = a_day_with(&demo, DAY, [2_000, 1_000]).await;
    is_given_up(&demo, &about, CHARGE, paid, 500).await;
    pays(&demo, &about, CHARGE, &[(paid, 1_700)]).await;
    let bill = another(&demo, &about, 1_000, json!({})).await;
    charged_late(&demo, paid, 700).await;
    pays(&demo, &bill, CHARGE, &[(open, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (700, 1_200));
}

/// A service is taken off the visit while a claim about it stands. What the claim leaves is for the patient all the same, and
/// money for another service like it is not for the claim.
#[tokio::test]
async fn a_claim_that_stands_is_not_looked_up_by_its_services() {
    let demo = clinic_day().await;
    let (about, [first, goes]) = a_day_with(&demo, DAY, [1_000, 500]).await;
    let claim = is_claimed(&demo, &[first, goes]).await;
    is_decided(&demo, claim, 900).await;
    let bill = another(&demo, &about, 900, json!({})).await;
    is_voided(&demo, goes).await;
    let again = charged_late(&demo, goes, 500).await;
    pays(&demo, &bill, CHARGE, &[(again, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (900, 900));
    pays(&demo, &bill, CHARGE, &[(goes, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (800, 800));
}

/// They had paid for a claim that waits, and get a part of it back as a payment of less than nothing. The bill says that less is
/// theirs.
#[tokio::test]
async fn what_goes_back_of_what_was_paid_ahead_is_theirs_no_more() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [1_000]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    pays(&demo, &about, CLAIM, &[(claim, 500)]).await;
    let bill = another(&demo, &about, -500, json!({})).await;
    pays(&demo, &bill, CLAIM, &[(claim, -100)]).await;
    assert_eq!(figures(&demo, &bill).await, (-400, -400));
}

/// Money goes back for something late that nobody has paid, on a visit on which nothing is left that they were told about. The
/// bill asks for nothing on that visit.
#[tokio::test]
async fn nothing_goes_back_on_a_visit_with_nothing_on_the_bill() {
    let demo = clinic_day().await;
    let (about, [first]) = a_day_with(&demo, DAY, [1_000]).await;
    let (_, [goes]) = a_day_with(&demo, "2026-01-11", [2_000]).await;
    let two_days = json!({ "periodEnd": "2026-01-11" });
    let bill = another(&demo, &about, 3_000, two_days).await;
    let late = charged_late(&demo, goes, 500).await;
    is_voided(&demo, goes).await;
    pays(&demo, &bill, CHARGE, &[(late, -300)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_000, 1_800));
    pays(&demo, &bill, CHARGE, &[(first, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 800));
}

/// What was paid for a claim goes back in the same way when nobody was told about anything that was on it.
#[tokio::test]
async fn what_goes_back_for_a_late_claim_is_owed_for_what_was_paid() {
    for how in [path::void_payment as Step, path::refund_payment] {
        let demo = clinic_day().await;
        let (about, [first, second]) = a_day_with(&demo, DAY, [1_000, 1_000]).await;
        let bill = another(&demo, &about, 2_000, json!({})).await;
        let claim = is_claimed(&demo, &[first, second]).await;
        is_decided(&demo, claim, 2_000).await;
        let paid = pays(&demo, &bill, CLAIM, &[(claim, 500)]).await;
        is_void(&demo, claim).await;
        let late = [
            charged_late(&demo, first, 400).await,
            charged_late(&demo, first, 600).await,
        ];
        let of_the_late = is_claimed(&demo, &late).await;
        is_void(&demo, of_the_late).await;
        pays(&demo, &bill, CLAIM, &[(of_the_late, -300)]).await;
        assert_eq!(figures(&demo, &bill).await, (1_800, 2_800));
        assert_eq!(asks(&demo, &bill).await, (1_800, 2_800));
        gets_back(&demo, paid, how).await;
        assert_eq!(figures(&demo, &bill).await, (2_300, 3_300));
    }
}

/// A bill says another balance than before. From then on it is about what is there now, and what had come off is off.
#[tokio::test]
async fn a_corrected_bill_is_about_what_is_there() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    let bill = another(&demo, &about, 2_500, json!({})).await;
    is_given_up(&demo, &bill, CHARGE, charge, 1_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 3_500 })).await;
    pays(&demo, &bill, CHARGE, &[(charge, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 3_000));
}
