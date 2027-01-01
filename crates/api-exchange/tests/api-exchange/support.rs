//! Who is who in the demo practice, and a service for video rooms that does what a test tells it to.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use jiff::SignedDuration;
use openrunic_adapters::{
    Adapter, BoxFuture, CallRecord, CallbackRequest, Descriptor, Environment, Failure, Health,
    HealthState, Operation, Partner, Performs, Recorder, UnauthorizedReason, VerifiedCallback,
    Video, video::VideoConfig,
};
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_exchange::{routes, visits::Rooms};
use openrunic_database::tables::{
    care::{CareTeam, CareTeamParticipant},
    practice::{Facility, User},
    records::AuditEvent,
    registration::Patient,
};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// The routes of this group on a practice of their own, which has no visits by video.
pub async fn demo() -> Demo {
    Demo::new(routes()).await.unwrap()
}

/// A value with some of its fields changed.
pub fn with(mut value: Value, changes: Value) -> Value {
    let (Value::Object(fields), Value::Object(changes)) = (&mut value, changes) else {
        panic!("only the fields of an object can be changed");
    };
    fields.extend(changes);
    value
}

pub fn at(text: &str) -> Instant {
    text.parse().unwrap()
}

/// So many days from now, or before it.
pub fn in_days(days: i64) -> Instant {
    Instant::from(*Instant::now() + SignedDuration::from_hours(24 * days))
}

/// One of the two sites: `SPR` is Springfield and `RIV` is Riverbend.
pub async fn site(demo: &Demo, code: &str) -> Uuid {
    demo.id_of::<Facility>("code", code).await.unwrap()
}

/// Boris Testberg, a clinician. Adaeze Okafor is the one who signs in as such.
pub async fn testberg(demo: &Demo) -> Uuid {
    let email = "b.testberg@demo.invalid";
    demo.id_of::<User>("email", email).await.unwrap()
}

/// The clinician, with a grant for this site only.
pub fn clinician_at(demo: &Demo, site: Uuid) -> Person<'_> {
    demo.signed_in(Principal {
        facilities: vec![site],
        ..demo.principal("clinician")
    })
}

