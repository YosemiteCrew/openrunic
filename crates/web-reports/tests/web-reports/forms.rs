//! The forms of the practice and the builder.

use openrunic_api_forms::path::{DEFINITIONS, SUBMISSIONS, definition};
use openrunic_api_platform::path::ME;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::tables::forms::{FormStatus, FormSubmission};
use serde_json::{Value, json};

use crate::support::{Practice, nothing_yet, practice, problem, rows_of, send};

const INTAKE: &str = "/admin/forms?form=adult-intake";
const DRAFT: &str = "/admin/forms?form=sports-physical";
const PUBLISH: &str = "/admin/forms/publish?form=sports-physical";

/// The whole name of a button that begins with these words. A field on the canvas says after its label what it is.
fn whole(visitor: &Visitor, words: &str) -> String {
    let buttons = visitor.all(Role::Button);
    let mut names = buttons.iter().map(Element::name);
    names.find(|name| name.starts_with(words)).unwrap()
}

/// Presses the one button that begins with these words.
async fn press(visitor: &mut Visitor, words: &str) {
    let name = whole(visitor, words);
    visitor.press(Role::Button.named(&name)).await;
}

/// The field with this key in the newest version of a form, as it is kept.
async fn kept(practice: &Practice, form: &str, key: &str) -> Value {
    let versions = practice.versions(form).await;
    let newest = versions.last().unwrap();
    let fields = newest.definition["fields"].as_array().unwrap();
    let mut fields = fields.iter().filter(|field| field["key"] == key);
    fields.next().cloned().unwrap()
}

