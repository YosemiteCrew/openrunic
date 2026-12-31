//! What stands in a turn: what was looked for, the answer, the records behind it, and what is said when there is none.

use openrunic_app_core::testing::{Element, Role};
use serde_json::{Value, json};

use crate::support::{
    after, answered, asks, deferred, failed, finished, last_turn, links, practice, proposal, says,
    sent, source, sources, step, testina, words,
};

#[tokio::test]
async fn every_record_leads_to_the_section_that_has_it() {
    let events = [
        words("This is what there is."),
        sources(&[
            source("Condition", "Asthma"),
            source("Medicine", "Salbutamol"),
            source("Allergy", "Latex"),
            source("Vaccination", "Tetanus"),
            source("Appointment", "Follow-up"),
            source("Bill", "Visit of 4 August 2026"),
            source("Measurement", "Height"),
        ]),
        finished("completed"),
    ];
    let visitor = after(&events).await;
    visitor.sees(
        "This is what there is. Where this came from Condition: Asthma - see it in your health record Medicine: \
         Salbutamol - see it in your health record Allergy: Latex - see it in your health record Vaccination: Tetanus \
         - see it in your health record Appointment: Follow-up - see it in your appointments Bill: Visit of 4 August \
         2026 - see it in your bills Record: Height",
    );
    let to = |name: &str, address: &str| (format!("see it in your {name}"), address.to_owned());
    let mut expected = vec![to("health record", "/health-record"); 4];
    expected.push(to("appointments", "/appointments"));
    expected.push(to("bills", "/bills"));
    // What no page of the portal has is named and leads nowhere.
    assert_eq!(links(&visitor), expected);
    visitor.sees("Answer ready, from 7 records.");
    // The number of a record is in no address, and not anywhere else.
    let (api, server) = practice().await;
    says(&api, &events);
    let mut visitor = server.signed_in("patient-portal");
    let said = sent(&mut visitor, "/assistant", Some("question=When")).await;
    assert!(said.contains("Latex") && !said.contains("row-1"), "{said}");
}

#[tokio::test]
async fn what_the_patient_or_somebody_outside_wrote_is_marked() {
    let mut outside = source("Allergy", "Latex");
    outside["untrusted"] = json!(true);
    let own = source("Allergy", "Penicillin");
    let visitor = after(&[
        words("Two."),
        sources(&[outside, own]),
        finished("completed"),
    ])
    .await;
    visitor.sees(
        "Allergy: Latex - see it in your health record Written by you or by someone outside the practice Allergy: \
         Penicillin",
    );
    let marks = visitor.text();
    assert_eq!(marks.matches("Written by you").count(), 1);
}

#[tokio::test]
async fn an_answer_without_its_records_is_not_shown() {
    let visitor = after(&[words("It is on Monday."), finished("completed")]).await;
    visitor.does_not_see("It is on Monday.");
    visitor.sees(
        "The answer came back without the records it was based on, so it is not shown. An answer you cannot check \
         against your own record is not one to rely on. Ask your care team.",
    );
    visitor.sees("No answer is shown.");
    visitor.does_not_see("Where this came from");
    visitor.does_not_see("Answer ready");
}

/// Whoever has read an answer remembers it, also when the page takes it away.
#[tokio::test]
async fn not_a_word_of_an_answer_is_sent_before_its_records() {
    let (api, server) = practice().await;
    let mut visitor = server.signed_in("patient-portal");
    let [begins, done, said, records, end] = answered();
    let first = words("You can take both. ");
    says(&api, &[begins.clone(), first.clone(), end.clone()]);
    let stream = sent(&mut visitor, "/assistant", Some("question=Both")).await;
    assert!(!stream.contains("You can take both."), "{stream}");
    assert!(stream.contains("so it is not shown"), "{stream}");

    says(
        &api,
        &[begins, first, done, said, records, words(" It"), end],
    );
    let stream = sent(&mut visitor, "/assistant", Some("question=When")).await;
    let begins = stream.find("You can take both. Your next appointment is a follow-up.");
    let begins = begins.expect("the whole of it is there in the end");
    let piece = stream[begins..].split("</template>").next().unwrap();
    assert!(piece.contains("Where this came from"), "{piece}");
    // Until then the page says that somebody is at work.
    let (before, _) = stream.split_at(begins);
    assert!(before.contains("Still looking."), "{before}");
}

