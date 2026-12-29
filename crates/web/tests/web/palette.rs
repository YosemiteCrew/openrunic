//! The command palette, before the program in the browser is there: it opens, and Enter leads to a page with the same
//! list.

use std::collections::HashSet;

use maud::html;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_app_core::{Command, Link, Page};
use openrunic_ui::{Icon, Press};
use serde_json::json;

use crate::support::{PATIENTS, app, list, patient, with_page};

const OPEN: &str = "Search or run a command";
const SEARCH: &str = "Search patients, screens and actions";

/// Types this into the palette of a page and presses Enter.
async fn search(visitor: &mut Visitor, words: &str) {
    if visitor.address() != "/palette" {
        visitor.open("/patients/new").await;
        visitor.press(OPEN).await;
    }
    visitor.fill(SEARCH, words);
    visitor.press_enter(SEARCH).await;
}

/// The names of what is in the palette.
fn options(visitor: &Visitor) -> Vec<String> {
    visitor
        .find(Role::Listbox.named("Results"))
        .all(Role::Option)
        .iter()
        .map(|option| option.name())
        .collect()
}

/// The groups of the palette with something in them, as somebody sees them.
fn groups(visitor: &Visitor) -> Vec<String> {
    visitor
        .find(Role::Listbox.named("Results"))
        .all(Role::Group)
        .iter()
        .map(|group| group.name())
        .collect()
}

#[tokio::test]
async fn it_opens_from_every_screen_with_the_field_ready() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    for address in ["/patients", "/patients/new", "/no-such-page"] {
        visitor.open(address).await;
        visitor.finds_no(Role::Dialog);
        visitor.press(OPEN).await;
        let palette = visitor.find(Role::Dialog.named("Command palette"));
        palette.says("Arrow keys move, Enter opens, Escape closes.");
        let field = visitor.find(Role::Combobox.named(SEARCH));
        assert_eq!(field.attribute("aria-controls"), Some("palette-options"));
        assert_eq!(field.attribute("data-filter"), Some("apart"));
        assert_eq!(field.attribute("type"), Some("text"));
        assert!(field.attribute("autofocus").is_some());
        assert_eq!(
            visitor.find(Role::Listbox.named("Results")).attribute("id"),
            Some("palette-options")
        );
    }
}

#[tokio::test]
async fn every_screen_is_in_it_under_a_name_of_its_own() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/patients/new").await;
    let of = |visitor: &Visitor| -> (Vec<String>, HashSet<String>) {
        let palette = visitor.find(Role::Dialog.named("Command palette"));
        let places = palette
            .all(Role::Group)
            .into_iter()
            .find(|group| group.name() == "Go to (22)")
            .unwrap();
        let places = places.all(Role::Option);
        let id = |place: &openrunic_app_core::testing::Element| {
            place.attribute("id").unwrap().to_owned()
        };
        (
            places.iter().map(|place| place.name()).collect(),
            places.iter().map(id).collect(),
        )
    };
    visitor.press(OPEN).await;
    let (names, ids) = of(&visitor);
    assert_eq!((names.len(), ids.len()), (22, 22));
    assert_eq!(names[0], "Schedule");
    assert!(names.contains(&"Audit trail".to_owned()));

    // The browser remembers a line by its id, so it does not change with the language.
    visitor.reads("es");
    visitor.reload().await;
    visitor.press("Buscar o ejecutar un comando").await;
    let palette = visitor.find(Role::Dialog);
    let spanish: HashSet<_> = palette
        .all(Role::Option)
        .iter()
        .filter_map(|place| place.attribute("id").map(str::to_owned))
        .filter(|id| id.starts_with("command-go-to-"))
        .collect();
    assert_eq!(spanish, ids);
}

/// A page that can do two things.
fn with_commands() -> Page {
    let commands = html! {
        (Command::new("next", Icon::ArrowRight, "Next patient", Press::Open("/patients")))
        (Command {
            words: "jump, below",
            ..Command::new("notes", Icon::ArrowDown, "Go to the notes", Press::Open("#main-content"))
        })
    };
    Page {
        commands: Some(commands),
        breadcrumb: vec![Link::new("Here", "")],
        ..Page::new("A screen", html! {})
    }
}

#[tokio::test]
async fn what_a_page_can_do_is_in_it_and_gone_on_the_next_page() {
    let server = with_page(with_commands).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/page").await;
    visitor.press(OPEN).await;
    assert_eq!(groups(&visitor), ["Go to (22)", "Actions (2)"]);
    let options = options(&visitor);
    assert_eq!(options[22..], ["Next patient", "Go to the notes"]);

    visitor.press("Next patient").await;
    assert_eq!(visitor.address(), "/patients");
    visitor.press(OPEN).await;
    visitor.finds_no("Go to the notes");
}

