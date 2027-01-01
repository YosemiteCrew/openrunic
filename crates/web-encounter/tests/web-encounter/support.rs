//! A practice to write in: the pages, and the API of the demo practice behind them.

use axum::http::{Request, Response};
use openrunic_api_clinical::notes::NoteAnswer;
use openrunic_api_core::DEMO_FACILITY;
use openrunic_api_core::testing::Demo;
use openrunic_api_platform::path::ME;
use openrunic_app_core::address;
use openrunic_app_core::testing::{self, Asked, Named, Role, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{ClinicalNote, Encounter, NoteAddendum};
use openrunic_database::tables::orders::ServiceRequest;
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::tables::registration::Patient;
use serde_json::{Value, json};
use uuid::Uuid;

/// A copy of the demo practice that belongs to one test. It is Wednesday, 12 August 2026, 10:20.
pub struct Practice {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
    /// Tess Patientsson, with high blood pressure and too little iron.
    pub tess: Uuid,
    /// Adaeze Okafor, who is there as soon as a clinician signs in.
    pub adaeze: Uuid,
    /// Bjorn Testberg, who writes in the same notes.
    pub bjorn: Uuid,
    /// The visit of Tess on this morning.
    visit: Uuid,
}

pub async fn practice() -> Practice {
    let routes = [
        openrunic_api_clinical::routes(),
        openrunic_api_inbox::routes(),
        openrunic_api_medications::routes(),
        openrunic_api_orders::routes(),
        openrunic_api_patients::routes(),
        openrunic_api_payments::routes(),
        openrunic_api_platform::routes(),
    ];
    let (api, demo) = testing::demo(routes.into_iter().flatten().collect()).await;
    let server = Server::new(testing::app(openrunic_web_encounter::pages()), &api);
    let of_today = Filter::default().is("reasonText", "Blood pressure review");
    Practice {
        tess: demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap(),
        adaeze: demo.id_of::<User>("familyName", "Okafor").await.unwrap(),
        bjorn: demo.id_of::<User>("familyName", "Testberg").await.unwrap(),
        visit: demo.rows::<Encounter>(&of_today).await.unwrap()[0].id,
        api,
        demo,
        server,
    }
}

/// Puts everything in `different` in place of what stands in the row.
fn with(mut row: Value, different: Value) -> Value {
    let different = different.as_object().unwrap().clone();
    row.as_object_mut().unwrap().extend(different);
    row
}

/// The four blocks of a note with these texts.
pub fn blocks(texts: [&str; 4]) -> Value {
    let keys = ["subjective", "objective", "assessment", "plan"];
    let block = |(key, text)| json!({ "type": "paragraph", "key": key, "text": text });
    keys.into_iter().zip(texts).map(block).collect()
}

/// A button. The palette has commands with the same names, and those are options in a list.
pub fn button(name: &str) -> Named<'_> {
    Role::Button.named(name)
}

pub fn note_at(note: Uuid) -> String {
    format!("/encounters/{note}")
}

impl Practice {
    /// A clinician who has opened this page.
    pub async fn clinician(&self, address: &str) -> Visitor {
        self.signed_in("clinician", address).await
    }

    pub async fn signed_in(&self, role: &str, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in(role);
        visitor.open(address).await;
        visitor
    }

    /// From now on somebody else is signed in, as far as the API says who it is.
    pub async fn is_here_now(&self, user: Uuid) {
        let clinician = self.demo.signed_in_as("clinician");
        let me: Value = clinician.get(ME).await.json().unwrap();
        self.api
            .answers("GET", ME, &with(me, json!({ "userId": user })));
    }

    /// A note about the visit of Tess that Adaeze is writing, with everything in `different` in place of what it
    /// would say.
    pub async fn note(&self, different: Value) -> Uuid {
        let row = json!({
            "patientId": self.tess,
            "encounterId": self.visit,
            "authorId": self.adaeze,
            "title": "Follow-up",
            "state": "UNSIGNED",
            "blocks": blocks(["Sleeps badly.", "BP 128/80 mmHg.", "Essential hypertension.", "Continue lisinopril."]),
        });
        let row = with(row, different);
        self.demo.insert::<ClinicalNote>(&row).await.unwrap().id
    }