/// It has arrived, and perhaps it is right. What stands there with "that did not work" below it would still be read.
#[tokio::test]
async fn nothing_is_left_of_an_answer_that_has_failed() {
    let [_, done, said, records, _] = answered();
    for (end, says) in [
        (
            vec![failed("AGENT_COMPARTMENT_VIOLATION"), finished("failed")],
            "Something came back that was not from your record, so the answer was thrown away and nothing is shown. \
             Please tell your care team you saw this.",
        ),
        (vec![], "The assistant could not be reached."),
    ] {
        let events = [vec![done.clone(), said.clone(), records.clone()], end].concat();
        let visitor = after(&events).await;
        visitor.find(Role::Alert).says(says);
        visitor.does_not_see("Your next appointment is a follow-up.");
        visitor.does_not_see("Where this came from");
        visitor.sees("No answer came back.");
        visitor.sees("Reading your appointments, done");
    }
}

/// The API calls a bill by nothing but its day, in English. What is no such day stands as it came.
#[tokio::test]
async fn a_bill_is_called_by_its_day_in_the_language_of_the_page() {
    let (api, server) = practice().await;
    let (issued, unknown) = ("Bill dated 2026-06-15", "Bill dated in June");
    let bills = sources(&[source("Bill", issued), source("Bill", unknown)]);
    says(&api, &[words("Two."), bills, finished("completed")]);
    let mut visitor = server.signed_in("patient-portal");
    for (language, field, ask, shown) in [
        (
            "en",
            "Your question",
            "Ask",
            "Bill: dated 15 Jun 2026 - see it in your bills Bill: Bill dated in June - see it in your bills",
        ),
        (
            "es",
            "Su pregunta",
            "Preguntar",
            "Factura: del 15 jun 2026 - verlo en sus facturas Factura: Bill dated in June - verlo en sus facturas",
        ),
    ] {
        visitor.reads(language);
        visitor.open("/assistant").await;
        visitor.fill(field, "?");
        visitor.press(Role::Button.named(ask)).await;
        visitor.sees(shown);
    }
}

/// No tool of a patient's assistant changes anything. If one did, somebody has to hear of it who can look into it.
#[tokio::test]
async fn a_change_to_the_record_is_a_failure_and_never_something_to_approve() {
    let visitor = after(&[proposal(), finished("completed")]).await;
    visitor.find(Role::Alert).says(
        "Something came back that this page will not show you. Nothing in your record has changed. Please tell your \
         care team you saw this.",
    );
    visitor.does_not_see("A new appointment");
    visitor.does_not_see("On Monday");
    visitor.sees("No answer is shown.");
}

#[tokio::test]
async fn a_step_says_whether_it_is_over() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = server.signed_in("patient-portal");
    let said = sent(&mut visitor, "/assistant", Some("question=When")).await;
    let runs = said.find("Reading your appointments, still going").unwrap();
    let over = said.find("Reading your appointments, done").unwrap();
    assert!(runs < over, "{said}");
    let visitor = after(&answered()).await;
    visitor.sees("Reading your appointments, done Your next appointment is a follow-up.");
    visitor.does_not_see("still going");
    // Nothing runs any more in a turn that is over, however it ended.
    let visitor = after(&[step("active"), finished("failed")]).await;
    visitor.sees("Reading your appointments, not finished");
    visitor.does_not_see("still going");
}

#[tokio::test]
async fn what_the_assistant_did_not_do_is_said_beside_its_answer() {
    let [_, _, said, records, end] = answered();
    let reason = "it looks one year ahead.";
    let visitor = after(&[said, records, deferred(reason), end]).await;
    visitor.sees(
        "Your next appointment is a follow-up. The assistant did not go ahead with part of this: it looks one year \
         ahead.",
    );
    // The name of a tool says nothing to a patient.
    visitor.does_not_see("visits.list");
    assert_eq!(
        links(&visitor).last().unwrap(),
        &("Write to your care team".to_owned(), "/messages".to_owned())
    );
}

#[tokio::test]
async fn whatever_goes_wrong_is_said_in_words_of_the_page() {
    for (code, sentence) in [
        (
            "AGENT_UPSTREAM_UNREACHABLE",
            "The service that writes these answers did not reply, so there is no answer. Nothing else in the portal \
             depends on it.",
        ),
        (
            "AGENT_QUOTA_EXCEEDED",
            "The assistant has been used as much as your practice allows for now. Everything else in the portal still \
             works.",
        ),
        (
            "AGENT_TURN_LIMIT",
            "That was more than the assistant can do at once, so there is no answer. Ask for one thing at a time. If \
             that does not help, open this page again and ask there.",
        ),
        (
            "AGENT_SCOPE_DENIED",
            "The assistant asked for something it is not allowed to look at. It was refused and nothing was read.",
        ),
        (
            "AGENT_COMPARTMENT_VIOLATION",
            "Something came back that was not from your record, so the answer was thrown away and nothing is shown.",
        ),
        (
            "AGENT_RESPONSE_INVALID",
            "The answer came back in a shape this page could not read, so nothing is shown rather than a guess at it.",
        ),
        (
            "AGENT_TOOL_FAILED",
            "Your record could not be read just now. Try again in a moment.",
        ),
        (
            "SOMETHING_NEW",
            "That did not work. Nothing in your record has changed, and the rest of the portal is fine.",
        ),
    ] {
        let visitor = after(&[failed(code), finished("failed")]).await;
        visitor.find(Role::Alert).says(sentence);
        visitor.sees("No answer came back.");
        visitor.does_not_see(code);
        visitor.does_not_see("In the words of the API.");
    }
}

