//! What holds for every vendor holds because of what is between the adapter and the application,
//! and not because everybody who writes an adapter has thought of it.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    task::{Context, Waker},
    time::Duration,
};

use jiff::SignedDuration;
use openrunic_adapters::{
    Adapter, AdapterError, AddressVerify, BoxFuture, CallRecord, CallbackRequest, Capability,
    Descriptor, Erx, Failure, Feature, Health, HealthState, ItemOutcome, MisconfiguredReason,
    Partner, Partners, Performs, Recorder, SIGNATURE_HEADER, Seam, VerifiedCallback,
    address_verify::{
        AddressSuggestions, AddressVerificationResult, AddressVerificationStatus,
        AddressVerifyConfig, PostalAddress, SuggestAddresses, VerifyAddress,
    },
    erx::ErxConfig,
    mock::Options,
    sign_callback,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::support::{
    CALLBACK_SECRET, DEMO, EPOCH, Memory, Practice, config, contracts, network, now, sent,
};

/// What a vendor needs for what it is asked in `demo.json`.
const NEEDS: [(&str, Feature); 15] = [
    ("transmitPrescription", Feature::Epcs),
    ("checkFormulary", Feature::Formulary),
    ("cancelPrescription", Feature::Cancel),
    ("checkEligibility", Feature::Eligibility),
    ("fetchRemittances", Feature::Remittance),
    ("fetchAcknowledgements", Feature::Acknowledgement),
    ("cancelOrder", Feature::Cancel),
    ("refund", Feature::Refunds),
    ("storeCardOnFile", Feature::CardOnFile),
    ("createPaymentPlan", Feature::PaymentPlans),
    ("sendFax", Feature::CoverPage),
    ("fetchInboundFaxes", Feature::Inbound),
    ("fetchInboundMessages", Feature::Inbound),
    ("createVisitRoom", Feature::WaitingRoom),
    ("suggestAddresses", Feature::Suggestions),
];

/// An adapter that somebody else has written. It says about every address what it was made to say,
/// and never comes back with a suggestion, unless it is told how long one takes. Until it says that
/// the partner is well, everybody has gone home.
struct Outside {
    descriptor: Descriptor,
    asked: AtomicUsize,
    answer: Box<dyn Fn() -> Verdict + Send + Sync>,
    takes_ms: AtomicU64,
}

/// What it says about an address.
type Verdict = Result<AddressVerificationResult, Failure>;

impl Adapter for Outside {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        Box::pin(async {
            sleep(Duration::MAX).await;
            Health {
                state: HealthState::Healthy,
                checked_at: Instant::now(),
                detail: None,
            }
        })
    }

    fn verify_callback(&self, request: &CallbackRequest) -> Result<VerifiedCallback, Failure> {
        request.verify(None)
    }
}

impl Performs<VerifyAddress> for Outside {
    fn perform(&self, _: VerifyAddress) -> BoxFuture<'_, Verdict> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { (self.answer)() })
    }
}

impl Performs<SuggestAddresses> for Outside {
    fn perform(&self, _: SuggestAddresses) -> BoxFuture<'_, Result<AddressSuggestions, Failure>> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let takes = Duration::from_millis(self.takes_ms.load(Ordering::Relaxed));
        Box::pin(async move {
            sleep(takes).await;
            let suggestions = Vec::new();
            Ok(AddressSuggestions { suggestions })
        })
    }
}

/// Puts an adapter to work, as whoever runs it would.
fn behind(adapter: Arc<Outside>, recorder: Arc<dyn Recorder>) -> Partner<dyn AddressVerify> {
    Partner::new(adapter, config::<dyn AddressVerify>(), recorder)
}

/// The adapter behind a partner, what it was asked, and what was recorded.
fn outside(
    answer: impl Fn() -> Verdict + Send + Sync + 'static,
) -> (Partner<dyn AddressVerify>, Arc<Outside>, Arc<Memory>) {
    let adapter = Arc::new(Outside {
        descriptor: Descriptor {
            vendor_id: "outside".to_owned(),
            display_name: "Written elsewhere".to_owned(),
            features: vec![Feature::Suggestions],
        },
        asked: AtomicUsize::default(),
        answer: Box::new(answer),
        takes_ms: AtomicU64::new(u64::MAX),
    });
    let memory = Arc::new(Memory::default());
    let partner = behind(adapter.clone(), memory.clone());
    (partner, adapter, memory)
}

