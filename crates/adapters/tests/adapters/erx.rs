//! A prescription in memory takes the way that one takes through a network, and that way has a
//! point after which it cannot be taken back.

use serde_json::{Value, json};

use crate::support::Practice;

/// Sends a prescription, and has the network ask about it that many times. Returns what to ask by.
fn sent(practice: &Practice, steps: usize) -> Value {
    let receipt = practice.answer("transmitPrescription", json!({}));
    assert_eq!(receipt["status"], "queued");
    let reference = json!({ "transmissionRef": receipt["transmissionRef"] });
    for _ in 0..steps {
        practice.answer("getTransmissionStatus", reference.clone());
    }
    reference
}

/// What the network says about a prescription, and everything it said before that.
fn status(practice: &Practice, reference: &Value) -> (Value, Vec<Value>) {
    let report = practice.answer("getTransmissionStatus", reference.clone());
    let history = report["history"].as_array().unwrap();
    let history = history
        .iter()
        .map(|event| event["status"].clone())
        .collect();
    (report["status"].clone(), history)
}

#[test]
fn a_prescription_gets_one_step_further_whenever_somebody_asks() {
    let practice = Practice::new();
    let reference = sent(&practice, 0);
    let all = [json!("queued"), json!("transmitted"), json!("filled")];
    for so_far in [2, 3, 3] {
        let (now, history) = status(&practice, &reference);
        assert_eq!(history, all[..so_far]);
        assert_eq!(now, all[so_far - 1]);
    }
}

#[test]
fn a_prescription_that_waits_is_cancelled_and_one_that_has_left_is_asked_back() {
    let practice = Practice::new();
    let waiting = sent(&practice, 0);
    let answer = practice.answer("cancelPrescription", waiting.clone());
    assert_eq!(answer["status"], "cancelled");
    let expected = [json!("queued"), json!("cancelled")];
    assert_eq!(
        status(&practice, &waiting),
        (json!("cancelled"), expected.to_vec())
    );

    let on_its_way = sent(&practice, 1);
    let answer = practice.answer("cancelPrescription", on_its_way.clone());
    assert_eq!(answer["status"], "cancel_requested");
    let expected = ["queued", "transmitted", "cancel_requested", "cancelled"].map(Value::from);
    assert_eq!(
        status(&practice, &on_its_way),
        (json!("cancelled"), expected.to_vec())
    );
}

#[test]
fn whoever_cancels_twice_finds_out_what_is_so_and_changes_nothing() {
    let practice = Practice::new();
    let on_its_way = sent(&practice, 1);
    for _ in 0..2 {
        let answer = practice.answer("cancelPrescription", on_its_way.clone());
        assert_eq!(answer["status"], "cancel_requested");
    }
    let (_, history) = status(&practice, &on_its_way);
    assert_eq!(history.len(), 4);
    let answer = practice.answer("cancelPrescription", on_its_way.clone());
    assert_eq!(answer["status"], "cancelled");
    assert_eq!(
        status(&practice, &on_its_way),
        (json!("cancelled"), history)
    );
}

#[test]
fn a_prescription_that_was_dispensed_cannot_be_taken_back() {
    let practice = Practice::new();
    let dispensed = sent(&practice, 2);
    let refusal = practice.refusal("cancelPrescription", dispensed.clone());
    assert_eq!(refusal, "already_dispensed");
    assert_eq!(status(&practice, &dispensed).0, "filled");
}

#[test]
fn a_prescription_that_was_never_sent_is_not_known() {
    let practice = Practice::new();
    for operation in ["getTransmissionStatus", "cancelPrescription"] {
        let refusal = practice.refusal(operation, json!({ "transmissionRef": "rx_missing" }));
        assert_eq!(refusal, "unknown_reference");
    }
}

#[test]
fn a_plan_can_say_everything_that_a_plan_may_say() {
    let practice = Practice::new();
    let answers: Vec<_> = (0..60)
        .map(|_| {
            practice.answer(
                "checkFormulary",
                json!({ "drugCodeSystem": "urn:invented" }),
            )
        })
        .collect();
    for status in ["on_formulary", "off_formulary", "unknown"] {
        let mut with_it = answers.iter().filter(|answer| answer["status"] == status);
        let first = with_it.next().unwrap();
        assert_eq!(first["priorAuthRequired"], status == "off_formulary");
    }
    let alternatives = |answer: &Value| answer["alternatives"].as_array().unwrap().len();
    for number in 0..=2 {
        assert!(answers.iter().any(|answer| alternatives(answer) == number));
    }
    let expected = json!({
        "drugCode": "ALT-2",
        "drugCodeSystem": "urn:invented",
        "display": "Synthetic alternative 2",
        "tier": 2,
    });
    let two = answers.iter().find(|answer| alternatives(answer) == 2);
    assert_eq!(two.unwrap()["alternatives"][1], expected);
}