/// An assistant that is refused something asks again, and each time the API says so.
#[tokio::test]
async fn what_goes_wrong_several_times_is_said_once() {
    let events = [
        failed("AGENT_SCOPE_DENIED"),
        failed("AGENT_TOOL_FAILED"),
        failed("AGENT_SCOPE_DENIED"),
        failed("AGENT_TURN_LIMIT"),
        finished("failed"),
    ];
    let visitor = after(&events).await;
    let alerts = visitor.all(Role::Alert);
    let alerts: Vec<_> = alerts.iter().map(Element::text).collect();
    assert_eq!(alerts.len(), 3, "{alerts:?}");
    assert!(
        alerts[0].starts_with("The assistant asked for something it is not allowed to look at.")
    );
    assert!(alerts[1].starts_with("Your record could not be read just now."));
    assert!(alerts[2].starts_with("That was more than the assistant can do at once"));
}

/// Somebody who has asked and finds nothing below it would go on waiting.
#[tokio::test]
async fn a_turn_without_a_word_in_it_says_that_there_is_no_answer() {
    let [_, done, _, records, end] = answered();
    for events in [&[end.clone()][..], &[done, records, end.clone()]] {
        let turn = last_turn(&after(events).await);
        assert!(turn.contains(" No answer came back. "), "{turn}");
    }
    // What has another reason says that one and nothing else.
    for reason in [proposal(), deferred("it may not")] {
        let turn = last_turn(&after(&[reason, end.clone()]).await);
        assert!(!turn.contains("No answer came back."), "{turn}");
    }
}

/// Everything that is no answer, or not all of one, leads to the same people in the same words. One that sounded different
/// would tell somebody how worried to be. Nobody has to scroll for what to do when a message takes too long.
#[tokio::test]
async fn every_end_without_an_answer_offers_the_same_way_out() {
    let [_, _, said, records, end] = answered();
    let limit = [failed("AGENT_TURN_LIMIT"), finished("failed")];
    let foreign = [failed("AGENT_COMPARTMENT_VIOLATION"), finished("failed")];
    let part = [said.clone(), records, deferred("it may not"), end.clone()];
    for events in [
        &[said.clone(), end.clone()][..],
        &[end],
        &[said],
        &limit,
        &foreign,
        &[proposal(), finished("completed")],
        &part,
    ] {
        let visitor = after(events).await;
        let turn = last_turn(&visitor);
        let way_out = " Ask your care team. They can see the same record and they can answer questions this page \
                       cannot. Write to your care team. Replies can take a few working days. If you need help now, \
                       call the practice. For a medical emergency, call the emergency services on your local number.";
        assert!(turn.ends_with(way_out), "{turn}");
        assert_eq!(links(&visitor).pop().unwrap().1, "/messages");
    }
    let visitor = after(&answered()).await;
    visitor.does_not_see("They can see the same record");
}

#[tokio::test]
async fn an_answer_has_its_paragraphs_and_nothing_in_it_is_markup() {
    let bad = "<img src=x onerror=alert(1)><script>alert(2)</script>";
    let visitor = after(&[
        json!({ "type": "step", "toolId": "a", "label": bad, "state": "done" }),
        words(bad),
        words("\n\n[link](javascript:alert(3)) **bold**"),
        sources(&[source("Bill", bad), source(bad, bad)]),
        deferred(bad),
        finished("completed"),
    ])
    .await;
    // Each time it is what somebody reads.
    let shown = visitor.text();
    assert_eq!(shown.matches(bad).count(), 5, "{shown}");
    visitor.sees("[link](javascript:alert(3)) **bold**");
    assert!(visitor.all(Role::Image).is_empty());
    let addresses: Vec<_> = links(&visitor).into_iter().map(|link| link.1).collect();
    assert_eq!(addresses, ["/bills", "/messages"]);

    let (api, server) = practice().await;
    says(
        &api,
        &[
            words("One.\n\nTwo."),
            sources(&[source("Bill", "A visit")]),
            finished("completed"),
        ],
    );
    let mut visitor = server.signed_in("patient-portal");
    let said = sent(&mut visitor, "/assistant", Some("question=When")).await;
    let paragraph = |text: &str| format!("<p class=\"portal-assistant__answer\">{text}</p>");
    let both = format!("{}\n\n{}", paragraph("One."), paragraph("Two."));
    assert!(said.contains(&both), "{said}");
    assert!(
        said.contains(" class=\"portal-assistant__question\">"),
        "{said}"
    );
}

