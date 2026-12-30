//! A service is taken off a visit after the patient was told what it costs. What takes its place on the statement is the same
//! service, entered again. Everything else that comes in is new to them.

use openrunic_api_payments::path;
use serde_json::json;

use crate::{
    bills::{
        CHARGE, CLAIM, also_done, both_charges, charged_late, figures, gets_back, has_price,
        insurer_pays, is_claimed, is_corrected, is_decided, is_from_now, is_given_up, is_voided,
        pays,
    },
    support::{Step, becomes, clinic_day, owed, twenty_five_dollars},
};

/// Another service comes in late, before the one is taken off or after that. It was never on the bill, so nobody is asked for
/// it there, whatever is paid and given back.
#[tokio::test]
async fn another_service_does_not_take_the_place_of_one_that_is_gone() {
    let services = [
        json!({ "code": "DEMO-VACCINE-1", "display": "Giving a vaccine" }),
        // It has the same number in another list of services.
        json!({ "codeSystem": "http://example.invalid/fs/other-procedures" }),
    ];
    for (service, take_back) in services
        .into_iter()
        .zip([path::refund_payment as Step, path::void_payment])
    {
        for comes_first in [false, true] {
            let demo = clinic_day().await;
            let bill = owed(&demo, 7_500).await;
            is_from_now(&demo, &bill).await;
            let [stays, goes] = both_charges(&demo, &bill).await;
            if !comes_first {
                is_voided(&demo, goes).await;
            }
            let late = also_done(&demo, goes, 3_000, service.clone()).await;
            is_voided(&demo, goes).await;
            assert_eq!(figures(&demo, &bill).await, (7_500, 8_300));

            let first = pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
            assert_eq!(figures(&demo, &bill).await, (5_000, 8_000));
            let other = pays(&demo, &bill, CHARGE, &[(late, 3_000)]).await;
            assert_eq!(figures(&demo, &bill).await, (5_000, 5_000));
            gets_back(&demo, other, take_back).await;
            assert_eq!(figures(&demo, &bill).await, (5_000, 8_000));
            gets_back(&demo, first, take_back).await;
            assert_eq!(figures(&demo, &bill).await, (5_300, 8_300));
            pays(&demo, &bill, CHARGE, &[(stays, 5_300)]).await;
            assert_eq!(figures(&demo, &bill).await, (0, 3_000));
        }
    }
}

/// They had paid for the service that is gone. That has paid for the rest of what the bill asks for, and not for what came in
/// late.
#[tokio::test]
async fn what_was_paid_for_a_service_that_is_gone_does_not_pay_for_another_one() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    let paid = pays(&demo, &bill, CHARGE, &[(goes, 2_200)]).await;
    is_voided(&demo, goes).await;
    let vaccine = json!({ "code": "DEMO-VACCINE-1" });
    also_done(&demo, goes, 3_000, vaccine).await;
    pays(&demo, &bill, CHARGE, &[(stays, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (3_000, 6_000));
    gets_back(&demo, paid, path::refund_payment).await;
    assert_eq!(figures(&demo, &bill).await, (5_200, 8_200));
}

/// The service is entered again at another price, and besides that another one comes in late. The first is on the bill as far as
/// it was before, and the other one is not. Somebody may also enter the right one before they take the wrong one off.
#[tokio::test]
async fn the_same_service_takes_the_place_of_one_that_is_gone() {
    for comes_first in [false, true] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        is_from_now(&demo, &bill).await;
        let [stays, goes] = both_charges(&demo, &bill).await;
        let vaccine = json!({ "code": "DEMO-VACCINE-1" });
        also_done(&demo, goes, 3_000, vaccine).await;
        if !comes_first {
            is_voided(&demo, goes).await;
        }
        let again = charged_late(&demo, goes, 2_500).await;
        is_voided(&demo, goes).await;

        let first = pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
        assert_eq!(figures(&demo, &bill).await, (7_200, 10_500));
        let second = pays(&demo, &bill, CHARGE, &[(again, 2_500)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 8_000));
        for (payment, left) in [(first, (5_300, 8_300)), (second, (7_500, 10_800))] {
            gets_back(&demo, payment, path::refund_payment).await;
            assert_eq!(figures(&demo, &bill).await, left);
        }
    }
}

