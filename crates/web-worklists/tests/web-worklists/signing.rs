//! Signing off: one report, one with a note, several at once, and every way in which nothing is signed.

use jiff::SignedDuration;
use openrunic_api_inbox::path::complete_task;
use openrunic_api_orders::path::{RESULTS, result, review_result};
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::inbox::{Task, TaskStatus};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Clinic, MYSELF, clinic, id, lists, made_up, problem, report, rows, stand_in, waiting, with,
};

const NOTE: &str = "Note for the record";

/// The open tasks about a report.
async fn asked_about(clinic: &Clinic, report: Uuid) -> usize {
    let about = Filter::default().is("subjectId", report);
    let mut tasks = clinic.demo.rows::<Task>(&about).await.unwrap();
    tasks.retain(|task| task.status == TaskStatus::Open);
    tasks.len()
}

/// Whether the queue still has a row about this panel.
fn waits(visitor: &Visitor, panel: &str) -> bool {
    rows(visitor, "Results to review")
        .iter()
        .any(|row| row.contains(panel))
}

#[tokio::test]
async fn a_report_is_signed_after_a_question_that_says_what_it_does() {
    let clinic = clinic().await;
    let lipids = clinic.report("Lipid panel").await;
    let mut visitor = clinic.doctor("/results").await;
    visitor.press("Sign Lipid panel").await;

    // The question has an address of its own, and the report is open behind it.
    let opened = format!("/results?assignment=mine&report={}", lipids.id);
    assert_eq!(visitor.address(), format!("{opened}&ask=sign"));
    let question = visitor.find(Role::Dialog.named("Sign this result"));
    question.says("Signing Lipid panel for Tess Patientsson moves it out of the queue. It does not tell the patient.");
    visitor.press("Sign result").await;

    assert_eq!(visitor.address(), opened);
    let said = visitor.find(Role::Status);
    said.says("Lipid panel signed");
    said.says("The result has left the queue.");
    visitor.sees(" by Adaeze Okafor, MD");
    assert!(!waits(&visitor, "Lipid panel"));
    assert!(waits(&visitor, "Comprehensive metabolic panel"));
    visitor.sees("4 waiting");

    let signed = clinic.report_now(lipids.id).await;
    assert!(signed.reviewed_at.is_some());
    assert_eq!(signed.narrative, lipids.narrative);
    assert_eq!(asked_about(&clinic, lipids.id).await, 0);

    // The message is said once.
    visitor.reload().await;
    visitor.does_not_see("Lipid panel signed");
    assert!(!waits(&visitor, "Lipid panel"));
}

#[tokio::test]
async fn every_question_can_be_left_without_signing_anything() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/results").await;
    let before = rows(&visitor, "Results to review");
    for (button, title) in [
        ("Sign", "Sign this result"),
        ("Sign with note", "Sign with a note"),
        ("Sign Lipid panel", "Sign this result"),
        ("Sign 1 in-range result", "Sign every in-range result"),
    ] {
        for way in ["Cancel", "Close"] {
            visitor.press(button).await;
            visitor.find(Role::Dialog.named(title));
            visitor.press(way).await;
            visitor.finds_no(Role::Dialog);
            visitor.finds_no(Role::Status);
            assert_eq!(
                rows(&visitor, "Results to review"),
                before,
                "{button} {way}"
            );
        }
    }
    assert!(clinic.api.asked().iter().all(|asked| asked.method == "GET"));
}

