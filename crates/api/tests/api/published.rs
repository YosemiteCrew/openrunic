//! What is published about the API is all of it.

use std::collections::BTreeSet;

use openrunic_api::testing;
use openrunic_api_core::Permission;
use serde_json::Value;
use uuid::Uuid;

use crate::support::{OKAFOR, everything};

/// What is not in the document, because a standard describes it already.
const DESCRIBED_ELSEWHERE: [&str; 2] = ["/fhir", "/cds-services"];

#[tokio::test]
async fn every_route_is_published_with_what_it_asks_for() {
    let api = testing::start().await.unwrap();
    let document: Value = api.stranger().get("/openapi.json").await.json().unwrap();
    assert_eq!(document["info"]["version"], env!("CARGO_PKG_VERSION"));
    let mut count = 0;
    for route in testing::routes().await.unwrap() {
        if DESCRIBED_ELSEWHERE
            .iter()
            .any(|root| route.path().starts_with(root))
        {
            continue;
        }
        let method = route.method().as_str().to_lowercase();
        let operation = &document["paths"][route.path()][method];
        let name = format!("{} {}", route.method(), route.path());
        let summary = operation["summary"].as_str().unwrap_or_default();
        assert!(!summary.is_empty(), "{name} has no summary");
        assert!(operation["responses"]["401"].is_object(), "{name}");
        let needs_none = route.permissions().is_none_or(<[Permission]>::is_empty);
        assert_eq!(
            operation["x-openrunic-permission"].is_null(),
            needs_none,
            "{name}"
        );
        assert_eq!(
            operation["responses"]["403"].is_null(),
            needs_none,
            "{name}"
        );
        count += 1;
    }
    let published = document["paths"].as_object().unwrap().values();
    let published: usize = published
        .map(|methods| methods.as_object().unwrap().len())
        .sum();
    assert_eq!(count, published);
}

/// What the product is about, as whoever reads the document finds it.
const SUBJECTS: [&str; 34] = [
    "admin",
    "allergies",
    "appointments",
    "audit",
    "charges",
    "claims",
    "coverage",
    "documents",
    "encounters",
    "facilities",
    "forms",
    "imaging",
    "immunisations",
    "inventory",
    "medications",
    "messages",
    "notes",
    "observations",
    "orders",
    "patient portal",
    "patients",
    "payments",
    "platform",
    "problems",
    "quality",
    "referrals",
    "remittances",
    "results",
    "roles",
    "statements",
    "tasks",
    "telehealth",
    "terminology",
    "users",
];

#[tokio::test]
async fn the_document_covers_every_subject_of_the_product() {
    let api = testing::start().await.unwrap();
    let document: Value = api.stranger().get("/openapi.json").await.json().unwrap();
    let there = document["tags"].as_array().unwrap().iter();
    let there: BTreeSet<_> = there.map(|tag| tag["name"].as_str().unwrap()).collect();
    assert_eq!(there, BTreeSet::from(SUBJECTS));
}

/// Whoever reads how many there can be on a page asks for as many.
#[tokio::test]
async fn a_page_can_be_as_long_as_it_is_published_to_be_and_no_longer() {
    let api = testing::start().await.unwrap();
    let person = api.signed_in(everything(&api, api.practice, OKAFOR).await);
    let document: Value = person.get("/openapi.json").await.json().unwrap();
    let mut lists = 0;
    for (path, methods) in document["paths"].as_object().unwrap() {
        let parameters = methods["get"]["parameters"].as_array();
        let size = parameters
            .into_iter()
            .flatten()
            .find(|parameter| parameter["name"] == "pageSize");
        let Some(size) = size else { continue };
        let longest = size["schema"]["maximum"].as_u64().unwrap();
        // Whether there is such a row is looked up after the question has been read.
        let path = path.replace("{id}", &Uuid::now_v7().to_string());
        for (size, too_long) in [(longest, false), (longest + 1, true)] {
            let answer = person.get(&format!("{path}?pageSize={size}")).await;
            // A list that is always about somebody asks for the patient, and that is no complaint about the page.
            let refused = answer.status == 400 && answer.text().contains("pageSize");
            assert_eq!(refused, too_long, "{path}, {size}: {}", answer.text());
        }
        lists += 1;
    }
    assert!(lists > 40, "{lists}");

    let statement: Value = person.get("/fhir/metadata").await.json().unwrap();
    let patients = &statement["rest"][0]["resource"][0];
    let parameters = patients["searchParam"].as_array().unwrap();
    let count = parameters
        .iter()
        .find(|parameter| parameter["name"] == "_count");
    let says = count.unwrap()["documentation"].as_str().unwrap();
    let longest = says.rsplit(' ').next().unwrap().trim_end_matches('.');
    let longest: u32 = longest.parse().unwrap();
    for (size, status) in [(longest, 200), (longest + 1, 400)] {
        let answer = person.get(&format!("/fhir/Patient?_count={size}")).await;
        assert_eq!(answer.status, status, "{says}");
    }
}
