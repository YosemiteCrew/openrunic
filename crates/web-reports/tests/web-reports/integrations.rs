//! The connections to partners.

use openrunic_app_core::testing::Role;

use crate::support::practice;

#[tokio::test]
async fn the_page_says_that_it_knows_of_no_connection_and_shows_none() {
    let practice = practice().await;
    let visitor = practice.at("admin", "/admin/integrations").await;
    assert_eq!(visitor.status(), 200);
    visitor.sees("This control is a demonstration");
    visitor.sees("No connection can be set up yet, neither on this page nor in the configuration.");
    visitor.sees("No connections to show");
    // Nothing is said to work, to fail or to have been sent.
    assert!(visitor.all(Role::Table).is_empty());
    for claim in ["Connected", "Healthy", "Degraded", "Down", "demo adapter"] {
        visitor.does_not_see(claim);
    }
}

#[tokio::test]
async fn it_can_be_read_in_spanish() {
    let practice = practice().await;
    let mut visitor = practice.server.signed_in("admin");
    visitor.reads("es");
    visitor.open("/admin/integrations").await;
    visitor.does_not_see("connections");
    visitor.does_not_see("demonstration");
}
