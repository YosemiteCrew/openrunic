//! The list of tools, against what ADR-0005 and ADR-0006 decided about it.
//!
//! The tables here say those decisions a second time. If a tool may suddenly do more, is granted to
//! somebody else or takes something it did not take, one of these fails, and that is what it is for:
//! what the assistant can do is a promise and not a setting.

use std::collections::BTreeSet;

use openrunic_agent_tools::{ALLOWLIST, Definition, Registry, Surface, Tier, Tool, catalogue};
use serde_json::{Value, json};

use super::support::patient;

fn ids(tools: &[Tool]) -> Vec<&'static str> {
    tools.iter().map(|tool| tool.definition.id).collect()
}

/// What a tool is, who is granted it and what they have to be allowed to do.
type Row = (
    &'static str,
    Tier,
    usize,
    bool,
    &'static [&'static str],
    &'static [&'static str],
);

/// In the order the model is offered them: the most useful for the least harm first.
const STAFF: [Row; 17] = {
    use Tier::{Draft, Read};
    [
        (
            "chart.search",
            Read,
            25,
            false,
            &["patient.read"],
            &["clinician", "biller"],
        ),
        (
            "denial.triage",
            Read,
            20,
            false,
            &["claim.read"],
            &["biller"],
        ),
        (
            "denial.draftAppeal",
            Draft,
            1,
            false,
            &["claim.write"],
            &["biller"],
        ),
        (
            "denial.prepareAppealFromCase",
            Draft,
            1,
            false,
            &["claim.read", "claim.write"],
            &["biller"],
        ),
        (
            "authorisation.reviewEvidence",
            Read,
            10,
            false,
            &["claim.read", "form.read"],
            &["clinician", "biller"],
        ),
        (
            "priorauth.assemblePacket",
            Draft,
            1,
            false,
            &["form.write"],
            &["clinician", "biller"],
        ),
        (
            "priorauth.prepareFromCase",
            Draft,
            1,
            false,
            &["form.read", "form.write"],
            &["biller"],
        ),
        (
            "forms.draftDefinition",
            Draft,
            1,
            false,
            &["form.write"],
            &["admin"],
        ),
        (
            "inbox.classify",
            Draft,
            1,
            false,
            &["task.write"],
            &["clinician", "front-desk"],
        ),
        (
            "audit.query",
            Read,
            100,
            false,
            &["audit.query"],
            &["admin", "compliance"],
        ),
        (
            "appointments.findSlots",
            Read,
            12,
            false,
            &["appointment.read"],
            &["clinician", "front-desk"],
        ),
        (
            "appointments.propose",
            Draft,
            1,
            true,
            &["appointment.write"],
            &["clinician", "front-desk"],
        ),
        (
            "documents.extractCandidates",
            Draft,
            1,
            true,
            &["encounter.write"],
            &["clinician", "front-desk"],
        ),
        (
            "messages.draftReply",
            Draft,
            1,
            true,
            &["task.write"],
            &["clinician"],
        ),
        (
            "referrals.reviewPreparation",
            Read,
            1,
            true,
            &["order.read", "document.read"],
            &["clinician"],
        ),
        (
            "encounters.prepareBrief",
            Read,
            1,
            true,
            &["encounter.read"],
            &["clinician"],
        ),
        (
            "coding.suggest",
            Draft,
            1,
            false,
            &["claim.write"],
            &["biller"],
        ),
    ]
};

/// The portal's three, which only read, and only the chart that is open.
const PATIENT: [Row; 3] = [
    (
        "record.list",
        Tier::Read,
        40,
        true,
        &["encounter.read"],
        &["patient-portal"],
    ),
    (
        "visits.list",
        Tier::Read,
        20,
        true,
        &["appointment.read"],
        &["patient-portal"],
    ),
    (
        "bills.list",
        Tier::Read,
        12,
        true,
        &["payment.read"],
        &["patient-portal"],
    ),
];

