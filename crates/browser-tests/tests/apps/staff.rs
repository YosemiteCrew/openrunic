//! What goes through the whole staff app and is no act of the day: signing in on the page, and the assistant beside
//! a chart.

use crate::Stage;
use crate::practice::{IN_A_LIST, PATIENT};
use crate::support::{check, has_title, open, tests, visit};
use openrunic_browser_tests::{
    Answer, Failure, Find, Page, Request, StandIn, Test, button, exactly, field, link, matching,
    role, text,
};
use serde_json::json;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

/// Each at every size.
pub fn tests<'a>(stage: &'a Stage<'a>) -> Vec<Test<'a>> {
    tests![
        stage;
        somebody_who_tries_the_demonstration_signs_in_on_the_page_and_out_again,
        the_clinician_asks_the_assistant_and_goes_on_reading_the_chart,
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

/// What the model says once it has looked something up.
const ANSWER: &str = "She is in the list of this practice.";

/// A model that looks for a patient first and then answers.
fn model(request: &Request) -> Answer {
    let (delta, why) = if request.body.contains(r#""role":"tool""#) {
        (json!({ "content": ANSWER }), "stop")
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
    let model = StandIn::start(model)?;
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
