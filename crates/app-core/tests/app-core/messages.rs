//! What a page says once, about what was just done.

use axum::Router;
use axum::http::Request;
use axum::routing::{get, post};
use jiff::SignedDuration;
use maud::html;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_app_core::{
    Answer, Change, Form, Message, Page, PostForm, Reply, Tone, Undo, Visit, field,
};
use openrunic_ui::Button;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::support::{PEOPLE, api, app};

/// Somebody who has added Tess to the list, before their browser has gone on.
async fn has_added() -> (Server, StandIn, Visitor) {
    let api = api().await;
    api.says(
        "POST",
        PEOPLE,
        201,
        &json!({ "fullName": "Tess Patientsson" }),
    );
    let server = Server::new(app(), &api);
    let mut visitor = server.signed_in("clinician");
    let request = Request::post("/people")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("fullName=Tess".to_owned())
        .unwrap();
    let answer = visitor.send(request).await;
    assert_eq!(
        (
            answer.status().as_u16(),
            answer.headers()["location"].to_str().unwrap()
        ),
        (303, "/people")
    );
    (server, api, visitor)
}

const SAID: &str = "Tess Patientsson is on the list.";

#[tokio::test]
async fn what_was_done_is_said_on_the_next_page_and_not_on_the_one_after() {
    let (_, _, mut visitor) = has_added().await;
    visitor.open("/people").await;
    // It repeats what the API has, and not what was typed.
    visitor.sees(SAID);
    // Whoever cannot see it is told, because the place for it was there before.
    let place = visitor
        .all(Role::Status)
        .into_iter()
        .find(|place| place.text().contains(SAID));
    assert!(place.is_some());
    // Neither is it said once more to somebody who loads the page again.
    visitor.reload().await;
    visitor.does_not_see(SAID);

    let (_, _, mut visitor) = has_added().await;
    visitor.open("/people").await;
    visitor.press("Open").await;
    assert_eq!(visitor.address(), "/people?open=1");
    visitor.does_not_see(SAID);
}

/// Whoever does not read that it was done does it again.
#[tokio::test]
async fn what_was_done_is_said_even_if_the_page_after_it_does_not_load() {
    let (_, api, mut visitor) = has_added().await;
    api.is_silent("GET", PEOPLE);
    visitor.open("/people").await;
    assert_eq!(visitor.status(), 503);
    visitor.find(Role::Heading.named("No connection to the server"));
    visitor.sees(SAID);
    visitor.reload().await;
    visitor.does_not_see(SAID);
}

/// After how many seconds it goes by itself. Without a number it would go as soon as the program in the browser has
/// asked about the next form.
fn goes_after(visitor: &Visitor, says: &str) -> Option<String> {
    let mut messages = visitor.all(Role::Status);
    messages.retain(|message| message.text().contains(says));
    let seconds = messages.last().unwrap().attribute("data-dismiss-after");
    seconds.map(str::to_owned)
}

