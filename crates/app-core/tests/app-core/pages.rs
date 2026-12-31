//! What every page has around it, whatever it is about.

use axum::Router;
use axum::http::Request;
use axum::routing::get;
use jiff::SignedDuration;
use maud::html;
use openrunic_app_core::testing::{self, Element, Role, Server, StandIn, Visitor};
use openrunic_app_core::{Answer, App, Command, Guest, Page, Public, Visit};
use openrunic_i18n::Language;
use openrunic_ui::{Icon, Press};

fn app() -> App {
    let public = |language| Public {
        language,
        title: "A record for a small practice".to_owned(),
        description: "What it is for.".to_owned(),
        head: Some(html! { link rel="canonical" href="https://openrunic.example.org/es"; }),
    };
    let alone = move |language| {
        let body = html! { main id="main" { h1 { "Hello" } } };
        Page {
            public: Some(public(language)),
            ..Page::new("Hello", body)
        }
    };
    App {
        open: &["/en", "/es", "/closed"],
        tab: |_, title| format!("{title} - openrunic"),
        ..testing::app(
            Router::new()
                .route(
                    "/chart",
                    get(async |_: Visit| {
                        Answer::Ok(Page {
                            tab: "Testina Patientsson".to_owned(),
                            ..Page::new("Summary", html! { p { "Nothing yet." } })
                        })
                    }),
                )
                .route(
                    "/day",
                    get(async |_: Visit| Answer::Ok(Page::new("Day", html! {}))),
                )
                .route(
                    "/my-day",
                    get(async |_: Visit| {
                        Answer::Ok(Page {
                            for_patients: true,
                            ..Page::new("My day", html! {})
                        })
                    }),
                )
                .route(
                    "/aloud",
                    get(async |_: Visit| {
                        Answer::Ok(Page {
                            connects: vec![
                                "https://voice.example.org/session?of=today".to_owned(),
                                "https://voice.example.org; script-src *".to_owned(),
                            ],
                            ..Page::new("Aloud", html! {})
                        })
                    }),
                )
                .route(
                    "/en",
                    get(async move |_: Guest| Answer::Ok(alone(Language::En))),
                )
                .route(
                    "/es",
                    get(async move |_: Guest| Answer::Ok(alone(Language::Es))),
                )
                .route(
                    "/closed",
                    get(async |_: Guest| {
                        Answer::Ok(Page::new(
                            "Closed",
                            html! { main id="main" { h1 { "Closed" } } },
                        ))
                    }),
                ),
        )
    }
}

async fn visitor() -> (Server, Visitor) {
    let server = Server::new(app(), &StandIn::start().await);
    let visitor = server.signed_in("clinician");
    (server, visitor)
}

/// The page as the browser gets it, with its head.
async fn html(visitor: &mut Visitor, address: &str) -> String {
    let request = Request::get(address)
        .header("sec-fetch-site", "none")
        .body(String::new())
        .unwrap();
    String::from_utf8(visitor.send(request).await.into_body()).unwrap()
}

#[tokio::test]
async fn the_tab_says_whose_page_it_is_and_the_heading_what_it_shows() {
    let (_, mut visitor) = visitor().await;
    visitor.open("/chart").await;
    assert_eq!(visitor.tab(), "Testina Patientsson - openrunic");
    visitor.find(Role::Heading.named("Summary"));
    visitor.open("/day").await;
    assert_eq!(visitor.tab(), "Day - openrunic");
}

