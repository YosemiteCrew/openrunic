//! Answering a form, saving it, and sending it to the practice.

use axum::http::Request;
use openrunic_api_forms::path::{complete_submission, submission};
use openrunic_api_portal::path::FORMS;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::forms::{
    FormCompletedByType, FormSubmission, FormSubmissionStatus,
};
use openrunic_database::tables::registration::Patient;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, Portal, portal};

const TIRED: &str = "How often have you felt unusually tired in the last two weeks?";
const MISSED: &str = "Have you missed any doses of levothyroxine?";
const ELSE: &str = "Is there anything else you want to raise at the appointment?";

const LOOK: &str = "This is new on the page. Look at it, then send the form again.";

const SAVE: &str = "Save and finish later";
const SEND: &str = "Send to the practice";

/// Testina, who goes on with her form about the thyroid.
async fn answering(portal: &Portal) -> (Uuid, Visitor) {
    let form = portal.begun().await.id;
    let mut patient = portal.at("/forms").await;
    patient.press("Continue the form").await;
    assert_eq!(patient.address(), format!("/forms/{form}"));
    (form, patient)
}

/// How far the page says that somebody is.
fn progress(patient: &Visitor) -> String {
    let bar = patient.find(Role::ProgressBar);
    bar.attribute("aria-valuetext").unwrap().to_owned()
}

/// Whether this answer is the one that is chosen.
fn is_chosen(patient: &Visitor, answer: &str) -> bool {
    patient.find(Role::Radio.named(answer)).is_on()
}

#[tokio::test]
async fn a_form_opens_with_the_answers_that_are_saved() {
    let portal = portal().await;
    let (_, patient) = answering(&portal).await;
    patient.find(Role::Heading.named("Before your thyroid review"));
    patient.sees("Your answers go to Dr. Okafor before the appointment on 3 September.");
    assert!(is_chosen(&patient, "Some days"));
    assert!(!is_chosen(&patient, "Most days"));
    assert!(!is_chosen(&patient, "Yes") && !is_chosen(&patient, "No"));
    assert_eq!(patient.find(ELSE).value(), "");
    assert_eq!(
        patient.find(ELSE).description(),
        "Leave this blank if there is nothing."
    );
}

#[tokio::test]
async fn the_name_of_the_page_says_that_it_is_another_one_and_not_which() {
    let portal = portal().await;
    let list = portal.at("/forms").await;
    let (form, mut patient) = answering(&portal).await;
    let name = patient.tab();
    assert_eq!(name, "Continue the form");
    assert_ne!(name, list.tab());
    patient.leave(ELSE).await;
    assert_eq!(patient.tab(), name);
    portal.api.is_silent("PATCH", &submission(form));
    patient.press(SAVE).await;
    assert_eq!(patient.tab(), name);
    portal.api.is_silent("GET", FORMS);
    patient.press(SAVE).await;
    assert_eq!(patient.tab(), name);
}

#[tokio::test]
async fn the_page_says_how_far_somebody_is_while_they_answer() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    assert_eq!(progress(&patient), "1 of 3 answered");
    patient.sees("1 of 3 answered");

    patient.choose(MISSED, "No");
    patient.leave("No").await;
    assert_eq!(progress(&patient), "2 of 3 answered");
    patient.fill(ELSE, "   ");
    patient.leave(ELSE).await;
    assert_eq!(progress(&patient), "2 of 3 answered");
    patient.fill(ELSE, "Nothing else.");
    patient.leave(ELSE).await;
    assert_eq!(progress(&patient), "3 of 3 answered");

    let values = portal.kept(form).await.values;
    assert_eq!(values, json!({ "tiredness": "some-days" }));
}

#[tokio::test]
async fn answers_are_saved_for_later() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    patient.choose(TIRED, "Most days");
    patient.fill(ELSE, "My tablets\nran out.");
    let pressed = patient.find(SAVE).attribute("id").unwrap().to_owned();
    patient.press(SAVE).await;
    assert_eq!(patient.address(), format!("/forms/{form}"));
    patient.sees("Your answers are saved. You can close this and come back to it later.");
    // Whoever has pressed it with the keyboard still stands on it.
    assert_eq!(patient.find(SAVE).attribute("id"), Some(&*pressed));

    let kept = portal.kept(form).await;
    assert_eq!(kept.status, FormSubmissionStatus::InProgress);
    let expected = json!({ "tiredness": "most-days", "anythingElse": "My tablets\nran out." });
    assert_eq!(kept.values, expected);

    let patient = portal.at(&format!("/forms/{form}")).await;
    assert!(is_chosen(&patient, "Most days"));
    assert_eq!(patient.find(ELSE).value(), "My tablets\nran out.");
}

