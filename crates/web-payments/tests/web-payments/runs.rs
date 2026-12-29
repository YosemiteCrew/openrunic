//! A run: the next statement or notice for several accounts at once.

use openrunic_api_payments::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::financial::{StatementDelivery, StatementStatus};
use serde_json::{Value, json};

use crate::support::{NOT_DONE, Office, office, office_today};

const STATEMENTS: &str = "/billing/statements";
const PREVIEW: &str = "Preview statement run";
const RUN: &str = "Statement run";
const SEND: &str = "Send 1 statement";
/// Nobody has had this statement yet.
const NEW: &str = "Notreal, Fictitia";
/// This one had a notice two weeks ago, and nothing is due for it.
const NOT_DUE: &str = "Fakeley, Syntheta";

/// Somebody who has ticked these, and looks at what a run would do.
async fn previewing(office: &Office, names: &[&str]) -> Visitor {
    let mut visitor = office.at(STATEMENTS).await;
    for name in names {
        visitor.tick(format!("Select {name}").as_str());
    }
    visitor.press(PREVIEW).await;
    visitor
}

#[tokio::test]
async fn a_run_is_not_begun_with_nobody_in_it() {
    let office = office().await;
    let mut visitor = office.at(STATEMENTS).await;
    visitor.press(PREVIEW).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Nothing selected Select the accounts to include in this run.");
    visitor.finds_no(Role::Dialog);
    // The palette asks the same way.
    visitor.press("Preview a statement run").await;
    visitor.sees("Nothing selected");
}

#[tokio::test]
async fn whoever_has_ticked_one_sees_the_statement_itself() {
    let office = office_today().await;
    let mut visitor = previewing(&office, &[NEW]).await;
    visitor.find(Role::Dialog.named("Statement for Fictitia Notreal"));
    visitor.press(Role::Button.named("Close")).await;
    visitor.finds_no(Role::Dialog);
    assert!(visitor.find("Select Notreal, Fictitia").is_on());
}

#[tokio::test]
async fn a_run_shows_where_each_account_goes_before_it_is_sent() {
    let office = office_today().await;
    let visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    let run = visitor.find(Role::Dialog.named(RUN));
    run.says("1 account, $14.00 in total");
    let accounts = visitor
        .find(Role::Table.named("Accounts in this run"))
        .rows();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0][..3], [NEW, "14.00 US dollars", "0 to 30 days"]);
    assert_eq!(accounts[0][3], "No statement senttoFirst notice");
    assert_eq!(accounts[0][4], "Portal");
    run.says("1 account is left out, because nothing is due for it yet.");
}

#[tokio::test]
async fn a_run_sends_what_is_due_and_nothing_else() {
    let office = office_today().await;
    let (due, not_due) = (office.statement(1_400).await, office.statement(3_300).await);
    let mut visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    visitor.press(SEND).await;
    visitor.sees("1 statement sent");
    visitor.finds_no(Role::Dialog);
    visitor.sees("Select accounts to run statements for.");
    let sent = office.now(due.id).await;
    assert_eq!(
        (sent.status, sent.dunning_cycle, sent.delivered_via),
        (StatementStatus::Sent, 1, Some(StatementDelivery::Portal))
    );
    assert_eq!(office.now(not_due.id).await.updated_at, not_due.updated_at);
}

#[tokio::test]
async fn nothing_is_sent_when_nothing_is_due() {
    let office = office_today().await;
    let mut visitor = previewing(&office, &[NOT_DUE, "Testperson, Exampla"]).await;
    let run = visitor.find(Role::Dialog.named(RUN));
    run.says("Nothing is due for the accounts you selected.");
    visitor.finds_no("Send 0 statements");
    visitor.press(Role::Button.named("Close")).await;
    visitor.sees("2 selected.");
}

#[tokio::test]
async fn whoever_goes_back_finds_everything_still_ticked() {
    let office = office_today().await;
    let mut visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    visitor.press(Role::Button.named("Cancel")).await;
    visitor.finds_no(Role::Dialog);
    assert!(visitor.find("Select Notreal, Fictitia").is_on());
    assert!(visitor.find("Select Fakeley, Syntheta").is_on());
    let statement = office.statement(1_400).await;
    assert_eq!(statement.status, StatementStatus::Generated);
}

