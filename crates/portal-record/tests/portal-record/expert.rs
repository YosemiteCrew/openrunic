//! The workspace for an expert, behind which there is nothing yet.

use openrunic_app_core::testing::{Element, Role};

use crate::support::stand_in;

const ENTRY: &str = "New deliverable or time entry";
const SUBMIT: &str = "Submit deliverable";

#[tokio::test]
async fn the_workspace_says_that_there_is_nothing_in_it_yet() {
    let (api, mut expert) = stand_in().await;
    expert.open("/expert").await;
    expert.find(Role::Heading.named("Expert workspace"));
    expert.sees("Not built yet");
    let parts = [
        ("Profile", "No details to show yet."),
        ("Engagements", "No engagements to show yet."),
        ("Transfers of value", "No transfers to show yet."),
    ];
    for (name, words) in parts {
        expert.find(Role::Region.named(name)).says(words);
    }
    for sample in [
        "Alex Example",
        "Example University",
        "Scientific education roundtable",
    ] {
        expert.does_not_see(sample);
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn nothing_is_offered_that_would_have_to_fail() {
    let (_, mut expert) = stand_in().await;
    expert.open("/expert").await;
    let buttons = expert.all(Role::Button);
    let names: Vec<_> = buttons.iter().map(Element::name).collect();
    assert_eq!(names, [SUBMIT]);
}

#[tokio::test]
async fn a_deliverable_that_nobody_takes_is_not_said_to_be_sent() {
    let (api, mut expert) = stand_in().await;
    expert.open("/expert").await;
    expert.fill(ENTRY, "Roundtable slides");
    expert.press(SUBMIT).await;
    assert_eq!(expert.status(), 422);
    let field = expert.find(ENTRY);
    assert_eq!(field.value(), "Roundtable slides");
    let mistake = field.mistake().unwrap();
    assert!(mistake.starts_with("This was not sent"), "{mistake}");
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn an_empty_deliverable_is_not_taken() {
    let (_, mut expert) = stand_in().await;
    expert.open("/expert").await;
    assert!(expert.find(ENTRY).attribute("required").is_some());
    expert.fill(ENTRY, "  ");
    expert.press(SUBMIT).await;
    assert_eq!(expert.status(), 422);
    let mistake = expert.find(ENTRY).mistake().unwrap();
    assert_eq!(mistake, "Enter a deliverable or a time entry.");
}

#[tokio::test]
async fn the_workspace_is_in_the_language_of_the_expert() {
    let (_, mut expert) = stand_in().await;
    expert.reads("es");
    expert.open("/expert").await;
    expert.find(Role::Heading.named("Espacio del experto"));
    expert.sees("Todavía no hay colaboraciones que mostrar.");
    expert.finds_no(ENTRY);
}