/// The labels of the fields of a form, as they are kept.
fn labels(definition: &Value) -> Vec<&str> {
    let fields = definition["fields"].as_array().unwrap().iter();
    fields
        .map(|field| field["label"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn it_opens_with_a_published_version_and_says_that_this_one_cannot_change() {
    let practice = practice().await;
    let visitor = practice.at("clinician", "/admin/forms").await;
    let versions = practice.versions("adult-intake").await;
    let newest = versions.last().unwrap();
    assert_eq!(newest.status, FormStatus::Published);
    let (number, next) = (newest.version, newest.version + 1);

    visitor.sees(&format!("Version {number}, published"));
    visitor.sees(&format!("Version {number} is published and cannot change."));
    visitor.sees(&format!("Editing anything starts draft version {next}."));
    let publish = visitor.find(Role::Link.named(&format!("Publish version {next}")));
    assert!(publish.is_disabled(), "there is no draft yet");

    let mut answers = practice.rows::<FormSubmission>().await;
    answers.retain(|answer| answer.form_definition_id == newest.id);
    let word = if answers.len() == 1 {
        "response"
    } else {
        "responses"
    };
    visitor.sees(&format!("{} {word}", answers.len()));
}

#[tokio::test]
async fn the_canvas_has_every_field_below_the_heading_of_its_section() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", INTAKE).await;
    let versions = practice.versions("adult-intake").await;
    let definition = &versions.last().unwrap().definition;
    let names: Vec<_> = visitor
        .all(Role::Button)
        .iter()
        .map(Element::name)
        .collect();
    let mut names = names.iter();
    // They stand there in the order in which they are asked.
    for label in labels(definition) {
        assert!(names.any(|name| name.starts_with(label)), "{label}");
    }
    assert_eq!(
        whole(&visitor, "Do you smoke?"),
        "Do you smoke? yes or no Required"
    );
    visitor.sees("Show when Do you smoke? is Yes");

    // Nothing is chosen yet, and the properties say what to do.
    visitor.sees("Select a field on the canvas to change its label");
    visitor.finds_no("Label");
    press(&mut visitor, "Do you smoke?").await;
    assert_eq!(
        visitor.address(),
        "/admin/forms?form=adult-intake&field=smoker"
    );
    assert_eq!(visitor.find("Label").value(), "Do you smoke?");
    assert!(visitor.find(Role::Checkbox.named("Required")).is_on());
    let chosen = whole(&visitor, "Do you smoke?");
    assert!(visitor.find(Role::Button.named(&chosen)).is_on());

    // A heading has properties as well, and nobody answers it.
    press(&mut visitor, "Lifestyle").await;
    assert_eq!(visitor.find("Label").value(), "Lifestyle");
    visitor.finds_no(Role::Checkbox.named("Required"));
}

#[tokio::test]
async fn a_field_from_the_catalogue_begins_the_next_version_and_is_open() {
    let practice = practice().await;
    let before = practice.versions("adult-intake").await;
    let published = before.last().unwrap();
    let next = published.version + 1;
    let mut visitor = practice.at("clinician", INTAKE).await;
    press(&mut visitor, "Add Short text").await;

    visitor.sees(&format!("Draft version {next} saved"));
    visitor.sees(&format!("Version {next}, draft"));
    visitor.does_not_see("is published and cannot change");
    assert_eq!(visitor.find("Label").value(), "Short text");
    assert!(whole(&visitor, "Short text").starts_with("Short text short text"));

    let after = practice.versions("adult-intake").await;
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(
        after[..before.len()],
        before,
        "what was published stays as it was"
    );
    let draft = after.last().unwrap();
    assert_eq!((draft.version, draft.status), (next, FormStatus::Draft));
    // It is the last one of the first section.
    let labels = labels(&draft.definition);
    let place = labels
        .iter()
        .position(|label| *label == "Short text")
        .unwrap();
    assert_eq!(labels[place + 1], "Lifestyle");
    assert_eq!(labels.len(), self::labels(&published.definition).len() + 1);

    // The next one goes into the same draft.
    press(&mut visitor, "Add Number").await;
    visitor.sees(&format!("Draft version {next} saved"));
    let again = practice.versions("adult-intake").await;
    assert_eq!(again.len(), after.len());
    let field = kept(&practice, "adult-intake", "number1").await;
    assert_eq!(field["promote"], json!({ "graphable": true }));
    assert!(visitor.find(Role::Checkbox.named("Graphable")).is_on());
}

#[tokio::test]
async fn a_draft_keeps_its_own_number() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    visitor.sees("Version 1, draft");
    visitor.find(Role::Link.named("Publish version 1"));
    press(&mut visitor, "Add Date").await;
    visitor.sees("Draft version 1 saved");
    let versions = practice.versions("sports-physical").await;
    assert_eq!(versions.len(), 1);
    assert!(labels(&versions[0].definition).contains(&"Date"));
}

#[tokio::test]
async fn what_somebody_types_about_a_field_is_kept_and_can_be_read_on_the_canvas() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    let before = kept(&practice, "sports-physical", "sport").await;
    press(&mut visitor, before["label"].as_str().unwrap()).await;
    visitor.fill("Label", "  Which sport?  ");
    visitor.fill("Help text", "The one you train for.");
    visitor.untick(Role::Checkbox.named("Required"));
    visitor.press("Save field").await;

    assert_eq!(whole(&visitor, "Which sport?"), "Which sport? short text");
    assert_eq!(visitor.find("Help text").value(), "The one you train for.");
    assert!(!visitor.find(Role::Checkbox.named("Required")).is_on());
    let mut expected = before;
    expected["label"] = json!("Which sport?");
    expected["helpText"] = json!("The one you train for.");
    expected.as_object_mut().unwrap().remove("required");
    assert_eq!(kept(&practice, "sports-physical", "sport").await, expected);

    visitor.tick(Role::Checkbox.named("Required"));
    visitor.fill("Help text", "");
    visitor.press("Save field").await;
    assert_eq!(
        whole(&visitor, "Which sport?"),
        "Which sport? short text Required"
    );
    let field = kept(&practice, "sports-physical", "sport").await;
    assert_eq!(field["required"], true);
    assert_eq!(field.get("helpText"), None);
}