#[tokio::test]
async fn an_answer_that_begins_with_a_line_break_keeps_it() {
    const LINES: &str = "\nThe line above is empty.";
    let portal = portal().await;
    let question = json!([{ "key": "else", "type": "longText", "label": ELSE }]);
    let answers = json!({ "else": LINES });
    let form = portal.begins(portal.testina(), question, answers).await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    assert_eq!(patient.find(ELSE).value(), LINES);
    patient.press(SAVE).await;
    assert_eq!(portal.kept(form).await.values["else"], LINES);
}

#[tokio::test]
async fn an_answer_can_be_taken_away_again() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    patient.fill(ELSE, "Nothing else.");
    patient.press(SAVE).await;
    patient.fill(ELSE, "");
    patient.press(SAVE).await;
    let values = portal.kept(form).await.values;
    assert_eq!(values, json!({ "tiredness": "some-days" }));
}

#[tokio::test]
async fn enter_saves_and_does_not_send() {
    let portal = portal().await;
    let fields =
        json!([{ "key": "name", "type": "shortText", "label": "What should we call you?" }]);
    let form = portal.begins(portal.testina(), fields, json!({})).await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    patient.fill("What should we call you?", "Tess");
    patient.press_enter("What should we call you?").await;
    patient.sees("Your answers are saved.");
    let kept = portal.kept(form).await;
    assert_eq!(kept.status, FormSubmissionStatus::InProgress);
    assert_eq!(kept.values["name"], "Tess");
}

#[tokio::test]
async fn an_answer_does_not_depend_on_the_language_it_was_given_in() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    patient.reads("es");
    patient.reload().await;
    assert_eq!(progress(&patient), "1 de 3 respondidas");
    patient.finds_no(Role::Radio.named("Yes"));
    patient.choose(MISSED, "Sí");
    patient.press("Guardar y terminar más tarde").await;
    let values = portal.kept(form).await.values;
    let expected = json!({ "tiredness": "some-days", "missedDoses": true });
    assert_eq!(values, expected);

    // Whoever drew up the form has worded its own choices, so everybody reads the same ones.
    patient.find(Role::Radio.named("Most days"));
}

#[tokio::test]
async fn sending_a_form_hands_it_to_the_practice() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    // The staff has begun it for her, and she is the one who fills it in.
    let practice = portal.demo.open().await.unwrap();
    let this = Filter::default().is("id", form);
    let staff = json!({ "completedByType": "USER" });
    let row = practice.update::<FormSubmission>(&this, &staff).await;
    assert!(row.is_ok());
    practice.commit().await.unwrap();

    patient.fill(ELSE, "Nothing else.");
    patient.press(SEND).await;
    patient.find(Role::Heading.named("Your form has gone to the practice"));
    patient.finds_no(ELSE);

    let kept = portal.kept(form).await;
    assert_eq!(kept.status, FormSubmissionStatus::Completed);
    assert_eq!(kept.completed_by_type, FormCompletedByType::Patient);
    let expected = json!({ "tiredness": "some-days", "anythingElse": "Nothing else." });
    assert_eq!(kept.values, expected);

    patient.press("Back to your forms").await;
    assert_eq!(patient.address(), "/forms");
    patient.finds_no("Continue the form");
}

#[tokio::test]
async fn half_a_form_can_be_sent() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    patient.press(SEND).await;
    patient.sees("Your form has gone to the practice");
    let kept = portal.kept(form).await;
    assert_eq!(kept.status, FormSubmissionStatus::Completed);
    assert_eq!(kept.values, json!({ "tiredness": "some-days" }));
}

#[tokio::test]
async fn somebody_can_leave_a_form_without_sending_it() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    patient.press("Back to your forms").await;
    assert_eq!(patient.address(), "/forms");
    patient.find("Continue the form");
    assert_eq!(
        portal.kept(form).await.status,
        FormSubmissionStatus::InProgress
    );
}