fn assert_is(tools: &[Tool], expected: &[Row], surface: Surface) {
    let granted_to = |id: &str| {
        let grants = ALLOWLIST.iter().filter(|grant| grant.tools.contains(&id));
        grants
            .map(|grant| (grant.surface, grant.role))
            .collect::<Vec<_>>()
    };
    assert_eq!(tools.len(), expected.len());
    for (tool, (id, tier, most_rows, open_chart_only, scopes, roles)) in tools.iter().zip(expected)
    {
        let Definition {
            id: is_id,
            tier: is_tier,
            surface: is_surface,
            scopes: is_scopes,
            most_rows: is_most_rows,
            open_chart_only: is_open_chart_only,
            ..
        } = tool.definition;
        assert_eq!((is_id, is_tier, is_surface), (*id, *tier, surface));
        assert_eq!(is_scopes, *scopes, "{id}");
        assert_eq!(
            (is_most_rows, is_open_chart_only),
            (*most_rows, *open_chart_only),
            "{id}"
        );
        let roles: Vec<_> = roles.iter().map(|&role| (surface, role)).collect();
        assert_eq!(granted_to(id), roles, "{id}");
    }
}

#[test]
fn the_tools_are_what_was_decided_and_granted_to_whom_it_was_decided() {
    assert_is(&catalogue::staff(), &STAFF, Surface::Staff);
    assert_is(&catalogue::patient(), &PATIENT, Surface::Patient);
    // Every one of them in one registry, the practice's first, and none twice.
    let all = [ids(&catalogue::staff()), ids(&catalogue::patient())].concat();
    assert_eq!(ids(&catalogue::tools()), all);
    let registry = Registry::new(catalogue::tools(), ALLOWLIST).unwrap();
    for id in &all {
        assert!(registry.by_id(id).is_some(), "{id}");
    }
    // And nothing is granted that is not a tool.
    for granted in ALLOWLIST.iter().flat_map(|grant| grant.tools) {
        assert!(all.contains(granted), "{granted}");
    }
}

#[test]
fn a_change_is_always_approved_by_a_person() {
    assert_eq!(Tier::Read.approval(), "never");
    assert_eq!(Tier::Draft.approval(), "always");
    // As a list of them shows it.
    assert_eq!(serde_json::to_value(Tier::Read).unwrap(), "READ");
    assert_eq!(serde_json::to_value(Tier::Draft).unwrap(), "DRAFT");
    assert_eq!(serde_json::to_value(Surface::Staff).unwrap(), "staff");
    assert_eq!(serde_json::to_value(Surface::Patient).unwrap(), "patient");
}

#[test]
fn a_patients_tools_need_only_what_the_portal_allows() {
    let allowed = patient().scopes;
    for tool in catalogue::patient() {
        for scope in tool.definition.scopes {
            assert!(allowed.iter().any(|held| held == scope), "{scope}");
        }
    }
}

#[test]
fn no_tool_describes_itself_in_words_that_belong_to_a_clinician() {
    let judging = [
        "diagnose",
        "diagnosis",
        "triage",
        "acuity",
        "urgency",
        "urgent",
        "advice",
        "recommend",
    ];
    for tool in catalogue::tools() {
        let Definition {
            id,
            summary,
            activity,
            surface,
            ..
        } = tool.definition;
        let text = format!("{summary} {activity}").to_lowercase();
        for word in judging {
            assert!(!text.contains(word), "{id} says {word}");
        }
        if surface == Surface::Patient {
            // Nobody is beside the reader to say what these mean.
            for word in ["severity", "critical"] {
                assert!(!text.contains(word), "{id} says {word}");
            }
            let words: Vec<_> = text.split(|letter: char| !letter.is_alphabetic()).collect();
            for shorthand in [
                "mrn", "dob", "prn", "icd", "cpt", "snomed", "loinc", "cvx", "rxnorm",
            ] {
                assert!(!words.contains(&shorthand), "{id} says {shorthand}");
            }
            assert!(words.contains(&"your"), "{id} talks about somebody else");
        }
    }
}

