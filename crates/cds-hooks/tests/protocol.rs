//! Half of this is about what the request parser refuses. A CDS Hooks request arrives from an EMR
//! that is not this one, and two of its fields - a FHIR server URL and a bundle of chart data - are a
//! caller telling this process where to connect and what to believe.

use openrunic_cds_hooks::{
    ActionType, Card, CdsRequest, CdsResponse, Coding, Error, Indicator, Link, LinkType,
    OrderAction, SelectionBehavior, ServiceDefinition, Source, Suggestion, discovery_document,
    service_by_id,
};
use serde_json::{Value, json};

const INSTANCE: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";

fn body() -> Value {
    json!({
        "hook": "patient-view",
        "hookInstance": INSTANCE,
        "context": { "userId": "Practitioner/1", "patientId": "Patient/1" },
    })
}

fn with(key: &str, value: Value) -> Value {
    let mut body = body();
    body.as_object_mut()
        .and_then(|body| body.insert(key.into(), value));
    body
}

fn without(key: &str) -> Value {
    let mut body = body();
    body.as_object_mut().and_then(|body| body.remove(key));
    body
}

fn refusal(body: &Value) -> String {
    match CdsRequest::parse(body) {
        Err(Error::Malformed(message)) => message,
        other => unreachable!("{body} was not refused as malformed: {other:?}"),
    }
}

fn source() -> Source {
    Source {
        label: "openrunic".into(),
        url: Some("https://example.invalid/openrunic".into()),
        icon: None,
        topic: None,
    }
}

fn card(summary: &str) -> Card {
    Card::new(Indicator::Info, source(), summary)
}

fn summary(card: &Card) -> String {
    let card = json!(card);
    let summary = card.get("summary").and_then(Value::as_str);
    summary.unwrap_or_default().into()
}

#[test]
fn reads_the_three_fields_the_specification_requires() -> Result<(), Error> {
    let request = CdsRequest::parse(&body())?;
    assert_eq!(request.hook, "patient-view");
    assert_eq!(request.hook_instance, INSTANCE);
    assert_eq!(request.require_context("patientId")?, "Patient/1");
    assert_eq!(request.offered_fhir_server, None);
    Ok(())
}

/// Honouring `fhirServer` is a server-side request forgery with a specification behind it. This
/// service answers about a patient in its own database, so the field is recorded and never
/// dereferenced: all this crate can do with the value is hand it back as text.
#[test]
fn records_the_fhir_server_a_caller_offers_without_ever_following_it() -> Result<(), Error> {
    let offered = "http://169.254.169.254/latest/meta-data";
    let request = CdsRequest::parse(&with("fhirServer", json!(offered)))?;
    assert_eq!(request.offered_fhir_server.as_deref(), Some(offered));
    for nothing in [json!(""), json!(42), json!(null)] {
        let request = CdsRequest::parse(&with("fhirServer", nothing))?;
        assert_eq!(request.offered_fhir_server, None);
    }
    Ok(())
}

/// Trusting a caller's copy of the chart would let the caller decide what the safety screening
/// screens against, so prefetch is noted as offered and the data itself is not carried forward.
#[test]
fn notes_that_prefetch_was_offered_and_keeps_none_of_it() -> Result<(), Error> {
    let offered = json!({ "patient": { "resourceType": "Patient" } });
    let request = CdsRequest::parse(&with("prefetch", offered))?;
    assert!(request.prefetch_offered);
    assert!(!format!("{request:?}").contains("resourceType"));
    assert!(CdsRequest::parse(&with("prefetch", json!([])))?.prefetch_offered);
    assert!(!CdsRequest::parse(&with("prefetch", json!(null)))?.prefetch_offered);
    assert!(!CdsRequest::parse(&body())?.prefetch_offered);
    Ok(())
}

#[test]
fn refuses_a_body_that_is_not_an_object() {
    for body in [json!(null), json!("text"), json!(42), json!([])] {
        assert_eq!(refusal(&body), "The request body must be a JSON object.");
    }
}

