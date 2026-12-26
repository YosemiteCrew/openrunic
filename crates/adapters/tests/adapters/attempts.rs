//! Whoever got no answer asks again, and does not know whether the first attempt went through. With
//! the same key the second one does nothing twice.

use openrunic_adapters::mock::{Fault, Injection, Options};
use serde_json::{Value, json};

use crate::support::{Practice, change, request};

/// What the same key is refused with when it comes with something else.
const REUSED: &str = "idempotency_key_reused";

#[test]
fn a_second_attempt_gets_the_first_answer() {
    for operation in ["authorize", "sendFax", "sendMessage"] {
        let practice = Practice::new();
        let attempt = || practice.send(operation, request(operation)).unwrap();
        let first = attempt();
        assert_eq!(attempt(), first, "{operation}");
        // It is the key that makes it a second attempt, and not that everything else is the same.
        assert_ne!(practice.answer(operation, json!({})), first, "{operation}");
        assert_eq!(attempt(), first, "{operation}");
        // Nobody can tell from an answer whether it is an old one, so each of the four is noted.
        assert_eq!(practice.host.events.lock().unwrap().len(), 4);
    }
}

#[test]
fn a_second_attempt_moves_no_money_twice() {
    let practice = Practice::new();
    let hold = practice.answer("authorize", json!({ "amountMinorUnits": 4500 }));
    let charge = json!({
        "authorizationRef": hold["authorizationRef"],
        "amountMinorUnits": 4500,
        "idempotencyKey": "idem-charge",
    });
    let payment = practice.answer("capture", charge.clone());
    assert_eq!(practice.answer("capture", charge), payment);

    let refund =
        |amount: i64| json!({ "paymentRef": payment["paymentRef"], "amountMinorUnits": amount });
    let mut part = refund(2000);
    change(&mut part, json!({ "idempotencyKey": "idem-refund" }));
    let returned = practice.answer("refund", part.clone());
    assert_eq!(practice.answer("refund", part), returned);
    let refusal = practice.refusal("refund", refund(2501));
    assert_eq!(refusal, "refund_exceeds_payment");
    practice.answer("refund", refund(2500));
}

#[test]
fn an_answer_that_was_lost_is_there_for_whoever_asks_again() {
    let practice = Practice::with(|| Options {
        failures: vec![Injection {
            fault: Fault::MalformedResponse,
            operation: None,
            call: Some(1),
        }],
        ..Options::default()
    });
    for operation in ["authorize", "sendFax", "sendMessage"] {
        let attempt = |practice: &Practice| practice.send(operation, request(operation));
        let lost = attempt(&practice).unwrap_err();
        assert_eq!(lost.failure.kind(), "malformed_response");
        let noted = || practice.host.events.lock().unwrap().len();
        let before = noted();
        let expected = attempt(&Practice::new()).unwrap();
        assert_eq!(attempt(&practice).unwrap(), expected, "{operation}");
        assert_eq!(noted(), before + 1);
    }
}

#[test]
fn a_key_that_comes_back_with_something_else_is_refused() {
    let practice = Practice::new();
    for (operation, other) in [
        ("authorize", json!({ "amountMinorUnits": 4501 })),
        ("sendFax", json!({ "toNumber": "+15550102223" })),
        ("sendMessage", json!({ "body": "Your visit was moved." })),
    ] {
        let mut asked = request(operation);
        practice.send(operation, asked.clone()).unwrap();
        change(&mut asked, other);
        assert_eq!(practice.refusal(operation, asked), REUSED, "{operation}");
    }
}

#[test]
fn a_key_belongs_to_the_operation_that_it_came_with() {
    let practice = Practice::new();
    let key = json!("idem-visit-0001");
    let hold = practice.answer("authorize", json!({ "idempotencyKey": key }));
    let charge = json!({
        "authorizationRef": hold["authorizationRef"],
        "idempotencyKey": key,
    });
    assert_eq!(practice.answer("capture", charge)["amountMinorUnits"], 4500);
}

#[test]
fn a_key_stays_free_when_nothing_was_done() {
    let practice = Practice::new();
    let hold = practice.answer("authorize", json!({ "amountMinorUnits": 4500 }));
    let charge = |amount: i64| {
        json!({
            "authorizationRef": hold["authorizationRef"],
            "amountMinorUnits": amount,
            "idempotencyKey": "idem-charge",
        })
    };
    let refusal = practice.refusal("capture", charge(4501));
    assert_eq!(refusal, "capture_exceeds_authorization");
    practice.answer("capture", charge(4500));
    assert_eq!(practice.refusal("capture", charge(1)), REUSED);
}

#[test]
fn what_has_no_key_is_done_every_time() {
    let practice = Practice::new();
    let [first, second] = [(); 2].map(|()| practice.answer("storeCardOnFile", json!({})));
    assert_ne!(first["cardOnFileRef"], Value::Null);
    assert_ne!(first["cardOnFileRef"], second["cardOnFileRef"]);
}