#[tokio::test]
async fn a_note_goes_below_what_the_laboratory_wrote() {
    let clinic = clinic().await;
    let film = clinic.report("Chest X-ray, two views").await;
    let wrote = film.narrative.clone().unwrap();
    let mut visitor = clinic.doctor(&format!("/results?report={}", film.id)).await;
    visitor.press("Sign with note").await;

    let question = visitor.find(Role::Dialog.named("Sign with a note"));
    question.says("Signing Chest X-ray, two views for Demonstra Fixtureby moves it out of the queue with your note");
    assert_eq!(visitor.focus().unwrap().name(), NOTE);
    visitor.fill(NOTE, "  Call the patient.  ");
    visitor.press(Role::Button.named("Sign with note")).await;

    let said = visitor.find(Role::Status);
    said.says("Chest X-ray, two views signed");
    said.says("Your note is on the report, and the result has left the queue.");
    let signed = clinic.report_now(film.id).await;
    // It says that it is a note, because whoever reads the chart later would take it for a part of the report.
    let expected = format!("{wrote}\n\nNote for the record: Call the patient.");
    assert_eq!(signed.narrative, Some(expected));
    visitor.sees("Note for the record: Call the patient.");
    visitor.sees(&wrote);
}

#[tokio::test]
async fn a_report_without_a_text_has_the_note_alone_and_none_when_nothing_was_written() {
    let clinic = clinic().await;
    let panel = clinic.report("Comprehensive metabolic panel").await;
    let count = clinic.report("Full blood count with differential").await;
    assert_eq!((panel.narrative, count.narrative), (None, None));

    let mut visitor = clinic
        .doctor(&format!("/results?report={}&ask=note", panel.id))
        .await;
    visitor.fill(NOTE, "Repeat potassium today.");
    visitor.press(Role::Button.named("Sign with note")).await;
    let signed = clinic.report_now(panel.id).await;
    let expected = "Note for the record: Repeat potassium today.";
    assert_eq!(signed.narrative.as_deref(), Some(expected));

    visitor
        .open(&format!("/results?report={}&ask=note", count.id))
        .await;
    visitor.fill(NOTE, " \n ");
    visitor.press(Role::Button.named("Sign with note")).await;
    visitor.sees("The result has left the queue.");
    visitor.does_not_see("Your note is on the report");
    assert_eq!(clinic.report_now(count.id).await.narrative, None);
}

#[tokio::test]
async fn a_note_has_the_same_room_however_long_the_report_is() {
    let clinic = clinic().await;
    let film = clinic.report("Chest X-ray, two views").await;
    // A new report cannot have a longer text.
    let wrote = "ö".repeat(20_000);
    let laboratory = clinic.demo.signed_in_as("clinician");
    let answer = laboratory
        .patch(&result(film.id), &json!({ "narrative": wrote }))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let mut visitor = clinic
        .doctor(&format!("/results?report={}&ask=note", film.id))
        .await;
    let long = "ä".repeat(5001);
    visitor.fill(NOTE, &long);
    visitor.press(Role::Button.named("Sign with note")).await;

    assert_eq!(visitor.status(), 422);
    let field = visitor.find(NOTE);
    let mistake = field.mistake().unwrap();
    assert!(
        mistake.contains("There is room for 5,000 characters."),
        "{mistake}"
    );
    assert_eq!(field.value(), long);
    assert!(clinic.report_now(film.id).await.reviewed_at.is_none());

    let note = "ä".repeat(5000);
    visitor.fill(NOTE, &note);
    visitor.press(Role::Button.named("Sign with note")).await;
    let signed = clinic.report_now(film.id).await.narrative.unwrap();
    assert!(signed == format!("{wrote}\n\nNote for the record: {note}"));
}

