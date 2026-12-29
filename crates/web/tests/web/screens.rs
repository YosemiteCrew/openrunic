//! Every screen of the practice, with the whole API behind it.

use std::collections::HashSet;

use axum::http::Request;
use openrunic_api_core::{Principal, testing::Demo};
use openrunic_app_core::testing::{self, Role, Server};
use openrunic_database::tables::clinical::{ClinicalNote, Encounter};
use openrunic_database::tables::financial::{ChargeItem, Claim, Payment, Statement};
use openrunic_database::tables::forms::FormSubmission;
use openrunic_database::tables::inbox::Task;
use openrunic_database::tables::orders::{DiagnosticReport, ServiceRequest};
use openrunic_database::tables::registration::Patient;
use openrunic_database::{Filter, tables::Table};
use serde::Serialize;
use serde_json::{Value, json};

/// Where every screen is, and what the tab of a browser calls it.
const SCREENS: [(&str, &str); 22] = [
    ("/schedule", "Schedule"),
    ("/schedule/flow-board", "Flow Board"),
    ("/patients", "Patients"),
    ("/patients/new", "Register patient"),
    ("/inbox", "Inbox"),
    ("/results", "Results"),
    ("/orders", "Orders"),
    ("/orders/new", "New order"),
    ("/billing", "Billing"),
    ("/billing/charges", "Fee sheet"),
    ("/billing/claims", "Claim workbench"),
    ("/billing/remittance", "Remittance"),
    ("/billing/statements", "Statements and AR"),
    ("/billing/payments", "Payments"),
    ("/reports", "Reports"),
    ("/admin", "Admin"),
    ("/admin/users", "Users and roles"),
    ("/admin/facilities", "Facilities"),
    ("/admin/audit", "Audit trail"),
    ("/admin/integrations", "Integrations"),
    ("/admin/forms", "Form builder"),
    ("/admin/developer", "Developer platform"),
];

/// Somebody with nine tabs open tells them apart by their names, and writes into the wrong one when two have the same.
#[tokio::test]
async fn every_screen_is_there_and_has_a_tab_of_its_own() {
    let routes = openrunic_api::testing::routes().await.unwrap();
    let (api, _demo) = testing::demo(routes).await;
    let server = Server::new(openrunic_web::app(), &api);
    let mut visitor = server.signed_in("clinician");

    // Every screen that the palette leads to is in the list above.
    visitor.open("/palette").await;
    let places = visitor.find(Role::Listbox).all(Role::Option);
    let places: HashSet<_> = places
        .iter()
        .filter_map(|place| place.attribute("href"))
        .collect();
    assert_eq!(places, HashSet::from(SCREENS.map(|(address, _)| address)));

    let mut tabs = HashSet::new();
    for (address, name) in SCREENS {
        visitor.open(address).await;
        assert_eq!(visitor.status(), 200, "{address}");
        assert_eq!(visitor.tab(), format!("{name} - openrunic"), "{address}");
        assert!(tabs.insert(name), "{name} is the name of two screens");
    }
    visitor.open("/patients").await;
    let links = visitor.all(Role::Link);
    let mut links = links.iter().filter_map(|link| link.attribute("href"));
    let insurance = links.find(|to| to.ends_with("/insurance")).unwrap();
    let insurance = insurance.to_owned();
    visitor.open(&insurance).await;
    assert_eq!(
        (visitor.status(), visitor.tab()),
        (200, "Insurance - openrunic".to_owned())
    );

    // What has a Spanish name has it in the tab too. The words about the record are English until somebody who knows
    // both has written them, because a wrong one would do more harm.
    visitor.reads("es");
    for (address, name) in [
        ("/schedule", "Agenda"),
        ("/billing", "Facturación"),
        ("/results", "Results"),
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.tab(), format!("{name} - openrunic"), "{address}");
    }
}

