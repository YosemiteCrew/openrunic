//! Whoever knows the address of a callback can send one, so nothing is read before its signature is
//! known to be the partner's.

use openrunic_adapters::{
    AdapterError, CallbackRequest, Capability, Erx, Failure, MisconfiguredReason, SIGNATURE_HEADER,
    UnauthorizedReason, VerifiedCallback, erx::ErxConfig, sign_callback,
};
use serde_json::json;

use crate::support::{CALLBACK_SECRET, EPOCH, config, network, new_secret};

const FILLED: &str = r#"{
    "eventId": "evt-0001",
    "eventType": "prescription.filled",
    "occurredAt": "2026-01-01T00:00:00.000Z",
    "data": { "transmissionRef": "rx_0001" }
}"#;

fn signed_with(signature: Option<&str>, body: &str) -> CallbackRequest {
    let header = signature.map(|digits| (SIGNATURE_HEADER.to_owned(), digits.to_owned()));
    CallbackRequest {
        headers: header.into_iter().collect(),
        body: body.as_bytes().to_vec(),
        received_at: EPOCH.parse().unwrap(),
    }
}

/// What becomes of a body that the partner signed.
fn signed(body: &str) -> Result<VerifiedCallback, Failure> {
    let signature = sign_callback(&CALLBACK_SECRET, body.as_bytes());
    signed_with(Some(&signature), body).verify(Some(CALLBACK_SECRET.as_str()))
}

#[test]
fn a_signature_is_the_one_that_every_other_implementation_makes() {
    // The first example of RFC 4231, whose key is the same control character twenty times.
    let key: String = (0..20).map(|_| '\u{b}').collect();
    let signature = sign_callback(&key, b"Hi There");
    let expected = [
        "b0344c61d8db38535ca8afceaf0bf12b",
        "881dc200c9833da726e9376c2e32cff7",
    ];
    assert_eq!(signature, expected.concat());
}

#[test]
fn a_callback_of_the_partner_is_read_and_its_data_handed_on_as_it_is() {
    let signature = sign_callback(&CALLBACK_SECRET, FILLED.as_bytes());
    let request = signed_with(Some(&signature), FILLED);
    let callback = network(config::<dyn Erx>()).verify_callback(&request);
    let expected = VerifiedCallback {
        event_id: "evt-0001".to_owned(),
        event_type: "prescription.filled".to_owned(),
        occurred_at: EPOCH.parse().unwrap(),
        data: json!({ "transmissionRef": "rx_0001" }),
    };
    assert_eq!(callback, Ok(expected));
}

#[test]
fn a_callback_does_not_have_to_have_data() {
    let without = r#"{"eventId":"evt-1","eventType":"ping","occurredAt":"2026-01-01T00:00:00Z"}"#;
    assert_eq!(signed(without).unwrap().data, json!(null));
    let with_null = without.replace('}', r#","data":null}"#);
    assert_eq!(signed(&with_null).unwrap().data, json!(null));
}

#[test]
fn a_callback_without_the_partners_signature_is_refused_whatever_is_wrong_with_it() {
    let right = sign_callback(&CALLBACK_SECRET, FILLED.as_bytes());
    let somebody_elses = sign_callback(&new_secret(), FILLED.as_bytes());
    let of_another_body = sign_callback(&CALLBACK_SECRET, b"{}");
    let shorter = &right[..62];
    for wrong in [
        None,
        Some(""),
        Some("short"),
        Some("plain words that are no digits at all"),
        Some(&right[..2]),
        Some(&right[..32]),
        Some(shorter),
        Some(&right[..63]),
        Some(&format!("{right}00")),
        Some(&format!(" {right}")),
        Some(&format!("{shorter}+1")),
        // The letter in the place of a digit.
        Some(&format!("o{}", &right[1..])),
        Some(&right.to_uppercase()),
        Some(&somebody_elses),
        Some(&of_another_body),
    ] {
        assert_ne!(wrong, Some(right.as_str()));
        let request = signed_with(wrong, FILLED);
        let expected = Failure::Unauthorized {
            reason: UnauthorizedReason::BadSignature,
        };
        assert_eq!(
            request.verify(Some(CALLBACK_SECRET.as_str())),
            Err(expected),
            "{wrong:?}"
        );
    }
}

#[test]
fn a_signed_body_that_is_no_callback_is_refused_by_the_names_of_its_fields() {
    let expected = |paths: &[&str]| {
        let issue_paths = paths.iter().map(ToString::to_string).collect();
        Err(Failure::MalformedResponse { issue_paths })
    };
    assert_eq!(signed("not json at all"), expected(&["$"]));
    assert_eq!(signed(r#"["evt-1"]"#), expected(&["$"]));
    let without_a_name = r#"{"eventType":"ping","occurredAt":"yesterday","from":"evt-1"}"#;
    assert_eq!(
        signed(without_a_name),
        expected(&["eventId", "occurredAt", "$"])
    );
}

#[test]
fn an_empty_secret_is_no_secret() {
    let empty = String::new();
    let signature = sign_callback(&empty, FILLED.as_bytes());
    let request = signed_with(Some(&signature), FILLED);
    let expected = Failure::Misconfigured {
        reason: MisconfiguredReason::SecretUnresolved,
        issue_paths: vec!["callbackSecretRef".to_owned()],
    };
    assert_eq!(request.verify(Some(&empty)), Err(expected));
}

#[test]
fn without_a_secret_for_callbacks_none_is_accepted() {
    let config = ErxConfig {
        callback_secret_ref: None,
        ..config::<dyn Erx>()
    };
    let empty = String::new();
    let signature = sign_callback(&empty, FILLED.as_bytes());
    let request = signed_with(Some(&signature), FILLED);
    let expected = AdapterError {
        capability: Capability::Erx,
        operation: "verifyCallback",
        failure: Failure::Misconfigured {
            reason: MisconfiguredReason::SecretUnresolved,
            issue_paths: vec!["callbackSecretRef".to_owned()],
        },
    };
    assert_eq!(network(config).verify_callback(&request), Err(expected));
}