/// A program can correct a report, and make its text longer than that of a new one.
#[tokio::test]
async fn a_note_below_a_longer_text_is_told_how_much_room_is_left() {
    let clinic = clinic().await;
    let film = clinic.report("Chest X-ray, two views").await;
    let wrote = "ö".repeat(24_000);
    let laboratory = clinic.demo.signed_in_as("clinician");
    let answer = laboratory
        .patch(&result(film.id), &json!({ "narrative": wrote }))
        .await;
    assert_eq!(answer.status, 200, "{}", answer.text());
    let mut visitor = clinic
        .doctor(&format!("/results?report={}&ask=note", film.id))
        .await;
    visitor.fill(NOTE, &"ä".repeat(1078));
    visitor.press(Role::Button.named("Sign with note")).await;
    assert_eq!(visitor.status(), 422);
    let mistake = visitor.find(NOTE).mistake().unwrap();
    assert!(
        mistake.contains("There is room for 1,077 characters."),
        "{mistake}"
    );
    let note = "ä".repeat(1077);
    visitor.fill(NOTE, &note);
    visitor.press(Role::Button.named("Sign with note")).await;
    let signed = clinic.report_now(film.id).await.narrative.unwrap();
    assert!(signed == format!("{wrote}\n\nNote for the record: {note}"));
}

#[tokio::test]
async fn a_report_that_has_changed_since_it_was_read_is_not_signed() {
    let clinic = clinic().await;
    let panel = clinic.report("Comprehensive metabolic panel").await;
    let mut reader = clinic
        .doctor(&format!("/results?report={}&ask=sign", panel.id))
        .await;
    let mut writer = clinic
        .doctor(&format!("/results?report={}&ask=note", panel.id))
        .await;
    writer.fill(NOTE, "Repeat potassium today.");
    // The laboratory corrects it while the question is open.
    let corrected = json!({ "status": "CORRECTED" });
    let somebody = clinic.demo.signed_in_as("clinician");
    let answer = somebody.patch(&result(panel.id), &corrected).await;
    assert_eq!(answer.status, 200, "{}", answer.text());

    reader.press("Sign result").await;
    let said = reader.find(Role::Alert);
    said.says("Comprehensive metabolic panel has changed");
    said.says("nothing was signed");
    reader.finds_no(Role::Dialog);
    assert!(clinic.report_now(panel.id).await.reviewed_at.is_none());

    // Whoever has typed a note keeps it, and can sign what is on the page now.
    writer.press(Role::Button.named("Sign with note")).await;
    assert_eq!(writer.status(), 422);
    let field = writer.find(NOTE);
    assert_eq!(field.value(), "Repeat potassium today.");
    assert!(
        field
            .mistake()
            .unwrap()
            .contains("Comprehensive metabolic panel has changed")
    );
    writer.press(Role::Button.named("Sign with note")).await;
    writer.sees("Comprehensive metabolic panel signed");
    let signed = clinic.report_now(panel.id).await;
    let expected = "Note for the record: Repeat potassium today.";
    assert_eq!(signed.narrative.as_deref(), Some(expected));
}

/// Between the last look at a report and the signature there is a moment as well.
#[tokio::test]
async fn a_report_that_changes_in_the_last_moment_is_not_signed() {
    let (api, mut visitor) = stand_in().await;
    let read = report(10, "Lipid panel", json!({}));
    waiting(&api, std::slice::from_ref(&read));
    let refusal = problem(409, "Conflict", "Somebody has changed this report.");
    api.says("POST", &review_result(id(10)), 409, &refusal);
    let address = format!("/results?report={}&ask=note", id(10));
    visitor.open(&address).await;
    visitor.fill(NOTE, "Start a statin.");
    let corrected = json!({ "status": "CORRECTED", "updatedAt": "2026-08-12T10:19:00.000Z" });
    api.answers("GET", &result(id(10)), &with(read.clone(), corrected));
    api.answers_once("GET", &result(id(10)), &read);
    visitor.press(Role::Button.named("Sign with note")).await;

    // The API was told which version was read.
    let asked = api.took("POST", &review_result(id(10))).address;
    let seen = "?unchangedSince=2026-08-12T09%3A40%3A00.000Z";
    assert!(asked.ends_with(seen), "{asked}");
    let field = visitor.find(NOTE);
    assert_eq!(field.value(), "Start a statin.");
    assert!(field.mistake().unwrap().contains("Lipid panel has changed"));
    // The next signature is under what is on the page now.
    visitor.press(Role::Button.named("Sign with note")).await;
    let asked = api.took("POST", &review_result(id(10))).address;
    assert!(asked.contains("2026-08-12T10%3A19%3A00.000Z"), "{asked}");
}