#[tokio::test]
async fn an_answer_is_graphed_only_when_somebody_wants_it() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    press(&mut visitor, "Add Scale").await;
    assert_eq!(whole(&visitor, "Scale"), "Scale scale Graphable");
    let mark = visitor.find(Role::Checkbox.named("Graphable"));
    assert_eq!(
        mark.description(),
        "No graph shows these answers yet. The mark is kept with the form."
    );
    visitor.untick(Role::Checkbox.named("Graphable"));
    visitor.press("Save field").await;
    assert_eq!(whole(&visitor, "Scale"), "Scale scale");
    assert_eq!(
        kept(&practice, "sports-physical", "scale1")
            .await
            .get("promote"),
        None
    );
    visitor.tick(Role::Checkbox.named("Graphable"));
    visitor.press("Save field").await;
    let field = kept(&practice, "sports-physical", "scale1").await;
    assert_eq!(field["promote"]["graphable"], true);
}

#[tokio::test]
async fn a_field_depends_on_an_answer_until_that_is_cleared() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    press(&mut visitor, "Add Yes or no").await;
    let sport = kept(&practice, "sports-physical", "sport").await;
    let label = sport["label"].as_str().unwrap();
    press(&mut visitor, label).await;

    visitor.fill("Show when", "whenever somebody likes");
    visitor.press("Save field").await;
    assert_eq!(visitor.status(), 422);
    let mistake = visitor.find("Show when").mistake().unwrap();
    assert!(mistake.contains("Write it as in the example"), "{mistake}");
    assert_eq!(visitor.find("Show when").value(), "whenever somebody likes");

    visitor.fill("Show when", "show when yes or no is YES");
    visitor.press("Save field").await;
    let sentence = "Show when Yes or no is Yes";
    assert_eq!(visitor.find("Show when").value(), sentence);
    assert!(whole(&visitor, label).ends_with(sentence));
    let expected = json!([{
        "effect": "show",
        "when": { "kind": "compare", "field": "boolean1", "operator": "equals", "value": true },
    }]);
    let conditions = kept(&practice, "sports-physical", "sport").await["conditions"].clone();
    assert_eq!(conditions, expected);

    visitor.fill("Show when", "");
    visitor.press("Save field").await;
    visitor.does_not_see(sentence);
    let field = kept(&practice, "sports-physical", "sport").await;
    assert_eq!(field.get("conditions"), None);
}

#[tokio::test]
async fn a_list_begins_with_one_choice_and_takes_others() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    press(&mut visitor, "Add Single select").await;
    assert_eq!(visitor.find("Choices").value(), "Option 1");
    visitor.fill("Choices", "Never\n\n Sometimes \nNever");
    visitor.press("Save field").await;
    let mistake = visitor.find("Choices").mistake().unwrap();
    assert!(mistake.contains("Two choices are the same."), "{mistake}");

    visitor.fill("Choices", "Never\nSometimes");
    visitor.press("Save field").await;
    let options = kept(&practice, "sports-physical", "singleSelect1").await["options"].clone();
    let expected = json!([
        { "value": "never", "label": "Never" },
        { "value": "sometimes", "label": "Sometimes" },
    ]);
    assert_eq!(options, expected);

    // A text field has none, and a coded one says from which system its codes are.
    press(&mut visitor, "Add Coded lookup").await;
    visitor.finds_no("Choices");
    assert_eq!(visitor.find("Code system").chosen(), "ICD-10-CM");
    visitor.choose("Code system", "RxNorm");
    visitor.press("Save field").await;
    assert_eq!(visitor.find("Code system").chosen(), "RxNorm");
}

#[tokio::test]
async fn a_field_needs_a_label_and_nothing_else_that_was_typed_is_lost() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", &format!("{DRAFT}&field=sport"))
        .await;
    let before = practice.versions("sports-physical").await;
    visitor.fill("Label", " ");
    visitor.fill("Help text", "Any of them.");
    visitor.press("Save field").await;
    assert_eq!(visitor.status(), 422);
    let mistake = visitor
        .find(Role::TextBox.named("Label"))
        .mistake()
        .unwrap();
    assert!(mistake.contains("Give the field a label."), "{mistake}");
    assert_eq!(visitor.find("Help text").value(), "Any of them.");
    assert_eq!(practice.versions("sports-physical").await, before);
}

