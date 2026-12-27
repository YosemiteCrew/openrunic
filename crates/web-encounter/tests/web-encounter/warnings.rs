//! What the ledger has to say about an order before it goes out: that the same is still open, or was just done.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::orders::ServiceRequestStatus as Status;
use openrunic_database::tables::registration::Patient;
use serde_json::{Value, json};

use crate::composer::add;
use crate::support::{Practice, button, practice};

impl Practice {
    /// The composer for Tess with a creatinine on the list, after she had one that is different in this.
    async fn after(&self, before: Option<Value>) -> Visitor {
        if let Some(before) = before {
            let mut row = json!({ "code": "LAB-CREAT", "display": "Creatinine" });
            row.as_object_mut()
                .unwrap()
                .extend(before.as_object().unwrap().clone());
            self.order(row).await;
        }
        let mut visitor = self
            .clinician(&format!("/orders/new?patient={}", self.tess))
            .await;
        add(&mut visitor, "Creatinine").await;
        visitor.choose(
            "Diagnosis this order justifies",
            "Essential hypertension (I10)",
        );
        visitor
    }
}

/// The button stands above the page and below the list, so a test takes the command, which is there once.
const SIGN: &str = "Sign the draft orders";

const OPEN: &str = "Critical: Creatinine ordered 12 Aug 2026 is still open";
const RECENT: &str = "Caution: Creatinine ordered 10 Aug 2026 has a result";

fn resulted(on: &str) -> Option<Value> {
    Some(json!({ "status": "RESULTED", "requestedAt": format!("{on}T09:00:00.000Z") }))
}

#[tokio::test]
async fn an_order_that_is_still_open_holds_the_signature_until_somebody_says_why() {
    let practice = practice().await;
    let mut visitor = practice.after(Some(json!({ "status": "SIGNED" }))).await;
    let warning = visitor.find(Role::Alert.named(OPEN));
    // How serious it is stands there as a word, and not only as a colour.
    warning.says("Critical");
    warning.says("That order is signed. A second one asks for the same thing twice.");
    visitor.press(SIGN).await;
    assert_eq!(visitor.status(), 422);
    let open = "Creatinine ordered 12 Aug 2026 is still open. Choose an override reason or remove the order.";
    let reason = visitor.find(Role::Combobox.named("Reason for overriding"));
    let mistake = reason.mistake().unwrap();
    assert!(mistake.ends_with(open), "{mistake}");
    visitor.finds_no(Role::Dialog);

    // No reason is chosen for anybody, because it goes into the record.
    assert_eq!(
        visitor
            .find(Role::Combobox.named("Reason for overriding"))
            .chosen(),
        "Choose a reason"
    );
    visitor.press(button("Override and keep this order")).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Choose the reason why it is needed again.");
    visitor.choose(
        "Reason for overriding",
        "Clinical change since the first order",
    );
    // A reason alone is not an answer. Somebody has to press the button.
    visitor.press(SIGN).await;
    assert_eq!(visitor.status(), 422);
    visitor.press(button("Override and keep this order")).await;
    let warning = visitor.find(Role::Alert.named(OPEN));
    warning.says("Overridden");
    warning.says("Clinical change since the first order");
    visitor.press(SIGN).await;
    visitor.press(button("Sign and transmit")).await;
    visitor.sees("1 order signed");
    let orders = practice.ordered(practice.tess, "LAB-CREAT").await;
    assert_eq!((orders.len(), orders[0].status), (2, Status::Transmitted));
    assert_eq!(
        orders[0].note.as_deref(),
        Some("Ordered again: Clinical change since the first order.")
    );
}

#[tokio::test]
async fn every_state_before_the_result_counts_as_open() {
    let practice = practice().await;
    for status in ["DRAFT", "PENDED", "SIGNED", "TRANSMITTED", "IN_PROGRESS"] {
        let visitor = practice.after(Some(json!({ "status": status }))).await;
        visitor.find(Role::Alert.named(OPEN));
        let orders = practice.ordered(practice.tess, "LAB-CREAT").await;
        for order in orders
            .iter()
            .filter(|order| order.status != Status::Cancelled)
        {
            practice.closes(order.id).await;
        }
    }
    // An order that was cancelled or written by mistake says nothing about the next one.
    for status in ["CANCELLED", "ENTERED_IN_ERROR"] {
        let visitor = practice.after(Some(json!({ "status": status }))).await;
        visitor.does_not_see("Creatinine ordered");
        visitor.finds_no(Role::Alert);
    }
}