#[tokio::test]
async fn of_two_people_who_sign_at_the_same_moment_one_is_told_so() {
    let clinic = clinic().await;
    let lipids = clinic.report("Lipid panel").await;
    let address = format!("/results?report={}&ask=sign", lipids.id);
    let mut one = clinic.doctor(&address).await;
    let mut other = clinic.doctor(&address).await;
    tokio::join!(one.press("Sign result"), other.press("Sign result"));

    let is_told = |visitor: &Visitor, what: &str| {
        let messages = [Role::Status, Role::Alert].map(|role| visitor.all(role));
        messages
            .iter()
            .flatten()
            .any(|said| said.text().contains(what))
    };
    let has_signed = [&one, &other].map(|visitor| is_told(visitor, "Lipid panel signed"));
    let was_late = [&one, &other].map(|visitor| is_told(visitor, "Lipid panel was already signed"));
    assert_eq!(
        has_signed.map(u8::from).iter().sum::<u8>(),
        1,
        "{has_signed:?}"
    );
    assert_eq!(was_late, has_signed.map(|signed| !signed));
}

#[tokio::test]
async fn a_report_that_a_colleague_has_signed_is_not_signed_again() {
    let clinic = clinic().await;
    let lipids = clinic.report("Lipid panel").await;
    let mut reader = clinic
        .doctor(&format!("/results?report={}&ask=sign", lipids.id))
        .await;
    let mut writer = clinic
        .doctor(&format!("/results?report={}&ask=note", lipids.id))
        .await;
    writer.fill(NOTE, "Start a statin.");
    let colleague = clinic.demo.signed_in_as("clinician");
    let review = colleague.post(&review_result(lipids.id), &json!({})).await;
    assert_eq!(review.status, 200, "{}", review.text());

    reader.press("Sign result").await;
    let said = reader.find(Role::Alert);
    said.says("Lipid panel was already signed");
    said.says("It was signed before this sign-off was recorded. The queue has been read again.");
    reader.finds_no(Role::Dialog);
    assert!(!waits(&reader, "Lipid panel"));

    // The note is nowhere else, so it stays where it can be copied. It cannot be sent any more.
    writer.press(Role::Button.named("Sign with note")).await;
    let field = writer.find(NOTE);
    assert_eq!(field.value(), "Start a statin.");
    assert!(
        field
            .mistake()
            .unwrap()
            .contains("Lipid panel was already signed")
    );
    assert!(
        writer
            .find(Role::Button.named("Sign with note"))
            .is_disabled()
    );
    assert_eq!(clinic.report_now(lipids.id).await.narrative, None);
}

#[tokio::test]
async fn a_signature_that_is_refused_or_gets_lost_keeps_the_note() {
    let (api, mut visitor) = stand_in().await;
    waiting(&api, &[report(10, "Lipid panel", json!({}))]);
    let refusal = problem(403, "Forbidden", "You may not sign results.");
    api.says("POST", &review_result(id(10)), 403, &refusal);
    visitor
        .open(&format!("/results?report={}&ask=note", id(10)))
        .await;
    visitor.fill(NOTE, "Start a statin.");
    visitor.press(Role::Button.named("Sign with note")).await;

    let question = visitor.find(Role::Dialog.named("Sign with a note"));
    question.says("Your role does not include access to this");
    assert_eq!(visitor.find(NOTE).value(), "Start a statin.");

    // Without an answer nobody knows whether it was signed, and the page does not say that it was not.
    api.is_silent("POST", &review_result(id(10)));
    visitor.press(Role::Button.named("Sign with note")).await;
    visitor
        .find(Role::Dialog)
        .says("It is not certain whether this was saved.");
    visitor.does_not_see("Lipid panel signed");
    assert_eq!(visitor.find(NOTE).value(), "Start a statin.");

    // It is sent again as it was, and backing out forgets it.
    let sent = api.took("POST", &review_result(id(10))).json();
    let expected = "Note for the record: Start a statin.";
    assert_eq!(sent, json!({ "note": expected }));
    visitor.press("Cancel").await;
    visitor.sees("1 waiting");
    visitor.press("Sign with note").await;
    assert_eq!(visitor.find(NOTE).value(), "");
}

