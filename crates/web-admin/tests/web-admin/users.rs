//! The list of the people who work here, and finding somebody in it.

use openrunic_api_platform::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::practice::{Role as Bundle, RoleAssignment, UserStatus};
use openrunic_database::tables::records::AuditEvent;
use openrunic_database::tables::registration::Patient;
use serde_json::json;

use crate::support::{names, page_of, practice, row, sends};

const USERS: &str = "/admin/users";

/// The names in the list, in its order: each has a link that opens the account.
fn listed(visitor: &Visitor) -> Vec<String> {
    let links = names(visitor, Role::Link);
    let names = links.iter().filter_map(|link| link.strip_prefix("Open "));
    names.map(str::to_owned).collect()
}

#[tokio::test]
async fn everybody_who_works_here_is_listed_with_role_place_and_state() {
    let practice = practice().await;
    let visitor = practice.admin(USERS).await;
    visitor.find(Role::Table.named("Staff accounts"));
    visitor.find(Role::Group.named("Filter staff accounts"));
    // Whoever does not see how many there are hears it.
    visitor.find(Role::Status).says("16 accounts");
    assert_eq!(listed(&visitor).len(), 16);
    let adaeze = row(&visitor, "Adaeze Okafor");
    for text in [
        "a.okafor@demo.invalid",
        "Administrator",
        "Provider",
        "Cedar Clinic, Birchwood Annex",
        "Springfield Main Clinic",
        "12 Aug, 10:04",
        "Active",
    ] {
        adaeze.says(text);
    }
    let nils = row(&visitor, "Nils Farkas");
    nils.says("Administrator");
    nils.says("Biller");
    row(&visitor, "Wren Castellanos").says("Deactivated");
}

/// An empty cell would look as if something had not loaded.
#[tokio::test]
async fn what_is_not_known_about_somebody_is_said() {
    let practice = practice().await;
    let visitor = practice.admin(USERS).await;
    let junie = row(&visitor, "Junie Oyelowo");
    junie.says("Not recorded");
    junie.says("Invited");
    let stocka = row(&visitor, "Stocka Shelfward");
    stocka.says("No role yet");
}

#[tokio::test]
async fn the_lists_narrow_it_down_each_by_itself() {
    let practice = practice().await;
    let mut visitor = practice.admin(USERS).await;

    visitor.choose("Role", "Biller");
    visitor.press("Apply the filters").await;
    let billers = listed(&visitor);
    for name in ["Nils Farkas", "Priya Ramanathan", "Wren Castellanos"] {
        assert!(
            billers.iter().any(|biller| biller == name),
            "{name} is a biller"
        );
    }
    assert!(!billers.iter().any(|name| name == "Rosa Mbeki"));

    visitor.choose("Role", "All roles");
    visitor.choose("Status", "Deactivated");
    visitor.press("Apply the filters").await;
    assert_eq!(listed(&visitor), ["Wren Castellanos"]);
    visitor.sees("1 account");

    visitor.choose("Status", "All statuses");
    visitor.choose("Facility", "Rune Street Rooms");
    visitor.press("Apply the filters").await;
    let there = listed(&visitor);
    assert!(there.iter().any(|name| name == "Nils Farkas"));
    assert!(!there.iter().any(|name| name == "Ingrid Lindqvist"));
    // The address says it, so that it can be kept.
    assert!(
        visitor.address().contains("facility="),
        "{}",
        visitor.address()
    );
}

/// A name in an address would stay behind in the history of a computer that others use too.
#[tokio::test]
async fn a_name_that_somebody_looks_for_is_never_in_an_address() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/users?status=ACTIVE").await;
    visitor.fill("Search", "mbeki");
    visitor.press_enter("Search").await;
    assert_eq!(listed(&visitor), ["Rosa Mbeki"]);
    assert!(!visitor.address().contains("mbeki"));
    assert_eq!(visitor.find("Search").value(), "mbeki");
    assert_eq!(visitor.find("Status").chosen(), "Active");

    // What is chosen in a list then goes on with what was typed.
    visitor.choose("Status", "Invited");
    visitor.press("Apply the filters").await;
    visitor.find(Role::Heading.named("No accounts match these filters"));
    assert!(!visitor.address().contains("mbeki"));
    assert_eq!(visitor.find("Search").value(), "mbeki");
}

#[tokio::test]
async fn a_search_that_finds_nobody_offers_to_add_them() {
    let practice = practice().await;
    let mut visitor = practice.admin(USERS).await;
    visitor.fill("Search", "nobody of that name");
    visitor.press_enter("Search").await;
    visitor.find(Role::Heading.named("No accounts match these filters"));
    visitor.sees("0 accounts");
    visitor.finds_no(Role::Table);
    let invite = names(&visitor, Role::Link);
    assert_eq!(
        invite
            .iter()
            .filter(|name| *name == "Invite a colleague")
            .count(),
        2
    );
}

