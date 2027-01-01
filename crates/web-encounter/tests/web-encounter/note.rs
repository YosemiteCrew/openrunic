//! A note while somebody writes it. Whatever happens on the way, everything that was typed is in the note or on the
//! page, and nothing that somebody else has written is gone.

use jiff::SignedDuration;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::clinical::NoteState;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, blocks, button, note_at, practice, types};

const SAVE: &str = "Save draft";
const DISCARD: &str = "Discard my text and open the saved note";

/// What one of the fields says.
fn field(visitor: &Visitor, block: &str) -> String {
    visitor.find(Role::TextBox.named(block)).value()
}

#[tokio::test]
async fn the_page_says_whose_note_it_is_and_when_the_visit_was() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let visitor = practice.clinician(&note_at(note)).await;
    visitor.find(Role::Heading.named("Visit note"));
    visitor.sees("Follow-up, 12 Aug 2026, Adaeze Okafor, MD");
    // The family name comes first, because the tab of a browser has little room.
    assert_eq!(visitor.tab(), "PATIENTSSON, Tess - Visit note");
    visitor.sees("Nothing is signed yet, so this note carries no signature block. Written 12 Aug 2026 by Adaeze Okafor, MD.");
}

#[tokio::test]
async fn the_chart_in_short_stands_beside_the_note() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let rail = visitor.find(Role::Complementary.named("Beside the page"));
    rail.says("Tess Patientsson");
    rail.says("Peanut");
    let chart = format!("/patients/{}", practice.tess);
    let links = rail.all(Role::Link);
    assert!(
        links
            .iter()
            .any(|link| link.attribute("href").unwrap().starts_with(&chart))
    );
    // A note can be written without it.
    practice
        .api
        .is_silent("GET", &format!("/bff/v0/patients/{}", practice.tess));
    visitor.reload().await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("this patient's chart");
    assert_eq!(field(&visitor, "Subjective"), "Sleeps badly.");
}

#[tokio::test]
async fn a_draft_and_an_unsigned_note_say_what_they_are() {
    let practice = practice().await;
    let unsigned = practice.note(json!({})).await;
    let draft = practice.note(json!({ "state": "DRAFT" })).await;
    let mut visitor = practice.clinician(&note_at(unsigned)).await;
    visitor.sees(
        "This note is unsigned. Signing locks the text into the record; addenda remain possible.",
    );
    visitor.open(&note_at(draft)).await;
    visitor.sees("This note is a draft. It is not part of the record until it is signed.");
    visitor.does_not_see("This note is unsigned.");
}

#[tokio::test]
async fn a_note_that_is_not_there_and_one_that_does_not_come_say_so() {
    let practice = practice().await;
    let nowhere = Uuid::now_v7();
    let mut visitor = practice.clinician(&note_at(nowhere)).await;
    assert_eq!(visitor.status(), 404);
    visitor.sees("this visit note");
    // It was never a part of the record, so the visit has none.
    let mistaken = practice.note(json!({ "state": "ENTERED_IN_ERROR" })).await;
    visitor.open(&note_at(mistaken)).await;
    visitor.sees("No note for this visit");
    visitor.does_not_see("Sleeps badly.");
    let note = practice.note(json!({})).await;
    let path = format!("/bff/v0/notes/{note}");
    practice.api.is_silent("GET", &path);
    visitor.open(&note_at(note)).await;
    assert_eq!(visitor.status(), 503);
    visitor.sees("this visit note");
    visitor.find(Role::Link.named("Try again"));
}

