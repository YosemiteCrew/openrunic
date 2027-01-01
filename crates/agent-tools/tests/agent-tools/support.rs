//! People, an API with something in it, and shorthand for what was asked of it.

use std::sync::Arc;

use openrunic_agent_tools::{
    Context, Error, Principal, Request, Surface, Tool,
    testing::{self, PATIENT, RecordedApi},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};

/// Some record nobody needs to know more about.
pub const RECORD: &str = "018f2b40-0000-7000-8000-000000000010";

/// Another one.
pub const OTHER_RECORD: &str = "018f2b40-0000-7000-8000-000000000011";

/// A chart that is not open.
pub const OTHER_PATIENT: &str = "018f2b40-0000-7000-8000-0000000009ff";

/// A clinician who has a patient's chart open.
pub fn clinician() -> Principal {
    Principal {
        chart: Some(PATIENT),
        ..testing::principal()
    }
}

/// That patient, on the portal, with what the portal lets a patient do.
pub fn patient() -> Principal {
    Principal {
        user: PATIENT,
        roles: words(&["patient-portal"]),
        surface: Surface::Patient,
        purpose_of_use: "PATRQT".to_owned(),
        chart: Some(PATIENT),
        scopes: words(&[
            "patient.read",
            "appointment.read",
            "appointment.write",
            "encounter.read",
            "document.read",
            "result.read",
            "message.read",
            "message.write",
            "coverage.read",
            "form.read",
            "form.write",
            "payment.read",
        ]),
        ..testing::principal()
    }
}

pub fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// Nine in the morning on a Monday.
pub fn now() -> Instant {
    "2026-03-02T09:00:00Z".parse().unwrap()
}

/// A list the API has nothing to add to.
pub fn page(rows: impl IntoIterator<Item = Value>) -> Value {
    let rows: Vec<_> = rows.into_iter().collect();
    json!({ "page": { "total": rows.len() }, "data": rows })
}

/// An object with some of its fields added or changed.
pub fn with(mut value: Value, changes: Value) -> Value {
    for (name, change) in changes.as_object().unwrap() {
        value[name] = change.clone();
    }
    value
}

/// An object that some of its fields are missing from.
pub fn without(mut value: Value, names: &[&str]) -> Value {
    for name in names {
        value.as_object_mut().unwrap().shift_remove(*name).unwrap();
    }
    value
}

/// Where the prescriptions are.
pub const PRESCRIPTIONS: &str = "/bff/v0/medications/prescriptions";

/// An API that has these, by path, and says of everything else that there is no such thing. Nothing was prescribed unless
/// it is among them.
pub fn api<const N: usize>(answers: [(&'static str, Value); N]) -> Arc<RecordedApi> {
    RecordedApi::new(move |request| {
        let answer = answers.iter().find(|(path, _)| request.path == *path);
        match answer {
            Some((_, answer)) => Ok(answer.clone()),
            None if request.path == PRESCRIPTIONS => Ok(page([])),
            None => Err(refusal(request, 404)),
        }
    })
}

/// What the client says of an API that answers with a status.
pub fn refusal(request: &Request, status: u16) -> Error {
    Error::Refused {
        status,
        method: request.method,
        path: request.path.clone(),
    }
}

/// Has somebody's assistant call a tool.
pub async fn run(
    tool: &Tool,
    who: Principal,
    api: &Arc<RecordedApi>,
    sent: Value,
) -> Result<Value, Error> {
    let context = Context::new(who, testing::credential(), Arc::<RecordedApi>::clone(api));
    tool.run(sent, &context).await
}

/// Everything the API was asked, as `GET /bff/v0/patients pageSize=25 active=true`.
pub fn asked(api: &RecordedApi) -> Vec<String> {
    let calls = api.calls().into_iter().map(|call| {
        let Request {
            method,
            path,
            query,
            ..
        } = call.request;
        let query = query.iter().map(|(name, value)| format!(" {name}={value}"));
        format!("{method} {path}{}", query.collect::<String>())
    });
    calls.collect()
}

/// A draft's lines, as `Position: 40 to 12`.
pub fn effect(draft: &Value) -> Vec<String> {
    let lines = draft["proposal"]["effect"].as_array().unwrap().iter();
    let line = |line: &Value| {
        let (label, value) = (line["label"].as_str(), line["value"].as_str());
        format!("{}: {}", label.unwrap(), value.unwrap())
    };
    lines.map(line).collect()
}

/// A card's lines, in the same way.
pub fn fields(card: &Value) -> Vec<String> {
    let lines = card["fields"].as_array().unwrap().iter();
    let line = |line: &Value| {
        let (name, value) = (line["name"].as_str(), line["value"].as_str());
        format!("{}: {}", name.unwrap(), value.unwrap())
    };
    lines.map(line).collect()
}

/// Where a card says it was read, as `Patient/018f…/mrn`.
pub fn source(card: &Value) -> String {
    let source = &card["source"];
    let part = |name: &str| source[name].as_str().unwrap();
    [part("resourceType"), part("resourceId"), part("field")].join("/")
}