#[tokio::test]
async fn answers_stay_on_the_page_when_they_cannot_be_saved() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    portal.api.is_silent("PATCH", &submission(form));
    patient.choose(TIRED, "Most days");
    patient.fill(ELSE, "Nothing else.");
    patient.press(SAVE).await;
    assert_eq!(patient.status(), 422);
    patient.find(Role::Alert).says("No answer from the server");
    patient.does_not_see("Your answers are saved.");
    assert!(is_chosen(&patient, "Most days"));
    assert_eq!(patient.find(ELSE).value(), "Nothing else.");
}

#[tokio::test]
async fn answers_stay_on_the_page_when_they_cannot_be_sent() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    portal.api.is_silent("POST", &complete_submission(form));
    patient.fill(ELSE, "Nothing else.");
    patient.press(SEND).await;
    assert_eq!(patient.status(), 422);
    patient.find(Role::Alert).says("No answer from the server");
    patient.does_not_see("Your form has gone to the practice");
    assert!(is_chosen(&patient, "Some days"));
    assert_eq!(patient.find(ELSE).value(), "Nothing else.");
}

#[tokio::test]
async fn a_refusal_is_said_in_words_for_a_patient() {
    let portal = portal().await;
    let form = portal.begun().await.id;
    let for_the_staff = json!({ "title": "No", "detail": "The submission is closed." });
    let steps = [
        (
            SEND,
            "POST",
            complete_submission(form),
            "Your form did not send",
        ),
        (
            SAVE,
            "PATCH",
            submission(form),
            "Your answers were not saved",
        ),
    ];
    for (button, method, address, words) in steps {
        for status in [403, 404, 409, 501] {
            portal.api.says(method, &address, status, &for_the_staff);
            let mut patient = portal.at(&format!("/forms/{form}")).await;
            patient.fill(ELSE, "Nothing else.");
            patient.press(button).await;
            assert_eq!(patient.status(), 422, "{status}");
            let why = patient.find(Role::Alert);
            why.says("That request was refused");
            why.says(words);
            patient.does_not_see("The submission is closed.");
            patient.does_not_see("openrunic could not");
            assert_eq!(patient.find(ELSE).value(), "Nothing else.");
        }
    }
}

#[tokio::test]
async fn answers_are_not_lost_when_nothing_answers_at_all() {
    let portal = portal().await;
    let form = portal.begun().await.id;
    let forms: Value = json!([{
        "id": form,
        "title": "Before your thyroid review",
        "purpose": "",
        "dueOn": null,
        "status": "in-progress",
        "questions": [],
        "answers": {},
        "editable": true,
    }]);
    for (button, is_busy) in [(SAVE, false), (SEND, false), (SAVE, true)] {
        let mut patient = portal.at(&format!("/forms/{form}")).await;
        if is_busy {
            portal
                .api
                .says("GET", FORMS, 429, &json!({ "title": "Later" }));
        } else {
            portal.api.is_silent("GET", FORMS);
        }
        patient.choose(TIRED, "Most days");
        patient.fill(ELSE, "First line.\nSecond line.");
        patient.press(button).await;
        assert_eq!(patient.status(), 422);
        patient.sees("Your answers were not saved. This page still has them");

        portal.api.answers("GET", FORMS, &forms);
        patient.press(SAVE).await;
        patient.sees("Your answers are saved.");
        let expected =
            json!({ "tiredness": "most-days", "anythingElse": "First line.\nSecond line." });
        assert_eq!(portal.kept(form).await.values, expected);
    }
}

#[tokio::test]
async fn what_was_saved_elsewhere_is_not_written_over_unseen() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    on_the_way.choose(TIRED, "Most days");
    on_the_way.choose(MISSED, "Yes");
    on_the_way.press(SAVE).await;

    at_home.choose(TIRED, "Not at all");
    at_home.press(SAVE).await;
    assert_eq!(at_home.status(), 422);
    let alert = at_home.find(Role::Alert);
    alert.says("Other answers were saved in the meantime");
    alert.says("Saved in the meantime: Most days. Press the button again to keep yours.");
    assert!(is_chosen(&at_home, "Not at all"));
    let before = portal.kept(form).await.values;
    assert_eq!(before["tiredness"], "most-days");

    at_home.press(SAVE).await;
    at_home.sees("Your answers are saved.");
    let expected = json!({ "tiredness": "not-at-all", "missedDoses": true });
    assert_eq!(portal.kept(form).await.values, expected);
}

