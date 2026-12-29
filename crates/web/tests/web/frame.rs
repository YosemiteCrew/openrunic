//! What stands around every screen.

use axum::http::Request;
use maud::html;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_app_core::{Link, Page};
use openrunic_ui::Button;
use serde_json::{Value, json};

use crate::support::{app, with_page};

/// Where the API says whether the practice has an assistant.
const TOOLS: &str = "/bff/v0/agent/tools";

/// The areas of the rail, in its order.
const AREAS: [(&str, &str); 8] = [
    ("Schedule", "/schedule"),
    ("Flow Board", "/schedule/flow-board"),
    ("Patients", "/patients"),
    ("Inbox", "/inbox"),
    ("Orders", "/orders"),
    ("Billing", "/billing"),
    ("Reports", "/reports"),
    ("Admin", "/admin"),
];

#[tokio::test]
async fn every_area_is_a_link_in_the_rail() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/patients").await;
    let rail = visitor.find(Role::Navigation.named("Main navigation"));
    let links = rail.all(Role::Link);
    let areas: Vec<_> = links
        .iter()
        .map(|link| (link.name(), link.attribute("href")))
        .collect();
    let expected = AREAS.map(|(name, address)| (name.to_owned(), Some(address)));
    assert_eq!(areas, expected);
}

#[tokio::test]
async fn the_rail_and_the_top_bar_say_where_somebody_is() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    for (address, area) in [
        ("/patients", Some("Patients")),
        ("/patients/new", Some("Patients")),
        (
            "/patients/00000000-0000-4000-8000-000000100482/results",
            Some("Patients"),
        ),
        ("/schedule", Some("Schedule")),
        // It begins like another area and is one of its own.
        ("/schedule/flow-board", Some("Flow Board")),
        ("/billing/claims", Some("Billing")),
        ("/admin/users", Some("Admin")),
        ("/patientsson", None),
        ("/results", None),
        ("/palette", None),
    ] {
        visitor.open(address).await;
        let rail = visitor.find(Role::Navigation.named("Main navigation"));
        let links = rail.all(Role::Link);
        let here = links
            .iter()
            .filter(|link| link.attribute("aria-current") == Some("page"));
        let here: Vec<_> = here.map(|link| link.name()).collect();
        assert_eq!(
            here,
            area.iter()
                .map(|area| (*area).to_owned())
                .collect::<Vec<_>>(),
            "{address}"
        );
        if let Some(area) = area {
            visitor.find(Role::Banner).says(area);
        }
    }
}

#[tokio::test]
async fn every_screen_has_the_same_places_and_a_way_past_the_navigation() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    for address in ["/patients", "/patients/new", "/palette", "/no-such-page"] {
        visitor.open(address).await;
        for place in [Role::Banner, Role::Main] {
            assert_eq!(visitor.all(place).len(), 1, "{address}");
        }
        let first = &visitor.all(Role::Link)[0];
        assert_eq!(
            (first.name(), first.attribute("href")),
            ("Skip to content".into(), Some("#main-content"))
        );
        assert_eq!(
            visitor.find(Role::Main).attribute("id"),
            Some("main-content")
        );
        // The browser takes the focus there only when it can have it.
        assert_eq!(visitor.find(Role::Main).attribute("tabindex"), Some("-1"));
    }
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn on_a_small_screen_the_rail_is_behind_a_button_with_a_name() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/patients").await;
    let menu = visitor.find(Role::Button.named("Menu"));
    assert_eq!(menu.attribute("popovertarget"), Some("navigation"));
    visitor.find(Role::Button.named("Close menu"));
}

/// A screen that uses every place there is.
fn full() -> Page {
    Page {
        description: "What this is for".to_owned(),
        breadcrumb: vec![
            Link::new("Patients", "/patients"),
            Link::new("A group", ""),
            Link::new("Patientsson, Tess", ""),
        ],
        actions: Some(html! { (Button { label: "Do it", ..Button::default() }) }),
        controls: Some(html! { (Button { label: "Next day", ..Button::default() }) }),
        rail: Some(html! { p { "What else is known" } }),
        ..Page::new("A screen", html! { p { "The screen itself" } })
    }
}

