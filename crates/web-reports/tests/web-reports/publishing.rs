//! Publishing a version of a form.

use openrunic_api_forms::path::publish_definition;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::forms::FormStatus;

use crate::support::{Practice, practice, problem, send};

const DRAFT: &str = "/admin/forms?form=sports-physical";
const ASK: &str = "/admin/forms/publish?form=sports-physical";

/// The question, for the draft of the demo practice.
async fn asked(practice: &Practice) -> Visitor {
    let mut visitor = practice.at("clinician", DRAFT).await;
    visitor.press(Role::Link.named("Publish version 1")).await;
    assert_eq!(visitor.address(), ASK);
    visitor
}

fn question(visitor: &Visitor) -> String {
    let dialogs = [Role::AlertDialog, Role::Dialog].map(|role| visitor.all(role));
    let mut dialogs = dialogs.iter().flatten();
    dialogs.next().unwrap().text()
}

#[tokio::test]
async fn a_draft_is_published_once_somebody_has_said_yes() {
    let practice = practice().await;
    let mut visitor = asked(&practice).await;
    let before = practice.versions("sports-physical").await;
    assert_eq!(before[0].status, FormStatus::Draft);
    let question = question(&visitor);
    assert!(question.contains("Publish version 1?"), "{question}");
    assert!(question.contains(&before[0].title), "{question}");
    assert!(question.contains("can never be edited again"), "{question}");
    assert!(practice.sent().is_empty(), "nothing has happened yet");

    visitor.press(Role::Button.named("Publish version 1")).await;
    assert_eq!(visitor.address(), DRAFT);
    visitor.sees("Version 1 is published");
    visitor.sees(&format!(
        "{} can be filled in from now on.",
        before[0].title
    ));
    visitor.sees("Version 1 is published and cannot change.");
    // Whoever changes it at the same moment is noticed by the API as well.
    let seen = before[0].updated_at.to_string().replace(':', "%3A");
    let seen = format!("?unchangedSince={seen}");
    let sent = practice.api.took("POST", &publish_definition(before[0].id));
    assert!(sent.address.ends_with(&seen), "{}", sent.address);
    let after = practice.versions("sports-physical").await;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].status, FormStatus::Published);
    assert!(after[0].published_at.is_some());
    assert_eq!(after[0].definition, before[0].definition);
}

#[tokio::test]
async fn whoever_goes_back_publishes_nothing() {
    let practice = practice().await;
    let mut visitor = asked(&practice).await;
    visitor.press(Role::Link.named("Back to the form")).await;
    assert_eq!(visitor.address(), DRAFT);
    assert!(practice.sent().is_empty());
}

#[tokio::test]
async fn a_version_that_is_published_is_never_changed_or_published_again() {
    let practice = practice().await;
    let before = practice.versions("adult-intake").await;
    let newest = before.last().unwrap();
    let mut visitor = practice
        .at("admin", "/admin/forms/publish?form=adult-intake")
        .await;
    let question = question(&visitor);
    let title = format!("Version {} is published and cannot change.", newest.version);
    assert!(question.contains(&title), "{question}");
    assert!(
        question.contains("There is nothing left to publish in it."),
        "{question}"
    );
    let button = format!("Publish version {}", newest.version);
    visitor.finds_no(Role::Button.named(&button));

    let address = "/admin/forms/publish?form=adult-intake";
    let asked = practice.api.asked().len();
    let seen = format!("seen={}", newest.updated_at);
    let (status, _) = send(&mut visitor, address, &seen).await;
    assert_eq!(status, 422);
    let asked = practice.api.asked().split_off(asked);
    assert!(asked.iter().all(|asked| asked.method == "GET"), "{asked:?}");
    assert_eq!(practice.versions("adult-intake").await, before);
}

#[tokio::test]
async fn a_form_with_a_mistake_says_which_field_has_it_and_leads_there() {
    let practice = practice().await;
    let mut visitor = practice
        .at("clinician", "/admin/forms?form=adult-intake&field=smoker")
        .await;
    // Another question is only asked of those who smoke.
    visitor.press(Role::Button.named("Remove")).await;
    let versions = practice.versions("adult-intake").await;
    let draft = versions.last().unwrap();
    let publish = format!("Publish version {}", draft.version);
    visitor.press(Role::Link.named(&publish)).await;

    let question = question(&visitor);
    let title = format!("Version {} cannot be published yet", draft.version);
    assert!(question.contains(&title), "{question}");
    let why = "It depends on a question that is no longer in the form.";
    assert!(question.contains(why), "{question}");
    visitor.finds_no(Role::Button.named(&publish));

    // Whoever sends it all the same gets the same answer.
    let address = "/admin/forms/publish?form=adult-intake";
    let seen = format!("seen={}", draft.updated_at);
    let (status, page) = send(&mut visitor, address, &seen).await;
    assert_eq!(status, 422);
    assert!(page.contains(why));
    let after = practice.versions("adult-intake").await;
    assert_eq!(after, versions);

    let fields = draft.definition["fields"].as_array().unwrap();
    let field = fields
        .iter()
        .find(|field| field.get("conditions").is_some());
    let label = field.unwrap()["label"].as_str().unwrap();
    visitor.press(Role::Link.named(label)).await;
    assert_eq!(visitor.find("Label").value(), label);
}