#[tokio::test]
async fn what_was_saved_elsewhere_stays_on_the_page_until_somebody_has_decided() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    on_the_way.choose(TIRED, "Most days");
    on_the_way.press(SAVE).await;
    at_home.choose(TIRED, "Not at all");
    at_home.press(SAVE).await;

    // The browser has the form looked over whenever somebody goes on, and nobody has decided anything by that.
    at_home.fill(ELSE, "I sleep badly.");
    at_home.leave(ELSE).await;
    let alert = at_home.find(Role::Alert);
    alert.says("Other answers were saved in the meantime");
    alert.says("Saved in the meantime: Most days. Press the button again to keep yours.");

    // They have not read yet what is saved after that, so the next press does not count for it.
    on_the_way.choose(TIRED, "Every day");
    on_the_way.press(SAVE).await;
    at_home.press(SAVE).await;
    assert_eq!(at_home.status(), 422);
    let alert = at_home.find(Role::Alert);
    alert.says("Saved in the meantime: Every day. Press the button again to keep yours.");
    let kept = portal.kept(form).await.values;
    assert_eq!(kept, json!({ "tiredness": "every-day" }));

    at_home.press(SAVE).await;
    at_home.sees("Your answers are saved.");
    let expected = json!({ "tiredness": "not-at-all", "anythingElse": "I sleep badly." });
    assert_eq!(portal.kept(form).await.values, expected);
}

#[tokio::test]
async fn once_somebody_has_decided_the_page_says_what_else_is_wrong() {
    let portal = portal().await;
    let form = portal
        .begins(portal.testina(), about_smoking(), json!({}))
        .await;
    let address = format!("/forms/{form}");
    let mut at_home = portal.at(&address).await;
    let mut on_the_way = portal.at(&address).await;
    on_the_way.fill("What should we call you?", "Testina");
    on_the_way.press(SAVE).await;
    at_home.fill("What should we call you?", "Tess");
    at_home.press(SEND).await;
    at_home.sees("Saved in the meantime: Testina. Press the button again to keep yours.");
    at_home.does_not_see("This question needs an answer");

    at_home.press(SEND).await;
    assert_eq!(at_home.status(), 422);
    at_home.sees("This question needs an answer before the form can be sent.");
    at_home.does_not_see("Saved in the meantime");
    at_home.leave("What should we call you?").await;
    at_home.sees("This question needs an answer before the form can be sent.");
    at_home.does_not_see("Saved in the meantime");
}

#[tokio::test]
async fn what_nobody_has_touched_here_stays_as_it_was_saved_elsewhere() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    on_the_way.choose(TIRED, "Most days");
    on_the_way.press(SAVE).await;

    at_home.fill(ELSE, "I sleep badly.");
    at_home.leave(ELSE).await;
    assert!(
        is_chosen(&at_home, "Some days"),
        "nothing changes meanwhile"
    );
    at_home.press(SAVE).await;
    at_home.sees("Your answers are saved.");
    assert!(is_chosen(&at_home, "Most days"));
    let expected = json!({ "tiredness": "most-days", "anythingElse": "I sleep badly." });
    assert_eq!(portal.kept(form).await.values, expected);
}

#[tokio::test]
async fn nothing_is_decided_while_a_form_is_looked_over() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    on_the_way.choose(TIRED, "Most days");
    on_the_way.press(SAVE).await;

    at_home.choose(TIRED, "Not at all");
    at_home.leave("Not at all").await;
    at_home.does_not_see("Saved in the meantime");
    at_home.press(SAVE).await;
    assert_eq!(at_home.status(), 422);
    at_home.sees("Saved in the meantime: Most days. Press the button again to keep yours.");
    let kept = portal.kept(form).await.values;
    assert_eq!(kept, json!({ "tiredness": "most-days" }));
}

