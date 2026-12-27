//! A patient with the pages in front of them, and an API behind those.

use openrunic_api_core::Route;
use openrunic_api_core::testing::Demo;
use openrunic_api_forms::path::submission;
use openrunic_api_portal::path::{FORMS, HEALTH_RECORD};
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::forms::{FormDefinition, FormSubmission, FormSubmissionStatus};
use openrunic_database::tables::registration::Patient;
use serde_json::{Value, json};
use uuid::Uuid;

/// An identifier like all the others, which nothing has.
pub const NOBODY: &str = "019f7285-0000-7000-8000-000000000000";

/// The portal of the demo practice, which is a copy that belongs to one test.
pub struct Portal {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

fn routes() -> Vec<Route> {
    let routes = [
        openrunic_api_forms::routes(),
        openrunic_api_portal::routes(),
    ];
    routes.into_iter().flatten().collect()
}

/// The pages with the API itself behind them, on 12 August 2026.
pub async fn portal() -> Portal {
    let (api, demo) = testing::demo(routes()).await;
    let server = Server::new(testing::app(openrunic_portal_record::pages()), &api);
    Portal { api, demo, server }
}

impl Portal {
    /// Testina Patientsson, who has opened this page.
    pub async fn at(&self, address: &str) -> Visitor {
        let mut patient = self.server.signed_in("patient-portal");
        patient.open(address).await;
        patient
    }

    /// Who that is in the practice.
    pub fn testina(&self) -> Uuid {
        self.demo.principal("patient-portal").own_chart.unwrap()
    }

    /// What is kept of this form.
    pub async fn kept(&self, form: Uuid) -> FormSubmission {
        let this = Filter::default().is("id", form);
        self.demo.rows(&this).await.unwrap().remove(0)
    }

    /// The form about her thyroid that Testina has begun.
    pub async fn begun(&self) -> FormSubmission {
        let hers = Filter::default().is("patientId", self.testina());
        let mut forms: Vec<FormSubmission> = self.demo.rows(&hers).await.unwrap();
        forms.retain(|form| form.status == FormSubmissionStatus::InProgress);
        assert_eq!(forms.len(), 1);
        forms.remove(0)
    }

    /// Another form that somebody has begun: these fields, and these answers.
    pub async fn begins(&self, patient: Uuid, fields: Value, answers: Value) -> Uuid {
        let row = json!({
            "key": Uuid::new_v4().simple(),
            "version": 1,
            "title": "About your sleep",
            "bindTo": "PORTAL",
            "definition": { "fields": fields },
        });
        let form: FormDefinition = self.demo.insert(&row).await.unwrap();
        let row = json!({
            "formDefinitionId": form.id,
            "patientId": patient,
            "status": "IN_PROGRESS",
            "values": answers,
        });
        self.demo.insert::<FormSubmission>(&row).await.unwrap().id
    }

    /// Somebody else who may use the portal.
    pub async fn somebody_else(&self) -> Uuid {
        let row = json!({
            "mrn": Uuid::new_v4().simple(),
            "givenName": "Exampla",
            "familyName": "Newcomer",
            "birthDate": "1990-02-03",
            "portalEnabled": true,
        });
        self.demo.insert::<Patient>(&row).await.unwrap().id
    }

    /// Whether the pages have asked for what somebody has answered in this form.
    pub fn was_asked_for(&self, form: Uuid) -> bool {
        let asked = self.api.asked();
        asked.iter().any(|asked| asked.address == submission(form))
    }
}

/// Somebody in a portal whose API says only what a test has told it, and who has opened no page yet.
pub async fn stand_in() -> (StandIn, Visitor) {
    let api = StandIn::start().await;
    let server = Server::new(testing::app(openrunic_portal_record::pages()), &api);
    let patient = server.signed_in("patient-portal");
    (api, patient)
}

/// The same, with this health record, and the page about it is open.
pub async fn with_record(record: &Value) -> Visitor {
    let (api, mut patient) = stand_in().await;
    api.answers("GET", HEALTH_RECORD, record);
    patient.open("/health-record").await;
    patient
}

/// The same with these forms, and the page about them is open.
pub async fn with_forms(forms: &Value) -> Visitor {
    let (api, mut patient) = stand_in().await;
    api.answers("GET", FORMS, forms);
    patient.open("/forms").await;
    patient
}
