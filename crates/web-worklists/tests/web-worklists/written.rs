//! The words behind an item: what was said in a conversation, and what somebody has filled in.

use openrunic_api_core::testing::Person;
use openrunic_api_core::{Actor, DEMO_FACILITY, Principal};
use openrunic_api_forms::path::{complete_submission, definition, submission};
use openrunic_api_inbox::path::{TASKS, complete_task, messages, task, thread};
use openrunic_api_platform::path::user;
use openrunic_app_core::testing::{Element, Role, StandIn};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::Encounter;
use openrunic_database::tables::forms::{FormDefinition, FormSubmission};
use openrunic_database::tables::inbox::{Message, MessageThread, Task, TaskStatus};
use openrunic_database::tables::practice::{Facility, User};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::acting::{ITEMS, alone, changes, row, says_there, talks_with, waits};
use crate::support::{
    Clinic, PATIENT, clinic, colleague, id, item, lists, made_up, problem, rows, stand_in, with,
};

/// The list of what was said in the conversation that is open.
const SAID: &str = "What was said so far";

const CHANGED: &str =
    "This conversation has changed since you opened it, so nothing was sent or closed.";

/// This patient, in the portal.
fn in_the_portal(clinic: &Clinic, patient: Uuid) -> Person<'_> {
    clinic.demo.signed_in(Principal {
        subject: patient.to_string(),
        actor: Actor::Patient,
        own_chart: Some(patient),
        ..clinic.demo.principal("patient-portal")
    })
}

/// The patient of this conversation writes something in it.
async fn writes(clinic: &Clinic, conversation: Uuid, words: &str) {
    let theirs: MessageThread = clinic.one("id", &conversation.to_string()).await;
    let patient = in_the_portal(clinic, theirs.patient_id.unwrap());
    let there = messages(conversation);
    let sent = patient.post(&there, &json!({ "body": words })).await;
    assert_eq!(sent.status, 201, "{}", sent.text());
}

/// The item 20, which asks for an answer in the conversation 70.
fn question() -> Value {
    let about = json!({ "subjectType": "MessageThread", "subjectId": id(70) });
    item(20, "MESSAGE", about)
}

/// The item 20, which says that somebody has sent the form 90 in.
fn sent_in() -> Value {
    let about =
        json!({ "subjectType": "FormSubmission", "subjectId": id(90), "title": "Sleep diary" });
    item(20, "GENERAL", about)
}

/// Tells the API that the form 90 asks for these fields, and which answers there are. `different` is what the record of
/// the answers has in place of what it would have.
fn filled_in(api: &StandIn, fields: Value, answers: Value, different: Value) {
    let day = "2026-08-11T09:00:00.000Z";
    let form = json!({
        "id": id(91), "key": "sleep-diary", "version": 1, "status": "PUBLISHED",
        "title": "Sleep diary", "bindTo": "PORTAL", "definition": { "fields": fields },
        "createdAt": day, "updatedAt": day,
    });
    let sent = json!({
        "id": id(90), "formDefinitionId": id(91), "patientId": PATIENT, "status": "COMPLETED",
        "values": answers, "completedByType": "PATIENT", "completedAt": day, "effectiveAt": day,
        "createdAt": day, "updatedAt": day,
    });
    api.answers("GET", &definition(id(91)), &form);
    api.answers("GET", &submission(id(90)), &with(sent, different));
}

