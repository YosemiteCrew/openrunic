//! The first page of billing.

use openrunic_api_claims::path::{CLAIMS, REMITTANCES};
use openrunic_app_core::testing::Role;
use openrunic_database::tables::financial::{Claim, ClaimStatus};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{amounts, nothing, office, stand_in};

const BILLING: &str = "/billing";

#[tokio::test]
async fn every_number_says_what_to_make_of_it() {
    let office = office().await;
    let visitor = office.biller(BILLING).await;
    let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
    for text in [
        "Ready to submit",
        "Waiting on a submit",
        "Denied",
        "2 claims",
        "Remittance exceptions",
        "Needs a decision",
        "Patient AR",
    ] {
        strip.says(text);
    }
    let claims = office.every::<Claim>().await;
    let denied = claims
        .iter()
        .filter(|one| one.status == ClaimStatus::Denied);
    let denied: i64 = denied.map(|one| i64::from(one.total_charged_cents)).sum();
    assert_eq!(denied, 23_600);
    assert_eq!(amounts(&strip.text())[0], denied);
}

#[tokio::test]
async fn it_leads_to_every_workbench_by_name() {
    let office = office().await;
    let visitor = office.biller(BILLING).await;
    for (name, address) in [
        ("Open Fee sheet", "/billing/charges"),
        ("Open Claim workbench", "/billing/claims"),
        ("Open Remittance", "/billing/remittance"),
        ("Open Statements and AR", "/billing/statements"),
        ("Open Payments", "/billing/payments"),
    ] {
        let link = visitor.find(Role::Link.named(name));
        assert_eq!(link.attribute("href"), Some(address), "{name}");
        link.says("Open");
    }
}

#[tokio::test]
async fn what_somebody_may_not_see_is_left_out_and_not_zero() {
    let office = office().await;
    let visitor = office.at("front-desk", BILLING).await;
    visitor.does_not_see("Ready to submit");
    visitor.does_not_see("Denied");
    visitor.sees("Remittance exceptions");
    visitor.find("Open Claim workbench");
}

#[tokio::test]
async fn a_day_with_nothing_open_says_so() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", CLAIMS, &nothing());
    api.answers("GET", REMITTANCES, &nothing());
    let worklist = json!({ "items": [], "total": 0 });
    api.answers("GET", openrunic_api_payments::path::WORKLIST, &worklist);
    visitor.open(BILLING).await;
    for text in [
        "Nothing waiting",
        "0 claims",
        "All posted",
        "0 accounts",
        "is over 90 days old across 0 accounts.",
        "Nothing aged",
    ] {
        visitor.sees(text);
    }
}

/// The API keeps a statement in its list when it is paid, and its age goes on growing.
#[tokio::test]
async fn what_is_paid_is_not_owed_however_old_it_is() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", CLAIMS, &nothing());
    api.answers("GET", REMITTANCES, &nothing());
    let entry = |balance: i64, bucket: &str, action: &str| {
        json!({
            "statementId": Uuid::now_v7(), "patientId": Uuid::now_v7(), "status": "SENT",
            "balanceCents": balance, "currency": "USD", "daysOverdue": 400, "bucket": bucket, "noticesSent": 1,
            "lastNoticeAt": null, "action": action, "actionableAt": null, "lastPaymentAt": null, "lastPaymentCents": null,
        })
    };
    let list = |entries: &[Value]| json!({ "items": entries, "total": entries.len() });
    let paid = entry(0, "90+", "settled");
    let worklist = openrunic_api_payments::path::WORKLIST;
    api.answers("GET", worklist, &list(std::slice::from_ref(&paid)));
    visitor.open(BILLING).await;
    visitor.sees("0 accounts");
    visitor.sees("is over 90 days old across 0 accounts.");
    visitor.does_not_see("Some of it is over 90 days");

    api.answers(
        "GET",
        worklist,
        &list(&[paid, entry(4_000, "90+", "write-off")]),
    );
    visitor.open(BILLING).await;
    visitor.sees("Some of it is over 90 days");
    visitor.sees("40.00 US dollars is over 90 days old, on 1 account.");
    visitor.sees("Work these first");

    // A practice in Europe, where somebody has paid part of it in pounds.
    let mut others = [
        entry(5_000, "90+", "write-off"),
        entry(1_250, "1-30", "wait"),
    ];
    let mut pounds = entry(300, "90+", "write-off");
    for entry in &mut others {
        entry["currency"] = json!("EUR");
    }
    pounds["currency"] = json!("GBP");
    let [old, new] = others;
    api.answers("GET", worklist, &list(&[old, pounds, new]));
    visitor.open(BILLING).await;
    let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
    strip.says("Patient AR€62.50 + £3.00");
    visitor.sees("50.00 euros 3.00 British pounds is over 90 days old across 2 accounts.");
}

#[tokio::test]
async fn numbers_that_did_not_come_are_not_shown_as_nothing() {
    let (api, mut visitor) = stand_in().await;
    api.says("GET", REMITTANCES, 500, &json!({}));
    visitor.open(BILLING).await;
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    visitor.does_not_see("All posted");
    // The work can still be done.
    visitor.find("Open Claim workbench");
}
