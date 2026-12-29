//! A conversation, as somebody has it who has the program in the browser, and as somebody has it who has not.

use std::time::Duration;

use axum::Router;
use axum::http::Request;
use axum::routing::get;
use maud::{Html, html};
use openrunic_api_assistant::path::TURNS;
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_app_core::{Answer, Asked, Change, Form, Page, PostForm, Reply, Visit, field};
use openrunic_assistant_panel::{COMPOSER, Conversation, Question, Reader, Turn};
use openrunic_i18n::Language;
use openrunic_ui::Button;
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use crate::support::{failed, finished, sent, sources, started, step, too_early, words};

/// Two apps with an assistant, one for each reader.
const STAFF: Conversation = Conversation {
    reader: Reader::Staff,
    list: "turns",
    item: "turn",
    draw,
    announce,
};
const PORTAL: Conversation = Conversation {
    reader: Reader::Patient,
    ..STAFF
};

fn draw(_: Language, turn: &Turn) -> Html {
    html! {
        p { "Asked: " (turn.question) }
        @for step in &turn.steps { p { (step.label) } }
        (turn.paragraphs("said"))
        @for source in &turn.sources { p { "From " (source.label) } }
        @for trouble in &turn.failures { p { "Failed: " (trouble.code) } }
        @if let Some(outcome) = turn.outcome { p { (format!("{outcome:?}")) } }
    }
}

fn announce(_: Language, turn: &Turn) -> String {
    turn.outcome.map_or_else(
        || "It answers".to_owned(),
        |outcome| format!("Now: {outcome:?}"),
    )
}

fn page(
    visit: &Visit,
    conversation: Conversation,
    action: &str,
    turn: Option<&Turn>,
    next: u32,
) -> Page {
    let question = Question {
        chart: Some(Uuid::nil()),
        ..Question::default()
    };
    let form = Form::new(&question).named(COMPOSER);
    let body = html! {
        (conversation.status(visit.t, "or-visually-hidden", turn))
        (conversation.transcript(visit.t, "transcript", &html! { p { "Ask something." } }, turn, next))
        (PostForm {
            stream: true,
            ..PostForm::new(visit.t, &form, action, html! {
                (field!(form.chart).hidden())
                (field!(form.question).textarea("Your question"))
                (Button { label: "Ask", ..Button::default() })
            })
        })
    };
    Page::new("Assistant", body)
}

fn conversation(visit: &Visit) -> Conversation {
    if visit.path == "/staff" {
        STAFF
    } else {
        PORTAL
    }
}

async fn show(visit: Visit, Asked(()): Asked<()>) -> Answer {
    Ok(page(&visit, conversation(&visit), &visit.path, None, 0))
}

async fn ask(change: Change<Question>) -> Answer<Reply> {
    let (this, next) = (conversation(&change), change.values.turn + 1);
    let page = |turn: Option<&Turn>| page(&change, this, &change.path, turn, next);
    if change.values.question == "Is this normal?" {
        let turn = Turn::redirected(change.values.turn, "Is this normal?", this.reader);
        return this.at_once(&change, turn, page);
    }
    this.answer(&change, page).await
}

async fn practice() -> (StandIn, Server) {
    let api = StandIn::start().await;
    let pages = Router::new()
        .route("/staff", get(show).post(ask))
        .route("/portal", get(show).post(ask));
    let server = Server::new(testing::app(pages), &api);
    (api, server)
}

fn says(api: &StandIn, events: &[Value]) {
    api.says_text("POST", TURNS, 200, &sent(events));
}

async fn asks(visitor: &mut Visitor, question: &str) {
    visitor.fill("Your question", question);
    visitor.press("Ask").await;
}

/// What the browser gets for a question, as it is sent.
async fn pieces(visitor: &mut Visitor, question: &str) -> String {
    let request = Request::post("/staff")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("x-openrunic-stream", "1");
    let answer = visitor
        .send(request.body(format!("question={question}")).unwrap())
        .await;
    String::from_utf8(answer.into_body()).unwrap()
}

fn answered() -> [Value; 6] {
    [
        step("notes.read", "Reading the notes", "active"),
        words("The last "),
        words("visit was <b>short</b>."),
        words("\n\nNothing else."),
        sources(&["Visit of 4 August"]),
        finished("completed"),
    ]
}