#[tokio::test]
async fn what_a_patient_writes_is_read_in_the_inbox_and_answered_there() {
    let clinic = clinic().await;
    alone(&clinic, "Asks whether to finish the antibiotic course").await;
    let theirs: MessageThread = clinic.one("subject", "Thyroid result").await;
    writes(
        &clinic,
        theirs.id,
        "My hands have been shaking.\nShould I wait?",
    )
    .await;
    let item: Task = clinic.one("subjectId", &theirs.id.to_string()).await;

    let mut visitor = clinic.doctor("/inbox?assignment=mine").await;
    let waiting = row(&visitor, "Thyroid result").unwrap();
    assert!(waiting.ends_with("Mine Reply"), "{waiting}");
    visitor.press("Reply").await;
    let said = rows(&visitor, SAID);
    let [first, second] = &said[..] else {
        panic!("{said:?}");
    };
    assert!(first.starts_with("Adaeze Okafor, MD, "), "{first}");
    assert!(first.contains("Your thyroid result is a little above the usual range."));
    assert!(second.contains("Patientsson, "), "{second}");
    assert!(
        second.ends_with("My hands have been shaking. Should I wait?"),
        "{second}"
    );

    visitor.fill("Message", "Come in today, please.");
    visitor.press("Send reply").await;
    visitor.find(Role::Status).says("Reply sent");
    assert_eq!(row(&visitor, "Thyroid result"), None);
    assert_eq!(clinic.task_now(item.id).await.status, TaskStatus::Done);
}

/// The nurse who answered them last may not open their chart any more, and the doctor who saw them may. One of the two has
/// to find what they write.
#[tokio::test]
async fn what_somebody_writes_after_more_than_a_year_is_read_by_whoever_may_open_their_chart() {
    let clinic = clinic().await;
    let gone = clinic.long_gone().await;
    let of = async |email: &str| clinic.demo.id_of::<User>("email", email).await.unwrap();
    let visit = json!({
        "patientId": gone,
        "facilityId": clinic.demo.id_of::<Facility>("name", DEMO_FACILITY).await.unwrap(),
        "providerId": of("a.okafor@demo.invalid").await,
        "startedAt": "2025-11-21T09:00:00.000Z",
    });
    let _: Encounter = clinic.demo.insert(&visit).await.unwrap();
    let theirs = json!({ "kind": "PATIENT", "patientId": gone, "subject": "After my visit" });
    let theirs: MessageThread = clinic.demo.insert(&theirs).await.unwrap();
    let answer = json!({
        "threadId": theirs.id, "patientId": gone, "senderType": "USER", "body": "All is well.",
        "senderUserId": of("p.nurseman@demo.invalid").await, "sentAt": "2025-12-01T09:00:00.000Z",
    });
    let _: Message = clinic.demo.insert(&answer).await.unwrap();
    writes(&clinic, theirs.id, "My chest hurts again.").await;

    let item: Task = clinic.one("subjectId", &theirs.id.to_string()).await;
    let visitor = clinic.doctor(&format!("/inbox?reply={}", item.id)).await;
    let dialog = visitor.find(Role::Dialog.named("Reply to Exampla Newcomer"));
    dialog.says("My chest hurts again.");
}

#[tokio::test]
async fn what_a_patient_sends_in_is_read_in_the_inbox_and_closed_there() {
    let clinic = clinic().await;
    let form: FormDefinition = clinic.one("key", "thyroid-review").await;
    let begun: FormSubmission = clinic.one("formDefinitionId", &form.id.to_string()).await;
    let patient = in_the_portal(&clinic, begun.patient_id);
    let answers = json!({ "tiredness": "some-days", "missedDoses": true, "anythingElse": "My neck is swollen." });
    let kept = patient
        .patch(&submission(begun.id), &json!({ "values": answers }))
        .await;
    assert_eq!(kept.status, 200, "{}", kept.text());
    let sent = patient
        .post(&complete_submission(begun.id), &json!({}))
        .await;
    assert_eq!(sent.status, 200, "{}", sent.text());
    let item: Task = clinic.one("subjectId", &begun.id.to_string()).await;

    let mut visitor = clinic.doctor("/inbox?stream=tasks").await;
    let waiting = row(&visitor, &form.title).unwrap();
    assert!(
        waiting.ends_with("Team pool Read answers Assign to me"),
        "{waiting}"
    );
    visitor.press("Read answers").await;
    let dialog = visitor.find(Role::Dialog.named(&form.title));
    dialog.says("Patientsson. Sent in ");
    for said in [
        "How often have you felt unusually tired in the last two weeks? Some days",
        "Have you missed any doses of levothyroxine? Yes",
        "Is there anything else you want to raise at the appointment? My neck is swollen.",
    ] {
        dialog.says(said);
    }
    visitor.press("Mark done").await;
    assert_eq!(visitor.address(), "/inbox?stream=tasks");
    visitor.find(Role::Status).says("Task closed");
    assert_eq!(row(&visitor, &form.title), None);
    assert_eq!(clinic.task_now(item.id).await.status, TaskStatus::Done);
}