#[tokio::test]
async fn every_block_is_a_field_with_its_text_and_says_what_belongs_there() {
    let practice = practice().await;
    // A browser leaves out a line break that comes first in a field. Whoever typed one has typed it.
    let texts = [
        "\nSleeps badly.",
        "",
        "Essential hypertension.",
        "Continue lisinopril.\n\nReview in May.",
    ];
    let note = practice.note(json!({ "blocks": blocks(texts) })).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let hints = [
        (
            "Subjective",
            "What the patient reports, in their words where it matters.",
        ),
        (
            "Objective",
            "Measurements and examination. Vital signs are recorded in the chart.",
        ),
        (
            "Assessment",
            "The clinical picture, and the coded problems it maps to.",
        ),
        (
            "Plan",
            "What happens next, and what it writes to the chart.",
        ),
    ];
    for ((name, hint), text) in hints.into_iter().zip(texts) {
        let block = visitor.find(Role::TextBox.named(name));
        assert_eq!(
            (block.value(), block.description()),
            (text.to_owned(), hint.to_owned())
        );
        visitor.find(Role::Heading.named(name));
        visitor.find(button(&format!(
            "Insert a command in {}",
            name.to_lowercase()
        )));
    }
    visitor.press(button(SAVE)).await;
    assert_eq!(practice.says(note).await, texts);
}

#[tokio::test]
async fn what_somebody_typed_is_in_the_note_and_the_page_says_since_when() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.does_not_see("Saved at");
    visitor.fill("Plan", "Stop lisinopril & <b>start</b> amlodipine.");
    visitor.press(button(SAVE)).await;
    assert_eq!(
        (visitor.status(), visitor.address()),
        (200, &*note_at(note))
    );
    visitor.find(Role::Status).says("Draft saved at 10:20.");
    let plan = "Stop lisinopril & <b>start</b> amlodipine.";
    assert_eq!(field(&visitor, "Plan"), plan);
    let kept = practice.says(note).await;
    assert_eq!(
        kept,
        [
            "Sleeps badly.",
            "BP 128/80 mmHg.",
            "Essential hypertension.",
            plan
        ]
    );
    assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
    // Nothing is said about it to the next one who opens it.
    let next = practice.clinician(&note_at(note)).await;
    assert_eq!(field(&next, "Plan"), plan);
    next.does_not_see("Saved at");
}

/// Everything that is in the form of a window that was opened with the note as it is now.
async fn window(practice: &Practice, note: Uuid) -> Value {
    let kept = practice.kept(note).await;
    let [subjective, objective, assessment, plan] = practice.says(note).await;
    json!({
        "window": Uuid::now_v7(), "seen": kept.updated_at,
        "subjective": subjective, "objective": objective, "assessment": assessment, "plan": plan,
    })
}

#[tokio::test]
async fn a_note_is_saved_while_somebody_types_and_only_the_note_is_asked_for() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut form = window(&practice, note).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let before = practice.api.asked().len();
    for plan in ["Review", "Review in May."] {
        form["plan"] = plan.into();
        let answer = types(&mut visitor, &note_at(note), &form).await;
        assert_eq!(answer.status(), 200);
        let page = String::from_utf8(answer.into_body()).unwrap();
        // A screen reader would say it after every sentence, so it stands beside the place that is read out.
        assert!(page.contains("Saved at 10:20."), "{page}");
        assert!(!page.contains("Draft saved"), "{page}");
        assert_eq!(practice.says(note).await[3], plan);
    }
    let path = format!("/bff/v0/notes/{note}");
    let (reads, writes) = (format!("GET {path}"), format!("PATCH {path}"));
    assert_eq!(
        practice.asked_since(before),
        [&*reads, &*writes, &*reads, &*writes]
    );
}

#[tokio::test]
async fn the_same_text_a_second_time_changes_nothing() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut form = window(&practice, note).await;
    form["plan"] = "Review in May.".into();
    let mut visitor = practice.clinician(&note_at(note)).await;
    types(&mut visitor, &note_at(note), &form).await;
    let first = practice.kept(note).await;
    let before = practice.api.asked().len();
    // The answer to the first one got lost, so the browser sends it again.
    let answer = types(&mut visitor, &note_at(note), &form).await;
    assert_eq!(answer.status(), 200);
    assert_eq!(practice.kept(note).await.updated_at, first.updated_at);
    assert_eq!(
        practice.asked_since(before),
        [format!("GET /bff/v0/notes/{note}")]
    );
}

