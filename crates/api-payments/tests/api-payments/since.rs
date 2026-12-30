//! What a statement says after a payment when something that it asked for has changed since: a charge comes in late or is
//! voided, a price is corrected, an insurer decides once more.

use openrunic_api_payments::{lines::StatementLineAnswer, path};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{ChargeItem, ClaimLine, Statement},
    },
};
use openrunic_schema::{Day, Instant};
use serde_json::json;

use crate::{
    bills::{
        CHARGE, CLAIM, GONE, another, another_visit, both_charges, charged_late, figures,
        gets_back, has_price, insurer_pays, is_changed, is_claimed, is_corrected, is_decided,
        is_from_now, is_generated, is_given_up, is_gone, is_recorded, is_voided, made_before,
        one_of_each, pays, says,
    },
    support::{
        Step, alter, becomes, claim_of, claimed_again, clinic_day, days_ago, line, lines, owed,
        paid_towards, row, statement, twenty_five_dollars, with,
    },
};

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
        let adjustment = is_given_up(&demo, &like, CHARGE, charge, given_up).await;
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

/// One of two services was paid and costs more by now, whether its price was corrected or it was entered anew. Whoever pays the
/// difference as well has paid nothing of the other one.
#[tokio::test]
async fn the_difference_to_a_new_price_pays_for_nothing_else_on_a_bill() {
    for is_replaced in [false, true] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        let [stays, goes] = both_charges(&demo, &bill).await;
        pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
        let new = has_price(&demo, goes, 3_000, is_replaced).await;
        assert_eq!(figures(&demo, &bill).await, (5_300, 6_100));
        let difference = pays(&demo, &bill, CHARGE, &[(new, 800)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
        pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
        gets_back(&demo, difference, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (0, 800));
    }
}

/// An insurer leaves more to the patient than the bill had asked for. Whoever pays all of that has paid nothing of the other
/// service.
#[tokio::test]
async fn what_a_claim_costs_more_by_now_pays_for_nothing_else_on_a_bill() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [_, other] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[other]).await;
    is_decided(&demo, claim, 1_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 6_300 })).await;
    is_decided(&demo, claim, 1_500).await;
    assert_eq!(figures(&demo, &bill).await, (6_300, 6_800));
    pays(&demo, &bill, CLAIM, &[(claim, 1_500)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));

    // The bill had asked for the charge itself, and by now that is on a claim with something that has come in late.
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [_, other] = both_charges(&demo, &bill).await;
    let late = charged_late(&demo, other, 1_000).await;
    let claim = is_claimed(&demo, &[other, late]).await;
    is_decided(&demo, claim, 3_000).await;
    assert_eq!(figures(&demo, &bill).await, (7_500, 8_300));
    pays(&demo, &bill, CLAIM, &[(claim, 3_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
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

    let less = is_given_up(&demo, &bill, CHARGE, other, 1_200).await;
    assert_eq!(figures(&demo, &bill).await, (6_300, 7_300));
    // More can be taken off a price than there is of it. Nothing else costs less for that.
    let too_much = is_given_up(&demo, &bill, CHARGE, other, 1_800).await;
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
    is_given_up(&demo, &bill, CHARGE, open, 500).await;
    assert_eq!(figures(&demo, &bill).await, (6_900, 8_900));
}

/// The practice has let the patient off a part of something that the bill does not ask for. That is no part of the bill, neither
/// while an insurer decides nor when it is taken back.
#[tokio::test]
async fn what_was_taken_off_something_else_is_no_part_of_a_bill() {
    for decided in [None, Some(0)] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let [open, other] = both_charges(&demo, &like).await;
        let claim = is_claimed(&demo, &[other]).await;
        if let Some(cents) = decided {
            is_decided(&demo, claim, cents).await;
        }
        let less = is_given_up(&demo, &like, CLAIM, claim, 600).await;
        let bill = another(&demo, &like, 5_300, json!({})).await;

        is_decided(&demo, claim, 3_800).await;
        let paid = pays(&demo, &bill, CLAIM, &[(claim, 3_200)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
        pays(&demo, &bill, CHARGE, &[(open, 300)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
        gets_back(&demo, paid, path::refund_payment).await;
        gets_back(&demo, less, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 8_800));
    }
}

/// More was taken off a price than there was of it. When that is taken back the bill asks for the price, and not for more.
#[tokio::test]
async fn what_was_taken_off_too_much_is_not_asked_for_again() {
    let demo = clinic_day().await;
    let like = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &like).await;
    let less = is_given_up(&demo, &like, CHARGE, other, 1_200).await;
    let too_much = is_given_up(&demo, &like, CHARGE, other, 1_800).await;
    let bill = another(&demo, &like, 5_300, json!({})).await;
    for (adjustment, left) in [(less, 5_700), (too_much, 7_500)] {
        gets_back(&demo, adjustment, path::void_payment).await;
        assert_eq!(figures(&demo, &bill).await, (left, left.into()));
    }
    has_price(&demo, other, 3_000, false).await;
    pays(&demo, &bill, CHARGE, &[(open, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (7_400, 8_200));
}

/// Something was taken off a charge, and then the charge goes out on a claim. Until the insurer has decided the bill asks for
/// what the patient was told, less what they pay.
#[tokio::test]
async fn what_was_taken_off_a_charge_stays_off_it_on_a_claim() {
    // An insurer has paid 10 dollars for it without a claim.
    let demo = clinic_day().await;
    let (like, charge) = twenty_five_dollars(&demo).await;
    let paid = insurer_pays(&demo, &like, CHARGE, charge, 1_000).await;
    let bill = another(&demo, &like, 1_500, json!({})).await;
    assert_eq!(figures(&demo, &bill).await, (1_500, 1_500));
    let claim = is_claimed(&demo, &[charge]).await;
    pays(&demo, &bill, CHARGE, &[(charge, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_200, -2_300));
    is_decided(&demo, claim, 4_200).await;
    pays(&demo, &bill, CLAIM, &[(claim, 200)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_000, 1_700));
    gets_back(&demo, paid, path::void_payment).await;
    assert_eq!(figures(&demo, &bill).await, (1_700, 1_700));

    // Something that has come in late is on the claim as well, and costs less than it did.
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    let late = charged_late(&demo, charge, 2_200).await;
    is_given_up(&demo, &bill, CHARGE, late, 500).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 4_200));
    is_claimed(&demo, &[charge, late]).await;
    pays(&demo, &bill, CHARGE, &[(charge, 300)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_200, -2_300));
}

/// An insurer pays its part of a claim after the bill has gone out. What the claim leaves to the patient says that already, so
/// the bill asks for the same, also when the insurer gets its money back.
#[tokio::test]
async fn what_an_insurer_pays_for_a_claim_is_not_taken_off_a_bill() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 3_800).await;
    let claim = claim_of(&demo, &bill).await;
    let paid = insurer_pays(&demo, &bill, CLAIM, claim.id, 10_000).await;
    assert_eq!(figures(&demo, &bill).await, (3_800, 3_800));
    pays(&demo, &bill, CLAIM, &[(claim.id, 800)]).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 3_000));
    gets_back(&demo, paid, path::void_payment).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 3_000));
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