/// Somebody who has just been registered, with some columns changed. Nobody has anything to do with them
/// yet.
pub async fn newcomer(demo: &Demo, changes: Value) -> Patient {
    let new = json!({
        "mrn": Uuid::now_v7().simple(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "sexAtBirth": "FEMALE",
    });
    demo.insert(&with(new, changes)).await.unwrap()
}

/// Makes somebody one of those who look after a patient.
pub async fn takes_care(demo: &Demo, member: Uuid, patient: Uuid) {
    let team = json!({ "patientId": patient, "status": "ACTIVE" });
    let team: CareTeam = demo.insert(&team).await.unwrap();
    let member = json!({
        "careTeamId": team.id,
        "patientId": patient,
        "memberType": "USER",
        "memberUserId": member,
        "roleCode": "163W00000X",
        "roleSystem": "http://nucc.org/provider-taxonomy",
    });
    demo.insert::<CareTeamParticipant>(&member).await.unwrap();
}

/// Somebody new whom the clinician looks after.
pub async fn patient_of_the_clinician(demo: &Demo) -> Uuid {
    let patient = newcomer(demo, json!({})).await.id;
    takes_care(demo, demo.signed_in_as("clinician").user, patient).await;
    patient
}

/// What stands in the way, in the words of the answer.
pub fn detail(answer: &Answered) -> String {
    let problem = answer.problem().unwrap_or_else(|_| panic!("{answer}"));
    assert_eq!(problem.status, answer.status);
    problem.detail
}

/// What is wrong with a request, as `path: message`.
pub fn complaints(answer: &Answered) -> Vec<String> {
    let issues = answer.problem().unwrap_or_else(|_| panic!("{answer}"));
    let issues = issues.errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

/// What the trail has under this name, from the first to the last.
pub async fn entries(demo: &Demo, action: &str) -> Vec<AuditEvent> {
    let trail = demo.trail().await.unwrap().into_iter();
    trail.filter(|entry| entry.action == action).collect()
}

/// What an entry says besides who asked for what.
pub fn noted(entry: &AuditEvent) -> Value {
    let mut metadata: Map<_, _> = entry
        .metadata
        .as_ref()
        .unwrap()
        .as_object()
        .unwrap()
        .clone();
    metadata.retain(|name, _| !["requestId", "method", "path"].contains(&name.as_str()));
    metadata.into()
}

type Says = BoxFuture<'static, Result<Value, Failure>>;

/// A service for video rooms. It does what it is asked, unless a test has told it to say something else,
/// and keeps everything it was asked.
pub struct Service {
    about: Descriptor,
    says: Mutex<VecDeque<Says>>,
    asked: Mutex<Vec<(&'static str, Value)>>,
}

impl Service {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            about: Descriptor {
                vendor_id: "rooms-of-a-test".to_owned(),
                display_name: "The rooms of a test".to_owned(),
                features: Vec::new(),
            },
            says: Mutex::default(),
            asked: Mutex::default(),
        })
    }

    /// The next answer is whatever comes of this.
    pub fn says(&self, answer: impl Future<Output = Result<Value, Failure>> + Send + 'static) {
        self.says.lock().unwrap().push_back(Box::pin(answer));
    }

    /// Everything it was asked, with what was sent.
    pub fn asked(&self) -> Vec<(&'static str, Value)> {
        self.asked.lock().unwrap().clone()
    }

    /// What a service answers that has nothing the matter.
    pub fn usual(asked: &str, sent: &Value) -> Value {
        match asked {
            "createVisitRoom" => {
                let room = format!("room-for-{}", sent["appointmentRef"].as_str().unwrap());
                json!({
                    "joinUrl": format!("https://video.example.org/{room}"),
                    "roomRef": room,
                    "status": "open",
                    "createdAt": "2026-12-01T08:00:00.000Z",
                    "expiresAt": "2027-01-31T12:30:00.000Z",
                })
            }
            "issueJoinToken" => json!({
                "roomRef": sent["roomRef"],
                "token": format!("way-in-of-{}", sent["participantRef"].as_str().unwrap()),
                "role": sent["role"],
                "expiresAt": "2027-01-31T10:15:00.000Z",
            }),
            "endVisitRoom" => json!({
                "roomRef": sent["roomRef"],
                "status": "ended",
                "endedAt": "2027-01-31T10:21:00.000Z",
                "durationSeconds": 1260,
            }),
            other => panic!("there is no {other}"),
        }
    }
}

impl Adapter for Service {
    fn descriptor(&self) -> &Descriptor {
        &self.about
    }

    fn health(&self) -> BoxFuture<'_, Health> {
        Box::pin(async {
            Health {
                state: HealthState::Healthy,
                checked_at: Instant::now(),
                detail: None,
            }
        })
    }

    fn verify_callback(&self, _: &CallbackRequest) -> Result<VerifiedCallback, Failure> {
        let reason = UnauthorizedReason::BadSignature;
        Err(Failure::Unauthorized { reason })
    }
}

impl<O: Operation> Performs<O> for Service {
    fn perform(&self, operation: O) -> BoxFuture<'_, Result<O::Answer, Failure>> {
        let sent = serde_json::to_value(&operation).unwrap();
        self.asked.lock().unwrap().push((O::NAME, sent.clone()));
        let says = self.says.lock().unwrap().pop_front();
        Box::pin(async move {
            O::read(match says {
                Some(says) => says.await?,
                None => Self::usual(O::NAME, &sent),
            })
        })
    }
}

struct Unrecorded;

impl Recorder for Unrecorded {
    fn record(&self, _: &CallRecord) {}
}

/// The routes with these rooms.
pub async fn connected(service: &Arc<Service>) -> Demo {
    let config = VideoConfig {
        vendor_id: "rooms-of-a-test".to_owned(),
        environment: Environment::Sandbox,
        credential_ref: "secret://of-a-test".to_owned(),
        callback_secret_ref: None,
        timeout_ms: 600_000,
        base_url: None,
        region: "us".to_owned(),
        max_participants: 4,
    };
    let service: Arc<dyn Video> = service.clone();
    let rooms = Rooms::from(Partner::new(service, config, Arc::new(Unrecorded)));
    Demo::with(routes(), |server| server.with(Arc::new(rooms)))
        .await
        .unwrap()
}
