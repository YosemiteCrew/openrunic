//! An order in memory is on its way for a while, and its result has something in it that is worth
//! seeing first.

use serde_json::{Value, json};

use crate::support::Practice;

/// Orders a test, and returns what the laboratory calls it.
fn order(practice: &Practice) -> Value {
    let receipt = practice.answer("placeOrder", json!({}));
    assert_eq!(receipt["status"], "received");
    receipt["orderRef"].clone()
}

fn results(practice: &Practice, wanted: Value) -> Vec<Value> {
    let batch = practice.answer("fetchResults", wanted);
    batch["results"].as_array().unwrap().clone()
}

#[test]
fn an_order_gets_one_step_further_whenever_somebody_asks() {
    let practice = Practice::new();
    let question = json!({ "orderRef": order(&practice) });
    let first = practice.answer("getOrderStatus", question.clone());
    assert_eq!(first["status"], "in_transit");
    assert_eq!(first["collectedAt"], first["updatedAt"]);
    for status in ["in_progress", "resulted", "resulted"] {
        let report = practice.answer("getOrderStatus", question.clone());
        assert_eq!(report["status"], status);
        assert_eq!(report["collectedAt"], first["collectedAt"]);
        assert_ne!(report["updatedAt"], first["updatedAt"]);
    }
}

#[test]
fn a_result_has_one_value_that_is_too_high_and_is_handed_out_once() {
    let practice = Practice::new();
    let ordered = order(&practice);
    let found = results(&practice, json!({}));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["orderRef"], ordered);
    assert_eq!(found[0]["abnormal"], true);
    let flags = found[0]["observations"].as_array().unwrap().iter();
    let flags: Vec<_> = flags.map(|value| &value["flag"]).collect();
    assert_eq!(flags, ["normal", "high"]);
    assert!(results(&practice, json!({})).is_empty());
}

#[test]
fn an_order_can_be_taken_back_until_it_has_a_result() {
    let practice = Practice::new();
    let open = json!({ "orderRef": order(&practice) });
    let answer = practice.answer("cancelOrder", open.clone());
    assert_eq!(answer["status"], "cancelled");
    assert_eq!(
        practice.answer("getOrderStatus", open)["status"],
        "cancelled"
    );
    assert!(results(&practice, json!({})).is_empty());

    let finished = json!({ "orderRef": order(&practice) });
    assert_eq!(results(&practice, json!({})).len(), 1);
    assert_eq!(
        practice.refusal("cancelOrder", finished.clone()),
        "already_resulted"
    );
    assert_eq!(
        practice.answer("getOrderStatus", finished)["status"],
        "resulted"
    );
}

#[test]
fn an_order_that_was_never_placed_is_not_known() {
    let practice = Practice::new();
    order(&practice);
    for operation in ["cancelOrder", "getOrderStatus"] {
        let refusal = practice.refusal(operation, json!({ "orderRef": "ord_missing" }));
        assert_eq!(refusal, "unknown_reference");
    }
}

#[test]
fn results_begin_at_the_time_that_was_asked_for_and_are_no_more_than_wanted() {
    let practice = Practice::new();
    let accepted = [(); 4].map(|()| practice.answer("placeOrder", json!({}))["acceptedAt"].clone());
    let at = |since: &Value, limit: Value| json!({ "since": since, "limit": limit });
    assert!(results(&practice, at(&json!("2030-01-01T00:00:00Z"), json!(5))).is_empty());
    assert_eq!(results(&practice, at(&accepted[1], json!(2))).len(), 2);
    assert_eq!(results(&practice, at(&accepted[3], Value::Null)).len(), 1);
    assert_eq!(results(&practice, json!({ "limit": null })).len(), 1);
}