/// The page looks at the balances once more before it is drawn, and by then they may be there again.
#[tokio::test]
async fn whoever_sends_a_run_is_told_when_nothing_became_of_it() {
    let office = office_today().await;
    let statement = office.statement(1_400).await;
    let mut visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    office.api.says_once("GET", path::WORKLIST, 503, &json!({}));
    visitor.press(SEND).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees(NOT_DONE);
    visitor.sees("2 selected.");
    let now = office.now(statement.id).await;
    assert_eq!(now.updated_at, statement.updated_at);
}

#[tokio::test]
async fn the_same_run_twice_sends_once() {
    let office = office_today().await;
    let mut first = previewing(&office, &[NEW, NOT_DUE]).await;
    let mut second = previewing(&office, &[NEW, NOT_DUE]).await;
    first.press(SEND).await;
    let sent = office.statement(1_400).await;
    second.press(SEND).await;
    assert_eq!(second.status(), 422);
    second.sees("Statement run Nothing is due for the accounts you selected.");
    second.sees("2 selected.");
    assert_eq!(office.now(sent.id).await.updated_at, sent.updated_at);
}

#[tokio::test]
async fn a_run_that_half_worked_says_which_half() {
    let office = office_today().await;
    let (fails, works) = (office.statement(1_400).await, office.statement(8_450).await);
    let mut visitor = office.at(STATEMENTS).await;
    visitor.tick("Select Notreal, Fictitia");
    visitor.tick(
        Role::Checkbox
            .named("Select Patientsson, Tess")
            .within(Role::Row, "84.50 US dollars"),
    );
    visitor.press(PREVIEW).await;
    office
        .api
        .says("POST", &path::send_notice(fails.id), 409, &json!({}));
    visitor.press("Send 2 statements").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("1 statement sent. 1 statement was not sent. Their accounts are still selected.");
    visitor.sees("1 selected.");
    assert!(visitor.find("Select Notreal, Fictitia").is_on());
    let noticed = office.now(works.id).await;
    assert_eq!(
        (noticed.dunning_cycle, noticed.status),
        (1, StatementStatus::Sent)
    );
}

#[tokio::test]
async fn an_answer_that_got_lost_is_not_taken_for_a_refusal() {
    let office = office_today().await;
    let statement = office.statement(1_400).await;
    let mut visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    office
        .api
        .is_silent("POST", &path::send_notice(statement.id));
    visitor.press(SEND).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("It is not certain whether this was saved.");
    visitor.does_not_see("1 statement sent");
    assert!(visitor.find("Select Notreal, Fictitia").is_on());
}

#[tokio::test]
async fn a_run_is_refused_to_whoever_may_only_look() {
    let office = office_today().await;
    let mut visitor = office.server.signed_in("front-desk");
    visitor.open(STATEMENTS).await;
    visitor.tick("Select Notreal, Fictitia");
    visitor.tick("Select Fakeley, Syntheta");
    visitor.press(PREVIEW).await;
    visitor.press(SEND).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Your role does not include access to this screen.");
    let statement = office.statement(1_400).await;
    assert_eq!(statement.status, StatementStatus::Generated);
}

#[tokio::test]
async fn a_balance_on_hold_is_left_out_of_a_run() {
    let office = office_today().await;
    let statement = office.statement(1_400).await;
    let until = format!("{}T00:00:00.000Z", office.day(20));
    let hold = json!({ "reason": "Pays in four parts", "until": until });
    let biller = office.demo.signed_in_as("biller");
    let held = biller
        .post(&path::hold_statement(statement.id), &hold)
        .await;
    assert_eq!(held.status, 200);
    let visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    let run = visitor.find(Role::Dialog.named(RUN));
    run.says("Nothing is due for the accounts you selected.");
}

/// The API has sent everything, and only its answer got lost.
#[tokio::test]
async fn a_run_is_over_when_nothing_is_left_of_it() {
    let office = office_today().await;
    let notice = path::send_notice(office.statement(1_400).await.id);
    let biller = office.demo.signed_in_as("biller");
    let mut visitor = previewing(&office, &[NEW, NOT_DUE]).await;
    let before = biller.get(path::WORKLIST).await.text();
    let before: Value = serde_json::from_str(&before).unwrap();
    let sent = biller
        .post(&notice, &json!({ "deliveredVia": "PORTAL" }))
        .await;
    assert_eq!(sent.status, 200, "{sent}");
    office.api.answers_once("GET", path::WORKLIST, &before);
    office.api.is_silent("POST", &notice);
    visitor.press(SEND).await;
    visitor.sees("1 statement sent");
    // The page starts anew, with nothing ticked any more.
    assert_eq!(visitor.status(), 200);
    visitor.finds_no(Role::Dialog);
}
