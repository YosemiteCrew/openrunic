//! Adding somebody who begins to work here.

use openrunic_api_core::Principal;
use openrunic_api_platform::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::practice::{
    Facility, Role as Bundle, RoleAssignment, User, UserStatus,
};
use openrunic_database::{Filter, testing};
use uuid::Uuid;

use crate::support::{Practice, practice, row, sends};

const NEW: &str = "/admin/users/new";

/// The list with the roles. The one among the filters is called so as well, and lies behind the form.
const ROLE: &str = "Role";

/// Fills in the form for a new biller.
fn fill(visitor: &mut Visitor) {
    visitor.fill("Given name", "Testa");
    visitor.fill("Family name", "Newcomer");
    visitor.fill("Work email", "testa.newcomer@example.org");
    visitor.choose(ROLE, "Biller");
}

/// Where the roles of somebody hold: the names of the facilities, or nothing for the whole practice.
async fn holds(practice: &Practice, family: &str) -> Vec<Option<String>> {
    let user = practice.user(family).await;
    let theirs = Filter::default().is("userId", user.id);
    let given: Vec<RoleAssignment> = practice.demo.rows(&theirs).await.unwrap();
    let facilities: Vec<Facility> = practice.every().await;
    let name = |id| {
        facilities
            .iter()
            .find(|one| Some(one.id) == id)
            .map(|one| one.name.clone())
    };
    let mut holds: Vec<_> = given.iter().map(|given| name(given.facility_id)).collect();
    holds.sort();
    holds
}

#[tokio::test]
async fn a_colleague_gets_an_account_and_a_role_and_the_page_says_that_nobody_wrote_to_them() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    let dialog = visitor.find(Role::Dialog.named("Invite a colleague"));
    dialog.says("It sends no message");
    fill(&mut visitor);
    visitor.tick("Sees patients");
    visitor.press("Add account").await;

    let testa = practice.user("Newcomer").await;
    assert_eq!(visitor.address(), "/admin/users");
    visitor.sees("Testa Newcomer was added");
    visitor.sees("Nobody has written to them.");
    assert_eq!(testa.email, "testa.newcomer@example.org");
    // "Patients can be booked with them then" is true only of an account that is active.
    assert_eq!(testa.status, UserStatus::Active);
    assert!(testa.is_provider);
    // Where whoever adds them works is ticked already.
    let there = Some("Cedar Clinic".to_owned());
    assert_eq!(holds(&practice, "Newcomer").await, [there]);
    let listed = row(&visitor, "Testa Newcomer");
    listed.says("Biller");
    listed.says("Cedar Clinic");
}

/// No page makes the first practice. Whoever begins with one of their own writes it into the database, as the guide says,
/// and does everything else here.
#[tokio::test]
async fn the_first_administrator_of_a_new_practice_adds_their_colleagues() {
    let guide = include_str!("../../../../docs/self-hosting.md");
    let (_, script) = guide.split_once("```sql\n").unwrap();
    let (script, _) = script.split_once("```").unwrap();
    // All tests share a database, and no two practices in it have the same name in their address.
    let script = script.replace("'riverside'", &format!("'{}'", Uuid::new_v4()));
    let address = testing::address(testing::OWNER).await.unwrap();
    let made = testing::administer(&address, &script).await.unwrap();
    let ids: Vec<Uuid> = made.concat().iter().map(|id| id.parse().unwrap()).collect();
    let [tenant, sub, site] = ids[..] else {
        panic!("{made:?}")
    };

    let practice = practice().await;
    let first = Principal {
        subject: sub.to_string(),
        practice: tenant,
        facilities: vec![site],
        ..practice.demo.principal("admin")
    };
    let mut visitor = practice.server.signed_in_with(&practice.demo, first);
    visitor.open(NEW).await;
    fill(&mut visitor);
    visitor.press("Add account").await;
    visitor.sees("Testa Newcomer was added");
    let added = row(&visitor, "Testa Newcomer");
    added.says("Biller");
    added.says("Riverside Clinic");
    row(&visitor, "Exampla Newcomer").says("Administrator");
    // What each role allows is not written down in it, and nothing on the page waits for that.
    visitor.open("/admin/users/roles").await;
    visitor.sees(
        "What somebody can open is decided when they sign in, by the roles that their sign-in has.",
    );
}

