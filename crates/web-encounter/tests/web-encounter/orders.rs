//! The list of orders: how far each has got, which one may never have arrived, and what can be done about it.

use openrunic_app_core::testing::{self, Role, Server, StandIn};
use openrunic_database::Filter;
use openrunic_database::tables::orders::{ServiceRequest, ServiceRequestStatus as Status};
use serde_json::json;

use crate::support::{Practice, button, practice, types};

const LIST: &str = "Orders across the practice, newest first";

#[tokio::test]
async fn every_order_says_whose_it_is_and_how_far_it_has_got() {
    let practice = practice().await;
    let visitor = practice.clinician("/orders").await;
    assert_eq!(visitor.tab(), "Orders");
    let table = visitor.find(Role::Table.named(LIST));
    let columns = table.all(Role::ColumnHeader);
    let columns: Vec<_> = columns.iter().map(|column| column.text()).collect();
    assert_eq!(
        columns,
        [
            "Order",
            "Patient",
            "Placed",
            "Ordered by",
            "Destination",
            "Status",
            "In this state",
            "Actions",
        ]
    );
    let rows = table.rows();
    // The newest is the first. Everything about it is from the order itself.
    assert_eq!(
        rows[0],
        [
            "Spirometry PRC-SPIRO E11.9",
            "Patientsson, Tess OR-100482",
            "12 Aug, 10:05",
            "Adaeze Okafor, MD",
            "Cedar Clinic, in-house",
            "Signed",
            "14 min",
            "Transmit Cancel",
        ]
    );
    let of = |code: &str| rows.iter().find(|row| row[0].contains(code)).unwrap();
    assert_eq!(of("LAB-CREAT")[5], "Pended");
    assert_eq!(of("LAB-CMP")[5], "Resulted Urgent");
    assert_eq!(of("IMG-ANKLE")[5], "Transmitted Urgent");
    // Nothing is made up where nothing was recorded.
    assert!(of("LAB-URINE")[0].ends_with("No diagnosis linked"));
}

/// A cancelled order says why it was cancelled, and any other one what it is for, also when it has a note.
#[tokio::test]
async fn a_note_takes_the_place_of_the_diagnosis_only_when_the_order_was_cancelled() {
    let practice = practice().await;
    for (code, status) in [("LAB-ONE", "SIGNED"), ("LAB-TWO", "CANCELLED")] {
        let order = json!({
            "code": code,
            "status": status,
            "note": "Told to fast",
            "reasonCodes": ["D50.9"],
            "requestedAt": "2026-08-12T10:19:00.000Z",
        });
        practice.order(order).await;
    }
    let visitor = practice.clinician("/orders").await;
    let rows = visitor.find(Role::Table.named(LIST)).rows();
    let mut newest: Vec<_> = rows[..2].iter().map(|row| row[0].as_str()).collect();
    newest.sort_unstable();
    assert_eq!(
        newest,
        ["Ferritin LAB-ONE D50.9", "Ferritin LAB-TWO Told to fast"]
    );
}

#[tokio::test]
async fn an_order_without_a_destination_and_one_from_nobody_known_say_so() {
    let practice = practice().await;
    practice
        .order(json!({ "requestedAt": "2026-08-12T10:19:00.000Z" }))
        .await;
    for list in ["/bff/v0/users", "/bff/v0/patients"] {
        practice.api.is_silent("GET", list);
    }
    let visitor = practice.clinician("/orders").await;
    let rows = visitor.find(Role::Table.named(LIST)).rows();
    assert_eq!(
        rows[0][1..5],
        [
            "Name not available",
            "12 Aug, 10:19",
            "Name not available",
            "No destination yet"
        ]
    );
}