/// One long word makes the whole page scroll sideways unless it may be broken anywhere. `break-word` is not enough,
/// because the column stays as wide as the word.
#[tokio::test]
async fn a_word_in_the_inbox_can_be_longer_than_its_column() {
    let routes = openrunic_api::testing::routes().await.unwrap();
    let (api, demo) = testing::demo(routes).await;
    let clinician = demo.signed_in_as("clinician");
    let word = "x".repeat(120);
    let task = json!({
        "type": "GENERAL", "title": word, "assigneeType": "USER", "assigneeUserId": clinician.user,
    });
    let answer = clinician.post("/bff/v0/tasks", &task).await;
    assert_eq!(answer.status, 201, "{answer}");

    let mut visitor = Server::new(openrunic_web::app(), &api).signed_in("clinician");
    let request = Request::get("/inbox").body(String::new()).unwrap();
    let source = String::from_utf8(visitor.send(request).await.into_body()).unwrap();
    let columns = source.split("<span class=\"or-inbox__body\">").skip(1);
    let mut columns =
        columns.filter_map(|rest| rest.split("<span class=\"or-inbox__state\"").next());
    assert!(columns.any(|column| column.contains(&word)));

    let styles = openrunic_web::app().styles.concat();
    let rules = styles.split(".or-inbox__body {").skip(1);
    let rules: Vec<_> = rules.filter_map(|rest| rest.split('}').next()).collect();
    assert!(
        rules
            .iter()
            .any(|rule| rule.contains("overflow-wrap: anywhere;")),
        "{rules:?}"
    );
    assert!(
        !rules.iter().any(|rule| rule.contains("break-word")),
        "{rules:?}"
    );
}

/// What goes wrong for somebody on every screen, if anything does, without the numbers of the requests.
async fn trouble(server: &Server, demo: &Demo, who: Principal) -> Vec<String> {
    let mut visitor = server.signed_in_with(demo, who);
    let mut trouble = Vec::new();
    for (address, _) in SCREENS {
        visitor.open(address).await;
        let status = visitor.status();
        let alerts = visitor.all(Role::Alert);
        for alert in alerts {
            let text = alert.text();
            let text = text.split(" Request id ").next().unwrap();
            trouble.push(format!("{address} ({status}): {text}"));
        }
        if visitor.text().contains("Name not available") {
            trouble.push(format!("{address}: somebody has no name"));
        }
    }
    trouble
}

/// For somebody who works at one site of a practice nothing goes wrong that does not for somebody who works at all of them.
/// Among the patients of a practice there are always some whom they may know nothing about, and none of these may take the
/// others away.
async fn has_every_screen(role: &str) {
    let routes = openrunic_api::testing::routes().await.unwrap();
    let (api, demo) = testing::demo(routes).await;
    let server = Server::new(openrunic_web::app(), &api);
    let sites = demo.signed_in_as("admin").get("/bff/v0/facilities").await;
    let sites: Value = serde_json::from_slice(&sites.body).unwrap();
    let everywhere = trouble(&server, &demo, demo.principal(role)).await;
    for code in ["SPR", "RIV"] {
        let mut sites = sites["data"].as_array().unwrap().iter();
        let site = sites.find(|site| site["code"] == code).unwrap();
        let who = Principal {
            facilities: vec![serde_json::from_value(site["id"].clone()).unwrap()],
            ..demo.principal(role)
        };
        for wrong in trouble(&server, &demo, who).await {
            assert!(!wrong.contains("could not find"), "{code}: {wrong}");
            assert!(everywhere.contains(&wrong), "{code}: {wrong}");
        }
    }
}

#[tokio::test]
async fn a_clinician_of_one_site_has_every_screen() {
    has_every_screen("clinician").await;
}

#[tokio::test]
async fn a_front_desk_of_one_site_has_every_screen() {
    has_every_screen("front-desk").await;
}

#[tokio::test]
async fn a_biller_of_one_site_has_every_screen() {
    has_every_screen("biller").await;
}

#[tokio::test]
async fn somebody_who_only_reads_at_one_site_has_every_screen() {
    has_every_screen("read-only").await;
}

