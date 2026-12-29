//! Another program registers a patient.

use openrunic_api_core::{
    Principal,
    axum::{
        body::Body,
        http::{Request, header::HOST},
    },
    testing::Answered,
};
use openrunic_database::tables::registration::{AdministrativeGender, Patient};
use serde_json::{Value, json};

use crate::support::{complaints, demo, trail_since, turned_away};

const LIST: &str = "/fhir/Patient";

/// The least that has to be said about somebody.
fn somebody(number: &str) -> Value {
    json!({
        "resourceType": "Patient",
        "identifier": [{ "system": "https://openrunic.org/fhir/sid/mrn", "value": number }],
        "name": [{ "family": "Newcomer", "given": ["Exampla"] }],
        "birthDate": "1994-03-02",
    })
}

fn with(number: &str, changes: Value) -> Value {
    let mut patient = somebody(number);
    let fields = patient.as_object_mut().unwrap();
    fields.extend(changes.as_object().unwrap().clone());
    patient
}

#[tokio::test]
async fn somebody_is_registered_and_has_an_address() {
    let demo = demo().await;
    let before = demo.trail().await.unwrap().len();
    let sent = with(
        "DEMO-1",
        json!({
            "gender": "female",
            "telecom": [{ "system": "email", "value": "exampla@example.org" }],
            "address": [{ "line": ["1 Example Street"], "city": "Testville" }],
        }),
    );
    let request = Request::post(LIST).header(HOST, "fhir.example.org");
    let request = request.header("content-type", "application/fhir+json");
    let request = request.body(Body::from(sent.to_string())).unwrap();
    let person = demo.signed_in_as("front-desk");
    let answer = person.send(request).await;
    assert_eq!(answer.status, 201, "{}", answer.text());
    assert_eq!(answer.header("content-type"), "application/fhir+json");
    let registered: Value = answer.json().unwrap();
    let id = registered["id"].as_str().unwrap();
    let expected = format!("http://fhir.example.org/fhir/Patient/{id}");
    assert_eq!(answer.header("location"), expected);
    assert_eq!(registered["name"][0]["family"], "Newcomer");

    let id = demo.id_of::<Patient>("mrn", "DEMO-1").await.unwrap();
    assert_eq!(registered["id"], id.to_string());
    let row = openrunic_database::Filter::default().is("id", id);
    let row: Patient = demo.rows(&row).await.unwrap().remove(0);
    assert_eq!(
        (row.given_name.as_str(), row.family_name.as_str()),
        ("Exampla", "Newcomer")
    );
    assert_eq!(row.birth_date.to_string(), "1994-03-02");
    assert_eq!(row.sex_at_birth, AdministrativeGender::Female);
    assert_eq!(row.email.as_deref(), Some("exampla@example.org"));
    assert_eq!(row.city.as_deref(), Some("Testville"));

    let written = trail_since(&demo, before).await;
    let [entry] = written.as_slice() else {
        panic!("{written:#?}")
    };
    assert_eq!(entry.action, "patient.created");
    assert_eq!(entry.target_id.as_deref(), Some(id.to_string().as_str()));
    assert_eq!(entry.actor_id, person.user.to_string());
}

#[tokio::test]
async fn nobody_is_registered_twice_with_one_number() {
    let demo = demo().await;
    let person = demo.signed_in_as("front-desk");
    assert_eq!(person.post(LIST, &somebody("DEMO-1")).await.status, 201);
    let answer = person.post(LIST, &somebody("DEMO-1")).await;
    assert_eq!(answer.status, 409);
    let expected = ["duplicate: A patient with MRN DEMO-1 already exists."];
    assert_eq!(complaints(&answer), expected);
}

/// Neither is there yet when the other one is looked for.
#[tokio::test]
async fn of_two_who_are_sent_at_once_with_one_number_one_is_registered() {
    let demo = demo().await;
    let person = demo.signed_in_as("front-desk");
    let sent = somebody("DEMO-1");
    let (one, other) = tokio::join!(person.post(LIST, &sent), person.post(LIST, &sent));
    let mut answers = [one.status, other.status];
    answers.sort_unstable();
    assert_eq!(answers, [201, 409]);
    let known = openrunic_database::Filter::default().is("mrn", "DEMO-1");
    assert_eq!(demo.rows::<Patient>(&known).await.unwrap().len(), 1);
}