/// With the item the only sign of what a patient has written in the meantime would be gone.
#[tokio::test]
async fn what_a_patient_writes_in_the_meantime_is_read_before_the_item_goes_away() {
    let clinic = clinic().await;
    let title = "Asks whether to finish the antibiotic course";
    let question: Task = clinic.one("title", title).await;
    let conversation = question.subject_id.unwrap();
    let everything = Filter::default().is("threadId", conversation);
    let mut visitor = clinic
        .doctor(&format!("/inbox?reply={}", question.id))
        .await;
    for (typed, button, words) in [
        (
            "Finish the course, please.",
            "Send reply",
            "I have a rash since this morning.",
        ),
        ("", "Mark done", "And a fever."),
    ] {
        visitor.fill("Message", typed);
        writes(&clinic, conversation, words).await;
        let before: Vec<Message> = clinic.demo.rows(&everything).await.unwrap();
        visitor.press(button).await;

        assert_eq!(visitor.status(), 422, "{button}");
        visitor.find(Role::Dialog).says(CHANGED);
        assert!(
            rows(&visitor, SAID).last().unwrap().ends_with(words),
            "{button}"
        );
        assert_eq!(visitor.find("Message").value(), typed);
        assert_eq!(clinic.task_now(question.id).await.status, TaskStatus::Open);
        let after: Vec<Message> = clinic.demo.rows(&everything).await.unwrap();
        assert_eq!(after, before, "{button}");
    }
    // It has been read, so it can be answered.
    visitor.fill("Message", "Stop the course and come in.");
    visitor.press("Send reply").await;
    visitor.find(Role::Status).says("Reply sent");
    assert_eq!(clinic.task_now(question.id).await.status, TaskStatus::Done);
}

/// Between the last look at the conversation and what is sent there is a moment as well. The API refuses what comes late,
/// and the page says so in its own words.
#[tokio::test]
async fn what_is_sent_says_what_has_been_read_and_does_not_go_past_anything_else() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &question());
    let conversation = |changed: &str| {
        json!({
            "id": id(70), "kind": "PATIENT", "patientId": PATIENT, "subject": "A question",
            "createdAt": "2026-08-11T09:00:00.000Z", "updatedAt": changed,
        })
    };
    let late =
        "Somebody has written in this thread or changed it since it was read. Read it again first.";
    for (typed, button, step) in [
        ("Finish the course, please.", "Send reply", messages(id(70))),
        ("", "Mark done", complete_task(id(20))),
    ] {
        talks_with(&api, json!(PATIENT));
        api.says("POST", &step, 409, &problem(409, "Conflict", late));
        visitor.open(&format!("/inbox?reply={}", id(20))).await;
        visitor.fill("Message", typed);
        // This is what the page sees after it has sent something, and before that.
        let there = thread(id(70));
        api.answers("GET", &there, &conversation("2026-08-11T09:30:00.000Z"));
        api.answers_once("GET", &there, &conversation("2026-08-11T09:00:00.000Z"));
        visitor.press(button).await;

        assert_eq!(visitor.status(), 422, "{button}");
        visitor.find(Role::Dialog).says(CHANGED);
        visitor.does_not_see(late);
        assert_eq!(visitor.find("Message").value(), typed);
        let sent = format!("POST {step}?unchangedSince=2026-08-11T09%3A00%3A00.000Z");
        assert_eq!(changes(&api).last(), Some(&sent));
    }
}

#[tokio::test]
async fn nobody_answers_or_closes_a_conversation_that_did_not_come() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &question());
    for (typed, button) in [
        ("Finish the course, please.", "Send reply"),
        ("", "Mark done"),
    ] {
        talks_with(&api, json!(PATIENT));
        api.is_silent("GET", &messages(id(70)));
        visitor.open(&format!("/inbox?reply={}", id(20))).await;
        visitor
            .find(Role::Dialog)
            .says("No connection to the server");
        visitor.fill("Message", typed);
        talks_with(&api, json!(PATIENT));
        visitor.press(button).await;

        assert_eq!(visitor.status(), 422, "{button}");
        visitor
            .find(Role::Dialog)
            .says("May I stop the antibiotics?");
        assert_eq!(visitor.find("Message").value(), typed);
    }
    assert_eq!(changes(&api), [""; 0]);
}