/// What a JSON Schema asks for, on a line: `{a: text 1..5, b?: one of x|y}`.
fn sketch(schema: &Value) -> String {
    let range = |least: &str, most: &str| match (schema.get(least), schema.get(most)) {
        (None, None) => String::new(),
        (least, most) => {
            let show = |bound: Option<&Value>| bound.map(ToString::to_string).unwrap_or_default();
            format!(" {}..{}", show(least), show(most))
        }
    };
    if let Some(shapes) = schema["oneOf"].as_array() {
        return shapes.iter().map(sketch).collect::<Vec<_>>().join(" or ");
    }
    if let Some(only) = schema.get("const") {
        return only.to_string();
    }
    if let Some(choices) = schema["enum"].as_array() {
        let choices = choices.iter().map(|choice| choice.as_str().unwrap());
        return choices.collect::<Vec<_>>().join("|");
    }
    match schema["type"].as_str().unwrap() {
        "object" => {
            let required = schema["required"].as_array();
            let fields = schema["properties"].as_object().unwrap().iter();
            let field = |(name, field): (&String, &Value)| {
                let is_required = required.is_some_and(|names| names.contains(&json!(name)));
                let optional = if is_required { "" } else { "?" };
                format!("{name}{optional}: {}", sketch(field))
            };
            // Anything the schema does not name is refused, and not dropped.
            assert_eq!(schema["additionalProperties"], false);
            format!("{{{}}}", fields.map(field).collect::<Vec<_>>().join(", "))
        }
        "array" => {
            let items = sketch(&schema["items"]);
            format!("[{items}]{}", range("minItems", "maxItems"))
        }
        "integer" => format!("whole{}", range("minimum", "maximum")),
        "string" => match (schema["format"].as_str(), schema["pattern"].as_str()) {
            (Some("date-time"), pattern) => {
                assert_eq!(pattern, Some("Z$"));
                "moment".to_owned()
            }
            (Some(format), None) => format.to_owned(),
            (None, pattern) => {
                let pattern = pattern
                    .map(|pattern| format!(" {pattern}"))
                    .unwrap_or_default();
                format!("text{}{pattern}", range("minLength", "maxLength"))
            }
            unknown => panic!("{unknown:?}"),
        },
        other => other.to_owned(),
    }
}

/// Every description in a schema.
fn descriptions(schema: &Value, found: &mut BTreeSet<String>) {
    match schema {
        Value::Array(items) => items.iter().for_each(|item| descriptions(item, found)),
        Value::Object(words) => {
            found.extend(words.get("description").map(ToString::to_string));
            words.values().for_each(|word| descriptions(word, found));
        }
        _ => {}
    }
}

