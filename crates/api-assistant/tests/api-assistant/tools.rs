//! Which tools somebody has, and which model answers.

use std::sync::Arc;

use openrunic_agent::{Assistant, testing::ScriptedModel};
use openrunic_api_assistant::{
    ThisApi, path,
    realtime::{Dictation, DictationSettings, TurnDetection},
    routes,
    tools::{ModelAnswer, ToolAnswer, ToolsAnswer},
};
use openrunic_api_core::{
    Actor, Principal,
    testing::{Demo, Person},
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{Unasked, local, noted, practice, question, trail_since, with};

async fn tools(person: &Person<'_>) -> ToolsAnswer {
    person.get(path::TOOLS).await.json().unwrap()
}

/// The tools somebody has, by name.
async fn names(person: &Person<'_>) -> Vec<String> {
    let mut names: Vec<_> = tools(person)
        .await
        .tools
        .into_iter()
        .map(|tool| tool.id)
        .collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn everybody_has_the_tools_of_their_work_and_no_others() {
    let demo = practice(Vec::new()).await;
    let answer = tools(&demo.signed_in_as("clinician")).await;
    let model = ModelAnswer {
        model_id: "a-local-model".to_owned(),
        endpoint_host: "model:8000".to_owned(),
        remote: false,
        data_leaves_deployment: false,
    };
    assert_eq!((answer.model, answer.dictation), (model, None));
    let named = |id: &str| answer.tools.iter().find(|tool| tool.id == id);
    let search = named("chart.search").unwrap();
    assert_eq!((&*search.tier, &*search.approval), ("READ", "never"));
    assert!(
        !search.summary.is_empty() && search.required_scopes.contains(&"patient.read".to_owned())
    );
    let booking = ToolAnswer {
        id: "appointments.propose".to_owned(),
        tier: "DRAFT".to_owned(),
        required_scopes: ["appointment.read", "appointment.write"]
            .map(str::to_owned)
            .to_vec(),
        approval: "always".to_owned(),
        summary: named("appointments.propose").unwrap().summary.clone(),
    };
    assert_eq!(named("appointments.propose"), Some(&booking));
    assert_eq!(named("denial.triage"), None);

    let biller = names(&demo.signed_in_as("biller")).await;
    assert!(biller.contains(&"denial.triage".to_owned()));
    assert!(!biller.contains(&"appointments.propose".to_owned()));
    let patient = names(&demo.signed_in_as("patient-portal")).await;
    assert_eq!(patient, ["bills.list", "record.list", "visits.list"]);
}

/// A role alone gives no tool. It also takes the permission, and that comes from the same session.
#[tokio::test]
async fn somebody_without_a_permission_does_not_have_the_tool_for_it() {
    let demo = practice(Vec::new()).await;
    let nobody = Principal {
        roles: vec!["nobody-in-particular".to_owned()],
        ..demo.principal("clinician")
    };
    let answer = demo.signed_in(nobody).get(path::TOOLS).await;
    assert_eq!(answer.json::<ToolsAnswer>().unwrap().tools, []);
    assert_eq!(demo.stranger().get(path::TOOLS).await.status, 401);
    // Both tools are for this role. Nobody has the permission that the second one needs.
    let admin = names(&demo.signed_in_as("admin")).await;
    assert!(!admin.contains(&"audit.query".to_owned()), "{admin:?}");
}

/// A change waits for a person, and says who confirmed it. A program that could ask for one could confirm it as
/// well, and then nobody would have looked at it.
#[tokio::test]
async fn only_a_person_whom_the_practice_knows_has_an_assistant() {
    let service = Dictation::new(
        DictationSettings {
            endpoint: "wss://dictation.example.org/v1".to_owned(),
            agreement: "BAA-2026-01".to_owned(),
            responsible_party: "Example Org".to_owned(),
            languages: vec!["en-US".to_owned()],
            turn_detection: TurnDetection::Server,
            longest: 60,
            daily_sessions: 500,
        },
        Arc::new(Unasked),
    );
    let model = ScriptedModel::new(Vec::new());
    let demo = with(model.clone(), Some(service)).await;
    let clinician = demo.principal("clinician");
    let program = |subject: &str| Principal {
        subject: subject.to_owned(),
        actor: Actor::Service,
        ..clinician.clone()
    };
    let by_another_name = |role: &str| Principal {
        subject: "provider|somebody".to_owned(),
        ..demo.principal(role)
    };
    let is_a_program = (
        "The assistant answers people, and this is a program.",
        "not-a-person",
    );
    let is_unknown = (
        "This session does not say which person of this practice it is for.",
        "unknown-person",
    );
    for (who, (told, reason)) in [
        (program("the-lab-interface"), is_a_program),
        // Many sign-ins number their programs as they number their people.
        (program(&clinician.subject), is_a_program),
        (by_another_name("clinician"), is_unknown),
        (by_another_name("patient-portal"), is_unknown),
    ] {
        let person = demo.signed_in(who.clone());
        let before = demo.trail().await.unwrap().len();
        let id = Uuid::now_v7();
        let signed = json!({ "signature": "a".repeat(64), "input": {} });
        let spoken = json!({ "language": "en-US" });
        let answers = [
            person.get(path::TOOLS).await,
            person.post(path::TURNS, &question()).await,
            person.post(&path::approve(id), &signed).await,
            person.post(&path::reject(id), &()).await,
            person.post(path::REALTIME_SESSIONS, &spoken).await,
        ];
        for answer in &answers {
            assert_eq!(
                (answer.status, &*answer.problem().unwrap().detail),
                (403, told)
            );
        }
        let entries = trail_since(&demo, before).await;
        assert_eq!(entries.len(), answers.len());
        for entry in entries {
            assert_eq!(
                (&*entry.action, &*entry.outcome, &*entry.target_type),
                ("authorisation.denied", "failure", "Route")
            );
            assert_eq!(
                (noted(&entry, "reason"), &entry.actor_id),
                (&json!(reason), &who.subject)
            );
        }
    }
    assert_eq!(model.requests().len(), 0);
}

/// None of them has a permission of its own, and the description of each says why.
#[test]
fn a_route_needs_nothing_but_somebody_who_has_signed_in() {
    let parts = openrunic_agent::Parts::read(local, ThisApi::new());
    let routes = routes(&Assistant::new(parts.unwrap().unwrap()), None);
    let needs = routes.iter().map(|route| {
        let permissions = json!(route.permissions());
        format!("{} {} {permissions}", route.method(), route.path())
    });
    let expected = [
        "GET /bff/v0/agent/tools []",
        "POST /bff/v0/agent/turns []",
        "POST /bff/v0/agent/proposals/{id}/approve []",
        "POST /bff/v0/agent/proposals/{id}/reject []",
    ];
    assert_eq!(needs.collect::<Vec<_>>(), expected);
}

/// Whoever uses it can see that what they ask goes to somebody else.
#[tokio::test]
async fn a_model_of_somebody_else_is_named_as_that() {
    let hosted = |name: &str| match name {
        "OPENRUNIC_AGENT_BASE_URL" => Some("https://model.example.org/v1".to_owned()),
        "OPENRUNIC_AGENT_PHI_EGRESS" => Some("configured-baa".to_owned()),
        "OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT" => Some("BAA-2026-01".to_owned()),
        "OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY" => Some("Example Org".to_owned()),
        "OPENRUNIC_AGENT_INPUT_PRICE_CENTS" => Some("300".to_owned()),
        "OPENRUNIC_AGENT_OUTPUT_PRICE_CENTS" => Some("1500".to_owned()),
        _ => local(name),
    };
    let parts = openrunic_agent::Parts::read(hosted, ThisApi::new()).unwrap();
    let demo = Demo::new(routes(&Assistant::new(parts.unwrap()), None))
        .await
        .unwrap();
    let model = tools(&demo.signed_in_as("clinician")).await.model;
    assert_eq!(model.endpoint_host, "model.example.org");
    assert!(model.remote && model.data_leaves_deployment);
}
