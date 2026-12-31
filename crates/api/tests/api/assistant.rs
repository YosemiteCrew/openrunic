//! The assistant, the one part of the API that asks the API something.

use std::{
    future::pending,
    net::Ipv4Addr,
    sync::{Arc, Mutex},
};

use openrunic_api::testing;
use openrunic_api_assistant::path::TURNS;
use openrunic_api_core::{
    axum::{Router, routing::post},
    listen,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::support::with_an_assistant;

/// A model on this computer. It calls the tool that a test names, and answers as soon as it has been given what came of that.
pub struct Model {
    pub address: String,
    /// What it calls as long as it has not been given anything.
    call: Arc<Mutex<Value>>,
}

impl Model {
    pub async fn new() -> Self {
        let call: Arc<Mutex<Value>> = Arc::default();
        let calls = Arc::clone(&call);
        let says = move |asked: String| {
            let (delta, why) = if asked.contains(r#""role":"tool""#) {
                (json!({ "content": "That is what I was given." }), "stop")
            } else {
                let call = calls.lock().unwrap().clone();
                (json!({ "tool_calls": [call] }), "tool_calls")
            };
            let choice = json!({ "index": 0, "delta": delta, "finish_reason": why });
            let piece = json!({ "object": "chat.completion.chunk", "choices": [choice] });
            let stream = format!("data: {piece}\n\ndata: [DONE]\n\n");
            async { ([("content-type", "text/event-stream")], stream) }
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let model = Router::new().route("/v1/chat/completions", post(says));
        tokio::spawn(listen(model, listener, pending()));
        Self {
            address: format!("http://{address}/v1"),
            call,
        }
    }

    /// Has it call this tool with this whenever it is asked something.
    pub fn calls(&self, tool: &str, input: &Value) {
        let tool = json!({ "name": tool, "arguments": input.to_string() });
        *self.call.lock().unwrap() =
            json!({ "index": 0, "id": "first", "type": "function", "function": tool });
    }
}

/// Its tools ask the server that they are a part of. Until somebody gives them that server everything else works,
/// and each of them fails.
#[tokio::test]
async fn it_looks_up_what_it_is_asked_in_the_api_that_it_is_a_part_of() {
    let model = Model::new().await;
    let settings = |name: &str| match name {
        "OPENRUNIC_AGENT_BASE_URL" => Some(model.address.clone()),
        _ => with_an_assistant(name),
    };
    let api = testing::start_with(&settings).await.unwrap();
    let doctor = api.signed_in_as("clinician");
    model.calls("chart_search", &json!({ "resource": "patient" }));
    let question = json!({ "message": "Who are our patients?", "disclosureShown": true });
    let told = doctor.post(TURNS, &question).await;
    assert_eq!(told.status, 200, "{told}");
    let told = told.text();
    assert!(told.contains("That is what I was given."), "{told}");
    assert!(told.contains(r#""resourceType":"Patient""#), "{told}");

    // It was the doctor who has read them, and the trail says so.
    let trail = api.trail().await.unwrap();
    let doctor = api.principal("clinician").subject;
    let mut read = trail
        .iter()
        .filter(|entry| entry.action == "phi.read" && entry.actor_id == doctor);
    assert!(read.any(|entry| {
        entry
            .metadata
            .as_ref()
            .is_some_and(|metadata| metadata["path"] == "/bff/v0/patients")
    }));
}
