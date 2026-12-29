//! The first page.

use openrunic_app_core::testing::{Role, Visitor};

use crate::support::{levels, names, page_of, practice};

#[tokio::test]
async fn every_part_of_the_administration_is_a_link_with_one_sentence() {
    let practice = practice().await;
    let visitor = practice.admin("/admin").await;
    visitor.find(Role::Heading.named("Admin"));
    visitor.sees("Users, facilities, forms, the audit trail and the practice's own configuration.");
    let parts = [
        (
            "Users and roles",
            "/admin/users",
            "Staff accounts, the roles they hold",
        ),
        (
            "Facilities",
            "/admin/facilities",
            "Locations with their addresses",
        ),
        (
            "Form builder",
            "/admin/forms",
            "Build and publish the forms",
        ),
        (
            "Audit trail",
            "/admin/audit",
            "Every access to patient data",
        ),
        (
            "Integrations",
            "/admin/integrations",
            "Where partners will be connected",
        ),
        (
            "Developer platform",
            "/admin/developer",
            "API keys, SMART on FHIR apps",
        ),
    ];
    let items = visitor.all(Role::ListItem);
    assert_eq!(items.len(), parts.len());
    for (item, (name, address, sentence)) in items.iter().zip(parts) {
        let [link] = &item.all(Role::Link)[..] else {
            panic!("{name} is not exactly one link");
        };
        assert_eq!(
            (link.name().as_str(), link.attribute("href")),
            (name, Some(address))
        );
        item.says(sentence);
        assert_eq!(item.all(Role::Heading).len(), 1);
    }
    // Somebody with a keyboard gets to every one of them, because none is a box that only listens for a mouse.
    assert!(names(&visitor, Role::Button).is_empty());
}

/// Where the visitor is, and the address of the way back.
fn way(visitor: &Visitor) -> (Vec<String>, Option<String>) {
    let way = visitor.find(Role::Navigation.named("Breadcrumb"));
    let steps = way
        .all(Role::ListItem)
        .iter()
        .map(|step| step.text())
        .collect();
    let back = visitor.find(
        Role::Link
            .named("Admin")
            .within(Role::Navigation, "Breadcrumb"),
    );
    (steps, back.attribute("href").map(str::to_owned))
}

#[tokio::test]
async fn every_page_says_where_it_is_and_leads_back() {
    let practice = practice().await;
    for (address, name) in [
        ("/admin/users", "Users and roles"),
        ("/admin/facilities", "Facilities"),
        ("/admin/audit", "Audit trail"),
    ] {
        let visitor = practice.admin(address).await;
        let (steps, back) = way(&visitor);
        assert_eq!(steps, ["Admin", name]);
        assert_eq!(back.as_deref(), Some("/admin"));
        visitor.find(Role::Heading.named(name));
        assert_eq!(visitor.header("cache-control"), Some("no-store"));
    }
}

#[tokio::test]
async fn the_pages_are_there_in_spanish() {
    let practice = practice().await;
    let mut visitor = practice.server.signed_in("admin");
    visitor.reads("es");
    for (address, name) in [
        ("/admin", "Administración"),
        ("/admin/users", "Usuarios y roles"),
        ("/admin/facilities", "Sedes"),
        ("/admin/audit", "Pista de auditoría"),
    ] {
        visitor.open(address).await;
        visitor.find(Role::Heading.named(name));
    }
}

/// Somebody who goes from heading to heading must not wonder what they have missed.
#[tokio::test]
async fn the_outline_of_every_page_goes_down_one_level_at_a_time() {
    let practice = practice().await;
    let adaeze = page_of(practice.user("Okafor").await.id);
    let cedar = practice.facility("Cedar Clinic").await.id;
    let trail = practice.demo.trail().await.unwrap();
    let newest = trail.last().unwrap().id;
    let mut visitor = practice.server.signed_in("admin");
    for address in [
        "/admin",
        "/admin/users",
        &adaeze,
        &format!("{adaeze}?deactivate=true"),
        "/admin/users/new",
        "/admin/users/roles",
        "/admin/facilities",
        &format!("/admin/facilities/{cedar}"),
        "/admin/facilities/new",
        "/admin/audit",
        &format!("/admin/audit/{newest}"),
    ] {
        let levels = levels(&mut visitor, address).await;
        assert_eq!(
            levels.iter().filter(|level| **level == 1).count(),
            1,
            "{address}: {levels:?}"
        );
        assert!(
            levels.windows(2).all(|pair| pair[1] <= pair[0] + 1),
            "{address}: {levels:?}"
        );
    }
}
