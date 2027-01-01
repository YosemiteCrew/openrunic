//! Signing a note. It is asked about once, with the name of whoever signs, and what is signed is what they have read.

use openrunic_api_platform::path::ME;
use openrunic_app_core::testing::Role;
use openrunic_database::tables::clinical::NoteState;
use serde_json::json;

use crate::support::{blocks, button, note_at, practice, types};

const SIGN: &str = "Sign note";

#[tokio::test]
async fn signing_is_asked_about_and_the_question_says_what_happens() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.fill("Plan", "Review in May.");
    visitor.press(button(SIGN)).await;
    let question = visitor.find(Role::AlertDialog.named("Sign this note?"));
    question.says(
        "Sign and lock this note. The text cannot be changed afterwards; addenda remain possible.",
    );
    question.says("I attest that this note records the care I provided at this visit.");
    question.says("Signing as Adaeze Okafor, MD.");
    // What was typed is safe while somebody thinks about it, and nothing is signed yet.
    let kept = practice.kept(note).await;
    assert_eq!((kept.state, kept.signed_at), (NoteState::Unsigned, None));
    assert_eq!(practice.says(note).await[3], "Review in May.");
    visitor.press(button("Cancel")).await;
    visitor.finds_no(Role::AlertDialog);
    assert_eq!(
        visitor.find(Role::TextBox.named("Plan")).value(),
        "Review in May."
    );
    assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
}

#[tokio::test]
async fn a_signed_note_is_locked_and_the_page_says_who_signed_it() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.fill("Plan", "Review in May.");
    visitor.press(button(SIGN)).await;
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    assert_eq!(
        (visitor.status(), visitor.address()),
        (200, &*note_at(note))
    );
    visitor.sees("Note signed");
    visitor.sees(
        "Recorded against this visit. The text is locked; corrections are added as an addendum.",
    );
    visitor.sees("Signed and locked");
    visitor.sees("Review in May.");
    visitor.finds_no(Role::TextBox);
    visitor.finds_no(button(SIGN));
    visitor.finds_no(Role::Option.named(SIGN));
    let kept = practice.kept(note).await;
    assert_eq!(
        (kept.state, kept.signed_by_id),
        (NoteState::Signed, Some(practice.adaeze))
    );
    // Which window has written it is nobody's business any more, so it is not a part of what was signed.
    assert_eq!(kept.blocks.len(), 4);
    assert_eq!(practice.says(note).await[3], "Review in May.");
    // The message was for the one who signed, once.
    visitor.reload().await;
    visitor.does_not_see("Note signed");
}

#[tokio::test]
async fn nobody_signs_what_somebody_else_has_written_in_the_meantime() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.press(button(SIGN)).await;
    let mut other = practice.clinician(&note_at(note)).await;
    other.fill("Plan", "Refer to cardiology.");
    other.press(button("Save draft")).await;
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    visitor.finds_no(Role::AlertDialog);
    visitor.sees("This note was changed somewhere else");
    visitor.sees("Saved in the meantime Refer to cardiology.");
    assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
}

#[tokio::test]
async fn the_api_is_asked_to_sign_only_the_text_that_was_read() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.press(button(SIGN)).await;
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    let asked = practice
        .api
        .took("POST", &format!("/bff/v0/notes/{note}/sign"));
    assert!(
        asked.address.contains("unchangedSince="),
        "{}",
        asked.address
    );
}

#[tokio::test]
async fn somebody_who_has_signed_in_since_is_asked_with_their_own_name() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.press(button(SIGN)).await;
    visitor.sees("Signing as Adaeze Okafor, MD.");
    // Adaeze goes, and at the same computer Bjorn signs in in another tab.
    practice.is_here_now(practice.bjorn).await;
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    visitor.sees("Signing as Bjorn Testberg, MD.");
    assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    visitor.sees("Note signed");
    assert_eq!(practice.kept(note).await.state, NoteState::Signed);
}