/// Whoever may not see the roles must not read that there are none, and the API is not asked: it would write down a
/// refusal with every look at the list.
#[tokio::test]
async fn whoever_may_not_see_roles_is_told_so() {
    let practice = practice().await;
    let visitor = practice.at("front-desk", USERS).await;
    let rosa = row(&visitor, "Rosa Mbeki");
    rosa.says("Not available to you");
    rosa.says("Cedar Clinic");
    visitor.does_not_see("No role yet");
    visitor.finds_no("Role");
    for name in ["Invite a colleague", "Edit role permissions"] {
        visitor.finds_no(name);
    }
    for path in [path::ROLES, path::ROLE_ASSIGNMENTS] {
        assert!(practice.asked(path).is_empty(), "{path} was asked for");
    }
    let refusals = practice.demo.trail().await.unwrap();
    let is_refusal = |action: &str| action == "authorisation.denied";
    assert!(!refusals.iter().any(|event| is_refusal(&event.action)));
}

/// An address that somebody was sent can ask for a role. Whoever may not know the roles has no list that says so, and an
/// empty page would look as if nobody worked here.
#[tokio::test]
async fn a_role_in_the_address_hides_nobody_from_whoever_may_not_see_roles() {
    let practice = practice().await;
    let biller = practice.demo.id_of::<Bundle>("key", "biller").await;
    let address = format!("{USERS}?role={}", biller.unwrap());
    assert!(listed(&practice.admin(&address).await).len() < 16);
    assert_eq!(listed(&practice.at("front-desk", &address).await).len(), 16);
}

#[tokio::test]
async fn whoever_may_not_see_the_staff_is_told_so() {
    let practice = practice().await;
    let visitor = practice.at("auditor", USERS).await;
    let alert = visitor.find(Role::Alert);
    alert.says("Your role cannot open this");
    alert.says("staff accounts");
    visitor.finds_no(Role::Table);
}

#[tokio::test]
async fn a_list_that_did_not_come_says_so_and_can_be_asked_for_again() {
    let practice = practice().await;
    practice.api.says("GET", path::USERS, 500, &json!({}));
    let mut visitor = practice.admin(USERS).await;
    let alert = visitor.find(Role::Alert);
    alert.says("The server could not answer");
    alert.says("staff accounts");
    visitor.does_not_see("No accounts match these filters");
    visitor.does_not_see("0 accounts");

    practice.api.is_silent("GET", path::USERS);
    visitor.press("Try again").await;
    visitor
        .find(Role::Alert)
        .says("No connection to the server");
}

#[tokio::test]
async fn everything_on_the_page_is_a_command_as_well() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/users?status=INVITED").await;
    let commands = names(&visitor, Role::Option);
    for name in [
        "Invite a colleague",
        "Edit role permissions",
        "Show active accounts only",
    ] {
        assert!(
            commands.iter().any(|command| command == name),
            "{name} is no command"
        );
    }
    visitor
        .press(Role::Option.named("Show active accounts only"))
        .await;
    assert_eq!(visitor.address(), "/admin/users?status=ACTIVE");
    assert!(!listed(&visitor).iter().any(|name| name == "Junie Oyelowo"));
    visitor
        .press(Role::Option.named("Edit role permissions"))
        .await;
    visitor.find(Role::Dialog.named("Role permissions"));
    visitor.press("Cancel").await;
    visitor
        .press(Role::Option.named("Invite a colleague"))
        .await;
    visitor.find(Role::Dialog.named("Invite a colleague"));
}

/// Identifiers of another practice, which somebody has guessed or found in a message.
#[tokio::test]
async fn nothing_of_another_practice_is_behind_an_address() {
    let (practice, elsewhere) = (practice().await, practice().await);
    let theirs = elsewhere.user("Mbeki").await.id;
    let place = elsewhere.facility("Cedar Clinic").await.id;
    let patient = elsewhere.every::<Patient>().await[0].id;
    let event = elsewhere.every::<AuditEvent>().await[0].id;
    let role = elsewhere.every::<Bundle>().await[0].id;
    let person = page_of(theirs);
    let facility = format!("/admin/facilities/{place}");
    let mut visitor = practice.admin(USERS).await;
    for address in [&person, &facility, &format!("/admin/audit/{event}")] {
        visitor.open(address).await;
        assert_eq!(visitor.status(), 404, "{address}");
    }
    for address in [
        format!("{USERS}?role={role}"),
        format!("{USERS}?facility={place}"),
        format!("/admin/audit?patient={patient}"),
    ] {
        visitor.open(&address).await;
        assert_eq!(visitor.status(), 200, "{address}");
        visitor.finds_no(Role::Table);
    }

    // Nor does a form reach them that no page of ours has.
    let name = "givenName=Exampla&familyName=Newcomer&email=exampla@example.org";
    let sent = [
        (person, "typed=Rosa+Mbeki".to_owned()),
        (facility, "name=Taken&timezone=UTC".to_owned()),
        (
            format!("{USERS}/new"),
            format!("{name}&role={role}&facilities={place}"),
        ),
    ];
    for ((address, fields), status) in sent.into_iter().zip([404, 404, 422]) {
        let (answer, _) = sends(&mut visitor, &address, &fields).await;
        assert_eq!(answer, status, "{address}");
    }
    assert_eq!(elsewhere.user("Mbeki").await.status, UserStatus::Active);
    assert_eq!(elsewhere.facility("Cedar Clinic").await.id, place);
    for given in practice.every::<RoleAssignment>().await {
        assert_ne!(given.role_id, role);
    }
}
