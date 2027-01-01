//! A signed note: who has signed it, who still has to, and what was added to it since.

use openrunic_app_core::testing::{Element, Role};
use openrunic_database::tables::clinical::NoteState;
use serde_json::json;

use crate::support::{blocks, button, note_at, practice, types};

#[tokio::test]
async fn a_signed_note_is_text_with_its_signature() {
    let practice = practice().await;
    let texts = [
        "Sleeps badly.\nWakes at four.",
        "BP 128/80 mmHg.",
        "",
        "Continue lisinopril.",
    ];
    let note = practice
        .signed_note(json!({ "blocks": blocks(texts) }))
        .await;
    let visitor = practice.clinician(&note_at(note)).await;
    visitor.sees("Signed by Bjorn Testberg, MD on 11 Aug 2026, 16:42. The text cannot be changed; corrections are added as an addendum.");
    visitor.finds_no(Role::TextBox);
    visitor.sees("Wakes at four.");
    // A block with nothing in it says so. An empty space could be a page that did not load.
    visitor.sees("Nothing recorded in this block.");
    visitor.find(Role::Heading.named("Signature"));
    visitor.sees("I attest that this note records the care I provided at this visit.");
    visitor.sees("Signed by Bjorn Testberg, MD Signed at 11 Aug 2026, 16:42");
    visitor.does_not_see("Nothing is signed yet");
    visitor.finds_no(Role::Heading.named("Addenda"));
    // Adding something is what is left to do, on the page and in the palette.
    visitor.finds_no(button("Sign note"));
    visitor.finds_no(Role::Option.named("Sign note"));
    for link in [
        Role::Link.named("Add addendum"),
        Role::Option.named("Add addendum"),
    ] {
        let there = format!("{}/addenda#addendum", note_at(note));
        assert_eq!(visitor.find(link).attribute("href"), Some(&*there));
    }
}

#[tokio::test]
async fn an_addendum_has_its_own_author_and_its_own_time() {
    let practice = practice().await;
    let note = practice.signed_note(json!({ "state": "AMENDED" })).await;
    for (at, author, text) in [
        ("2026-08-12T08:05:00.000Z", practice.adaeze, "Second."),
        ("2026-08-11T17:01:00.000Z", practice.bjorn, "First."),
    ] {
        let row = json!({
            "noteId": note, "authorId": author, "blocks": [{ "type": "paragraph", "text": text }],
            "createdAt": at, "signedAt": at,
        });
        practice
            .demo
            .insert::<openrunic_database::tables::clinical::NoteAddendum>(&row)
            .await
            .unwrap();
    }
    let visitor = practice.clinician(&note_at(note)).await;
    visitor.find(Role::Heading.named("Addenda"));
    let lists = visitor.all(Role::List);
    let list = lists
        .iter()
        .find(|list| list.text().contains("First."))
        .unwrap();
    let added: Vec<_> = list.all(Role::ListItem).iter().map(Element::text).collect();
    assert_eq!(
        added,
        [
            "Addendum First. Bjorn Testberg, MD, 11 Aug 2026, 17:01",
            "Addendum Second. Adaeze Okafor, MD, 12 Aug 2026, 08:05",
        ]
    );
}

