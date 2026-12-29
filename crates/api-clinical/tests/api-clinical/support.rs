//! Who is who in the demo practice, a chart with one of everything in it, and a request to every route.

use std::{collections::BTreeSet, fmt};

use jiff::SignedDuration;
use openrunic_api_clinical::{path, routes};
use openrunic_api_core::{
    Method, Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_database::{
    Filter,
    tables::{
        care::{CareTeam, CareTeamParticipant},
        clinical::{
            AllergyIntolerance, ClinicalNote, Condition, Encounter, Immunization, NoteAddendum,
            Observation,
        },
        practice::{Facility, User},
        records::AuditEvent,
        registration::Patient,
    },
};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// The routes of this group, on a practice of their own.
pub async fn demo() -> Demo {
    Demo::new(routes()).await.unwrap()
}

/// One of the two sites: `SPR` is Springfield and `RIV` is Riverbend.
pub async fn site(demo: &Demo, code: &str) -> Uuid {
    demo.id_of::<Facility>("code", code).await.unwrap()
}

/// Testina Patientsson, who also signs in to the portal.
pub async fn testina(demo: &Demo) -> Uuid {
    demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap()
}

/// Exampla Testperson. She is booked and has not been there yet.
pub async fn exampla(demo: &Demo) -> Uuid {
    demo.id_of::<Patient>("mrn", "OR-100483").await.unwrap()
}

/// Boris Testberg, a clinician. Adaeze Okafor is the one who signs in as such.
pub async fn testberg(demo: &Demo) -> Uuid {
    demo.id_of::<User>("email", "b.testberg@demo.invalid")
        .await
        .unwrap()
}

/// Practika Nurseman, a nurse practitioner. She has written none of the notes here and signs none.
pub async fn nurseman(demo: &Demo) -> Uuid {
    demo.id_of::<User>("email", "p.nurseman@demo.invalid")
        .await
        .unwrap()
}

/// The same Boris Testberg, to sign in as.
pub async fn other_clinician(demo: &Demo) -> Principal {
    Principal {
        subject: testberg(demo).await.to_string(),
        ..demo.principal("clinician")
    }
}

/// This many days before now, and after it when there is a minus.
pub fn days_ago(days: i64) -> Instant {
    Instant::from(*Instant::now() - SignedDuration::from_hours(24 * days))
}

/// Somebody who has just been registered, so nobody has anything to do with them yet.
pub async fn newcomer(demo: &Demo) -> Uuid {
    let new = json!({
        "mrn": Uuid::now_v7(),
        "givenName": "Exampla",
        "familyName": "Testcomer",
        "birthDate": "1990-02-03",
        "sexAtBirth": "FEMALE",
    });
    demo.insert::<Patient>(&new).await.unwrap().id
}

/// Makes somebody a member of the care team of a patient, which is a reason to open the chart.
pub async fn join_care_team(demo: &Demo, patient: Uuid, member: Uuid) {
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

/// The last entry of the audit trail.
pub async fn last_entry(demo: &Demo) -> AuditEvent {
    demo.trail().await.unwrap().pop().unwrap()
}

/// What was written to the audit trail while somebody did this.
pub async fn entries_of<T>(demo: &Demo, done: impl Future<Output = T>) -> (T, Vec<AuditEvent>) {
    let before = demo.trail().await.unwrap().len();
    let outcome = done.await;
    (outcome, demo.trail().await.unwrap().split_off(before))
}

/// What was done, entry by entry.
pub fn actions(entries: &[AuditEvent]) -> Vec<&str> {
    entries.iter().map(|entry| entry.action.as_str()).collect()
}

/// What the one entry about this says besides who asked for what.
pub fn noted(entries: &[AuditEvent], action: &str) -> Map<String, Value> {
    let mut found = entries.iter().filter(|entry| entry.action == action);
    let (Some(entry), None) = (found.next(), found.next()) else {
        panic!("there is not one {action} among {:?}", actions(entries));
    };
    let mut noted = entry
        .metadata
        .as_ref()
        .unwrap()
        .as_object()
        .unwrap()
        .clone();
    noted.retain(|name, _| !["requestId", "method", "path"].contains(&name.as_str()));
    noted
}

/// A patient with one of everything in the chart, in a state in which every route has something to do.
pub struct Chart {
    /// Whose it is.
    pub patient: Uuid,
    /// The site of the visit.
    pub site: Uuid,
    /// Who saw to all of it.
    pub provider: Uuid,
    /// A visit that is over and has no signature.
    pub visit: Uuid,
    /// A note that nobody has signed.
    pub draft: Uuid,
    /// A note that is signed and waits for a cosignature.
    pub signed: Uuid,
    pub problem: Uuid,
    pub allergy: Uuid,
    pub dose: Uuid,
    pub observation: Uuid,
}

impl Chart {
    /// Adds all of it to the chart of somebody. It was long ago and Boris Testberg saw to it, so it is no
    /// reason for anybody else to open the chart.
    pub async fn of(demo: &Demo, patient: Uuid, cosigner: Uuid) -> Self {
        let site = site(demo, "SPR").await;
        let provider = testberg(demo).await;
        let (began, ended) = (days_ago(800), days_ago(799));
        let visit = json!({
            "facilityId": site,
            "patientId": patient,
            "providerId": provider,
            "status": "COMPLETED",
            "startedAt": began,
            "endedAt": ended,
        });
        let visit = demo.insert::<Encounter>(&visit).await.unwrap().id;
        let note = |state, signed_at: Option<Instant>| {
            json!({
                "patientId": patient,
                "encounterId": visit,
                "authorId": provider,
                "title": "Office visit note",
                "blocks": [{ "type": "paragraph", "text": "Feels well." }],
                "state": state,
                "signedAt": signed_at,
                "signedById": signed_at.map(|_| provider),
                "lockedAt": signed_at,
                "cosignerId": cosigner,
            })
        };
        let draft = demo
            .insert::<ClinicalNote>(&note("DRAFT", None))
            .await
            .unwrap()
            .id;
        let signed = note("SIGNED", Some(ended));
        let signed = demo.insert::<ClinicalNote>(&signed).await.unwrap().id;
        let problem = json!({
            "patientId": patient,
            "code": "J45.909",
            "display": "Unspecified asthma, uncomplicated",
            "onsetDate": "2020-04-01",
        });
        let allergy = json!({ "patientId": patient, "substanceDisplay": "Penicillin G" });
        let dose = json!({
            "patientId": patient,
            "cvxCode": "150",
            "display": "Influenza vaccine",
            "administeredAt": began,
        });
        let observation = json!({
            "patientId": patient,
            "loincCode": "8867-4",
            "code": "8867-4",
            "display": "Heart rate",
            "valueNumber": 72,
            "unit": "/min",
            "effectiveAt": began,
        });
        Self {
            patient,
            site,
            provider,
            visit,
            draft,
            signed,
            problem: demo.insert::<Condition>(&problem).await.unwrap().id,
            allergy: demo
                .insert::<AllergyIntolerance>(&allergy)
                .await
                .unwrap()
                .id,
            dose: demo.insert::<Immunization>(&dose).await.unwrap().id,
            observation: demo.insert::<Observation>(&observation).await.unwrap().id,
        }
    }

    /// One request to every route of the group. Whoever may open the chart can make all of them, one after
    /// another.
    pub fn every_route(&self) -> Vec<Ask> {
        let Self {
            patient,
            site,
            provider,
            visit,
            draft,
            signed,
            ..
        } = self;
        let blocks = json!([{ "type": "paragraph", "text": "Added later." }]);
        let list = |path| Ask::get(format!("{path}?patientId={patient}"));
        let asks = vec![
            list(path::ENCOUNTERS),
            Ask::post(
                path::ENCOUNTERS,
                json!({
                    "facilityId": site,
                    "patientId": patient,
                    "providerId": provider,
                    "startedAt": days_ago(700),
                }),
            ),
            Ask::get(path::encounter(visit)),
            Ask::patch(path::encounter(visit), json!({ "reasonText": "Follow-up" })),
            Ask::post(path::sign_encounter(visit), json!({})),
            list(path::NOTES),
            Ask::post(
                path::NOTES,
                json!({
                    "patientId": patient,
                    "encounterId": visit,
                    "authorId": provider,
                    "title": "Telephone note",
                    "blocks": blocks,
                }),
            ),
            Ask::get(path::note(draft)),
            Ask::patch(path::note(draft), json!({ "title": "Follow-up note" })),
            Ask::post(path::sign_note(draft), json!({})),
            Ask::post(path::cosign_note(signed), json!({})),
            Ask::get(path::addenda(signed)),
            Ask::post(path::addenda(signed), json!({ "blocks": blocks })),
            list(path::PROBLEMS),
            Ask::post(
                path::PROBLEMS,
                json!({ "patientId": patient, "code": "I10", "display": "Hypertension" }),
            ),
            Ask::get(path::problem(self.problem)),
            Ask::patch(
                path::problem(self.problem),
                json!({ "clinicalStatus": "RESOLVED" }),
            ),
            list(path::ALLERGIES),
            Ask::post(
                path::ALLERGIES,
                json!({ "patientId": patient, "substanceDisplay": "Ibuprofen" }),
            ),
            Ask::get(path::allergy(self.allergy)),
            Ask::patch(
                path::allergy(self.allergy),
                json!({ "criticality": "HIGH" }),
            ),
            list(path::IMMUNISATIONS),
            Ask::post(
                path::IMMUNISATIONS,
                json!({
                    "patientId": patient,
                    "cvxCode": "213",
                    "display": "COVID-19 vaccine",
                    "administeredAt": days_ago(700),
                }),
            ),
            Ask::get(path::immunisation(self.dose)),
            Ask::patch(
                path::immunisation(self.dose),
                json!({ "lotNumber": "LOT-4417" }),
            ),
            list(path::OBSERVATIONS),
            Ask::post(
                path::OBSERVATIONS,
                json!({
                    "patientId": patient,
                    "code": "72166-2",
                    "display": "Tobacco smoking status",
                    "valueText": "Never smoked",
                    "effectiveAt": days_ago(700),
                }),
            ),
            Ask::get(path::observation(self.observation)),
            Ask::patch(
                path::observation(self.observation),
                json!({ "valueNumber": 74 }),
            ),
            Ask::get(path::growth(patient)),
        ];
        let asked: BTreeSet<_> = asks.iter().map(Ask::route).collect();
        let routes = routes();
        let there = routes
            .iter()
            .map(|route| format!("{} {}", route.method(), route.path()));
        assert_eq!(asked, there.collect(), "a request to every route");
        asks
    }

    /// Everything that is in the chart, as it is kept.
    pub async fn contents(&self, demo: &Demo) -> Value {
        let theirs = Filter::default().is("patientId", self.patient);
        let added = Filter::default().is_one_of("noteId", [self.draft, self.signed]);
        json!({
            "visits": demo.rows::<Encounter>(&theirs).await.unwrap(),
            "notes": demo.rows::<ClinicalNote>(&theirs).await.unwrap(),
            "addenda": demo.rows::<NoteAddendum>(&added).await.unwrap(),
            "problems": demo.rows::<Condition>(&theirs).await.unwrap(),
            "allergies": demo.rows::<AllergyIntolerance>(&theirs).await.unwrap(),
            "doses": demo.rows::<Immunization>(&theirs).await.unwrap(),
            "observations": demo.rows::<Observation>(&theirs).await.unwrap(),
        })
    }
}

/// A request to one of the routes.
pub struct Ask {
    pub method: Method,
    pub path: String,
    pub body: Value,
}

impl Ask {
    fn get(path: String) -> Self {
        Self {
            method: Method::GET,
            path,
            body: Value::Null,
        }
    }

    fn post(path: impl Into<String>, body: Value) -> Self {
        Self {
            method: Method::POST,
            path: path.into(),
            body,
        }
    }

    fn patch(path: String, body: Value) -> Self {
        Self {
            method: Method::PATCH,
            path,
            body,
        }
    }

    /// The route it is for, as it is published.
    pub fn route(&self) -> String {
        let (path, _) = self.path.split_once('?').unwrap_or((&self.path, ""));
        let part = |part| {
            if Uuid::try_parse(part).is_ok() {
                "{id}"
            } else {
                part
            }
        };
        let parts: Vec<_> = path.split('/').map(part).collect();
        format!("{} {}", self.method, parts.join("/"))
    }

    /// Whether it asks for a list.
    pub fn lists(&self) -> bool {
        self.method == Method::GET && !self.route().contains("{id}")
    }

    /// Whether it adds a record to a chart, and not to something that is in it.
    pub fn records(&self) -> bool {
        self.method == Method::POST && !self.route().contains("{id}")
    }

    /// Whether somebody puts their name under something there.
    pub fn signs(&self) -> bool {
        self.path.ends_with("sign") || self.route() == "POST /bff/v0/notes/{id}/addenda"
    }

    /// What there is said to be none of when it is out of reach: the patient whom a list or a new record is
    /// about, and otherwise the record.
    pub fn what(&self) -> &'static str {
        if self.lists() || self.records() {
            return "patient";
        }
        match self.path.split('/').nth(3) {
            Some("patients") => "patient",
            Some("encounters") => "encounter",
            Some("notes") => "clinical note",
            Some("problems") => "problem",
            Some("allergies") => "allergy",
            Some("immunisations") => "immunisation",
            _ => "observation",
        }
    }

    /// Somebody makes it.
    pub async fn by(&self, person: &Person<'_>) -> Answered {
        match self.method {
            Method::GET => person.get(&self.path).await,
            Method::POST => person.post(&self.path, &self.body).await,
            _ => person.patch(&self.path, &self.body).await,
        }
    }
}

impl fmt::Display for Ask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.method, self.path, self.body)
    }
}
