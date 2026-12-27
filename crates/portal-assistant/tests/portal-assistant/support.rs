//! A practice with an assistant for its patients, and an API behind it that says what a test has told it.

use axum::http::Request;
use openrunic_api_assistant::path::{TOOLS, TURNS};
use openrunic_api_portal::path::PATIENT;
use openrunic_api_portal::patient::PatientAnswer;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use serde_json::{Value, json};

/// The record of whoever has signed in.
pub const RECORD: &str = "00000000-0000-4000-8000-00000000c001";

/// A record that belongs to somebody else.
pub const ANOTHER: &str = "00000000-0000-4000-8000-00000000c002";

/// What the API says about the assistant, with everything in `different` in place of what it would say.
pub fn tools(different: Value) -> Value {
    let mut answer = json!({
        "model": {
            "modelId": "small-model",
            "endpointHost": "127.0.0.1",
            "remote": false,
            "dataLeavesDeployment": false,
        },
        "tools": [
            tool("record.list", "Lists one part of your own health record."),
            tool("visits.list", "Lists your own appointments."),
            tool("bills.list", "Lists your own bills."),
        ],
    });
    if let (Value::Object(answer), Value::Object(different)) = (&mut answer, different) {
        answer.extend(different);
    }
    answer
}

pub fn tool(id: &str, summary: &str) -> Value {
    json!({ "id": id, "tier": "read", "summary": summary, "requiredScopes": [], "approval": "never" })
}

/// How the API says that something did not work.
pub fn problem(status: u16) -> Value {
    json!({ "title": "It did not work", "status": status })
}

pub fn patient() -> PatientAnswer {
    PatientAnswer {
        id: RECORD.parse().unwrap(),
        name: "Testina Patientsson".to_owned(),
        mrn: "OR-100482".to_owned(),
        date_of_birth: "1987-03-14".parse().unwrap(),
    }
}

/// A practice that has an assistant, and Testina Patientsson in it.
pub async fn practice() -> (StandIn, Server) {
    let api = StandIn::start().await;
    api.answers("GET", TOOLS, &tools(Value::Null));
    api.answers("GET", PATIENT, &patient());
    let server = Server::new(testing::app(openrunic_portal_assistant::pages()), &api);
    (api, server)
}

/// Testina, with the page in front of her and the program in her browser.
pub async fn testina(server: &Server) -> Visitor {
    let mut visitor = server.signed_in("patient-portal");
    visitor.takes_pieces();
    visitor.open("/assistant").await;
    visitor
}

/// Asks this, and the API answers with these events.
pub async fn asks(api: &StandIn, visitor: &mut Visitor, question: &str, events: &[Value]) {
    says(api, events);
    visitor.fill("Your question", question);
    visitor.press(Role::Button.named("Ask")).await;
}

/// What Testina has in front of her when she has asked something and got this for an answer.
pub async fn after(events: &[Value]) -> Visitor {
    let (api, server) = practice().await;
    let mut visitor = testina(&server).await;
    asks(&api, &mut visitor, "When is my next appointment?", events).await;
    visitor
}

pub fn says(api: &StandIn, events: &[Value]) {
    let events: String = events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    api.says_text("POST", TURNS, 200, &events);
}

/// The last question on the page, and everything below it that belongs to it.
pub fn last_turn(visitor: &Visitor) -> String {
    let text = visitor.text();
    let turn = text.split("You asked: ").last().unwrap();
    turn.split(" Your question").next().unwrap().to_owned()
}

/// The links of the conversation, and where they lead. The one that stands there before the first question is gone after it.
pub fn links(visitor: &Visitor) -> Vec<(String, String)> {
    let assistant = visitor.find(Role::Region.named("Assistant"));
    let links = assistant.all(Role::Link).into_iter();
    links
        .map(|link| (link.name(), link.attribute("href").unwrap().to_owned()))
        .collect()
}

/// The questions that the API was asked.
pub fn questions(api: &StandIn) -> Vec<Value> {
    let asked = api.asked().into_iter();
    let asked = asked.filter(|asked| asked.address == TURNS);
    asked.map(|asked| asked.json()).collect()
}

pub fn words(text: &str) -> Value {
    json!({ "type": "text-delta", "text": text })
}

pub fn step(state: &str) -> Value {
    json!({
        "type": "step", "toolId": "visits.list", "label": "Reading your appointments", "state": state,
    })
}

/// A record that an answer was drawn from.
pub fn source(kind: &str, label: &str) -> Value {
    json!({ "resourceType": kind, "resourceId": "row-1", "label": label, "untrusted": false })
}

pub fn sources(entries: &[Value]) -> Value {
    json!({ "type": "sources", "entries": entries })
}

pub fn failed(code: &str) -> Value {
    json!({ "type": "failed", "code": code, "detail": "In the words of the API." })
}

/// What the assistant did not go ahead with.
pub fn deferred(reason: &str) -> Value {
    json!({ "type": "deferred", "toolId": "visits.list", "reason": reason })
}

/// A change to the record that somebody is to approve.
pub fn proposal() -> Value {
    json!({
        "type": "proposal",
        "proposalId": ANOTHER,
        "toolId": "visit.book",
        "proposal": {
            "kind": "visit.book",
            "effect": [{ "label": "A new appointment", "value": "On Monday" }],
            "affects": [],
            "commit": { "method": "POST", "path": "/bff/v0/appointments", "body": {} },
            "derivedFromUntrusted": false,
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

/// An answer with everything that belongs to one.
pub fn answered() -> [Value; 5] {
    [
        step("active"),
        step("done"),
        words("Your next appointment is a follow-up."),
        sources(&[source("Appointment", "Follow-up")]),
        finished("completed"),
    ]
}

/// What the server sends for the page, or for a question when there is a `body`, as it is sent.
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

/// Where something stands in a text. It has to be there.
pub fn place(text: &str, what: &str) -> usize {
    let place = text.find(what);
    place.unwrap_or_else(|| panic!("there is no \"{what}\" in {text}"))
}