#[tokio::test]
async fn an_addendum_is_asked_about_and_then_a_part_of_the_note() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let before = practice.kept(note).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.press(Role::Link.named("Add addendum")).await;
    let field = visitor.find(Role::TextBox.named("Addendum text"));
    assert!(
        field
            .description()
            .starts_with("An addendum is appended to the signed note with its own signature.")
    );
    assert_eq!(visitor.focus().unwrap().name(), "Addendum text");
    visitor.fill("Addendum text", "The dose is 20 mg & not 10 mg.");
    visitor.press(button("Sign addendum")).await;
    let question = visitor.find(Role::AlertDialog.named("Sign this addendum?"));
    question.says("The addendum is added to the signed note and cannot be edited afterwards.");
    question.says("The dose is 20 mg & not 10 mg.");
    assert!(practice.added(note).await.is_empty());
    visitor
        .press(button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?"))
        .await;
    assert_eq!(visitor.address(), note_at(note));
    visitor.sees("Addendum signed");
    visitor.sees("Addendum The dose is 20 mg & not 10 mg. Adaeze Okafor, MD, ");
    visitor.finds_no(Role::TextBox);
    let added = practice.added(note).await;
    assert_eq!((added.len(), added[0].author_id), (1, practice.adaeze));
    let after = practice.kept(note).await;
    assert_eq!(
        (after.state, after.blocks),
        (NoteState::Amended, before.blocks)
    );
}

#[tokio::test]
async fn an_empty_addendum_is_never_signed() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let mut visitor = practice
        .clinician(&format!("{}/addenda", note_at(note)))
        .await;
    // The program in the browser holds the button until there is something. Without it the server says so.
    visitor.fill("Addendum text", " \n ");
    visitor.press(button("Sign addendum")).await;
    assert_eq!(visitor.status(), 422);
    visitor.finds_no(Role::AlertDialog);
    let field = visitor.find(Role::TextBox.named("Addendum text"));
    let mistake = field.mistake().unwrap();
    assert!(
        mistake.ends_with("Write what has to be added to the note."),
        "{mistake}"
    );
    let confirm = json!({ "text": " ", "step": "confirm" });
    let answer = types(
        &mut visitor,
        &format!("{}/addenda", note_at(note)),
        &confirm,
    )
    .await;
    assert_eq!(answer.status(), 422);
    assert!(practice.added(note).await.is_empty());
}

#[tokio::test]
async fn whoever_goes_back_from_the_question_keeps_the_text_and_can_discard_it() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let mut visitor = practice
        .clinician(&format!("{}/addenda", note_at(note)))
        .await;
    visitor.fill("Addendum text", "The dose is 20 mg.");
    visitor.press(button("Sign addendum")).await;
    visitor.press(button("Cancel")).await;
    visitor.finds_no(Role::AlertDialog);
    assert_eq!(
        visitor.find(Role::TextBox.named("Addendum text")).value(),
        "The dose is 20 mg."
    );
    visitor.press("Discard addendum").await;
    assert_eq!(visitor.address(), note_at(note));
    visitor.finds_no(Role::TextBox);
    visitor.press(Role::Link.named("Add addendum")).await;
    assert_eq!(
        visitor.find(Role::TextBox.named("Addendum text")).value(),
        ""
    );
    assert!(practice.added(note).await.is_empty());
}

