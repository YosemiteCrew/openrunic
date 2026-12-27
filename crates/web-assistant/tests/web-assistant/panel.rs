//! The panel beside a page: opening it, what it says, asking, and closing it. And the page that it is without the program
//! in the browser.

use std::collections::BTreeSet;

use axum::http::Request;
use openrunic_api_assistant::path::{TOOLS, TURNS};
use openrunic_app_core::testing::{Named, Role};
use serde_json::{Value, json};

use crate::support::{
    CHART, answered, asks, beside_a_page, finished, practice, says, sent, source, sources, tools,
    words,
};

const QUESTION: &str = "Ask about this record";

fn the_panel() -> Named<'static> {
    Role::Complementary.named("Assistant")
}

/// A question can be a long one, and nobody writes it twice because they had to sign in first.
#[tokio::test]
async fn a_question_outlives_the_session_it_was_typed_in() {
    const WORDS: &str = "Which of her medicines are new since the last visit?";
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    let over = json!({ "title": "Unauthorized", "status": 401 });
    api.says("GET", TOOLS, 401, &over);
    api.says("POST", TURNS, 401, &over);
    visitor.fill(QUESTION, WORDS);
    visitor.press("Ask").await;
    visitor.sees("What you typed is still here and is not shown.");
    visitor.does_not_see(WORDS);
    // They sign in again in another tab.
    api.answers("GET", TOOLS, &tools(json!({})));
    says(&api, &answered());
    for (name, value) in server.signed_in("clinician").cookies() {
        visitor.plant(&name, &value);
    }
    visitor.press("Send it again").await;
    assert_eq!(api.took("POST", TURNS).json()["message"], WORDS);
    visitor.sees(WORDS);
}

/// The one in the top bar.
fn the_button() -> Named<'static> {
    Role::Button.named("Assistant")
}

fn the_cross() -> Named<'static> {
    Role::Button.named("Close the assistant")
}

#[tokio::test]
async fn a_practice_without_an_assistant_sees_nothing_of_it() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    let page = sent(&mut visitor, "/day", None).await;
    assert!(page.contains("assistant-opener"), "{page}");
    for (status, answer) in [
        (404, json!({ "title": "Not found", "status": 404 })),
        (403, json!({ "title": "Forbidden", "status": 403 })),
        (500, json!({ "title": "It broke", "status": 500 })),
        (200, json!({ "tools": "are not what they were" })),
    ] {
        api.says("GET", TOOLS, status, &answer);
        // Not even an empty place, or a word that somebody could wonder about.
        let page = sent(&mut visitor, "/day", None).await;
        assert!(
            !page.to_lowercase().contains("assistant"),
            "{status}: {page}"
        );
        assert!(
            page.contains("What this page is about."),
            "{status}: {page}"
        );
    }
    api.says(
        "GET",
        TOOLS,
        404,
        &json!({ "title": "Not found", "status": 404 }),
    );
    visitor.open("/assistant").await;
    assert_eq!(visitor.status(), 404);
    visitor.does_not_see(QUESTION);
}