#[tokio::test]
async fn only_a_public_page_can_be_found_and_none_of_a_demonstration() {
    const HIDDEN: &str = r#"<meta name="robots" content="noindex, nofollow">"#;
    let (server, mut visitor) = visitor().await;
    assert!(html(&mut visitor, "/chart").await.contains(HIDDEN));
    assert!(html(&mut visitor, "/closed").await.contains(HIDDEN));
    let public = html(&mut server.visitor(), "/es").await;
    assert!(!public.contains(HIDDEN), "{public}");
    // Its address says its language, and not the browser.
    assert!(public.contains(r#"<html lang="es">"#), "{public}");
    assert!(
        public.contains("<title>A record for a small practice</title>"),
        "{public}"
    );
    assert!(
        public.contains(r#"<meta name="description" content="What it is for.">"#),
        "{public}"
    );
    assert!(
        public.contains(r#"<link rel="canonical" href="https://openrunic.example.org/es">"#),
        "{public}"
    );
    let server = Server::with(app(), &[("OPENRUNIC_DEMO_MODE", "true")]);
    assert!(html(&mut server.visitor(), "/es").await.contains(HIDDEN));
}

#[tokio::test]
async fn what_a_browser_shows_around_a_page_is_in_the_language_of_the_reader() {
    let (_, mut visitor) = visitor().await;
    for (language, sentence) in [
        ("en", "Open-source operating system for human health"),
        (
            "es",
            "Sistema operativo de código abierto para la salud humana",
        ),
    ] {
        visitor.reads(language);
        let page = html(&mut visitor, "/day").await;
        for part in [
            format!(r#"<html lang="{language}">"#),
            format!(r#"<meta name="description" content="{sentence}">"#),
            // The bar of a telephone's browser has the colour of the page, and does not flash white.
            r##"<meta name="theme-color" content="#f5efe6">"##.to_owned(),
        ] {
            assert!(page.contains(&part), "{part} is not in {page}");
        }
    }
}

#[tokio::test]
async fn a_page_is_kept_nowhere_unless_it_is_the_same_for_everybody() {
    let (server, mut visitor) = visitor().await;
    for address in ["/chart", "/closed", "/es"] {
        visitor.open(address).await;
        assert_eq!(
            visitor.header("cache-control"),
            Some("no-store"),
            "{address}"
        );
    }
    let mut guest = server.visitor();
    guest.open("/es").await;
    // The browser may keep it, and asks every time whether it is still the right one.
    assert_eq!(guest.header("cache-control"), Some("no-cache"));
    guest.open("/closed").await;
    assert_eq!(guest.header("cache-control"), Some("no-store"));
}

#[tokio::test]
async fn a_page_may_talk_to_the_servers_it_names_and_to_no_other() {
    let (_, mut visitor) = visitor().await;
    visitor.open("/aloud").await;
    let rules = visitor
        .header("content-security-policy")
        .unwrap()
        .to_owned();
    assert!(
        rules.contains("connect-src 'self' https://voice.example.org; media-src 'self' blob:;"),
        "{rules}"
    );
    assert!(
        rules.contains("script-src 'self' 'wasm-unsafe-eval';"),
        "{rules}"
    );
    visitor.open("/day").await;
    let rules = visitor.header("content-security-policy").unwrap();
    assert!(
        rules.contains("connect-src 'self'; media-src 'none';"),
        "{rules}"
    );
}

#[tokio::test]
async fn the_program_is_told_when_the_session_is_over() {
    let (server, mut visitor) = visitor().await;
    let clocks = async |visitor: &mut Visitor| {
        let page = html(visitor, "/day").await;
        let form = page
            .split_once(r#"<form id="idle""#)
            .expect("somebody is signed in")
            .1;
        let whose = r#"<input type="hidden" name="who" value="subject-of-clinician">"#;
        assert!(form.split_once("</form>").unwrap().0.contains(whose));
        form.split_once('>').unwrap().0.to_owned()
    };
    let begun = clocks(&mut visitor).await;
    assert!(
        begun.contains(r#"action="/sign-out""#) && begun.contains(r#"data-present="/session""#),
        "{begun}"
    );
    assert!(
        begun.contains(r#"data-idle="900" "#) && begun.contains(r#"data-ends="43200""#),
        "{begun}"
    );
    // Somebody else in another tab does not keep this session open.
    assert!(
        begun.contains(r#"data-who="subject-of-clinician""#),
        "{begun}"
    );
    server.passes(SignedDuration::from_mins(10));
    let later = clocks(&mut visitor).await;
    assert!(
        later.contains(r#"data-idle="900" "#) && later.contains(r#"data-ends="42600""#),
        "{later}"
    );
    // Nobody is there who could be signed out.
    assert!(
        !html(&mut server.visitor(), "/closed")
            .await
            .contains("data-idle")
    );
}

#[tokio::test]
async fn what_there_is_to_say_when_the_connection_is_gone_is_on_the_page_before_it_is() {
    let (server, _) = visitor().await;
    let mut guest = server.visitor();
    let page = html(&mut guest, "/closed").await;
    let banner = page
        .split_once(r#"data-connection="/api/health""#)
        .expect("the banner asks")
        .1;
    for (state, says) in [
        ("offline", "Cannot reach openrunic"),
        ("degraded", "Read-only: records cannot be saved"),
        (
            "unanswered",
            "Look whether it is there before you enter it again.",
        ),
        ("unfinished", "Your last change was not finished"),
        ("held-back", "You may have been signed out."),
    ] {
        let text = banner
            .split_once(&format!(r#"<template data-state="{state}">"#))
            .expect(state)
            .1;
        let text = text.split_once("</template>").unwrap().0;
        assert!(
            text.contains(says) && text.contains("Check again now"),
            "{state}: {text}"
        );
        // Somebody may have left the page on which they typed.
        assert!(!text.contains("is still here"), "{state}: {text}");
    }
    // None of it is shown while all is well.
    guest.open("/closed").await;
    guest.does_not_see("Cannot reach openrunic");
    guest.finds_no(Role::Alert);
}

/// A patient has no paper to go on with, and no server to look after.
#[tokio::test]
async fn a_patient_is_told_in_other_words_that_the_connection_is_gone() {
    let (_, mut visitor) = visitor().await;
    for (address, says, does_not_say, is_about) in [
        (
            "/day",
            "Keep working on paper",
            "call the practice",
            "Open-source operating system for human health",
        ),
        (
            "/my-day",
            "call the practice",
            "on paper",
            "See your appointments, health record, messages, forms and bills.",
        ),
    ] {
        let page = html(&mut visitor, address).await;
        assert!(
            page.contains(says) && !page.contains(does_not_say),
            "{page}"
        );
        let description = format!(r#"<meta name="description" content="{is_about}">"#);
        assert!(page.contains(&description), "{page}");
    }
    let page = html(&mut visitor, "/my-day").await;
    for state in [
        "offline",
        "degraded",
        "unanswered",
        "unfinished",
        "held-back",
    ] {
        assert!(page.contains(&format!(r#"<template data-state="{state}">"#)));
    }
    assert!(!page.contains("Tell whoever looks after"), "{page}");
}

#[tokio::test]
async fn whoever_uses_the_keyboard_can_go_past_the_navigation_at_once() {
    let (_, mut visitor) = visitor().await;
    visitor.open("/day").await;
    assert_eq!(
        visitor
            .all(Role::Link)
            .first()
            .map(Element::name)
            .as_deref(),
        Some("Skip to content")
    );
    visitor.press("Skip to content").await;
    assert_eq!(visitor.address(), "/day#main");
    assert_eq!(visitor.find(Role::Main).attribute("id"), Some("main"));
}

#[test]
fn a_command_is_a_link_or_a_button_and_does_what_they_do() {
    let written = |press| {
        let command = Command {
            words: "view, filter",
            form: "form",
            ..Command::new("it", Icon::Users, "Do it", press)
        };
        html! { (command) }.into_string()
    };
    let link = written(Press::Open("/patients?view=active"));
    assert!(link.starts_with("<a "), "{link}");
    assert!(link.contains(r#" href="/patients?view=active""#), "{link}");
    assert!(!link.contains("download"), "{link}");
    let file = written(Press::Download("/patients/export"));
    assert!(file.starts_with("<a "), "{file}");
    assert!(
        file.contains(r#" href="/patients/export" download"#),
        "{file}"
    );
    let button = written(Press::Submit);
    assert!(button.contains(r#" type="submit" form="form""#), "{button}");
    let button = written(Press::SubmitAs {
        name: "step",
        value: "save",
    });
    assert!(
        button.contains(r#" type="submit" name="step" value="save" form="form""#),
        "{button}"
    );
    // Only the program in the browser can print, so it is not there without it.
    let button = written(Press::Print);
    assert!(
        button.contains(r#" type="button" form="form" data-print hidden "#),
        "{button}"
    );
    for text in [link, button] {
        for part in [
            r#" id="command-it" role="option" tabindex="-1" "#,
            r#" data-label="Do it" data-words="view, filter""#,
            "Do it</span>",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}

#[test]
fn what_is_on_a_page_is_in_no_log() {
    let page = Page::new("Tess Patientsson", html! { "Allergic to nuts" });
    assert_eq!(format!("{page:?}"), "Page { .. }");
}