#[tokio::test]
async fn a_field_can_be_moved_and_taken_out() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    press(&mut visitor, "Add Date").await;
    let order = async || {
        let versions = practice.versions("sports-physical").await;
        let labels = labels(&versions[0].definition)
            .into_iter()
            .map(str::to_owned);
        labels.collect::<Vec<_>>()
    };
    let before = order().await;
    assert_eq!(before.last().unwrap(), "Date");
    assert!(visitor.find(Role::Button.named("Move down")).is_disabled());

    visitor.press("Move up").await;
    let mut expected = before.clone();
    let end = expected.len() - 1;
    expected.swap(end - 1, end);
    assert_eq!(order().await, expected);
    // It is still open, so that it can go on.
    assert_eq!(visitor.find("Label").value(), "Date");
    visitor.press("Move down").await;
    assert_eq!(order().await, before);

    visitor.press("Remove").await;
    visitor.finds_no("Label");
    assert_eq!(order().await, before[..end]);
}

#[tokio::test]
async fn nobody_writes_over_what_somebody_else_has_changed_in_between() {
    let practice = practice().await;
    let mut one = practice
        .at("clinician", &format!("{DRAFT}&field=sport"))
        .await;
    let mut other = practice.at("admin", &format!("{DRAFT}&field=sport")).await;
    other.fill("Label", "What do you play?");
    other.press("Save field").await;
    let theirs = practice.versions("sports-physical").await;

    one.fill("Label", "Which sport?");
    one.press("Save field").await;
    assert_eq!(one.status(), 422);
    one.sees("Somebody has changed this form since you opened it.");
    assert_eq!(practice.versions("sports-physical").await, theirs);
    // What it looks like now is shown, beside what was typed.
    assert!(whole(&one, "What do you play?").contains("short text"));
    assert_eq!(one.find("Label").value(), "Which sport?");
    one.sees(
        "This is saved by now, where it is not what you have typed: Label What do you play? Label",
    );

    one.press("Save field").await;
    one.sees("Draft version 1 saved");
    let field = kept(&practice, "sports-physical", "sport").await;
    assert_eq!(field["label"], "Which sport?");
}

#[tokio::test]
async fn whoever_goes_on_instead_leaves_what_somebody_else_has_saved() {
    let practice = practice().await;
    let mut one = practice
        .at("clinician", &format!("{DRAFT}&field=sport"))
        .await;
    let mut other = practice.at("admin", &format!("{DRAFT}&field=sport")).await;
    other.fill("Help text", "One is enough.");
    other.untick("Required");
    other.press("Save field").await;
    let theirs = practice.versions("sports-physical").await;

    // Nothing was typed here. It is still what the field was before, and would undo what the other one has done.
    press(&mut one, "Clearance").await;
    assert_eq!(one.status(), 422);
    one.sees("Somebody has changed this form since you opened it.");
    one.sees("Help text One is enough. Required No");
    press(&mut one, "Clearance").await;
    assert_eq!(one.address(), format!("{DRAFT}&field=sportsHeading"));
    assert_eq!(practice.versions("sports-physical").await, theirs);
}

#[tokio::test]
async fn what_was_typed_goes_along_whatever_is_pressed_next() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    press(&mut visitor, "Add Date C").await;
    let mut number = 0;
    for button in [
        "Move up",
        "Move down",
        "Clearance",
        "Add Number",
        "Publish version 1",
    ] {
        press(&mut visitor, "Date").await;
        number += 1;
        let label = format!("Date {number}");
        visitor.fill("Label", &label);
        press(&mut visitor, button).await;
        assert_eq!(visitor.status(), 200, "{button}");
        let field = kept(&practice, "sports-physical", "date1").await;
        assert_eq!(field["label"], label, "{button}");
        if button == "Publish version 1" {
            assert_eq!(visitor.address(), format!("{PUBLISH}&field=date1"));
        } else {
            visitor.sees("Draft version 1 saved");
        }
    }
}

