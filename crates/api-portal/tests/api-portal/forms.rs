//! The forms of a patient.

use std::collections::BTreeMap;

use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    forms::{FormAnswer, FormProgress},
    path, routes,
};
use openrunic_database::tables::forms::{FormDefinition, FormSubmission};
use serde_json::json;

use crate::support::{add, form, patient};

#[tokio::test]
async fn a_form_is_shown_with_the_answers_that_need_no_explanation() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let values = json!({
        "consent": true,
        "smoker": false,
        "note": "Synthetic answer",
        "pain": 7,
        "since": null,
        "where": ["back", "knee"],
        "address": { "city": "Testville" },
    });
    let begun = form(&demo, id, values).await;
    let forms: Vec<FormAnswer> = own.get(path::FORMS).await.json().unwrap();
    let answers = [
        ("consent", "Yes"),
        ("note", "Synthetic answer"),
        ("smoker", "No"),
    ];
    let answers = answers.map(|(key, words)| (key.to_owned(), words.to_owned()));
    assert_eq!(
        forms,
        [FormAnswer {
            id: begun.id,
            title: "Patient intake".to_owned(),
            purpose: "Information for your care team.".to_owned(),
            due_on: None,
            status: FormProgress::InProgress,
            questions: Vec::new(),
            answers: BTreeMap::from(answers),
            editable: false,
        }]
    );
}

#[tokio::test]
async fn the_latest_form_comes_first_and_a_mistake_is_not_shown() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let row = json!({ "key": "consent", "version": 1, "title": "Consent" });
    let consent: FormDefinition = demo.insert(&row).await.unwrap();
    let mut expected = Vec::new();
    let states = [
        "COMPLETED",
        "SIGNED",
        "AMENDED",
        "IN_PROGRESS",
        "ENTERED_IN_ERROR",
    ];
    for (day, status) in (1..).zip(states) {
        let row = json!({
            "formDefinitionId": consent.id,
            "status": status,
            "values": {},
            "effectiveAt": format!("2026-01-0{day}T00:00:00Z"),
        });
        let sent: FormSubmission = add(&demo, id, row).await;
        let progress = match status {
            "ENTERED_IN_ERROR" => continue,
            "IN_PROGRESS" => FormProgress::InProgress,
            _ => FormProgress::Submitted,
        };
        // Nobody has written what it is for.
        expected.insert(0, (sent.id, String::new(), progress));
    }
    let forms: Vec<FormAnswer> = own.get(path::FORMS).await.json().unwrap();
    let found = forms.into_iter();
    let found: Vec<_> = found
        .map(|form| (form.id, form.purpose, form.status))
        .collect();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_patient_can_go_on_with_what_the_portal_can_ask() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let sleep = json!({
        "key": "sleep",
        "type": "singleSelect",
        "label": "How do you sleep?",
        "options": [{ "value": "well", "label": "Well" }],
    });
    let everything = json!([
        { "key": "about", "type": "sectionHeader", "label": "About you" },
        { "key": "why", "type": "staticText", "label": "Why", "text": "It helps us to prepare." },
        { "key": "called", "type": "shortText", "label": "What should we call you?" },
        { "key": "worry", "type": "longText", "label": "What worries you?" },
        { "key": "smoker", "type": "boolean", "label": "Do you smoke?" },
        sleep,
    ]);
    let with_a_number = json!([sleep, { "key": "pain", "type": "number", "label": "Pain" }]);
    let without_a_question = json!([{ "key": "about", "type": "sectionHeader", "label": "You" }]);
    let cases = [
        ("PORTAL", "IN_PROGRESS", &everything, true),
        ("PORTAL", "COMPLETED", &everything, false),
        ("PATIENT", "IN_PROGRESS", &everything, false),
        ("ENCOUNTER", "IN_PROGRESS", &everything, false),
        ("PORTAL", "IN_PROGRESS", &with_a_number, false),
        ("PORTAL", "IN_PROGRESS", &without_a_question, false),
        ("PORTAL", "IN_PROGRESS", &json!("not a list"), false),
    ];
    for (bind_to, status, fields, expected) in cases {
        let row = json!({
            "key": uuid::Uuid::new_v4().simple(),
            "version": 1,
            "title": "Before your visit",
            "bindTo": bind_to,
            "definition": { "fields": fields },
        });
        let form: FormDefinition = demo.insert(&row).await.unwrap();
        let row = json!({ "formDefinitionId": form.id, "status": status, "values": {} });
        let begun: FormSubmission = add(&demo, id, row).await;
        let forms: Vec<FormAnswer> = own.get(path::FORMS).await.json().unwrap();
        let found = forms.iter().find(|form| form.id == begun.id).unwrap();
        assert_eq!(found.editable, expected, "{bind_to} {status} {fields}");
    }
}
