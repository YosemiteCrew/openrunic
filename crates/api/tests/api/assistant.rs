//! The assistant, the one part of the API that asks the API something.

use std::{future::pending, net::Ipv4Addr};

use openrunic_api::testing;
use openrunic_api_assistant::path::TURNS;
use openrunic_api_core::{
    axum::{Router, routing::post},
    listen,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::support::with_an_assistant;

/// A model on this computer that does what it is told, and answers as soon as it has been given something. A question to
/// it is the name of a tool and what that is to be asked: `chart_search {"resource":"patient"}`. This is its address.
pub async fn a_model() -> String {
    let says = async |asked: String| {
        let asked: Value = serde_json::from_str(&asked).unwrap();
        let last = asked["messages"].as_array().unwrap().last().unwrap();
        // The rules come before the question, because nobody knows whether this model would read them elsewhere.
        let told = last["content"].as_str().unwrap_or_default();
        let told = told.rsplit("\n\n").next().unwrap().split_once(' ');
        let (delta, why) = match told {
            Some((tool, input)) if last["role"] == "user" => {
                let tool = json!({ "name": tool, "arguments": input });
                let call =
                    json!({ "index": 0, "id": "first", "type": "function", "function": tool });
                (json!({ "tool_calls": [call] }), "tool_calls")
            }
            _ => (json!({ "content": "That is what I was given." }), "stop"),
        };
        let choice = json!({ "index": 0, "delta": delta, "finish_reason": why });
        let piece = json!({ "object": "chat.completion.chunk", "choices": [choice] });
        let stream = format!("data: {piece}\n\ndata: [DONE]\n\n");
        ([("content-type", "text/event-stream")], stream)
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let model = Router::new().route("/v1/chat/completions", post(says));
    tokio::spawn(listen(model, listener, pending()));
    format!("http://{address}/v1")
}

/// Its tools ask the server that they are a part of. Until somebody gives them that server everything else works,
/// and each of them fails.
#[tokio::test]
async fn it_looks_up_what_it_is_asked_in_the_api_that_it_is_a_part_of() {
    let model = a_model().await;
    let settings = |name: &str| match name {
        "OPENRUNIC_AGENT_BASE_URL" => Some(model.clone()),
        _ => with_an_assistant(name),
    };
    let api = testing::start_with(&settings).await.unwrap();
    let doctor = api.signed_in_as("clinician");
    let question = json!({
        "message": r#"chart_search {"resource":"patient"}"#, "disclosureShown": true,
    });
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