#[tokio::test]
async fn a_text_that_arrives_late_does_not_take_the_place_of_a_newer_one() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut form = window(&practice, note).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let begun = practice.server.now();
    practice.server.passes(SignedDuration::from_secs(5));
    form["plan"] = "Review in May.".into();
    types(&mut visitor, &note_at(note), &form).await;
    // It was sent first and took longer.
    practice.server.is_at(begun);
    form["plan"] = "Review".into();
    types(&mut visitor, &note_at(note), &form).await;
    assert_eq!(practice.says(note).await[3], "Review in May.");
}

/// Whoever closes the tab while a text is on its way sends what is there once more. Both can look at the note
/// before one of them has written.
#[tokio::test]
async fn of_two_texts_that_overlap_the_newer_one_stays_and_is_written_once() {
    let practice = practice().await;
    for late in ["Review in May.", "Review"] {
        let note = practice.note(json!({})).await;
        let mut form = window(&practice, note).await;
        let mut visitor = practice.clinician(&note_at(note)).await;
        let as_it_was = serde_json::to_value(practice.kept(note).await).unwrap();
        let begun = practice.server.now();
        practice.server.passes(SignedDuration::from_secs(5));
        form["plan"] = "Review in May.".into();
        types(&mut visitor, &note_at(note), &form).await;
        let written = practice.kept(note).await.updated_at;

        practice.server.is_at(begun);
        practice
            .api
            .answers_once("GET", &format!("/bff/v0/notes/{note}"), &as_it_was);
        form["plan"] = late.into();
        let answer = types(&mut visitor, &note_at(note), &form).await;
        assert_eq!(answer.status(), 200, "{late}");
        assert_eq!(practice.says(note).await[3], "Review in May.", "{late}");
        assert_eq!(practice.kept(note).await.updated_at, written, "{late}");
    }
}

/// The page looks at the note a moment before a colleague saves it, and writes a moment after.
#[tokio::test]
async fn whoever_is_a_moment_too_late_sees_what_the_note_says_now() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let mut colleague = practice.clinician(&note_at(note)).await;
    let as_it_was = serde_json::to_value(practice.kept(note).await).unwrap();
    colleague.fill("Plan", "Refer to cardiology.");
    colleague.press(button(SAVE)).await;
    let path = format!("/bff/v0/notes/{note}");
    practice.api.answers_once("GET", &path, &as_it_was);
    visitor.fill("Plan", "Review in May.");
    visitor.press(button(SAVE)).await;
    visitor.sees("This note was changed somewhere else");
    visitor.sees("Saved in the meantime Refer to cardiology.");
    assert_eq!(field(&visitor, "Plan"), "Review in May.");
    assert_eq!(practice.says(note).await[3], "Refer to cardiology.");
}

/// Another program can write a note without the blocks that this page has.
#[tokio::test]
async fn a_note_without_some_of_the_blocks_shows_everything_it_has() {
    let practice = practice().await;
    let all = json!([
        { "type": "paragraph", "key": "plan", "text": "Review in May." },
        { "type": "table", "key": "vitals", "text": "Pulse 72 per minute." },
        { "type": "paragraph", "key": "plan", "text": "Dictated by the resident." },
    ]);
    let note = practice.note(json!({ "blocks": all })).await;
    let visitor = practice.clinician(&note_at(note)).await;
    assert_eq!(field(&visitor, "Plan"), "Review in May.");
    visitor.find(Role::Heading.named("More in this note"));
    visitor.sees("Pulse 72 per minute.");
    visitor.sees("Dictated by the resident.");
}