#[tokio::test]
async fn a_refusal_leaves_the_note_unsigned_and_is_said() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let sign = format!("/bff/v0/notes/{note}/sign");
    let refusal = json!({ "type": "about:blank", "title": "Forbidden", "status": 403, "detail": "Not yours." });
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.fill("Plan", "Review in May.");
    visitor.press(button(SIGN)).await;
    for (answer, words) in [
        (
            "refused",
            "Your role does not include access to this screen.",
        ),
        ("silent", "It is not certain whether this was saved."),
    ] {
        match answer {
            "refused" => practice.api.says("POST", &sign, 403, &refusal),
            _ => practice.api.is_silent("POST", &sign),
        }
        visitor
            .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
            .await;
        assert_eq!(visitor.status(), 422, "{answer}");
        // The question stays open and says it, because somebody is looking there.
        visitor
            .find(Role::AlertDialog.named("Sign this note?"))
            .says(words);
        visitor.does_not_see("Signed and locked");
        visitor.finds_no(Role::Heading.named("Signature"));
        assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
        assert_eq!(practice.says(note).await[3], "Review in May.");
    }
}

#[tokio::test]
async fn nobody_is_named_when_nobody_could_be_asked_who_is_there() {
    let practice = practice().await;
    let note = practice.note(json!({ "authorId": practice.bjorn })).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    practice.api.says("GET", ME, 500, &json!({}));
    visitor.press(button(SIGN)).await;
    let question = visitor.find(Role::AlertDialog.named("Sign this note?"));
    question.says("I attest that this note records the care I provided at this visit.");
    visitor.does_not_see("Signing as");
    // As soon as somebody can say it, they are asked again with their name.
    let clinician = practice.demo.signed_in_as("clinician");
    let me: serde_json::Value = clinician.get(ME).await.json().unwrap();
    practice.api.answers("GET", ME, &me);
    let sign = button(SIGN).within(Role::AlertDialog, "Sign this note?");
    visitor.press(sign).await;
    visitor.sees("Signing as Adaeze Okafor, MD.");
    assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
}

#[tokio::test]
async fn a_signature_whose_answer_got_lost_is_not_asked_for_twice() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.press(button(SIGN)).await;
    // It is signed, and nobody has heard of it.
    let clinician = practice.demo.signed_in_as("clinician");
    let sign = format!("/bff/v0/notes/{note}/sign");
    assert_eq!(clinician.post(&sign, &json!({})).await.status, 200);
    let signed = practice.kept(note).await.signed_at;
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    visitor.sees("Note signed");
    visitor.sees("Signed and locked");
    assert_eq!(practice.kept(note).await.signed_at, signed);
}

#[tokio::test]
async fn a_signature_of_somebody_else_is_not_said_to_be_ones_own() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    practice.is_here_now(practice.bjorn).await;
    visitor.press(button(SIGN)).await;
    visitor.sees("Signing as Bjorn Testberg, MD.");
    // Adaeze is faster, with the same text in front of her.
    let faster = practice.demo.signed_in_as("clinician");
    let sign = format!("/bff/v0/notes/{note}/sign");
    assert_eq!(faster.post(&sign, &json!({})).await.status, 200);
    visitor
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    visitor.sees("This note was signed in the meantime");
    visitor.sees("Everything you typed is in the signed text.");
    visitor.does_not_see("Note signed");
    let signed_by = practice.kept(note).await.signed_by_id;
    assert_eq!(signed_by, Some(practice.adaeze));
}