/// Something costs less by now than the patient has paid for it since. That money is there for what comes in late for the same
/// visit, so the bill says only of the rest that they get it back.
#[tokio::test]
async fn what_was_paid_too_much_since_is_there_for_what_comes_in_late() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    pays(&demo, &bill, CHARGE, &[(charge, 2_500)]).await;
    let late = charged_late(&demo, charge, 700).await;
    // They have paid 45 dollars for it.
    for (price, left) in [(4_000, (0, 100)), (3_000, (-1_000, -1_000))] {
        has_price(&demo, charge, price, false).await;
        pays(&demo, &bill, CHARGE, &[(late, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, left);
    }
}

/// They have paid for a charge that came in late. Then it is on one claim with what the bill asked for, and the insurer leaves
/// almost all of that to them. What they paid for the late charge is still for that one.
#[tokio::test]
async fn what_was_paid_for_a_late_charge_is_for_it_on_a_claim_as_well() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    let late = charged_late(&demo, charge, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
    let claim = is_claimed(&demo, &[charge, late]).await;
    is_decided(&demo, claim, 5_000).await;
    for (cents, left) in [(500, 1_500), (1_500, 0)] {
        pays(&demo, &bill, CLAIM, &[(claim, cents)]).await;
        assert_eq!(figures(&demo, &bill).await, (left, left.into()));
    }
}

/// Somebody gets 3 dollars back, and they are written down for a late charge that nobody has paid, or for the claim that it is
/// on. So they came from what was paid for the bill, whether or not something was paid for another late charge.
#[tokio::test]
async fn money_that_goes_back_for_what_nobody_has_paid_is_asked_for_again() {
    for (what, is_paid) in [
        (CHARGE, false),
        (CHARGE, true),
        (CLAIM, false),
        (CLAIM, true),
    ] {
        let demo = clinic_day().await;
        let (bill, charge) = twenty_five_dollars(&demo).await;
        is_from_now(&demo, &bill).await;
        let mut late = charged_late(&demo, charge, 1_000).await;
        let other = charged_late(&demo, charge, 1_000).await;
        if is_paid {
            pays(&demo, &bill, CHARGE, &[(other, 500)]).await;
        }
        if what == CLAIM {
            late = is_claimed(&demo, &[late]).await;
            is_decided(&demo, late, 1_000).await;
        }
        pays(&demo, &bill, what, &[(late, -300)]).await;
        assert_eq!(says(&demo, bill.id).await, 2_800, "{what}: {is_paid}");
        let line = line(&demo, &bill).await;
        assert_eq!(line.asked_for_cents, 2_800, "{what}: {is_paid}");
        let first = &line.open[0];
        let first = (first.charge_item_id, first.outstanding_cents);
        assert_eq!(first, (Some(charge), 2_800), "{what}: {is_paid}");
    }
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
        // One from an earlier release says from now on what it asked for. Nothing has happened to one that says it already.
        let as_it_is: Statement = row(&demo, bill.id).await;
        assert!(as_it_is.asked_for().is_some());
        if !is_older {
            assert_eq!(as_it_is, as_it_was);
        }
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

/// A bill is about the visits that begin in its period. One that it has asked for stays on it when it begins on another day by
/// now, because the patient owes as much for it as before.
#[tokio::test]
async fn a_visit_stays_on_a_bill_when_it_begins_on_another_day_by_now() {
    for how in [
        "late",
        "late, and the bill is older",
        "corrected",
        "generated",
    ] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        let day = line(&demo, &like).await.service_date;
        let before = json!({ "serviceDate": Day::from(day.yesterday().unwrap()) });
        let that_day = json!({ "periodStart": day, "periodEnd": day });
        let (mut told, mut late) = (2_500, 0);
        let bill = match how {
            // A draft about everything until a day to come, so another visit of 25 dollars is on it too, and somebody
            // generates it today.
            "generated" => {
                told = 5_000;
                let ahead = json!({ "serviceDate": days_ago(-5).day() });
                is_changed(&demo, charge, ahead).await;
                let own = json!({
                    "status": "DRAFT", "periodStart": null, "periodEnd": null,
                    "generatedAt": days_ago(-20),
                });
                let draft = another(&demo, &like, told, own).await;
                is_generated(&demo, draft.id, json!({})).await;
                draft
            }
            "corrected" => {
                let bill = another(&demo, &like, 2_500, that_day).await;
                is_changed(&demo, charge, before).await;
                bill
            }
            _ => {
                let bill = if how == "late" {
                    another(&demo, &like, 2_500, that_day).await
                } else {
                    let then = json!({ "createdAt": days_ago(1), "generatedAt": days_ago(1) });
                    made_before(&demo, &like, with(that_day, &then)).await
                };
                late = 1_000;
                let of_the_day_before = charged_late(&demo, charge, 1_000).await;
                is_changed(&demo, of_the_day_before, before).await;
                bill
            }
        };
        let open = i64::from(told) + late;
        assert_eq!(figures(&demo, &bill).await, (told, open), "{how}");
        let paid = pays(&demo, &bill, CHARGE, &[(charge, 1_000)]).await;
        assert_eq!(
            figures(&demo, &bill).await,
            (told - 1_000, open - 1_000),
            "{how}"
        );
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (told, open), "{how}");
    }
}

