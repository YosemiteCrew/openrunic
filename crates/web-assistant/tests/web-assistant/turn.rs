//! What stands in a turn: the steps, the answer, what it was drawn from, and what went wrong.

use openrunic_app_core::testing::{Role, Visitor};
use serde_json::{Value, json};

use crate::support::{
    CHART, answered, asks, beside_a_page, failed, finished, practice, says, sent, source, sources,
    step, words,
};

/// Somebody who has asked, and got this for an answer.
async fn after(events: &[Value]) -> Visitor {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    asks(&api, &mut visitor, "What about the knee?", events).await;
    visitor
}

#[tokio::test]
async fn every_claim_leads_to_the_record_it_was_drawn_from() {
    let visitor = after(&[
        words("The knee was swollen."),
        sources(&[
            source("Encounter", CHART, "of 4 August 2026"),
            source("Patient", CHART, "Avery Quill"),
            source("Claim", CHART, "over 120.00"),
            source("ClinicalNote", CHART, "from the front desk"),
            source("ClinicalNote", "note-7", "Progress note"),
            source("DiagnosticReport", "report-3", "X-ray of the knee"),
            source("ProblemList", "list-2", "of 1 August 2026"),
            source("User", "user-3", "Boris Testberg"),
            source("Appointment", CHART, "on Monday"),
            // An address is made of an identifier and of nothing else.
            source("Patient", "../admin?a=b", "of somebody"),
        ]),
        finished("completed"),
    ])
    .await;
    visitor.sees("You asked: What about the knee? The knee was swollen. Drawn from");
    for (name, address) in [
        ("Note from the front desk", "/encounters/"),
        ("Patient Avery Quill", "/patients/"),
        ("Claim over 120.00", "/billing/claims?claim="),
    ] {
        let link = visitor.find(Role::Link.named(name));
        let address = format!("{address}{CHART}");
        assert_eq!(link.attribute("href"), Some(address.as_str()));
    }
    assert_eq!(links(&visitor), 3);
    // What has no page of its own is named with its number. The page of a visit is the one of its note.
    visitor.sees(&format!("Encounter of 4 August 2026 {CHART}"));
    visitor.sees("Note Progress note note-7");
    visitor.sees("Result X-ray of the knee report-3");
    visitor.sees("Problem list of 1 August 2026 list-2");
    visitor.sees("Colleague Boris Testberg user-3");
    visitor.sees(&format!("Appointment on Monday {CHART}"));
    visitor.sees("Patient of somebody ../admin?a=b");
    visitor.sees("Answer ready, drawn from 10 records.");
}

#[tokio::test]
async fn what_somebody_outside_wrote_is_marked() {
    let mut note = source("ClinicalNote", "note-7", "From the patient");
    note["untrusted"] = json!(true);
    let own = source("ClinicalNote", "note-8", "From the practice");
    let visitor = after(&[words("Yes."), sources(&[note, own]), finished("completed")]).await;
    visitor.sees("Note From the patient note-7 Patient-written or outside text Note From the practice note-8");
    assert_eq!(
        visitor
            .text()
            .matches("Patient-written or outside text")
            .count(),
        1
    );
}

#[tokio::test]
async fn an_answer_without_its_records_is_not_shown_and_the_page_says_why() {
    let visitor = after(&[words("It was a cold."), finished("completed")]).await;
    visitor.does_not_see("It was a cold.");
    visitor.sees("The answer arrived without the records it was drawn from, so it is not shown.");
    visitor.sees("No answer is shown, because it arrived without its sources.");
    visitor.does_not_see("Drawn from");
}

#[tokio::test]
async fn nothing_that_a_model_wrote_is_markup() {
    let bad = "<img src=x onerror=alert(1)><script>alert(2)</script>";
    let visitor = after(&[
        json!({ "type": "step", "toolId": "a", "label": bad, "state": "done" }),
        words(bad),
        words("\n\n[link](javascript:alert(3)) **bold**"),
        sources(&[source(bad, bad, bad)]),
        json!({ "type": "deferred", "toolId": bad, "reason": bad }),
        failed("SOMETHING_NEW", bad),
        proposal(bad, true),
        finished("completed"),
    ])
    .await;
    // Each time it is what somebody reads.
    let shown = visitor.text();
    assert!(shown.matches(bad).count() >= 9, "{shown}");
    visitor.sees("[link](javascript:alert(3)) **bold**");
    assert!(visitor.all(Role::Image).is_empty());
    assert_eq!(links(&visitor), 0);
}

