//! A partner in memory fails when it is told to, in the same way at every seam. Otherwise a service
//! that handles a timeout well at one of them would handle it badly at another, and nobody would
//! know.

use std::{
    collections::BTreeSet,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

use openrunic_adapters::{
    AddressVerify, Failure, HealthState, ItemOutcome, Partner,
    address_verify::{
        AddressSuggestions, AddressVerificationResult, AddressVerificationStatus, SuggestAddresses,
        VerifyAddress,
    },
    mock::{Answers, Fault, Injection, Mock, Options, Simulation, World},
};
use openrunic_schema::read;
use serde_json::{Value, json};

use crate::support::{Memory, Practice, config, contracts, now, request};

/// What a request is about, by the place it has in the request. A failure that is reported for each
/// item names it by this.
///
/// Some requests have nothing in them that may be repeated in a failure: a question about coverage,
/// an address, and a plan, which has only the reference of a card. How long they are has to do.
const ABOUT: [(&str, &str); 23] = [
    ("transmitPrescription", "/prescriptionId"),
    ("checkFormulary", "/drugCode"),
    ("getTransmissionStatus", "/transmissionRef"),
    ("cancelPrescription", "/transmissionRef"),
    ("submitClaim", "/meta/claimId"),
    ("placeOrder", "/orderId"),
    ("cancelOrder", "/orderRef"),
    ("getOrderStatus", "/orderRef"),
    ("authorize", "/idempotencyKey"),
    ("capture", "/authorizationRef"),
    ("refund", "/paymentRef"),
    ("storeCardOnFile", "/consentRef"),
    ("createPaymentPlan", "4"),
    ("sendFax", "/idempotencyKey"),
    ("getFaxStatus", "/faxRef"),
    ("sendMessage", "/idempotencyKey"),
    ("getMessageStatus", "/messageRef"),
    ("createVisitRoom", "/appointmentRef"),
    ("issueJoinToken", "/participantRef"),
    ("endVisitRoom", "/roomRef"),
    ("verifyAddress", "5"),
    ("suggestAddresses", "6"),
    ("checkEligibility", "22"),
];

/// A practice with partners at which this goes wrong.
fn failing(failures: &[Injection]) -> Practice {
    Practice::with(|| Options {
        failures: failures.to_vec(),
        ..Options::default()
    })
}

/// Something that goes wrong on every call.
fn always(fault: Fault) -> Injection {
    Injection {
        fault,
        operation: None,
        call: None,
    }
}

/// What every operation of every seam comes to.
fn everywhere(practice: &Practice, expected: &Failure) {
    for contract in contracts() {
        for operation in contract.operations {
            let error = practice.ask(operation.name, json!({})).unwrap_err();
            assert_eq!(error.capability, contract.capability);
            assert_eq!(error.operation, operation.name);
            assert_eq!(error.failure, *expected, "{}", operation.name);
        }
    }
}

/// What a partner says about each of several items.
fn verdicts(practice: &Practice, operation: &str) -> Vec<ItemOutcome> {
    match practice
        .send(operation, request(operation))
        .unwrap_err()
        .failure
    {
        Failure::Partial { outcomes } => outcomes,
        other => panic!("{operation}: {other}"),
    }
}

/// A verdict on one item. A code is only there when it was refused.
fn verdict(item: &Value, refused: Option<&str>) -> ItemOutcome {
    ItemOutcome {
        item_ref: item.as_str().unwrap().to_owned(),
        accepted: refused.is_none(),
        reason_code: refused.map(str::to_owned),
    }
}

#[test]
fn a_timeout_says_how_long_the_partner_had() {
    let practice = failing(&[always(Fault::Timeout)]);
    everywhere(&practice, &Failure::Timeout { after_ms: 15_000 });
}

#[test]
fn a_partner_that_refuses_does_it_with_its_own_code() {
    let reason_code = Some("payer_unreachable".to_owned());
    let practice = failing(&[always(Fault::Rejection { reason_code })]);
    everywhere(&practice, &Failure::rejected("payer_unreachable"));
}

#[test]
fn a_partner_that_takes_no_work_says_when_to_try_again() {
    let practice = Practice::with(|| Options {
        health: HealthState::Unavailable,
        ..Options::default()
    });
    let retry_after_ms = Some(30_000);
    everywhere(&practice, &Failure::Unavailable { retry_after_ms });
    let health = now(practice.partners.labs.as_ref().unwrap().health());
    assert_eq!(health.state, HealthState::Unavailable);
}

#[test]
fn a_partner_that_is_not_at_its_best_still_works() {
    let practice = Practice::with(|| Options {
        health: HealthState::Degraded,
        ..Options::default()
    });
    let health = now(practice.partners.erx.as_ref().unwrap().health());
    assert_eq!(health.state, HealthState::Degraded);
    assert_eq!(health.detail, None);
    practice.answer("transmitPrescription", json!({}));
}

#[test]
fn a_partner_that_sends_something_else_is_found_out_by_the_contract() {
    let practice = failing(&[always(Fault::MalformedResponse)]);
    for operation in [
        "transmitPrescription",
        "checkFormulary",
        "submitClaim",
        "checkEligibility",
        "fetchRemittances",
        "placeOrder",
        "fetchResults",
        "authorize",
        "storeCardOnFile",
        "sendFax",
        "fetchInboundFaxes",
        "sendMessage",
        "fetchInboundMessages",
        "createVisitRoom",
        "verifyAddress",
        "suggestAddresses",
    ] {
        let error = practice.ask(operation, json!({})).unwrap_err();
        let Failure::MalformedResponse { issue_paths } = error.failure else {
            panic!("{error}");
        };
        assert_eq!(issue_paths.last().unwrap(), "$", "{operation}");
    }
}

#[test]
fn a_partner_decides_about_each_item_and_names_it_by_a_reference() {
    let practice = failing(&[always(Fault::PartialSuccess { reason_code: None })]);
    for (operation, place) in ABOUT {
        let request = request(operation);
        let length = json!(place);
        let item = request.pointer(place).unwrap_or(&length);
        let expected = [verdict(item, Some("item_rejected"))];
        assert_eq!(verdicts(&practice, operation), expected, "{operation}");
    }
}

#[test]
fn a_partner_takes_the_first_of_a_batch_and_refuses_the_others() {
    let reason_code = Some("payer_unreachable".to_owned());
    let fault = |operation| Injection {
        fault: Fault::PartialSuccess {
            reason_code: reason_code.clone(),
        },
        operation: Some(operation),
        call: None,
    };
    let practice = failing(&["fetchRemittances", "fetchResults"].map(fault));
    let three = |operation: &str, reference: &str| {
        [(); 3].map(|()| practice.answer(operation, json!({}))[reference].clone())
    };
    let refused = Some("payer_unreachable");
    let expected = |[first, second, third]: &[Value; 3]| {
        [
            verdict(first, None),
            verdict(second, refused),
            verdict(third, refused),
        ]
    };
    let claims = three("submitClaim", "submissionRef");
    assert!(verdicts(&practice, "fetchRemittances").is_empty());
    practice.answer("fetchAcknowledgements", json!({}));
    assert_eq!(verdicts(&practice, "fetchRemittances"), expected(&claims));
    let orders = three("placeOrder", "orderRef");
    assert_eq!(verdicts(&practice, "fetchResults"), expected(&orders));

    let practice = failing(&["fetchAcknowledgements"].map(fault));
    let claims =
        [(); 3].map(|()| practice.answer("submitClaim", json!({}))["submissionRef"].clone());
    assert_eq!(
        verdicts(&practice, "fetchAcknowledgements"),
        expected(&claims)
    );
}

#[test]
fn what_has_arrived_is_the_same_whether_or_not_all_of_it_is_taken() {
    let failing = failing(&[always(Fault::PartialSuccess { reason_code: None })]);
    let working = Practice::new();
    for (operation, batch, reference) in [
        ("fetchInboundFaxes", "faxes", "faxRef"),
        ("fetchInboundMessages", "messages", "messageRef"),
    ] {
        let arrived = working.answer(operation, json!({}));
        let item = |position: usize| &arrived[batch][position][reference];
        let expected = [
            verdict(item(0), None),
            verdict(item(1), Some("item_rejected")),
        ];
        assert_eq!(verdicts(&failing, operation), expected);
    }
}

#[test]
fn a_failure_happens_on_the_call_that_it_is_meant_for() {
    let practice = failing(&[
        Injection {
            fault: Fault::Rejection { reason_code: None },
            operation: Some("submitClaim"),
            call: Some(3),
        },
        Injection {
            fault: Fault::Timeout,
            operation: Some("fetchRemittances"),
            call: Some(2),
        },
    ]);
    let works = |operation: &str| practice.ask(operation, json!({})).is_ok();
    assert_eq!(
        [(); 4].map(|()| works("submitClaim")),
        [true, true, false, true]
    );
    assert_eq!(
        [(); 3].map(|()| works("fetchRemittances")),
        [true, false, true]
    );
}

#[test]
fn the_first_failure_that_fits_a_call_is_the_one_that_happens() {
    let third = Injection {
        call: Some(3),
        ..always(Fault::Timeout)
    };
    let practice = failing(&[third, always(Fault::Rejection { reason_code: None })]);
    let kinds = [(); 4].map(|()| {
        let error = practice.ask("sendMessage", json!({})).unwrap_err();
        error.failure.kind()
    });
    assert_eq!(kinds, ["rejected", "rejected", "timeout", "rejected"]);
}

#[test]
fn a_refusal_without_a_code_gets_one_of_the_usual_ones() {
    let practice = failing(&[always(Fault::Rejection { reason_code: None })]);
    let codes: BTreeSet<_> = (0..40)
        .map(|_| practice.refusal("transmitPrescription", json!({})))
        .collect();
    let expected = [
        "duplicate_submission",
        "invalid_identifier",
        "partner_rejected",
        "quota_exceeded",
    ];
    assert!(codes.iter().eq(&expected), "{codes:?}");
}

#[test]
fn a_failure_decides_whether_anything_happened_at_the_partner() {
    for (fault, claims) in [
        (Fault::Timeout, 0),
        (Fault::Rejection { reason_code: None }, 0),
        (Fault::PartialSuccess { reason_code: None }, 0),
        // The partner has done its work before it says something that nobody understands.
        (Fault::MalformedResponse, 1),
    ] {
        let practice = failing(&[Injection {
            operation: Some("submitClaim"),
            ..always(fault.clone())
        }]);
        assert!(practice.ask("submitClaim", json!({})).is_err());
        let batch = practice.answer("fetchAcknowledgements", json!({}));
        let arrived = batch["acknowledgements"].as_array().unwrap().len();
        assert_eq!(arrived, claims, "{fault:?}");
    }
}

/// A vendor that somebody else has written for a test of their own.
#[derive(Default)]
struct Theirs {
    asked: i32,
}

impl Simulation for Theirs {
    type Seam = dyn AddressVerify;
}

impl Answers<VerifyAddress> for Theirs {
    fn items(&mut self, _: &VerifyAddress, _: &mut World) -> Vec<String> {
        vec!["address-1".to_owned()]
    }

    fn answer(
        &mut self,
        _: VerifyAddress,
        world: &mut World,
    ) -> Result<AddressVerificationResult, Failure> {
        self.asked += 1;
        Ok(AddressVerificationResult {
            status: AddressVerificationStatus::Verified,
            normalized: None,
            delivery_point_code: Some(world.reference("door")),
            latitude: Some(self.asked.into()),
            longitude: None,
        })
    }
}

impl Answers<SuggestAddresses> for Theirs {
    fn items(&mut self, _: &SuggestAddresses, _: &mut World) -> Vec<String> {
        Vec::new()
    }

    fn answer(
        &mut self,
        _: SuggestAddresses,
        _: &mut World,
    ) -> Result<AddressSuggestions, Failure> {
        panic!("nobody has thought of this");
    }
}

#[test]
fn a_partner_in_memory_that_somebody_else_wrote_fails_as_the_others_do() {
    let host = Arc::new(Memory::default());
    let config = config::<dyn AddressVerify>();
    let second = Injection {
        call: Some(2),
        ..always(Fault::PartialSuccess { reason_code: None })
    };
    let options = Options {
        failures: vec![second],
        ..Options::default()
    };
    let theirs = now(Mock::<Theirs>::start(&config, host.clone(), options));
    let partner: Partner<dyn AddressVerify> = Partner::new(Arc::new(theirs.unwrap()), config, host);
    let verify = || {
        let address = read::<VerifyAddress>(request("verifyAddress")).unwrap();
        now(partner.perform(address)).map_err(|error| error.failure)
    };
    let first = verify().unwrap();
    assert_eq!(first.latitude, Some(1.0));
    assert!(first.delivery_point_code.unwrap().starts_with("door_"));
    let outcomes = vec![verdict(&json!("address-1"), Some("item_rejected"))];
    assert_eq!(verify(), Err(Failure::Partial { outcomes }));
    assert_eq!(verify().unwrap().latitude, Some(2.0));

    // A mistake in one operation is no reason for the partner to be lost for all the others.
    let suggest = read::<SuggestAddresses>(request("suggestAddresses")).unwrap();
    let call = AssertUnwindSafe(|| now(partner.perform(suggest)));
    assert!(catch_unwind(call).is_err());
    assert_eq!(verify().unwrap().latitude, Some(3.0));
}
