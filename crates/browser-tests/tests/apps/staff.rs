//! What goes through the whole staff app and is no act of the day: signing in on the page, the assistant beside a
//! chart, two people at one entry of it, and what Enter does with something that is not in a list.

use crate::Stage;
use crate::practice::{IN_A_LIST, PATIENT};
use crate::support::{check, has_title, open, sees_message, tests, visit};
use openrunic_browser_tests::{
    Answer, Failure, Find, Page, Request, StandIn, Test, button, exactly, field, link, matching,
    role, text,
};
use serde_json::json;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::sync::mpsc::channel;

/// Each at every size.
pub fn tests<'a>(stage: &'a Stage<'a>) -> Vec<Test<'a>> {
    tests![
        stage;
        somebody_who_tries_the_demonstration_signs_in_on_the_page_and_out_again,
        the_clinician_asks_the_assistant_and_goes_on_reading_the_chart,
        whoever_comes_second_sees_what_somebody_else_has_changed,
        enter_orders_nothing_that_does_not_say_what_was_typed,
    ]
}

/// Every other test puts a session into the browser. This one gets it as people do.
fn somebody_who_tries_the_demonstration_signs_in_on_the_page_and_out_again(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice_with(&[("OPENRUNIC_DEMO_MODE", "true")])?;
    practice.has_a_visitor(page)?;
    practice.act(page, "Sign in", |page| {
        // Whoever follows a link into the practice comes to it, and has to say first who they are.
        visit(page, "/patients", "Sign in", stage.rules)?;
        page.does_not_see(&link(matching(IN_A_LIST)))?;
        page.press(&button(matching("front-desk")))?;
        page.arrives_at(matching("/patients$"))?;
        page.sees(&link(matching(IN_A_LIST)).first())
    })?;
    practice.act(page, "Sign out", |page| {
        page.press(&button("Sign out"))?;
        page.arrives_at(matching("/sign-in"))?;
        // The next one at this computer presses "Back". A browser likes to show then what it still has.
        page.evaluate("history.back()")?;
        page.arrives_at(matching("/sign-in"))?;
        page.does_not_see(&link(matching(IN_A_LIST)))
    })
}

/// What the model says once it has looked something up, and the question to which it says something else.
const ANSWER: &str = "She is in the list of this practice.";
const NEXT_QUESTION: &str = "And under which name?";
const NEXT_ANSWER: &str = "Under the name of her family.";

/// A model that looks for a patient first and then answers.
fn model(request: &Request) -> Answer {
    let (delta, why) = if request.body.contains(r#""role":"tool""#) {
        let is_next = request.body.contains(NEXT_QUESTION);
        let answer = if is_next { NEXT_ANSWER } else { ANSWER };
        (json!({ "content": answer }), "stop")
    } else {
        let arguments = r#"{"resource":"patient","family":"Patientsson"}"#;
        let search = json!({ "name": "chart_search", "arguments": arguments });
        let call = json!({ "index": 0, "id": "first", "type": "function", "function": search });
        (json!({ "tool_calls": [call] }), "tool_calls")
    };
    let choice = json!({ "index": 0, "delta": delta, "finish_reason": why });
    let piece = json!({ "object": "chat.completion.chunk", "choices": [choice] });
    Answer::Gives {
        status: 200,
        kind: "text/event-stream".to_owned(),
        body: format!("data: {piece}\n\ndata: [DONE]\n\n"),
    }
}

fn has_the_focus(page: &mut Page<'_>, what: &Find) -> Result<(), Failure> {
    let id = page.attribute_of(what, "id")?.unwrap_or_default();
    page.wait_until(&format!("have the focus on {id:?}"), |page| {
        Ok(page.evaluate("document.activeElement.id")? == id.as_str())
    })
}

/// The API, the app and the program in the browser each have a part in it.
fn the_clinician_asks_the_assistant_and_goes_on_reading_the_chart(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let (goes_on, waits) = channel::<()>();
    let model = StandIn::start(move |request| {
        if request.body.contains(NEXT_QUESTION) {
            // It takes until the test has let go of the other end.
            waits.iter().for_each(drop);
        }
        model(request)
    })?;
    let practice = stage.practice_with(&[
        (
            "OPENRUNIC_AGENT_BASE_URL",
            &format!("{}/v1", model.address()),
        ),
        ("OPENRUNIC_AGENT_MODEL", "a-local-model"),
        (
            "OPENRUNIC_AGENT_APPROVAL_SECRET",
            &format!("{:032x}", RandomState::new().hash_one(())),
        ),
    ])?;
    practice.sits_down(page, "clinician")?;
    let panel = role("complementary", "Assistant");
    let question = field("Ask about this record").inside(&panel);
    let answer = text(ANSWER).inside(&panel);
    let opener = button("Assistant");
    practice.act(page, "Ask the assistant beside a chart", |page| {
        open(page, "/patients")?;
        page.press(&link(matching(IN_A_LIST)).first())?;
        has_title(page, PATIENT)?;
        page.does_not_see(&panel)?;
        page.press(&opener)?;
        // Whoever opens it wants to write.
        page.sees(&question)?;
        has_the_focus(page, &question)?;
        page.fill(&question, "Is she a patient here?")?;
        page.press_key("Enter")?;
        page.sees(&answer)?;
        page.sees(&text(exactly("Drawn from")).inside(&panel))?;
        check(page, "Assistant beside a chart", stage.rules)
    })?;
    practice.act(page, "Close it while it answers", |page| {
        let stop = button("Stop").inside(&panel);
        page.fill(&question, NEXT_QUESTION)?;
        page.press_key("Enter")?;
        page.sees(&stop)?;
        page.fill(&question, "And her")?;
        page.press(&button("Close the assistant"))?;
        page.does_not_see(&panel)?;
        page.press(&opener)?;
        page.sees(&answer)?;
        page.sees(&stop)?;
        holds(page, &question, "And her")?;
        drop(goes_on);
        page.sees(&text(NEXT_ANSWER).inside(&panel))?;
        page.does_not_see(&stop)
    })?;
    practice.act(page, "Go on reading with the answer beside it", |page| {
        page.press(&role("tab", matching("^Medications")))?;
        page.arrives_at(matching("medications"))?;
        page.sees(&answer)?;
        page.press(&button("Close the assistant"))?;
        page.does_not_see(&panel)?;
        has_the_focus(page, &opener)
    })?;
    practice.act(page, "Leave the chart", |page| {
        open(page, "/inbox")?;
        page.press(&opener)?;
        page.sees(&question)?;
        // What was said about one record does not stand beside another.
        page.does_not_see(&answer)
    })
}