#[tokio::test]
async fn enter_in_a_field_saves_it_and_does_not_publish() {
    let practice = practice().await;
    let field = format!("{DRAFT}&field=sport");
    let mut visitor = practice.at("clinician", &field).await;
    visitor.fill("Label", "Which sport?");
    visitor.press_enter("Label").await;
    assert_eq!(visitor.address(), field);
    visitor.sees("Draft version 1 saved");
    let kept = kept(&practice, "sports-physical", "sport").await;
    assert_eq!(kept["label"], "Which sport?");
}

#[tokio::test]
async fn whoever_goes_on_without_a_word_changes_nothing() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", &format!("{INTAKE}&field=smoker"))
        .await;
    press(&mut visitor, "Pain right now").await;
    assert_eq!(visitor.address(), format!("{INTAKE}&field=pain"));
    assert_eq!(visitor.find("Label").value(), "Pain right now");
    visitor.does_not_see("saved");
    assert!(practice.sent().is_empty(), "looking begins no version");
}

#[tokio::test]
async fn a_mistake_keeps_somebody_at_the_field_that_has_it() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", &format!("{DRAFT}&field=sport"))
        .await;
    visitor.fill("Label", " ");
    press(&mut visitor, "Publish version 1").await;
    assert_eq!(visitor.status(), 422);
    visitor.finds_no(Role::AlertDialog);
    let mistake = visitor.find(Role::TextBox.named("Label")).mistake();
    assert_eq!(mistake.unwrap(), "Give the field a label.");
    assert!(practice.sent().is_empty());
}

#[tokio::test]
async fn every_button_of_the_builder_can_be_told_apart_after_a_change() {
    // The program in the browser gives the focus back to the element with the same id. A press changes the form.
    let practice = practice().await;
    let visitor = practice
        .at("clinician", &format!("{DRAFT}&field=sport"))
        .await;
    for button in [
        "Save field",
        "Move up",
        "Move down",
        "Remove",
        "Add Date C",
        "Sport",
        "Clearance",
    ] {
        let name = whole(&visitor, button);
        let id = visitor
            .find(Role::Button.named(&name))
            .attribute("id")
            .map(str::to_owned);
        assert!(id.is_some_and(|id| !id.is_empty()), "{button}");
    }
}

#[tokio::test]
async fn what_is_changed_while_the_page_asks_for_it_is_kept_as_well() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", &format!("{DRAFT}&field=sport"))
        .await;
    let id = practice.versions("sports-physical").await[0].id;
    let answer = problem(409, "The form was changed in between.");
    // The page says which version it has read, and the API has the last word.
    practice.api.says("PATCH", &definition(id), 409, &answer);
    visitor.fill("Label", "Which sport?");
    visitor.press("Save field").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("The form was changed in between.");
    assert_eq!(visitor.find("Label").value(), "Which sport?");
    let asked = practice.api.asked();
    let change = asked.iter().find(|asked| asked.method == "PATCH").unwrap();
    assert!(
        change.address.contains("unchangedSince="),
        "{}",
        change.address
    );
}

#[tokio::test]
async fn an_old_version_can_be_read_and_takes_no_change() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", INTAKE).await;
    press(&mut visitor, "Add Date").await;
    let versions = practice.versions("adult-intake").await;
    let [.., old, new] = versions.as_slice() else {
        panic!("there are two of them now");
    };
    visitor.choose("Version", &format!("Version {}, published", old.version));
    // The program sends the choice by itself. Without it there is a button beside it.
    visitor.press(Role::Button.named("Show")).await;
    let address = format!("/admin/forms?form=adult-intake&version={}", old.id);
    assert_eq!(visitor.address(), address);
    visitor.sees(&format!(
        "Version {} is published and cannot change.",
        old.version
    ));
    visitor.sees(&format!(
        "Edits are collecting in draft version {}.",
        new.version
    ));
    assert!(
        visitor
            .find(Role::Button.named(&whole(&visitor, "Add Date")))
            .is_disabled()
    );

    // Whatever the page offers, a change to it would throw away what came after it.
    let seen = old.updated_at;
    let sent = format!("kind=date&seen={seen}");
    let (status, page) = send(&mut visitor, &address, &sent).await;
    assert_eq!(status, 422);
    assert!(page.contains("Somebody has changed this form since you opened it."));
    assert_eq!(practice.versions("adult-intake").await, versions);

    let there = format!("Open version {}", new.version);
    visitor.press(Role::Link.named(&there)).await;
    visitor.sees(&format!("Version {}, draft", new.version));
}

