//! What this server says when it does not do what a program wants.

use std::collections::BTreeMap;

use openrunic_api_core::{
    Method, Principal,
    axum::{body::Body, http::Request},
};
use openrunic_api_fhir::{RESOURCES, path, routes};
use serde_json::json;
use uuid::Uuid;

use crate::support::{complaints, demo, get, somebody_with_every_role};

#[tokio::test]
async fn an_error_is_an_outcome_with_the_number_of_the_request() {
    let demo = demo().await;
    let answer = demo.stranger().get("/fhir/Patient").await;
    assert_eq!(answer.status, 401);
    let expected = ["login: A bearer token is required."];
    assert_eq!(complaints(&answer), expected);
    assert!(answer.header("www-authenticate").starts_with("Bearer"));

    let nobody = Principal {
        roles: vec!["nobody".to_owned()],
        ..demo.principal("clinician")
    };
    let answer = demo.signed_in(nobody).get("/fhir/Patient").await;
    assert_eq!(answer.status, 403);
    let expected = ["forbidden: This role does not hold the patient.read permission."];
    assert_eq!(complaints(&answer), expected);
}

/// Whoever may see one of these on a screen and not another must not find the other one here. That something is
/// needed is looked at elsewhere, and here whether it is the right thing.
#[test]
fn a_route_needs_what_it_is_about() {
    let kinds = [
        (
            "patient.read",
            &["Patient", "RelatedPerson", "CareTeam"][..],
        ),
        ("user.read", &["Practitioner"]),
        ("role.read", &["PractitionerRole"]),
        ("facility.read", &["Organization", "Location"]),
        ("coverage.read", &["Coverage"]),
        ("appointment.read", &["Appointment"]),
        (
            "encounter.read",
            &[
                "Encounter",
                "Condition",
                "Procedure",
                "CarePlan",
                "Goal",
                "Device",
                "MedicationRequest",
                "MedicationStatement",
                "MedicationDispense",
                "AllergyIntolerance",
                "Immunization",
                "Observation",
            ],
        ),
        ("form.read", &["Questionnaire", "QuestionnaireResponse"]),
        ("order.read", &["ServiceRequest", "Specimen"]),
        ("result.read", &["DiagnosticReport", "ImagingStudy"]),
        ("document.read", &["DocumentReference"]),
        ("task.read", &["Task"]),
        ("audit.read", &["Provenance"]),
        ("claim.read", &["Claim"]),
    ];
    let of_a_kind = kinds.iter().flat_map(|(permission, kinds)| {
        let lists = kinds.iter().map(|kind| format!("GET /fhir/{kind}"));
        let one = kinds.iter().map(|kind| format!("GET /fhir/{kind}/{{id}}"));
        lists
            .chain(one)
            .map(move |route| (route, json!([permission])))
    });
    let others = [
        ("POST /fhir/Patient", json!(["patient.write"])),
        ("GET /fhir/$export", json!(["facility.all"])),
        ("GET /fhir/Patient/$export", json!(["facility.all"])),
        ("GET /fhir/$export-status/{id}", json!(["facility.all"])),
        ("DELETE /fhir/$export-status/{id}", json!(["facility.all"])),
        (
            "GET /fhir/$export-file/{id}/{kind}",
            json!(["facility.all"]),
        ),
        // A program reads these two before anybody has signed in.
        ("GET /fhir/metadata", json!(null)),
        ("GET /fhir/.well-known/smart-configuration", json!(null)),
    ];
    let others = others.map(|(route, needed)| (route.to_owned(), needed));
    let expected: BTreeMap<_, _> = of_a_kind.chain(others).collect();
    let served = routes().into_iter().map(|route| {
        let needed = json!(route.permissions());
        (format!("{} {}", route.method(), route.path()), needed)
    });
    // For the rest it is enough to have signed in, and `what_is_not_served_is_refused_with_where_to_look` shows
    // that there is nothing behind it.
    let (nothing_there, served): (BTreeMap<_, _>, _) =
        served.partition(|(_, needed)| *needed == json!([]));
    assert_eq!(served, expected);
    assert!(nothing_there.contains_key("GET /fhir/{*rest}"));
}