/// A role that holds everywhere is given by hand, and never because nobody has looked at the boxes.
#[tokio::test]
async fn a_role_without_a_facility_holds_in_the_whole_practice() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    visitor.sees("With none of them, the role holds in the whole practice.");
    fill(&mut visitor);
    visitor.untick("Cedar Clinic");
    visitor.press("Add account").await;
    assert_eq!(holds(&practice, "Newcomer").await, [None]);
    row(&visitor, "Testa Newcomer").says("All facilities");
}

#[tokio::test]
async fn a_role_holds_only_at_the_facilities_that_are_ticked() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    fill(&mut visitor);
    visitor.tick("Birchwood Annex");
    visitor.untick("Cedar Clinic");
    visitor.tick("Riverbend Annex");
    visitor.press("Add account").await;
    let there = ["Birchwood Annex", "Riverbend Annex"].map(|name| Some(name.to_owned()));
    assert_eq!(holds(&practice, "Newcomer").await, there);
    row(&visitor, "Testa Newcomer").says("Birchwood Annex, Riverbend Annex");
}

#[tokio::test]
async fn nobody_is_added_without_a_name_an_address_and_a_role() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    for field in ["Given name", "Family name", "Work email", ROLE] {
        assert!(
            visitor.find(field).attribute("required").is_some(),
            "{field}"
        );
    }
    // A blank is something for the browser, and nothing for us.
    let (status, page) = sends(&mut visitor, NEW, "givenName=+&familyName=&email=&role=").await;
    assert_eq!(status, 422);
    for field in ["Given name", "Family name", "Work email"] {
        // At the field and in the summary, where nothing else says which field it is about.
        let missing = format!("{field} cannot be left empty.");
        assert_eq!(page.matches(&missing).count(), 2, "{field}");
    }
    let sent = practice
        .api
        .asked()
        .into_iter()
        .filter(|asked| asked.method == "POST");
    assert_eq!(sent.count(), 0);
}

/// What the API has against it stands at its field, and nothing that was typed is lost.
#[tokio::test]
async fn an_address_that_is_taken_is_said_and_everything_typed_stays() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    fill(&mut visitor);
    visitor.fill("Work email", "r.mbeki@cedar.clinic.invalid");
    visitor.tick("Birchwood Annex");
    visitor.untick("Cedar Clinic");
    visitor.press("Add account").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("A user with the email r.mbeki@cedar.clinic.invalid already exists.");
    assert_eq!(visitor.find("Given name").value(), "Testa");
    assert_eq!(
        visitor.find("Work email").value(),
        "r.mbeki@cedar.clinic.invalid"
    );
    assert!(visitor.find("Birchwood Annex").is_on());
    assert!(!visitor.find("Cedar Clinic").is_on());
}