#[tokio::test]
async fn a_signature_that_arrived_although_the_answer_did_not_is_not_asked_for_again() {
    let (api, mut visitor) = stand_in().await;
    let lipids = report(10, "Lipid panel", json!({}));
    waiting(&api, std::slice::from_ref(&lipids));
    visitor
        .open(&format!("/results?report={}&ask=sign", id(10)))
        .await;
    // The question before and the one after the signature get different answers, as they do when it was recorded.
    api.is_silent("POST", &review_result(id(10)));
    let recorded = json!({ "reviewedAt": "2026-08-12T10:20:00.000Z", "reviewedById": MYSELF });
    let signed = with(lipids.clone(), recorded);
    api.answers("GET", &result(id(10)), &signed);
    api.answers_once("GET", &result(id(10)), &lipids);
    lists(&api, RESULTS, &[signed]);
    visitor.press("Sign result").await;
    let sent = api.took("POST", &review_result(id(10))).address;
    assert!(sent.contains("unchangedSince="), "{sent}");

    visitor
        .find(Role::Alert)
        .says("Lipid panel was already signed");
    visitor.finds_no(Role::Dialog);
    visitor.sees("Signed 12 Aug, 10:20 by Ada Ownself, MD");
}

#[tokio::test]
async fn nothing_is_signed_when_the_report_does_not_come() {
    let (api, mut visitor) = stand_in().await;
    waiting(&api, &[report(10, "Lipid panel", json!({}))]);
    visitor
        .open(&format!("/results?report={}&ask=note", id(10)))
        .await;
    visitor.fill(NOTE, "Start a statin.");
    api.is_silent("GET", &result(id(10)));
    visitor.press(Role::Button.named("Sign with note")).await;

    assert_eq!(visitor.find(NOTE).value(), "Start a statin.");
    assert!(api.asked().iter().all(|asked| asked.method == "GET"));
    api.answers(
        "GET",
        &result(id(10)),
        &report(10, "Lipid panel", json!({})),
    );
    api.answers(
        "POST",
        &review_result(id(10)),
        &report(10, "Lipid panel", json!({})),
    );
    visitor.press(Role::Button.named("Sign with note")).await;
    visitor.sees("Lipid panel signed");
    // The API has not said that the note is there, so neither does the page.
    visitor.does_not_see("Your note is on the report");
}

/// Whoever writes a note is not quick, and a session ends after a quarter of an hour.
#[tokio::test]
async fn a_note_outlives_the_session_of_whoever_wrote_it() {
    let clinic = clinic().await;
    let lipids = clinic.report("Lipid panel").await;
    let mut visitor = clinic
        .doctor(&format!("/results?report={}&ask=note", lipids.id))
        .await;
    visitor.fill(NOTE, "Start a statin.");
    clinic.server.passes(SignedDuration::from_mins(16));
    visitor.press(Role::Button.named("Sign with note")).await;

    visitor.sees("Your session has ended.");
    // Whoever comes to the screen next cannot read it.
    visitor.does_not_see("Start a statin.");
    assert!(clinic.report_now(lipids.id).await.reviewed_at.is_none());
    visitor.find("Send it again");
}