#[tokio::test]
async fn the_panel_opens_beside_the_page_and_says_what_it_is() {
    let (_, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    visitor.open("/day").await;
    let launcher = visitor.find(the_button());
    assert_eq!(launcher.attribute("aria-expanded"), Some("false"));
    assert_eq!(launcher.attribute("aria-controls"), None);
    visitor.finds_no(the_panel());
    visitor.press(the_button()).await;
    let launcher = visitor.find(the_button());
    assert_eq!(launcher.attribute("aria-expanded"), Some("true"));
    let panel = visitor.find(the_panel());
    assert_eq!(launcher.attribute("aria-controls"), panel.attribute("id"));
    panel.says("Documentation support. It finds what is already in the record");
    panel.says(
        "Answers come from small-model at 127.0.0.1. Nothing you type here leaves this deployment.",
    );
    panel.says("What it can reach here (2)");
    panel.says("Ask about the record in front of you.");
    // There is no chart, so nothing is said about one.
    visitor.does_not_see("Questions are about the chart you have open.");
    // Whoever has opened it wants to write, and the page beside it is still there.
    assert_eq!(
        visitor.focus().map(|field| field.name()).as_deref(),
        Some(QUESTION)
    );
    visitor.sees("What this page is about.");
    visitor.press("What it can reach here (2)").await;
    visitor.sees("Search the notes of a chart");
    visitor.press(the_cross()).await;
    visitor.finds_no(the_panel());
    assert_eq!(
        visitor.find(the_button()).attribute("aria-expanded"),
        Some("false")
    );
}

#[tokio::test]
async fn the_button_closes_the_panel_as_well_and_the_palette_only_opens_it() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    visitor.open("/day").await;
    visitor.press(Role::Option.named("Ask the assistant")).await;
    visitor.fill(QUESTION, "Why?");
    let asked = api.asked().len();
    // Whoever chooses it once more has the panel already, and nothing in it is lost.
    visitor.press(Role::Option.named("Ask the assistant")).await;
    assert_eq!(api.asked().len(), asked);
    assert_eq!(visitor.find(Role::TextBox.named(QUESTION)).value(), "Why?");
    visitor.press(the_button()).await;
    visitor.finds_no(the_panel());
}

#[tokio::test]
async fn whoever_types_reads_first_where_the_question_goes() {
    let (api, server) = practice().await;
    for (leaves, says) in [
        (
            true,
            "What you type here leaves this deployment and is sent to that endpoint.",
        ),
        (false, "Nothing you type here leaves this deployment."),
    ] {
        api.answers(
            "GET",
            TOOLS,
            &tools(json!({ "model": {
                "modelId": "large-model",
                "endpointHost": "models.example.org",
                "remote": true,
                "dataLeavesDeployment": leaves,
            }})),
        );
        let visitor = beside_a_page(&server, "/day").await;
        let panel = visitor.find(the_panel()).text();
        let place = |text: &str| {
            panel
                .find(text)
                .unwrap_or_else(|| panic!("{text} not in {panel}"))
        };
        let source = place("Answers come from large-model at models.example.org.");
        assert!(source < place(says) && place(says) < place(QUESTION));
    }
}

#[tokio::test]
async fn the_api_is_told_which_chart_is_open() {
    let (api, server) = practice().await;
    let chart = format!("/patients/{CHART}");
    for (address, chart) in [
        (chart.clone(), Some(CHART)),
        (format!("{chart}/insurance"), Some(CHART)),
        // The address of a visit says nothing about whose it is, and nobody guesses.
        (format!("/encounters/{CHART}"), None),
        ("/patients/new".to_owned(), None),
        ("/day".to_owned(), None),
    ] {
        let mut visitor = beside_a_page(&server, &address).await;
        let is_said = visitor
            .text()
            .contains("Questions are about the chart you have open. Answers use only records that you are allowed to see.");
        assert_eq!(is_said, chart.is_some(), "{address}");
        asks(&api, &mut visitor, "Why?", &answered()).await;
        let asked = api.took("POST", TURNS).json();
        let named = asked
            .get("chartPatientId")
            .map(|chart| chart.as_str().unwrap());
        assert_eq!(named, chart, "{address}");
        // Nobody can have the assistant change anything.
        assert_eq!(asked["mode"], "read", "{address}");
    }
}

#[tokio::test]
async fn the_conversation_is_there_again_when_the_panel_is_opened_once_more() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    asks(&api, &mut visitor, "Why?", &answered()).await;
    visitor.sees("The knee was swollen.");
    visitor.press(the_cross()).await;
    visitor.finds_no(the_panel());
    visitor.does_not_see("The knee was swollen.");
    visitor.press(the_button()).await;
    visitor
        .find(the_panel())
        .says("You asked: Why? The knee was swollen.");
    asks(&api, &mut visitor, "And then?", &answered()).await;
    assert_eq!(api.took("POST", TURNS).json()["turnIndex"], 1);
    visitor
        .find(the_panel())
        .says("You asked: And then? The knee was swollen.");
    // The invitation is for a conversation that has not begun.
    visitor.does_not_see("Ask about the record in front of you.");
}