#[tokio::test]
async fn another_form_can_be_chosen() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", INTAKE).await;
    let newest = practice.versions("phq-9").await.pop().unwrap();
    visitor.choose("Form", &format!("{} (Encounter)", newest.title));
    visitor.press(Role::Button.named("Show")).await;
    visitor.sees(&format!("Version {}, published", newest.version));
    let fields = labels(&newest.definition);
    assert!(whole(&visitor, fields[0]).starts_with(fields[0]));
    // The version of the form before is not one of this form, and that is no mistake of anybody.
    assert_eq!(visitor.status(), 200);
}

#[tokio::test]
async fn the_preview_shows_the_form_as_it_will_be_filled_in() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", INTAKE).await;
    visitor.tick(Role::Switch.named("Preview"));
    visitor.press(Role::Button.named("Preview this form")).await;
    assert!(
        visitor.address().contains("preview=portal"),
        "{}",
        visitor.address()
    );
    let versions = practice.versions("adult-intake").await;
    visitor.sees(&format!("Preview: {}", versions.last().unwrap().title));
    visitor.finds_no(Role::Button.named("Save field"));
    assert!(visitor.find(Role::Switch.named("Preview")).is_on());

    let field = visitor.find(Role::TextBox.named("Do you smoke? (required)"));
    assert!(
        field.attribute("readonly").is_some(),
        "nobody fills it in here"
    );
    visitor.sees("Show when Do you smoke? is Yes");
    assert_eq!(visitor.find("Rendered as").chosen(), "Patient portal");

    visitor.choose("Rendered as", "Staff, compact");
    visitor.press("Change the preview").await;
    assert_eq!(visitor.find("Rendered as").chosen(), "Staff, compact");
    visitor.untick(Role::Switch.named("Preview"));
    visitor.press(Role::Button.named("Preview this form")).await;
    whole(&visitor, "Add Short text");
}

#[tokio::test]
async fn a_list_in_the_preview_says_its_choices_and_a_text_does_not() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", DRAFT).await;
    press(&mut visitor, "Add Single select").await;
    visitor.open(&format!("{DRAFT}&preview=staff")).await;
    let list = visitor.find(Role::TextBox.named("Single select"));
    assert_eq!(list.attribute("placeholder"), Some("Option 1"));
    let sport = kept(&practice, "sports-physical", "sport").await;
    let label = format!("{} (required)", sport["label"].as_str().unwrap());
    let text = visitor.find(Role::TextBox.named(&label));
    assert_eq!(text.attribute("placeholder").unwrap_or_default(), "");
}