#[tokio::test]
async fn what_a_note_has_besides_its_blocks_stays_in_it_and_on_the_page() {
    let practice = practice().await;
    let mut all = blocks(["Sleeps badly.", "", "", ""]);
    let others = [
        json!({ "type": "table", "key": "vitals", "text": "Pulse 72 per minute.", "rows": [1, 2] }),
        json!({ "type": "paragraph", "text": "Dictated by the resident." }),
    ];
    all.as_array_mut().unwrap().extend(others.clone());
    let note = practice.note(json!({ "blocks": all })).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.find(Role::Heading.named("More in this note"));
    visitor.sees("Pulse 72 per minute.");
    visitor.sees("Dictated by the resident.");
    visitor.fill("Plan", "Review in May.");
    visitor.press(button(SAVE)).await;
    let kept = practice.kept(note).await.blocks;
    for other in others {
        assert!(
            kept.contains(other.as_object().unwrap()),
            "{other} is gone from {kept:?}"
        );
    }
    assert_eq!(practice.says(note).await[3], "Review in May.");
}

#[tokio::test]
async fn two_windows_never_write_over_each_other() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut first = practice.clinician(&note_at(note)).await;
    let mut second = practice.clinician(&note_at(note)).await;
    second.fill("Plan", "Refer to cardiology.");
    second.press(button(SAVE)).await;

    first.fill("Plan", "Review in May.");
    first.fill("Objective", "BP 131/84 mmHg.");
    first.press(button(SAVE)).await;
    first.sees("This note was changed somewhere else");
    first.sees("What you typed may not be saved yet.");
    assert_eq!(field(&first, "Plan"), "Review in May.");
    assert_eq!(field(&first, "Objective"), "BP 131/84 mmHg.");
    // Beside each block that differs stands what is in the note. The other two have nothing beside them.
    first.sees("Saved in the meantime Refer to cardiology.");
    first.sees("Saved in the meantime BP 128/80 mmHg.");
    first.does_not_see("Saved in the meantime Sleeps badly.");
    assert_eq!(practice.says(note).await[3], "Refer to cardiology.");
    // Neither typing on nor pressing it again decides anything.
    first.press(button(SAVE)).await;
    first.press(button("Sign note")).await;
    first.finds_no(Role::AlertDialog);
    assert_eq!(practice.says(note).await[3], "Refer to cardiology.");

    first.press(button("Save my text instead")).await;
    first.does_not_see("This note was changed somewhere else");
    // Somebody has asked for that, so it is read out. What is saved by itself is not.
    first.find(Role::Status).says("Draft saved at 10:20.");
    assert_eq!(practice.says(note).await[3], "Review in May.");
    // That was a decision about what stood there, and not about whatever comes next.
    second.fill("Plan", "Refer to cardiology today.");
    second.press(button(SAVE)).await;
    second.sees("This note was changed somewhere else");
    second.sees("Saved in the meantime Review in May.");
    assert_eq!(practice.says(note).await[3], "Review in May.");
}

#[tokio::test]
async fn a_decision_counts_only_for_the_text_that_somebody_has_seen() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut first = practice.clinician(&note_at(note)).await;
    let mut second = practice.clinician(&note_at(note)).await;
    second.fill("Plan", "Refer to cardiology.");
    second.press(button(SAVE)).await;
    first.fill("Plan", "Review in May.");
    first.press(button(SAVE)).await;
    second.fill("Plan", "Refer to cardiology today.");
    second.press(button(SAVE)).await;
    first.press(button("Save my text instead")).await;
    first.sees("This note was changed somewhere else");
    first.sees("Saved in the meantime Refer to cardiology today.");
    assert_eq!(field(&first, "Plan"), "Review in May.");
    assert_eq!(practice.says(note).await[3], "Refer to cardiology today.");
}

