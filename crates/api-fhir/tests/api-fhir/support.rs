//! What several of these tests start from.

use std::sync::Arc;

use openrunic_api_core::{
    Principal, Route, permission,
    testing::{Answered, Demo, Person},
};
use openrunic_api_fhir::{Installation, path, routes};
use openrunic_database::tables::{
    Table, clinical::Encounter, practice::Facility, records::AuditEvent, registration::Patient,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// The address that forms are published under in these tests.
pub const FORMS: &str = "https://forms.example.org/fhir";

/// The demo practice with everything that is served under `/fhir`.
pub async fn demo() -> Demo {
    with(routes()).await
}

/// The demo practice with these routes.
pub async fn with(routes: Vec<Route>) -> Demo {
    let installation = Installation {
        base: Some(FORMS.to_owned()),
        ..Installation::default()
    };
    let equip = |server: openrunic_api_core::Server| server.with(Arc::new(installation));
    Demo::with(routes, equip).await.unwrap()
}

/// The clinician, with every site and every role there is for the staff.
pub fn somebody_with_every_role(demo: &Demo) -> Principal {
    let staff = permission::ROLES.into_iter();
    let staff = staff.filter(|role| *role != "patient-portal");
    Principal {
        roles: staff.map(str::to_owned).collect(),
        ..demo.principal("clinician")
    }
}

/// The two sites of the demo practice. The first is the one that people in these tests work at.
pub async fn sites(demo: &Demo) -> [Uuid; 2] {
    let site = async |code| demo.id_of::<Facility>("code", code).await.unwrap();
    [site("SPR").await, site("RIV").await]
}

/// The clinician, with a grant for this site only.
pub fn clinician_at(demo: &Demo, site: Uuid) -> Person<'_> {
    demo.signed_in(Principal {
        facilities: vec![site],
        ..demo.principal("clinician")
    })
}

/// Expects that the first of two resources in a chart is found by whoever works at the first site only, and that
/// the second one, which is of the other site, is not.
///
/// That it says there is none and not that it is out of reach matters: somebody who guesses would learn from it
/// that the patient was there.
pub async fn is_for_its_site(demo: &Demo, kind: &str, patient: Uuid, resources: [Uuid; 2]) {
    let [here, elsewhere] = resources.map(|id| id.to_string());
    let address = path::resource(kind, &elsewhere);
    let list = format!("{}?_count=100&patient={patient}", path::resources(kind));
    let [site, _] = sites(demo).await;
    let person = clinician_at(demo, site);
    let answer = person.get(&address).await;
    assert_eq!(answer.status, 404, "{address}");
    assert_eq!(complaints(&answer), [format!("not-found: No such {kind}.")]);
    let page = ids(&get(&person, &list).await);
    assert!(page.contains(&here) && !page.contains(&elsewhere), "{kind}");
    // One permission is a grant for all of the sites.
    let admin = demo.signed_in(Principal {
        roles: vec!["admin".to_owned(), "clinician".to_owned()],
        ..demo.principal("clinician")
    });
    assert_eq!(get(&admin, &address).await["id"], elsewhere);
    let page = ids(&get(&admin, &list).await);
    assert!(page.contains(&here) && page.contains(&elsewhere), "{kind}");
}