#[tokio::test]
async fn a_patient_is_found_and_told_apart_from_others_of_the_name() {
    let (server, api) = app(&[]).await;
    api.answers("GET", PATIENTS, &list(&[patient()]));
    let mut visitor = server.signed_in("clinician");
    search(&mut visitor, " Tess ").await;
    let asked = api.took("GET", PATIENTS).address;
    for part in ["q=Tess", "active=true", "pageSize=6"] {
        assert!(asked.contains(part), "{asked}");
    }
    assert_eq!(groups(&visitor)[0], "Patients (1)");
    let found = &visitor
        .find(Role::Listbox.named("Results"))
        .all(Role::Option)[0];
    assert_eq!(found.text(), "Patientsson, Tess OR-100482 Born 14 Mar 1987");
    assert_eq!(
        found.attribute("href"),
        Some("/patients/00000000-0000-4000-8000-000000100482")
    );
    assert_eq!(visitor.find(SEARCH).value(), "Tess");
}

#[tokio::test]
async fn whom_somebody_looks_for_stands_in_no_address_and_in_no_log() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    search(&mut visitor, "Patientsson").await;
    assert_eq!(visitor.address(), "/palette");
    let log = server.log().join("\n");
    assert!(!log.contains("Patientsson"), "{log}");
    visitor.open("/palette?q=Patientsson").await;
    assert_eq!(visitor.find(SEARCH).value(), "");
}

#[tokio::test]
async fn a_screen_is_found_by_its_name_and_by_what_others_call_it() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    for (words, first) in [
        ("sch", "Schedule"),
        // It begins with that, and others only have it among their words.
        ("order", "Orders"),
        ("superbill", "Fee sheet"),
        ("walk-in", "New patient"),
        ("compliance", "Audit trail"),
    ] {
        search(&mut visitor, words).await;
        assert_eq!(
            options(&visitor).first().map(String::as_str),
            Some(first),
            "{words}"
        );
    }
    visitor.press("Audit trail").await;
    assert_eq!(visitor.address(), "/admin/audit");
    // The letters may stand apart here, because all that comes of it is another page.
    search(&mut visitor, "fesh").await;
    assert!(options(&visitor).contains(&"Fee sheet".to_owned()));
}

#[tokio::test]
async fn when_nothing_matches_it_says_what_to_try() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    search(&mut visitor, "qqqzzz").await;
    visitor.sees("Nothing matches \"qqqzzz\". Try a patient name, an MRN, or a screen.");
    assert!(
        groups(&visitor).is_empty(),
        "a heading with nothing under it"
    );
    let results = visitor.find(Role::Listbox.named("Results"));
    assert_eq!(results.text(), "", "a list has nothing but its lines");
    search(&mut visitor, "").await;
    visitor.does_not_see("Nothing matches");
    assert_eq!(groups(&visitor), ["Go to (22)"]);
}

#[tokio::test]
async fn a_search_that_failed_is_not_nobody() {
    let (server, api) = app(&[]).await;
    api.says("GET", PATIENTS, 500, &json!({}));
    let mut visitor = server.signed_in("clinician");
    search(&mut visitor, "qqqzzz").await;
    visitor.does_not_see("Nothing matches");
    let failed = visitor.find(Role::Option.named("The server could not answer"));
    assert_eq!(failed.attribute("href"), Some("/patients"));
}

#[tokio::test]
async fn whoever_may_not_look_for_patients_still_finds_the_screens() {
    let (server, api) = app(&[]).await;
    api.says("GET", PATIENTS, 403, &json!({}));
    let mut visitor = server.signed_in("stock-keeper");
    search(&mut visitor, "bill").await;
    assert!(options(&visitor).contains(&"Billing".to_owned()));
    assert_eq!(groups(&visitor).len(), 1);
}

#[tokio::test]
async fn a_session_that_has_ended_is_not_an_empty_palette() {
    let (server, api) = app(&[]).await;
    api.says("GET", PATIENTS, 401, &json!({}));
    let mut visitor = server.signed_in("clinician");
    search(&mut visitor, "bill").await;
    assert!(
        visitor.address().starts_with("/sign-in?"),
        "{}",
        visitor.address()
    );
}

#[tokio::test]
async fn on_its_own_page_the_button_leads_to_the_field() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/palette").await;
    assert_eq!(visitor.tab(), "Command palette - openrunic");
    visitor.finds_no(Role::Dialog);
    let field = visitor.find(SEARCH).attribute("id").unwrap().to_owned();
    assert_eq!(
        visitor.find(Role::Link.named(OPEN)).attribute("href"),
        Some(&*format!("#{field}"))
    );
}