#[tokio::test]
async fn what_the_builder_cannot_add_is_shown_and_stays_as_it_is() {
    let practice = practice().await;
    let draft = practice.versions("sports-physical").await.remove(0);
    let mut changed = draft.definition;
    let began = json!({ "key": "began", "type": "date", "label": "Began" });
    let rest = json!({
        "key": "rest",
        "type": "staticText",
        "label": "Rest",
        "text": "Rest for a day after a fall.",
    });
    let seasons = json!({
        "key": "seasons",
        "type": "repeatingGroup",
        "label": "Seasons",
        "fields": [{ "key": "season", "type": "shortText", "label": "Which season" }],
    });
    changed["fields"] = json!([began, rest, seasons]);
    let another = practice.demo.signed_in_as("clinician");
    let changes = json!({ "definition": changed });
    let answer = another.patch(&definition(draft.id), &changes).await;
    assert_eq!(answer.status, 200, "{}", answer.text());

    let mut visitor = practice.at("clinician", DRAFT).await;
    assert!(whole(&visitor, "Seasons").contains("Asked each time: Which season"));
    press(&mut visitor, "Began").await;
    visitor.fill("Label", "When it began");
    visitor.press("Save field").await;
    visitor.open(&format!("{DRAFT}&preview=portal")).await;
    visitor.find(Role::TextBox.named("When it began"));
    visitor.sees("Rest for a day after a fall.");
    visitor.find(Role::TextBox.named("Which season"));
    assert_eq!(kept(&practice, "sports-physical", "rest").await, rest);
    assert_eq!(kept(&practice, "sports-physical", "seasons").await, seasons);
}

/// A form that nobody has put anything into.
fn blank() -> Value {
    json!({
        "id": "00000000-0000-4000-8000-000000000001",
        "key": "blank",
        "version": 1,
        "status": "DRAFT",
        "title": "A blank one",
        "description": null,
        "bindTo": "PATIENT",
        "definition": { "fields": [] },
        "compiled": null,
        "promotionManifest": null,
        "publishedAt": null,
        "retiredAt": null,
        "createdAt": "2026-08-11T08:00:00.000Z",
        "updatedAt": "2026-08-11T08:00:00.000Z",
    })
}

#[tokio::test]
async fn a_form_without_a_field_says_what_to_do() {
    let (api, _, mut visitor) = nothing_yet("admin").await;
    api.answers("GET", DEFINITIONS, &rows_of(&[blank()]));
    visitor.open("/admin/forms").await;
    visitor.sees("There are no fields yet. Add the first one from the field types.");
    let form = visitor.find(Role::Combobox.named("Form"));
    assert_eq!(form.chosen(), "A blank one (Demographics)");
    visitor.sees("0 responses");
    visitor.open("/admin/forms?preview=portal").await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("Preview: A blank one");
}

/// None of them is shown here, so whose they are makes no difference.
#[tokio::test]
async fn answers_in_closed_charts_count_as_well() {
    let (api, _, mut visitor) = nothing_yet("admin").await;
    api.answers("GET", DEFINITIONS, &rows_of(&[blank()]));
    let mut answers = rows_of(&[]);
    answers["page"]["total"] = json!(2);
    answers["leftOut"] = json!(3);
    api.answers("GET", SUBMISSIONS, &answers);
    visitor.open("/admin/forms").await;
    visitor.sees("5 responses");
    let asked = api.took("GET", SUBMISSIONS).address;
    assert!(asked.contains("leaveOutClosed=true"), "{asked}");
}

#[tokio::test]
async fn whoever_may_only_read_forms_is_told_so_and_can_change_none() {
    let practice = practice().await;
    let mut visitor = practice
        .at("front-desk", &format!("{DRAFT}&field=sport"))
        .await;
    visitor.sees("Your role can read forms and does not include changing or publishing them.");
    visitor.finds_no(Role::Link.named("Publish version 1"));
    visitor.finds_no(Role::Link.named("Build a form"));
    for button in ["Add Short text", "Save field", "Remove"] {
        let name = whole(&visitor, button);
        assert!(
            visitor.find(Role::Button.named(&name)).is_disabled(),
            "{button}"
        );
    }
    assert!(visitor.find("Label").is_disabled());

    // The page only leaves out what the API refuses anyway.
    let before = practice.versions("sports-physical").await;
    let seen = before[0].updated_at;
    let sent = format!("kind=date&seen={seen}");
    let (status, page) = send(&mut visitor, DRAFT, &sent).await;
    assert_eq!(status, 422);
    assert!(page.contains("Your role does not include access to"));
    assert_eq!(practice.versions("sports-physical").await, before);
}