#[tokio::test]
async fn a_closed_panel_has_no_microphone_and_no_voice_and_keeps_what_was_typed() {
    let (_, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    let about = format!("chart={CHART}");
    let open = sent(&mut visitor, "/assistant/open", Some(&about)).await;
    let closed = sent(&mut visitor, "/assistant/close", Some(&about)).await;
    for control in ["data-dictate", "data-read-aloud", "data-panel", "autofocus"] {
        assert!(open.contains(control), "{control}: {open}");
        assert!(!closed.contains(control), "{control}: {closed}");
    }
    let panel = "<aside class=\"or-assistant\" id=\"or-assistant-panel\" hidden>";
    assert!(closed.contains(panel), "{closed}");
    // The program leaves a field alone that is there before and after, in a form about the same chart.
    for said in [open, closed] {
        let (_, form) = said.split_once("<form id=\"assistant-composer\"").unwrap();
        let (form, _) = form.split_once("</form>").unwrap();
        assert!(form.contains("name=\"question\""), "{form}");
        assert!(
            form.contains(&format!("name=\"chart\" value=\"{CHART}\"")),
            "{form}"
        );
    }
}

#[tokio::test]
async fn whoever_closes_the_panel_when_the_program_is_gone_gets_the_page() {
    let (_, server) = practice().await;
    let request = Request::post("/assistant/close")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded");
    let request = request.body(format!("chart={CHART}")).unwrap();
    let answer = server.signed_in("clinician").send(request).await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    assert!(page.contains("<div class=\"or-assistant-page\">"), "{page}");
    assert!(
        page.contains(&format!("name=\"chart\" value=\"{CHART}\"")),
        "{page}"
    );
}

#[tokio::test]
async fn what_is_open_belongs_to_the_screen_that_it_was_opened_on() {
    let (_, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    for (address, screen) in [("/day", "/day"), ("/encounters/1", "/encounters/1")] {
        let page = sent(&mut visitor, address, None).await;
        for what in ["opener", "place"] {
            let outer = format!("id=\"assistant-{what}-beside-{screen}\" data-keep>");
            assert!(page.contains(&outer), "{outer}: {page}");
        }
    }
}

#[tokio::test]
async fn without_the_program_the_assistant_is_a_page_of_its_own() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open(&format!("/patients/{CHART}")).await;
    visitor.press(the_button()).await;
    visitor.find(Role::Heading.named("Assistant"));
    visitor.sees("Questions are about the chart you have open. Answers use only records that you are allowed to see.");
    visitor.finds_no(the_button());
    visitor.finds_no(Role::Option.named("Ask the assistant"));
    asks(&api, &mut visitor, "Why?", &answered()).await;
    visitor.sees("You asked: Why? The knee was swollen.");
    visitor.sees("Answer ready, drawn from 1 record.");
    assert_eq!(api.took("POST", TURNS).json()["chartPatientId"], CHART);
    // The next question is about the same chart, and says that it is the second one.
    asks(&api, &mut visitor, "And then?", &answered()).await;
    let asked = api.took("POST", TURNS).json();
    assert_eq!(
        (&asked["chartPatientId"], &asked["turnIndex"]),
        (&json!(CHART), &json!(1))
    );
}

#[tokio::test]
async fn the_page_of_the_assistant_can_be_opened_by_its_address() {
    let (_, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/assistant").await;
    visitor.sees("Ask about the record in front of you.");
    visitor.does_not_see("Questions are about the chart you have open. Answers use only records that you are allowed to see.");
    visitor.open(&format!("/assistant?chart={CHART}")).await;
    visitor.sees("Questions are about the chart you have open. Answers use only records that you are allowed to see.");
    visitor.press(Role::Button.named("Ask")).await;
    visitor.sees("Ask about the record in front of you.");
}

#[tokio::test]
async fn somebody_can_stop_an_answer_and_keeps_what_was_said_until_then() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    let visit = source("Encounter", CHART, "of 4 August 2026");
    let answer = [
        sources(&[visit.clone(), visit]),
        words("The knee was swollen. It"),
        words(" was warm as well."),
        finished("completed"),
    ];
    visitor.stops_at("The knee was swollen. It");
    asks(&api, &mut visitor, "Why?", &answer).await;
    let panel = visitor.find(the_panel());
    panel.says("The knee was swollen. Drawn from");
    panel.says("You stopped this answer.");
    panel.says("Stopped. Partial answer, drawn from 2 records.");
    visitor.does_not_see("It was warm");
    visitor.does_not_see("Still answering.");
}

#[tokio::test]
async fn the_field_is_empty_and_can_be_used_while_an_answer_arrives() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    asks(&api, &mut visitor, "Why?", &answered()).await;
    let field = visitor.find(QUESTION);
    assert_eq!(field.value(), "");
    assert!(!field.is_disabled());
    // Nothing that arrives touches the form, so whoever writes the next question meanwhile is not disturbed.
    let said = sent(&mut visitor, "/assistant", Some("question=Why")).await;
    let places: BTreeSet<_> = said
        .split("data-into=\"#")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    let conversation =
        ["intro", "next", "said", "turn-0", "turns"].map(|place| format!("assistant-{place}"));
    assert!(places.into_iter().eq(conversation.iter()), "{said}");
    // The program shows the button that stops an answer as long as one arrives.
    let open = sent(&mut visitor, "/assistant/open", Some("")).await;
    let (before, _) = open.split_once(" data-stop").unwrap();
    let (_, stop) = open.split_at(before.rfind("<button").unwrap());
    let (stop, _) = stop.split_once("</button>").unwrap();
    assert!(
        stop.contains("type=\"button\"") && stop.contains(" hidden"),
        "{stop}"
    );
    assert!(stop.ends_with("Stop"), "{stop}");
}