    /// The same, signed by Bjorn yesterday.
    pub async fn signed_note(&self, different: Value) -> Uuid {
        let at = "2026-08-11T16:42:00.000Z";
        let signed = json!({
            "authorId": self.bjorn, "state": "SIGNED", "signedAt": at, "signedById": self.bjorn, "lockedAt": at,
        });
        self.note(with(signed, different)).await
    }

    /// The note as it is kept.
    pub async fn kept(&self, note: Uuid) -> NoteAnswer {
        let this = Filter::default().is("id", note);
        let mut rows = self.demo.rows::<ClinicalNote>(&this).await.unwrap();
        rows.remove(0).into()
    }

    /// What the four blocks of the note say as it is kept.
    pub async fn says(&self, note: Uuid) -> [String; 4] {
        let note = self.kept(note).await;
        ["subjective", "objective", "assessment", "plan"].map(|key| {
            let block = note
                .blocks
                .iter()
                .find(|block| block.get("key") == Some(&key.into()));
            block.unwrap()["text"].as_str().unwrap().to_owned()
        })
    }

    /// What was added to the note, as it is kept.
    pub async fn added(&self, note: Uuid) -> Vec<NoteAddendum> {
        let its = Filter::default().is("noteId", note);
        self.demo.rows::<NoteAddendum>(&its).await.unwrap()
    }

    /// An order for Tess, placed by Adaeze an hour ago, with everything in `different` in place of what it would say.
    pub async fn order(&self, different: Value) -> Uuid {
        let row = json!({
            "patientId": self.tess,
            "orderedById": self.adaeze,
            "category": "LAB",
            "status": "PENDED",
            "intent": "ORDER",
            "priority": "ROUTINE",
            "code": "LAB-FERRITIN",
            "codeSystem": "http://openrunic.dev/codes",
            "display": "Ferritin",
            "requestedAt": "2026-08-12T09:20:00.000Z",
        });
        let row = with(row, different);
        self.demo.insert::<ServiceRequest>(&row).await.unwrap().id
    }

    /// Somebody whom Bjorn saw over a year ago and nobody since, so that their chart is closed to everybody else.
    pub async fn long_gone(&self) -> Uuid {
        let row = json!({
            "mrn": "OR-100999", "givenName": "Exampla", "familyName": "Newcomer", "birthDate": "1990-02-03",
        });
        let patient: Patient = self.demo.insert(&row).await.unwrap();
        let visit = json!({
            "patientId": patient.id,
            "facilityId": self.demo.id_of::<Facility>("name", DEMO_FACILITY).await.unwrap(),
            "providerId": self.bjorn,
            "startedAt": "2025-11-20T09:00:00.000Z",
        });
        let _: Encounter = self.demo.insert(&visit).await.unwrap();
        patient.id
    }

    /// Everything that was ordered for somebody with this code, the newest first.
    pub async fn ordered(&self, patient: Uuid, code: &str) -> Vec<ServiceRequest> {
        let these = Filter::default().is("patientId", patient).is("code", code);
        let mut orders = self.demo.rows::<ServiceRequest>(&these).await.unwrap();
        orders.sort_by_key(|order| std::cmp::Reverse(*order.requested_at));
        orders
    }

    /// Everything that the API was asked for since then, as "GET /bff/v0/notes".
    pub fn asked_since(&self, before: usize) -> Vec<String> {
        let asked = self.api.asked().into_iter().skip(before);
        let path = |asked: Asked| {
            format!(
                "{} {}",
                asked.method,
                asked.address.split('?').next().unwrap()
            )
        };
        asked.map(path).collect()
    }
}

/// What the program in the browser sends while somebody types: everything that is in the form, and no button.
pub async fn types(visitor: &mut Visitor, to: &str, fields: &Value) -> Response<Vec<u8>> {
    let body = address("", fields).trim_start_matches('?').to_owned();
    let form = Request::post(to)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body);
    visitor.send(form.unwrap()).await
}