#[tokio::test]
async fn nothing_goes_into_a_note_that_was_entered_in_error() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let clinician = practice.demo.signed_in_as("clinician");
    let wrong = json!({ "state": "ENTERED_IN_ERROR" });
    let path = format!("/bff/v0/notes/{note}");
    assert_eq!(clinician.patch(&path, &wrong).await.status, 200);
    visitor.finds_no(DISCARD);
    visitor.fill("Plan", "Refer to cardiology.");
    for pressed in [SAVE, "Sign note"] {
        visitor.press(button(pressed)).await;
        visitor.sees("This note was marked as entered in error, so nothing more is saved in it.");
        visitor.finds_no(Role::AlertDialog);
        assert_eq!(field(&visitor, "Plan"), "Refer to cardiology.");
        assert_eq!(practice.says(note).await[3], "Continue lisinopril.");
    }
    // It can never be saved, and nobody gets away from the page with something unsaved. So there is a way out.
    visitor.press(DISCARD).await;
    visitor.sees("No note for this visit");
}

/// Why nothing was heard, and that names and doses have to be checked, stands in these lines.
#[test]
fn what_dictation_says_is_only_hidden_where_the_browser_has_none() {
    let rules = openrunic_web_encounter::STYLES.split('}');
    let mut hiding =
        rules.filter(|rule| rule.contains("or-note-dictation") && rule.contains("display: none"));
    let hides = hiding.next().unwrap();
    assert!(hides.contains(":has(") && !hides.contains(".or-note-dictation p"));
    assert_eq!(hiding.next(), None);
}

#[tokio::test]
async fn the_saved_note_can_be_taken_in_place_of_what_somebody_typed() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut first = practice.clinician(&note_at(note)).await;
    let mut second = practice.clinician(&note_at(note)).await;
    second.fill("Plan", "");
    second.press(button(SAVE)).await;
    first.fill("Plan", "Review in May.");
    first.press(button(SAVE)).await;
    first.sees("This block is empty in the saved note.");
    first.press(DISCARD).await;
    assert_eq!(field(&first, "Plan"), "");
    first.does_not_see("This note was changed somewhere else");
}

#[tokio::test]
async fn somebody_with_the_same_text_is_in_nobodys_way() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut first = practice.clinician(&note_at(note)).await;
    let mut second = practice.clinician(&note_at(note)).await;
    for visitor in [&mut first, &mut second] {
        visitor.fill("Plan", "Review in May.");
        visitor.press(button(SAVE)).await;
        visitor.find(Role::Status).says("Draft saved at 10:20.");
    }
}

#[tokio::test]
async fn everything_that_was_typed_stays_when_the_api_does_not_answer() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let path = format!("/bff/v0/notes/{note}");
    for method in ["PATCH", "GET"] {
        let mut visitor = practice.clinician(&note_at(note)).await;
        visitor.fill("Subjective", "Sleeps well.");
        visitor.fill("Plan", "Review in May.");
        practice.api.is_silent(method, &path);
        visitor.press(button(SAVE)).await;
        visitor.find(Role::Alert);
        visitor.sees("What you typed may not be saved yet.");
        for (block, text) in [("Subjective", "Sleeps well."), ("Plan", "Review in May.")] {
            assert_eq!(field(&visitor, block), text, "{method}");
        }
        assert_eq!(practice.says(note).await[3], "Continue lisinopril.");
    }
}

#[tokio::test]
async fn it_is_saved_as_soon_as_the_api_answers_again() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let path = format!("/bff/v0/notes/{note}");
    practice.api.says(
        "PATCH",
        &path,
        503,
        &json!({ "title": "The database is away." }),
    );
    visitor.fill("Plan", "Review in May.");
    let before = practice.api.asked().len();
    visitor.press(button(SAVE)).await;
    visitor.sees("What you typed may not be saved yet.");
    // Nobody has changed the note, so to ask for the same once more would be of no use.
    let writes = practice.asked_since(before);
    let writes = writes.iter().filter(|asked| asked.starts_with("PATCH"));
    assert_eq!(writes.count(), 1);
    let kept = serde_json::to_value(practice.kept(note).await).unwrap();
    practice.api.answers("PATCH", &path, &kept);
    visitor.press(button(SAVE)).await;
    visitor.find(Role::Status).says("Draft saved at 10:20.");
    let sent = practice.api.took("PATCH", &path);
    assert_eq!(sent.json()["blocks"][3]["text"], "Review in May.");
    // The API is asked to refuse it when somebody else has been faster.
    assert!(sent.address.contains("unchangedSince="), "{}", sent.address);
}