#[tokio::test]
async fn a_form_that_asks_nothing_cannot_be_published() {
    let practice = practice().await;
    let mut visitor = practice.at("clinician", "/admin/forms/new").await;
    visitor.fill("Name", "Sleep diary");
    visitor.choose("Where it is filled in", "Portal intake");
    visitor.press("Create the draft").await;
    let why = "The form asks nothing yet. Add a question to it.";
    visitor.does_not_see(why);
    visitor.press(Role::Link.named("Publish version 1")).await;

    let question = question(&visitor);
    assert!(question.contains("Version 1 cannot be published yet"));
    assert!(question.contains(why), "{question}");
    visitor.finds_no(Role::Button.named("Publish version 1"));
    let draft = practice.versions("sleep-diary").await;

    // Whoever sends it all the same gets the same answer.
    let address = "/admin/forms/publish?form=sleep-diary";
    let seen = format!("seen={}", draft[0].updated_at);
    let (status, page) = send(&mut visitor, address, &seen).await;
    assert_eq!(status, 422);
    assert!(page.contains(why));
    assert_eq!(practice.versions("sleep-diary").await, draft);
}

#[tokio::test]
async fn nobody_publishes_what_they_have_not_seen() {
    let practice = practice().await;
    let mut visitor = asked(&practice).await;
    let mut other = practice.at("admin", &format!("{DRAFT}&field=sport")).await;
    other.fill("Label", "What do you play?");
    other.press("Save field").await;

    visitor.press(Role::Button.named("Publish version 1")).await;
    assert_eq!(visitor.status(), 422);
    let text = question(&visitor);
    assert!(
        text.contains("Somebody has changed this form since you opened it."),
        "{text}"
    );
    let versions = practice.versions("sports-physical").await;
    assert_eq!(versions[0].status, FormStatus::Draft);

    // Now it has been shown, so the next yes counts.
    visitor.press(Role::Button.named("Publish version 1")).await;
    visitor.sees("Version 1 is published");
}

#[tokio::test]
async fn what_the_server_has_against_it_is_said_and_nothing_is_claimed() {
    let practice = practice().await;
    let mut visitor = asked(&practice).await;
    let id = practice.versions("sports-physical").await[0].id;
    let address = publish_definition(id);
    let refusal = problem(409, "Version 1 is published already.");
    practice.api.says("POST", &address, 409, &refusal);
    visitor.press(Role::Button.named("Publish version 1")).await;
    assert_eq!(visitor.status(), 422);
    let text = question(&visitor);
    assert!(text.contains("Version 1 is published already."), "{text}");

    practice.api.is_silent("POST", &address);
    visitor.press(Role::Button.named("Publish version 1")).await;
    visitor.sees("It is not certain whether this was saved");
    visitor.does_not_see("can be filled in from now on");
}

#[tokio::test]
async fn whoever_may_only_read_forms_publishes_none() {
    let practice = practice().await;
    let before = practice.versions("sports-physical").await;
    let mut visitor = practice.at("front-desk", DRAFT).await;
    visitor.finds_no(Role::Link.named("Publish version 1"));
    visitor.open(ASK).await;
    visitor.sees("Your role can read forms and does not include changing or publishing them.");
    visitor.finds_no(Role::AlertDialog);
    let seen = format!("seen={}", before[0].updated_at);
    let (status, page) = send(&mut visitor, ASK, &seen).await;
    assert_eq!(status, 422);
    assert!(page.contains("Your role does not include access to"));
    assert_eq!(practice.versions("sports-physical").await, before);
}

#[tokio::test]
async fn a_question_about_nothing_is_a_page_that_is_not_there() {
    let practice = practice().await;
    let visitor = practice
        .at("admin", "/admin/forms/publish?form=nobody-has-this")
        .await;
    assert_eq!(visitor.status(), 404);
}