impl Practice {
    /// Cancels an order, so that it is over.
    async fn closes(&self, order: uuid::Uuid) {
        let clinician = self.demo.signed_in_as("clinician");
        let answer = clinician
            .post(&format!("/bff/v0/orders/{order}/cancel"), &json!({}))
            .await;
        assert_eq!(answer.status, 200);
    }
}

#[tokio::test]
async fn an_answer_to_a_warning_can_be_taken_back() {
    let practice = practice().await;
    let mut visitor = practice.after(Some(json!({ "status": "SIGNED" }))).await;
    visitor.choose("Reason for overriding", "The result is needed sooner");
    visitor.press(button("Override and keep this order")).await;
    visitor.press(button("Undo, keep the override open")).await;
    visitor.does_not_see("Overridden");
    // The reason is still chosen, and it counts for nothing.
    assert_eq!(
        visitor
            .find(Role::Combobox.named("Reason for overriding"))
            .chosen(),
        "The result is needed sooner"
    );
    visitor.press(SIGN).await;
    assert_eq!(visitor.status(), 422);
}

#[tokio::test]
async fn a_repeat_within_a_week_is_worth_a_look_and_needs_no_reason() {
    let practice = practice().await;
    let mut visitor = practice.after(resulted("2026-08-10")).await;
    let warning = visitor.find(Role::Note.named(RECENT));
    warning.says("Caution");
    warning.says("A repeat inside seven days rarely changes management.");
    visitor.finds_no(Role::Combobox.named("Reason for overriding"));
    visitor.press(button("Acknowledge")).await;
    visitor.find(Role::Note.named(RECENT)).says("Acknowledged");
    visitor.press(button("Undo, keep the warning open")).await;
    visitor.find(button("Acknowledge"));
    // It never stands in the way.
    visitor.press(SIGN).await;
    visitor.find(Role::Dialog.named("Sign these orders"));
}

#[tokio::test]
async fn an_older_one_is_mentioned_and_there_is_nothing_to_press() {
    let practice = practice().await;
    let visitor = practice.after(resulted("2026-03-02")).await;
    let note =
        visitor.find(Role::Note.named("Information: Creatinine was last ordered 2 Mar 2026"));
    note.says("Its result is in the chart.");
    assert!(note.all(Role::Button).is_empty());
}

#[tokio::test]
async fn nothing_is_said_about_something_new_or_long_ago() {
    let practice = practice().await;
    for before in [None, resulted("2025-08-01")] {
        let visitor = practice.after(before).await;
        visitor.does_not_see("Creatinine ordered");
        visitor.does_not_see("Creatinine was last ordered");
        visitor.finds_no(Role::Alert);
    }
}

#[tokio::test]
async fn what_holds_the_signature_comes_first() {
    let practice = practice().await;
    let ferritin = json!({ "status": "RESULTED", "requestedAt": "2026-07-01T09:00:00.000Z" });
    practice.order(ferritin).await;
    let mut visitor = practice.after(Some(json!({ "status": "SIGNED" }))).await;
    visitor.press(button("Remove Creatinine")).await;
    // Now the ferritin is the first on the list.
    add(&mut visitor, "Ferritin").await;
    add(&mut visitor, "Creatinine").await;
    let page = visitor.text();
    let open = page
        .find("Creatinine ordered 12 Aug 2026 is still open")
        .unwrap();
    let before = page.find("Ferritin was last ordered 1 Jul 2026").unwrap();
    assert!(open < before, "{page}");
}

#[tokio::test]
async fn an_open_order_of_somebody_else_is_no_reason_to_warn() {
    let practice = practice().await;
    let quinta = practice.demo.id_of::<Patient>("mrn", "OR-101088").await;
    let theirs = json!({ "status": "SIGNED", "patientId": quinta.unwrap() });
    let visitor = practice.after(Some(theirs)).await;
    visitor.does_not_see("is still open");
    visitor.finds_no(Role::Alert);
}
