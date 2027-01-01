//! The forms of the practice and what was filled in.

use std::sync::Arc;

use openrunic_api_core::testing::Demo;
use openrunic_api_fhir::{Installation, routes};
use openrunic_database::{
    Filter,
    tables::forms::{FormDefinition, FormSubmission},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{FORMS, complaints, copy, demo, get, ids};

/// The form of the demo practice.
async fn known(demo: &Demo) -> FormDefinition {
    let intake = Filter::default().is("key", "intake-vitals");
    demo.rows(&intake).await.unwrap().remove(0)
}

/// Another form with this key.
async fn form(demo: &Demo, key: &str, changes: Value) -> FormDefinition {
    let mut row = json!({ "key": key });
    let columns = row.as_object_mut().unwrap();
    columns.extend(changes.as_object().unwrap().clone());
    copy(demo, &known(demo).await, row).await
}

/// A form that nobody can read: two questions with one key.
fn broken() -> Value {
    let question = json!({ "type": "shortText", "key": "agree", "label": "Agree", "maxLength": 4 });
    json!({ "title": "Consent", "definition": { "fields": [question, question] } })
}

/// Somebody may still be writing a form that is not published, and nobody is to fill in one that was
/// withdrawn. Whoever knows its identifier gets no more than whoever looks for it.
#[tokio::test]
async fn only_a_published_form_is_found_and_read() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let known = known(&demo).await;
    for (status, is_found) in [("PUBLISHED", true), ("DRAFT", false), ("RETIRED", false)] {
        let key = status.to_lowercase();
        let form = form(&demo, &key, json!({ "status": status })).await.id;
        let page = ids(&get(&clinician, "/fhir/Questionnaire").await);
        assert_eq!(page.contains(&form.to_string()), is_found, "{status}");
        let named = ids(&get(&clinician, &format!("/fhir/Questionnaire?name={key}")).await);
        assert_eq!(named.len(), usize::from(is_found), "{status}");
        let answer = clinician.get(&format!("/fhir/Questionnaire/{form}")).await;
        if is_found {
            assert_eq!(answer.status, 200);
        } else {
            assert_eq!(answer.status, 404, "{status}");
            assert_eq!(complaints(&answer), ["not-found: No such Questionnaire."]);
        }
        assert!(page.contains(&known.id.to_string()));
    }
}

/// A program can have the key from the address of the form and the name from the resource.
#[tokio::test]
async fn a_form_is_found_by_its_key_and_by_its_name() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let longest = format!("a{}", "1".repeat(63));
    for key in [
        "phq-9",
        "phq9",
        "gad-7-short",
        "first-visit",
        "first",
        &longest,
    ] {
        let form = form(&demo, key, json!({})).await;
        let read = get(&clinician, &format!("/fhir/Questionnaire/{}", form.id)).await;
        let name = read["name"].as_str().unwrap();
        let page = get(&clinician, &format!("/fhir/Questionnaire?name={name}")).await;
        assert!(ids(&page).contains(&form.id.to_string()), "{name}");
    }
    form(&demo, "first-visit", json!({ "version": 2 })).await;
    for (name, expected) in [
        ("phq-9", vec!["phq-9 1"]),
        ("phq9", vec!["phq9 1"]),
        // Two forms have this name.
        ("Phq9", vec!["phq-9 1", "phq9 1"]),
        ("Gad7Short", vec!["gad-7-short 1"]),
        // Every version of a form has its key, and the newest is the first.
        ("first-visit", vec!["first-visit 2", "first-visit 1"]),
        ("FirstVisit", vec!["first-visit 2", "first-visit 1"]),
        ("first", vec!["first 1"]),
        ("First", vec!["first 1"]),
        ("nothing,FirstVisit", vec!["first-visit 2", "first-visit 1"]),
        ("firstvisit", Vec::new()),
        ("FIRST", Vec::new()),
        ("first%", Vec::new()),
        ("First Visit", Vec::new()),
        (&format!("A{}", "1".repeat(64)), Vec::new()),
    ] {
        let sought: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect();
        let page = get(&clinician, &format!("/fhir/Questionnaire?name={sought}")).await;
        let key = |id: &String| {
            let entries = page["entry"].as_array().unwrap().iter();
            let resource = entries.map(|entry| &entry["resource"]);
            let form = resource.clone().find(|form| form["id"] == **id).unwrap();
            let (_, key) = form["url"].as_str().unwrap().rsplit_once('/').unwrap();
            format!("{key} {}", form["version"].as_str().unwrap())
        };
        let mut found: Vec<String> = ids(&page).iter().map(key).collect();
        if name == "Phq9" {
            // Neither is newer than the other.
            found.sort();
        }
        assert_eq!(found, expected, "{name}");
    }
}

