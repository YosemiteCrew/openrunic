//! Partners in memory say the same thing every time, so whatever is shown or tested with them can
//! be written down.

use openrunic_adapters::{Descriptor, Feature, mock::Options};
use serde_json::json;

use crate::support::{DEMO, Exchange, Practice, contracts, now, sent};

#[test]
fn a_conversation_with_every_partner_is_the_same_word_for_word() {
    let practice = Practice::new();
    for (number, exchange) in DEMO.iter().enumerate() {
        let Exchange {
            operation,
            request,
            answer,
        } = exchange;
        let mut given = practice.send(operation, request.clone()).unwrap();
        // A token has the look of a secret, and nothing that has it belongs in a repository. So
        // the file has none, and `video.rs` says what they are.
        given.as_object_mut().unwrap().remove("token");
        assert_eq!(given, *answer, "{number}: {operation}");
    }
}

#[test]
fn what_partners_call_things_comes_from_the_seed_and_from_nothing_else() {
    let reference = |seed| {
        let options = || Options {
            seed,
            ..Options::default()
        };
        let sent = Practice::with(options).answer("transmitPrescription", json!({}));
        sent["transmissionRef"].as_str().unwrap().to_owned()
    };
    assert_eq!(reference(0), "rx_443400153928");
    assert_eq!(reference(7), "rx_02ff0fdcfa16");
    assert_eq!(reference(8), "rx_2802a00c4cf8");
    assert_eq!(reference(u32::MAX), "rx_e57b3081b735");
}

#[test]
fn a_clock_that_is_given_to_a_partner_is_the_only_one_it_has() {
    let noon = "2030-06-01T12:00:00.000Z";
    let practice = Practice::with(|| Options {
        clock: Box::new(move || noon.parse().unwrap()),
        ..Options::default()
    });
    let sent = practice.answer("transmitPrescription", json!({}));
    assert_eq!(sent["acceptedAt"], noon);
    let health = now(practice.partners.erx.as_ref().unwrap().health());
    assert_eq!(health.checked_at.to_string(), noon);
    let events = practice.host.events.lock().unwrap();
    assert_eq!(events[0].occurred_at.to_string(), noon);
}

#[test]
fn a_partner_in_memory_says_that_it_is_one_and_offers_everything() {
    let practice = Practice::new();
    for (contract, descriptor) in contracts().iter().zip(practice.descriptors()) {
        let seam = contract.capability;
        let expected = Descriptor {
            vendor_id: format!("mock-{seam}"),
            display_name: format!("In-process {seam} mock"),
            features: contract.features.to_vec(),
        };
        assert_eq!(*descriptor, expected);
    }
    // To read who somebody is, nobody has to be called.
    assert_eq!(practice.host.calls(), json!([]));
}

#[test]
fn a_partner_in_memory_can_have_another_name_and_offer_less() {
    let practice = Practice::with(|| Options {
        vendor_id: Some("demo-vendor".to_owned()),
        display_name: Some("Demo vendor".to_owned()),
        features: Some(vec![Feature::Cancel]),
        ..Options::default()
    });
    for descriptor in practice.descriptors() {
        assert_eq!(descriptor.vendor_id, "demo-vendor");
        assert_eq!(descriptor.display_name, "Demo vendor");
        assert!(descriptor.supports(Feature::Cancel));
        assert!(!descriptor.supports(Feature::Epcs));
    }
}

#[test]
fn what_a_partner_has_done_is_an_event_and_says_nothing_of_what_was_asked() {
    let practice = Practice::new();
    practice.answer("submitClaim", json!({}));
    practice.refusal("getOrderStatus", json!({ "orderRef": "ord_missing" }));
    practice.answer("verifyAddress", json!({}));
    let expected = json!([
        {
            "type": "clearinghouse.submitClaim.succeeded",
            "occurredAt": "2026-01-01T00:00:01.000Z",
        },
        {
            "type": "address-verify.verifyAddress.succeeded",
            "occurredAt": "2026-01-01T00:00:00.000Z",
        },
    ]);
    assert_eq!(sent(&*practice.host.events.lock().unwrap()), expected);
}