/// Adds a row like the first one of the demo practice, but with these values where it has such a column.
async fn like_the_first<T: Table + Serialize>(demo: &Demo, different: &Value) {
    let rows: Vec<T> = demo.rows(&Filter::default()).await.unwrap();
    let mut row = json!(rows[0]);
    let columns = row.as_object_mut().unwrap();
    for column in ["id", "createdAt", "updatedAt"] {
        columns.remove(column);
    }
    for (column, value) in different.as_object().unwrap() {
        if let Some(there) = columns.get_mut(column) {
            *there = value.clone();
        }
    }
    let added = demo.insert::<T>(&row).await;
    added.unwrap_or_else(|failed| panic!("{}: {failed}", T::NAME));
}

/// Adds somebody who has been here only once: so many days ago, or by mistake. There is something about them on every list.
async fn add_somebody(demo: &Demo, number: &str, visit: &Value) {
    let patient = json!({
        "mrn": number, "givenName": "Testina", "familyName": "Unattended", "birthDate": "1990-02-03",
    });
    let patient: Patient = demo.insert(&patient).await.unwrap();
    let visits: Vec<Encounter> = demo.rows(&Filter::default()).await.unwrap();
    let mut row = json!({
        "patientId": patient.id, "providerId": visits[0].provider_id,
        "facilityId": visits[0].facility_id, "class": "AMBULATORY",
    });
    let columns = row.as_object_mut().unwrap();
    columns.extend(visit.as_object().unwrap().clone());
    let visit: Encounter = demo.insert(&row).await.unwrap();
    let theirs = json!({
        "patientId": patient.id, "encounterId": visit.id, "subjectId": visit.id,
        "claimNumber": number, "statementNumber": number, "reference": number,
        "accessionNumber": number, "sourceEventId": number, "externalId": number,
    });
    like_the_first::<ClinicalNote>(demo, &theirs).await;
    like_the_first::<ServiceRequest>(demo, &theirs).await;
    like_the_first::<DiagnosticReport>(demo, &theirs).await;
    like_the_first::<Task>(demo, &theirs).await;
    like_the_first::<FormSubmission>(demo, &theirs).await;
    like_the_first::<ChargeItem>(demo, &theirs).await;
    like_the_first::<Claim>(demo, &theirs).await;
    like_the_first::<Statement>(demo, &theirs).await;
    like_the_first::<Payment>(demo, &theirs).await;
}

/// A visit that was written down for the wrong person is no reason to open their chart, and neither is one of more than a
/// year ago. Whoever works here has every other row of every list all the same.
///
/// The second screen is one where these patients are left out for this role, and it has to say so.
async fn keeps_every_screen(role: &str, without: &str) {
    let routes = openrunic_api::testing::routes().await.unwrap();
    let (api, demo) = testing::demo(routes).await;
    let server = Server::new(openrunic_web::app(), &api);
    let before = trouble(&server, &demo, demo.principal(role)).await;
    let today = "2026-08-12T08:00:00Z";
    let mistake = json!({ "status": "ENTERED_IN_ERROR", "startedAt": today });
    add_somebody(&demo, "OR-909091", &mistake).await;
    let long_ago = json!({ "status": "COMPLETED", "startedAt": "2025-08-12T08:00:00Z" });
    add_somebody(&demo, "OR-909092", &long_ago).await;
    assert_eq!(trouble(&server, &demo, demo.principal(role)).await, before);
    let mut visitor = server.signed_in_with(&demo, demo.principal(role));
    visitor.open(without).await;
    visitor.sees("closed to you");
}

#[tokio::test]
async fn an_administrator_keeps_every_screen_whomever_nobody_looks_after() {
    keeps_every_screen("admin", "/reports").await;
}

#[tokio::test]
async fn a_clinician_keeps_every_screen_whomever_nobody_looks_after() {
    keeps_every_screen("clinician", "/orders").await;
}

#[tokio::test]
async fn a_front_desk_keeps_every_screen_whomever_nobody_looks_after() {
    keeps_every_screen("front-desk", "/billing/payments").await;
}

#[tokio::test]
async fn a_biller_keeps_every_screen_whomever_nobody_looks_after() {
    keeps_every_screen("biller", "/billing/claims").await;
}