#[test]
fn refuses_a_request_with_no_hook() {
    for body in [
        without("hook"),
        with("hook", json!("")),
        with("hook", json!(42)),
    ] {
        assert_eq!(
            refusal(&body),
            "`hook` is required and must name the hook being invoked."
        );
    }
}

/// The hook instance is what correlates a card shown to a clinician with the invocation that
/// produced it. A service that guessed at a missing one would produce logs nobody can join up after
/// an incident.
#[test]
fn refuses_a_hook_instance_that_is_not_a_uuid() -> Result<(), Error> {
    for instance in [
        "",
        "instance-1",
        "3f2504e04f8941d39a0c0305e82c3301",
        "{3f2504e0-4f89-41d3-9a0c-0305e82c3301}",
        "urn:uuid:3f2504e0-4f89-41d3-9a0c-0305e82c3301",
        "3f2504e0-4f89-41d3-9a0c-0305e82c330g",
    ] {
        assert_eq!(
            refusal(&with("hookInstance", json!(instance))),
            "`hookInstance` is required and must be a UUID."
        );
    }
    let shouted = INSTANCE.to_uppercase();
    let request = CdsRequest::parse(&with("hookInstance", json!(shouted)))?;
    assert_eq!(request.hook_instance, shouted);
    Ok(())
}

#[test]
fn refuses_a_context_that_is_missing_null_or_an_array() {
    for body in [
        without("context"),
        with("context", json!(null)),
        with("context", json!([])),
    ] {
        assert_eq!(
            refusal(&body),
            "`context` is required and must be an object."
        );
    }
}

#[test]
fn refuses_a_context_field_the_hook_needs_and_names_which_one() -> Result<(), Error> {
    let context = json!({ "userId": "Practitioner/1" });
    let request = CdsRequest::parse(&with("context", context))?;
    assert_eq!(
        request.require_context("patientId"),
        Err(Error::Malformed(
            "`context.patientId` is required for the patient-view hook.".into()
        ))
    );
    Ok(())
}

#[test]
fn reads_an_optional_context_field_or_nothing() -> Result<(), Error> {
    let context = json!({ "patientId": "Patient/1", "encounterId": "", "count": 3 });
    let request = CdsRequest::parse(&with("context", context))?;
    assert_eq!(request.context("patientId"), Some("Patient/1"));
    for absent in ["encounterId", "count", "absent"] {
        assert_eq!(request.context(absent), None, "{absent}");
    }
    Ok(())
}

fn draft_ids(draft_orders: Value) -> Result<Vec<Value>, Error> {
    let context = json!({ "patientId": "Patient/1", "draftOrders": draft_orders });
    let request = CdsRequest::parse(&with("context", context))?;
    Ok(request
        .draft_orders()
        .map(|order| order["id"].clone())
        .collect())
}

#[test]
fn reads_the_draft_orders_out_of_the_bundle() -> Result<(), Error> {
    let bundle = json!({
        "resourceType": "Bundle",
        "entry": [
            { "resource": { "resourceType": "MedicationRequest", "id": "a" } },
            { "resource": { "resourceType": "ServiceRequest", "id": "b" } },
        ],
    });
    assert_eq!(draft_ids(bundle)?, ["a", "b"]);
    Ok(())
}

/// A malformed bundle is the caller's defect, and refusing the invocation over it would replace a
/// safety check with an error dialog - which is a worse outcome than screening the orders that could
/// be read.
#[test]
fn answers_with_nothing_for_a_bundle_it_cannot_read() -> Result<(), Error> {
    for bundle in [
        json!(null),
        json!("text"),
        json!({}),
        json!({ "entry": "not a list" }),
    ] {
        assert_eq!(draft_ids(bundle.clone())?, Vec::<Value>::new(), "{bundle}");
    }
    assert_eq!(CdsRequest::parse(&body())?.draft_orders().count(), 0);
    Ok(())
}