#[tokio::test]
async fn whoever_stops_an_answer_keeps_its_whole_sentences() {
    let (api, server) = practice().await;
    let records = sources(&[source("Appointment", "Follow-up")]);
    let answer = [
        records,
        words("It is a follow-up. It"),
        words(" is on Monday."),
        finished("completed"),
    ];
    let mut visitor = testina(&server).await;
    visitor.stops_at("It is a follow-up. It");
    asks(&api, &mut visitor, "When is it?", &answer).await;
    visitor.sees("You asked: When is it? It is a follow-up. Where this came from");
    visitor.sees("Answer ready, from 1 record.");
    visitor.does_not_see("on Monday");
    visitor.does_not_see("Still looking.");

    // Before the records, which come last. That is no answer that has come without them.
    let mut visitor = testina(&server).await;
    visitor.stops_at("Reading your appointments, done");
    asks(&api, &mut visitor, "When is it?", &answered()).await;
    visitor.sees(
        "You stopped this before it was complete, so there is nothing to show. Ask your care team.",
    );
    visitor.sees("No answer is shown.");
    visitor.does_not_see("came back without");
}

/// What a screen reader is told, one after the other.
async fn heard(language: &'static str, question: &str, events: &[Value]) -> Vec<String> {
    let (api, server) = practice().await;
    says(&api, events);
    let mut visitor = server.signed_in("patient-portal");
    visitor.reads(language);
    let said = sent(&mut visitor, "/assistant", Some(question)).await;
    let pieces = said
        .split("<template data-into=\"#assistant-said\" data-how=\"replace\">")
        .skip(1);
    pieces
        .filter_map(|piece| Some(piece.split_once("</template>")?.0.to_owned()))
        .collect()
}

#[tokio::test]
async fn a_screen_reader_hears_that_an_answer_begins_and_how_it_ends() {
    // Nothing before the first question.
    let (_, server) = practice().await;
    testina(&server).await.finds_no(Role::Status);
    let [_, _, said, records, end] = answered();
    let bill = source("Bill", "A visit");
    let two = [said.clone(), sources(&[bill.clone(), bill]), end.clone()];
    let unsourced = [said, end.clone()];
    let not_whole = [failed("SOMETHING_NEW"), finished("failed")];
    for (question, events, english, spanish) in [
        (
            "question=When",
            &answered()[..],
            "Answer ready, from 1 record.",
            "Respuesta lista, de 1 registro.",
        ),
        (
            "question=When",
            &two,
            "Answer ready, from 2 records.",
            "Respuesta lista, de 2 registros.",
        ),
        (
            "question=When",
            &unsourced,
            "No answer is shown.",
            "No se muestra ninguna respuesta.",
        ),
        // There are records and no word about them.
        (
            "question=When",
            &[records, end],
            "No answer is shown.",
            "No se muestra ninguna respuesta.",
        ),
        (
            "question=When",
            &not_whole,
            "No answer came back.",
            "No llegó ninguna respuesta.",
        ),
    ] {
        // Two sentences, and not one for every word that arrives.
        assert_eq!(
            heard("en", question, events).await,
            ["Looking in your record.", english]
        );
        assert_eq!(
            heard("es", question, events).await,
            ["Buscando en su historia clínica.", spanish]
        );
    }
    assert_eq!(
        heard("en", "question=Should+I", &[]).await,
        ["This one is for your care team."]
    );
    assert_eq!(
        heard("es", "question=Should+I", &[]).await,
        ["Esto es para su equipo asistencial."]
    );
}

#[tokio::test]
async fn whoever_reads_the_conversation_is_told_that_it_goes_on() {
    let (api, server) = practice().await;
    says(&api, &answered());
    let mut visitor = server.signed_in("patient-portal");
    let said = sent(&mut visitor, "/assistant", Some("question=When")).await;
    let begun = said.split("<li").nth(1).unwrap();
    assert!(begun.contains("Still looking."), "{begun}");
    // Nobody is sent to somebody else while there may still be an answer.
    assert!(!begun.contains("Ask your care team."), "{begun}");
}