/// Sends the form of the page with another reaction in it, as another tab would.
const SAVED_ELSEWHERE: &str = r#"(async () => {
    const form = document.querySelector("[name=reactionText]").form;
    const sent = new URLSearchParams(new FormData(form));
    sent.set("reactionText", "Anaphylaxis");
    return (await fetch(form.action, { method: "POST", body: sent })).ok;
})()"#;

/// The server says what stands in a field by then, and the program in the browser has to let go of what stood there.
fn whoever_comes_second_sees_what_somebody_else_has_changed(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    practice.act(page, "Change an entry after somebody else", |page| {
        open(page, "/patients")?;
        page.press(&link(matching(IN_A_LIST)).first())?;
        has_title(page, PATIENT)?;
        page.press(&role("tab", matching("^Allergies")))?;
        page.press(&link("Change Penicillin"))?;
        let (reaction, note) = (field(exactly("Reaction")), field(exactly("Note")));
        page.sees(&reaction)?;
        page.wait_until("save it elsewhere", |page| {
            Ok(page.evaluate(SAVED_ELSEWHERE)? == true)
        })?;
        page.fill(&note, "Her mother was there")?;
        page.tolerates("422")?;
        page.press(&button("Save"))?;
        page.sees(&text(
            "Somebody has changed this entry since you opened it.",
        ))?;
        for (field, says) in [(&reaction, "Anaphylaxis"), (&note, "Her mother was there")] {
            page.wait_until(&format!("say {says:?}"), |page| {
                Ok(page.property_of(field, "value")? == says)
            })?;
        }
        page.press(&button("Save"))?;
        sees_message(page, "Changed")?;
        page.sees(&text(exactly("Her mother was there")))?;
        page.sees(&text(exactly("Anaphylaxis")))
    })
}

/// In the catalogue Enter puts the first order that answers on the list of a patient, and in the palette it does what
/// the first command says.
fn enter_orders_nothing_that_does_not_say_what_was_typed(
    page: &mut Page<'_>,
    stage: &Stage<'_>,
) -> Result<(), Failure> {
    let practice = stage.practice(page, "clinician")?;
    let catalogue = field("Search the order catalogue");
    let palette = field("Search patients, screens and actions");
    let panel = role("region", "Order 1: Basic metabolic panel");
    practice.act(page, "Look for a test that nobody here does", |page| {
        visit(page, "/orders/new", "New order", stage.rules)?;
        page.choose(&field(exactly("Ordering for")), matching(IN_A_LIST))?;
        page.fill(&catalogue, "PSA")?;
        let nothing =
            text(r#"Nothing in the catalogue matches "PSA". Try the test name or its short code."#);
        page.sees(&nothing)?;
        page.press_key("Enter")?;
        page.sees(&text("Nothing drafted yet"))?;
        page.sees(&nothing)?;
        holds(page, &catalogue, "PSA")?;
        // These letters are in "contrast", and no word of any order begins with them.
        page.fill(&catalogue, "AST")?;
        page.sees(&text(r#"Nothing in the catalogue matches "AST"."#))?;
        page.press_key("Enter")?;
        page.sees(&text("Nothing drafted yet"))?;
        holds(page, &catalogue, "AST")
    })?;
    practice.act(page, "Order one by its short name", |page| {
        page.fill(&catalogue, "bmp")?;
        page.press_key("Enter")?;
        page.sees(&panel)?;
        // It is the only one, so nothing came of what was typed before.
        page.does_not_see(&role("region", matching("^Order 2")))?;
        holds(page, &catalogue, "")
    })?;
    practice.act(page, "Look for the same in the palette", |page| {
        page.press_key("Control+k")?;
        // The letters are all in the words of "Order Basic metabolic panel", in this order and with others between them.
        page.fill(&palette, "calcium")?;
        page.sees(&text(r#"Nothing matches "calcium""#))?;
        page.press_key("Enter")?;
        holds(page, &palette, "calcium")?;
        // A screen may be found like that, because all that comes of it is another page.
        page.fill(&palette, "fesh")?;
        page.sees(&role("option", "Fee sheet"))?;
        // The line below says that Escape closes it, and that is so with something in the field as well.
        page.press_key("Escape")?;
        page.does_not_see(&palette)?;
        page.sees(&panel)?;
        page.does_not_see(&role("region", matching("^Order 2")))
    })
}

/// Waits until this is what stands in a field.
fn holds(page: &mut Page<'_>, field: &Find, words: &str) -> Result<(), Failure> {
    page.wait_until(&format!("have {words:?} in the field"), |page| {
        Ok(page.property_of(field, "value")? == words)
    })
}
