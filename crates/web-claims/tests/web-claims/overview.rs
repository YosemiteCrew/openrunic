//! The first page of billing.

use openrunic_api_claims::path::{CLAIMS, REMITTANCES, post_remittance};
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::financial::{Claim, ClaimStatus, Remittance, RemittanceStatus};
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

/// Posting hands the money out. What the payer refused or paid too little for is still somebody's work afterwards, and the
/// page behind this number still lists it.
#[tokio::test]
async fn an_exception_counts_until_it_is_settled_and_not_until_it_is_posted() {
    let office = office().await;
    let mut visitor = office.biller(BILLING).await;
    let counted = |visitor: &Visitor| {
        let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
        strip.says("Remittance exceptions4");
        strip.says("Needs a decision");
        visitor.does_not_see("All posted");
    };
    counted(&visitor);
    let biller = office.demo.signed_in_as("biller");
    let remittances = office.every::<Remittance>().await;
    let mut open = remittances;
    open.retain(|one| one.status != RemittanceStatus::Posted);
    assert_eq!(open.len(), 3);
    for one in open {
        let there = post_remittance(one.id);
        assert_eq!(biller.post(&there, &json!({})).await.status, 200);
    }
    visitor.reload().await;
    counted(&visitor);
}

#[tokio::test]
async fn a_rejected_claim_is_money_to_go_after_like_a_denied_one() {
    let office = office().await;
    let rejected = office.claim("CLM-24098").await;
    office
        .changes(&rejected, json!({ "status": "REJECTED" }))
        .await;
    let visitor = office.biller(BILLING).await;
    let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
    strip.says("Denied or rejected");
    strip.says("3 claims");
    assert_eq!(amounts(&strip.text())[0], 23_600 + 18_600);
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

/// A balance as the API lists it.
fn entry(balance: i64, bucket: &str, action: &str) -> Value {
    json!({
        "statementId": Uuid::now_v7(), "patientId": Uuid::now_v7(), "status": "SENT",
        "balanceCents": balance, "currency": "USD", "daysOverdue": 400, "bucket": bucket, "noticesSent": 1,
        "lastNoticeAt": null, "action": action, "actionableAt": null, "lastPaymentAt": null, "lastPaymentCents": null,
    })
}

fn list(entries: &[Value]) -> Value {
    json!({ "items": entries, "total": entries.len() })
}

/// Two statements are about the same visit, and the newer one also about another.
#[tokio::test]
async fn what_two_statements_ask_for_is_in_the_sums_once() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", CLAIMS, &nothing());
    api.answers("GET", REMITTANCES, &nothing());
    let old = entry(5_000, "90+", "write-off");
    let mut same = entry(5_000, "90+", "write-off");
    let mut new = entry(6_250, "1-30", "wait");
    for (also, adds) in [(&mut same, 0), (&mut new, 1_250)] {
        also["patientId"] = old["patientId"].clone();
        also["addsCents"] = json!(adds);
    }
    let worklist = openrunic_api_payments::path::WORKLIST;
    api.answers("GET", worklist, &list(&[old, same, new]));
    visitor.open(BILLING).await;
    let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
    strip.says("Patient AR$62.50");
    visitor.sees("50.00 US dollars is over 90 days old, on 1 account.");
}