#[tokio::test]
async fn an_order_that_nobody_has_confirmed_stands_out_after_a_day() {
    let practice = practice().await;
    for (code, sent) in [
        ("LAB-LATE", "2026-08-11T10:19:00.000Z"),
        ("LAB-FRESH", "2026-08-11T10:21:00.000Z"),
    ] {
        practice
            .order(json!({
                "code": code, "status": "TRANSMITTED", "transmittedAt": sent,
                // Something else about it was changed a moment ago. That is no word from the laboratory.
                "updatedAt": "2026-08-12T10:19:00.000Z",
            }))
            .await;
    }
    let visitor = practice.clinician("/orders?status=TRANSMITTED").await;
    let rows = visitor.find(Role::Table.named(LIST)).rows();
    let age = |code: &str| rows.iter().find(|row| row[0].contains(code)).unwrap()[6].clone();
    assert!(
        age("LAB-LATE").starts_with("Unacknowledged "),
        "{}",
        age("LAB-LATE")
    );
    assert!(
        !age("LAB-FRESH").contains("Unacknowledged"),
        "{}",
        age("LAB-FRESH")
    );
    // It is measured against the clock of the practice, so tomorrow the other one stands out as well.
    practice.server.passes(jiff::SignedDuration::from_hours(1));
    let visitor = practice.clinician("/orders?status=TRANSMITTED").await;
    let rows = visitor.find(Role::Table.named(LIST)).rows();
    let fresh = rows
        .iter()
        .find(|row| row[0].contains("LAB-FRESH"))
        .unwrap();
    assert!(fresh[6].starts_with("Unacknowledged "), "{}", fresh[6]);
}

#[tokio::test]
async fn the_list_can_be_narrowed_to_one_state_and_the_address_says_so() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders").await;
    let states: Vec<_> = visitor
        .find(Role::Combobox.named("Status"))
        .all(Role::Option);
    let states: Vec<_> = states.iter().map(|state| state.text()).collect();
    assert_eq!(
        states,
        [
            "Every status",
            "Draft",
            "Pended",
            "Signed",
            "Transmitted",
            "In progress",
            "Resulted",
            "Completed",
            "Cancelled",
            "Entered in error",
        ]
    );
    visitor.choose("Status", "Pended");
    visitor.press(button("Show")).await;
    assert_eq!(visitor.address(), "/orders?status=PENDED");
    let rows = visitor.find(Role::Table.named(LIST)).rows();
    assert_eq!(rows.len(), 1, "one order waits for its signature: {rows:?}");
    assert!(rows[0][0].contains("LAB-CREAT"));
    visitor.sees("1 order");
    visitor.choose("Status", "Every status");
    visitor.press(button("Show")).await;
    assert!(visitor.find(Role::Table.named(LIST)).rows().len() > 1);
}

#[tokio::test]
async fn the_palette_narrows_the_list_as_well_and_leads_to_a_new_order() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders").await;
    for (command, address) in [
        ("Show pended orders", "/orders?status=PENDED"),
        ("Show transmitted orders", "/orders?status=TRANSMITTED"),
        ("Show orders in every status", "/orders"),
    ] {
        visitor.press(Role::Option.named(command)).await;
        assert_eq!(visitor.address(), address);
    }
    visitor.press("New order").await;
    assert_eq!(visitor.address(), "/orders/new");
}

#[tokio::test]
async fn a_state_that_no_order_is_in_says_so() {
    let practice = practice().await;
    let visitor = practice.clinician("/orders?status=DRAFT").await;
    visitor.sees("No draft orders");
    visitor.sees(
        "Nothing sits in that state right now. Clear the filter to see the rest of the ledger.",
    );
    assert_eq!(
        visitor
            .all(Role::Link)
            .iter()
            .filter(|link| link.name() == "New order")
            .count(),
        2
    );
    let api = StandIn::start().await;
    let page = json!({ "page": 1, "pageSize": 100, "total": 0, "totalPages": 0 });
    api.answers(
        "GET",
        "/bff/v0/orders",
        &json!({ "data": [], "page": page }),
    );
    let server = Server::new(testing::app(openrunic_web_encounter::pages()), &api);
    let mut visitor = server.signed_in("clinician");
    visitor.open("/orders").await;
    visitor.sees("No orders yet");
    visitor.sees("Orders placed from a visit or from the composer appear here with their status.");
}