/// Somebody who was registered at this site and has nothing to do with anybody yet.
pub async fn newcomer(demo: &Demo, site: Uuid) -> Patient {
    let row = json!({
        "mrn": Uuid::new_v4().simple(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "primaryFacilityId": site,
    });
    demo.insert(&row).await.unwrap()
}

/// Writes down that the clinician saw this patient at this site on a day, so that she looks after them.
pub async fn seen(demo: &Demo, patient: Uuid, site: Uuid, day: &str) {
    let visit = json!({
        "patientId": patient,
        "facilityId": site,
        "providerId": demo.signed_in_as("clinician").user,
        "class": "AMBULATORY",
        "status": "COMPLETED",
        "startedAt": format!("{day}T09:00:00.000Z"),
    });
    demo.insert::<Encounter>(&visit).await.unwrap();
}

/// Another row like this one, apart from what is given.
pub async fn copy<T: Serialize + Table>(demo: &Demo, row: &T, changes: Value) -> T {
    let mut row = serde_json::to_value(row).unwrap();
    let columns = row.as_object_mut().unwrap();
    for by_itself in ["id", "tenantId", "createdAt", "updatedAt"] {
        columns.remove(by_itself);
    }
    columns.extend(changes.as_object().unwrap().clone());
    demo.insert(&row).await.unwrap()
}

/// What is there, as JSON. A test that wants something else than an answer says so itself.
pub async fn get(person: &Person<'_>, address: &str) -> Value {
    let answer = person.get(address).await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(answer.header("content-type"), "application/fhir+json");
    answer.json().unwrap()
}

/// The resources on a page.
pub fn found(bundle: &Value) -> Vec<Value> {
    assert_eq!(bundle["resourceType"], "Bundle");
    assert_eq!(bundle["type"], "searchset");
    let entries = bundle["entry"].as_array().into_iter().flatten();
    let matches = entries.filter(|entry| entry["search"]["mode"] == "match");
    matches.map(|entry| entry["resource"].clone()).collect()
}

/// The identifiers of the resources on a page, in their order.
pub fn ids(bundle: &Value) -> Vec<String> {
    let found = found(bundle);
    let id = |resource: &Value| resource["id"].as_str().unwrap().to_owned();
    found.iter().map(id).collect()
}

/// Where a page says that another one is.
pub fn link(bundle: &Value, relation: &str) -> Option<String> {
    let links = bundle["link"].as_array().unwrap();
    let link = links.iter().find(|link| link["relation"] == relation)?;
    Some(link["url"].as_str().unwrap().to_owned())
}

/// What is wrong with a request, as `code at expression: diagnostics`. The number of the request, which is in
/// every outcome, is checked and left out.
pub fn complaints(answer: &Answered) -> Vec<String> {
    assert_eq!(answer.header("content-type"), "application/fhir+json");
    let outcome: Value = answer.json().unwrap();
    assert_eq!(outcome["resourceType"], "OperationOutcome");
    let mut issues = outcome["issue"].as_array().unwrap().clone();
    let number = issues.pop().unwrap();
    let id = answer.header("x-request-id");
    assert_eq!(number["severity"], "information");
    assert_eq!(number["diagnostics"], format!("requestId: {id}"));
    let complaint = |issue: &Value| {
        assert_eq!(issue["severity"], "error");
        let code = issue["code"].as_str().unwrap();
        let diagnostics = issue["diagnostics"].as_str().unwrap();
        match issue["expression"][0].as_str() {
            Some(expression) => format!("{code} at {expression}: {diagnostics}"),
            None => format!("{code}: {diagnostics}"),
        }
    };
    issues.iter().map(complaint).collect()
}

/// What was written down since there were this many entries.
pub async fn trail_since(demo: &Demo, before: usize) -> Vec<AuditEvent> {
    demo.trail().await.unwrap().split_off(before)
}

/// Where somebody was turned away since then, and why. What is written down with every refusal is left out.
pub async fn turned_away(demo: &Demo, before: usize) -> Vec<(String, Value)> {
    let written = trail_since(demo, before).await.into_iter();
    let refused = written.filter(|entry| entry.action == "authorisation.denied");
    let refused = refused.map(|entry| {
        let what = (entry.target_type.as_str(), entry.outcome.as_str());
        assert_eq!(what, ("Route", "failure"));
        let mut why = json!(entry.metadata);
        for always in ["method", "path", "requestId", "roles"] {
            assert!(why.as_object_mut().unwrap().remove(always).is_some());
        }
        (entry.target_id.unwrap(), why)
    });
    refused.collect()
}
