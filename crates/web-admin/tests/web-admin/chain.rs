//! The check that nothing in the audit trail was changed.

use openrunic_api_platform::path;
use openrunic_app_core::testing::Role;
use openrunic_database::tables::records::AuditEvent;
use serde_json::json;
use uuid::Uuid;

use crate::support::practice;

const CHECK: &str = "Check the hash chain";

#[tokio::test]
async fn nothing_says_that_the_chain_is_in_order_before_somebody_has_checked() {
    let practice = practice().await;
    let mut visitor = practice.admin("/admin/audit?breakglass=true").await;
    visitor.does_not_see("Hash chain verified");
    assert!(practice.asked(path::VERIFICATION).is_empty());
    let events = practice.demo.trail().await.unwrap().len();
    visitor.press(CHECK).await;
    visitor.sees("Hash chain verified");
    visitor.sees(&format!(
        "{events} events were checked, up to number {events}."
    ));
    visitor.does_not_see("There may be more after it.");
    assert_eq!(practice.asked(path::VERIFICATION).len(), 1);
    // What was looked for is still looked for, and what was found is gone with the next thing somebody asks.
    assert!(visitor.find("Breakglass only").is_on());
    visitor.press("Apply the filters").await;
    visitor.does_not_see("Hash chain verified");
}

/// Somebody has got at the database and not at the application, and has written an event into the trail.
#[tokio::test]
async fn a_broken_chain_is_said_with_the_place_where_it_is_broken() {
    let practice = practice().await;
    let last = practice.demo.trail().await.unwrap().pop().unwrap();
    let forged = json!({
        "seq": last.seq + 1,
        "occurredAt": "2026-08-12T10:19:00Z",
        "actorType": "user",
        "actorId": Uuid::nil(),
        "action": "patient.updated",
        "targetType": "Patient",
        "outcome": "success",
        "prevHash": last.hash,
        "hash": format!("{:064}", last.seq + 1),
    });
    let forged: AuditEvent = practice.demo.insert(&forged).await.unwrap();
    let mut visitor = practice.admin("/admin/audit?breakglass=true").await;
    visitor.press(CHECK).await;
    let alert = visitor.find(Role::Alert);
    alert.says(&format!("The hash chain is broken at event {}", forged.seq));
    alert.says("Report this immediately");
    alert.says("hash-mismatch");
    visitor.does_not_see("Hash chain verified");
}

#[tokio::test]
async fn a_check_that_did_not_reach_the_end_says_how_far_it_went() {
    let practice = practice().await;
    let partly = json!({
        "valid": true,
        "complete": false,
        "checked": 1_000_000,
        "tailSeq": "1000000",
        "tailHash": "0123456789abcdef".repeat(4),
        "brokenAtSeq": null,
        "reason": null,
        "recorded": false,
    });
    practice.api.answers("GET", path::VERIFICATION, &partly);
    let mut visitor = practice.admin("/admin/audit?breakglass=true").await;
    visitor.press(CHECK).await;
    visitor.sees("1,000,000 events were checked, up to number 1000000.");
    visitor.sees("There may be more after it. One check reads 1,000,000 events.");
    visitor.sees("The check itself could not be written down in the trail.");
    visitor.does_not_see("Hash chain verified");

    let rest = json!({
        "valid": true,
        "complete": true,
        "checked": 12,
        "tailSeq": "1000012",
        "tailHash": "fedcba9876543210".repeat(4),
        "brokenAtSeq": null,
        "reason": null,
        "recorded": true,
    });
    practice.api.answers("GET", path::VERIFICATION, &rest);
    visitor.press("Check the next events").await;
    let address = practice.api.took("GET", path::VERIFICATION).address;
    let hash = "0123456789abcdef".repeat(4);
    let expected = format!("{}?afterSeq=1000000&afterHash={hash}", path::VERIFICATION);
    assert_eq!(address, expected);
    visitor.sees("12 events were checked, up to number 1000012.");
    visitor.sees("Hash chain verified");
    visitor.finds_no("Check the next events");
    // What was looked for is still looked for.
    assert!(visitor.find("Breakglass only").is_on());
}

#[tokio::test]
async fn a_check_that_did_not_work_is_not_taken_for_a_good_one() {
    let practice = practice().await;
    practice.api.is_silent("GET", path::VERIFICATION);
    let mut visitor = practice.admin("/admin/audit").await;
    visitor.press(CHECK).await;
    visitor
        .find(Role::Alert)
        .says("the check of the hash chain");
    visitor.does_not_see("Hash chain verified");
    // The trail itself is still there.
    visitor.find(Role::Table);
}