#[tokio::test]
async fn an_item_is_not_closed_over_an_answer_that_was_typed_and_not_sent() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &question());
    talks_with(&api, json!(PATIENT));
    api.answers("POST", &complete_task(id(20)), &question());
    visitor.open(&format!("/inbox?reply={}", id(20))).await;
    visitor.fill("Message", "Finish the course, please.");
    visitor.press("Mark done").await;

    assert_eq!(visitor.status(), 422);
    let field = visitor.find("Message");
    let why = "What you have typed was not sent, so the item is still open. Send it, or empty the box first.";
    assert_eq!(field.mistake().as_deref(), Some(why));
    assert_eq!(field.value(), "Finish the course, please.");
    assert_eq!(changes(&api), [""; 0]);

    // Somebody who has nothing to say closes it without an answer.
    visitor.fill("Message", " ");
    visitor.press("Mark done").await;
    visitor.find(Role::Status).says("Task closed");
    let closed = format!("POST {}", complete_task(id(20)));
    assert!(changes(&api)[0].starts_with(&closed));
}

#[tokio::test]
async fn everything_that_was_said_has_a_name_and_a_time() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &question());
    api.answers(
        "GET",
        &user(id(60)),
        &colleague(id(60), "Exampla", "Testberg"),
    );
    api.is_silent("GET", &user(id(61)));
    let staff = |id: Value, words: &str| json!({ "senderType": "USER", "senderUserId": id, "senderPatientId": null, "body": words });
    let everybody = [
        json!({ "sentAt": "2025-08-11T09:05:00.000Z", "body": "It hurts.\nBadly." }),
        staff(json!(id(60)), "Where?"),
        staff(json!(id(60)), "Since when?"),
        json!({ "senderType": "RELATED_PERSON", "senderPatientId": null, "body": "On the left." }),
        staff(json!(id(61)), "Please come in."),
        staff(json!(null), "At ten."),
        json!({ "senderType": "SYSTEM", "senderPatientId": null, "body": "You have an appointment." }),
    ];
    let now = "2026-08-11T09:00:00.000Z";
    says_there(&api, json!(PATIENT), now, &everybody);
    visitor.open(&format!("/inbox?reply={}", id(20))).await;
    let expected = [
        "Testina Patientsson, 11 Aug 2025, 09:05 It hurts. Badly.",
        "Exampla Testberg, MD, 11 Aug, 09:00 Where?",
        "Exampla Testberg, MD, 11 Aug, 09:00 Since when?",
        "Somebody close to the patient, 11 Aug, 09:00 On the left.",
        "somebody whose name cannot be shown, 11 Aug, 09:00 Please come in.",
        "A member of the staff, 11 Aug, 09:00 At ten.",
        "Automatic message, 11 Aug, 09:00 You have an appointment.",
    ];
    assert_eq!(rows(&visitor, SAID), expected);
    let asked = api.asked();
    let of_the_doctor = asked.iter().filter(|asked| asked.address == user(id(60)));
    assert_eq!(of_the_doctor.count(), 1);
    // What is said while the page is made is on it and counts as new. Asked for the other way round it would be missing,
    // and nobody would hear of it.
    let first = |there: String| {
        asked
            .iter()
            .position(|asked| asked.address.starts_with(&there))
    };
    let (conversation, said) = (first(thread(id(70))), first(messages(id(70))));
    assert!(conversation < said, "{conversation:?} {said:?}");

    // The name of the patient is not always there. What was said is.
    lists(&api, openrunic_api_patients::path::PATIENTS, &[]);
    says_there(&api, json!(PATIENT), now, &everybody[..1]);
    visitor.reload().await;
    let nameless = "The patient, 11 Aug 2025, 09:05 It hurts. Badly.";
    assert_eq!(rows(&visitor, SAID), [nameless]);

    says_there(&api, json!(PATIENT), now, &[]);
    visitor.reload().await;
    let dialog = visitor.find(Role::Dialog);
    dialog.says("Nothing has been said in this conversation yet.");
}