#[tokio::test]
async fn a_search_that_cannot_be_read_is_refused_with_all_of_its_reasons() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let unknown = |name: &str| format!("not-supported at {name}: not a supported search parameter");
    let twice = |name: &str| format!("not-supported at {name}: sent more than once");
    let empty = |name: &str| format!("invalid at {name}: present but empty");
    let count = || "invalid at _count: expected an integer in [1, 100]".to_owned();
    let offset = || "invalid at _offset: expected an integer in [0, 9007199254740991]".to_owned();
    let ragged = || "invalid at _offset: expected a page-aligned offset".to_owned();
    let null = |name: &str| {
        format!("invalid at {name}: Invalid string: must not contain a null character")
    };
    for (query, expected) in [
        ("telecom=555", vec![unknown("telecom")]),
        (
            "active=true&famliy=Lee",
            vec![unknown("active"), unknown("famliy")],
        ),
        ("Family=Lee", vec![unknown("Family")]),
        ("family:exact=Lee", vec![unknown("family:exact")]),
        (
            "_include=Patient:link&_sort=name",
            vec![unknown("_include"), unknown("_sort")],
        ),
        (
            "general-practitioner.name=x",
            vec![unknown("general-practitioner.name")],
        ),
        // Nothing else is looked at before every word is known, and each is named once.
        ("x=1&x=2&family=&given=1&given=2", vec![unknown("x")]),
        ("family=Lee&family=Lee&given=", vec![twice("family")]),
        ("_count=1&_count=1", vec![twice("_count")]),
        (
            "family=&given=&_count=",
            vec![empty("family"), empty("given"), empty("_count")],
        ),
        ("family", vec![empty("family")]),
        ("family=%00", vec![null("family")]),
        ("_id=%00&_count=0", vec![null("_id")]),
        ("_count=0", vec![count()]),
        ("_count=101", vec![count()]),
        ("_count=-1", vec![count()]),
        ("_count=1.0", vec![count()]),
        ("_count=%2B1", vec![count()]),
        ("_count=%201", vec![count()]),
        ("_count=1e1", vec![count()]),
        ("_count=99999999999999999999", vec![count()]),
        ("_count=x&_offset=x&gender=f", vec![count()]),
        ("_offset=-1", vec![offset()]),
        ("_offset=9007199254740992", vec![offset()]),
        ("_offset=99999999999999999999", vec![offset()]),
        ("_offset=5", vec![ragged()]),
        ("_count=10&_offset=5", vec![ragged()]),
        (
            "birthdate=01-01-1980",
            vec!["invalid at birthdate: expected YYYY-MM-DD".to_owned()],
        ),
        (
            "gender=f",
            vec!["invalid at gender: not an administrative gender".to_owned()],
        ),
    ] {
        let answer = person.get(&format!("/fhir/Patient?{query}")).await;
        assert_eq!(answer.status, 400, "{query}: {}", answer.text());
        assert_eq!(complaints(&answer), expected, "{query}");
    }
    // A word without a name is none that anybody knows, and has no name to be told by.
    let answer = person.get("/fhir/Patient?=1").await;
    let expected = ["not-supported: not a supported search parameter"];
    assert_eq!(complaints(&answer), expected);
}

/// The first of two would be looked at and the second not, or the other way round. Neither is what was
/// asked for.
/// What a column has no room for, what is no text, and what means something to the database or to an address.
const ODD: [&str; 14] = [
    "%00",
    "%FF",
    "%F0%9F%98%80",
    "%27",
    "%25",
    "%5C",
    "%7C",
    "Patient/",
    "-1",
    "99999999999999999999",
    "0001-01-01",
    "lt0001-01-01T00:00:00Z",
    "gt9999-12-31T23:59:59.999Z",
    "2026-08-10T10:00:60Z",
];

/// A 500 says that this server is broken, and a program that gets one asks again.
#[tokio::test]
async fn nothing_that_is_searched_for_makes_this_server_fail() {
    let demo = demo().await;
    let person = demo.signed_in(somebody_with_every_role(&demo));
    for served in RESOURCES {
        let list = path::resources(served.kind);
        let names = served.parameters.iter().map(|parameter| parameter.name);
        for name in names.chain(["_count", "_offset"]) {
            for value in ODD {
                let address = format!("{list}?{name}={value}");
                let status = person.get(&address).await.status;
                assert!([200, 400].contains(&status), "{status}: {address}");
            }
        }
        // As far as a page can be from the first one.
        let last = format!("{list}?_count=100&_offset=9007199254740900");
        assert_eq!(get(&person, &last).await["entry"], json!(null), "{last}");
    }
}

