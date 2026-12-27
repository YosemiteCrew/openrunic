//! Every screen of the practice, with the whole API behind it.

use std::collections::HashSet;

use axum::http::Request;
use openrunic_app_core::testing::{self, Role, Server};
use serde_json::json;

/// Where every screen is, and what the tab of a browser calls it.
const SCREENS: [(&str, &str); 22] = [
    ("/schedule", "Schedule"),
    ("/schedule/flow-board", "Flow Board"),
    ("/patients", "Patients"),
    ("/patients/new", "Register patient"),
    ("/inbox", "Inbox"),
    ("/results", "Results"),
    ("/orders", "Orders"),
    ("/orders/new", "New order"),
    ("/billing", "Billing"),
    ("/billing/charges", "Fee sheet"),
    ("/billing/claims", "Claim workbench"),
    ("/billing/remittance", "Remittance"),
    ("/billing/statements", "Statements and AR"),
    ("/billing/payments", "Payments"),
    ("/reports", "Reports"),
    ("/admin", "Admin"),
    ("/admin/users", "Users and roles"),
    ("/admin/facilities", "Facilities"),
    ("/admin/audit", "Audit trail"),
    ("/admin/integrations", "Integrations"),
    ("/admin/forms", "Form builder"),
    ("/admin/developer", "Developer platform"),
];

/// Somebody with nine tabs open tells them apart by their names, and writes into the wrong one when two have the same.
#[tokio::test]
async fn every_screen_is_there_and_has_a_tab_of_its_own() {
    let routes = openrunic_api::testing::routes().await.unwrap();
    let (api, _demo) = testing::demo(routes).await;
    let server = Server::new(openrunic_web::app(), &api);
    let mut visitor = server.signed_in("clinician");

    // Every screen that the palette leads to is in the list above.
    visitor.open("/palette").await;
    let places = visitor.find(Role::Listbox).all(Role::Option);
    let places: HashSet<_> = places
        .iter()
        .filter_map(|place| place.attribute("href"))
        .collect();
    assert_eq!(places, HashSet::from(SCREENS.map(|(address, _)| address)));

    let mut tabs = HashSet::new();
    for (address, name) in SCREENS {
        visitor.open(address).await;
        assert_eq!(visitor.status(), 200, "{address}");
        assert_eq!(visitor.tab(), format!("{name} - openrunic"), "{address}");
        assert!(tabs.insert(name), "{name} is the name of two screens");
    }
    visitor.open("/patients").await;
    let links = visitor.all(Role::Link);
    let mut links = links.iter().filter_map(|link| link.attribute("href"));
    let insurance = links.find(|to| to.ends_with("/insurance")).unwrap();
    let insurance = insurance.to_owned();
    visitor.open(&insurance).await;
    assert_eq!(
        (visitor.status(), visitor.tab()),
        (200, "Insurance - openrunic".to_owned())
    );

    // What has a Spanish name has it in the tab too. The words about the record are English until somebody who knows
    // both has written them, because a wrong one would do more harm.
    visitor.reads("es");
    for (address, name) in [
        ("/schedule", "Agenda"),
        ("/billing", "Facturación"),
        ("/results", "Results"),
    ] {
        visitor.open(address).await;
        assert_eq!(visitor.tab(), format!("{name} - openrunic"), "{address}");
    }
}

/// One long word makes the whole page scroll sideways unless it may be broken anywhere. `break-word` is not enough,
/// because the column stays as wide as the word.
#[tokio::test]
async fn a_word_in_the_inbox_can_be_longer_than_its_column() {
    let routes = openrunic_api::testing::routes().await.unwrap();
    let (api, demo) = testing::demo(routes).await;
    let clinician = demo.signed_in_as("clinician");
    let word = "x".repeat(120);
    let task = json!({
        "type": "GENERAL", "title": word, "assigneeType": "USER", "assigneeUserId": clinician.user,
    });
    let answer = clinician.post("/bff/v0/tasks", &task).await;
    assert_eq!(answer.status, 201, "{answer}");

    let mut visitor = Server::new(openrunic_web::app(), &api).signed_in("clinician");
    let request = Request::get("/inbox").body(String::new()).unwrap();
    let source = String::from_utf8(visitor.send(request).await.into_body()).unwrap();
    let columns = source.split("<span class=\"or-inbox__body\">").skip(1);
    let mut columns =
        columns.filter_map(|rest| rest.split("<span class=\"or-inbox__state\"").next());
    assert!(columns.any(|column| column.contains(&word)));

    let styles = openrunic_web::app().styles.concat();
    let rules = styles.split(".or-inbox__body {").skip(1);
    let rules: Vec<_> = rules.filter_map(|rest| rest.split('}').next()).collect();
    assert!(
        rules
            .iter()
            .any(|rule| rule.contains("overflow-wrap: anywhere;")),
        "{rules:?}"
    );
    assert!(
        !rules.iter().any(|rule| rule.contains("break-word")),
        "{rules:?}"
    );
}