#[tokio::test]
async fn nobody_sends_an_answer_that_they_have_not_seen() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    on_the_way.choose(TIRED, "Most days");
    on_the_way.press(SAVE).await;

    at_home.press(SEND).await;
    assert_eq!(at_home.status(), 422);
    at_home
        .find(Role::Alert)
        .says("Look at this before the form is sent");
    let question = at_home.find(Role::Group.named(TIRED));
    assert!(question.mistake().unwrap().ends_with(LOOK));
    assert!(is_chosen(&at_home, "Most days"));
    let kept = portal.kept(form).await;
    assert_eq!(kept.status, FormSubmissionStatus::InProgress);

    at_home.press(SEND).await;
    at_home.sees("Your form has gone to the practice");
    let kept = portal.kept(form).await;
    assert_eq!(kept.values, json!({ "tiredness": "most-days" }));
}

#[tokio::test]
async fn an_answer_that_was_taken_away_elsewhere_does_not_come_back_unseen() {
    const CALLED: &str = "What should we call you?";
    let portal = portal().await;
    let kept = json!({ "called": "Tess" });
    let form = portal.begins(portal.testina(), about_smoking(), kept).await;
    let address = format!("/forms/{form}");
    let mut alone = portal.at(&address).await;
    let mut changed = portal.at(&address).await;
    let mut on_the_way = portal.at(&address).await;
    on_the_way.fill(CALLED, "");
    on_the_way.press(SAVE).await;

    alone.choose("Do you smoke?", "No");
    alone.press(SAVE).await;
    alone.sees("Your answers are saved.");
    assert_eq!(alone.find(CALLED).value(), "");
    assert_eq!(portal.kept(form).await.values, json!({ "smoker": false }));

    changed.fill(CALLED, "Testina");
    changed.press(SAVE).await;
    assert_eq!(changed.status(), 422);
    let mistake = changed.find(CALLED).mistake().unwrap();
    let expected = "Saved in the meantime: No answer. Press the button again to keep yours.";
    assert_eq!(mistake, expected);
    changed.press(SAVE).await;
    let expected = json!({ "smoker": false, "called": "Testina" });
    assert_eq!(portal.kept(form).await.values, expected);
}

#[tokio::test]
async fn nobody_is_asked_about_a_question_that_has_gone_from_the_page() {
    const HOW_MUCH: &str = "How much do you smoke?";
    let portal = portal().await;
    let kept = json!({ "smoker": true });
    let form = portal.begins(portal.testina(), about_smoking(), kept).await;
    let address = format!("/forms/{form}");
    let mut at_home = portal.at(&address).await;
    let mut told = portal.at(&address).await;
    let mut on_the_way = portal.at(&address).await;
    on_the_way.choose(HOW_MUCH, "A lot");
    on_the_way.press(SAVE).await;

    told.choose(HOW_MUCH, "A little");
    told.press(SAVE).await;
    told.sees("Saved in the meantime: A lot.");
    told.choose("Do you smoke?", "No");
    told.leave("No").await;
    told.does_not_see("Saved in the meantime");

    at_home.choose(HOW_MUCH, "A little");
    at_home.choose("Do you smoke?", "No");
    at_home.press(SAVE).await;
    at_home.does_not_see("Saved in the meantime");
    at_home.sees("Your answers are saved.");
}

#[tokio::test]
async fn nobody_is_asked_about_their_own_answers_when_only_sending_them_did_not_work() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    portal.api.is_silent("POST", &complete_submission(form));
    patient.choose(TIRED, "Most days");
    patient.press(SEND).await;
    patient.find(Role::Alert).says("No answer from the server");

    patient.choose(TIRED, "Every day");
    patient.press(SEND).await;
    patient.does_not_see("Saved in the meantime");
    patient.find(Role::Alert).says("No answer from the server");
    let values = portal.kept(form).await.values;
    assert_eq!(values, json!({ "tiredness": "every-day" }));
}

#[tokio::test]
async fn saving_the_same_from_two_places_is_no_conflict() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    on_the_way.choose(MISSED, "No");
    on_the_way.press(SAVE).await;
    at_home.choose(MISSED, "No");
    at_home.fill(ELSE, "Nothing else.");
    at_home.press(SAVE).await;
    at_home.sees("Your answers are saved.");
    assert_eq!(
        portal.kept(form).await.values["anythingElse"],
        "Nothing else."
    );
}

