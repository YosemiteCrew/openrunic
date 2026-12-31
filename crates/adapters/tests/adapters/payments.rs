//! Money in memory goes in one direction and never further than it was allowed to.

use serde_json::{Value, json};

use crate::support::{MOST, Practice};

/// Holds an amount on a card, and returns what to charge it by.
fn held(practice: &Practice, amount: i64) -> Value {
    let answer = practice.answer("authorize", json!({ "amountMinorUnits": amount }));
    assert_eq!(answer["status"], "authorized");
    answer["authorizationRef"].clone()
}

/// The charge or the refund of an amount.
fn of(name: &str, reference: &Value, amount: i64) -> Value {
    json!({ name: reference, "amountMinorUnits": amount })
}

#[test]
fn a_payment_can_be_given_back_until_nothing_is_left_of_it() {
    let practice = Practice::new();
    let hold = held(&practice, 4500);
    let payment = practice.answer("capture", of("authorizationRef", &hold, 4000));
    assert_eq!(payment["authorizationRef"], hold);
    assert_eq!(payment["amountMinorUnits"], 4000);
    let payment = &payment["paymentRef"];
    for (amount, too_much) in [(500, 3501), (3500, 1)] {
        let refund = practice.answer("refund", of("paymentRef", payment, amount));
        assert_eq!(refund["amountMinorUnits"], amount);
        assert_eq!(refund["currency"], "USD");
        let refusal = practice.refusal("refund", of("paymentRef", payment, too_much));
        assert_eq!(refusal, "refund_exceeds_payment");
    }
}

#[test]
fn a_card_that_is_declined_is_an_answer_and_holds_nothing() {
    let practice = Practice::new();
    held(&practice, 500_000);
    let answer = practice.answer("authorize", json!({ "amountMinorUnits": 500_001 }));
    assert_eq!(answer["status"], "declined");
    assert_eq!(answer["declineCode"], "limit_exceeded");
    let declined = of("authorizationRef", &answer["authorizationRef"], 1);
    assert_eq!(
        practice.refusal("capture", declined),
        "unknown_authorization"
    );
}

#[test]
fn nothing_is_charged_twice_or_beyond_what_was_held() {
    let practice = Practice::new();
    let hold = held(&practice, 4500);
    let refusal = practice.refusal("capture", of("authorizationRef", &hold, 4501));
    assert_eq!(refusal, "capture_exceeds_authorization");
    practice.answer("capture", of("authorizationRef", &hold, 4500));
    let refusal = practice.refusal("capture", of("authorizationRef", &hold, 1));
    assert_eq!(refusal, "already_captured");
    let refusal = practice.refusal("refund", of("paymentRef", &json!("pay_missing"), 100));
    assert_eq!(refusal, "unknown_payment");
}

#[test]
fn a_plan_is_for_a_card_that_is_kept_and_adds_up_to_the_balance() {
    let practice = Practice::new();
    let card = practice.answer("storeCardOnFile", json!({}))["cardOnFileRef"].clone();
    let plan = |total: i64, each: i64, number: i32| {
        json!({
            "cardOnFileRef": card,
            "totalMinorUnits": total,
            "installmentMinorUnits": each,
            "installments": number,
        })
    };
    let answer = practice.answer("createPaymentPlan", plan(12_000, 3000, 4));
    assert_eq!(answer["remainingMinorUnits"], 12_000);
    assert_eq!(answer["installmentsRemaining"], 4);
    assert_eq!(answer["nextChargeOn"], "2026-02-01");
    for (total, each, number) in [(12_000, 3000, 3), (12_001, 3000, 4), (MOST, MOST, 60)] {
        let refusal = practice.refusal("createPaymentPlan", plan(total, each, number));
        assert_eq!(refusal, "plan_does_not_balance");
    }
    let nobodys = json!({ "cardOnFileRef": "cof_missing" });
    assert_eq!(
        practice.refusal("createPaymentPlan", nobodys),
        "unknown_card_reference"
    );
}

#[test]
fn a_card_that_is_kept_is_plainly_made_up_and_has_not_expired() {
    let practice = Practice::new();
    let cards: Vec<_> = (0..200)
        .map(|_| practice.answer("storeCardOnFile", json!({})))
        .collect();
    let every = |field: &str| {
        let mut values: Vec<_> = cards.iter().map(|card| card[field].to_string()).collect();
        values.sort_by_key(|value| (value.len(), value.clone()));
        values.dedup();
        values
    };
    assert_eq!(
        every("brandCode"),
        [r#""synthetic_network_a""#, r#""synthetic_network_b""#]
    );
    assert_eq!(
        every("expiryMonth"),
        (1..=12).map(|month| month.to_string()).collect::<Vec<_>>()
    );
    assert_eq!(every("expiryYear"), ["2029", "2030", "2031"]);
    assert!(
        cards
            .iter()
            .any(|card| card["last4"].as_str().unwrap().starts_with('0'))
    );
}