#[tokio::test]
async fn whoever_reads_a_long_list_knows_that_there_is_more() {
    let practice = practice().await;
    let visitor = practice.clinician("/orders").await;
    assert_eq!(visitor.find(Role::Table.named(LIST)).rows().len(), 100);
    let everything = Filter::default();
    let all = practice.demo.rows::<ServiceRequest>(&everything).await;
    let all = all.unwrap().len();
    assert!(all > 100);
    visitor.sees(&format!(
        "100 of {all} orders. The rest are on pages this screen cannot reach."
    ));
    let asked = practice.api.took("GET", "/bff/v0/orders").address;
    for wanted in ["pageSize=100", "sort=requestedAt", "order=desc"] {
        assert!(asked.contains(wanted), "{asked}");
    }
}

#[tokio::test]
async fn when_the_list_does_not_come_the_page_says_so_and_offers_to_try_again() {
    let practice = practice().await;
    practice.api.is_silent("GET", "/bff/v0/orders");
    let visitor = practice.clinician("/orders").await;
    visitor.find(Role::Heading.named("Orders"));
    visitor.sees("the order ledger");
    visitor.find("Try again");
    visitor.finds_no(Role::Table);
    visitor.does_not_see("No orders yet");
}

#[tokio::test]
async fn a_signed_order_that_did_not_go_out_can_be_sent() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders?status=SIGNED").await;
    visitor.press("Transmit Spirometry").await;
    let question = visitor.find(Role::AlertDialog.named("Transmit this order"));
    question.says(
        "Spirometry for Tess Patientsson (OR-100482) is signed and has not gone out yet. It goes to Cedar Clinic, in-house.",
    );
    assert_eq!(
        practice.ordered(practice.tess, "PRC-SPIRO").await[0].status,
        Status::Signed
    );
    visitor.press(button("Transmit")).await;
    assert_eq!(visitor.address(), "/orders?status=SIGNED");
    visitor.sees("Spirometry transmitted");
    visitor.sees("It went to Cedar Clinic, in-house.");
    visitor.finds_no("Transmit Spirometry");
    assert_eq!(
        practice.ordered(practice.tess, "PRC-SPIRO").await[0].status,
        Status::Transmitted
    );
}

#[tokio::test]
async fn an_order_without_a_destination_can_go_out_and_the_page_says_that_none_is_recorded() {
    let practice = practice().await;
    let order = practice.order(json!({ "status": "SIGNED" })).await;
    let mut visitor = practice
        .clinician(&format!("/orders/{order}/transmit"))
        .await;
    visitor
        .find(Role::AlertDialog.named("Transmit this order"))
        .says("is signed and has not gone out yet. No destination is recorded for it.");
    visitor.press(button("Transmit")).await;
    visitor.sees("Ferritin transmitted");
    visitor.sees("No destination is recorded for it.");
}

#[tokio::test]
async fn an_order_is_cancelled_only_after_a_question() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders?status=IN_PROGRESS").await;
    visitor.press("Cancel HbA1c").await;
    let question = visitor.find(Role::AlertDialog.named("Cancel this order"));
    question.says("HbA1c for Tess Patientsson (OR-100482) stays in the ledger as cancelled.");
    visitor.press("Leave it as it is").await;
    assert_eq!(visitor.address(), "/orders?status=IN_PROGRESS");
    assert_eq!(
        practice.ordered(practice.tess, "LAB-HBA1C").await[0].status,
        Status::InProgress
    );
    visitor.press("Cancel HbA1c").await;
    visitor.press(button("Cancel the order")).await;
    visitor.sees("HbA1c cancelled");
    assert_eq!(
        practice.ordered(practice.tess, "LAB-HBA1C").await[0].status,
        Status::Cancelled
    );
}