/// A payment can be recorded without a word to the statement, which keeps its balance then, and its age goes on growing. The
/// letters go by that, and these numbers by what is still owed.
#[tokio::test]
async fn only_whoever_still_owes_something_is_an_account_that_is_overdue() {
    // Of one patient each: how old it is, and what it adds to what is owed, which the balance does not say.
    type Account = &'static [(&'static str, i64)];
    let cases: [(&[Account], &str, &str, &str); 7] = [
        (
            &[&[("90+", 0)]],
            "$0.00",
            "0 accounts",
            "across 0 accounts.",
        ),
        (
            &[&[("90+", 0), ("1-30", 1_250)]],
            "$12.50",
            "1 account",
            "across 0 accounts.",
        ),
        // They have paid more than it was.
        (
            &[&[("90+", -500)]],
            "($5.00)",
            "0 accounts",
            "across 0 accounts.",
        ),
        (
            &[&[("90+", 5_000), ("1-30", -5_000)]],
            "$0.00",
            "0 accounts",
            "across 0 accounts.",
        ),
        (
            &[&[("90+", -500), ("1-30", 1_250)]],
            "$7.50",
            "1 account",
            "across 0 accounts.",
        ),
        (
            &[&[("90+", 5_000), ("1-30", -1_250)]],
            "$37.50",
            "Some of it is over 90 days",
            "50.00 US dollars is over 90 days old, on 1 account.",
        ),
        (
            &[&[("90+", 0), ("1-30", 1_250)], &[("90+", 4_000)]],
            "$52.50",
            "Some of it is over 90 days",
            "40.00 US dollars is over 90 days old, on 1 account.",
        ),
    ];
    for (accounts, sum, state, old) in cases {
        let (api, mut visitor) = stand_in().await;
        api.answers("GET", CLAIMS, &nothing());
        api.answers("GET", REMITTANCES, &nothing());
        let mut entries = Vec::new();
        for account in accounts {
            let whose = Uuid::now_v7();
            for (bucket, adds) in *account {
                let mut entry = entry(9_900, bucket, "write-off");
                entry["patientId"] = json!(whose);
                entry["addsCents"] = json!(adds);
                entries.push(entry);
            }
        }
        let worklist = openrunic_api_payments::path::WORKLIST;
        api.answers("GET", worklist, &list(&entries));
        visitor.open(BILLING).await;
        let strip = visitor.find(Role::Region.named("Today's revenue cycle"));
        strip.says(&format!("Patient AR{sum}{state}"));
        visitor.sees(old);
        let is_old = old.contains("on 1 account");
        let badge = if is_old {
            "Work these first"
        } else {
            "Nothing aged"
        };
        visitor.sees(badge);
        visitor.sees("it counts once, without what was paid since.");
    }
}

/// The API keeps a statement in its list when it is paid, and its age goes on growing.
/// The sum goes by age, and somebody who calls a patient has to know what there is to collect.
#[tokio::test]
async fn a_credit_on_a_newer_statement_is_said_beside_what_is_old() {
    // Whose balance it is, in which currency, how old it is, and how much. Less than nothing is a credit.
    type Balance = (u128, &'static str, &'static str, i64);
    let old = (1, "USD", "90+", 5_000);
    let credit = (1, "USD", "1-30", -1_250);
    let on_one = "50.00 US dollars is over 90 days old, on 1 account.";
    let cases: [(&[Balance], &str, Option<&str>); 6] = [
        (&[old], on_one, None),
        (&[old, credit], on_one, Some("37.50 US dollars")),
        // They owe more than the old balance all the same.
        (&[old, credit, (1, "USD", "31-60", 2_000)], on_one, None),
        // Nobody pays for somebody else, or in another currency.
        (&[old, (2, "USD", "1-30", -1_250)], on_one, None),
        (&[old, (1, "EUR", "1-30", -1_250)], on_one, None),
        (
            &[
                old,
                credit,
                (1, "EUR", "90+", 3_000),
                (2, "USD", "90+", 1_000),
                // Another program wrote it, and it is the same money.
                (2, "usd", "1-30", -200),
                // Nothing newer is among what is left of the old ones.
                (3, "USD", "90+", 500),
                (3, "USD", "1-30", 700),
            ],
            "30.00 euros 65.00 US dollars is over 90 days old across 3 accounts.",
            Some("30.00 euros 50.50 US dollars"),
        ),
    ];
    for (balances, old, to_collect) in cases {
        let (api, mut visitor) = stand_in().await;
        api.answers("GET", CLAIMS, &nothing());
        api.answers("GET", REMITTANCES, &nothing());
        let entries = balances.iter().map(|(whose, currency, bucket, balance)| {
            let action = if *balance > 0 { "notice" } else { "settled" };
            let mut entry = entry(*balance, bucket, action);
            entry["patientId"] = json!(Uuid::from_u128(*whose));
            entry["currency"] = json!(currency);
            entry
        });
        let worklist = openrunic_api_payments::path::WORKLIST;
        let entries: Vec<_> = entries.collect();
        api.answers("GET", worklist, &list(&entries));
        visitor.open(BILLING).await;
        visitor.sees(old);
        match to_collect {
            Some(amounts) => visitor.sees(&format!("{amounts} of that is left to collect.")),
            None => visitor.does_not_see("left to collect"),
        }
    }
}

#[tokio::test]
async fn what_is_paid_is_not_owed_however_old_it_is() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", CLAIMS, &nothing());
    api.answers("GET", REMITTANCES, &nothing());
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
    // Every sum is what the statements say.
    visitor.does_not_see("it counts once");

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