#[tokio::test]
async fn a_signature_that_nobody_was_asked_for_signs_nothing() {
    let (api, mut visitor) = stand_in().await;
    waiting(&api, &[report(10, "Lipid panel", json!({}))]);
    // A form that was not on a page: it does not say what whoever sent it has seen.
    let address = format!("/results?report={}&ask=sign", id(10));
    assert_eq!(made_up(&mut visitor, &address, &[]).await, 303);
    visitor.sees("Lipid panel has changed");
    // And one that does not even say which report it is about.
    assert_eq!(made_up(&mut visitor, "/results", &[]).await, 404);
    assert!(api.asked().iter().all(|asked| asked.method == "GET"));
}

#[tokio::test]
async fn several_are_signed_together_and_never_one_that_is_out_of_range() {
    let clinic = clinic().await;
    let basic = clinic.report("Basic metabolic panel").await;
    clinic.one_like(&basic, "Renal panel").await;
    let mut visitor = clinic.doctor("/results").await;
    visitor.press("Sign 2 in-range results").await;

    let question = visitor.find(Role::Dialog.named("Sign every in-range result"));
    question.says("This signs 2 final results whose values are all in range.");
    question.says("Results that are critical, out of range or not final are not included.");
    let panels: Vec<_> = question
        .all(Role::ListItem)
        .iter()
        .map(Element::text)
        .collect();
    let expected = [
        "Mockford, Sampleton Basic metabolic panel",
        "Mockford, Sampleton Renal panel",
    ];
    assert_eq!(panels, expected);
    visitor.press("Sign 2 results").await;

    let said = visitor.find(Role::Status);
    said.says("2 in-range results signed");
    said.says("Critical and out-of-range results stay in the queue for a person to read.");
    assert_eq!(rows(&visitor, "Results to review").len(), 4);
    assert!(visitor.find("No in-range results to batch").is_disabled());
    visitor.finds_no(Role::Option.named("Sign every in-range result"));
    for (panel, is_signed) in [
        ("Comprehensive metabolic panel", false),
        ("Full blood count with differential", false),
        ("Lipid panel", false),
        ("Basic metabolic panel", true),
        ("Renal panel", true),
        // It has no values. What it says has to be read.
        ("Chest X-ray, two views", false),
    ] {
        assert_eq!(waits(&visitor, panel), !is_signed, "{panel}");
    }
}

#[tokio::test]
async fn a_batch_signs_only_what_is_as_it_was_in_the_question_and_says_how_much_was_not() {
    let clinic = clinic().await;
    let basic = clinic.report("Basic metabolic panel").await;
    let renal = clinic.one_like(&basic, "Renal panel").await;
    let liver = clinic.one_like(&basic, "Liver panel").await;
    let critical = clinic.report("Comprehensive metabolic panel").await;
    let mut visitor = clinic.doctor("/results?ask=batch").await;
    // The laboratory calls about one of them while the question is open, and writes something under another. That one is
    // still in range, but nobody has read what stands there now.
    let somebody = clinic.demo.signed_in_as("clinician");
    for (report, change) in [
        (basic.id, json!({ "abnormalFlag": "CRITICAL" })),
        (
            renal.id,
            json!({ "narrative": "Another tube was measured." }),
        ),
    ] {
        let answer = somebody.patch(&result(report), &change).await;
        assert_eq!(answer.status, 200, "{}", answer.text());
    }
    visitor.press("Sign 3 results").await;

    let said = visitor.find(Role::Alert);
    said.says("1 in-range result signed");
    said.says(
        "2 results were not confirmed as signed. The queue has been read again to show where they stand.",
    );
    assert!(clinic.report_now(liver.id).await.reviewed_at.is_some());
    for unsigned in [basic.id, renal.id] {
        assert!(clinic.report_now(unsigned).await.reviewed_at.is_none());
    }

    // And whoever writes a critical one into the form does not get it signed either.
    let fields = [
        ("reports", critical.id.to_string()),
        ("states", critical.updated_at.to_string()),
    ];
    assert_eq!(
        made_up(&mut visitor, "/results?ask=batch", &fields).await,
        303
    );
    visitor.sees("0 in-range results signed");
    let still = clinic.report("Comprehensive metabolic panel").await;
    assert!(still.reviewed_at.is_none());
}

