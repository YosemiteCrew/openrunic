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
        is_reminded, is_voided, made_before, pays, says,
    },
    older::{is_entered, made},
    support::{Step, alter, becomes, clinic_day, days_ago, lines, row, with},
};

const DAY: &str = "2026-01-10";

/// What a bill has to say about itself so that the next reminder is due.
fn long_ago() -> Value {
    json!({ "dunningCycle": 1, "lastNoticeAt": days_ago(90) })
}

/// Takes a claim back.
async fn is_void(demo: &Demo, claim: Uuid) {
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
async fn has_copay(demo: &Demo, claim: Uuid, cents: i32) {
    let plan = Filter::default().is("id", row::<Claim>(demo, claim).await.coverage_id);
    alter::<Coverage>(demo, &plan, json!({ "copayCents": cents })).await;
}

/// Another plan for a claim than for the others, with this copay.
async fn has_plan_with(demo: &Demo, claim: Uuid, cents: i32) {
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
                    assert_eq!(figures(&demo, &bill).await, (0, -2_500));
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
/// earlier visits as well, and whoever pays for all of them owes nothing on either.
#[tokio::test]
async fn a_bill_that_asks_for_what_was_open_before_is_about_that_as_well() {
    for is_older in [false, true] {
        let demo = clinic_day().await;
        let (december, [open]) = a_day_with(&demo, "2025-12-10", [3_000]).await;
        let (_, [settled]) = a_day_with(&demo, "2025-12-20", [800]).await;
        pays(&demo, &december, CHARGE, &[(settled, 800)]).await;
        let (january, [new]) = a_day_with(&demo, DAY, [2_500]).await;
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

/// The same when a part of one service was given up before the bill went out. The bill has that off already, so it has nothing to
/// do with what is given up of the claim.
#[tokio::test]
async fn what_was_off_the_bill_by_then_is_not_given_up_again() {
    let demo = clinic_day().await;
    let (about, [first, second]) = a_day_with(&demo, DAY, [2_500, 2_200]).await;
    is_given_up(&demo, &about, CHARGE, second, 500).await;
    let bill = another(&demo, &about, 4_200, json!({})).await;
    let claim = is_claimed(&demo, &[first, second]).await;
    is_decided(&demo, claim, 4_700).await;
    is_given_up(&demo, &bill, CLAIM, claim, 3_000).await;
    assert_eq!(figures(&demo, &bill).await, (1_200, 1_200));
    is_void(&demo, claim).await;
    pays(&demo, &bill, CHARGE, &[(second, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_100, 4_100));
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
/// about that price, so nothing is taken off it any more.
#[tokio::test]
async fn what_was_given_up_before_a_reminder_is_off_it_once() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [4_500]).await;
    let bill = another(&demo, &about, 4_500, long_ago()).await;
    let claim = is_claimed(&demo, &[charge]).await;
    is_decided(&demo, claim, 4_500).await;
    is_given_up(&demo, &bill, CLAIM, claim, 500).await;
    is_void(&demo, claim).await;
    has_price(&demo, charge, 4_000).await;
    is_reminded(&demo, &bill, json!({})).await;
    has_price(&demo, charge, 5_000).await;
    pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 4_000));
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