fn verified() -> AddressVerificationResult {
    AddressVerificationResult {
        status: AddressVerificationStatus::Verified,
        normalized: None,
        delivery_point_code: None,
        latitude: None,
        longitude: None,
    }
}

/// The partner knows the address.
fn known() -> Verdict {
    Ok(verified())
}

fn address() -> PostalAddress {
    PostalAddress {
        line1: "42 Invented Lane".to_owned(),
        line2: None,
        city: "Testville".to_owned(),
        state: "ZZ".to_owned(),
        postal_code: "99001".to_owned(),
        country_code: "US".to_owned(),
    }
}

fn suggestions() -> SuggestAddresses {
    SuggestAddresses {
        query: "42 Inv".to_owned(),
        country_code: "US".to_owned(),
        limit: None,
    }
}

#[test]
fn an_installation_has_only_the_partners_that_somebody_chose() {
    let partners = Partners::default();
    assert!(partners.erx.is_none() && partners.clearinghouse.is_none());
    assert!(partners.labs.is_none() && partners.payments.is_none());
    assert!(partners.fax.is_none() && partners.sms.is_none());
    assert!(partners.video.is_none() && partners.address_verify.is_none());
}

#[test]
fn a_vendor_is_asked_for_what_it_offers_and_for_nothing_else() {
    for contract in contracts() {
        for operation in contract.operations {
            let needed = NEEDS.iter().find(|(name, _)| *name == operation.name);
            let needed = needed.map(|(_, feature)| *feature);
            let missing = |has: &dyn Fn(Feature) -> bool| {
                let practice = Practice::with(|| Options {
                    features: Some(
                        contract
                            .features
                            .iter()
                            .copied()
                            .filter(|f| has(*f))
                            .collect(),
                    ),
                    ..Options::default()
                });
                match practice.ask(operation.name, json!({})) {
                    Err(AdapterError {
                        failure: Failure::UnsupportedOperation { feature },
                        ..
                    }) => Some(feature),
                    _ => None,
                }
            };
            let name = operation.name;
            assert_eq!(
                missing(&|feature| Some(feature) != needed),
                needed,
                "{name}"
            );
            assert_eq!(missing(&|feature| Some(feature) == needed), None, "{name}");
        }
    }
}

#[test]
fn a_vendor_that_offers_nothing_extra_still_does_what_every_vendor_does() {
    let practice = Practice::with(|| Options {
        features: Some(Vec::new()),
        ..Options::default()
    });
    practice.answer(
        "transmitPrescription",
        json!({ "controlledSchedule": null }),
    );
    practice.answer("sendFax", json!({ "coverNote": null }));
    practice.answer("createVisitRoom", json!({ "waitingRoom": false }));
}

#[test]
fn a_request_outside_the_contract_does_not_reach_the_partner() {
    let (partner, adapter, memory) = outside(known);
    let wrong = PostalAddress {
        line1: String::new(),
        country_code: "USA".to_owned(),
        ..address()
    };
    let error = now(partner.perform(VerifyAddress(wrong))).unwrap_err();
    let expected = AdapterError {
        capability: Capability::AddressVerify,
        operation: "verifyAddress",
        failure: Failure::InvalidRequest {
            issue_paths: vec!["line1".to_owned(), "countryCode".to_owned()],
        },
    };
    assert_eq!(error, expected);
    assert_eq!(adapter.asked.load(Ordering::Relaxed), 0);
    assert_eq!(memory.calls()[0]["errorKind"], "invalid_request");

    assert_eq!(
        now(partner.perform(VerifyAddress(address()))),
        Ok(verified())
    );
    assert_eq!(adapter.asked.load(Ordering::Relaxed), 1);
}

#[test]
fn an_answer_outside_the_contract_does_not_reach_the_application() {
    for (answer, field) in [
        (
            (|| AddressVerificationResult {
                latitude: Some(91.0),
                ..verified()
            }) as fn() -> _,
            "latitude",
        ),
        (
            || AddressVerificationResult {
                longitude: Some(f64::NAN),
                ..verified()
            },
            "longitude",
        ),
        (
            || AddressVerificationResult {
                normalized: Some(PostalAddress {
                    city: String::new(),
                    ..address()
                }),
                ..verified()
            },
            "normalized.city",
        ),
    ] {
        let (partner, _, memory) = outside(move || Ok(answer()));
        let error = now(partner.perform(VerifyAddress(address()))).unwrap_err();
        let issue_paths = vec![field.to_owned()];
        assert_eq!(error.failure, Failure::MalformedResponse { issue_paths });
        assert_eq!(memory.calls()[0]["errorKind"], "malformed_response");
    }
}