#[tokio::test]
async fn a_parameter_that_is_sent_twice_is_refused_in_either_order() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let known = Uuid::now_v7();
    for query in [
        format!("_id={known}&_id=not-an-identifier"),
        format!("_id=not-an-identifier&_id={known}"),
    ] {
        let answer = person.get(&format!("/fhir/Patient?{query}")).await;
        assert_eq!(answer.status, 400);
        assert_eq!(
            complaints(&answer),
            ["not-supported at _id: sent more than once"]
        );
    }
}

#[tokio::test]
async fn an_identifier_that_is_none_is_refused() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let known = Uuid::now_v7();
    for (address, expected) in [
        ("Patient/12".to_owned(), "id: Invalid UUID"),
        ("Patient?_id=12".to_owned(), "_id: expected a UUID"),
        // Only a reference has the kind before it.
        (
            format!("Patient?_id=Patient/{known}"),
            "_id: expected a UUID",
        ),
        (
            format!("Patient?_id={}", known.simple()),
            "_id: expected a UUID",
        ),
        (
            "Observation?patient=12".to_owned(),
            "patient: expected a UUID",
        ),
        (
            "Observation?patient=Patient/12".to_owned(),
            "patient: expected a UUID",
        ),
        (
            "Observation?patient=Patient/".to_owned(),
            "patient: expected a UUID",
        ),
        (
            format!("Observation?patient=Practitioner/{known}"),
            "patient: expected Patient/{id} or a bare id",
        ),
        (
            format!("Observation?patient=http://example.org/fhir/Patient/{known}"),
            "patient: expected Patient/{id} or a bare id",
        ),
    ] {
        let answer = person.get(&format!("/fhir/{address}")).await;
        assert_eq!(answer.status, 400, "{address}");
        assert_eq!(
            complaints(&answer),
            [format!("invalid at {expected}")],
            "{address}"
        );
    }
}

/// A program that reads about FHIR and not about this server asks for what is not here. It has to learn that
/// it is not here, and not that there is no such patient.
#[tokio::test]
async fn what_is_not_served_is_refused_with_where_to_look() {
    let demo = demo().await;
    let person = demo.signed_in_as("clinician");
    let id = Uuid::now_v7();
    for (method, address) in [
        (Method::GET, "/fhir".to_owned()),
        (Method::GET, "/fhir/".to_owned()),
        (Method::GET, "/fhir/Medication".to_owned()),
        (Method::GET, format!("/fhir/Medication/{id}")),
        (Method::GET, "/fhir/patient".to_owned()),
        (Method::GET, "/fhir/Patient/".to_owned()),
        (Method::GET, format!("/fhir/Patient/{id}/_history")),
        (Method::GET, format!("/fhir/Patient/{id}/$everything")),
        (Method::GET, "/fhir/a%20b".to_owned()),
        (Method::POST, "/fhir".to_owned()),
        (Method::POST, "/fhir/Observation".to_owned()),
        (Method::POST, "/fhir/Patient/_search".to_owned()),
        (Method::POST, "/fhir/metadata".to_owned()),
        (Method::PUT, format!("/fhir/Patient/{id}")),
        (Method::PATCH, format!("/fhir/Patient/{id}")),
        (Method::DELETE, format!("/fhir/Patient/{id}")),
        (Method::DELETE, "/fhir/Patient".to_owned()),
        (Method::OPTIONS, "/fhir/Patient".to_owned()),
    ] {
        let request = || {
            let request = Request::builder().method(&method);
            let request = request.uri(format!("{address}?with=a-query"));
            request.body(Body::empty()).unwrap()
        };
        let answer = person.send(request()).await;
        assert_eq!(answer.status, 404, "{method} {address}: {}", answer.text());
        let expected = format!(
            "not-found: This server does not serve {address}. See /fhir/metadata for what it does serve."
        );
        assert_eq!(complaints(&answer), [expected]);
        // Whoever has not signed in is not told what there is.
        let answer = demo.stranger().send(request()).await;
        assert_eq!(answer.status, 401, "{method} {address}");
    }
    let elsewhere = person.get("/fhirs/Patient").await;
    assert_eq!(elsewhere.status, 404);
    assert_eq!(elsewhere.header("content-type"), "application/problem+json");
}