#[test]
fn skips_entries_that_carry_no_resource() -> Result<(), Error> {
    let entry = json!([{ "resource": { "id": "a" } }, {}, null, "text", { "resource": null }]);
    assert_eq!(draft_ids(json!({ "entry": entry }))?, ["a"]);
    Ok(())
}

#[test]
fn builds_a_card_with_only_what_it_was_given() {
    assert_eq!(
        json!(CdsResponse {
            cards: vec![card("Nothing to report")]
        }),
        json!({ "cards": [{
            "summary": "Nothing to report",
            "indicator": "info",
            "source": { "label": "openrunic", "url": "https://example.invalid/openrunic" },
        }] })
    );
}

/// A summary cut mid-clause by somebody else's renderer can invert its meaning, so the
/// specification's cap is enforced here and the cut is marked.
#[test]
fn trims_an_over_long_summary_at_a_word_boundary_and_marks_the_cut() {
    let sentence = "Penicillin allergy recorded with anaphylaxis ".repeat(5);
    let trimmed = summary(&card(&sentence));
    assert_eq!(
        trimmed,
        "Penicillin allergy recorded with anaphylaxis Penicillin allergy recorded with anaphylaxis \
         Penicillin allergy recorded with anaphylaxis…"
    );
}

#[test]
fn leaves_a_summary_that_fits_exactly_as_it_was_written() {
    for fits in ["x".repeat(140), "é".repeat(140)] {
        assert_eq!(summary(&card(&fits)), fits);
    }
}

/// Cutting at the only space, a few words in, would throw most of the sentence away.
#[test]
fn cuts_mid_word_only_when_there_is_no_word_boundary_worth_using() {
    let cut = |text: String| summary(&card(&text));
    assert_eq!(cut("x".repeat(141)), format!("{}…", "x".repeat(139)));
    let early = "y".repeat(70);
    assert_eq!(
        cut(format!("{early} {}", "x".repeat(100))),
        format!("{early} {}…", "x".repeat(68))
    );
    let later = "y".repeat(71);
    assert_eq!(
        cut(format!("{later} {}", "x".repeat(100))),
        format!("{later}…")
    );
}

#[test]
fn never_leaves_a_space_before_the_mark() {
    let gap = format!("{}  {}", "y".repeat(100), "x".repeat(100));
    assert_eq!(summary(&card(&gap)), format!("{}…", "y".repeat(100)));
}

