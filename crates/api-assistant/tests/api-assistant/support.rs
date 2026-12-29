//! What several of these tests start from.

use std::{
    hash::{BuildHasher, RandomState},
    sync::{Arc, LazyLock, OnceLock},
};

use jiff::SignedDuration;
use openrunic_agent::{
    Assistant, ModelClient, ModelRequest, Parts, Pieces,
    testing::{ScriptedModel, Step},
};
use openrunic_agent_tools::ApiClient;
use openrunic_api_assistant::{
    ThisApi, path,
    realtime::{Dictation, Minter, Minting, Wanted},
    routes,
    turns::{Event, Mode, NewTurn},
};
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_database::{
    tables::{
        practice::{Facility, User},
        records::AuditEvent,
        registration::Patient,
        scheduling::Appointment,
    },
    testing,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

/// What confirmations are signed with here. It is made anew for every run.
static SECRET: LazyLock<String> =
    LazyLock::new(|| format!("{:032x}", RandomState::new().hash_one(())));

/// What an operator writes down who has a model of their own.
pub fn local(name: &str) -> Option<String> {
    let value = match name {
        "OPENRUNIC_AGENT_BASE_URL" => "http://model:8000/v1".to_owned(),
        "OPENRUNIC_AGENT_MODEL" => "a-local-model".to_owned(),
        "OPENRUNIC_AGENT_APPROVAL_SECRET" => SECRET.clone(),
        _ => return None,
    };
    Some(value)
}

/// A model whose script is written once the practice is there, because it names somebody in it.
#[derive(Default)]
pub struct Later(OnceLock<Arc<ScriptedModel>>);

impl Later {
    pub fn does(&self, steps: Vec<Step>) {
        assert!(self.0.set(ScriptedModel::new(steps)).is_ok());
    }
}

impl ModelClient for Later {
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a> {
        self.0.get().unwrap().ask(request)
    }
}

/// Something that would ask a service for a session for dictation. Nobody gets that far with it.
pub struct Unasked;

impl Minter for Unasked {
    fn mint(&self, _: Wanted) -> Minting<'_> {
        Box::pin(async { Err("nobody was to ask for this".into()) })
    }
}

/// The demo practice with its patients and its diary, and with an assistant whose model does this.
pub async fn practice(steps: Vec<Step>) -> Demo {
    with(ScriptedModel::new(steps), None).await
}

/// The same with this model, and with dictation or without.
pub async fn with(model: Arc<dyn ModelClient>, dictation: Option<Dictation>) -> Demo {
    behind(model, dictation, |this_api| this_api).await
}

/// The same when there is something between the tools and this server.
pub async fn behind(
    model: Arc<dyn ModelClient>,
    dictation: Option<Dictation>,
    something: impl FnOnce(Arc<ThisApi>) -> Arc<dyn ApiClient>,
) -> Demo {
    let this_api = ThisApi::new();
    let api = something(Arc::clone(&this_api));
    let mut parts = Parts::read(local, api).unwrap().unwrap();
    parts.client = model;
    let mut all = openrunic_api_patients::routes();
    all.extend(routes(&Assistant::new(parts), dictation));
    let demo = Demo::new(all).await.unwrap();
    this_api.open(demo.router());
    demo
}

/// The patient of the demo practice.
pub async fn testina(demo: &Demo) -> Uuid {
    demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap()
}

/// Somebody who is registered at this site and was never there, so that nobody has a reason to open their
/// chart.
pub async fn newcomer(demo: &Demo, site: &str) -> Uuid {
    let row = json!({
        "mrn": Uuid::new_v4().simple(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "primaryFacilityId": demo.id_of::<Facility>("code", site).await.unwrap(),
    });
    demo.insert::<Patient>(&row).await.unwrap().id
}

/// An appointment of this patient at the first site, so long from now or before it.
pub async fn booked(demo: &Demo, patient: Uuid, from_now: SignedDuration) -> Appointment {
    let row = json!({
        "facilityId": demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        "providerId": demo.id_of::<User>("email", "a.okafor@demo.invalid").await.unwrap(),
        "patientId": patient,
        "typeCode": "check-up",
        "typeDisplay": "Check-up",
        "start": moment(from_now),
        "end": moment(from_now + SignedDuration::from_mins(30)),
        "durationMinutes": 30,
    });
    demo.insert(&row).await.unwrap()
}

/// Somebody with this role in another practice.
pub async fn neighbour(demo: &Demo, role: &str) -> Principal {
    Principal {
        practice: testing::practice(&demo.database).await.unwrap(),
        ..demo.principal(role)
    }
}

/// What the model asks for when it books somebody a follow-up in a month.
pub async fn follow_up(demo: &Demo) -> Value {
    json!({
        "mode": "book",
        "facilityId": demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        "providerId": demo.id_of::<User>("email", "a.okafor@demo.invalid").await.unwrap(),
        "typeCode": "FOLLOWUP",
        "typeDisplay": "Follow up",
        "start": moment(SignedDuration::from_hours(24 * 30)),
        "durationMinutes": 20,
    })
}

/// A model that prepares this change, and has read nothing before it.
pub fn prepares(input: &Value) -> Vec<Step> {
    vec![
        Step::says("I have read nothing."),
        Step::calls("appointments.propose", input.clone()),
    ]
}

/// So long from now, or before it. A test never relies on the days in the demo practice.
pub fn moment(from_now: SignedDuration) -> Instant {
    Instant::from(*Instant::now() + from_now)
}

/// A question about nobody.
pub fn question() -> NewTurn {
    NewTurn {
        message: "What is there to know?".to_owned(),
        turn_index: 0,
        mode: Mode::Read,
        chart_patient_id: None,
        disclosure_shown: true,
    }
}

/// What happened in a turn, read as an app reads it. Nothing that was sent may get lost.
pub fn events(answer: &Answered) -> Vec<Event> {
    assert_eq!(answer.status, 200, "{}", answer.text());
    let text = answer.text();
    let read = |sent: &str| {
        let (name, data) = sent.split_once('\n').unwrap();
        let data = data.strip_prefix("data: ").unwrap();
        let event: Event = serde_json::from_str(data).unwrap();
        assert_eq!(name, format!("event: {}", event.name()));
        let data: Value = serde_json::from_str(data).unwrap();
        assert_eq!(serde_json::to_value(&event).unwrap(), data);
        event
    };
    text.split_terminator("\n\n").map(read).collect()
}

/// Asks the assistant something, and says what happened.
pub async fn ask(person: &Person<'_>, new: &NewTurn) -> Vec<Event> {
    events(&person.post(path::TURNS, new).await)
}

/// What was written down since there were this many entries.
pub async fn trail_since(demo: &Demo, before: usize) -> Vec<AuditEvent> {
    demo.trail().await.unwrap().split_off(before)
}

/// Something the assistant or a route has added to an entry.
pub fn noted<'a>(entry: &'a AuditEvent, name: &str) -> &'a Value {
    static NOTHING: Value = Value::Null;
    let metadata = entry.metadata.as_ref();
    metadata
        .and_then(|metadata| metadata.get(name))
        .unwrap_or(&NOTHING)
}
