//! A room in memory is open for one visit, and nobody gets in when that is over.

use jiff::SignedDuration;
use openrunic_adapters::mock::Options;
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::support::{EPOCH, Practice};

/// Opens a room, and returns what to enter it by.
fn open(practice: &Practice) -> Value {
    let room = practice.answer("createVisitRoom", json!({}));
    assert_eq!(room["status"], "open");
    json!({ "roomRef": room["roomRef"] })
}

#[test]
fn a_room_has_an_address_that_leads_nowhere() {
    let room = Practice::new().answer("createVisitRoom", json!({}));
    let reference = room["roomRef"].as_str().unwrap();
    assert_eq!(
        room["joinUrl"],
        format!("https://rooms.invalid/{reference}")
    );
}

#[test]
fn everybody_has_a_token_of_their_own() {
    let practice = Practice::new();
    let room = open(&practice);
    let digits = [
        "f7b3", "bab3", "1ee1", "610d", "5953", "153d", "3f4b", "3408", "d7c6", "02b9", "4538",
        "ccbf",
    ];
    for (role, digits) in [("guest", &digits[..6]), ("host", &digits[6..])] {
        let mut asked = room.clone();
        asked["role"] = json!(role);
        let token = practice.answer("issueJoinToken", asked);
        assert_eq!(token["role"], role);
        assert_eq!(token["roomRef"], room["roomRef"]);
        assert_eq!(token["token"], format!("{role}.{}", digits.concat()));
    }
}

#[test]
fn a_room_is_closed_once_and_nobody_enters_it_after_that() {
    let practice = Practice::new();
    let room = open(&practice);
    let ended = practice.answer("endVisitRoom", room.clone());
    assert_eq!(ended["status"], "ended");
    assert_eq!(ended["durationSeconds"], 2);
    assert_eq!(
        practice.refusal("issueJoinToken", room.clone()),
        "room_not_open"
    );
    assert_eq!(practice.refusal("endVisitRoom", room), "room_already_ended");
}

#[test]
fn a_room_that_was_never_opened_is_not_known() {
    let practice = Practice::new();
    open(&practice);
    for operation in ["issueJoinToken", "endVisitRoom"] {
        let refusal = practice.refusal(operation, json!({ "roomRef": "room_missing" }));
        assert_eq!(refusal, "unknown_room");
    }
}

#[test]
fn a_visit_does_not_last_less_than_no_time_when_the_clock_is_put_back() {
    let practice = Practice::with(|| {
        let mut time = EPOCH.parse::<Instant>().unwrap();
        let back = move || {
            time = Instant::from(*time - SignedDuration::from_mins(1));
            time
        };
        Options {
            clock: Box::new(back),
            ..Options::default()
        }
    });
    let ended = practice.answer("endVisitRoom", open(&practice));
    assert_eq!(ended["durationSeconds"], 0);
}