#[tokio::test]
async fn a_refused_addendum_stays_in_its_field() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let there = format!("/bff/v0/notes/{note}/addenda");
    let mut visitor = practice
        .clinician(&format!("{}/addenda", note_at(note)))
        .await;
    visitor.fill("Addendum text", "The dose is 20 mg.");
    visitor.press(button("Sign addendum")).await;
    practice.api.is_silent("POST", &there);
    // The second time not even the note comes. The question still has the text.
    for path in ["", "/addenda"] {
        let question = Role::AlertDialog.named("Sign this addendum?");
        visitor
            .press(button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?"))
            .await;
        assert_eq!(visitor.status(), 422);
        visitor
            .find(question)
            .says("It is not certain whether this was saved.");
        visitor.find(question).says("The dose is 20 mg.");
        assert!(practice.added(note).await.is_empty());
        let gone = format!("/bff/v0/notes/{note}{path}");
        practice.api.is_silent("GET", &gone);
    }
    visitor
        .press(button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?"))
        .await;
    visitor.press("Cancel").await;
    let field = visitor.find(Role::TextBox.named("Addendum text"));
    assert_eq!(field.value(), "The dose is 20 mg.");
}

#[tokio::test]
async fn the_same_words_on_another_day_are_another_addendum() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let there = format!("{}/addenda", note_at(note));
    let mut visitor = practice.clinician(&there).await;
    for count in 1..=2 {
        visitor.open(&there).await;
        visitor.fill("Addendum text", "Called, no answer.");
        visitor.press(button("Sign addendum")).await;
        visitor
            .press(button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?"))
            .await;
        visitor.sees("Addendum signed");
        assert_eq!(practice.added(note).await.len(), count);
    }
    // This one was begun when there was one, so the second is the same that is sent once more.
    let form = json!({ "text": "Called, no answer.", "step": "confirm", "there": 1 });
    types(&mut visitor, &there, &form).await;
    assert_eq!(practice.added(note).await.len(), 2);
}

#[tokio::test]
async fn whoever_adds_something_without_seeing_what_is_there_is_not_told_that_it_was_added() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let there = format!("{}/addenda", note_at(note));
    let sign = button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?");
    let mut visitor = practice.clinician(&there).await;
    visitor.fill("Addendum text", "Called, no answer.");
    visitor.press(button("Sign addendum")).await;
    visitor.press(sign).await;
    visitor.sees("Addendum signed");
    // The next day it is the same, and the page comes without what was added before.
    let refusal = json!({ "type": "about:blank", "title": "Unavailable", "status": 503 });
    let added = format!("/bff/v0/notes/{note}/addenda");
    practice.api.says_once("GET", &added, 503, &refusal);
    visitor.open(&there).await;
    visitor.sees("the addenda of this note");
    for text in ["Called, no answer.", "Reached at last."] {
        visitor.fill("Addendum text", text);
        visitor.press(button("Sign addendum")).await;
        visitor.press(sign).await;
        if text == "Called, no answer." {
            assert_eq!(visitor.status(), 422);
            visitor.does_not_see("Addendum signed");
            let question = visitor.find(Role::AlertDialog.named("Sign this addendum?"));
            question.says("You have added the same words to this note before.");
            assert_eq!(practice.added(note).await.len(), 1);
            // Now it is seen, and signed on purpose.
            visitor.press(sign).await;
        }
        visitor.sees("Addendum signed");
        practice.api.says_once("GET", &added, 503, &refusal);
        visitor.open(&there).await;
    }
    assert_eq!(practice.added(note).await.len(), 3);
}

#[tokio::test]
async fn an_addendum_that_is_sent_twice_is_there_once() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let there = format!("{}/addenda", note_at(note));
    let mut visitor = practice.clinician(&there).await;
    let form = json!({ "text": "The dose is 20 mg.", "step": "confirm", "there": 0 });
    for _ in 0..2 {
        // The answer to the first one got lost on the way.
        let answer = types(&mut visitor, &there, &form).await;
        assert_eq!(answer.status(), 303);
    }
    assert_eq!(practice.added(note).await.len(), 1);
    // The same words from somebody else are an addendum of their own.
    practice.is_here_now(practice.bjorn).await;
    types(&mut visitor, &there, &form).await;
    assert_eq!(practice.added(note).await.len(), 2);
}