#[tokio::test]
async fn a_batch_of_which_nothing_arrives_says_so() {
    let (api, mut visitor) = stand_in().await;
    let reports: Vec<Value> = (10..12)
        .map(|number| report(number, "Lipid panel", json!({})))
        .collect();
    waiting(&api, &reports);
    visitor.open("/results?ask=batch").await;
    api.is_silent("POST", &review_result(id(10)));
    let refusal = problem(409, "Conflict", "That result has already been reviewed.");
    api.says("POST", &review_result(id(11)), 409, &refusal);
    visitor.press("Sign 2 results").await;

    let said = visitor.find(Role::Alert);
    said.says("0 in-range results signed");
    said.says(
        "2 results were not confirmed as signed. The queue has been read again to show where they stand.",
    );
    // One that fails does not keep the next one back, and each is signed as it was read a moment before.
    let signed = api.took("POST", &review_result(id(11)));
    assert_eq!(signed.json(), json!({}));
    let seen = "?unchangedSince=2026-08-12T09%3A40%3A00.000Z";
    assert!(signed.address.ends_with(seen), "{}", signed.address);
}

/// The laboratory corrects a report that is signed, and somebody is asked to look at it again. Nobody can sign it a second
/// time, so the item would wait for ever.
#[tokio::test]
async fn whoever_was_asked_to_look_again_at_a_signed_report_can_say_that_they_did() {
    let clinic = clinic().await;
    let panel = clinic.report("Lipid panel").await;
    let task: Task = clinic.one("subjectId", &panel.id.to_string()).await;
    let other = clinic.report("Comprehensive metabolic panel").await;
    let other: Task = clinic.one("subjectId", &other.id.to_string()).await;
    let address = format!("/results?report={}", panel.id);
    let mut visitor = clinic.doctor(&address).await;
    // As long as nobody has signed it, a signature ends the item.
    visitor.finds_no("Mark done");
    let fields = [("seen", panel.updated_at.to_string())];
    let seen = format!("{address}&ask=seen");
    assert_eq!(made_up(&mut visitor, &seen, &fields).await, 400);
    assert_eq!(clinic.task_now(task.id).await.status, TaskStatus::Open);

    // A colleague signs it. Then it is corrected, and the item comes again.
    let colleague = clinic.demo.signed_in_as("clinician");
    let signed = colleague.post(&review_result(panel.id), &json!({})).await;
    assert_eq!(signed.status, 200, "{}", signed.text());
    let again = json!({
        "type": "RESULT", "title": "Lipid panel corrected", "assigneeType": "USER",
        "assigneeUserId": task.assignee_user_id, "patientId": panel.patient_id,
        "subjectType": "DiagnosticReport", "subjectId": panel.id, "priority": "NORMAL",
    });
    let again: Task = clinic.demo.insert(&again).await.unwrap();
    visitor.open(&address).await;
    visitor.sees("Signed ");
    let correction = json!({ "status": "CORRECTED", "narrative": "The unit was wrong." });
    let corrected = colleague.patch(&result(panel.id), &correction).await;
    assert_eq!(corrected.status, 200, "{}", corrected.text());

    // They have not read the correction yet. They see it now.
    visitor.press("Mark done").await;
    visitor.sees("Lipid panel has changed");
    visitor.sees("The unit was wrong.");
    assert_eq!(clinic.task_now(again.id).await.status, TaskStatus::Open);
    visitor.press("Mark done").await;
    let said = visitor.find(Role::Status);
    said.says("Task closed");
    said.says("Lipid panel");
    let ended = clinic.task_now(again.id).await;
    assert_eq!(ended.status, TaskStatus::Done);
    assert_eq!(
        ended.outcome.as_deref(),
        Some("Looked at again after it was signed")
    );
    // Nobody has looked at any other.
    assert_eq!(clinic.task_now(other.id).await.status, TaskStatus::Open);
    // The signature is still the one of the colleague, and nothing asks for the report any more.
    assert!(clinic.report_now(panel.id).await.reviewed_at.is_some());
    visitor
        .open(&format!("/results?assignment=everyone&report={}", panel.id))
        .await;
    visitor.finds_no("Mark done");
}

