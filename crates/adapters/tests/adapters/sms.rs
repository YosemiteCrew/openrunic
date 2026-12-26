//! A message in memory arrives, unless its number is one that nothing reaches.

use serde_json::{Value, json};

use crate::support::Practice;

fn arrived(practice: &Practice, wanted: Value) -> Vec<Value> {
    let batch = practice.answer("fetchInboundMessages", wanted);
    batch["messages"].as_array().unwrap().clone()
}

/// What the vendor says about a message to a number, one time after the other.
fn statuses(practice: &Practice, number: &str) -> [Value; 3] {
    let receipt = practice.answer("sendMessage", json!({ "toNumber": number }));
    assert_eq!(receipt["status"], "queued");
    let question = json!({ "messageRef": receipt["messageRef"] });
    [(); 3].map(|()| {
        let report = practice.answer("getMessageStatus", question.clone());
        json!([report["status"], report["failureCode"]])
    })
}

#[test]
fn a_message_arrives_after_somebody_has_asked_about_it_twice() {
    let expected = [
        json!(["sent", null]),
        json!(["delivered", null]),
        json!(["delivered", null]),
    ];
    assert_eq!(statuses(&Practice::new(), "+15550103333"), expected);
}

#[test]
fn a_number_that_ends_in_four_zeros_is_never_reached() {
    let practice = Practice::new();
    let expected = json!(["undeliverable", "unreachable_destination"]);
    assert_eq!(
        statuses(&practice, "+15550100000"),
        [(); 3].map(|()| expected.clone())
    );
    let refusal = practice.refusal("getMessageStatus", json!({ "messageRef": "msg_missing" }));
    assert_eq!(refusal, "unknown_reference");
}

#[test]
fn a_message_is_charged_for_every_part_that_the_network_makes_of_it() {
    let practice = Practice::new();
    for (body, parts) in [
        ("x".to_owned(), 1),
        ("x".repeat(160), 1),
        ("x".repeat(161), 2),
        ("\u{e9}".repeat(306), 2),
        ("x".repeat(307), 3),
        ("x".repeat(1600), 11),
        // An emoji is one character to a reader and two to the network.
        ("\u{1f600}".repeat(80), 1),
        ("\u{1f600}".repeat(81), 2),
    ] {
        let receipt = practice.answer("sendMessage", json!({ "body": body }));
        assert_eq!(receipt["segments"], parts, "{}", body.chars().count());
    }
}

#[test]
fn one_of_the_messages_that_have_arrived_is_always_an_opt_out() {
    let practice = Practice::new();
    let both = arrived(&practice, json!({}));
    let read = |message: &Value| json!([message["body"], message["keyword"]]);
    let expected = json!([
        ["STOP", "stop"],
        ["Can I move my appointment to Thursday?", null]
    ]);
    assert_eq!(both.iter().map(read).collect::<Value>(), expected);
    assert_eq!(arrived(&practice, json!({ "limit": null })), both);
    assert_eq!(arrived(&practice, json!({ "limit": 1 })), both[..1]);
    assert_eq!(
        arrived(&practice, json!({ "since": both[1]["receivedAt"] })),
        both[1..]
    );
    assert!(arrived(&practice, json!({ "since": "2030-01-01T00:00:00Z" })).is_empty());
}