/// The specification requires a selection behaviour whenever suggestions are present, so the two are
/// given together and always arrive together.
#[test]
fn carries_everything_a_card_can_say() {
    let built = Card::new(
        Indicator::Critical,
        Source {
            icon: Some("https://example.invalid/icon.png".into()),
            topic: Some(Coding {
                code: "allergy".into(),
                system: "https://example.invalid/topics".into(),
                display: Some("Allergy".into()),
            }),
            ..source()
        },
        "Consider an alternative",
    )
    .detail("The recorded allergy is to penicillin.")
    .suggest(
        SelectionBehavior::AtMostOne,
        vec![
            Suggestion {
                label: "Use azithromycin".into(),
                uuid: Some(INSTANCE.into()),
                is_recommended: Some(true),
                actions: vec![
                    OrderAction {
                        action: ActionType::Create,
                        description: "Order azithromycin".into(),
                        resource: json!({ "resourceType": "MedicationRequest" })
                            .as_object()
                            .cloned(),
                        resource_id: None,
                    },
                    OrderAction {
                        action: ActionType::Delete,
                        description: "Remove amoxicillin".into(),
                        resource: None,
                        resource_id: Some("MedicationRequest/1".into()),
                    },
                ],
            },
            Suggestion {
                label: "Keep it".into(),
                ..Suggestion::default()
            },
        ],
    )
    .link(Link {
        label: "Guideline".into(),
        url: "https://example.invalid/g".into(),
        kind: LinkType::Absolute,
        app_context: None,
    })
    .link(Link {
        label: "Open the allergy app".into(),
        url: "https://example.invalid/app".into(),
        kind: LinkType::Smart,
        app_context: Some("allergy".into()),
    })
    .uuid(INSTANCE);

    assert_eq!(
        json!(built),
        json!({
            "summary": "Consider an alternative",
            "detail": "The recorded allergy is to penicillin.",
            "indicator": "critical",
            "source": {
                "label": "openrunic",
                "url": "https://example.invalid/openrunic",
                "icon": "https://example.invalid/icon.png",
                "topic": {
                    "code": "allergy",
                    "system": "https://example.invalid/topics",
                    "display": "Allergy",
                },
            },
            "suggestions": [
                {
                    "label": "Use azithromycin",
                    "uuid": INSTANCE,
                    "isRecommended": true,
                    "actions": [
                        {
                            "type": "create",
                            "description": "Order azithromycin",
                            "resource": { "resourceType": "MedicationRequest" },
                        },
                        {
                            "type": "delete",
                            "description": "Remove amoxicillin",
                            "resourceId": "MedicationRequest/1",
                        },
                    ],
                },
                { "label": "Keep it" },
            ],
            "selectionBehavior": "at-most-one",
            "links": [
                { "label": "Guideline", "url": "https://example.invalid/g", "type": "absolute" },
                {
                    "label": "Open the allergy app",
                    "url": "https://example.invalid/app",
                    "type": "smart",
                    "appContext": "allergy",
                },
            ],
            "uuid": INSTANCE,
        })
    );
    assert_eq!(json!(SelectionBehavior::Any), "any");
    assert_eq!(json!(ActionType::Update), "update");
    assert_eq!(json!(Indicator::Warning), "warning");
}

struct Service(ServiceDefinition);

impl AsRef<ServiceDefinition> for Service {
    fn as_ref(&self) -> &ServiceDefinition {
        &self.0
    }
}

fn services() -> [Service; 2] {
    [
        Service(ServiceDefinition {
            id: "order-sign-safety",
            hook: "order-sign",
            description: "b",
            ..ServiceDefinition::default()
        }),
        Service(ServiceDefinition {
            id: "allergy-summary",
            hook: "patient-view",
            title: Some("Allergies"),
            description: "a",
            prefetch: [("patient", "Patient/{{context.patientId}}")].into(),
            usage_requirements: Some("Requires a token."),
        }),
    ]
}

#[test]
fn describes_the_services_in_an_order_two_servers_can_be_compared_in() {
    let services = services();
    assert_eq!(
        json!(discovery_document(services.iter().map(AsRef::as_ref))),
        json!({ "services": [
            {
                "hook": "patient-view",
                "id": "allergy-summary",
                "title": "Allergies",
                "description": "a",
                "prefetch": { "patient": "Patient/{{context.patientId}}" },
                "usageRequirements": "Requires a token.",
            },
            { "hook": "order-sign", "id": "order-sign-safety", "description": "b" },
        ] })
    );
}

#[test]
fn finds_a_service_by_id() -> Result<(), Error> {
    let services = services();
    let found = service_by_id(&services, "allergy-summary")?;
    assert_eq!(found.0.hook, "patient-view");
    Ok(())
}

/// Refused rather than answered with an empty card list: those mean different things to a calling
/// EMR, and "we looked and found nothing to say" is a clinically load-bearing statement to make about
/// a service that was never consulted.
#[test]
fn refuses_an_id_it_does_not_serve_rather_than_answering_with_no_cards() {
    let refused = service_by_id(&services(), "nonsense").err();
    assert_eq!(refused, Some(Error::NoSuchService("nonsense".into())));
    assert_eq!(
        refused.map(|error| error.to_string()).as_deref(),
        Some(
            "This server serves no CDS service called nonsense. \
             See /cds-services for the ones it does."
        )
    );
}
