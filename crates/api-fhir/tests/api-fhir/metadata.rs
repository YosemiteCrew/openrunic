//! The capability statement: whatever stands in it is served, and whatever is served stands in it.

use openrunic_api_core::openapi;
use openrunic_api_fhir::{
    RESOURCES,
    parameter::{Kind, Parameter, System},
    path, routes,
};
use openrunic_database::tables::financial::ClaimStatus;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, demo, get, somebody_with_every_role};

/// The kind of a parameter tells a program what it may send for it.
#[test]
fn a_parameter_is_of_the_kind_that_it_takes() {
    const SAYS: &str = "What it looks at.";
    const NUMBER: &[(&str, System)] = &[("number", System::In("system"))];
    let parameters = [
        (Kind::Token, Parameter::id()),
        (Kind::Token, Parameter::token("identifier", SAYS, NUMBER)),
        (Kind::Token, Parameter::status::<ClaimStatus>(SAYS)),
        (Kind::Reference, Parameter::patient()),
        (Kind::Date, Parameter::date("date", SAYS, "day")),
        (Kind::Date, Parameter::date_or("date", SAYS, "day", "other")),
        (Kind::Date, Parameter::day("birthdate", SAYS, "day")),
        (Kind::String, Parameter::starts_with("family", SAYS, "text")),
        (Kind::String, Parameter::contains("name", SAYS, &["text"])),
        (
            Kind::Reference,
            Parameter::by("agent", Kind::Reference, SAYS, |all, _| Ok(all)),
        ),
    ];
    for (kind, parameter) in parameters {
        assert_eq!(parameter.kind, kind, "{}", parameter.name);
    }
}

/// A program reads it before it has anybody's token.
#[tokio::test]
async fn the_statement_says_what_this_server_is_to_anybody() {
    let demo = demo().await;
    let mut statement = get(&demo.stranger(), path::METADATA).await;
    let date = statement["date"].take();
    let age = openrunic_schema::Instant::now().duration_since(
        *date
            .as_str()
            .unwrap()
            .parse::<openrunic_schema::Instant>()
            .unwrap(),
    );
    assert!((0..60).contains(&age.as_secs()), "{date}");
    let rest = statement["rest"].take();
    let expected = json!({
        "resourceType": "CapabilityStatement",
        "status": "active",
        "date": null,
        "kind": "instance",
        "software": { "name": "openrunic", "version": env!("CARGO_PKG_VERSION") },
        "implementation": { "description": "openrunic EMR FHIR R4 endpoint" },
        "fhirVersion": "4.0.1",
        "format": ["application/fhir+json"],
        "rest": null,
    });
    assert_eq!(statement, expected);
    let [rest] = rest.as_array().unwrap().as_slice() else {
        panic!("{rest:#?}")
    };
    assert_eq!(rest["mode"], "server");
    let about = rest["documentation"].as_str().unwrap();
    for what in ["SMART on FHIR", "separated by commas"] {
        assert!(about.contains(what), "{what}: {about}");
    }
    let expected = json!({ "service": [{ "text": "SMART on FHIR (bearer)" }] });
    assert_eq!(rest["security"], expected);
}

#[tokio::test]
async fn the_statement_lists_what_is_served_in_its_order() {
    let demo = demo().await;
    let statement = get(&demo.stranger(), path::METADATA).await;
    let resources = statement["rest"][0]["resource"].as_array().unwrap();
    assert_eq!(resources.len(), RESOURCES.len());
    for (said, served) in resources.iter().zip(RESOURCES) {
        assert_eq!(said["type"], served.kind);
        let profile = served.profile.map(|profile| {
            json!([format!(
                "http://hl7.org/fhir/us/core/StructureDefinition/{profile}"
            )])
        });
        assert_eq!(said.get("supportedProfile"), profile.as_ref());
        assert_eq!(said["documentation"].as_str(), served.documentation);
        let parameters = said["searchParam"].as_array().unwrap();
        let named = |name: &str| parameters.iter().find(|said| said["name"] == name).unwrap();
        assert_eq!(parameters.len(), served.parameters.len() + 2);
        for parameter in served.parameters {
            let expected = json!({
                "name": parameter.name,
                "type": parameter.kind,
                "documentation": parameter.says,
            });
            assert_eq!(*named(parameter.name), expected);
        }
        assert_eq!(named("_count")["type"], "number");
        assert_eq!(named("_offset")["type"], "number");
        // Without any there is no list at all, because FHIR has no empty ones.
        assert_ne!(said.get("operation"), Some(&json!([])));
    }
    let patient = &resources[0];
    let expected = json!([{ "code": "read" }, { "code": "search-type" }, { "code": "create" }]);
    assert_eq!(patient["interaction"], expected);
}