/// A form without its questions looks like one that asks nothing, and answers without them say nothing at all.
/// One such form must not keep the others from being found either.
#[tokio::test]
async fn a_form_that_cannot_be_read_is_named_and_so_is_every_answer_to_it() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let known = known(&demo).await;
    let broken = form(&demo, "consent", broken()).await;
    let answered: FormSubmission = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let patient = answered.patient_id;
    let changes = json!({ "formDefinitionId": broken.id, "values": { "agree": "yes" } });
    let lost = copy(&demo, &answered, changes).await;
    let why = "The form consent v1 does not compile.";

    let lists = [
        ("Questionnaire", broken.id, known.id, String::new()),
        (
            "QuestionnaireResponse",
            lost.id,
            answered.id,
            format!("?patient={patient}"),
        ),
    ];
    for (kind, broken, whole, query) in lists {
        let page = get(&clinician, &format!("/fhir/{kind}{query}")).await;
        assert_eq!(page["total"], 2, "{kind}");
        assert_eq!(ids(&page), [whole.to_string()], "{kind}");
        let outcome = page["entry"].as_array().unwrap().last().unwrap();
        assert_eq!(outcome["search"]["mode"], "outcome");
        let said = outcome["resource"]["issue"][0]["diagnostics"]
            .as_str()
            .unwrap();
        let expected = format!("{kind}/{broken} is left out. {why}");
        assert!(said.starts_with(&expected), "{said}");
        // Whoever looks into it needs the form, and has no business with the patient.
        assert!(!said.contains(&patient.to_string()), "{said}");

        let answer = clinician.get(&format!("/fhir/{kind}/{broken}")).await;
        assert_eq!(answer.status, 501, "{kind}");
        assert_eq!(complaints(&answer), [format!("not-supported: {said}")]);
    }
}

#[tokio::test]
async fn answers_say_who_gave_them_and_at_which_visit() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let form = known(&demo).await;
    let answered: FormSubmission = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let changes = json!({ "completedByType": "USER", "completedByUserId": clinician.user });
    let answered = copy(&demo, &answered, changes).await;
    let read = get(
        &clinician,
        &format!("/fhir/QuestionnaireResponse/{}", answered.id),
    )
    .await;
    let visit = format!("Encounter/{}", answered.encounter_id.unwrap());
    assert_eq!(read["encounter"]["reference"], visit);
    let author = format!("Practitioner/{}", clinician.user);
    assert_eq!(read["author"]["reference"], author);
    let patient = format!("Patient/{}", answered.patient_id);
    assert_eq!(read["subject"]["reference"], patient);
    assert_eq!(
        read["questionnaire"],
        format!("{FORMS}/Questionnaire/{}|1", form.key)
    );
    let asked = answered.values.as_object().unwrap().len();
    assert_eq!(read["item"].as_array().unwrap().len(), asked);
}

/// Answers are only of use to whoever finds the form they are to, so both go by one address.
#[tokio::test]
async fn a_form_goes_by_the_address_the_installation_says_it_has() {
    let address = async |base: Option<&str>| {
        let installation = Installation {
            base: base.map(str::to_owned),
            ..Installation::default()
        };
        let equip = |server: openrunic_api_core::Server| server.with(Arc::new(installation));
        let demo = Demo::with(routes(), equip).await.unwrap();
        let clinician = demo.signed_in_as("clinician");
        let form = known(&demo).await;
        let form = get(&clinician, &format!("/fhir/Questionnaire/{}", form.id)).await;
        let answered: FormSubmission = demo.rows(&Filter::default()).await.unwrap().remove(0);
        let answered: Uuid = answered.id;
        let answered = get(
            &clinician,
            &format!("/fhir/QuestionnaireResponse/{answered}"),
        )
        .await;
        let address = form["url"].as_str().unwrap().to_owned();
        assert_eq!(answered["questionnaire"], format!("{address}|1"));
        address
    };
    let own = "https://records.example.org/fhir";
    for (base, expected) in [(Some(own), own), (None, "https://openrunic.org/fhir")] {
        let expected = format!("{expected}/Questionnaire/intake-vitals");
        assert_eq!(address(base).await, expected);
    }
}