#[tokio::test]
async fn whoever_may_not_see_forms_sees_none() {
    let practice = practice().await;
    let visitor = practice.at("biller", "/admin/forms").await;
    visitor.sees("Your role does not include access to form definitions.");
    visitor.does_not_see("Do you smoke?");
    visitor.does_not_see("No forms yet");
}

#[tokio::test]
async fn a_form_that_is_not_there_is_a_page_that_is_not_there() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", "/admin/forms?form=nobody-has-this")
        .await;
    assert_eq!(visitor.status(), 404);
    let nowhere = "/admin/forms?form=nobody-has-this";
    let (status, _) = send(&mut visitor, nowhere, "kind=date").await;
    assert_eq!(status, 404);

    // A field that is gone is only not open.
    visitor.open(&format!("{INTAKE}&field=gone")).await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("Select a field on the canvas");
    let seen = practice
        .versions("adult-intake")
        .await
        .pop()
        .unwrap()
        .updated_at;
    let address = format!("{INTAKE}&field=gone&preview=portal");
    let sent = format!("label=Something&seen={seen}");
    let (status, page) = send(&mut visitor, &address, &sent).await;
    assert_eq!(status, 422);
    assert!(page.contains("This field is no longer in the form. Choose another one."));
}

#[tokio::test]
async fn a_practice_without_forms_can_build_one() {
    let (api, _, mut visitor) = nothing_yet("admin").await;
    visitor.open("/admin/forms").await;
    visitor.sees("No forms yet");
    let way = visitor.find(Role::Link.named("Build a form"));
    assert_eq!(way.attribute("href"), Some("/admin/forms/new"));

    // Whoever may not build one is not sent to do it.
    let practice = practice().await;
    let person = practice.demo.signed_in_as("read-only");
    let me: Value = person.get(ME).await.json().unwrap();
    api.answers("GET", ME, &me);
    visitor.reload().await;
    visitor.sees("No forms yet");
    visitor.finds_no(Role::Link.named("Build a form"));
}

#[tokio::test]
async fn forms_without_an_answer_can_be_asked_for_again() {
    let practice = practice().await;
    practice.api.is_silent("GET", DEFINITIONS);
    let visitor = practice.at("admin", INTAKE).await;
    assert_eq!(visitor.status(), 200);
    let alert = visitor.find(Role::Alert);
    alert.says("openrunic could not reach the server, so form definitions did not load.");
    visitor.does_not_see("No forms yet");
    let again = visitor.find(Role::Link.named("Try again"));
    assert_eq!(again.attribute("href"), Some(INTAKE));
}

#[tokio::test]
async fn a_change_without_an_answer_keeps_what_was_typed() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", &format!("{INTAKE}&field=smoker"))
        .await;
    practice.api.is_silent("POST", DEFINITIONS);
    visitor.fill("Label", "Do you smoke at all?");
    visitor.press("Save field").await;
    visitor.sees("It is not certain whether this was saved");
    visitor.does_not_see("saved. It can be filled in");
    assert_eq!(visitor.find("Label").value(), "Do you smoke at all?");
}

#[tokio::test]
async fn the_palette_leads_to_the_preview_and_to_a_new_form_but_publishes_nothing() {
    let practice = practice().await;
    let visitor = practice.at("clinician", DRAFT).await;
    let commands: Vec<_> = visitor
        .all(Role::Option)
        .iter()
        .map(Element::name)
        .collect();
    let has = |words: &str| commands.iter().any(|command| command.contains(words));
    assert!(
        has("Preview this form") && has("Build a form"),
        "{commands:?}"
    );
    assert!(!has("Publish"), "{commands:?}");
}

#[tokio::test]
async fn all_of_it_can_be_read_in_spanish() {
    let practice = practice().await;
    let mut visitor = practice.server.signed_in("clinician");
    visitor.reads("es");
    visitor.open(&format!("{INTAKE}&field=smoker")).await;
    for english in [
        "Canvas",
        "Field types",
        "Show when",
        "Save field",
        "published",
    ] {
        visitor.does_not_see(english);
    }
}
