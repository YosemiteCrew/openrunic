//! The list of forms.

use openrunic_api_portal::path::FORMS;
use openrunic_app_core::testing::{Role, Visitor};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{portal, stand_in, with_forms};

const THYROID: u128 = 1;
const CONTACT: u128 = 2;

/// One form that somebody has begun, and one that they have not.
fn forms() -> Value {
    json!([
        {
            "id": Uuid::from_u128(THYROID),
            "title": "Before your thyroid review",
            "purpose": "Your answers go to Dr. Okafor before the appointment on 3 September.",
            "dueOn": "2026-09-01",
            "status": "in-progress",
            "questions": [],
            "answers": {},
            "editable": true,
        },
        {
            "id": Uuid::from_u128(CONTACT),
            "title": "Contact details check",
            "purpose": "A yearly check that the practice can reach you.",
            "dueOn": null,
            "status": "not-started",
            "questions": [],
            "answers": {},
            "editable": true,
        },
    ])
}

/// The card of one form.
fn card<'a>(patient: &'a Visitor, title: &'a str) -> openrunic_app_core::testing::Element<'a> {
    patient.find(Role::Region.named(title))
}

#[tokio::test]
async fn every_form_says_what_it_is_for_and_when_it_is_needed() {
    let patient = with_forms(&forms()).await;
    card(&patient, "Before your thyroid review").says(
        "Needed by September 1, 2026 Before your thyroid review Your answers go to Dr. Okafor before the \
         appointment on 3 September. Saved, not sent Continue the form",
    );
    card(&patient, "Contact details check").says(
        "No due date recorded Contact details check A yearly check that the practice can reach you. \
         Not started Open the form",
    );
    let address = format!("/forms/{}", Uuid::from_u128(THYROID));
    let way = patient.find("Continue the form");
    assert_eq!(way.attribute("href"), Some(address.as_str()));
}

#[tokio::test]
async fn a_form_that_cannot_be_gone_on_with_leads_nowhere() {
    let mut read_only = forms();
    for form in read_only.as_array_mut().unwrap() {
        form["dueOn"] = Value::Null;
        form["editable"] = json!(false);
    }
    let patient = with_forms(&read_only).await;
    card(&patient, "Before your thyroid review").says("No due date recorded");
    patient.finds_no("Continue the form");
    patient.finds_no("Open the form");
}

#[tokio::test]
async fn the_days_and_the_words_are_in_the_language_of_the_patient() {
    let mut patient = with_forms(&forms()).await;
    patient.reads("es");
    patient.reload().await;
    patient.sees("Se necesita para el 1 de septiembre de 2026");
    patient.sees("No consta una fecha límite");
    patient.find("Continuar el formulario");
    patient.find("Abrir el formulario");
}

#[tokio::test]
async fn somebody_without_a_form_reads_that_there_is_none() {
    let patient = with_forms(&json!([])).await;
    patient.find(Role::Heading.named("You have no forms to fill in."));
    assert!(patient.all(Role::Region).is_empty());
}

#[tokio::test]
async fn forms_that_did_not_come_do_not_look_like_none() {
    let (api, mut patient) = stand_in().await;
    api.is_silent("GET", FORMS);
    patient.open("/forms").await;
    assert_eq!(patient.status(), 503);
    patient.does_not_see("You have no forms");

    api.answers("GET", FORMS, &forms());
    patient.reload().await;
    card(&patient, "Before your thyroid review");
}

#[tokio::test]
async fn only_what_somebody_can_go_on_with_is_offered_to_testina() {
    let portal = portal().await;
    let patient = portal.at("/forms").await;
    card(&patient, "Before your thyroid review").says("Saved, not sent Continue the form");
    let sent = card(&patient, "Visit intake");
    sent.says("Sent");
    assert!(sent.all(Role::Link).is_empty());
    assert_eq!(patient.all(Role::Region).len(), 2);
}