#[tokio::test]
async fn what_came_after_the_form_was_sent_is_said_to_have_come_too_late() {
    let portal = portal().await;
    let (form, mut at_home) = answering(&portal).await;
    let (_, mut on_the_way) = answering(&portal).await;
    let (_, mut the_same) = answering(&portal).await;
    on_the_way.choose(MISSED, "No");
    on_the_way.press(SEND).await;

    at_home.choose(TIRED, "Every day");
    at_home.choose(MISSED, "Yes");
    at_home.fill(ELSE, "I feel worse.");
    at_home.press(SEND).await;
    assert_eq!(at_home.status(), 422);
    at_home.find(Role::Heading.named("This form had already gone to the practice"));
    at_home.sees(&format!("{TIRED} Every day"));
    at_home.sees(&format!("{MISSED} Yes"));
    at_home.sees(&format!("{ELSE} I feel worse."));
    at_home.does_not_see("Your form has gone to the practice");
    let way = at_home.find("Message your care team");
    assert_eq!(way.attribute("href"), Some("/messages"));
    let values = portal.kept(form).await.values;
    let expected = json!({ "tiredness": "some-days", "missedDoses": false });
    assert_eq!(values, expected);

    the_same.choose(MISSED, "No");
    the_same.press(SEND).await;
    assert_eq!(the_same.address(), format!("/forms/{form}"));
    the_same.find(Role::Heading.named("Your form has gone to the practice"));
}

#[tokio::test]
async fn a_form_that_was_sent_while_somebody_presses_is_not_said_to_have_failed() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    // Another window sends it. This one looks before that counts, and saves after it.
    let practice = portal.demo.open().await.unwrap();
    let this = Filter::default().is("id", form);
    let sent = json!({ "status": "COMPLETED", "completedAt": "2026-08-12T10:20:00.000Z" });
    let row = practice.update::<FormSubmission>(&this, &sent).await;
    assert!(row.is_ok());
    let first = async {
        while !portal.api.asked().iter().any(|it| it.method == "PATCH") {
            tokio::task::yield_now().await;
        }
        practice.commit().await.unwrap();
    };
    tokio::join!(patient.press(SEND), first);
    patient.does_not_see("Your form did not send");
    patient.find(Role::Heading.named("Your form has gone to the practice"));
}

/// Somebody who smokes is asked how much, and nobody else.
fn about_smoking() -> Value {
    json!([
        { "key": "about", "type": "sectionHeader", "label": "About you" },
        { "key": "why", "type": "staticText", "label": "Why", "text": "It helps us to prepare." },
        { "key": "smoker", "type": "boolean", "label": "Do you smoke?", "required": true },
        {
            "key": "howMuch",
            "type": "singleSelect",
            "label": "How much do you smoke?",
            "options": [{ "value": "1", "label": "A little" }, { "value": "2", "label": "A lot" }],
            "conditions": [{
                "effect": "show",
                "when": { "kind": "compare", "field": "smoker", "operator": "equals", "value": true },
            }],
        },
        { "key": "called", "type": "shortText", "label": "What should we call you?", "maxLength": 10 },
    ])
}

#[tokio::test]
async fn a_question_comes_and_goes_with_the_answer_it_belongs_to() {
    let portal = portal().await;
    let form = portal
        .begins(portal.testina(), about_smoking(), json!({}))
        .await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    patient.find(Role::Heading.named("About you"));
    patient.sees("It helps us to prepare.");
    patient.finds_no("How much do you smoke?");
    assert_eq!(progress(&patient), "0 of 2 answered");

    patient.choose("Do you smoke?", "Yes");
    patient.leave("Yes").await;
    assert_eq!(progress(&patient), "1 of 3 answered");
    patient.choose("How much do you smoke?", "A lot");
    patient.press(SAVE).await;
    let expected = json!({ "smoker": true, "howMuch": "2" });
    assert_eq!(portal.kept(form).await.values, expected);

    // The answer waits for the case that they change their mind again.
    patient.choose("Do you smoke?", "No");
    patient.press(SAVE).await;
    patient.finds_no("How much do you smoke?");
    let expected = json!({ "smoker": false, "howMuch": "2" });
    assert_eq!(portal.kept(form).await.values, expected);
}

#[tokio::test]
async fn what_was_typed_comes_back_with_its_question() {
    let portal = portal().await;
    let form = portal
        .begins(portal.testina(), about_smoking(), json!({}))
        .await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    let turns = [("Yes", "A lot"), ("No", ""), ("Yes", "")];
    for (smokes, how_much) in turns {
        patient.choose("Do you smoke?", smokes);
        patient.leave(smokes).await;
        if !how_much.is_empty() {
            patient.choose("How much do you smoke?", how_much);
        }
    }
    assert!(is_chosen(&patient, "A lot"));
    // It is no answer of somebody else either.
    patient.press(SAVE).await;
    patient.sees("Your answers are saved.");
}

