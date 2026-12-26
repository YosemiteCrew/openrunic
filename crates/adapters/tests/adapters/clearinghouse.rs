//! A claim in memory is acknowledged and then paid, once each.

use serde_json::{Value, json};

use crate::support::{MOST, Practice};

/// Sends a claim over this amount, and says when it arrived.
fn submit(practice: &Practice, amount: i64) -> (Value, Value) {
    let changes = json!({ "meta": { "totalChargedMinorUnits": amount } });
    let receipt = practice.answer("submitClaim", changes);
    (
        receipt["submissionRef"].clone(),
        receipt["acceptedAt"].clone(),
    )
}

/// Which claims are acknowledged.
fn acknowledged(practice: &Practice, wanted: Value) -> Vec<Value> {
    let batch = practice.answer("fetchAcknowledgements", wanted);
    let acknowledgements = batch["acknowledgements"].as_array().unwrap();
    let claim = |acknowledgement: &Value| acknowledgement["submissionRef"].clone();
    acknowledgements.iter().map(claim).collect()
}

/// What is paid.
fn paid(practice: &Practice, wanted: Value) -> Vec<Value> {
    let batch = practice.answer("fetchRemittances", wanted);
    batch["files"].as_array().unwrap().clone()
}

#[test]
fn a_claim_is_acknowledged_and_then_paid_and_each_of_it_once() {
    let practice = Practice::new();
    let (claim, _) = submit(&practice, 24_500);
    assert!(paid(&practice, json!({})).is_empty());
    assert_eq!(acknowledged(&practice, json!({})), [claim]);
    assert!(acknowledged(&practice, json!({})).is_empty());
    let files = paid(&practice, json!({}));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["totalPaidMinorUnits"], 19_600);
    assert_eq!(files[0]["payerId"], "payer-0001");
    let envelope = "ST*835*0001~CLP*PCN0001*1*245.00*196.00~SE*3*0001~";
    assert_eq!(files[0]["edi835"], envelope);
    assert!(paid(&practice, json!({})).is_empty());
}

#[test]
fn a_payer_pays_four_fifths_to_the_nearest_unit() {
    let practice = Practice::new();
    let amounts = [
        (0, 0),
        (1, 1),
        (2, 2),
        (3, 2),
        (4, 3),
        (5, 4),
        (7, 6),
        (8, 6),
        (101, 81),
        (1203, 962),
    ];
    for (charged, _) in amounts {
        submit(&practice, charged);
    }
    acknowledged(&practice, json!({}));
    let files = paid(&practice, json!({ "limit": 500 }));
    let paid: Vec<_> = files
        .iter()
        .map(|file| &file["totalPaidMinorUnits"])
        .collect();
    assert_eq!(paid, amounts.map(|(_, paid)| paid));
    let last = files.last().unwrap()["edi835"].as_str().unwrap();
    assert!(last.contains("*12.03*9.62~"), "{last}");
}

#[test]
fn the_largest_amount_there_is_can_be_claimed() {
    let practice = Practice::new();
    submit(&practice, MOST);
    acknowledged(&practice, json!({}));
    let paid = paid(&practice, json!({}))[0]["totalPaidMinorUnits"].as_i64();
    assert_eq!(paid, Some(MOST - MOST / 5));
}

#[test]
fn a_batch_begins_at_the_time_that_was_asked_for_and_is_no_longer_than_wanted() {
    let practice = Practice::new();
    let [first, second, third, last] = [100, 200, 300, 400].map(|amount| submit(&practice, amount));
    let from = |(_, at): &(Value, Value), limit: Value| json!({ "since": at, "limit": limit });
    let never = json!({ "since": "2030-01-01T00:00:00Z" });

    assert!(acknowledged(&practice, never.clone()).is_empty());
    let middle = acknowledged(&practice, from(&second, json!(2)));
    assert_eq!(middle, [second.0.clone(), third.0]);
    let end = acknowledged(&practice, from(&last, Value::Null));
    assert_eq!(end, std::slice::from_ref(&last.0));
    assert_eq!(acknowledged(&practice, json!({})), [first.0]);

    let amounts = |wanted| {
        let files = paid(&practice, wanted).into_iter();
        files
            .map(|file| file["totalPaidMinorUnits"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    assert!(amounts(never).is_empty());
    assert_eq!(amounts(from(&second, json!(2))), [160, 240]);
    assert_eq!(amounts(from(&last, Value::Null)), [320]);
    assert_eq!(amounts(json!({})), [80]);
}

#[test]
fn an_answer_about_coverage_carries_the_reference_to_ask_about_it() {
    let practice = Practice::new();
    let answer = practice.answer("checkEligibility", json!({}));
    let reference = answer["traceRef"].as_str().unwrap();
    let envelope = answer["edi271"].as_str().unwrap();
    assert!(
        envelope.contains(&format!("~TRN*2*{reference}*")),
        "{envelope}"
    );
}