/// Colleagues talk about a patient as well. Nobody may believe that the patient has read what only the staff can.
#[tokio::test]
async fn an_answer_says_whether_the_patient_or_the_staff_read_it() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &question());
    let to_the_patient = "Your reply will be sent to the patient via the portal.";
    let among_the_staff =
        "Only the staff can read this conversation. The patient does not get your reply.";
    for (kind, title, said, unsaid) in [
        (
            "PATIENT",
            "Reply to Testina Patientsson",
            to_the_patient,
            among_the_staff,
        ),
        (
            "STAFF",
            "Reply to the staff about Testina Patientsson",
            among_the_staff,
            to_the_patient,
        ),
        (
            "CARE_TEAM",
            "Reply to the staff about Testina Patientsson",
            among_the_staff,
            to_the_patient,
        ),
    ] {
        talks_with(&api, json!(PATIENT));
        let day = "2026-08-11T09:00:00.000Z";
        let conversation = json!({
            "id": id(70), "kind": kind, "patientId": PATIENT, "subject": "A question",
            "createdAt": day, "updatedAt": day,
        });
        api.answers("GET", &thread(id(70)), &conversation);
        visitor.open(&format!("/inbox?reply={}", id(20))).await;
        visitor.find(Role::Dialog.named(title)).says(said);
        visitor.does_not_see(unsaid);
    }
}

#[tokio::test]
async fn an_answer_is_in_the_words_of_the_form() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &sent_in());
    let choices =
        json!([{ "value": "a", "label": "At night" }, { "value": "b", "label": "In the morning" }]);
    for (field, answer, said) in [
        (json!({ "type": "shortText" }), json!("Badly"), "Badly"),
        (
            json!({ "type": "longText" }),
            json!("Badly.\nVery."),
            "Badly. Very.",
        ),
        (json!({ "type": "number" }), json!(0.0625), "0.0625"),
        (
            json!({ "type": "number", "unit": "Cel" }),
            json!(38),
            "38 °C",
        ),
        (
            json!({ "type": "scale", "min": 0, "max": 10 }),
            json!(7),
            "7",
        ),
        (json!({ "type": "boolean" }), json!(true), "Yes"),
        (json!({ "type": "boolean" }), json!(false), "No"),
        (json!({ "type": "date" }), json!("2026-08-03"), "3 Aug 2026"),
        (
            json!({ "type": "datetime" }),
            json!("2026-08-03T21:30:00.000Z"),
            "3 Aug 2026, 21:30",
        ),
        (
            json!({ "type": "singleSelect", "options": choices }),
            json!("b"),
            "In the morning",
        ),
        (
            json!({ "type": "multiSelect", "options": choices }),
            json!(["a", "b"]),
            "At night, In the morning",
        ),
        (
            json!({ "type": "codedValue", "system": "http://snomed.info/sct" }),
            json!({ "system": "http://snomed.info/sct", "code": "193462001", "display": "Insomnia" }),
            "Insomnia (193462001)",
        ),
        // What the form does not offer or ask for in this way is there as it is.
        (
            json!({ "type": "singleSelect", "options": choices }),
            json!("c"),
            "c",
        ),
        (json!({ "type": "number" }), json!("six or so"), "six or so"),
        (
            json!({ "type": "shortText" }),
            json!({ "hours": 6 }),
            "{\"hours\":6}",
        ),
        (json!({ "type": "shortText" }), json!(null), "No answer"),
        (json!({ "type": "longText" }), json!(""), "No answer"),
        (
            json!({ "type": "multiSelect", "options": choices }),
            json!([]),
            "No answer",
        ),
    ] {
        let question = json!({ "key": "sleep", "label": "How do you sleep?" });
        let fields = json!([with(question, field.clone())]);
        filled_in(&api, fields, json!({ "sleep": answer }), json!({}));
        visitor.open(&format!("/inbox?answers={}", id(20))).await;
        let dialog = visitor.find(Role::Dialog.named("Sleep diary")).text();
        let whole = format!("Sent in 11 Aug, 09:00. How do you sleep? {said} Close Mark done");
        assert!(dialog.ends_with(&whole), "{field}: {dialog}");
    }
}

