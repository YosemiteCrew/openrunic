//! Keys, apps and subscriptions.

use openrunic_api_fhir::path::SMART_CONFIGURATION;
use openrunic_api_fhir::smart::SmartConfiguration;
use openrunic_app_core::testing::{Element, Role};

use crate::support::practice;

const DEVELOPER: &str = "/admin/developer";

#[tokio::test]
async fn every_section_is_a_tab_with_an_address_and_says_what_it_does_not_do() {
    let practice = practice().await;
    let mut visitor = practice.at("admin", DEVELOPER).await;
    let tabs: Vec<_> = visitor.all(Role::Tab).iter().map(Element::name).collect();
    assert_eq!(tabs, ["API keys", "SMART apps", "Webhooks"]);
    assert!(visitor.find(Role::Tab.named("API keys")).is_on());
    visitor.sees("No API keys yet");
    visitor.sees("Creating a key here does not make one yet");

    for (tab, address, title, why, button) in [
        (
            "SMART apps",
            "/admin/developer?tab=apps",
            "No apps registered",
            "Registering an app here does not reach the server yet",
            "Register an app",
        ),
        (
            "Webhooks",
            "/admin/developer?tab=webhooks",
            "No subscriptions yet",
            "Creating a subscription here does not reach the server yet",
            "Create a subscription",
        ),
    ] {
        visitor.press(Role::Tab.named(tab)).await;
        assert_eq!(visitor.address(), address);
        assert!(visitor.find(Role::Tab.named(tab)).is_on());
        visitor.sees("This control is a demonstration");
        visitor.sees(title);
        visitor.sees(why);
        assert!(visitor.find(Role::Button.named(button)).is_disabled());
        assert!(visitor.all(Role::Table).is_empty(), "no row is invented");
    }
}

#[tokio::test]
async fn a_key_cannot_be_made_here_and_no_secret_is_shown() {
    let practice = practice().await;
    // The scopes are those that the server says it knows.
    let words = |words: &[&str]| words.iter().copied().map(str::to_owned).collect::<Vec<_>>();
    let scopes = words(&["openid", "patient/*.read", "user/*.write"]);
    let document = SmartConfiguration {
        issuer: "https://openrunic.example.org/fhir".to_owned(),
        authorization_endpoint: None,
        token_endpoint: None,
        capabilities: words(&["permission-patient"]),
        code_challenge_methods_supported: words(&["S256"]),
        grant_types_supported: words(&["authorization_code"]),
        scopes_supported: scopes.clone(),
        response_types_supported: words(&["code"]),
    };
    practice.api.answers("GET", SMART_CONFIGURATION, &document);
    let mut visitor = practice.at("admin", "/admin/developer?tab=webhooks").await;
    visitor.press(Role::Link.named("Create an API key")).await;
    assert_eq!(visitor.address(), "/admin/developer?tab=keys&new=key");

    let dialog = visitor.find(Role::Dialog.named("Create an API key"));
    dialog.says("Creating a key here does not make one yet, so the button is disabled.");
    assert!(visitor.find(Role::Button.named("Create key")).is_disabled());
    assert_eq!(visitor.find("Type").chosen(), "Backend service");

    let boxes: Vec<_> = visitor
        .all(Role::Checkbox)
        .iter()
        .map(Element::name)
        .collect();
    assert_eq!(boxes, scopes);
    visitor.tick(Role::Checkbox.named(&boxes[0]));
    visitor.untick(Role::Checkbox.named(&boxes[0]));

    visitor.press(Role::Link.named("Cancel")).await;
    assert_eq!(visitor.address(), "/admin/developer?tab=keys");
    assert!(visitor.all(Role::Dialog).is_empty());
    assert!(practice.sent().is_empty(), "nothing has left the page");
}

#[tokio::test]
async fn the_drawer_says_when_the_scopes_did_not_come() {
    let practice = practice().await;
    practice.api.is_silent("GET", SMART_CONFIGURATION);
    let visitor = practice.at("admin", "/admin/developer?new=key").await;
    let dialog = visitor.find(Role::Dialog.named("Create an API key"));
    dialog.says("so scopes did not load");
    assert!(visitor.all(Role::Checkbox).is_empty());
    visitor.find(Role::TextBox.named("What is this key for?"));
}

#[tokio::test]
async fn the_palette_leads_to_each_section() {
    let practice = practice().await;
    let mut visitor = practice.at("admin", DEVELOPER).await;
    for (command, address) in [
        ("Show SMART on FHIR apps", "/admin/developer?tab=apps"),
        ("Show webhook deliveries", "/admin/developer?tab=webhooks"),
        ("Create an API key", "/admin/developer?tab=keys&new=key"),
    ] {
        visitor.open(DEVELOPER).await;
        let commands = visitor.all(Role::Option);
        let command = commands
            .iter()
            .find(|one| one.name().contains(command))
            .unwrap();
        let name = command.name();
        visitor.press(Role::Option.named(&name)).await;
        assert_eq!(visitor.address(), address);
    }
}

#[tokio::test]
async fn it_can_be_read_in_spanish() {
    let practice = practice().await;
    let mut visitor = practice.server.signed_in("admin");
    visitor.reads("es");
    visitor.open("/admin/developer?new=key").await;
    visitor.does_not_see("key");
    visitor.does_not_see("Backend service");
}