/// The visit went on for two days, and what was charged on the first of them is voided. What the patient had paid for that has
/// paid for the rest.
#[tokio::test]
async fn a_visit_stays_on_a_bill_when_its_first_day_is_voided() {
    let demo = clinic_day().await;
    let (like, first) = twenty_five_dollars(&demo).await;
    let day = line(&demo, &like).await.service_date;
    let second = charged_late(&demo, first, 5_000).await;
    let next = json!({ "serviceDate": Day::from(day.tomorrow().unwrap()) });
    is_changed(&demo, second, next).await;
    let that_day = json!({ "periodStart": day, "periodEnd": day });
    let bill = another(&demo, &like, 7_500, that_day).await;
    is_voided(&demo, first).await;
    pays(&demo, &bill, CHARGE, &[(second, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_000));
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
        let there = json!({ "encounterId": another_visit(&demo, visit).await });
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
/// what they were told, whether it is the same claim, one in its place, or a new one that says nothing about the first.
#[tokio::test]
async fn while_an_insurer_decides_once_more_a_bill_asks_for_what_it_asked_for() {
    for how in ["again", "replaced", "anew"] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 3_800).await;
        let first = claim_of(&demo, &bill).await;
        is_from_now(&demo, &bill).await;
        let claim = match how {
            "again" => {
                becomes(&demo, first.id, json!({ "status": "SUBMITTED" })).await;
                first.id
            }
            "replaced" => {
                let next = json!({ "priorClaimId": first.id, "status": "SUBMITTED" });
                claimed_again(&demo, &first, next).await
            }
            _ => {
                becomes(&demo, first.id, json!({ "status": "VOID" })).await;
                claimed_again(&demo, &first, json!({ "status": "DRAFT" })).await
            }
        };
        assert_eq!(figures(&demo, &bill).await, (3_800, 0));
        let paid = pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_800, -1_000), "{how}");

        is_decided(&demo, claim, 1_500).await;
        gets_back(&demo, paid, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (1_500, 1_500), "{how}");
        pays(&demo, &bill, CLAIM, &[(claim, 1_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0), "{how}");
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

/// A claim about both services is voided, and each of them goes out on a claim of its own. The patient was told about the
/// first claim, and nobody can tell which part of that was for which service. So the bill asks for the same until both are
/// decided, and whoever is through first makes it neither more nor less.
#[tokio::test]
async fn what_was_on_one_claim_stays_together_when_it_goes_out_on_two() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[open, other]).await;
    is_decided(&demo, claim, 3_000).await;
    // They had paid 2,500 for one of them already.
    is_corrected(&demo, &bill, json!({ "balanceCents": 500 })).await;
    assert_eq!(figures(&demo, &bill).await, (500, 500));

    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    pays(&demo, &bill, CHARGE, &[(open, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (400, 7_400));
    let first = is_claimed(&demo, &[open]).await;
    pays(&demo, &bill, CHARGE, &[(other, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (300, -500));
    let second = is_claimed(&demo, &[other]).await;
    is_decided(&demo, first, 2_000).await;
    pays(&demo, &bill, CLAIM, &[(first, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (200, -800));
    is_decided(&demo, second, 1_000).await;
    pays(&demo, &bill, CLAIM, &[(second, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (100, 100));
}

/// The first of the two claims leaves more to the patient than they were told about both. Whoever pays all of it has paid
/// nothing too much, also as long as the other one waits.
#[tokio::test]
async fn whoever_pays_the_first_of_two_claims_has_nothing_to_come_back() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[open, other]).await;
    is_decided(&demo, claim, 3_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 500 })).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    let first = is_claimed(&demo, &[open]).await;
    is_decided(&demo, first, 4_000).await;
    is_claimed(&demo, &[other]).await;
    pays(&demo, &bill, CLAIM, &[(first, 1_500)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 0));
}

/// An insurer had still to decide about one of the services, so the bill does not ask for that one. Both are on one claim by
/// now, and what is paid for that service is not taken off what the bill asks for the other.
#[tokio::test]
async fn what_is_paid_for_a_service_that_waited_is_not_for_the_other_on_the_same_claim() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let waits = is_claimed(&demo, &[other]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 5_300 })).await;
    becomes(&demo, waits, json!({ "status": "VOID" })).await;
    let both = is_claimed(&demo, &[open, other]).await;
    is_decided(&demo, both, 9_000).await;
    pays(&demo, &bill, CHARGE, &[(other, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_500));
}

/// A service is taken off the visit after they have paid for it, and they pay for the one in its place once more. So the
/// practice owes them what they had paid for the first one, and the bill says so.
#[tokio::test]
async fn whoever_pays_twice_gets_the_money_for_what_is_gone_back() {
    let demo = clinic_day().await;
    let (bill, charge) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    pays(&demo, &bill, CHARGE, &[(charge, 2_500)]).await;
    let instead = has_price(&demo, charge, 5_000, true).await;
    pays(&demo, &bill, CHARGE, &[(instead, 5_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (-4_500, -4_500));
}

/// Nobody was told about a claim, and the patient pays it all the same. When it is voided, and what is on it is by itself
/// again, their money has paid for all of that, and for nothing else on the bill.
#[tokio::test]
async fn what_was_paid_for_a_claim_stays_with_everything_that_was_on_it() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let late = charged_late(&demo, other, 1_000).await;
    let claim = is_claimed(&demo, &[other, late]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 5_300 })).await;
    is_decided(&demo, claim, 3_200).await;
    pays(&demo, &bill, CLAIM, &[(claim, 3_200)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    pays(&demo, &bill, CHARGE, &[(open, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_200, 5_200));
}

/// The patient has paid too much, and the bill says what they have to come back. A higher price for the same service takes
/// nothing of that, in its place or as another charge, because nobody has told them about it. Once they have it back, what
/// they pay for the difference has paid for all of that. That is so as well when it was written down for something else.
#[tokio::test]
async fn a_credit_stays_on_a_bill_when_the_service_costs_more_by_now() {
    for (is_replaced, is_for_it) in [(false, true), (true, true), (false, false)] {
        let demo = clinic_day().await;
        let (like, charge) = twenty_five_dollars(&demo).await;
        pays(&demo, &like, CHARGE, &[(charge, 2_600)]).await;
        let bill = another(&demo, &like, -100, json!({})).await;
        let new = has_price(&demo, charge, 5_000, is_replaced).await;
        pays(&demo, &bill, CHARGE, &[(new, 200)]).await;
        assert_eq!(figures(&demo, &bill).await, (-100, 200));

        let mut goes_back_for = charge;
        if !is_for_it {
            goes_back_for = charged_late(&demo, charge, 1_000).await;
            is_voided(&demo, goes_back_for).await;
        }
        pays(&demo, &bill, CHARGE, &[(goes_back_for, -100)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 300));
        pays(&demo, &bill, CHARGE, &[(new, 300)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 0));
    }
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
    // It has not paid for any of what came in later either.
    pays(&demo, &bill, CLAIM, &[(claim, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
}

/// They had paid ahead for a claim, and by now a claim for the whole visit has taken its place. What they pay for something
/// that comes in later pays for that alone, however many payments it takes.
#[tokio::test]
async fn what_was_paid_ahead_pays_for_nothing_that_comes_in_later() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [open, other] = both_charges(&demo, &bill).await;
    let first = is_claimed(&demo, &[other]).await;
    pays(&demo, &bill, CLAIM, &[(first, 300)]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 5_000 })).await;
    let whole = is_claimed(&demo, &[open, other]).await;
    becomes(&demo, whole, json!({ "priorClaimId": first })).await;
    is_decided(&demo, whole, 8_500).await;
    let late = charged_late(&demo, open, 500).await;
    for (cents, open) in [(100, 6_100), (400, 5_700)] {
        pays(&demo, &bill, CHARGE, &[(late, cents)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, open));
    }
}

/// They get back what they had paid ahead, or for something that costs them nothing. From then on it is as if they had never
/// paid it, also for what comes in later.
#[tokio::test]
async fn what_was_paid_ahead_and_given_back_has_paid_for_nothing() {
    // For the visit that the bill asks for, where it was off the bill from the beginning.
    for decided in [None, Some(0)] {
        let demo = clinic_day().await;
        let like = owed(&demo, 7_500).await;
        let [open, other] = both_charges(&demo, &like).await;
        let claim = is_claimed(&demo, &[other]).await;
        if let Some(cents) = decided {
            is_decided(&demo, claim, cents).await;
        }
        let ahead = pays(&demo, &like, CLAIM, &[(claim, 300)]).await;
        let bill = another(&demo, &like, 5_000, json!({})).await;
        gets_back(&demo, ahead, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
        let late = charged_late(&demo, open, 1_000).await;
        pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_300, 5_300));
        pays(&demo, &bill, CHARGE, &[(open, 5_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (300, 300));
    }

    // For another visit, and nobody has taken it off the bill.
    let demo = clinic_day().await;
    let bill = owed(&demo, 31_000).await;
    let [first, second] = one_of_each(&demo, &bill).await;
    let claim = is_claimed(&demo, &[first]).await;
    let ahead = pays(&demo, &bill, CLAIM, &[(claim, 300)]).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 9_600 })).await;
    gets_back(&demo, ahead, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (9_600, 9_600));
    is_decided(&demo, claim, 1_000).await;
    pays(&demo, &bill, CHARGE, &[(second, 9_600)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 1_000));
}

/// A patient has paid too much for one visit. Only the balance says whether that was taken off the other one. When the money
/// is given back, they owe for the other visit what they owed before, either way. Whatever comes in later for the first visit
/// changes nothing about that, also when its charge was taken off and entered again.
#[tokio::test]
async fn a_balance_says_whether_money_that_was_left_over_is_in_it() {
    for (told, left, late, is_replaced) in [
        (9_300, 0, 0, false),
        (9_600, 300, 0, false),
        (9_300, 0, 700, false),
        (9_600, 300, 700, false),
        (9_300, 0, 700, true),
        (9_600, 300, 700, true),
    ] {
        let demo = clinic_day().await;
        let like = owed(&demo, 31_000).await;
        let [mut first, second] = one_of_each(&demo, &like).await;
        pays(&demo, &like, CHARGE, &[(first, 21_700)]).await;
        assert_eq!(figures(&demo, &like).await, (9_300, 9_300));
        let bill = another(&demo, &like, told, json!({})).await;
        if late > 0 {
            charged_late(&demo, first, late).await;
        }
        if is_replaced {
            first = has_price(&demo, first, 21_400, true).await;
        }
        let open = i64::from(late);
        let some = pays(&demo, &bill, CHARGE, &[(second, 300)]).await;
        assert_eq!(figures(&demo, &bill).await, (told - 300, 9_000 + open));
        let rest = pays(&demo, &bill, CHARGE, &[(second, 9_000)]).await;
        assert_eq!(figures(&demo, &bill).await, (left, open));
        for payment in [some, rest] {
            gets_back(&demo, payment, path::void_payment).await;
        }
        assert_eq!(figures(&demo, &bill).await, (told, 9_300 + open));
        // They pay for it once more by mistake, and get that back bit by bit. As long as it is here it pays for what is late.
        let mut since = 0;
        for cents in [1_000, -100, -900] {
            pays(&demo, &bill, CHARGE, &[(first, cents)]).await;
            since += cents;
            let balance = told - (since - late).max(0);
            let lines = 9_300 + open - i64::from(since);
            assert_eq!(
                figures(&demo, &bill).await,
                (balance, lines),
                "{told}: {since}"
            );
        }
        // Money goes back to them as a payment of less than nothing, and the second time it is more than was left over.
        for (cents, left) in [(-300, 9_600), (-100, 9_700)] {
            pays(&demo, &bill, CHARGE, &[(first, cents)]).await;
            let lines = i64::from(left) + open;
            assert_eq!(
                figures(&demo, &bill).await,
                (left, lines),
                "{told}: {cents}"
            );
        }
    }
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