/// The addendum is there, nobody hears of it, and the session is over by then. Whoever signs in again and sends it once
/// more is told that it is signed, and the record says it once.
#[tokio::test]
async fn an_addendum_whose_answer_got_lost_with_the_session_is_there_once() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let mut visitor = practice
        .clinician(&format!("{}/addenda", note_at(note)))
        .await;
    visitor.fill("Addendum text", "The dose is 20 mg.");
    visitor.press(button("Sign addendum")).await;
    let added = format!("/bff/v0/notes/{note}/addenda");
    practice.api.loses_the_answer("POST", &added);
    // Before it is saved there is nothing. When the page looks again the session is over.
    let over = json!({ "title": "Nobody is signed in" });
    practice.api.says_once("GET", &added, 401, &over);
    let nothing =
        json!({ "data": [], "page": { "page": 1, "pageSize": 100, "total": 0, "totalPages": 0 } });
    practice.api.answers_once("GET", &added, &nothing);
    visitor
        .press(button("Sign addendum").within(Role::AlertDialog, "Sign this addendum?"))
        .await;
    assert_eq!(visitor.status(), 401);
    visitor.sees("What you typed is still here and is not shown.");
    visitor.does_not_see("20 mg");
    visitor.does_not_see("Addendum signed");
    assert_eq!(practice.added(note).await.len(), 1);
    for (name, value) in practice.server.signed_in("clinician").cookies() {
        visitor.plant(&name, &value);
    }
    visitor.press("Send it again").await;
    visitor.sees("Addendum signed");
    visitor.sees("The dose is 20 mg.");
    assert_eq!(practice.added(note).await.len(), 1);
}

#[tokio::test]
async fn whoever_may_not_write_can_add_nothing() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    let there = format!("{}/addenda", note_at(note));
    let mut visitor = practice.signed_in("front-desk", &there).await;
    visitor.sees("Signed and locked");
    visitor.finds_no(Role::TextBox);
    visitor.finds_no("Add addendum");
    let form = json!({ "text": "Written at the front desk.", "step": "confirm" });
    assert_eq!(types(&mut visitor, &there, &form).await.status(), 422);
    assert!(practice.added(note).await.is_empty());
}

#[tokio::test]
async fn a_note_waits_for_the_second_signature_of_one_person() {
    let practice = practice().await;
    let waits = practice
        .signed_note(json!({ "cosignerId": practice.adaeze }))
        .await;
    let mut visitor = practice.clinician(&note_at(waits)).await;
    visitor.sees("This note still needs the cosignature of Adaeze Okafor, MD.");
    visitor.press(Role::Link.named("Cosign note")).await;
    let question = visitor.find(Role::AlertDialog.named("Cosign this note?"));
    question.says("Cosigning as Adaeze Okafor, MD.");
    question.says("Your cosignature is added to the signed note and cannot be taken back.");
    assert_eq!(practice.kept(waits).await.cosigned_at, None);
    visitor.press(button("Cosign note")).await;
    assert_eq!(visitor.address(), note_at(waits));
    visitor.sees("Note cosigned");
    visitor.sees("Cosigned by Adaeze Okafor, MD Cosigned at ");
    visitor.does_not_see("still needs the cosignature");
    visitor.finds_no("Cosign note");
    assert!(practice.kept(waits).await.cosigned_at.is_some());
    // There is no second time.
    visitor.open(&format!("{}/cosign", note_at(waits))).await;
    visitor.finds_no(Role::AlertDialog);
}

#[tokio::test]
async fn nobody_else_can_give_the_second_signature() {
    let practice = practice().await;
    let others = practice
        .signed_note(json!({ "cosignerId": practice.bjorn, "signedById": practice.adaeze }))
        .await;
    let nobody = practice.signed_note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(others)).await;
    visitor.sees("This note still needs the cosignature of Bjorn Testberg, MD.");
    for note in [others, nobody] {
        let there = format!("{}/cosign", note_at(note));
        visitor.open(&there).await;
        visitor.sees("Signed and locked");
        visitor.finds_no(Role::AlertDialog);
        visitor.finds_no("Cosign note");
        assert_eq!(types(&mut visitor, &there, &json!({})).await.status(), 422);
        assert_eq!(practice.kept(note).await.cosigned_at, None);
    }
}

#[tokio::test]
async fn a_signer_who_is_not_among_the_staff_any_more_is_not_made_up() {
    let practice = practice().await;
    let note = practice.signed_note(json!({})).await;
    practice.api.is_silent("GET", "/bff/v0/users");
    let visitor = practice.clinician(&note_at(note)).await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("Signed by Name not available on 11 Aug 2026, 16:42.");
    visitor.sees("Sleeps badly.");
}
