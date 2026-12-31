//! The app with something behind it that stands in for the API.

use axum::Router;
use axum::routing::get;
use openrunic_app_core::testing::{Server, StandIn};
use openrunic_app_core::{Answer, App, Page, Visit};
use serde_json::{Value, json};

/// Where the API says who somebody is.
pub const ME: &str = "/bff/v0/me";
/// Whoever has signed in, as the API knows them.
pub const USER: &str = "00000000-0000-4000-8000-000000000001";

/// Where the API has the patients.
pub const PATIENTS: &str = "/bff/v0/patients";

/// The app with these settings. Its API knows everybody as a clinician, and has no patients.
pub async fn app(settings: &[(&str, &str)]) -> (Server, StandIn) {
    behind(openrunic_web::app(), settings).await
}

/// The same with one more page in the frame, at `/page`.
pub async fn with_page(page: fn() -> Page) -> Server {
    let app = openrunic_web::app();
    let more = Router::new().route(
        "/page",
        get(move |_: Visit| async move { Answer::Ok(page()) }),
    );
    let app = App {
        pages: app.pages.merge(more),
        ..app
    };
    behind(app, &[]).await.0
}

async fn behind(app: App, settings: &[(&str, &str)]) -> (Server, StandIn) {
    let api = StandIn::start().await;
    api.answers(
        "GET",
        ME,
        &json!({ "roles": ["clinician"], "permissions": [], "userId": USER }),
    );
    api.answers("GET", PATIENTS, &list(&[]));
    let mut all = vec![("OPENRUNIC_API_INTERNAL_URL", api.address())];
    all.extend_from_slice(settings);
    (Server::with(app, &all), api)
}

/// One page of a list, as the API sends it.
pub fn list(rows: &[Value]) -> Value {
    json!({ "data": rows, "page": { "page": 1, "pageSize": 6, "total": rows.len(), "totalPages": 1 } })
}

/// Testina Patientsson, as the API sends her. She is called Tess.
pub fn patient() -> Value {
    json!({
        "id": "00000000-0000-4000-8000-000000100482",
        "mrn": "OR-100482",
        "primaryFacilityId": null,
        "name": {
            "given": "Testina", "middle": null, "family": "Patientsson", "prefix": null, "suffix": null,
            "preferred": "Tess",
        },
        "birthDate": "1987-03-14",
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
    })
}
