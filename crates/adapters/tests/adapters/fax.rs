//! A fax in memory arrives after a while, and one that is long does not.

use serde_json::{Value, json};

use crate::support::Practice;

fn send(practice: &Practice, pages: i32) -> Value {
    let receipt = practice.answer("sendFax", json!({ "pageCount": pages }));
    assert_eq!(receipt["status"], "queued");
    assert_eq!(receipt["pageCount"], pages);
    json!({ "faxRef": receipt["faxRef"] })
}

fn arrived(practice: &Practice, wanted: Value) -> Vec<Value> {
    let batch = practice.answer("fetchInboundFaxes", wanted);
    batch["faxes"].as_array().unwrap().clone()
}

#[test]
fn a_fax_arrives_after_somebody_has_asked_about_it_twice() {
    let practice = Practice::new();
    let fax = send(&practice, 50);
    for (attempts, status) in [(1, "sending"), (2, "delivered"), (3, "delivered")] {
        let report = practice.answer("getFaxStatus", fax.clone());
        assert_eq!(report["status"], status);
        assert_eq!(report["attempts"], attempts);
        assert_eq!(report["failureCode"], Value::Null);
    }
}

#[test]
fn a_fax_with_more_than_fifty_pages_fails_with_a_code_to_act_on() {
    let practice = Practice::new();
    let fax = send(&practice, 51);
    for _ in 0..2 {
        let report = practice.answer("getFaxStatus", fax.clone());
        assert_eq!(report["status"], "failed");
        assert_eq!(report["failureCode"], "line_busy");
    }
    let refusal = practice.refusal("getFaxStatus", json!({ "faxRef": "fax_missing" }));
    assert_eq!(refusal, "unknown_reference");
}

#[test]
fn the_same_two_faxes_have_arrived_whenever_somebody_looks() {
    let practice = Practice::new();
    let both = arrived(&practice, json!({}));
    assert_eq!(both.len(), 2);
    assert_ne!(both[0]["faxRef"], both[1]["faxRef"]);
    assert_eq!(arrived(&practice, json!({ "limit": null })), both);
    assert_eq!(arrived(&practice, json!({ "limit": 1 })), both[..1]);
    assert_eq!(
        arrived(&practice, json!({ "since": both[1]["receivedAt"] })),
        both[1..]
    );
    assert!(arrived(&practice, json!({ "since": "2030-01-01T00:00:00Z" })).is_empty());
}
