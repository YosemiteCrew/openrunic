//! One account, and marking it as deactivated.

use openrunic_api_platform::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::practice::{User, UserStatus};
use serde_json::json;
use uuid::Uuid;

use crate::support::{page_of, practice, row, sends};

/// Presses the button that asks whether this account is to be deactivated.
async fn asks(visitor: &mut Visitor) {
    visitor.press("Deactivate account").await;
    visitor.find(Role::AlertDialog);
}

#[tokio::test]
async fn an_account_opens_over_the_list_and_closes_again() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/users?status=ACTIVE").await;
    visitor.press("Open Adaeze Okafor").await;
    let dialog = visitor.find(Role::Dialog.named("Adaeze Okafor"));
    for text in [
        "a.okafor@demo.invalid",
        "Active",
        "Administrator",
        "Cedar Clinic, Birchwood Annex",
        "1999999968",
        "207Q00000X",
        "12 Aug 2026, 10:04",
        "What this person can do",
        "Can configure the practice",
        "This is what the practice has on record.",
    ] {
        dialog.says(text);
    }
    // The heading says who it is, and the one in it says what comes below: no level is left out between them.
    assert_eq!(dialog.all(Role::Heading).len(), 2);
    let closing = visitor.all(Role::Link);
    let closing = closing.iter().filter(|link| link.name() == "Close");
    assert_eq!(closing.count(), 2, "one in the corner and one below");
    visitor
        .press(
            Role::Link
                .named("Close")
                .within(Role::Dialog, "Adaeze Okafor"),
        )
        .await;
    assert_eq!(visitor.address(), "/admin/users?status=ACTIVE");
    visitor.finds_no(Role::Dialog);
}

#[tokio::test]
async fn what_an_account_does_not_say_is_not_left_blank() {
    let practice = practice().await;
    let junie = practice.user("Oyelowo").await;
    let visitor = practice.admin(&page_of(junie.id)).await;
    let dialog = visitor.find(Role::Dialog.named("Junie Oyelowo"));
    dialog.says("NPI Not recorded");
    dialog.says("Taxonomy Not recorded");
    dialog.says("Last active Not recorded");

    let stocka = practice.user("Shelfward").await;
    let visitor = practice.admin(&page_of(stocka.id)).await;
    let dialog = visitor.find(Role::Dialog.named("Stocka Shelfward"));
    dialog.says("No role yet");
    dialog.says("Nothing is on record that this person may do.");
}

/// The account is marked, and nothing stops the person signing in. Whoever has to lock somebody out must not go home
/// because a page has said that it is done.
#[tokio::test]
async fn a_deactivated_account_is_marked_and_the_page_says_what_that_does_not_do() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let mut visitor = practice.admin(&page_of(rosa.id)).await;
    asks(&mut visitor).await;
    let question = visitor.find(Role::AlertDialog.named("Deactivate Rosa Mbeki"));
    question.says("That does not stop them signing in");
    question.says("Nothing is deleted");
    // It stands in the place of the account, because a panel would be over it.
    visitor.finds_no(Role::Dialog.named("Rosa Mbeki"));
    visitor.fill("Type Rosa Mbeki to confirm", "Rosa Mbeki");
    visitor
        .press(Role::Button.named("Deactivate account"))
        .await;

    assert_eq!(visitor.address(), "/admin/users");
    visitor.sees("Rosa Mbeki is marked as deactivated");
    visitor.sees("They can still sign in until their access is withdrawn");
    row(&visitor, "Rosa Mbeki").says("Deactivated");
    assert_eq!(practice.user("Mbeki").await.status, UserStatus::Deactivated);

    visitor.press("Undo").await;
    visitor.sees("Rosa Mbeki is no longer deactivated");
    visitor.sees("The account is marked like this now: Active.");
    assert_eq!(practice.user("Mbeki").await.status, UserStatus::Active);
    // Nobody is asked to close an account that is closed.
    let wren = practice.user("Castellanos").await;
    visitor.open(&page_of(wren.id)).await;
    visitor
        .find(Role::Dialog.named("Wren Castellanos"))
        .says("Deactivated");
    visitor.finds_no("Deactivate account");
    let question = format!("{}?deactivate=true", page_of(wren.id));
    visitor.open(&question).await;
    visitor.finds_no(Role::AlertDialog);
    visitor.find(Role::Dialog.named("Wren Castellanos"));
}

/// The server went away with the answer. Whoever wants to lock somebody out must read that nobody knows whether it worked,
/// and not only that a list is missing.
#[tokio::test]
async fn a_lost_answer_is_said_in_the_question_with_what_was_typed() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let mut visitor = practice.admin(&page_of(rosa.id)).await;
    asks(&mut visitor).await;
    visitor.fill("Type Rosa Mbeki to confirm", "Rosa Mbeki");
    practice.api.is_silent("PATCH", &path::user(rosa.id));
    practice.api.is_silent("GET", path::ME);
    visitor
        .press(Role::Button.named("Deactivate account"))
        .await;
    let question = visitor.find(Role::AlertDialog.named("Deactivate Rosa Mbeki"));
    question.says("It is not certain whether this was saved.");
    let typed = visitor.find("Type Rosa Mbeki to confirm");
    assert_eq!(typed.value(), "Rosa Mbeki");
}