/// One line is taken off, and two are entered for the same service, one for each side. Together they count up to what the
/// patient was told about it.
#[tokio::test]
async fn a_service_counts_once_however_often_it_is_entered_again() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    is_from_now(&demo, &bill).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    is_voided(&demo, goes).await;
    let left = charged_late(&demo, goes, 1_500).await;
    let right = charged_late(&demo, goes, 1_500).await;
    for (charge, cents, says) in [
        (stays, 300, (7_200, 8_000)),
        (left, 1_500, (5_700, 6_500)),
        (right, 1_500, (5_000, 5_000)),
    ] {
        pays(&demo, &bill, CHARGE, &[(charge, cents)]).await;
        assert_eq!(figures(&demo, &bill).await, says);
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

/// The bill asks for what a claim has left to the patient. The claim is voided, and one of the services on it is taken off and
/// entered again. All of that together still counts up to what they were told about the claim.
#[tokio::test]
async fn a_service_from_a_claim_can_be_entered_again() {
    let demo = clinic_day().await;
    let bill = owed(&demo, 7_500).await;
    let [stays, goes] = both_charges(&demo, &bill).await;
    let claim = is_claimed(&demo, &[stays, goes]).await;
    is_decided(&demo, claim, 4_000).await;
    is_corrected(&demo, &bill, json!({ "balanceCents": 1_500 })).await;
    becomes(&demo, claim, json!({ "status": "VOID" })).await;
    is_voided(&demo, goes).await;
    let again = charged_late(&demo, goes, 2_600).await;
    pays(&demo, &bill, CHARGE, &[(again, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (1_000, 7_400));
    pays(&demo, &bill, CHARGE, &[(stays, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (0, 6_400));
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
            has_price(&demo, told, 3_500, false).await;
            pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
            assert_eq!(figures(&demo, &bill).await, (900, 3_900));
            gets_back(&demo, paid, path::refund_payment).await;
        } else {
            becomes(&demo, claim, json!({ "status": "VOID" })).await;
            has_price(&demo, told, 3_500, false).await;
            pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
        }
        assert_eq!(figures(&demo, &bill).await, (1_400, 4_400), "{payer}");
        pays(&demo, &bill, CHARGE, &[(told, 1_400)]).await;
        assert_eq!(figures(&demo, &bill).await, (0, 3_000), "{payer}");
    }
}

/// A vaccine comes in late and the patient pays for it, all or a part. It is taken off, and entered again as two that cost as
/// much together. What they have paid is for these two, by themselves and when one of them is on a claim with what the bill
/// asks for. So the bill stays as it is.
#[tokio::test]
async fn what_was_paid_for_a_late_service_is_for_all_that_it_is_entered_as_again() {
    for paid in [1_500, 3_000] {
        let demo = clinic_day().await;
        let (bill, told) = twenty_five_dollars(&demo).await;
        is_from_now(&demo, &bill).await;
        let vaccine = json!({ "code": "DEMO-VACCINE-1" });
        let wrong = also_done(&demo, told, 3_000, vaccine).await;
        let payment = pays(&demo, &bill, CHARGE, &[(wrong, paid)]).await;
        let open = i64::from(3_000 - paid);
        assert_eq!(figures(&demo, &bill).await, (2_500, 2_500 + open));

        is_voided(&demo, wrong).await;
        charged_late(&demo, wrong, 500).await;
        let second = charged_late(&demo, wrong, 2_500).await;
        pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_400, 2_400 + open));
        let claim = is_claimed(&demo, &[told, second]).await;
        is_decided(&demo, claim, 7_000).await;
        pays(&demo, &bill, CLAIM, &[(claim, 100)]).await;
        assert_eq!(figures(&demo, &bill).await, (2_300, 2_300 + open));
        gets_back(&demo, payment, path::refund_payment).await;
        assert_eq!(figures(&demo, &bill).await, (2_300, 5_300));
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

/// They have paid for a service that came in late. It is taken off and entered again, and their money is for that one now. The
/// bill never asked for either. Only when it is gone for good has the money paid for the rest of the visit.
#[tokio::test]
async fn what_was_paid_for_a_late_service_is_for_it_when_it_is_entered_again() {
    let demo = clinic_day().await;
    let (bill, told) = twenty_five_dollars(&demo).await;
    is_from_now(&demo, &bill).await;
    let vaccine = json!({ "code": "DEMO-VACCINE-1" });
    let late = also_done(&demo, told, 1_000, vaccine).await;
    pays(&demo, &bill, CHARGE, &[(late, 1_000)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_500, 2_500));
    is_voided(&demo, late).await;
    let again = charged_late(&demo, late, 1_400).await;
    pays(&demo, &bill, CHARGE, &[(told, 500)]).await;
    assert_eq!(figures(&demo, &bill).await, (2_000, 2_400));
    is_voided(&demo, again).await;
    pays(&demo, &bill, CHARGE, &[(told, 100)]).await;
    assert_eq!(figures(&demo, &bill).await, (900, 900));
}

/// The practice has asked for less for a service, and then it is taken off and entered again at the full price. The bill goes on
/// asking for what the patient was told, less what was given up. The rest is new to them. When the practice gives it up once
/// more for the new one, that is no second time. Only when it gives up more than before the bill asks for less.
#[tokio::test]
async fn what_was_given_up_stays_off_a_bill_when_the_service_is_entered_again() {
    for (once_more, left, open) in [(0, 6_700, 7_200), (500, 6_700, 6_700), (700, 6_500, 6_500)] {
        let demo = clinic_day().await;
        let bill = owed(&demo, 7_500).await;
        is_from_now(&demo, &bill).await;
        let [stays, goes] = both_charges(&demo, &bill).await;
        is_given_up(&demo, &bill, CHARGE, goes, 500).await;
        assert_eq!(figures(&demo, &bill).await, (7_000, 7_000));
        is_voided(&demo, goes).await;
        let again = charged_late(&demo, goes, 2_200).await;
        pays(&demo, &bill, CHARGE, &[(stays, 300)]).await;
        if once_more > 0 {
            is_given_up(&demo, &bill, CHARGE, again, once_more).await;
        }
        assert_eq!(figures(&demo, &bill).await, (left, open), "{once_more}");
        pays(&demo, &bill, CHARGE, &[(again, 2_200 - once_more)]).await;
        assert_eq!(figures(&demo, &bill).await, (5_000, 5_000), "{once_more}");
    }
}