#[test]
fn a_tool_takes_what_the_model_was_told_it_takes() {
    const CODED: &str = "{system: text 1..64, code: text 1..64, display?: text ..160}";
    const SOURCE: &str = "{resourceType: text 1..64, resourceId: text 1..64, field: text 1..64}";
    let expected = [
        (
            "chart.search",
            "{resource: \"patient\", text?: text 1..120, family?: text 1..80, given?: text 1..80, \
             birthDate?: date, active?: boolean} \
             or {resource: \"appointment\", from?: moment, to?: moment, \
             status?: proposed|booked|arrived|fulfilled|cancelled|noshow, providerId?: uuid} \
             or {resource: \"encounter\", from?: moment, to?: moment}"
                .to_owned(),
        ),
        (
            "denial.triage",
            "{reasonCode?: text 1..32, from?: moment, to?: moment}".to_owned(),
        ),
        (
            "denial.draftAppeal",
            format!(
                "{{claimId: uuid, denialReasonCode: text 1..32, citations: [{SOURCE}] 1..12, \
                 narrative: text 1..4000}}"
            ),
        ),
        (
            "denial.prepareAppealFromCase",
            format!("{{claimId: uuid, denialReasonCode: text 1..32, payerProfile: {CODED}}}"),
        ),
        (
            "authorisation.reviewEvidence",
            format!(
                "{{cases: [{{caseId: uuid, caseType: prior-authorisation|denied-claim, \
                 payerProfile: {CODED}}}] 1..10}}"
            ),
        ),
        (
            "priorauth.assemblePacket",
            format!(
                "{{payer: {CODED}, memberId: text 1..64, serviceCode: {CODED}, \
                 diagnosisCodes: [{CODED}] 1..12, requestedUnits: whole 1..999, startDate: date, \
                 renderingProviderId: uuid, justification: text 1..3000}}"
            ),
        ),
        (
            "priorauth.prepareFromCase",
            format!("{{formId: uuid, payerProfile: {CODED}}}"),
        ),
        (
            "forms.draftDefinition",
            "{title: text 1..120, purpose: text 1..400, fields: [{key: text 1..48 \
             ^[a-z][a-zA-Z0-9]*$, label: text 1..120, \
             type: text|longText|number|date|boolean|choice, required: boolean, \
             options?: [text 1..80] ..24}] 1..60}"
                .to_owned(),
        ),
        (
            "inbox.classify",
            "{taskId: uuid, category: billing|records|refill|scheduling|clinical, \
             currentPosition: whole 0..10000, proposedPosition: whole 0..10000, \
             slaMinutesRemaining: whole 0..1000000}"
                .to_owned(),
        ),
        (
            "audit.query",
            "{actorId?: uuid, action?: text 1..64, targetType?: text 1..64, \
             outcome?: success|failure, from?: moment, to?: moment}"
                .to_owned(),
        ),
        (
            "appointments.findSlots",
            "{providerId: uuid, from: moment, to: moment, durationMinutes: whole 5..240}"
                .to_owned(),
        ),
        (
            "appointments.propose",
            "{mode: \"book\", facilityId: uuid, providerId: uuid, typeCode: text 1..32, \
             typeDisplay: text 1..120, start: moment, durationMinutes: whole 5..480} \
             or {mode: \"reschedule\", appointmentId: uuid, currentStatus: text 1..32, \
             start: moment, durationMinutes: whole 5..480}"
                .to_owned(),
        ),
        (
            "documents.extractCandidates",
            format!(
                "{{encounterId: uuid, documentId: uuid, candidates: [{{concept: {CODED}, \
                 value?: text ..64, unit?: text ..32, effectiveDate?: date, source: {SOURCE}}}] \
                 1..40}}"
            ),
        ),
        (
            "messages.draftReply",
            "{threadId: uuid, body: text 1..4000, derivedFromPatientText: boolean}".to_owned(),
        ),
        (
            "referrals.reviewPreparation",
            "{referralId: uuid}".to_owned(),
        ),
        ("encounters.prepareBrief", "{encounterId: uuid}".to_owned()),
        (
            "coding.suggest",
            format!(
                "{{claimId: uuid, suggestions: [{{system: CPT|ICD-10-CM|HCPCS, code: text 1..16, \
                 level: whole 0..5, supportedLevel: whole 0..5, source: {SOURCE}}}] 1..12}}"
            ),
        ),
        (
            "record.list",
            "{part: conditions|medicines|allergies|vaccinations}".to_owned(),
        ),
        ("visits.list", "{when: upcoming|past}".to_owned()),
        ("bills.list", "{which: unpaid|all}".to_owned()),
    ];
    let tools = catalogue::tools();
    assert_eq!(tools.len(), expected.len());
    for (tool, (id, takes)) in tools.iter().zip(&expected) {
        assert_eq!(tool.definition.id, *id);
        assert_eq!(sketch(&tool.parameters), *takes, "{id}");
        assert!(tool.parameters.get("title").is_none(), "{id}");
        // What is written beside a field for whoever reads the code is not for the model.
        let mut found = BTreeSet::new();
        descriptions(&tool.parameters, &mut found);
        assert_eq!(found, BTreeSet::new(), "{id}");
    }
}