/// Every failure that says something in words of the adapter, with this code and this path in it.
fn worded(code: &str, path: &str) -> [Failure; 5] {
    let item = |item_ref: &str, reason_code: Option<&str>| ItemOutcome {
        item_ref: item_ref.to_owned(),
        accepted: reason_code.is_none(),
        reason_code: reason_code.map(str::to_owned),
    };
    let issue_paths = vec!["baseUrl".to_owned(), path.to_owned()];
    [
        Failure::rejected(code),
        Failure::Partial {
            outcomes: vec![item("rx-1", None), item("rx-2", Some(code))],
        },
        Failure::InvalidRequest {
            issue_paths: issue_paths.clone(),
        },
        Failure::MalformedResponse {
            issue_paths: issue_paths.clone(),
        },
        Failure::Misconfigured {
            reason: MisconfiguredReason::Schema,
            issue_paths,
        },
    ]
}

/// A failure is logged, and what a partner writes about somebody has their name in it.
#[test]
fn what_an_adapter_hands_on_as_a_code_and_is_none_does_not_reach_the_application() {
    // In small letters, so that nothing but the blanks gives it away.
    let sentence = "testina patientsson is not covered";
    let [longest_code, longest_path] = [64, 128].map(|length| "a".repeat(length));
    let [too_long_a_code, too_long_a_path] = [65, 129].map(|length| "a".repeat(length));
    for (code, path, arrives) in [
        ("declined_51", "$", true),
        ("0", "items.0.amount_due", true),
        (&longest_code, &longest_path, true),
        (sentence, sentence, false),
        ("", "", false),
        ("Patientsson", "items[Patientsson]", false),
        (&too_long_a_code, &too_long_a_path, false),
    ] {
        let expected = if arrives {
            worded(code, path)
        } else {
            worded("not_a_code", "$")
        };
        for (failure, expected) in worded(code, path).into_iter().zip(expected) {
            let (partner, _, _) = outside(move || Err(failure.clone()));
            let error = now(partner.perform(VerifyAddress(address()))).unwrap_err();
            assert_eq!(error.failure, expected);
        }
    }
}

#[test]
fn every_call_is_recorded_whatever_it_is_for() {
    let practice = Practice::new();
    let partner = practice.partners.erx.as_ref().unwrap();
    now(partner.health());
    let body = br#"{"eventId":"evt-1","eventType":"ping","occurredAt":"2026-01-01T00:00:00Z"}"#;
    let signature = sign_callback(&CALLBACK_SECRET, body);
    let callback = CallbackRequest {
        headers: [(SIGNATURE_HEADER.to_owned(), signature)].into(),
        body: body.to_vec(),
        received_at: EPOCH.parse().unwrap(),
    };
    partner.verify_callback(&callback).unwrap();
    practice.answer("transmitPrescription", json!({}));
    practice.refusal(
        "getTransmissionStatus",
        json!({ "transmissionRef": "rx_missing" }),
    );

    let record = |number: u32, operation: &str, started_at: &str| {
        json!({
            "capability": "erx",
            "vendorId": "mock-erx",
            "contractVersion": "1.0.0",
            "operation": operation,
            "startedAt": started_at,
            "durationMs": 5,
            "outcome": "success",
            "correlationId": format!("corr-{number}"),
        })
    };
    let mut expected = json!([
        record(1, "healthCheck", "2026-01-01T00:00:00.000Z"),
        record(2, "verifyCallback", "2026-01-01T00:00:00.010Z"),
        record(3, "transmitPrescription", "2026-01-01T00:00:00.020Z"),
        record(4, "getTransmissionStatus", "2026-01-01T00:00:00.030Z"),
    ]);
    // A failure adds its kind, and not the code that the partner gave.
    expected[3]["outcome"] = json!("error");
    expected[3]["errorKind"] = json!("rejected");
    assert_eq!(practice.host.calls(), expected);
}