#[tokio::test]
async fn an_answer_is_the_same_with_the_program_and_without_it() {
    let (api, server) = practice().await;
    says(&api, &answered());
    for has_the_program in [true, false] {
        let mut visitor = server.signed_in("clinician");
        if has_the_program {
            visitor.takes_pieces();
        }
        visitor.open("/staff").await;
        visitor.sees("Ask something.");
        // Nobody hears anything about an answer before there is a question.
        visitor.does_not_see("It answers");
        visitor.does_not_see("Now:");
        asks(&mut visitor, "  Why? ").await;
        visitor.sees("Asked: Why?");
        visitor.sees("Reading the notes The last visit was <b>short</b>. Nothing else.");
        visitor.sees("From Visit of 4 August Completed");
        visitor.sees("Now: Completed");
        visitor.does_not_see("Ask something.");
        assert_eq!(visitor.find("Your question").value(), "");
    }
}

#[tokio::test]
async fn the_api_is_asked_to_read_and_never_to_change_anything() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    visitor.open("/staff").await;
    asks(&mut visitor, "Why?").await;
    // The second question says that it is one, because the counter came with the first answer.
    asks(&mut visitor, "And then?").await;
    let asked: Vec<_> = api.asked().iter().map(testing::Asked::json).collect();
    let question = |message: &str, index: u32| {
        json!({
            "message": message,
            "turnIndex": index,
            "mode": "read",
            "chartPatientId": Uuid::nil(),
            "disclosureShown": true,
        })
    };
    assert_eq!(asked, [question("Why?", 0), question("And then?", 1)]);
    visitor.sees("Asked: Why?");
    visitor.sees("Asked: And then?");
}

#[tokio::test]
async fn an_answer_that_is_stopped_is_what_a_turn_says_that_was_stopped() {
    let (api, server) = practice().await;
    says(
        &api,
        &[
            sources(&["Visit of 4 August"]),
            words("It was short. It was"),
            words(" also late."),
            finished("completed"),
        ],
    );
    let mut visitor = server.signed_in("clinician");
    visitor.open("/staff").await;
    visitor.stops_at("It was short. It was");
    asks(&mut visitor, "Why?").await;
    visitor.sees("It was short. From Visit of 4 August Stopped");
    visitor.sees("Now: Stopped");
}

#[tokio::test]
async fn an_answer_that_breaks_off_is_a_turn_that_has_failed() {
    let (api, server) = practice().await;
    says(
        &api,
        &[words("It was short."), sources(&["Visit"]), words(" It")],
    );
    for has_the_program in [true, false] {
        let mut visitor = server.signed_in("clinician");
        if has_the_program {
            visitor.takes_pieces();
        }
        visitor.open("/staff").await;
        asks(&mut visitor, "Why?").await;
        visitor.sees("It was short. It From Visit Failed: AGENT_TRANSPORT_FAILED Failed");
        visitor.sees("Now: Failed");
        // A patient sees nothing of it but that.
        visitor.open("/portal").await;
        asks(&mut visitor, "Why?").await;
        visitor.sees("Asked: Why? Failed: AGENT_TRANSPORT_FAILED Failed");
    }
}

#[tokio::test]
async fn an_end_that_nobody_can_read_is_no_end() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    let made_up = json!({ "type": "something-new", "outcome": "completed" });
    let without_a_cost = json!({ "type": "turn-finished", "outcome": "completed" });
    for end in [finished("paused"), without_a_cost, made_up] {
        says(&api, &[sources(&["Visit"]), words("It was short."), end]);
        visitor.open("/staff").await;
        asks(&mut visitor, "Why?").await;
        visitor.sees("It was short. From Visit Failed: AGENT_TRANSPORT_FAILED Failed");
    }
}

#[tokio::test]
async fn a_question_that_the_api_does_not_take_is_a_turn_that_has_failed() {
    let (api, server) = practice().await;
    for status in [403, 409, 422, 429, 500] {
        api.says(
            "POST",
            TURNS,
            status,
            &json!({ "title": "No", "status": status }),
        );
        for has_the_program in [true, false] {
            let mut visitor = server.signed_in("clinician");
            if has_the_program {
                visitor.takes_pieces();
            }
            visitor.open("/staff").await;
            asks(&mut visitor, "Why?").await;
            visitor.sees("Asked: Why? Failed: AGENT_TRANSPORT_FAILED Failed");
            assert_eq!(visitor.status(), if has_the_program { 200 } else { 422 });
        }
    }
}

#[tokio::test]
async fn a_question_that_comes_before_the_last_turn_is_over_is_asked_again() {
    let (api, server) = practice().await;
    let refused = too_early().await;
    for address in ["/staff", "/portal"] {
        for has_the_program in [true, false] {
            says(&api, &[refused.clone(), finished("failed")]);
            let before = api.asked().len();
            let mut visitor = server.signed_in("clinician");
            if has_the_program {
                visitor.takes_pieces();
            }
            visitor.open(address).await;
            let the_last_turn_ends = async {
                while api.asked().len() == before {
                    sleep(Duration::from_millis(10)).await;
                }
                says(&api, &answered());
            };
            tokio::join!(asks(&mut visitor, "Why?"), the_last_turn_ends);
            // Nobody hears of it. They have waited a little longer.
            visitor.sees("Asked: Why? Reading the notes The last visit was");
            visitor.sees("Now: Completed");
            visitor.does_not_see("Failed");
            assert_eq!(api.asked().len(), before + 2, "{address}");
        }
    }
}

