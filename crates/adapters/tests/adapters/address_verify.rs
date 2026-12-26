//! What the post thinks of an address, for each of the three things it can think.

use openrunic_adapters::{Failure, Feature, mock::Options};
use serde_json::{Value, json};

use crate::support::Practice;

#[test]
fn a_postal_code_decides_whether_an_address_is_right_mended_or_lost() {
    let practice = Practice::new();
    for (code, status, written) in [
        ("99001", "verified", json!("99001")),
        ("99001-0123", "verified", json!("99001-0123")),
        ("901", "corrected", json!("00901")),
        ("1", "corrected", json!("00001")),
        ("9900", "corrected", json!("09900")),
        ("990012", "unverifiable", Value::Null),
        ("99001-", "unverifiable", Value::Null),
        ("99001-012", "unverifiable", Value::Null),
        ("99001-01234", "unverifiable", Value::Null),
        ("901-0123", "unverifiable", Value::Null),
        ("XX-1", "unverifiable", Value::Null),
        ("9900A", "unverifiable", Value::Null),
        ("\u{663}\u{663}\u{663}", "unverifiable", Value::Null),
    ] {
        let answer = practice.answer("verifyAddress", json!({ "postalCode": code }));
        assert_eq!(answer["status"], status, "{code}");
        assert_eq!(answer["normalized"]["postalCode"], written, "{code}");
        assert_eq!(answer["latitude"].is_null(), written.is_null(), "{code}");
        assert_eq!(
            answer["deliveryPointCode"].is_null(),
            written.is_null(),
            "{code}"
        );
    }
}

#[test]
fn an_address_comes_back_as_the_post_writes_it() {
    let practice = Practice::new();
    let typed = json!({ "line1": " 42 Invented Lane ", "state": "zz", "countryCode": "us" });
    let answer = practice.answer("verifyAddress", typed);
    let expected = json!({
        "line1": "42 INVENTED LANE",
        "line2": "APT 7",
        "city": "TESTVILLE",
        "state": "ZZ",
        "postalCode": "99001",
        "countryCode": "US",
    });
    assert_eq!(answer["normalized"], expected);
    let shorter = practice.answer("verifyAddress", json!({ "line2": null }));
    assert_eq!(shorter["normalized"]["line2"], Value::Null);
}

#[test]
fn where_an_address_is_comes_only_from_a_vendor_that_knows() {
    for (feature, field, other) in [
        (Feature::Geocode, "latitude", "deliveryPointCode"),
        (Feature::DeliveryPoint, "deliveryPointCode", "longitude"),
    ] {
        let practice = Practice::with(|| Options {
            features: Some(vec![feature]),
            ..Options::default()
        });
        let answer = practice.answer("verifyAddress", json!({}));
        assert!(!answer[field].is_null());
        assert!(answer[other].is_null());
    }
}

#[test]
fn as_many_addresses_are_suggested_as_wanted_and_three_when_nobody_says() {
    let practice = Practice::new();
    let suggested = |limit: Value| {
        let answer = practice.answer("suggestAddresses", json!({ "limit": limit }));
        answer["suggestions"].as_array().unwrap().clone()
    };
    assert_eq!(suggested(Value::Null).len(), 3);
    let two = suggested(json!(2));
    assert_eq!(two.len(), 2);
    assert_eq!(two[1]["address"]["line1"], "200 SYNTHETIC WAY");
    assert_eq!(two[1]["address"]["postalCode"], "99001");
    assert_eq!(two[1]["address"]["countryCode"], "US");
}

#[test]
fn a_long_list_of_suggestions_ends_with_unlikely_ones_and_not_with_impossible_ones() {
    let practice = Practice::new();
    let answer = practice.answer("suggestAddresses", json!({ "limit": 20 }));
    let suggestions = answer["suggestions"].as_array().unwrap().iter();
    let scores: Vec<_> = suggestions
        .map(|one| one["score"].as_f64().unwrap())
        .collect();
    assert_eq!(scores.len(), 20);
    assert_eq!(scores[..3], [1.0, 0.9, 0.8]);
    assert_eq!(scores[9..], [&[0.1][..], &[0.0; 10]].concat());
}

#[test]
fn a_vendor_in_memory_is_held_to_its_contract_like_any_other() {
    // Nothing is left of a line of blanks when the post writes it, and no address has an empty
    // line.
    let practice = Practice::new();
    let answer = practice.ask("verifyAddress", json!({ "line1": "  " }));
    let issue_paths = vec!["normalized.line1".to_owned()];
    let expected = Failure::MalformedResponse { issue_paths };
    assert_eq!(answer.unwrap_err().failure, expected);
    assert!(practice.host.events.lock().unwrap().is_empty());
}