#[test]
fn a_call_that_never_comes_to_an_end_is_recorded_as_one_that_failed() {
    let (partner, adapter, memory) = outside(|| panic!("the connection was reset"));
    let call = AssertUnwindSafe(|| now(partner.perform(VerifyAddress(address()))));
    assert!(catch_unwind(call).is_err());

    // Two are on their way at once, and then nobody waits for them any longer.
    now(async {
        let mut waker = Context::from_waker(Waker::noop());
        let first = pin!(partner.perform(suggestions()));
        let second = pin!(partner.health());
        assert!(first.poll(&mut waker).is_pending());
        assert!(second.poll(&mut waker).is_pending());
        assert_eq!(memory.calls().as_array().unwrap().len(), 1);
    });
    assert_eq!(adapter.asked.load(Ordering::Relaxed), 2);

    let calls = memory.calls();
    let mut operations: Vec<_> = calls.as_array().unwrap().iter().collect();
    operations.sort_by_key(|call| call["correlationId"].as_str());
    let names = operations.iter().map(|call| &call["operation"]);
    assert!(names.eq(["verifyAddress", "suggestAddresses", "healthCheck"]));
    // Nobody knows what the partner has done, so nothing about it may read as if it had gone well.
    for call in operations {
        assert_eq!(call["outcome"], "error");
        assert_eq!(call["errorKind"], "unfinished");
    }
}

