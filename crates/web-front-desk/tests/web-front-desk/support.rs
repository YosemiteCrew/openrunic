//! A front desk to test with: the pages, and an API behind them.

use openrunic_api_core::testing::Demo;
use openrunic_api_patients::path::PATIENTS;
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_database::tables::registration::Patient;
use serde_json::{Value, json};

/// The front desk of the demo practice. The practice is a copy that belongs to one test.
pub struct Desk {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

/// The pages with the API itself behind them.
pub async fn desk() -> Desk {
    let mut routes = openrunic_api_patients::routes();
    routes.extend(openrunic_api_platform::routes());
    let (api, demo) = testing::demo(routes).await;
    let server = Server::new(testing::app(openrunic_web_front_desk::pages()), &api);
    Desk { api, demo, server }
}

impl Desk {
    /// Somebody at the desk, who has opened this page.
    pub async fn at(&self, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in("front-desk");
        visitor.open(address).await;
        visitor
    }

    /// Registers somebody without the form, with everything in `different` in place of what they would have.
    pub async fn has(&self, different: Value) -> Patient {
        let mut row = json!({
            "mrn": "OR-900001",
            "givenName": "Xanthippa",
            "familyName": "Exampleson",
            "birthDate": "1980-02-03",
            "sexAtBirth": "FEMALE",
        });
        put(&mut row, different);
        self.demo.insert::<Patient>(&row).await.unwrap()
    }

    /// Everybody in the practice with this number.
    pub async fn with_number(&self, mrn: &str) -> Vec<Patient> {
        let mut everybody = self
            .demo
            .rows::<Patient>(&openrunic_database::Filter::default())
            .await
            .unwrap();
        everybody.retain(|patient| patient.mrn == mrn);
        everybody
    }
}

/// Somebody at the desk of a practice that has nobody in it yet, who has opened this page.
pub async fn nobody_yet(address: &str) -> (StandIn, Server, Visitor) {
    let (api, server, mut visitor) = stand_in().await;
    practice_has(&api, &[], 0);
    visitor.open(address).await;
    (api, server, visitor)
}

/// Somebody at a desk whose API says only what a test has told it, and who has opened no page yet.
pub async fn stand_in() -> (StandIn, Server, Visitor) {
    let api = StandIn::start().await;
    let server = Server::new(testing::app(openrunic_web_front_desk::pages()), &api);
    let visitor = server.signed_in("front-desk");
    (api, server, visitor)
}

/// A patient in the words of the API, with everything in `different` in place of what they would have.
pub fn patient(mrn: &str, given: &str, family: &str, different: Value) -> Value {
    let digits = mrn.trim_start_matches("OR-");
    let mut patient = json!({
        "id": format!("00000000-0000-4000-8000-{digits:0>12}"),
        "mrn": mrn,
        "primaryFacilityId": null,
        "name": { "given": given, "middle": null, "family": family, "prefix": null, "suffix": null, "preferred": null },
        "birthDate": "1980-02-03",
        "deceasedAt": null,
        "sexAtBirth": "FEMALE",
        "genderIdentityCode": null,
        "pronouns": null,
        "raceCodes": [],
        "ethnicityCodes": [],
        "languageCode": "en-US",
        "maritalStatusCode": null,
        "telecom": { "email": null, "phoneMobile": null, "phoneHome": null },
        "address": {
            "line1": null, "line2": null, "city": null, "state": null, "postalCode": null, "country": "US",
        },
        "sensitivityClass": "NORMAL",
        "portalEnabled": false,
        "active": true,
        "createdAt": "2026-01-02T03:04:05.000Z",
        "updatedAt": "2026-01-02T03:04:05.000Z",
    });
    put(&mut patient, different);
    patient
}

/// Tells the API who is in the practice, and how many that is in all.
pub fn practice_has(api: &StandIn, patients: &[Value], total: usize) {
    let page = json!({ "page": 1, "pageSize": 100, "total": total, "totalPages": 1 });
    api.answers("GET", PATIENTS, &json!({ "data": patients, "page": page }));
}

pub fn put(row: &mut Value, different: Value) {
    let Value::Object(different) = different else {
        return;
    };
    for (name, value) in different {
        match (&mut row[name.as_str()], value) {
            (old @ Value::Object(_), new @ Value::Object(_)) => put(old, new),
            (old, new) => *old = new,
        }
    }
}