#[tokio::test]
async fn nobody_sends_a_question_that_they_have_not_seen() {
    const HOW_MUCH: &str = "How much do you smoke?";
    let portal = portal().await;
    // An answer from before does not mean that they still think so.
    let cases = [
        (json!({}), json!({ "smoker": true })),
        (
            json!({ "smoker": false, "howMuch": "2" }),
            json!({ "smoker": true, "howMuch": "2" }),
        ),
    ];
    for (before, after) in cases {
        let form = portal
            .begins(portal.testina(), about_smoking(), before)
            .await;
        let mut patient = portal.at(&format!("/forms/{form}")).await;
        patient.choose("Do you smoke?", "Yes");
        patient.press(SEND).await;
        assert_eq!(patient.status(), 422);
        let kept = portal.kept(form).await;
        assert_eq!(kept.status, FormSubmissionStatus::InProgress);
        // The browser has the form looked over whenever it wants to, and that is no reason to say it no more.
        for _ in 0..2 {
            patient
                .find(Role::Alert)
                .says("Look at this before the form is sent");
            let question = patient.find(Role::Group.named(HOW_MUCH));
            assert_eq!(question.mistake().unwrap(), LOOK);
            patient.leave("Yes").await;
        }

        // It does not need an answer, and they have seen it now.
        patient.press(SEND).await;
        patient.sees("Your form has gone to the practice");
        let kept = portal.kept(form).await;
        assert_eq!(kept.status, FormSubmissionStatus::Completed);
        assert_eq!(kept.values, after);
    }
}

#[tokio::test]
async fn a_question_that_came_late_is_a_question_like_any_other_once_it_has_an_answer() {
    const HOW_MUCH: &str = "How much do you smoke?";
    let portal = portal().await;
    let form = portal
        .begins(portal.testina(), about_smoking(), json!({}))
        .await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    let mut elsewhere = portal.at(&format!("/forms/{form}")).await;
    elsewhere.fill("What should we call you?", "Testina");
    elsewhere.press(SAVE).await;

    // Both are said at once, because the next press counts for both.
    patient.choose("Do you smoke?", "Yes");
    patient.fill("What should we call you?", "Tess");
    patient.press(SEND).await;
    let alert = patient.find(Role::Alert);
    alert.says("Other answers were saved in the meantime");
    alert.says("Saved in the meantime: Testina.");
    alert.says(LOOK);

    patient.choose(HOW_MUCH, "A lot");
    patient.leave("A lot").await;
    patient.does_not_see(LOOK);
    // Whoever takes the other answer has nothing to decide any more.
    patient.fill("What should we call you?", "Testina");
    patient.leave("What should we call you?").await;
    patient.finds_no(Role::Alert);
    patient.fill("What should we call you?", "Tess");
    patient.press(SEND).await;
    patient.sees("Your form has gone to the practice");
    let expected = json!({ "smoker": true, "howMuch": "2", "called": "Tess" });
    assert_eq!(portal.kept(form).await.values, expected);
}

#[tokio::test]
async fn a_form_is_saved_with_a_gap_and_sent_without_one() {
    let portal = portal().await;
    let form = portal
        .begins(portal.testina(), about_smoking(), json!({}))
        .await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    let question = patient.find(Role::Group.named("Do you smoke?"));
    assert_eq!(
        question.description(),
        "Needs an answer before the form can be sent."
    );
    patient.fill("What should we call you?", "Tess");
    patient.press(SAVE).await;
    patient.sees("Your answers are saved.");

    patient.press(SEND).await;
    assert_eq!(patient.status(), 422);
    let question = patient.find(Role::Group.named("Do you smoke?"));
    let mistake = question.mistake().unwrap();
    assert!(mistake.contains("This question needs an answer before the form can be sent."));
    assert_eq!(patient.find("What should we call you?").value(), "Tess");
    assert_eq!(
        portal.kept(form).await.status,
        FormSubmissionStatus::InProgress
    );

    patient.choose("Do you smoke?", "No");
    patient.press(SEND).await;
    patient.sees("Your form has gone to the practice");
}