/// The page of the form as it was when somebody sent it in: what they were asked, and what they passed over.
#[tokio::test]
async fn the_answers_stand_where_their_questions_do() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &sent_in());
    let if_so = json!([{ "effect": "show", "when":
        { "kind": "compare", "field": "naps", "operator": "equals", "value": true } }]);
    let fields = json!([
        { "key": "nights", "type": "sectionHeader", "label": "Your nights" },
        { "key": "why", "type": "staticText", "label": "Why", "text": "We ask everybody." },
        { "key": "hours", "type": "number", "label": "Hours", "unit": "h" },
        { "key": "snores", "type": "boolean", "label": "Do you snore?" },
        { "key": "medicines", "type": "repeatingGroup", "label": "Medicine", "fields": [
            { "key": "name", "type": "shortText", "label": "Name" },
            { "key": "helps", "type": "boolean", "label": "Does it help?" },
        ] },
        { "key": "naps", "type": "boolean", "label": "Do you nap?" },
        { "key": "napsWhen", "type": "shortText", "label": "When do you nap?", "conditions": if_so },
        { "key": "pets", "type": "repeatingGroup", "label": "Pet", "fields": [
            { "key": "pet", "type": "shortText", "label": "What is its name?" },
        ] },
    ]);
    let answers = json!({
        "hours": 6.5, "naps": false, "napsWhen": "After lunch",
        "name": ["Melatonin", "Valerian"], "helps": [true], "colour": "green",
    });
    filled_in(&api, fields.clone(), answers.clone(), json!({}));
    let there = format!("/inbox?answers={}", id(20));
    visitor.open(&there).await;
    let dialog = visitor.find(Role::Dialog);
    let headings: Vec<String> = dialog
        .all(Role::Heading)
        .iter()
        .map(Element::text)
        .collect();
    assert_eq!(
        headings,
        ["Sleep diary", "Your nights", "Medicine 1", "Medicine 2"]
    );
    dialog.says(
        "Your nights We ask everybody. Hours 6.5 h Do you snore? No answer \
         Medicine 1 Name Melatonin Does it help? Yes \
         Medicine 2 Name Valerian Does it help? No answer \
         Do you nap? No Pet No answer colour green Close Mark done",
    );
    // An answer to a question that was not on the page is none.
    visitor.does_not_see("After lunch");

    // Whoever cannot see the questions still sees every answer.
    let twice = json!([fields[2], fields[2]]);
    filled_in(&api, twice, answers, json!({}));
    visitor.open(&there).await;
    visitor.find(Role::Dialog).says(
        "hours 6.5 naps false napsWhen After lunch name [\"Melatonin\",\"Valerian\"] helps [true] \
         colour green Close Mark done",
    );
}

#[tokio::test]
async fn a_form_says_how_far_it_is() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &sent_in());
    let fields = json!([{ "key": "hours", "type": "number", "label": "Hours" }]);
    for (different, said) in [
        (
            json!({}),
            "About Testina Patientsson. Sent in 11 Aug, 09:00. Hours 6",
        ),
        (
            json!({ "status": "IN_PROGRESS", "completedAt": null }),
            "About Testina Patientsson. Not sent in yet. Hours 6",
        ),
        (
            json!({ "status": "ENTERED_IN_ERROR" }),
            "Sent in 11 Aug, 09:00. These answers were marked as entered in error. Hours 6",
        ),
    ] {
        filled_in(&api, fields.clone(), json!({ "hours": 6 }), different);
        visitor.open(&format!("/inbox?answers={}", id(20))).await;
        visitor.find(Role::Dialog).says(said);
    }
}