#[tokio::test(start_paused = true)]
async fn nobody_waits_for_an_answer_longer_than_the_configuration_says() {
    for timeout_ms in [1000, 600_000] {
        let (_, adapter, memory) = outside(known);
        let config = AddressVerifyConfig {
            timeout_ms,
            ..config::<dyn AddressVerify>()
        };
        let partner: Partner<dyn AddressVerify> =
            Partner::new(adapter.clone(), config, memory.clone());
        let suggestions = Vec::new();
        let in_time = Ok(AddressSuggestions { suggestions });
        let too_late = Err(Failure::Timeout {
            after_ms: timeout_ms,
        });
        let limit = u64::from(timeout_ms);
        for (takes, waited, expected) in [
            (limit - 1, limit - 1, in_time),
            (limit + 1, limit, too_late.clone()),
            (u64::MAX, limit, too_late),
        ] {
            adapter.takes_ms.store(takes, Ordering::Relaxed);
            let begun = tokio::time::Instant::now();
            let answer = partner.perform(self::suggestions()).await;
            assert_eq!(answer.map_err(|error| error.failure), expected);
            assert_eq!(begun.elapsed(), Duration::from_millis(waited));
        }
        let calls = memory.calls();
        let kinds: Vec<_> = (0..3).map(|call| &calls[call]["errorKind"]).collect();
        assert_eq!(kinds, [&json!(null), &json!("timeout"), &json!("timeout")]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_partner_that_does_not_say_how_it_is_is_unavailable() {
    let (partner, _, memory) = outside(known);
    let begun = tokio::time::Instant::now();
    let expected = Health {
        state: HealthState::Unavailable,
        checked_at: EPOCH.parse().unwrap(),
        detail: Some("timeout"),
    };
    assert_eq!(partner.health().await, expected);
    assert_eq!(begun.elapsed(), Duration::from_secs(15));
    assert_eq!(memory.calls()[0]["errorKind"], "timeout");
}

#[test]
fn nothing_that_was_asked_or_answered_is_in_a_record_an_event_or_the_log() {
    let private = json!({
        "transmitPrescription": {
            "patientRef": "Testina Patientsson",
            "sigText": "Take one tablet by mouth twice daily for anxiety",
        },
        "sendMessage": {
            "body": "Testina Patientsson, your biopsy result is ready to discuss.",
            "consentRef": "invented-consent-reference-that-must-never-be-logged",
        },
        "authorize": {
            "cardReference": "invented-card-reference-that-must-never-be-logged",
            "patientRef": "MEMBER-8827-SENSITIVE",
        },
    });
    let practice = Practice::new();
    for (operation, changes) in private.as_object().unwrap() {
        practice.answer(operation, changes.clone());
    }
    for exchange in DEMO.iter() {
        let _ = practice.send(&exchange.operation, exchange.request.clone());
    }
    let host = &practice.host;
    let events = sent(&*host.events.lock().unwrap());
    let written = json!([host.calls(), events, sent(&*host.log.lock().unwrap())]).to_string();

    let mut asked = vec![&private];
    asked.extend(
        DEMO.iter()
            .flat_map(|exchange| [&exchange.request, &exchange.answer]),
    );
    let mut looked_for = 0;
    while let Some(value) = asked.pop() {
        match value {
            Value::Object(fields) => asked.extend(fields.values()),
            Value::Array(items) => asked.extend(items),
            // A time says nothing about anybody, and neither does a word as short as the name of a
            // state.
            Value::String(text) if text.len() > 5 && !text.starts_with("2026-01-0") => {
                assert!(!written.contains(text.as_str()), "{text}");
                looked_for += 1;
            }
            _ => {}
        }
    }
    assert!(looked_for > 200, "{looked_for}");
}

#[test]
fn every_record_has_the_same_fields_at_every_seam() {
    let practice = Practice::new();
    for contract in contracts() {
        for operation in contract.operations {
            let _ = practice.ask(operation.name, json!({}));
        }
    }
    let calls = practice.host.calls();
    let calls = calls.as_array().unwrap();
    assert_eq!(calls.len(), 28);
    for call in calls {
        let mut expected = vec![
            "capability",
            "vendorId",
            "contractVersion",
            "operation",
            "startedAt",
            "durationMs",
            "outcome",
            "correlationId",
        ];
        if call["outcome"] == "error" {
            expected.insert(7, "errorKind");
        }
        let fields: Vec<_> = call.as_object().unwrap().keys().collect();
        assert_eq!(fields, expected);
    }
}

#[test]
fn what_a_practice_may_do_is_another_question_than_what_its_vendor_can() {
    for epcs in [true, false] {
        let partner = network(ErxConfig {
            epcs,
            ..config::<dyn Erx>()
        });
        assert!(partner.descriptor().supports(Feature::Epcs));
        assert_eq!(partner.is_enrolled_for_epcs(), epcs);
    }
}

/// Keeps records and leaves everything else as it is.
#[derive(Default)]
struct Plain(Mutex<Vec<CallRecord>>);

impl Recorder for Plain {
    fn record(&self, call: &CallRecord) {
        self.0.lock().unwrap().push(call.clone());
    }
}

#[test]
fn a_recorder_that_says_nothing_about_it_has_the_present_time_and_ids_of_its_own() {
    let recorder = Arc::new(Plain::default());
    let (_, adapter, _) = outside(known);
    let partner = behind(adapter, recorder.clone());
    let before = Instant::now();
    for _ in 0..2 {
        now(partner.perform(VerifyAddress(address()))).unwrap();
    }
    let calls = recorder.0.lock().unwrap();
    for call in calls.iter() {
        assert!(call.started_at >= before && call.started_at <= Instant::now());
        assert_eq!(call.correlation_id.len(), 36);
    }
    assert_ne!(calls[0].correlation_id, calls[1].correlation_id);
}

/// A recorder whose clock is put back by an hour whenever somebody looks at it.
#[derive(Default)]
struct Backwards(Plain, AtomicUsize);

impl Recorder for Backwards {
    fn record(&self, call: &CallRecord) {
        self.0.record(call);
    }

    fn now(&self) -> Instant {
        let looks = self.1.fetch_add(1, Ordering::Relaxed);
        let back = SignedDuration::from_hours(looks.try_into().unwrap());
        Instant::from(*EPOCH.parse::<Instant>().unwrap() - back)
    }
}

#[test]
fn a_call_does_not_take_less_than_no_time_when_the_clock_is_put_back() {
    let recorder = Arc::new(Backwards::default());
    let (_, adapter, _) = outside(known);
    let partner = behind(adapter, recorder.clone());
    now(partner.perform(VerifyAddress(address()))).unwrap();
    assert_eq!(recorder.0.0.lock().unwrap()[0].duration_ms, 0);
}

#[test]
fn a_route_can_wait_for_a_partner_on_every_thread_of_a_server() {
    fn at_once<T: Send + Sync>(value: T) -> T {
        value
    }
    fn route(partners: &Partners) -> BoxFuture<'_, (bool, HealthState)> {
        Box::pin(async move {
            let partner = partners.address_verify.as_ref().unwrap();
            let answer = partner.perform(VerifyAddress(address())).await;
            (answer.is_ok(), partner.health().await.state)
        })
    }
    let partners = at_once(Practice::new().partners);
    assert_eq!(now(route(&partners)), (true, HealthState::Healthy));
}

#[test]
fn a_seam_says_what_it_is_before_a_vendor_is_chosen() {
    assert_eq!(<dyn Erx as Seam>::CAPABILITY, Capability::Erx);
    assert_eq!(<dyn Erx as Seam>::CONTRACT_VERSION, "1.0.0");
}
