//! A practice with an assistant, and an API behind it that says what a test has told it.

use std::net::TcpListener;

use axum::Router;
use axum::http::Request;
use axum::routing::get;
use maud::html;
use openrunic_api_assistant::path::{TOOLS, TURNS};
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_app_core::{Answer, App, Page, Visit};
use openrunic_web_assistant::{Beside, beside};
use serde_json::{Value, json};

/// A chart that somebody has open, and what is in it.
pub const CHART: &str = "00000000-0000-4000-8000-00000000c001";

/// What the API says about the assistant of this practice, with everything in `different` in place of what it would say.
pub fn tools(different: Value) -> Value {
    let mut answer = json!({
        "model": {
            "modelId": "small-model",
            "endpointHost": "127.0.0.1",
            "remote": false,
            "dataLeavesDeployment": false,
        },
        "tools": [
            tool("chart.summary", "Read the summary of a chart"),
            tool("notes.search", "Search the notes of a chart"),
        ],
    });
    if let (Value::Object(answer), Value::Object(different)) = (&mut answer, different) {
        answer.extend(different);
    }
    answer
}

fn tool(id: &str, summary: &str) -> Value {
    json!({ "id": id, "tier": "read", "summary": summary, "requiredScopes": [], "approval": "never" })
}

/// A practice that has an assistant.
pub async fn practice() -> (StandIn, Server) {
    let api = StandIn::start().await;
    api.answers("GET", TOOLS, &tools(Value::Null));
    let server = Server::new(app(), &api);
    (api, server)
}

/// The same practice while the API takes its time over whatever no test has said an answer to. It is slow for as long as
/// the last of the three is there.
pub async fn slow_practice() -> (StandIn, Server, TcpListener) {
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = StandIn::before(&format!("http://{}", nobody.local_addr().unwrap())).await;
    let server = Server::new(app(), &api);
    (api, server, nobody)
}

/// The pages of the assistant, and a few others that it stands beside.
fn app() -> App {
    let pages = Router::new()
        .route("/day", get(day))
        .route("/patients/{id}", get(day))
        .route("/patients/{id}/insurance", get(day))
        .route("/encounters/{id}", get(day))
        .merge(openrunic_web_assistant::pages());
    App {
        frame: |visit, page| Box::pin(around(visit, page)),
        ..testing::app(pages)
    }
}

async fn day(_: Visit) -> Answer {
    Ok(Page::new(
        "Something else",
        html! { p { "What this page is about." } },
    ))
}

/// The assistant beside a page, as the frame of the app has it.
async fn around(visit: &Visit, page: Page) -> Page {
    let Beside {
        opener,
        place,
        command,
        connects,
    } = beside(visit, &visit.path).await;
    let page = Page {
        body: html! { (opener) (page.body) (place) },
        commands: command,
        connects: connects.into_iter().collect(),
        ..page
    };
    let around = testing::app(Router::new()).frame;
    around(visit, page).await
}

/// Somebody who has this page open and has opened the assistant beside it.
pub async fn beside_a_page(server: &Server, address: &str) -> Visitor {
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    visitor.open(address).await;
    visitor.press(Role::Button.named("Assistant")).await;
    visitor
}

/// Asks this, and the API answers with these events.
pub async fn asks(api: &StandIn, visitor: &mut Visitor, question: &str, events: &[Value]) {
    says(api, events);
    visitor.fill("Ask about this record", question);
    visitor.press(Role::Button.named("Ask")).await;
}

pub fn says(api: &StandIn, events: &[Value]) {
    let events: String = events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    api.says_text("POST", TURNS, 200, &events);
}

pub fn words(text: &str) -> Value {
    json!({ "type": "text-delta", "text": text })
}

pub fn step(state: &str) -> Value {
    json!({ "type": "step", "toolId": "notes.search", "label": "Searching the notes", "state": state })
}

/// A record that an answer was drawn from.
pub fn source(kind: &str, id: &str, label: &str) -> Value {
    json!({ "resourceType": kind, "resourceId": id, "label": label, "untrusted": false })
}

pub fn sources(entries: &[Value]) -> Value {
    json!({ "type": "sources", "entries": entries })
}

pub fn failed(code: &str, detail: &str) -> Value {
    json!({ "type": "failed", "code": code, "detail": detail })
}

pub fn finished(outcome: &str) -> Value {
    json!({
        "type": "turn-finished",
        "outcome": outcome,
        "usage": { "inputTokens": 1, "outputTokens": 1, "costCents": 1 },
    })
}

/// An answer with everything that belongs to one.
pub fn answered() -> [Value; 3] {
    let visit = source("Encounter", CHART, "of 4 August 2026");
    [
        words("The knee was swollen."),
        sources(&[visit]),
        finished("completed"),
    ]
}

/// What the server sends for a page, or for a form when there is a `body`, as it is sent.
pub async fn sent(visitor: &mut Visitor, address: &str, body: Option<&str>) -> String {
    let request = match body {
        None => Request::get(address),
        Some(_) => Request::post(address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .header("x-openrunic-stream", "1"),
    };
    let request = request.body(body.unwrap_or_default().to_owned());
    let answer = visitor.send(request.unwrap()).await;
    String::from_utf8(answer.into_body()).unwrap()
}