/// The server is gone, and with it the lists to choose from. What was typed and chosen must still be there when it is back.
#[tokio::test]
async fn everything_stays_in_the_form_when_the_server_does_not_answer() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    let cedar = practice.facility("Cedar Clinic").await.id;
    let biller = practice.demo.id_of::<Bundle>("key", "biller").await;
    let biller = biller.unwrap();
    for silent in [path::ME, path::ROLES] {
        practice.api.is_silent("GET", silent);
    }
    practice.api.is_silent("POST", path::USERS);
    let form = format!("{TESTA}&role={biller}&facilities={cedar}&facilities=nowhere");
    let (status, page) = sends(&mut visitor, NEW, &form).await;
    assert_eq!(status, 422);
    assert!(page.contains("It is not certain whether this was saved."));
    for (name, value) in [
        ("givenName", "Testa"),
        ("familyName", "Newcomer"),
        ("email", "testa.newcomer@example.org"),
        ("role", &biller.to_string()),
        ("facilities", &cedar.to_string()),
        ("facilities", "nowhere"),
    ] {
        let has = |field: &str| {
            field.contains(&format!(r#"name="{name}""#))
                && field.contains(&format!(r#"value="{value}""#))
        };
        assert!(page.split('<').any(has), "{name} has lost {value}");
    }
}

/// The rest of a form that adds a colleague, for one that no page of ours sends.
const TESTA: &str = "givenName=Testa&familyName=Newcomer&email=testa.newcomer%40example.org";

/// Two calls make a colleague. When only the second one fails, somebody must be able to finish, instead of being told that
/// the address is taken by an account that has no role.
#[tokio::test]
async fn an_account_without_its_role_can_be_finished() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    // The role went away while the form was open.
    let gone = format!("{TESTA}&role={}", Uuid::nil());
    let (status, page) = sends(&mut visitor, NEW, &gone).await;
    assert_eq!(status, 422);
    assert!(page.contains("The account was added, but not its role."));
    assert!(holds(&practice, "Newcomer").await.is_empty());
    let testa = practice.user("Newcomer").await;
    let added = format!(r#"name="added" value="{}""#, testa.id);
    assert!(page.contains(&added));
    // This form does not change what is there already, so it does not let anybody type it either.
    assert_eq!(page.matches(" readonly").count(), 3);
    assert!(!page.contains("Sees patients"));

    let biller = practice
        .demo
        .id_of::<Bundle>("key", "biller")
        .await
        .unwrap();
    // Another name than the account has. The message says whose account it is, and not what was sent.
    let other = TESTA.replace("Testa&", "Example&");
    let again = format!("{other}&role={biller}&added={}", testa.id);
    // Twice, as if somebody had been impatient: what is there already is not given again.
    for _ in 0..2 {
        let (status, _) = sends(&mut visitor, NEW, &again).await;
        assert_eq!(status, 303);
        assert_eq!(holds(&practice, "Newcomer").await, [None]);
        visitor.open("/admin/users").await;
        visitor.sees("Testa Newcomer was added");
    }
    let users: Vec<User> = practice.every().await;
    let newcomers = users.iter().filter(|user| user.family_name == "Newcomer");
    assert_eq!(newcomers.count(), 1);
}

/// What is sent can name the account of anybody. The role goes to whoever stands in the form, and to nobody else.
#[tokio::test]
async fn nobody_gets_a_role_under_the_name_of_somebody_else() {
    let practice = practice().await;
    let rosa = practice.user("Mbeki").await;
    let before = holds(&practice, "Mbeki").await;
    let biller = practice.demo.id_of::<Bundle>("key", "biller").await;
    let form = format!("{TESTA}&role={}&added={}", biller.unwrap(), rosa.id);
    let mut visitor = practice.admin(NEW).await;
    let (status, _) = sends(&mut visitor, NEW, &form).await;
    assert_eq!(status, 303);
    assert_eq!(holds(&practice, "Mbeki").await, before);
    assert_eq!(holds(&practice, "Newcomer").await, [None]);
}

/// What was ticked and is no facility must not widen the role to the whole practice.
#[tokio::test]
async fn a_facility_that_is_none_does_not_make_the_role_hold_everywhere() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    let biller = practice
        .demo
        .id_of::<Bundle>("key", "biller")
        .await
        .unwrap();
    let nowhere = format!("{TESTA}&role={biller}&facilities=nowhere");
    let (status, _) = sends(&mut visitor, NEW, &nowhere).await;
    assert_eq!(status, 422);
    assert!(holds(&practice, "Newcomer").await.is_empty());
}

#[tokio::test]
async fn the_form_says_what_the_chosen_role_allows() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    fill(&mut visitor);
    visitor.fill("Work email", "r.mbeki@cedar.clinic.invalid");
    visitor.press("Add account").await;
    let dialog = visitor.find(Role::Dialog.named("Invite a colleague"));
    dialog.says("Can ");
    dialog.says("submit claims");
    dialog.says("Cannot ");
    dialog.says("sign notes");
}

#[tokio::test]
async fn cancelling_adds_nobody() {
    let practice = practice().await;
    let mut visitor = practice.admin(NEW).await;
    fill(&mut visitor);
    visitor.press("Cancel").await;
    assert_eq!(visitor.address(), "/admin/users");
    visitor.does_not_see("Newcomer");
    visitor.finds_no(Role::Dialog);
}

#[tokio::test]
async fn whoever_may_not_add_accounts_cannot_open_the_form() {
    let practice = practice().await;
    for role in ["read-only", "front-desk"] {
        let visitor = practice.at(role, NEW).await;
        assert_eq!(visitor.status(), 403, "{role}");
        visitor.sees("Your role does not include access to new staff accounts.");
        visitor.finds_no("Add account");
    }
}