#[tokio::test]
async fn whoever_may_not_write_reads_the_note() {
    let practice = practice().await;
    let note = practice
        .note(json!({ "blocks": blocks(["Sleeps badly.", "", "", ""]) }))
        .await;
    let mut visitor = practice.signed_in("front-desk", &note_at(note)).await;
    visitor.sees("This note is unsigned.");
    visitor.sees("Sleeps badly.");
    visitor.sees("Nothing recorded in this block.");
    visitor.finds_no(Role::TextBox);
    for name in [SAVE, "Sign note"] {
        visitor.finds_no(button(name));
        visitor.finds_no(Role::Option.named(name));
    }
    // Whatever a page offers, the API decides.
    let mut form = window(&practice, note).await;
    form["plan"] = "Written at the front desk.".into();
    for step in ["typing", "save", "sign", "confirm"] {
        form["step"] = step.into();
        let answer = types(&mut visitor, &note_at(note), &form).await;
        assert_eq!(answer.status(), 422, "{step}");
    }
    assert_eq!(practice.says(note).await[3], "");
    assert_eq!(practice.kept(note).await.state, NoteState::Unsigned);
}

#[tokio::test]
async fn a_sentence_can_be_put_into_a_block_without_the_program_in_the_browser() {
    let practice = practice().await;
    let note = practice
        .note(json!({ "blocks": blocks(["Sleeps badly.", "", "Stable.\n", ""]) }))
        .await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let follow_up = "Return in six weeks, sooner if symptoms change.";
    for (block, before, after) in [
        // A space stands between the two where there is nothing yet.
        (
            "Subjective",
            "Sleeps badly.",
            format!("Sleeps badly. {follow_up}"),
        ),
        ("Assessment", "Stable.\n", format!("Stable.\n{follow_up}")),
        ("Plan", "", follow_up.to_owned()),
    ] {
        assert_eq!(field(&visitor, block), before);
        visitor.fill("Objective", "BP 131/84 mmHg.");
        visitor
            .press(button(&format!(
                "Insert a command in {}",
                block.to_lowercase()
            )))
            .await;
        let list = visitor.find(Role::List.named("Note commands"));
        assert_eq!(list.all(Role::Button).len(), 7);
        assert_eq!(field(&visitor, "Objective"), "BP 131/84 mmHg.");
        visitor.press(button("Follow-up Plan Text only")).await;
        assert_eq!(field(&visitor, block), after);
        visitor.finds_no(Role::List.named("Note commands"));
    }
    assert_eq!(practice.says(note).await[3], follow_up);
    // A name that no list has writes nothing.
    let mut form = window(&practice, note).await;
    form["insert"] = "plan.unknown".into();
    types(&mut visitor, &note_at(note), &form).await;
    assert_eq!(practice.says(note).await[3], follow_up);
}

