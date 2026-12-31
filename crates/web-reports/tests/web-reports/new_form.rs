//! Beginning a form.

use openrunic_api_forms::path::DEFINITIONS;
use openrunic_app_core::testing::Role;
use openrunic_database::tables::forms::{FormBinding, FormStatus};
use serde_json::json;

use crate::support::{practice, problem, send};

const NEW: &str = "/admin/forms/new";

#[tokio::test]
async fn a_form_begins_as_a_draft_without_fields() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", "/admin/forms").await;
    visitor.press(Role::Link.named("Build a form")).await;
    assert_eq!(visitor.address(), NEW);
    assert_eq!(visitor.focus().unwrap().name(), "Name");
    visitor.fill("Name", "Sleep diary");
    visitor.choose("Where it is filled in", "Portal intake");
    visitor.press("Create the draft").await;

    assert_eq!(visitor.address(), "/admin/forms?form=sleep-diary");
    visitor.sees("Draft created: Sleep diary");
    visitor.sees("There are no fields yet.");
    let versions = practice.versions("sleep-diary").await;
    let [draft] = versions.as_slice() else {
        panic!("there is one version of it: {versions:?}");
    };
    assert_eq!((draft.version, draft.status), (1, FormStatus::Draft));
    assert_eq!(draft.bind_to, FormBinding::Portal);
    assert_eq!(draft.title, "Sleep diary");
    assert_eq!(draft.definition, json!({ "fields": [] }));
}

#[tokio::test]
async fn it_needs_a_name_and_a_place() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", NEW).await;
    visitor.press("Create the draft").await;
    assert_eq!(visitor.status(), 422);
    let name = visitor.find(Role::TextBox.named("Name")).mistake().unwrap();
    assert!(name.contains("Give the form a name."), "{name}");
    let place = visitor.find(Role::Combobox.named("Where it is filled in"));
    let place = place.mistake().unwrap();
    assert!(place.contains("Choose where it is filled in."), "{place}");

    visitor.fill(Role::TextBox.named("Name"), "Sleep diary");
    visitor.press("Create the draft").await;
    assert_eq!(visitor.find("Name").value(), "Sleep diary");
    assert_eq!(visitor.find("Name").mistake(), None);
    assert!(
        practice.sent().is_empty(),
        "the server was not asked about it"
    );
}

#[tokio::test]
async fn two_forms_cannot_have_the_same_name() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", NEW).await;
    visitor.fill("Name", " adult INTAKE ");
    visitor.choose("Where it is filled in", "Encounter");
    visitor.press("Create the draft").await;
    assert_eq!(visitor.status(), 422);
    let name = visitor.find(Role::TextBox.named("Name")).mistake().unwrap();
    assert!(
        name.contains("There is a form with this name already."),
        "{name}"
    );
    assert_eq!(visitor.find("Where it is filled in").chosen(), "Encounter");
}

#[tokio::test]
async fn a_name_in_any_alphabet_will_do() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", NEW).await;
    visitor.fill("Name", "Дневник сна");
    visitor.choose("Where it is filled in", "Demographics");
    visitor.press("Create the draft").await;
    visitor.sees("Draft created: Дневник сна");
    let form = visitor.find(Role::Combobox.named("Form"));
    assert_eq!(form.chosen(), "Дневник сна (Demographics)");
}

#[tokio::test]
async fn whoever_closes_it_has_begun_nothing() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", NEW).await;
    visitor.fill("Name", "Sleep diary");
    visitor.press(Role::Link.named("Cancel")).await;
    assert_eq!(visitor.address(), "/admin/forms");
    assert!(practice.sent().is_empty());
}

#[tokio::test]
async fn whoever_may_only_read_forms_begins_none() {
    let practice = practice().await;
    let mut visitor = practice.at("front-desk", NEW).await;
    // Whoever comes by the address is told why, and is not asked for a name that nobody would take.
    visitor.sees("Your role can read forms and does not include changing or publishing them.");
    visitor.finds_no(Role::Dialog);
    visitor.finds_no("Create the draft");

    let sent = "title=Sleep+diary&bindTo=REFERRAL";
    let (status, page) = send(&mut visitor, NEW, sent).await;
    assert_eq!(status, 422);
    assert!(page.contains("Your role does not include access to"));
    assert!(practice.versions("sleep-diary").await.is_empty());
}

#[tokio::test]
async fn nothing_that_was_typed_is_lost_when_there_is_no_answer() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", NEW).await;
    practice.api.is_silent("POST", DEFINITIONS);
    visitor.fill("Name", "Sleep diary");
    visitor.choose("Where it is filled in", "Referral");
    visitor.press("Create the draft").await;
    visitor.sees("It is not certain whether this was saved");
    assert_eq!(visitor.find("Name").value(), "Sleep diary");
    assert_eq!(visitor.find("Where it is filled in").chosen(), "Referral");

    practice
        .api
        .says("POST", DEFINITIONS, 500, &problem(500, "Broken."));
    visitor.press("Create the draft").await;
    assert_eq!(visitor.find("Name").value(), "Sleep diary");
}
