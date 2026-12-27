//! What ends a test. A step that is content with everything would notice nothing, and neither would the test.

use axum::Router;
use axum::http::header::SET_COOKIE;
use axum::response::Redirect;
use axum::routing::get;
use maud::html;
use openrunic_app_core::Person;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};

use crate::support::{PEOPLE, api, app, complaint, complaint_of, shown};

#[tokio::test]
async fn a_page_that_is_not_as_a_test_says_ends_it() {
    let mut visitor = shown(html! {
        p role="status" { "Open from " b { "9 to 5" } }
        form aria-label="New" action="/x" { input aria-label="Name"; button { "Send" } }
    })
    .await;
    type Step = Box<dyn FnOnce(&mut Visitor)>;
    let steps: [(&str, Step); 8] = [
        (
            "“Closed” is not on the page",
            Box::new(|visitor| visitor.sees("Closed")),
        ),
        (
            "“Open from 9 to 5” is on the page",
            Box::new(|visitor| visitor.does_not_see("Open from 9 to 5")),
        ),
        (
            "it does not say “Closed”, but “Open from 9 to 5”",
            Box::new(|visitor| visitor.find(Role::Status).says("Closed")),
        ),
        (
            "there is a Button “Send” on the page",
            Box::new(|visitor| visitor.finds_no(Role::Button.named("Send"))),
        ),
        (
            "there is no Button “Save”, only “Send”, on the page",
            Box::new(|visitor| _ = visitor.find(Role::Button.named("Save"))),
        ),
        (
            "there is no Button “Save” within Form “New”, only “Send”, on the page",
            Box::new(|visitor| {
                _ = visitor.find(Role::Button.named("Save").within(Role::Form, "New"));
            }),
        ),
        (
            "there is no Dialog “New” on the page",
            Box::new(|visitor| {
                _ = visitor.find(Role::Button.named("Send").within(Role::Dialog, "New"));
            }),
        ),
        (
            "nowhere: relative URL without a base",
            Box::new(|visitor| visitor.arrives_at("nowhere")),
        ),
    ];
    for (why, step) in steps {
        let said = complaint(|| step(&mut visitor));
        assert!(said.contains(why), "{why}: {said}");
        assert!(said.contains("noticing.rs:"), "it should say where: {said}");
    }
    // The same steps say nothing when it is as they say.
    visitor.sees("Open from 9 to 5");
    visitor.does_not_see("Closed");
    visitor.find(Role::Status).says("from 9");
    visitor.finds_no(Role::Button.named("Save"));
}

#[tokio::test]
async fn whatever_leads_nowhere_ends_the_test() {
    let mut visitor = shown(html! {
        a href="http://[" { "Broken" }
        button { "Alone" }
        form method="post" enctype="text/plain" action="/x" { button { "Plain" } }
        input aria-label="Name";
        form action="/x" { input aria-label="Reason"; button { "Send" } }
    })
    .await;
    for (name, why) in [
        ("Broken", "“http://[” leads nowhere"),
        ("Alone", "“Alone” would send a form, and belongs to none"),
        ("Plain", "this visitor cannot send a form as text/plain"),
    ] {
        let said = complaint_of(visitor.press(name)).await;
        assert!(said.contains(why), "{name}: {said}");
    }
    let said = complaint_of(visitor.press_enter("Name")).await;
    assert!(said.contains("belongs to no form"), "{said}");
    let said = complaint_of(visitor.leave("Reason")).await;
    assert!(said.contains("nobody looks over the form"), "{said}");

    let round = Router::new().route("/round", get(|| async { Redirect::to("/round") }));
    let mut visitor =
        Server::new(testing::app(round), &StandIn::start().await).signed_in("clinician");
    let said = complaint_of(visitor.open("/round")).await;
    assert!(
        said.contains("there is no end to the redirects at"),
        "{said}"
    );
}

/// A browser forgets it and says nothing, so somebody would be signed out and never know why.
#[tokio::test]
async fn a_cookie_that_no_browser_keeps_ends_the_test() {
    let api = StandIn::start().await;
    let long = format!("a={}; Path=/", "x".repeat(4096));
    for (cookie, why) in [
        ("a=1; Path=/", None),
        ("__Host-a=1; Secure; Path=/", None),
        ("=1; Path=/", Some("it has no name")),
        (&long, Some("it is too long")),
        (
            "__Host-a=1; Path=/",
            Some("its name begins with `__Host-`, which"),
        ),
        (
            "__Host-a=1; Secure; Path=/people",
            Some("its name begins with `__Host-`, which"),
        ),
        (
            "__Host-a=1; Secure; Path=/; Domain=example.org",
            Some("its name begins with `__Host-`, which"),
        ),
        (
            "__Secure-a=1; Path=/",
            Some("its name begins with `__Secure-`, and it is not"),
        ),
        ("a=1", Some("for all pages of one host")),
        (
            "a=1; Path=/; Domain=example.org",
            Some("for all pages of one host"),
        ),
    ] {
        let set = cookie.to_owned();
        let page = move || async move { ([(SET_COOKIE, set)], "") };
        let pages = Router::new().route("/set", get(page));
        let mut visitor = Server::new(testing::app(pages), &api).signed_in("clinician");
        let Some(why) = why else {
            visitor.open("/set").await;
            let cookies = visitor.cookies();
            assert!(cookies.iter().any(|(name, _)| name.ends_with('a')));
            continue;
        };
        let said = complaint_of(visitor.open("/set")).await;
        assert!(said.contains(why), "{why}: {said}");
    }
}

#[tokio::test]
async fn a_token_in_an_answer_ends_the_test() {
    let api = api().await;
    let mut visitor = Server::new(app(), &api).signed_in("clinician");
    visitor.open("/people").await;
    api.answers("GET", PEOPLE, &["token-of-clinician"]);
    let said = complaint_of(visitor.open("/people")).await;
    assert!(
        said.contains("the token of whoever is signed in is in the answer"),
        "{said}"
    );
}

#[tokio::test]
async fn a_question_that_nobody_has_asked_ends_the_test() {
    let api = api().await;
    let said = complaint(|| _ = api.took("GET", PEOPLE));
    assert!(
        said.contains("nobody asked GET /bff/v0/people, only nothing"),
        "{said}"
    );
    let mut visitor = Server::new(app(), &api).signed_in("clinician");
    visitor.open("/people").await;
    assert_eq!(api.took("GET", PEOPLE).address, PEOPLE);
    let said = complaint(|| _ = api.took("POST", PEOPLE));
    assert!(
        said.contains("nobody asked POST /bff/v0/people, only GET /bff/v0/people"),
        "{said}"
    );
}

#[tokio::test]
async fn a_server_that_cannot_do_what_a_test_needs_ends_it() {
    let said = complaint(|| _ = Server::with(app(), &[("PORT", "none")]));
    assert!(said.contains("PORT"), "{said}");
    let server = Server::new(app(), &StandIn::start().await);
    let person = Person {
        subject: "u-1".to_owned(),
        display_name: "Alex Example".to_owned(),
        roles: Vec::new(),
    };
    let said = complaint(|| _ = server.signed_in_as(person, &"x".repeat(100_000)));
    assert!(
        said.contains("a browser does not keep a token as long as this one"),
        "{said}"
    );
    assert!(said.contains("noticing.rs:"), "it should say where: {said}");
}
