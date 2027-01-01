//! A chart to test with: the pages, and the API of the demo practice behind them.

use openrunic_api_core::testing::Demo;
use openrunic_app_core::testing::{self, Element, Role, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::Table;
use openrunic_database::tables::care::{CareTeam, CareTeamParticipant};
use openrunic_database::tables::clinical::{
    AllergyIntolerance, Condition, MedicationRequest, MedicationStatement, Observation,
};
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::tables::registration::Patient;
use openrunic_database::tables::scheduling::Appointment;
use serde_json::{Value, json};
use uuid::Uuid;

/// A copy of the demo practice that belongs to one test. It is Wednesday, 12 August 2026, 10:20.
pub struct Practice {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
    /// Somebody with a full chart: Tess Patientsson, born on 14 March 1987.
    pub tess: Uuid,
    /// A clinician, Adaeze Okafor, and where she works.
    pub provider: Uuid,
    pub facility: Uuid,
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
    let server = Server::new(testing::app(openrunic_web_chart::pages()), &api);
    Practice {
        tess: demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap(),
        provider: demo.id_of::<User>("familyName", "Okafor").await.unwrap(),
        facility: demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        api,
        demo,
        server,
    }
}

/// The address of a chart, or of something in it: `at(patient, "?tab=visits")`.
pub fn at(patient: impl std::fmt::Display, rest: &str) -> String {
    format!("/patients/{patient}{rest}")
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

    /// Something on the chart of Tess, by what stands in one of its columns:
    /// `practice.hers::<Condition>("code", "J45.909")`.
    pub async fn hers<T: Table>(&self, column: &'static str, value: &str) -> Uuid {
        let filter = Filter::default()
            .is("patientId", self.tess)
            .is(column, value);
        let database = self.demo.open().await.unwrap();
        database.values::<T, _>("id", &filter).await.unwrap()[0]
    }

    /// Somebody with nothing on their chart yet, with everything in `different` in place of what they would have.
    ///
    /// Everybody who works here is in their care team. Nobody else finds the chart of somebody they have never seen.
    pub async fn newcomer(&self, different: Value) -> Uuid {
        let row = json!({
            "mrn": "OR-900001",
            "givenName": "Nova",
            "familyName": "Blankley",
            "birthDate": "1980-02-03",
            "sexAtBirth": "FEMALE",
        });
        let practice = self.demo.open().await.unwrap();
        let patient = practice
            .insert::<Patient>(&with(row, different))
            .await
            .unwrap()
            .id;
        let team = json!({ "patientId": patient, "status": "ACTIVE" });
        let team = practice.insert::<CareTeam>(&team).await.unwrap().id;
        for member in practice
            .values::<User, Uuid>("id", &Filter::default())
            .await
            .unwrap()
        {
            let row = json!({
                "careTeamId": team,
                "patientId": patient,
                "memberType": "USER",
                "memberUserId": member,
                "roleCode": "207Q00000X",
                "roleSystem": "http://nucc.org/provider-taxonomy",
            });
            practice.insert::<CareTeamParticipant>(&row).await.unwrap();
        }
        practice.commit().await.unwrap();
        patient
    }

    pub async fn problem(&self, patient: Uuid, display: &str, different: Value) -> Uuid {
        let row = json!({
            "patientId": patient,
            "code": "Z00.00",
            "codeSystem": "http://hl7.org/fhir/sid/icd-10-cm",
            "display": display,
            "recordedAt": "2026-01-05T09:00:00.000Z",
        });
        self.demo
            .insert::<Condition>(&with(row, different))
            .await
            .unwrap()
            .id
    }

    pub async fn allergy(&self, patient: Uuid, substance: &str, different: Value) -> Uuid {
        let row = json!({
            "patientId": patient,
            "substanceDisplay": substance,
            "category": "MEDICATION",
            "recordedAt": "2026-01-05T09:00:00.000Z",
        });
        self.demo
            .insert::<AllergyIntolerance>(&with(row, different))
            .await
            .unwrap()
            .id
    }

    pub async fn medicine(&self, patient: Uuid, display: &str, different: Value) -> Uuid {
        let row = json!({
            "patientId": patient,
            "display": display,
            "reportedAt": "2026-01-05T09:00:00.000Z",
        });
        self.demo
            .insert::<MedicationStatement>(&with(row, different))
            .await
            .unwrap()
            .id
    }

    /// Something that was prescribed here on 3 August, and that the pharmacy has.
    pub async fn prescription(&self, patient: Uuid, display: &str, different: Value) -> Uuid {
        let written = "2026-08-03T09:00:00.000Z";
        let row = json!({
            "patientId": patient,
            "prescriberId": self.provider,
            "display": display,
            "sig": {},
            "sigText": "One tablet daily",
            "quantity": 30,
            "quantityUnit": "tablet",
            "refills": 0,
            "status": "TRANSMITTED",
            "writtenAt": written,
            "transmittedAt": written,
        });
        self.demo
            .insert::<MedicationRequest>(&with(row, different))
            .await
            .unwrap()
            .id
    }

    pub async fn reading(&self, patient: Uuid, code: &str, value: f64, different: Value) -> Uuid {
        let row = json!({
            "patientId": patient,
            "category": "VITAL_SIGNS",
            "status": "FINAL",
            "loincCode": code,
            "code": code,
            "codeSystem": "http://loinc.org",
            "display": "Body weight",
            "valueNumber": value,
            "unit": "kg",
            "effectiveAt": "2026-08-01T09:00:00.000Z",
        });
        self.demo
            .insert::<Observation>(&with(row, different))
            .await
            .unwrap()
            .id
    }

    pub async fn appointment(&self, patient: Uuid, start: &str, different: Value) -> Uuid {
        let row = json!({
            "facilityId": self.facility,
            "patientId": patient,
            "providerId": self.provider,
            "typeCode": "FU-15",
            "typeDisplay": "Follow-up, 15 minutes",
            "status": "BOOKED",
            "start": start,
            "end": start,
            "durationMinutes": 15,
        });
        self.demo
            .insert::<Appointment>(&with(row, different))
            .await
            .unwrap()
            .id
    }

    /// A visit, and the note about it when `note` says what state it is in. It was begun when the visit was.
    pub async fn visit(
        &self,
        patient: Uuid,
        started: &str,
        note: Option<&str>,
    ) -> (Uuid, Option<Uuid>) {
        use openrunic_database::tables::clinical::Encounter;
        let row = json!({
            "facilityId": self.facility,
            "patientId": patient,
            "providerId": self.provider,
            "class": "AMBULATORY",
            "status": "COMPLETED",
            "reasonText": "Cough for a week",
            "startedAt": started,
        });
        let visit = self.demo.insert::<Encounter>(&row).await.unwrap().id;
        let Some(state) = note else {
            return (visit, None);
        };
        (visit, Some(self.note(patient, visit, state, started).await))
    }

    /// A visit with a note at a site where nobody of the demo practice works, so that only the note is seen here. It
    /// answers with the visit.
    pub async fn visit_elsewhere(&self, patient: Uuid, started: &str) -> Uuid {
        use openrunic_database::tables::clinical::Encounter;
        let site = json!({ "code": "FAR", "name": "Faraway annex", "timezone": "Etc/UTC" });
        let known = Filter::default().is("code", "FAR");
        let known = self.demo.rows::<Facility>(&known).await.unwrap().pop();
        let site = match known {
            Some(site) => site.id,
            None => self.demo.insert::<Facility>(&site).await.unwrap().id,
        };
        let row = json!({
            "facilityId": site,
            "patientId": patient,
            "providerId": self.provider,
            "class": "AMBULATORY",
            "status": "COMPLETED",
            "startedAt": started,
        });
        let visit = self.demo.insert::<Encounter>(&row).await.unwrap().id;
        self.note(patient, visit, "SIGNED", started).await;
        visit
    }

    /// A note about a visit, begun at this moment.
    pub async fn note(&self, patient: Uuid, visit: Uuid, state: &str, begun: &str) -> Uuid {
        use openrunic_database::tables::clinical::ClinicalNote;
        let row = json!({
            "patientId": patient,
            "encounterId": visit,
            "authorId": self.provider,
            "title": "Office visit note",
            "blocks": [],
            "state": state,
            "createdAt": begun,
        });
        self.demo.insert::<ClinicalNote>(&row).await.unwrap().id
    }
}

/// The text of a section of the rail or of the page, by its name.
pub fn region(visitor: &Visitor, name: &str) -> String {
    visitor.find(Role::Region.named(name)).text()
}

/// The names of the tabs, each with its number right behind it: `Visits10`.
pub fn tabs(visitor: &Visitor) -> Vec<String> {
    visitor.all(Role::Tab).iter().map(Element::name).collect()
}

/// A row with everything in `different` in place of what it would have.
pub fn with(mut row: Value, different: Value) -> Value {
    if let (Value::Object(row), Value::Object(different)) = (&mut row, different) {
        row.extend(different);
    }
    row
}