#[tokio::test]
async fn a_question_that_is_refused_for_something_else_is_asked_once() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    visitor.open("/staff").await;
    // The code is the same.
    says(&api, &[failed("AGENT_TURN_LIMIT"), finished("failed")]);
    asks(&mut visitor, "Why?").await;
    visitor.sees("Asked: Why? Failed: AGENT_TURN_LIMIT Failed");
    assert_eq!(api.asked().len(), 1);
}

#[tokio::test]
async fn whoever_is_not_signed_in_any_more_is_sent_to_sign_in() {
    let (api, server) = practice().await;
    api.says(
        "POST",
        TURNS,
        401,
        &json!({ "title": "Unauthorized", "status": 401 }),
    );
    for has_the_program in [true, false] {
        let mut visitor = server.signed_in("clinician");
        if has_the_program {
            visitor.takes_pieces();
        }
        visitor.open("/staff").await;
        asks(&mut visitor, "Why?").await;
        assert!(
            visitor.address().starts_with("/sign-in"),
            "{}",
            visitor.address()
        );
        visitor.does_not_see("Asked: Why?");
    }
}

#[tokio::test]
async fn nobody_is_asked_nothing() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/staff").await;
    asks(&mut visitor, " \n ").await;
    visitor.sees("Ask something.");
    // The program has the page already, with whatever somebody has written on it.
    assert_eq!(pieces(&mut visitor, "+%0D%0A+").await, "");
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn a_question_can_be_answered_without_the_assistant() {
    let (api, server) = practice().await;
    for has_the_program in [true, false] {
        let mut visitor = server.signed_in("clinician");
        if has_the_program {
            visitor.takes_pieces();
        }
        visitor.open("/portal").await;
        asks(&mut visitor, "Is this normal?").await;
        visitor.sees("Asked: Is this normal? Redirected");
        visitor.sees("Now: Redirected");
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn the_question_is_on_the_page_before_the_api_has_said_anything() {
    let (api, server) = practice().await;
    // That it begins is nothing new on the page.
    says(
        &api,
        &[
            started(),
            failed("AGENT_QUOTA_EXCEEDED"),
            finished("failed"),
        ],
    );
    let said = pieces(&mut server.signed_in("clinician"), "Why").await;
    let place = |text: &str| {
        said.find(text)
            .unwrap_or_else(|| panic!("{text} is not in {said}"))
    };
    assert!(place("Asked: Why") < place("It answers"));
    assert!(place("It answers") < place("AGENT_QUOTA_EXCEEDED"));
    // What the page has to look like if somebody stops it, or if the connection breaks, is there as well.
    assert!(place("data-when=\"stopped\"") < place("AGENT_QUOTA_EXCEEDED"));
    assert!(place("data-when=\"lost\"") < place("AGENT_QUOTA_EXCEEDED"));
}

#[tokio::test]
async fn words_are_text_while_they_arrive_as_well() {
    let (api, server) = practice().await;
    // At the end the whole turn is drawn again, so a finished page would not show it.
    let picture = [words("It"), words(" <img"), words(" src=\"/x\">")];
    let end = [sources(&["Visit"]), finished("completed")];
    says(&api, &[picture.as_slice(), &end].concat());
    let said = pieces(&mut server.signed_in("clinician"), "Why").await;
    for added in [" &lt;img", " src=&quot;/x&quot;&gt;"] {
        let piece = format!("data-how=\"append\">{added}</template>");
        assert!(said.contains(&piece), "{piece}: {said}");
    }
    assert!(!said.contains("<img"), "{said}");
}

#[tokio::test]
async fn words_that_change_nothing_about_the_end_are_sent_only_once() {
    let (api, server) = practice().await;
    let mut events = vec![words("It"); 200];
    events.extend([sources(&["Visit"]), finished("completed")]);
    says(&api, &events);
    let said = pieces(&mut server.signed_in("clinician"), "Why").await;
    // The turn and the sentence about it: at the beginning, after the first word and after the records.
    assert!(said.matches("data-when=\"stopped\"").count() <= 6, "{said}");
    assert_eq!(
        said.matches("data-how=\"append\">It</template>").count(),
        199
    );
}
