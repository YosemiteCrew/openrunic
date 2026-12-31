//! Everything that is sent and answered, as the apps and the server read and write it.

use openrunic_agent::{Assistant, Parts, Source, Spent, StepState, TurnEvent, TurnOutcome};
use openrunic_agent_tools::{Proposal, catalogue};
use openrunic_api_assistant::{
    ThisApi, path,
    proposals::NewApproval,
    realtime::{NewSession, SessionAnswer},
    routes,
    tools::ToolsAnswer,
    turns::{Event, Mode, NewTurn},
};
use openrunic_api_core::{Permission, openapi, testing::there_and_back};
use serde_json::json;
use uuid::Uuid;

use crate::support::{local, practice};

#[test]
fn the_server_reads_every_request_the_apps_write() {
    let id = Uuid::now_v7();
    let whole = json!({
        "message": "Book a follow up.",
        "turnIndex": 3,
        "mode": "propose",
        "chartPatientId": id,
        "disclosureShown": false,
    });
    there_and_back::<NewTurn>(&whole).unwrap();
    // What is left out has a meaning.
    let short: NewTurn = serde_json::from_value(json!({ "message": "Hello" })).unwrap();
    let expected = NewTurn {
        message: "Hello".to_owned(),
        turn_index: 0,
        mode: Mode::Read,
        chart_patient_id: None,
        disclosure_shown: false,
    };
    assert_eq!(short, expected);
    let signature = "a".repeat(64);
    let confirmed = json!({ "signature": signature, "input": { "durationMinutes": 20 } });
    there_and_back::<NewApproval>(&confirmed).unwrap();
    there_and_back::<NewSession>(&json!({ "language": "en-US" })).unwrap();
    let session = json!({ "language": "en-US", "chartPatientId": id });
    there_and_back::<NewSession>(&session).unwrap();
}

#[test]
fn the_apps_read_every_answer() {
    let dictation = json!({
        "endpoint": "wss://dictation.example.org/v1",
        "agreement": "BAA-2026-01",
        "languages": ["en-US"],
        "turnDetection": "manual",
    });
    let mut tools = json!({
        "model": {
            "modelId": "a-local-model",
            "endpointHost": "model:8000",
            "remote": false,
            "dataLeavesDeployment": false,
        },
        "tools": [{
            "id": "chart.search",
            "tier": "READ",
            "summary": "Finds things.",
            "requiredScopes": ["patient.read"],
            "approval": "never",
        }],
    });
    there_and_back::<ToolsAnswer>(&tools).unwrap();
    tools["dictation"] = dictation;
    there_and_back::<ToolsAnswer>(&tools).unwrap();
    let session = json!({
        "endpoint": "wss://dictation.example.org/v1",
        "credential": "synthetic-ephemeral-session-value",
        "expiresAt": "2099-01-02T03:04:05.678Z",
        "language": "en-US",
        "turnDetection": "server",
        "agreement": "BAA-2026-01",
    });
    there_and_back::<SessionAnswer>(&session).unwrap();
}

/// The assistant has events of its own, and they are sent as it would write them. One that it gets later
/// and that is not here does not compile, and one that is written differently is found here.
#[test]
fn an_event_is_sent_as_the_assistant_says_it() {
    let id = Uuid::now_v7();
    let proposal: Proposal = serde_json::from_value(json!({
        "kind": "appointment.book",
        "effect": [{ "label": "When", "value": "Tomorrow" }],
        "affects": [{ "type": "Patient", "id": id }],
        "commit": { "method": "POST", "path": "/bff/v0/appointments", "body": { "a": 1 } },
        "derivedFromUntrusted": true,
    }))
    .unwrap();
    let step = |state| TurnEvent::Step {
        label: "Reading your bills",
        state,
        tool_id: "bills.list",
    };
    let failed = |tool_id| TurnEvent::Failed {
        code: "AGENT_TOOL_FAILED",
        detail: "It did not work.".to_owned(),
        tool_id,
        cause: None,
    };
    let finished = |outcome| TurnEvent::TurnFinished {
        outcome,
        usage: Spent {
            input_tokens: 1,
            output_tokens: 2,
            cost_cents: 3,
        },
    };
    let source = Source {
        resource_type: "Task".to_owned(),
        resource_id: id.to_string(),
        label: "Call back".to_owned(),
        untrusted: true,
    };
    for event in [
        TurnEvent::TurnStarted {
            agent_run_id: id,
            turn_index: 4,
            model_id: "a-local-model".to_owned(),
        },
        step(StepState::Active),
        step(StepState::Done),
        TurnEvent::TextDelta {
            text: "Hel".to_owned(),
        },
        TurnEvent::Sources {
            entries: vec![source],
        },
        TurnEvent::Proposal {
            proposal_id: id,
            tool_id: "appointments.propose",
            proposal,
            approval_signature: "a".repeat(64),
        },
        TurnEvent::Deferred {
            tool_id: "inbox.classify",
            reason: "Somebody has to look at this.".to_owned(),
        },
        failed(None),
        failed(Some("bills.list".to_owned())),
        finished(TurnOutcome::Completed),
        finished(TurnOutcome::Failed),
    ] {
        let (name, said) = (event.name(), json!(event));
        let sent = Event::from(event);
        assert_eq!((sent.name(), json!(sent)), (name, said.clone()));
        assert_eq!(said["type"], name);
        there_and_back::<Event>(&said).unwrap();
    }
}

/// A tool for a permission that there is none of is a tool that nobody has, and nobody would notice. One is
/// meant to be like that: nobody has `audit.query`, whatever their role, until it is a permission.
#[test]
fn the_permissions_the_tools_name_are_ones_there_are() {
    let tools = catalogue::tools();
    let scopes = tools.iter().flat_map(|tool| tool.definition.scopes);
    let is_one = |scope: &&&str| serde_json::from_value::<Permission>(json!(scope)).is_ok();
    let unknown: Vec<_> = scopes.filter(|scope| !is_one(scope)).collect();
    assert_eq!(unknown, [&"audit.query"]);
}

#[tokio::test]
async fn the_routes_say_what_they_do_and_that_somebody_has_to_be_signed_in() {
    let demo = practice(Vec::new()).await;
    demo.check_gates().await.unwrap();
    let parts = Parts::read(local, ThisApi::new()).unwrap().unwrap();
    let document = openapi::document(&routes(&Assistant::new(parts), None)).unwrap();
    let turn = &document["paths"][path::TURNS]["post"];
    assert_eq!(turn["operationId"], "runAgentTurn");
    let statuses: Vec<_> = turn["responses"].as_object().unwrap().keys().collect();
    assert_eq!(statuses, ["200", "400", "401", "409", "422"]);
}
