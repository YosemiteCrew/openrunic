//! The rules a tool has to keep to be a tool at all, who can see one, and what is checked when it
//! runs.

use std::collections::BTreeMap;

use openrunic_agent_tools::{
    ALLOWLIST, Definition, Error, Grant, Principal, Registry, RegistryError, Request, Surface,
    Tier, Tool, catalogue,
    testing::{self, RecordedApi},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

use super::support::{asked, clinician, patient, run, words};

const SAMPLE: Definition = Definition {
    id: "sample.read",
    tier: Tier::Read,
    surface: Surface::Staff,
    scopes: &["patient.read"],
    summary: "A sample.",
    activity: "Sampling",
    most_rows: 5,
    open_chart_only: false,
};

const DRAFT: Definition = Definition {
    id: "sample.draft",
    tier: Tier::Draft,
    ..SAMPLE
};

const FOR_PATIENTS: Definition = Definition {
    surface: Surface::Patient,
    ..SAMPLE
};

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(deny_unknown_fields)]
struct Note {
    #[schemars(length(max = 5))]
    note: String,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Patient {
    patient_id: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Practice {
    #[serde(rename = "tenantId")]
    _practice: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Organisation {
    #[serde(rename = "organisationId")]
    _organisation: String,
}

#[derive(Deserialize, JsonSchema)]
struct Filters {
    #[serde(rename = "filters")]
    _filters: Vec<Practice>,
}

#[derive(Deserialize, JsonSchema)]
struct ByNumber {
    #[serde(rename = "mrn")]
    _number: String,
}

#[derive(Deserialize, JsonSchema)]
struct ByPatientNumber {
    #[serde(rename = "patientMrn")]
    _number: String,
}

/// A tool that takes an `I`, gives an `O`, and is never run.
fn takes<I, O>(definition: Definition) -> Tool
where
    I: DeserializeOwned + JsonSchema + 'static,
    O: DeserializeOwned + JsonSchema + Send + Serialize + 'static,
{
    Tool::new(definition, |_: I, _| async {
        Err::<O, _>(Error::Failed("nobody runs this".to_owned()))
    })
}

/// The rule a tool breaks.
fn broken(tool: Tool) -> Option<RegistryError> {
    Registry::new(vec![tool], &[]).err()
}

fn named(id: &'static str) -> Option<RegistryError> {
    broken(takes::<Note, Note>(Definition { id, ..SAMPLE }))
}

#[test]
fn a_tool_is_called_by_what_it_works_on_and_what_it_does() {
    for id in ["sample.read", "a.b", "icd10.lookUp", "sample.find2Slots"] {
        assert_eq!(named(id), None, "{id}");
    }
    for id in [
        "sample",
        "",
        ".",
        "sample.",
        ".read",
        "sample.read.more",
        "Sample.read",
        "sample.Read",
        "sampleSet.read",
        "1sample.read",
        "sample.1read",
        "sample.read-all",
        "sam ple.read",
        "sämple.read",
        "sample.lesén",
    ] {
        assert_eq!(named(id), Some(RegistryError::Name(id)), "{id}");
    }
    assert_eq!(
        RegistryError::Name("sample").to_string(),
        "Tool id \"sample\" must be aggregate.verb, lower camel on both sides."
    );
}

#[test]
fn nothing_can_be_made_that_sends_something_out() {
    let outbound = [
        ("message.send", "send"),
        ("note.emailToProvider", "email"),
        ("reminder.smsAll", "sms"),
        ("doc.faxOut", "fax"),
        ("results.webhook", "webhook"),
        ("page.fetch", "fetch"),
        ("staff.notify", "notify"),
        ("form.publish", "publish"),
        ("claim.transmit", "transmit"),
        ("letter.dispatchToday", "dispatch"),
        ("chart.share", "share"),
        ("chart.export", "export"),
        ("file.uploadScan", "upload"),
        ("message.sEND", "send"),
    ];
    for (id, verb) in outbound {
        assert_eq!(named(id), Some(RegistryError::Outbound(id, verb)));
    }
    assert_eq!(
        RegistryError::Outbound("message.send", "send").to_string(),
        "Tool \"message.send\" looks like outbound communication (\"send\"). ADR-0005: the agent \
         has no outbound-communication tool of any kind, ever."
    );
    // It is about what a tool does, and not about what it works on.
    assert_eq!(named("fax.read"), None);
}

#[test]
fn a_tool_says_how_many_rows_it_may_give() {
    let without = Definition {
        most_rows: 0,
        ..SAMPLE
    };
    let error = broken(takes::<Note, Note>(without)).unwrap();
    assert_eq!(error, RegistryError::NoRows("sample.read"));
    assert_eq!(
        error.to_string(),
        "Tool \"sample.read\" must declare a minimum-necessary row cap of at least 1."
    );
}

#[test]
fn a_tool_that_changes_something_names_the_permission_for_it() {
    let without = Definition {
        scopes: &[],
        ..DRAFT
    };
    let error = broken(takes::<Note, Note>(without)).unwrap();
    assert_eq!(error, RegistryError::NoPermission("sample.draft"));
    assert_eq!(
        error.to_string(),
        "Tool \"sample.draft\" changes state and must name the permission the human holds."
    );
    assert_eq!(broken(takes::<Note, Note>(DRAFT)), None);
    // Reading without one is for a tool that reads nothing anybody guards.
    let reads = Definition {
        scopes: &[],
        ..SAMPLE
    };
    assert_eq!(broken(takes::<Note, Note>(reads)), None);
}

#[test]
fn a_model_cannot_say_whose_rows_it_wants() {
    let id = "sample.read";
    let practice = RegistryError::AsksForOrganisation(id, "tenantId");
    let organisation = RegistryError::AsksForOrganisation(id, "organisationId");
    assert_eq!(broken(takes::<Practice, Note>(SAMPLE)), Some(practice));
    assert_eq!(broken(takes::<Filters, Note>(SAMPLE)), Some(practice));
    assert_eq!(
        broken(takes::<Organisation, Note>(SAMPLE)),
        Some(organisation)
    );
    assert_eq!(
        practice.to_string(),
        "Tool \"sample.read\" accepts \"tenantId\". The runtime supplies the compartment; the \
         model never names one."
    );

    // On the portal that goes for a patient too, by whatever number.
    for (tool, name) in [
        (takes::<Patient, Patient>(FOR_PATIENTS), "patientId"),
        (takes::<ByNumber, Patient>(FOR_PATIENTS), "mrn"),
        (
            takes::<ByPatientNumber, Patient>(FOR_PATIENTS),
            "patientMrn",
        ),
    ] {
        assert_eq!(broken(tool), Some(RegistryError::AsksForPatient(id, name)));
    }
    assert_eq!(
        RegistryError::AsksForPatient(id, "mrn").to_string(),
        "Tool \"sample.read\" is patient-facing and accepts \"mrn\". On the patient surface the \
         chart is bound from the session and there is no lookup."
    );
    // A clinician looks up patients all day.
    assert_eq!(broken(takes::<Patient, Note>(SAMPLE)), None);
}

#[test]
fn a_tool_for_patients_says_whose_rows_it_gives() {
    let error = broken(takes::<Note, Note>(FOR_PATIENTS)).unwrap();
    assert_eq!(error, RegistryError::UnnamedChart("sample.read"));
    assert_eq!(
        error.to_string(),
        "Tool \"sample.read\" is patient-facing and its rows have no \"patientId\", so nothing \
         could check whose they are."
    );
    assert_eq!(broken(takes::<Note, Vec<Patient>>(FOR_PATIENTS)), None);
}

#[test]
fn two_tools_do_not_share_a_name() {
    let tools = vec![
        takes::<Note, Note>(DRAFT),
        takes::<Note, Note>(SAMPLE),
        takes::<Note, Note>(SAMPLE),
    ];
    let error = Registry::new(tools, &[]).err().unwrap();
    assert_eq!(error, RegistryError::Duplicate("sample.read"));
    assert_eq!(error.to_string(), "Duplicate tool id: sample.read");
}

const NARROW: &[Grant] = &[Grant {
    surface: Surface::Staff,
    role: "clinician",
    tools: &["chart.search"],
}];

/// The permissions a tool for the practice could ask for.
const ALL: [&str; 15] = [
    "patient.read",
    "appointment.read",
    "appointment.write",
    "encounter.read",
    "encounter.write",
    "claim.read",
    "claim.write",
    "task.read",
    "task.write",
    "form.read",
    "form.write",
    "order.read",
    "document.read",
    "audit.query",
    "payment.read",
];

fn staff(roles: &[&str], scopes: &[&str]) -> Principal {
    Principal {
        roles: words(roles),
        scopes: words(scopes),
        ..testing::principal()
    }
}

fn visible(grants: &'static [Grant], who: &Principal) -> Vec<&'static str> {
    let registry = Registry::new(catalogue::tools(), grants).unwrap();
    let visible = registry.visible(who).map(|tool| tool.definition.id);
    visible.collect()
}

#[test]
fn every_role_sees_what_it_was_granted_in_the_order_it_is_offered() {
    let billing = [
        "chart.search",
        "denial.triage",
        "denial.draftAppeal",
        "denial.prepareAppealFromCase",
        "authorisation.reviewEvidence",
        "priorauth.assemblePacket",
        "priorauth.prepareFromCase",
        "coding.suggest",
    ];
    let clinical = [
        "chart.search",
        "authorisation.reviewEvidence",
        "priorauth.assemblePacket",
        "inbox.classify",
        "appointments.findSlots",
        "appointments.propose",
        "documents.extractCandidates",
        "messages.draftReply",
        "referrals.reviewPreparation",
        "encounters.prepareBrief",
    ];
    let desk = [
        "inbox.classify",
        "appointments.findSlots",
        "appointments.propose",
        "documents.extractCandidates",
    ];
    for (role, tools) in [
        ("clinician", clinical.as_slice()),
        ("biller", &billing),
        ("front-desk", &desk),
        ("admin", &["forms.draftDefinition", "audit.query"]),
        ("compliance", &["audit.query"]),
        // Nobody wrote a line for this one.
        ("locum-cover", &[]),
        // The portal's role is worth nothing in the practice.
        ("patient-portal", &[]),
    ] {
        assert_eq!(visible(ALLOWLIST, &staff(&[role], &ALL)), tools, "{role}");
    }
}

#[test]
fn somebody_with_two_roles_sees_the_tools_of_both() {
    let both = visible(ALLOWLIST, &staff(&["front-desk", "biller"], &ALL));
    assert_eq!(both.len(), 12);
    assert!(both.contains(&"denial.triage"));
    assert!(both.contains(&"appointments.findSlots"));
}

#[test]
fn a_grant_is_worth_nothing_without_the_permission() {
    let search_only = staff(&["biller"], &["patient.read"]);
    assert_eq!(visible(ALLOWLIST, &search_only), ["chart.search"]);
    // One of the two permissions a tool names is not enough.
    let half = staff(&["biller"], &["claim.read"]);
    assert_eq!(visible(ALLOWLIST, &half), ["denial.triage"]);
    // Everything an administrator may do today, and still no audit query.
    let but_one: Vec<_> = ALL
        .into_iter()
        .filter(|scope| *scope != "audit.query")
        .collect();
    let admin = staff(&["admin"], &but_one);
    assert_eq!(visible(ALLOWLIST, &admin), ["forms.draftDefinition"]);
}

#[test]
fn a_member_of_staff_has_nothing_of_theirs_on_the_portal() {
    let on_the_portal = Principal {
        surface: Surface::Patient,
        ..staff(&["clinician", "biller", "admin"], &ALL)
    };
    assert_eq!(visible(ALLOWLIST, &on_the_portal), [""; 0]);
}

#[test]
fn a_patient_sees_three_tools_and_no_member_of_staff_sees_them() {
    let theirs = ["record.list", "visits.list", "bills.list"];
    assert_eq!(visible(ALLOWLIST, &patient()), theirs);
    let without_the_role = Principal {
        roles: words(&["clinician"]),
        ..patient()
    };
    assert_eq!(visible(ALLOWLIST, &without_the_role), [""; 0]);

    // Even a grant that says so does not put one product's tool on the other.
    const MIXED_UP: &[Grant] = &[
        Grant {
            surface: Surface::Patient,
            role: "patient-portal",
            tools: &["chart.search", "bills.list"],
        },
        Grant {
            surface: Surface::Staff,
            role: "clinician",
            tools: &["chart.search", "bills.list"],
        },
    ];
    assert_eq!(visible(MIXED_UP, &patient()), ["bills.list"]);
    let clinician = staff(&["clinician"], &ALL);
    assert_eq!(visible(MIXED_UP, &clinician), ["chart.search"]);
}

#[test]
fn a_practice_can_grant_less_than_this_does() {
    let clinician = staff(&["clinician"], &ALL);
    assert_eq!(visible(NARROW, &clinician), ["chart.search"]);
    assert_eq!(visible(&[], &clinician), [""; 0]);
}

/// Whoever runs the tools can keep those that only read apart from those that draft something.
#[test]
fn a_tool_that_reads_can_be_told_from_one_that_drafts() {
    let registry = Registry::new(catalogue::tools(), ALLOWLIST).unwrap();
    let clinician = staff(&["clinician"], &ALL);
    let of = |tier| -> Vec<_> {
        let tools = registry.visible(&clinician);
        let tools = tools.filter(|tool| tool.definition.tier == tier);
        tools.map(|tool| tool.definition.id).collect()
    };
    assert_eq!(
        of(Tier::Read),
        [
            "chart.search",
            "authorisation.reviewEvidence",
            "appointments.findSlots",
            "referrals.reviewPreparation",
            "encounters.prepareBrief",
        ]
    );
    assert_eq!(
        of(Tier::Draft),
        [
            "priorauth.assemblePacket",
            "inbox.classify",
            "appointments.propose",
            "documents.extractCandidates",
            "messages.draftReply",
        ]
    );
}

#[test]
fn what_somebody_may_not_use_looks_like_what_does_not_exist() {
    let registry = Registry::new(catalogue::tools(), ALLOWLIST).unwrap();
    let desk = staff(&["front-desk"], &ALL);
    let find = |id: &str| {
        registry
            .visible(&desk)
            .find(|tool| tool.definition.id == id)
    };
    assert!(find("inbox.classify").is_some());
    assert!(find("coding.suggest").is_none());
    assert!(find("nothing.here").is_none());
    // That it exists is another question.
    let by_id = |id: &str| registry.by_id(id).map(|tool| tool.definition.id);
    assert_eq!(by_id("coding.suggest"), Some("coding.suggest"));
    assert_eq!(by_id("nothing.here"), None);
}

#[tokio::test]
async fn what_the_model_sent_is_checked_before_anything_is_done() {
    let api = RecordedApi::empty();
    let tool = Tool::new(SAMPLE, |note: Note, context| async move {
        context
            .call(Request::get("/bff/v0/patients", Vec::new()))
            .await?;
        Ok(note)
    });
    for wrong in [
        json!({ "note": 42 }),
        json!({}),
        json!({ "note": "too long" }),
        json!({ "note": "x", "more": true }),
        json!(null),
    ] {
        let error = run(&tool, clinician(), &api, wrong).await.unwrap_err();
        assert!(!error.ends_turn());
        assert_eq!(error.code(), "AGENT_TOOL_INPUT_INVALID");
        assert_eq!(
            error.to_string(),
            "sample.read was called with arguments its schema rejects."
        );
    }
    assert_eq!(asked(&api), [""; 0]);

    // And what is right is asked for as the person, with what they came with.
    let answer = run(&tool, clinician(), &api, json!({ "note": "x" })).await;
    assert_eq!(answer.unwrap(), json!({ "note": "x" }));
    let calls = api.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].principal.roles, ["clinician"]);
    assert_eq!(calls[0].credential.authorization(), "Bearer test-token");
}

#[tokio::test]
async fn what_a_tool_gives_back_is_what_it_says_it_gives() {
    let too_long = Tool::new(SAMPLE, |_: Note, _| async {
        let note = "longer than it says".to_owned();
        Ok(Note { note })
    });
    // Two numbers are no name for a field, so this cannot be written as JSON at all.
    let unwritable = Tool::new(SAMPLE, |_: Note, _| async {
        Ok(BTreeMap::from([((1_u8, 2_u8), 3_u8)]))
    });
    for tool in [too_long, unwritable] {
        let sent = json!({ "note": "x" });
        let error = run(&tool, clinician(), &RecordedApi::empty(), sent).await;
        let error = error.unwrap_err();
        assert!(!error.ends_turn());
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert_eq!(
            error.to_string(),
            "sample.read returned a result its own output schema does not describe."
        );
    }
}