#[tokio::test]
async fn what_is_no_patient_is_refused() {
    let demo = demo().await;
    let person = demo.signed_in_as("front-desk");
    let send = async |body: &str| {
        let request = Request::post(LIST).header("content-type", "application/json");
        let request = request.body(Body::from(body.to_owned())).unwrap();
        person.send(request).await
    };
    let refused = |answer: &Answered, status: u16, expected: &str| {
        assert_eq!(answer.status, status, "{}", answer.text());
        assert_eq!(complaints(answer), [expected]);
    };
    let no_json = "invalid: The request body is not valid JSON.";
    for body in ["", "{ not json", "\u{fffd}"] {
        refused(&send(body).await, 400, no_json);
    }
    let no_patient = "invalid: The request body must be a FHIR Patient resource.";
    for body in ["{}", "[]", "null", "1", r#"{"resourceType":"Observation"}"#] {
        refused(&send(body).await, 400, no_patient);
    }
    let mut without = somebody("DEMO-1");
    without.as_object_mut().unwrap().remove("identifier");
    let expected = "invariant at identifier: an identifier with system \
                    https://openrunic.org/fhir/sid/mrn is required";
    refused(&person.post(LIST, &without).await, 422, expected);
}

/// What another program sends has to keep to the same limits as what is typed at the desk.
/// The address of every value in this one.
fn places(value: &Value, at: &str) -> Vec<String> {
    let inside: Vec<_> = match value {
        Value::Array(values) => {
            let values = values.iter().enumerate();
            values
                .map(|(place, value)| (format!("{at}/{place}"), value))
                .collect()
        }
        Value::Object(fields) => {
            let fields = fields.iter();
            fields
                .map(|(name, value)| (format!("{at}/{name}"), value))
                .collect()
        }
        _ => Vec::new(),
    };
    let further = inside.iter().flat_map(|(at, value)| places(value, at));
    let mut all: Vec<_> = further.collect();
    all.extend(inside.iter().map(|(at, _)| at.clone()));
    all
}

/// A 500 says that this server is broken, and a program that gets one sends the patient again.
#[tokio::test]
async fn nothing_that_stands_in_a_patient_makes_this_server_fail() {
    let demo = demo().await;
    let person = demo.signed_in_as("front-desk");
    let us_core = "http://hl7.org/fhir/us/core/StructureDefinition/us-core";
    let race = json!({ "url": "ombCategory", "valueCoding": { "code": "2106-3" } });
    let whole = with(
        "",
        json!({
            "active": true,
            "gender": "female",
            "deceasedDateTime": "2026-08-10T10:00:00Z",
            "telecom": [{ "system": "phone", "value": "+15550100", "use": "mobile" }],
            "address": [{ "line": ["1 Example Street"], "city": "Testville", "country": "US" }],
            "maritalStatus": { "coding": [{ "code": "M" }] },
            "communication": [{ "language": { "coding": [{ "code": "es" }] } }],
            "extension": [
                { "url": format!("{us_core}-race"), "extension": [race] },
                { "url": format!("{us_core}-birthsex"), "valueCode": "F" },
            ],
        }),
    );
    let long = "x".repeat(5000);
    let odd = json!([
        null,
        true,
        1,
        -1.5,
        "",
        "\0",
        "x",
        long,
        "9999-12-31",
        [],
        [null],
        {}
    ]);
    for (number, place) in places(&whole, "").iter().enumerate() {
        for (turn, value) in odd.as_array().unwrap().iter().enumerate() {
            let mut sent = whole.clone();
            sent["identifier"][0]["value"] = json!(format!("DEMO-{number}-{turn}"));
            *sent.pointer_mut(place).unwrap() = value.clone();
            let answer = person.post(LIST, &sent).await;
            let is_known = [201, 400, 422].contains(&answer.status);
            assert!(is_known, "{} at {place}: {value:.80}", answer.status);
        }
    }
}

