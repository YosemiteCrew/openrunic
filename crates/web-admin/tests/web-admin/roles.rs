//! What each role allows.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::practice::RolePermission;

use crate::support::{names, practice};

const ROLES: &str = "/admin/users/roles";

/// The sentence about the role that is chosen.
fn sentence(visitor: &Visitor, role: &str) -> String {
    visitor.find(Role::Region.named(role)).text()
}

#[tokio::test]
async fn every_cell_says_which_capability_of_which_role_it_is() {
    let practice = practice().await;
    let visitor = practice.admin(ROLES).await;
    let table = visitor.find(Role::Table);
    let cells = table.all(Role::Checkbox);
    let (roles, capabilities) = (6, 11);
    assert_eq!(cells.len(), roles * capabilities);
    assert_eq!(table.all(Role::ColumnHeader).len(), roles + 1);
    for name in [
        "Sign notes for Provider",
        "Read the audit trail for Administrator",
    ] {
        assert!(visitor.find(name).is_on(), "{name}");
    }
    assert!(!visitor.find("Sign notes for Biller").is_on());

    // As many are ticked as the practice has on record, and not one more.
    let ticked = cells.iter().filter(|cell| cell.is_on()).count();
    let on_record: Vec<RolePermission> = practice.every().await;
    assert_eq!(ticked, on_record.len());
}

/// No route of the API changes what a role allows. A box that could be ticked, or a button that could be pressed, would
/// say that something was changed.
#[tokio::test]
async fn nothing_on_it_can_be_changed_and_it_says_so() {
    let practice = practice().await;
    let visitor = practice.admin(ROLES).await;
    let dialog = visitor.find(Role::Dialog.named("Role permissions"));
    dialog.says("This control is a demonstration");
    dialog.says("would not change authorisation");
    dialog.says("What somebody can open is decided when they sign in");
    dialog.says("This is what the practice has on record for each of them.");
    assert!(
        dialog
            .all(Role::Checkbox)
            .iter()
            .all(|cell| cell.is_disabled())
    );
    assert!(visitor.find("Save role permissions").is_disabled());
}

#[tokio::test]
async fn a_role_is_said_in_a_sentence_and_another_one_can_be_chosen() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/users/roles?status=ACTIVE").await;
    visitor.choose("Summarise", "Biller");
    visitor.press(Role::Button.named("Summarise")).await;
    let biller = sentence(&visitor, "Biller");
    assert!(
        biller.contains("Can submit claims, view charts, post payments."),
        "{biller}"
    );
    assert!(biller.contains("Cannot "), "{biller}");
    assert!(biller.contains("sign notes"), "{biller}");

    visitor.choose("Summarise", "Provider");
    visitor.press(Role::Button.named("Summarise")).await;
    assert!(sentence(&visitor, "Provider").contains("sign notes"));
    // What the list behind it shows is not lost on the way.
    visitor.press("Cancel").await;
    assert_eq!(visitor.address(), "/admin/users?status=ACTIVE");
}

#[tokio::test]
async fn a_role_that_allows_nothing_is_said_to() {
    let practice = practice().await;
    let new = serde_json::json!({ "key": "volunteer", "name": "Volunteer", "isSystem": false });
    let volunteer: openrunic_database::tables::practice::Role =
        practice.demo.insert(&new).await.unwrap();
    let address = format!("{ROLES}?summary={}", volunteer.id);
    let visitor = practice.admin(&address).await;
    let volunteer = sentence(&visitor, "Volunteer");
    assert!(
        volunteer.contains("Nothing is on record that this role allows."),
        "{volunteer}"
    );
}

/// A practice may have permissions that this app has no word for. They are called what the practice wrote about them.
#[tokio::test]
async fn a_permission_without_a_word_is_called_what_the_practice_calls_it() {
    let practice = practice().await;
    let new = serde_json::json!({ "key": "garden.water", "description": "Water the plants." });
    let water: openrunic_database::tables::practice::Permission =
        practice.demo.insert(&new).await.unwrap();
    let biller = practice
        .demo
        .id_of::<openrunic_database::tables::practice::Role>("key", "biller");
    let biller = biller.await.unwrap();
    let new = serde_json::json!({ "roleId": biller, "permissionId": water.id });
    practice.demo.insert::<RolePermission>(&new).await.unwrap();
    let visitor = practice.admin(&format!("{ROLES}?summary={biller}")).await;
    assert!(visitor.find("Water the plants. for Biller").is_on());
    visitor.sees("garden.water");
    assert!(sentence(&visitor, "Biller").contains("water the plants"));
}

/// In a sentence a capability begins with a small letter, but an abbreviation is none without its capitals.
#[tokio::test]
async fn an_abbreviation_stays_one_in_the_sentence() {
    let practice = practice().await;
    let new = serde_json::json!({ "key": "keys.make", "description": "API keys can be made." });
    let keys: openrunic_database::tables::practice::Permission =
        practice.demo.insert(&new).await.unwrap();
    let biller = practice
        .demo
        .id_of::<openrunic_database::tables::practice::Role>("key", "biller");
    let biller = biller.await.unwrap();
    let new = serde_json::json!({ "roleId": biller, "permissionId": keys.id });
    practice.demo.insert::<RolePermission>(&new).await.unwrap();
    let visitor = practice.admin(&format!("{ROLES}?summary={biller}")).await;
    let biller = sentence(&visitor, "Biller");
    assert!(biller.contains("API keys can be made"), "{biller}");
    assert!(biller.contains("submit claims"), "{biller}");
}

#[tokio::test]
async fn whoever_may_not_see_roles_cannot_open_it() {
    let practice = practice().await;
    let visitor = practice.at("front-desk", ROLES).await;
    assert_eq!(visitor.status(), 403);
    visitor.find(Role::Alert).says("role permissions");
    visitor.finds_no(Role::Checkbox);
    assert!(practice.asked("/bff/v0/roles").is_empty());

    let visitor = practice.at("read-only", ROLES).await;
    assert_eq!(names(&visitor, Role::Dialog), ["Role permissions"]);
}