#[tokio::test]
async fn the_program_in_the_browser_finds_everything_it_needs() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let visitor = practice.clinician(&note_at(note)).await;
    for block in ["subjective", "objective", "assessment", "plan"] {
        let name = format!("{}{}", block[..1].to_uppercase(), &block[1..]);
        let field = visitor.find(Role::TextBox.named(&name));
        assert_eq!(field.attribute("id"), Some(&*format!("note-{block}")));
        assert_eq!(
            field.attribute("data-slash"),
            Some(&*format!("#note-{block}-commands"))
        );
    }
    let request = axum::http::Request::get(note_at(note)).body(String::new());
    let mut visitor = visitor;
    let page = String::from_utf8(visitor.send(request.unwrap()).await.into_body()).unwrap();
    // The form saves itself, and what is typed goes along when the session has ended.
    assert!(page.contains(r#"data-live="" data-saves"#));
    assert!(page.contains(r#"name="kept" value="true""#));
    // Every block has its own commands, and its own control for dictating.
    for block in ["subjective", "objective", "assessment", "plan"] {
        assert!(page.contains(&format!(r##"data-dictate="#note-{block}" hidden"##)));
        assert!(page.contains(&format!(r##"data-found="#note-{block}-commands""##)));
        assert!(page.contains(&format!("Dictate into {block}")));
    }
    let writes = r#"data-insert="Return in six weeks, sooner if symptoms change.""#;
    assert_eq!(page.matches(writes).count(), 4);
    // What says that nothing was found stands behind the list, because a list of options has nothing else in it.
    let behind = r#"</div></div><p class="or-small or-slash or-slash__empty" data-none hidden>"#;
    assert_eq!(page.matches(behind).count(), 4);
    // When nobody answers, the program shows both: that it may not be saved, and the way out.
    assert_eq!(page.matches(" data-unsaved ").count(), 2);
    assert!(page.contains("<span data-unsaved data-discard hidden>"));
    // The page never says that a sentence is more than a sentence.
    assert_eq!(page.matches(r#"role="option" data-label="#).count(), 4 * 7);
}

#[tokio::test]
async fn every_way_on_is_in_the_command_palette() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    visitor.fill("Plan", "Review in May.");
    visitor.press(Role::Option.named(SAVE)).await;
    assert_eq!(practice.says(note).await[3], "Review in May.");
    visitor.press(Role::Option.named("Sign note")).await;
    visitor.find(Role::AlertDialog.named("Sign this note?"));
    visitor.press(button("Cancel")).await;
    let chart = visitor.find(Role::Option.named("Open the chart"));
    assert_eq!(
        chart.attribute("href"),
        Some(&*format!("/patients/{}", practice.tess))
    );
}

#[tokio::test]
async fn a_text_that_is_sent_again_in_another_session_comes_back_on_the_whole_page() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let mut form = window(&practice, note).await;
    form["plan"] = "Review in May.".into();
    form["kept"] = "true".into();
    let mut visitor = practice.clinician(&note_at(note)).await;
    practice.server.passes(SignedDuration::from_mins(16));
    let over = types(&mut visitor, &note_at(note), &form).await;
    assert_eq!(over.status(), 401);
    let page = String::from_utf8(over.into_body()).unwrap();
    assert!(!page.contains("Review in May."), "{page}");
    let (_, closed) = page.split_once(r#"name="kept" value=""#).unwrap();
    let (closed, _) = closed.split_once('"').unwrap();
    let mut visitor = practice.clinician(&note_at(note)).await;
    let sent = json!({ "kept": closed });
    let answer = types(&mut visitor, &note_at(note), &sent).await;
    assert_eq!(answer.status(), 200);
    let page = String::from_utf8(answer.into_body()).unwrap();
    for there in ["Review in May.", "PATIENTSSON, Tess", "OR-100482"] {
        assert!(page.contains(there), "{there}: {page}");
    }
    assert_eq!(practice.says(note).await[3], "Review in May.");
}

#[tokio::test]
async fn whoever_presses_something_still_sees_whose_note_it_is() {
    let practice = practice().await;
    let note = practice.note(json!({})).await;
    let form = window(&practice, note).await;
    let mut visitor = practice.clinician(&note_at(note)).await;
    let pressed = [
        ("commands", json!("plan")),
        ("insert", json!("plan.followup")),
        ("over", form["seen"].clone()),
    ];
    for (name, value) in pressed {
        let mut form = form.clone();
        form[name] = value;
        let answer = types(&mut visitor, &note_at(note), &form).await;
        assert_eq!(answer.status(), 200, "{name}");
        let page = String::from_utf8(answer.into_body()).unwrap();
        assert!(page.contains("PATIENTSSON, Tess"), "{name}: {page}");
    }
}