#[tokio::test]
async fn a_patient_who_cannot_be_kept_is_refused_with_every_reason() {
    let demo = demo().await;
    let person = demo.signed_in_as("front-desk");
    let reasons = async |changes: Value| {
        let answer = person.post(LIST, &with("DEMO-1", changes)).await;
        assert_eq!(answer.status, 422, "{}", answer.text());
        let complaints = complaints(&answer);
        let at = complaints.iter().map(|complaint| {
            let at = complaint.strip_prefix("invariant at ").unwrap();
            at.split_once(':').unwrap().0.to_owned()
        });
        at.collect::<Vec<_>>()
    };
    let nameless = json!({ "name": [], "birthDate": "02.03.1994" });
    assert_eq!(
        reasons(nameless).await,
        ["givenName", "familyName", "birthDate"]
    );
    let long = json!({ "name": [{ "family": "x".repeat(129), "given": ["Exampla"] }] });
    assert_eq!(reasons(long).await, ["familyName"]);
    let no_mail = json!({ "telecom": [{ "system": "email", "value": "nowhere" }] });
    assert_eq!(reasons(no_mail).await, ["email"]);
    // What is no list where FHIR has one was sent by a program that is wrong, and is not our mistake.
    for no_list in ["name", "extension", "telecom", "address"] {
        let answer = person
            .post(LIST, &with("DEMO-1", json!({ no_list: 1 })))
            .await;
        assert_eq!(answer.status, 422, "{no_list}: {}", answer.text());
    }
    let null = json!({ "name": [{ "family": "New\u{0}comer", "given": ["Exampla"] }] });
    assert_eq!(reasons(null).await, ["name.0.family"]);
    let known = openrunic_database::Filter::default().is("mrn", "DEMO-1");
    assert!(demo.rows::<Patient>(&known).await.unwrap().is_empty());
}

/// Which of the two is meant nobody here can know, so neither is written into a chart.
#[tokio::test]
async fn a_patient_who_says_two_things_at_once_is_refused() {
    let demo = demo().await;
    let person = demo.signed_in_as("front-desk");
    let system = "https://openrunic.org/fhir/sid/mrn";
    let numbers = ["DEMO-1", "DEMO-2"];
    let two = numbers.map(|number| json!({ "system": system, "value": number }));
    for (changes, expected) in [
        (
            json!({ "identifier": two }),
            "invariant at identifier: more than one record number, and a chart has one: only that \
             one may have the system https://openrunic.org/fhir/sid/mrn",
        ),
        (
            json!({ "deceasedBoolean": false, "deceasedDateTime": "2025-06-30" }),
            "invariant at deceasedBoolean: this says that the patient is alive, and there is a \
             date of death",
        ),
    ] {
        let answer = person.post(LIST, &with("DEMO-1", changes)).await;
        assert_eq!(answer.status, 422, "{}", answer.text());
        assert_eq!(complaints(&answer), [expected]);
    }
    let known = openrunic_database::Filter::default().is_one_of("mrn", numbers);
    assert!(demo.rows::<Patient>(&known).await.unwrap().is_empty());

    // Gender and sex at birth are two things, and the chart has a place for the second.
    let birth_sex = json!({
        "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-birthsex",
        "valueCode": "M",
    });
    let both = json!({ "gender": "female", "extension": [birth_sex] });
    let answer = person.post(LIST, &with("DEMO-1", both)).await;
    assert_eq!(answer.status, 201, "{}", answer.text());
    let row = demo.rows::<Patient>(&known).await.unwrap().remove(0);
    assert_eq!(row.sex_at_birth, AdministrativeGender::Male);
}

#[tokio::test]
async fn a_program_registers_nobody_unless_it_was_given_that() {
    let demo = demo().await;
    let with_scopes = |scopes: &[&str]| {
        demo.signed_in(Principal {
            scopes: scopes.iter().map(|&scope| scope.to_owned()).collect(),
            ..demo.principal("front-desk")
        })
    };
    for scopes in [
        &["user/*.read"][..],
        &["user/Observation.write"],
        &["user/Patient.rs"],
        &["user/Patient.c?active=true"],
        &[],
    ] {
        let before = demo.trail().await.unwrap().len();
        let answer = with_scopes(scopes).post(LIST, &somebody("DEMO-1")).await;
        assert_eq!(answer.status, 403, "{scopes:?}");
        let expected = "forbidden: This token holds no scope permitting create on Patient.";
        assert_eq!(complaints(&answer), [expected]);
        let why = json!({ "reason": "scope", "type": "Patient", "interaction": "create" });
        assert_eq!(turned_away(&demo, before).await, [(LIST.to_owned(), why)]);
    }
    let answer = with_scopes(&["user/Patient.c"])
        .post(LIST, &somebody("DEMO-1"))
        .await;
    assert_eq!(answer.status, 201, "{}", answer.text());
    // A patient cannot register anybody, whatever the token lets a program do.
    let portal = demo.signed_in(Principal {
        scopes: vec!["patient/*.write".to_owned()],
        ..demo.principal("patient-portal")
    });
    let answer = portal.post(LIST, &somebody("DEMO-2")).await;
    assert_eq!(answer.status, 403);
}