#[tokio::test]
async fn a_screen_has_places_for_all_it_needs() {
    let server = with_page(full).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/page").await;
    assert_eq!(visitor.tab(), "A screen - openrunic");
    let main = visitor.find(Role::Main);
    for text in [
        "A screen",
        "What this is for",
        "Do it",
        "The screen itself",
        "What else is known",
    ] {
        main.says(text);
    }
    visitor.find(Role::Banner).says("Next day");
    visitor
        .find(Role::Complementary.named("Page context"))
        .says("What else is known");

    let way = visitor.find(Role::Navigation.named("Breadcrumb"));
    let steps: Vec<_> = way
        .all(Role::ListItem)
        .iter()
        .map(|step| step.text())
        .collect();
    assert_eq!(steps, ["Patients", "A group", "Patientsson, Tess"]);
    let links = way.all(Role::Link);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].attribute("href"), Some("/patients"));
}

#[tokio::test]
async fn a_place_that_a_screen_does_not_need_is_not_there() {
    let server = with_page(|| Page::new("A screen", html! {})).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/page").await;
    visitor.finds_no(Role::Complementary);
    visitor.finds_no(Role::Navigation.named("Breadcrumb"));
}

#[tokio::test]
async fn the_top_bar_says_who_is_signed_in_and_lets_them_go() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/patients").await;
    visitor.find(Role::Banner).says("Signed in as Alex Example");
    // The program in the browser knows this form by its address, which is also that of the form for an empty room, and
    // empties the page before the browser itself sends it.
    let page = html(&mut visitor, "/patients").await;
    assert_eq!(page.matches(r#" action="/sign-out""#).count(), 2, "{page}");
    assert!(page.contains(r#" action="/sign-out" data-plain"#), "{page}");
    visitor.press("Sign out").await;
    assert_eq!(visitor.address(), "/sign-in");
    visitor.open("/patients").await;
    assert_eq!(
        visitor.address(),
        "/sign-in?next=%2Fpatients&reason=expired"
    );
}

#[tokio::test]
async fn a_demonstration_says_on_every_page_that_nobody_on_it_is_real() {
    let (server, _) = app(&[("OPENRUNIC_DEMO_MODE", "true")]).await;
    let mut visitor = server.signed_in("clinician");
    for address in ["/patients", "/patients/new", "/palette", "/no-such-page"] {
        visitor.open(address).await;
        visitor.find(Role::Banner).says("Demo data");
        visitor.find(Role::Banner).says("Cedar Clinic");
    }
    // Only the exact word turns it on, and a practice of its own is not called a demonstration.
    for settings in [
        &[][..],
        &[("OPENRUNIC_DEMO_MODE", "1")],
        &[("OPENRUNIC_ENV", "development")],
    ] {
        let (server, _) = app(settings).await;
        let mut visitor = server.signed_in("clinician");
        visitor.open("/patients").await;
        visitor.does_not_see("Demo data");
        visitor.does_not_see("Cedar Clinic");
    }
}

#[tokio::test]
async fn the_frame_speaks_the_language_of_whoever_reads_it() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.reads("es-MX,es;q=0.9,en;q=0.5");
    visitor.open("/patients").await;
    visitor.find(Role::Link.named("Agenda"));
    visitor.find(Role::Button.named("Cerrar sesión"));
    // What somebody has chosen here counts more than what their browser asks for.
    visitor.plant("or_locale", "en");
    visitor.reload().await;
    visitor.find(Role::Link.named("Schedule"));
    visitor.plant("or_locale", "tlh");
    visitor.reload().await;
    visitor.find(Role::Link.named("Agenda"));
}

#[tokio::test]
async fn a_page_may_only_speak_to_the_service_that_reads_aloud_when_there_is_one() {
    let voice = [
        (
            "OPENRUNIC_HOSTED_VOICE_ENDPOINT",
            "https://voice.example.org/v1",
        ),
        ("OPENRUNIC_HOSTED_VOICE_AGREEMENT", "agreement-1"),
    ];
    for (settings, may) in [(&voice[..], true), (&[], false)] {
        let (server, _) = app(settings).await;
        let mut visitor = server.signed_in("clinician");
        visitor.open("/patients").await;
        let rules = visitor.header("content-security-policy").unwrap();
        let connects = rules
            .split(';')
            .find(|rule| rule.trim().starts_with("connect-src"))
            .unwrap();
        assert_eq!(
            connects.contains("https://voice.example.org"),
            may,
            "{rules}"
        );
    }
}

/// What the API says when the practice has an assistant.
fn assistant() -> Value {
    json!({
        "model": {
            "modelId": "small-model",
            "endpointHost": "127.0.0.1",
            "remote": false,
            "dataLeavesDeployment": false,
        },
        "tools": [{
            "id": "chart.search",
            "summary": "Looks up patients.",
            "tier": "READ",
            "requiredScopes": ["patient.read"],
            "approval": "never",
        }],
        "dictation": {
            "endpoint": "https://listen.example.org/v1",
            "agreement": "agreement-2",
            "languages": ["en-GB"],
            "turnDetection": "server",
        },
    })
}

#[tokio::test]
async fn the_assistant_stands_beside_every_screen_of_a_practice_that_has_one() {
    let (server, api) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    visitor.open("/patients").await;
    visitor.does_not_see("Assistant");
    api.answers("GET", TOOLS, &assistant());
    visitor.open("/patients").await;
    // The rules of the page count also for what is put into it later.
    let rules = visitor.header("content-security-policy").unwrap();
    assert!(rules.contains("https://listen.example.org"), "{rules}");
    // It is the last thing in the top bar before the search, whatever else a screen puts there.
    let bar = visitor.find(Role::Banner);
    let buttons = bar.all(Role::Button);
    let names: Vec<_> = buttons.iter().map(Element::name).collect();
    let at = names.iter().position(|name| name == "Assistant").unwrap();
    assert!(names[at + 1].starts_with("Search"), "{names:?}");
    visitor.press(Role::Button.named("Assistant")).await;
    let panel = visitor.find(Role::Complementary.named("Assistant"));
    panel.says("Answers come from small-model at 127.0.0.1.");
    // It is beside the screen and not a part of it.
    let screen = visitor.find(Role::Main);
    assert!(!screen.text().contains("small-model"));
}

#[tokio::test]
async fn the_command_for_the_assistant_comes_after_those_of_the_screen() {
    let (server, api) = app(&[]).await;
    api.answers("GET", TOOLS, &assistant());
    let mut visitor = server.signed_in("clinician");
    let page = html(&mut visitor, "/patients").await;
    let place = |text: &str| {
        page.find(text)
            .unwrap_or_else(|| panic!("{text} is not in {page}"))
    };
    let own = place("id=\"command-");
    let assistant = place("id=\"command-assistant-open\"");
    assert!(own < assistant, "the screen has a command of its own");
    let palette = place("id=\"palette\"");
    assert!(palette < own);
}

#[tokio::test]
async fn a_conversation_belongs_to_the_record_that_is_open() {
    let (server, api) = app(&[]).await;
    api.answers("GET", TOOLS, &assistant());
    let mut visitor = server.signed_in("clinician");
    let mut screen = async |address: &str| {
        let page = html(&mut visitor, address).await;
        let (_, rest) = page.split_once("id=\"assistant-place-beside-").unwrap();
        rest.split_once('"').unwrap().0.to_owned()
    };
    let one = "00000000-0000-4000-8000-000000100482";
    let other = "00000000-0000-4000-8000-000000100483";
    for (first, second, is_one) in [
        (
            format!("/patients/{one}"),
            format!("/patients/{one}?tab=notes"),
            true,
        ),
        (
            format!("/patients/{one}"),
            format!("/patients/{one}/results"),
            true,
        ),
        (
            format!("/patients/{one}"),
            format!("/patients/{other}"),
            false,
        ),
        (
            format!("/patients/{one}"),
            format!("/encounters/{one}"),
            false,
        ),
        (
            format!("/encounters/{one}"),
            format!("/encounters/{one}/sign"),
            true,
        ),
        (
            format!("/encounters/{one}"),
            format!("/encounters/{other}"),
            false,
        ),
        (
            "/patients".to_owned(),
            "/patients?view=all".to_owned(),
            true,
        ),
        ("/patients".to_owned(), "/patients/new".to_owned(), false),
        ("/schedule".to_owned(), "/schedule/book".to_owned(), true),
        (
            "/schedule".to_owned(),
            "/schedule/flow-board".to_owned(),
            false,
        ),
        (
            "/billing/claims".to_owned(),
            "/billing/payments".to_owned(),
            false,
        ),
    ] {
        let is_same = screen(&first).await == screen(&second).await;
        assert_eq!(is_same, is_one, "{first} and {second}");
    }
}

/// A page as it is sent.
async fn html(visitor: &mut Visitor, address: &str) -> String {
    let request = Request::get(address).body(String::new()).unwrap();
    String::from_utf8(visitor.send(request).await.into_body()).unwrap()
}