#[tokio::test]
async fn one_that_leads_somewhere_stays_until_somebody_goes_on() {
    let (_, _, mut visitor) = has_added().await;
    visitor.open("/people").await;
    assert_eq!(goes_after(&visitor, SAID).as_deref(), Some("900"));
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
struct Which {
    letter: String,
    why: String,
}

/// A list of two letters, each with a form of its own.
async fn both(visit: Visit) -> Answer {
    let letters = ["7", "8"].map(|letter| Which {
        letter: letter.to_owned(),
        ..Which::default()
    });
    let body = html! {
        @for which in &letters {
            @let id = format!("letter-{}", which.letter);
            @let form = Form::new(which).named(&id);
            @let fields = html! {
                (field!(form.letter).hidden())
                (field!(form.why).input(&format!("Why letter {} can go", which.letter)))
                (Button { label: &format!("Archive letter {}", which.letter), ..Button::default() })
            };
            (PostForm::new(visit.t, &form, "/both", fields))
        }
    };
    Ok(Page::new("Letters", body))
}

async fn archived(change: Change<Which>) -> Answer<Reply> {
    let Which { letter, why } = &change.values;
    let undo = Undo {
        label: "Undo".to_owned(),
        address: "/both/back".to_owned(),
        fields: vec![("letter".to_owned(), letter.clone())],
    };
    let message = Message {
        undo: Some(undo),
        ..Message::done("Archived", format!("Letter {letter} is put away: {why}."))
    };
    change.done("/both", message)
}

async fn back(change: Change<Which>) -> Answer<Reply> {
    let text = format!("Letter {} is back.", change.values.letter);
    change.done("/both", Message::done("", text))
}

#[tokio::test]
async fn what_can_be_taken_back_has_a_button_that_sends_what_it_was_about() {
    let api = StandIn::start().await;
    let pages = Router::new().route("/both", get(both).post(archived));
    let app = testing::app(pages.route("/both/back", post(back)));
    let mut visitor = Server::new(app, &api).signed_in("clinician");
    visitor.open("/both").await;
    visitor.fill("Why letter 8 can go", "read");
    visitor.press("Archive letter 8").await;
    visitor.sees("Letter 8 is put away: read.");
    // It is not gone after a few seconds, because then there would be nothing left to press.
    assert_eq!(goes_after(&visitor, "Archived").as_deref(), Some("900"));
    visitor.press("Undo").await;
    // Nothing can be pressed in this one, so five seconds are enough to read it.
    assert_eq!(
        goes_after(&visitor, "Letter 8 is back.").as_deref(),
        Some("5")
    );
    visitor.finds_no("Undo");
}

/// Puts letters away and goes on to this address, with this to say there.
async fn puts_away(next: &'static str, text: String) -> (Server, Visitor) {
    let api = StandIn::start().await;
    let archived = move |change: Change<Which>| async move {
        change.done(next, Message::done("Archived", text))
    };
    let pages = Router::new().route("/both", get(both).post(archived));
    let server = Server::new(testing::app(pages), &api);
    let mut visitor = server.signed_in("clinician");
    visitor.open("/both").await;
    visitor.press("Archive letter 7").await;
    (server, visitor)
}

#[tokio::test]
async fn it_finds_its_page_whatever_letters_the_address_has() {
    let (_, visitor) = puts_away("/both?to=Zoë Test#letter-8", "It is away.".to_owned()).await;
    assert_eq!(visitor.address(), "/both?to=Zo%C3%AB%20Test#letter-8");
    visitor.sees("It is away.");
}

#[tokio::test]
async fn one_that_is_too_long_for_a_browser_is_in_the_log_at_least() {
    let (server, visitor) = puts_away("/both", "away ".repeat(4000)).await;
    visitor.does_not_see("away");
    assert_eq!(server.log(), ["the message of /both is too long"]);
}

#[tokio::test]
async fn how_it_is_meant_is_said_to_whoever_does_not_see_the_colour() {
    let api = StandIn::start().await;
    for (tone, word) in [
        (Tone::Success, "Success"),
        (Tone::Info, "Information"),
        (Tone::Danger, "Error"),
    ] {
        let archived = move |change: Change<Which>| async move {
            let message = Message::done("Archived", "The letter is put away.");
            change.done("/both", Message { tone, ..message })
        };
        let pages = Router::new().route("/both", get(both).post(archived));
        let mut visitor = Server::new(testing::app(pages), &api).signed_in("clinician");
        visitor.open("/both").await;
        visitor.press("Archive letter 7").await;
        // What went wrong interrupts a screen reader, and the rest waits for a pause.
        let role = if tone == Tone::Danger {
            Role::Alert
        } else {
            Role::Status
        };
        let messages = visitor.all(role);
        let message = messages.last().unwrap();
        message.says(&format!("{word} Archived"));
        message.says("The letter is put away.");
    }
}

#[tokio::test]
async fn it_waits_for_the_page_that_it_belongs_to_but_not_for_long() {
    let (server, _, mut visitor) = has_added().await;
    visitor.open("/about").await;
    visitor.does_not_see(SAID);
    visitor.open("/people?view=all").await;
    visitor.does_not_see(SAID);
    server.passes(SignedDuration::from_secs(59));
    visitor.open("/people").await;
    visitor.sees(SAID);

    let (server, _, mut visitor) = has_added().await;
    server.passes(SignedDuration::from_mins(1));
    visitor.open("/people").await;
    visitor.does_not_see(SAID);
}

#[tokio::test]
async fn a_page_that_nobody_looks_at_does_not_use_it_up() {
    let (_, _, mut visitor) = has_added().await;
    // The program fetches the page to find out whether something has changed on it, and others only ask whether it is
    // there.
    for (method, header) in [("GET", "x-openrunic-unasked"), ("HEAD", "x-of-somebody")] {
        let request = Request::builder().method(method).uri("/people");
        let request = request
            .header("sec-fetch-site", "same-origin")
            .header(header, "1");
        let answer = visitor.send(request.body(String::new()).unwrap()).await;
        assert!(
            !String::from_utf8(answer.into_body())
                .unwrap()
                .contains(SAID)
        );
    }
    visitor.open("/people").await;
    visitor.sees(SAID);
}

#[tokio::test]
async fn it_is_for_the_browser_that_has_changed_something_and_ends_with_its_session() {
    let (server, _, visitor) = has_added().await;
    let kept: Vec<_> = visitor
        .cookies()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert!(kept.contains(&"__Host-test_said".to_owned()), "{kept:?}");
    let mut somebody_else = server.signed_in("clinician");
    somebody_else.open("/people").await;
    somebody_else.does_not_see(SAID);
    // Nobody can have the page say something by writing a cookie.
    somebody_else.plant("__Host-test_said", "1eyJhdCI6Ii9wZW9wbGUifQ");
    somebody_else.open("/people").await;
    assert_eq!(somebody_else.status(), 200);
    // The next person at the same desk does not read it, whether the one before has signed out or not.
    for address in ["/sign-out", "/sign-in"] {
        let (_, _, mut visitor) = has_added().await;
        let request = Request::post(address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded");
        let token = if address == "/sign-in" {
            "token=good"
        } else {
            ""
        };
        visitor.send(request.body(token.to_owned()).unwrap()).await;
        let kept: Vec<_> = visitor
            .cookies()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert!(!kept.contains(&"__Host-test_said".to_owned()), "{kept:?}");
    }
}