/// The message with "Undo" is shown once. When it did not work, there has to be another way back.
#[tokio::test]
async fn undoing_that_did_not_work_is_said_and_offered_again() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let mut visitor = practice.admin(&page_of(rosa.id)).await;
    asks(&mut visitor).await;
    visitor.fill("Type Rosa Mbeki to confirm", "Rosa Mbeki");
    visitor
        .press(Role::Button.named("Deactivate account"))
        .await;
    practice.api.is_silent("PATCH", &path::user(rosa.id));
    for _ in 0..2 {
        visitor.press("Undo").await;
        assert_eq!(visitor.status(), 422);
        visitor
            .find(Role::AlertDialog.named("Rosa Mbeki is marked as deactivated"))
            .says("It is not certain whether this was saved.");
        let sent = practice.api.took("PATCH", &path::user(rosa.id)).json();
        assert_eq!(sent, json!({ "status": "ACTIVE" }));
    }
}

#[tokio::test]
async fn nobody_is_deactivated_before_the_whole_name_is_typed() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let mut visitor = practice.admin(&page_of(rosa.id)).await;
    asks(&mut visitor).await;
    for typed in ["", "Rosa", "rosa mbeki", "Priya Ramanathan"] {
        visitor.fill("Type Rosa Mbeki to confirm", typed);
        visitor
            .press(Role::Button.named("Deactivate account"))
            .await;
        assert_eq!(visitor.status(), 422);
        let field = visitor.find("Type Rosa Mbeki to confirm");
        assert_eq!(field.value(), typed);
        assert_eq!(
            field.mistake().as_deref(),
            Some("Type Rosa Mbeki to confirm")
        );
        assert_eq!(practice.user("Mbeki").await.status, UserStatus::Active);
    }
    visitor.press("Cancel").await;
    assert_eq!(visitor.address(), page_of(rosa.id));
    visitor.finds_no(Role::AlertDialog);
}

/// Somebody has changed the account while the message with "Undo" was still there. What they did stays.
#[tokio::test]
async fn undoing_does_not_take_back_what_somebody_else_did_since() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let mut visitor = practice.admin(&page_of(rosa.id)).await;
    asks(&mut visitor).await;
    visitor.fill("Type Rosa Mbeki to confirm", "Rosa Mbeki");
    visitor
        .press(Role::Button.named("Deactivate account"))
        .await;
    let open = practice.demo.open().await.unwrap();
    let this = Filter::default().is("id", rosa.id);
    let change = json!({ "status": "SUSPENDED" });
    open.update::<User>(&this, &change).await.unwrap();
    open.commit().await.unwrap();
    visitor.press("Undo").await;
    visitor.sees("The account is marked like this now: Suspended.");
    assert_eq!(practice.user("Mbeki").await.status, UserStatus::Suspended);
}

#[tokio::test]
async fn whoever_may_not_change_accounts_is_not_offered_it() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let mut visitor = practice.at("read-only", &page_of(rosa.id)).await;
    let dialog = visitor.find(Role::Dialog.named("Rosa Mbeki"));
    dialog.says("Front desk");
    visitor.finds_no("Deactivate account");
    let question = format!("{}?deactivate=true", page_of(rosa.id));
    visitor.open(&question).await;
    visitor.finds_no(Role::AlertDialog);
    // Whoever sends the answer all the same gets no further than the API.
    for form in ["typed=Rosa+Mbeki", "was=SUSPENDED"] {
        let (status, _) = sends(&mut visitor, &page_of(rosa.id), form).await;
        assert!([303, 422].contains(&status), "{form}: {status}");
    }
    assert_eq!(practice.user("Mbeki").await.status, UserStatus::Active);
}

#[tokio::test]
async fn whoever_may_not_see_roles_reads_nothing_about_them() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let visitor = practice.at("front-desk", &page_of(rosa.id)).await;
    let dialog = visitor.find(Role::Dialog.named("Rosa Mbeki"));
    dialog.says("Roles Not available to you");
    visitor.does_not_see("What this person can do");
}

#[tokio::test]
async fn an_account_that_is_not_there_is_not_found() {
    let practice = practice().await;
    let mut visitor = practice.server.signed_in("admin");
    for address in [page_of(Uuid::nil()), "/admin/users/nobody".to_owned()] {
        visitor.open(&address).await;
        assert_eq!(visitor.status(), 404);
    }
    visitor.open(&page_of(Uuid::nil())).await;
    visitor
        .find(Role::Alert)
        .says("could not find this account");
}