#[tokio::test]
async fn an_api_that_has_gone_away_is_a_failure_in_the_conversation() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    visitor.fill(QUESTION, "Why?");
    api.says(
        "POST",
        TURNS,
        503,
        &json!({ "title": "Not now", "status": 503 }),
    );
    visitor.press(Role::Button.named("Ask")).await;
    let panel = visitor.find(the_panel());
    panel.says("You asked: Why?");
    panel.says("The assistant could not be reached");
    panel.says("The assistant could not answer.");
    // Whoever wants to can ask again.
    asks(&api, &mut visitor, "Why?", &answered()).await;
    visitor.find(the_panel()).says("The knee was swollen.");
}

#[tokio::test]
async fn an_assistant_that_was_taken_away_meanwhile_is_not_there() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/day").await;
    api.says(
        "GET",
        TOOLS,
        404,
        &json!({ "title": "Not found", "status": 404 }),
    );
    visitor.press(the_button()).await;
    assert_eq!(visitor.status(), 404);
    visitor.finds_no(the_panel());
}

#[tokio::test]
async fn a_question_that_a_browser_makes_up_is_not_asked() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = server.signed_in("clinician");
    for body in ["question=Why&chart=somebody", "question=Why&turn=-1"] {
        let page = sent(&mut visitor, "/assistant", Some(body)).await;
        assert!(!page.contains("The knee was swollen."), "{body}: {page}");
    }
    let asked = api.asked();
    let turns: Vec<Value> = asked
        .iter()
        .filter(|asked| asked.address == TURNS)
        .map(|asked| asked.json())
        .collect();
    assert!(turns.is_empty(), "{turns:?}");
}