/// A program can ask for a look at the same report again while its page is open. Nobody has seen yet what it asks for, also
/// when the report is still the same.
#[tokio::test]
async fn an_item_that_comes_while_a_signed_report_is_open_stays_open() {
    let clinic = clinic().await;
    let panel = clinic.report("Lipid panel").await;
    let first: Task = clinic.one("subjectId", &panel.id.to_string()).await;
    let colleague = clinic.demo.signed_in_as("clinician");
    let signed = colleague.post(&review_result(panel.id), &json!({})).await;
    assert_eq!(signed.status, 200, "{signed}");
    let asks = json!({
        "type": "RESULT", "title": "Lipid panel corrected", "assigneeType": "USER",
        "assigneeUserId": first.assignee_user_id, "patientId": panel.patient_id,
        "subjectType": "DiagnosticReport", "subjectId": panel.id, "priority": "NORMAL",
    });
    let corrected: Task = clinic.demo.insert(&asks).await.unwrap();
    let unit = with(asks.clone(), json!({ "title": "Unit of LDL corrected" }));
    let unit: Task = clinic.demo.insert(&unit).await.unwrap();
    let mut visitor = clinic
        .doctor(&format!("/results?report={}", panel.id))
        .await;
    visitor.sees("Signed ");
    let call = json!({
        "title": "The patient has called about this value",
        "description": "She asks whether to go on with the tablets.",
    });
    let later: Task = clinic.demo.insert(&with(asks, call)).await.unwrap();

    // The button says what it ends, and ends no more than that.
    let ends = |visitor: &Visitor| visitor.find(Role::Button.named("Mark done")).description();
    let before = ends(&visitor);
    assert!(before.contains(&corrected.title), "{before}");
    assert!(before.contains(&unit.title), "{before}");
    visitor.press("Mark done").await;
    visitor.find(Role::Status).says("Task closed");
    let states = async || {
        let corrected = clinic.task_now(corrected.id).await.status;
        let unit = clinic.task_now(unit.id).await.status;
        [corrected, unit, clinic.task_now(later.id).await.status]
    };
    let [done, open] = [TaskStatus::Done, TaskStatus::Open];
    assert_eq!(states().await, [done, done, open]);
    // What the other one asks for is on the page that has come back, and so it can be ended there.
    assert_eq!(ends(&visitor), later.title);
    visitor.sees("She asks whether to go on with the tablets.");
    visitor.press("Mark done").await;
    visitor.find(Role::Status).says("Task closed");
    assert_eq!(states().await, [done; 3]);
}

#[tokio::test]
async fn an_item_about_a_signed_report_that_cannot_be_ended_says_why() {
    let (api, mut visitor) = stand_in().await;
    let signed = json!({ "reviewedAt": "2026-08-12T10:05:00.000Z", "reviewedById": MYSELF });
    waiting(&api, &[report(10, "Lipid panel", signed)]);
    visitor.open("/results").await;
    let refusal = problem(409, "Conflict", "That task is already done.");
    api.says("POST", &complete_task(id(1000)), 409, &refusal);
    visitor.press("Mark done").await;
    visitor.find(Role::Alert).says("That task is already done.");
    // The report is gone in the meantime.
    api.says(
        "GET",
        &result(id(10)),
        404,
        &problem(404, "Not found", "No such report."),
    );
    visitor.press("Mark done").await;
    visitor.does_not_see("Task closed");
    assert_eq!(api.took("POST", &complete_task(id(1000))).method, "POST");
}