#[tokio::test]
async fn somebody_who_was_too_slow_is_told_and_changes_nothing() {
    let practice = practice().await;
    let mut visitor = practice.clinician("/orders?status=SIGNED").await;
    visitor.press("Transmit Spirometry").await;
    let spirometry = practice.ordered(practice.tess, "PRC-SPIRO").await[0].id;
    let clinician = practice.demo.signed_in_as("clinician");
    let cancel = format!("/bff/v0/orders/{spirometry}/cancel");
    assert_eq!(clinician.post(&cancel, &json!({})).await.status, 200);
    visitor.press(button("Transmit")).await;
    assert_eq!(visitor.status(), 422);
    visitor.find(Role::Alert).says("Fix these first");
    assert_eq!(
        practice.ordered(practice.tess, "PRC-SPIRO").await[0].status,
        Status::Cancelled
    );
    // Whoever opens the address later is not asked about something that is over.
    visitor
        .open(&format!("/orders/{spirometry}/transmit"))
        .await;
    visitor.finds_no(Role::AlertDialog);
    visitor
        .open(&format!("/orders/{}/transmit", uuid::Uuid::now_v7()))
        .await;
    assert_eq!(visitor.status(), 404);
    visitor.sees("the order");
}

/// What the page offers for an order in each state.
async fn offers(practice: &Practice, role: &str) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for status in [
        "DRAFT",
        "PENDED",
        "SIGNED",
        "TRANSMITTED",
        "IN_PROGRESS",
        "RESULTED",
        "COMPLETED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ] {
        let code = format!("X-{status}");
        practice
            .order(json!({ "code": code, "display": "Test", "status": status }))
            .await;
        let visitor = practice
            .signed_in(role, &format!("/orders?status={status}"))
            .await;
        let rows = visitor.find(Role::Table.named(LIST)).rows();
        let row = rows.iter().find(|row| row[0].contains(&code)).unwrap();
        all.push((status.to_owned(), row[7].clone()));
    }
    all
}

#[tokio::test]
async fn every_state_offers_what_can_still_be_done() {
    let practice = practice().await;
    let result = "Open result for Test";
    let expected = [
        ("DRAFT", "Sign Cancel"),
        ("PENDED", "Sign Cancel"),
        ("SIGNED", "Transmit Cancel"),
        ("TRANSMITTED", "Cancel"),
        ("IN_PROGRESS", "Cancel"),
        ("RESULTED", result),
        ("COMPLETED", result),
        ("CANCELLED", ""),
        ("ENTERED_IN_ERROR", ""),
    ];
    let expected = expected.map(|(status, offer)| (status.to_owned(), offer.to_owned()));
    assert_eq!(offers(&practice, "clinician").await, expected);
    let mut visitor = practice.clinician("/orders?status=RESULTED").await;
    let results = format!("/patients/{}?tab=results", practice.tess);
    assert_eq!(
        visitor.find("Open result for Test").attribute("href"),
        Some(&*results)
    );
    visitor.open("/orders?status=PENDED").await;
    let sign = visitor
        .find("Sign Test")
        .attribute("href")
        .unwrap()
        .to_owned();
    assert!(
        sign.starts_with(&format!("/orders/new?patient={}&order=", practice.tess)),
        "{sign}"
    );
}

#[tokio::test]
async fn whoever_may_only_read_is_offered_nothing_and_can_do_nothing() {
    let practice = practice().await;
    let offered = offers(&practice, "read-only").await;
    for (status, offer) in offered {
        assert!(
            offer.is_empty() || offer == "Open result for Test",
            "{status}: {offer}"
        );
    }
    let order = practice.order(json!({ "status": "SIGNED" })).await;
    for role in ["read-only", "front-desk"] {
        let mut visitor = practice.server.signed_in(role);
        for act in ["transmit", "cancel"] {
            let answer = types(&mut visitor, &format!("/orders/{order}/{act}"), &json!({})).await;
            assert_eq!(answer.status(), 422, "{role} {act}");
        }
    }
    assert_eq!(
        practice.ordered(practice.tess, "LAB-FERRITIN").await[0].status,
        Status::Signed
    );
    // The front desk does not see what was ordered for anybody.
    let visitor = practice.signed_in("front-desk", "/orders").await;
    visitor.finds_no(Role::Table);
    visitor.does_not_see("Spirometry");
}