/// The dialog names the patient of the item, and whoever reads goes by that.
#[tokio::test]
async fn what_another_patient_has_filled_in_is_not_shown() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &sent_in());
    let fields = json!([{ "key": "sleep", "type": "shortText", "label": "How do you sleep?" }]);
    let badly = json!({ "sleep": "Badly" });
    filled_in(&api, fields, badly, json!({ "patientId": id(99) }));
    visitor.open(&format!("/inbox?answers={}", id(20))).await;
    let dialog = visitor.find(Role::Dialog.named("Sleep diary"));
    dialog.says("belongs to a different patient from the one named here");
    visitor.does_not_see("Badly");
    // Nobody has seen them here, so nobody closes them here.
    visitor.finds_no("Mark done");
    visitor.press("Close").await;
    visitor.finds_no(Role::Dialog);
}

#[tokio::test]
async fn an_item_that_a_colleague_has_closed_can_still_be_read() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &sent_in());
    let fields = json!([{ "key": "sleep", "type": "shortText", "label": "How do you sleep?" }]);
    filled_in(&api, fields, json!({ "sleep": "Badly" }), json!({}));
    visitor.open(&format!("/inbox?answers={}", id(20))).await;
    lists(&api, TASKS, &[]);
    let over = with(
        sent_in(),
        json!({ "status": "DONE", "completedById": id(60) }),
    );
    api.answers("GET", &task(id(20)), &over);
    visitor.press("Mark done").await;

    assert_eq!(visitor.status(), 422);
    let dialog = visitor.find(Role::Dialog.named("Sleep diary"));
    dialog.says("Somebody has closed this item in the meantime.");
    dialog.says("How do you sleep? Badly");
    assert_eq!(changes(&api), [""; 0]);
}

/// What somebody has just taken stays in the list of the team until they go on, although it is theirs by then.
#[tokio::test]
async fn what_was_just_taken_from_the_team_can_be_read_at_once() {
    let (api, mut visitor) = stand_in().await;
    talks_with(&api, json!(PATIENT));
    let fields = json!([{ "key": "sleep", "type": "shortText", "label": "How do you sleep?" }]);
    filled_in(&api, fields, json!({ "sleep": "Badly" }), json!({}));
    let pool =
        json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "nursing" });
    for (mine, button, words) in [
        (question(), "Reply", "May I stop the antibiotics?"),
        (sent_in(), "Read answers", "How do you sleep? Badly"),
    ] {
        waits(&api, &with(mine.clone(), pool.clone()));
        api.answers("PATCH", &task(id(20)), &mine);
        visitor.open("/inbox?assignment=team").await;
        lists(&api, TASKS, &[]);
        api.answers("GET", &task(id(20)), &mine);
        visitor.press("Assign to me").await;
        visitor.press(button).await;
        visitor.find(Role::Dialog).says(words);
    }
}

/// An address can be old, or be made up. What is not in the inbox of whoever opens it is not read there.
#[tokio::test]
async fn only_an_item_of_the_inbox_opens_what_it_is_about() {
    let (api, mut visitor) = stand_in().await;
    talks_with(&api, json!(PATIENT));
    let fields = json!([{ "key": "sleep", "type": "shortText", "label": "How do you sleep?" }]);
    filled_in(&api, fields, json!({ "sleep": "Badly" }), json!({}));
    for (way, item) in [("reply", question()), ("answers", sent_in())] {
        waits(&api, &item);
        lists(&api, TASKS, &[]);
        visitor.open(&format!("/inbox?{way}={}", id(20))).await;
        visitor.finds_no(Role::Dialog);
        visitor.does_not_see("May I stop the antibiotics?");
        visitor.does_not_see("Badly");
    }
    // Nor does one that is about something else.
    for (way, item) in [("reply", sent_in()), ("answers", question())] {
        waits(&api, &item);
        visitor.open(&format!("/inbox?{way}={}", id(20))).await;
        visitor.finds_no(Role::Dialog);
        assert_eq!(rows(&visitor, ITEMS).len(), 1);
        let act = [("finish", id(20).to_string())];
        assert_ne!(
            made_up(&mut visitor, &format!("/inbox?{way}={}", id(20)), &act).await,
            500
        );
    }
}
