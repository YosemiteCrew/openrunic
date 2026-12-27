//! What an API says in a turn.

use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use futures_util::{StreamExt, stream};
use openrunic_agent::testing::RecordedAudit;
use openrunic_agent::{Assistant, Mode, ModelClient, ModelRequest, Parts, Pieces, Turn};
use openrunic_agent_tools::testing::{RecordedApi, credential, principal};
use openrunic_api_assistant::turns::Event;
use serde_json::{Value, json};

/// One event, in the words of the API.
pub fn event(event: Value) -> Event {
    serde_json::from_value(event).unwrap()
}

pub fn words(text: &str) -> Value {
    json!({ "type": "text-delta", "text": text })
}

pub fn step(tool: &str, label: &str, state: &str) -> Value {
    json!({ "type": "step", "toolId": tool, "label": label, "state": state })
}

/// The records that an answer was drawn from, by what they are called.
pub fn sources(labels: &[&str]) -> Value {
    let entries = labels.iter().map(|label| {
        json!({
            "resourceType": "ClinicalNote",
            "resourceId": "note-1",
            "label": label,
            "untrusted": false,
        })
    });
    json!({ "type": "sources", "entries": entries.collect::<Vec<_>>() })
}

/// What the API says before anything else.
pub fn started() -> Value {
    json!({
        "type": "turn-started",
        "agentRunId": "00000000-0000-4000-8000-00000000a001",
        "turnIndex": 0,
        "modelId": "small-model",
    })
}

pub fn failed(code: &str) -> Value {
    json!({ "type": "failed", "code": code, "detail": "It did not work." })
}

pub fn deferred() -> Value {
    json!({ "type": "deferred", "toolId": "order.sign", "reason": "a person signs orders" })
}

/// A change that nobody has asked for and nobody has made.
pub fn proposal() -> Value {
    json!({
        "type": "proposal",
        "proposalId": "00000000-0000-4000-8000-00000000d001",
        "toolId": "note.draft",
        "proposal": {
            "kind": "note.draft",
            "effect": [{ "label": "Plan", "value": "Recheck in two weeks" }],
            "affects": [],
            "commit": { "method": "POST", "path": "/bff/v0/notes", "body": {} },
            "derivedFromUntrusted": true,
        },
        "approvalSignature": "signed",
    })
}

pub fn finished(outcome: &str) -> Value {
    json!({
        "type": "turn-finished",
        "outcome": outcome,
        "usage": { "inputTokens": 1, "outputTokens": 1, "costCents": 1 },
    })
}

/// A model that is asked and does not answer.
struct Waits;

impl ModelClient for Waits {
    fn ask<'a>(&'a self, _: &'a ModelRequest) -> Pieces<'a> {
        Box::pin(stream::pending())
    }
}

/// What the API says to somebody whose last turn still runs, from the API itself: these are the words that a question
/// is asked again for.
pub async fn too_early() -> Value {
    let setting = |name: &str| match name {
        "OPENRUNIC_AGENT_BASE_URL" => Some("http://model:8000/v1".to_owned()),
        "OPENRUNIC_AGENT_MODEL" => Some("a-local-model".to_owned()),
        "OPENRUNIC_AGENT_APPROVAL_SECRET" => {
            let half = || RandomState::new().hash_one(());
            Some(format!("{:016x}{:016x}", half(), half()))
        }
        _ => None,
    };
    let mut parts = Parts::read(setting, RecordedApi::empty()).unwrap().unwrap();
    parts.client = Arc::new(Waits);
    let assistant = Assistant::new(parts);
    let asks = async || {
        let turn = Turn {
            principal: principal(),
            credential: credential(),
            message: "Why?".to_owned(),
            index: 0,
            mode: Mode::Read,
            disclosure_shown: true,
        };
        let mut events = assistant.run(turn, RecordedAudit::new());
        (json!(events.next().await), events)
    };
    let (_first, _still_runs) = asks().await;
    asks().await.0
}

/// The same events as the API sends them.
pub fn sent(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}