#[tokio::test]
async fn an_answer_that_the_form_does_not_take_is_said_at_its_question() {
    let portal = portal().await;
    let kept = json!({ "smoker": true, "howMuch": "3", "called": "Testina the Second" });
    let form = portal.begins(portal.testina(), about_smoking(), kept).await;
    let mut patient = portal.at(&format!("/forms/{form}")).await;
    patient.press(SAVE).await;
    assert_eq!(patient.status(), 422);
    let mistake = patient.find("What should we call you?").mistake().unwrap();
    assert_eq!(
        mistake,
        "This answer is too long. There is room for 10 characters."
    );
    let question = patient.find(Role::Group.named("How much do you smoke?"));
    assert_eq!(
        question.mistake().unwrap(),
        "Choose one of the answers that are offered."
    );
}

#[tokio::test]
async fn nobody_reaches_the_form_of_somebody_else() {
    let portal = portal().await;
    let other = portal.somebody_else().await;
    let form = portal
        .begins(other, about_smoking(), json!({ "called": "Exampla" }))
        .await;
    let address = format!("/forms/{form}");
    let mut patient = portal.at(&address).await;
    assert_eq!(patient.status(), 404);
    patient.does_not_see("Exampla");
    assert!(!portal.was_asked_for(form));

    for address in [address.clone(), format!("{address}/check")] {
        let request = Request::post(&address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body("answers.called=Tess&step=send")
            .unwrap();
        let answer = patient.send(request).await;
        assert_eq!(answer.status(), 404, "{address}");
    }
    assert!(!portal.was_asked_for(form));
    let kept = portal.kept(form).await;
    assert_eq!(kept.status, FormSubmissionStatus::InProgress);
    assert_eq!(kept.values["called"], "Exampla");
}

#[tokio::test]
async fn an_address_without_a_form_that_can_be_answered_leads_nowhere() {
    let portal = portal().await;
    let patient = portal.at(&format!("/forms/{NOBODY}")).await;
    assert_eq!(patient.status(), 404);

    let with_a_number =
        json!([{ "key": "pain", "type": "number", "label": "How much does it hurt?" }]);
    let form = portal
        .begins(portal.testina(), with_a_number, json!({}))
        .await;
    let patient = portal.at(&format!("/forms/{form}")).await;
    assert_eq!(patient.status(), 404);
}

#[tokio::test]
async fn a_form_that_the_practice_has_says_that_it_was_sent() {
    let portal = portal().await;
    let hers = Filter::default().is("patientId", portal.testina());
    let forms: Vec<FormSubmission> = portal.demo.rows(&hers).await.unwrap();
    let sent = forms
        .iter()
        .find(|form| form.status == FormSubmissionStatus::Completed);
    let mut patient = portal.at(&format!("/forms/{}", sent.unwrap().id)).await;
    patient.find(Role::Heading.named("Your form has gone to the practice"));
    patient.sees("Your answers are with your care team and will be read before your appointment.");
    patient.press("Back to your forms").await;
    assert_eq!(patient.address(), "/forms");
}

#[tokio::test]
async fn a_form_that_cannot_be_read_says_so() {
    let portal = portal().await;
    let without_a_choice =
        json!([{ "key": "one", "type": "singleSelect", "label": "Pick one", "options": [] }]);
    let form = portal
        .begins(portal.testina(), without_a_choice, json!({}))
        .await;
    let patient = portal.at(&format!("/forms/{form}")).await;
    assert_eq!(patient.status(), 502);
    patient.finds_no(SAVE);
}

#[tokio::test]
async fn nobody_answers_a_form_in_a_portal_that_was_turned_off() {
    let portal = portal().await;
    let (form, mut patient) = answering(&portal).await;
    let practice = portal.demo.open().await.unwrap();
    let her = Filter::default().is("id", portal.testina());
    let change = json!({ "portalEnabled": false });
    practice.update::<Patient>(&her, &change).await.unwrap();
    practice.commit().await.unwrap();

    patient.choose(TIRED, "Most days");
    patient.press(SAVE).await;
    assert_eq!(patient.status(), 403);
    patient.finds_no(SAVE);
    let values = portal.kept(form).await.values;
    assert_eq!(values, json!({ "tiredness": "some-days" }));
}