#[tokio::test]
async fn what_somebody_was_typing_when_the_note_was_signed_becomes_an_addendum() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut late = practice.clinician(&note_at(note)).await;
    let mut signs = practice.clinician(&note_at(note)).await;
    signs.press(button(SIGN)).await;
    signs
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    let signed = practice.kept(note).await;

    late.fill("Objective", "BP 131/84 mmHg.");
    late.fill("Plan", "Review in May.");
    late.press(button("Save draft")).await;
    late.sees("This note was signed in the meantime");
    let addendum = late.find(Role::TextBox.named("Addendum text"));
    assert_eq!(
        addendum.value(),
        "Objective: BP 131/84 mmHg.\n\nPlan: Review in May."
    );
    // The signed text is on the page as it was signed, and nothing has touched it.
    late.sees("Continue lisinopril.");
    let kept = practice.kept(note).await;
    assert_eq!(
        (kept.blocks, kept.updated_at),
        (signed.blocks, signed.updated_at)
    );
    late.press(button("Sign addendum")).await;
    late.press(button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?"))
        .await;
    late.sees("Addendum signed");
    assert_eq!(practice.added(note).await.len(), 1);
}

#[tokio::test]
async fn somebody_whose_text_is_in_the_signed_note_has_nothing_to_add() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut late = practice.clinician(&note_at(note)).await;
    let mut signs = practice.clinician(&note_at(note)).await;
    signs.fill("Plan", "Review in May.");
    signs.press(button(SIGN)).await;
    signs
        .press(button(SIGN).within(Role::AlertDialog, "Sign this note?"))
        .await;
    late.fill("Plan", "Review in May.");
    // What somebody has emptied is not something that could be added.
    late.fill("Objective", " ");
    late.press(button("Save draft")).await;
    late.sees("This note was signed in the meantime");
    late.sees("Everything you typed is in the signed text.");
    late.finds_no(Role::TextBox);
}

#[tokio::test]
async fn nothing_can_be_written_into_a_signed_note() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders").await;
    for state in ["SIGNED", "AMENDED"] {
        let note = practice.signed_note(json!({ "state": state })).await;
        let before = practice.kept(note).await;
        for step in ["typing", "save", "sign", "confirm"] {
            let form = json!({
                "seen": before.updated_at, "over": before.updated_at, "step": step,
                "subjective": "Sleeps well.", "objective": "", "assessment": "", "plan": "",
            });
            let answer = types(&mut visitor, &note_at(note), &form).await;
            assert_eq!(answer.status(), 422, "{state} {step}");
            let page = String::from_utf8(answer.into_body()).unwrap();
            assert!(
                page.contains("Subjective: Sleeps well."),
                "what was typed is gone"
            );
        }
        let after = practice.kept(note).await;
        assert_eq!(
            (after.blocks, after.updated_at),
            (before.blocks, before.updated_at)
        );
        assert!(practice.added(note).await.is_empty());
    }
}

#[tokio::test]
async fn the_fingerprint_is_the_one_that_printed_notes_carry() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders").await;
    let long = "a".repeat(65_536);
    for (texts, print) in [
        (
            [
                "Sleeps badly.",
                "BP 128/80 mmHg.",
                "Essential hypertension.",
                "Continue lisinopril.",
            ],
            "15d3-1ef8-006f",
        ),
        // One letter less.
        (
            [
                "Sleeps badly",
                "BP 128/80 mmHg.",
                "Essential hypertension.",
                "Continue lisinopril.",
            ],
            "d442-4d2a-006e",
        ),
        // The same words in other blocks.
        (
            [
                "BP 128/80 mmHg.",
                "Sleeps badly.",
                "Essential hypertension.",
                "Continue lisinopril.",
            ],
            "9e39-9c38-006f",
        ),
        (["", "", "", ""], "1380-5041-0028"),
        // It counts letters in the sum, and in the length the halves that a browser takes this one apart into.
        (
            ["Smile \u{1f600} drawn by the patient.", "", "", ""],
            "6836-2c16-0046",
        ),
        // The length starts again, and the sum still tells it from the empty note.
        ([&long, "", "", ""], "ffd1-5041-0028"),
    ] {
        let note = practice
            .signed_note(json!({ "blocks": blocks(texts) }))
            .await;
        visitor.open(&note_at(note)).await;
        visitor.sees(&format!("Note fingerprint {print}"));
    }
}