/// How many links there are besides the one that every page begins with.
fn links(visitor: &Visitor) -> usize {
    let all = visitor.all(Role::Link);
    all.iter()
        .filter(|link| link.text() != "Skip to content")
        .count()
}

fn proposal(text: &str, is_from_outside: bool) -> Value {
    json!({
        "type": "proposal",
        "proposalId": CHART,
        "toolId": "note.draft",
        "proposal": {
            "kind": "note.draft",
            "effect": [{ "label": text, "value": text }],
            "affects": [],
            "commit": { "method": "POST", "path": "/bff/v0/notes", "body": {} },
            "derivedFromUntrusted": is_from_outside,
        },
        "approvalSignature": "signed",
    })
}

#[tokio::test]
async fn a_draft_says_that_nothing_was_saved_and_has_nothing_to_press() {
    let before = after(&[finished("completed")]).await;
    let visitor = after(&[
        proposal("Recheck in two weeks", true),
        finished("completed"),
    ])
    .await;
    visitor.sees("Draft - nothing has been saved Recheck in two weeks Recheck in two weeks");
    visitor.sees("openrunic does not save anything the assistant drafts.");
    visitor.sees("Based partly on patient-written or outside text.");
    let own = after(&[
        proposal("Recheck in two weeks", false),
        finished("completed"),
    ])
    .await;
    own.sees("Draft - nothing has been saved");
    own.does_not_see("Based partly on patient-written or outside text.");
    let buttons = |visitor: &Visitor| visitor.all(Role::Button).len();
    assert_eq!(buttons(&visitor), buttons(&before));
}

#[tokio::test]
async fn a_step_says_whether_it_is_over() {
    let (api, server) = practice().await;
    let events = [
        step("active"),
        words("It"),
        step("done"),
        finished("completed"),
    ];
    says(&api, &events);
    let said = sent(
        &mut server.signed_in("clinician"),
        "/assistant",
        Some("question=Why"),
    )
    .await;
    let place = |words: &str| {
        said.find(words)
            .unwrap_or_else(|| panic!("{words}: {said}"))
    };
    assert!(place("Searching the notes - running") < place("Searching the notes - done"));
    let visitor = after(&events).await;
    visitor.sees("Searching the notes - done");
    // Nothing runs any more once the turn has ended, however it did.
    let visitor = after(&[step("active"), finished("failed")]).await;
    visitor.sees("Searching the notes - not finished");
    visitor.does_not_see("Searching the notes - running");
}

#[tokio::test]
async fn an_assistant_that_has_said_nothing_has_no_answer_ready() {
    let visit = source("Encounter", CHART, "of 4 August 2026");
    let visitor = after(&[sources(&[visit]), finished("completed")]).await;
    visitor.sees("The assistant ended without an answer.");
    visitor.sees("The assistant could not answer.");
    visitor.does_not_see("Answer ready");
    // Something else in the turn says why, and then this says no more.
    let deferred = json!({ "type": "deferred", "toolId": "order.sign", "reason": "it may not" });
    let visitor = after(&[deferred, finished("completed")]).await;
    visitor.sees("The assistant did not go ahead with order.sign: it may not");
    visitor.does_not_see("The assistant ended without an answer.");
}

#[tokio::test]
async fn what_the_assistant_left_to_a_person_is_said() {
    let deferred =
        json!({ "type": "deferred", "toolId": "order.sign", "reason": "a person signs orders" });
    let visitor = after(&[deferred, finished("completed")]).await;
    visitor.sees("The assistant did not go ahead with order.sign: a person signs orders");
}

#[tokio::test]
async fn whatever_goes_wrong_is_said_with_what_still_works() {
    for (code, title, message) in [
        (
            "AGENT_TRANSPORT_FAILED",
            "The assistant could not be reached",
            "Charts, the schedule and orders are unaffected.",
        ),
        (
            "AGENT_UPSTREAM_UNREACHABLE",
            "The model endpoint did not answer",
            "charts, the schedule and orders all work as normal.",
        ),
        (
            "AGENT_QUOTA_EXCEEDED",
            "The assistant has spent its allowance",
            "Nothing else is affected.",
        ),
        (
            "AGENT_SCOPE_DENIED",
            "The assistant asked for something it does not have",
            "nothing was read.",
        ),
        (
            "AGENT_COMPARTMENT_VIOLATION",
            "The assistant reached outside the open chart",
            "so the turn was stopped and nothing is shown.",
        ),
        (
            "AGENT_RESPONSE_INVALID",
            "The endpoint answered in a shape openrunic could not read",
            "openrunic will not guess at a malformed answer.",
        ),
    ] {
        let visitor = after(&[failed(code, "In the words of the API."), finished("failed")]).await;
        for words in ["Caution", title, message] {
            visitor.sees(words);
        }
        // This code has its own words, and the ones of the API are for a code that has none.
        visitor.does_not_see("In the words of the API.");
        visitor.does_not_see("That did not complete");
        visitor.sees("The assistant could not answer.");
    }
    // Nobody has words for the first one, and the second one stands for so many limits that only the API can say which.
    for code in ["SOMETHING_NEW", "AGENT_TURN_LIMIT"] {
        let visitor = after(&[failed(code, "In the words of the API."), finished("failed")]).await;
        visitor.sees("Caution That did not complete");
        visitor.sees("In the words of the API.");
        visitor.sees("The assistant could not answer.");
    }
}