/// The statement is made from the routes, so it would follow a parameter that was taken away by mistake. What other
/// programs count on is written down here once more, the parameters US Core wants for a patient among it.
#[tokio::test]
async fn what_other_programs_count_on_can_be_searched_for() {
    const NOT_BY_PATIENT: [&str; 7] = [
        "Patient",
        "Practitioner",
        "PractitionerRole",
        "Organization",
        "Location",
        "Questionnaire",
        "Provenance",
    ];
    let demo = demo().await;
    let statement = get(&demo.stranger(), path::METADATA).await;
    let resources = statement["rest"][0]["resource"].as_array().unwrap();
    for said in resources {
        let kind = said["type"].as_str().unwrap();
        let parameters = said["searchParam"].as_array().unwrap();
        let has = |name: &str| parameters.iter().any(|said| said["name"] == name);
        assert_eq!(has("patient"), !NOT_BY_PATIENT.contains(&kind), "{kind}");
    }
    let patient = resources[0]["searchParam"].as_array().unwrap();
    for name in [
        "identifier",
        "name",
        "family",
        "given",
        "birthdate",
        "gender",
    ] {
        assert!(patient.iter().any(|said| said["name"] == name), "{name}");
    }
    assert!(
        !resources
            .iter()
            .any(|said| said["type"] == "NutritionOrder")
    );
}

/// It is asked the way a program would: with nothing but what the statement says.
#[tokio::test]
async fn whatever_the_statement_lists_is_answered() {
    let demo = demo().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    let statement = get(&person, path::METADATA).await;
    let rest = &statement["rest"][0];
    for resource in rest["resource"].as_array().unwrap() {
        let kind = resource["type"].as_str().unwrap();
        for interaction in resource["interaction"].as_array().unwrap() {
            match interaction["code"].as_str().unwrap() {
                "read" => {
                    let answer = person.get(&path::resource(kind, Uuid::now_v7())).await;
                    let expected = [format!("not-found: No such {kind}.")];
                    assert_eq!(complaints(&answer), expected);
                }
                "search-type" => {
                    let page = get(&person, &format!("{}?_count=1", path::resources(kind))).await;
                    assert_eq!(page["type"], "searchset", "{kind}");
                }
                "create" => {
                    let answer = person.post(&path::resources(kind), &json!({})).await;
                    assert_eq!(answer.status, 400, "{kind}: {}", answer.text());
                    let expected = "must be a FHIR";
                    assert!(answer.text().contains(expected), "{}", answer.text());
                }
                other => panic!("nobody has said how to try {other} on {kind}"),
            }
        }
    }
    let operations = |of: &Value| of["operation"].as_array().cloned().unwrap_or_default();
    let on_kinds = rest["resource"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|resource| {
            let kind = resource["type"].as_str().unwrap();
            let address = move |operation: Value| (path::resources(kind), operation);
            operations(resource).into_iter().map(address)
        });
    let on_all = operations(rest)
        .into_iter()
        .map(|one| (path::BASE.to_owned(), one));
    for (base, operation) in on_kinds.chain(on_all) {
        let address = format!("{base}/${}", operation["name"].as_str().unwrap());
        let answer = person.get(&address).await;
        assert!(!answer.text().contains("does not serve"), "{address}");
    }
}

#[test]
fn the_routes_can_be_described() {
    openapi::document(&routes()).unwrap();
}