#[tokio::test]
async fn an_answer_that_is_stopped_too_early_is_not_half_a_sentence() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    let answer = [
        sources(&[source("Encounter", CHART, "of 4 August 2026")]),
        words("The knee was not"),
        words(" swollen."),
        finished("completed"),
    ];
    visitor.stops_at("The knee was not");
    asks(&api, &mut visitor, "Why?", &answer).await;
    visitor.does_not_see("The knee was not");
    visitor.sees("Stopped before the first complete sentence, so there is nothing to show.");
    visitor.sees("Stopped. No answer is shown.");
}

#[tokio::test]
async fn whoever_stops_before_there_is_a_word_does_not_hear_of_an_answer() {
    let (api, server) = practice().await;
    let mut visitor = beside_a_page(&server, "/day").await;
    let visit = source("Encounter", CHART, "of 4 August 2026");
    visitor.stops_at("Searching the notes - done");
    let answer = [
        step("active"),
        step("done"),
        sources(&[visit]),
        words("It"),
        finished("completed"),
    ];
    asks(&api, &mut visitor, "Why?", &answer).await;
    visitor.sees("You stopped this answer.");
    visitor.sees("Stopped. No answer is shown.");
    visitor.does_not_see("Partial answer");
}

#[tokio::test]
async fn a_screen_reader_hears_that_an_answer_begins_and_that_it_ends() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let said = sent(
        &mut server.signed_in("clinician"),
        "/assistant",
        Some("question=Why"),
    )
    .await;
    let heard: Vec<_> = said
        .split("<template data-into=\"#assistant-said\" data-how=\"replace\">")
        .skip(1)
        .filter_map(|rest| rest.split("</template>").next())
        .collect();
    // Two sentences, and not one for every word that arrives.
    assert_eq!(
        heard,
        [
            "The assistant is answering.",
            "Answer ready, drawn from 1 record."
        ]
    );
    // Whoever reads the conversation itself is told that it goes on.
    let turn = said.split("<li").nth(1).unwrap();
    assert!(turn.contains("Still answering."), "{turn}");
}

#[tokio::test]
async fn every_end_of_an_answer_is_said_in_a_sentence_of_its_own() {
    let (api, server) = practice().await;
    let visit = || source("Encounter", CHART, "of 4 August 2026");
    let said = words("The knee was swollen. It");
    let done = finished("completed");
    for (events, is_stopped, sentence) in [
        (
            vec![said.clone(), sources(&[visit()]), done.clone()],
            false,
            "Answer ready, drawn from 1 record.",
        ),
        (
            vec![said.clone(), sources(&[visit(), visit()]), done.clone()],
            false,
            "Answer ready, drawn from 2 records.",
        ),
        (
            vec![said.clone(), done.clone()],
            false,
            "No answer is shown, because it arrived without its sources.",
        ),
        (
            vec![said.clone(), finished("failed")],
            false,
            "The assistant could not answer.",
        ),
        (
            vec![sources(&[visit()]), said.clone(), done.clone()],
            true,
            "Stopped. Partial answer, drawn from 1 record.",
        ),
        (
            vec![sources(&[visit(), visit()]), said.clone(), done.clone()],
            true,
            "Stopped. Partial answer, drawn from 2 records.",
        ),
        (vec![said, done], true, "Stopped. No answer is shown."),
    ] {
        let mut visitor = beside_a_page(&server, "/day").await;
        if is_stopped {
            visitor.stops_at("swollen. It");
        }
        asks(&api, &mut visitor, "Why?", &events).await;
        visitor.sees(sentence);
    }
}
