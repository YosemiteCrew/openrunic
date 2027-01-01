//! Bills that ask for the same visit. Whoever adds them up finds out how much of each another one asks for as well, so that
//! nobody owes anything twice.

use std::collections::BTreeSet;

use openrunic_api_core::testing::Demo;
use openrunic_api_payments::worklist::WorklistEntry;
use openrunic_database::{
    Filter,
    tables::{financial::Statement, practice::Facility},
};
use serde_json::json;

use crate::{
    bills::{
        CHARGE, a_day_with, another, charged_late, is_changed, is_claimed, is_decided, made_before,
        pays,
    },
    own_day::{DAY, has_copay, has_plan_with},
    support::{alter, biller_at, clinic_day, days_ago, entries, lines, noted, sent},
    worklist::worklist,
};

/// What this list says about these bills: the balance of each, and how much of it one before it asks for as well.
async fn listed(demo: &Demo, query: &str, bills: &[&Statement]) -> Vec<(i32, i64)> {
    let list = worklist(&demo.signed_in_as("biller"), query).await;
    let about = |bill: &&Statement| {
        let mut entries = list.items.iter();
        let entry = entries.find(|entry| entry.statement_id == bill.id);
        let WorklistEntry {
            balance_cents,
            also_asked_for_cents,
            ..
        } = entry.unwrap();
        (*balance_cents, *also_asked_for_cents)
    };
    bills.iter().map(about).collect()
}

/// Two bills about the same day, and a third one. All of them ask for the same, and whoever pays one has paid all.
#[tokio::test]
async fn a_visit_on_several_bills_is_owed_once() {
    let demo = clinic_day().await;
    let (about, [one, other]) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let first = another(&demo, &about, 3_500, json!({})).await;
    assert_eq!(listed(&demo, "", &[&first]).await, [(3_500, 0)]);
    let second = another(&demo, &about, 3_500, json!({})).await;
    // Another program may write the three letters of a currency small. It is the same money.
    let third = another(&demo, &about, 3_500, json!({ "currency": "usd" })).await;
    let all = [&first, &second, &third];
    assert_eq!(
        listed(&demo, "", &all).await,
        [(3_500, 0), (3_500, 3_500), (3_500, 3_500)]
    );
    pays(&demo, &first, CHARGE, &[(one, 500)]).await;
    assert_eq!(
        listed(&demo, "", &all).await,
        [(3_000, 0), (3_000, 3_000), (3_000, 3_000)]
    );
    pays(&demo, &first, CHARGE, &[(one, 2_000), (other, 1_000)]).await;
    assert_eq!(listed(&demo, "", &all).await, [(0, 0); 3]);
}

/// The one asks for more on a visit than the other, or for another visit as well.
#[tokio::test]
async fn what_only_one_of_two_bills_asks_for_is_owed_besides() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, DAY, [2_500]).await;
    let first = another(&demo, &about, 2_500, json!({})).await;
    charged_late(&demo, told, 700).await;
    let second = another(&demo, &about, 3_200, json!({})).await;
    let (_, _) = a_day_with(&demo, "2026-01-11", [1_000]).await;
    let both_days = json!({ "periodEnd": "2026-01-11" });
    let third = another(&demo, &about, 4_200, both_days).await;
    assert_eq!(
        listed(&demo, "", &[&first, &second, &third]).await,
        [(2_500, 0), (3_200, 2_500), (4_200, 3_200)]
    );
}

/// An insurer has still to decide about a service when the second bill goes out, so that asks only for what has come in since.
/// Once the insurer has decided, the two bills ask for different things on one visit.
#[tokio::test]
async fn two_bills_can_ask_for_different_things_on_a_visit() {
    let demo = clinic_day().await;
    let (about, [told]) = a_day_with(&demo, DAY, [2_500]).await;
    let first = another(&demo, &about, 2_500, json!({})).await;
    let claim = is_claimed(&demo, &[told]).await;
    charged_late(&demo, told, 700).await;
    let second = another(&demo, &about, 700, json!({})).await;
    is_decided(&demo, claim, 2_500).await;
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(2_500, 0), (700, 0)]
    );
}

/// The practice asks for the copays of two claims while their insurers have still to decide: on one bill for the first of them,
/// and on the next one for both.
#[tokio::test]
async fn a_copay_that_two_bills_ask_for_is_owed_once() {
    let demo = clinic_day().await;
    let (about, [one, other]) = a_day_with(&demo, DAY, [9_000, 8_000]).await;
    let [one, other] = [
        is_claimed(&demo, &[one]).await,
        is_claimed(&demo, &[other]).await,
    ];
    has_copay(&demo, one, 2_500).await;
    has_plan_with(&demo, other, 1_200).await;
    let first = another(&demo, &about, 2_500, json!({})).await;
    let second = another(&demo, &about, 3_700, json!({})).await;
    let third = another(&demo, &about, 1_200, json!({})).await;
    assert_eq!(
        listed(&demo, "", &[&first, &second, &third]).await,
        [(2_500, 0), (3_700, 2_500), (1_200, 1_200)]
    );
}

/// An older debt that is in a balance besides its visits is in no other balance, and neither is money that the practice owes
/// to the patient.
#[tokio::test]
async fn what_is_for_no_visit_stays_in_every_balance() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let first = another(&demo, &about, 3_500, json!({})).await;
    let with_an_older_debt = another(&demo, &about, 5_000, json!({})).await;
    let credit = sent(&demo, about.patient_id, 0, json!({ "balanceCents": -900 })).await;
    assert_eq!(
        listed(&demo, "", &[&first, &with_an_older_debt, &credit]).await,
        [(3_500, 0), (5_000, 3_500), (-900, 0)]
    );
}

/// Nobody here knows how much of an amount in dollars one in euros would be.
#[tokio::test]
async fn bills_in_two_currencies_are_two_debts() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500]).await;
    let dollars = another(&demo, &about, 2_500, json!({})).await;
    let euros = another(&demo, &about, 2_500, json!({ "currency": "EUR" })).await;
    assert_eq!(
        listed(&demo, "", &[&dollars, &euros]).await,
        [(2_500, 0), (2_500, 0)]
    );
}

/// Bills from before 0.6.0 do not say what they ask for. It is found out for the list as it is for their lines.
#[tokio::test]
async fn a_visit_on_two_older_bills_is_owed_once() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let says = json!({ "balanceCents": 3_500 });
    let first = made_before(&demo, &about, says.clone()).await;
    let second = made_before(&demo, &about, says).await;
    assert!(first.asked_for().is_none() && second.asked_for().is_none());
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(3_500, 0), (3_500, 3_500)]
    );
}

/// The debt is with the bill that the patient has had for longer, whichever was made first. Whoever asks only for some of the
/// balances gets these compared with each other, so they still come to what is owed on them.
#[tokio::test]
async fn the_older_debt_has_the_visit_and_only_what_is_listed_counts() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500]).await;
    let newer = another(&demo, &about, 2_500, json!({})).await;
    let older = another(&demo, &about, 2_500, json!({})).await;
    let was_sent = json!({
        "generatedAt": days_ago(40), "dunningCycle": 1, "lastNoticeAt": days_ago(1),
    });
    let older_one = Filter::default().is("id", older.id);
    alter::<Statement>(&demo, &older_one, was_sent).await;
    assert_eq!(
        listed(&demo, "", &[&older, &newer]).await,
        [(2_500, 0), (2_500, 2_500)]
    );
    // The next letter about the older one is not due yet.
    assert_eq!(listed(&demo, "action=wait", &[&older]).await, [(2_500, 0)]);
    assert_eq!(
        listed(&demo, "action=notice", &[&newer]).await,
        [(2_500, 0)]
    );
}

/// A balance is about the visits at every site, and everybody who can see it reads the same about it.
#[tokio::test]
async fn a_visit_that_is_out_of_sight_is_owed_once_as_well() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [2_500]).await;
    let riverside = demo.id_of::<Facility>("code", "RIV").await.unwrap();
    is_changed(&demo, charge, json!({ "facilityId": riverside })).await;
    another(&demo, &about, 2_500, json!({})).await;
    let second = another(&demo, &about, 2_500, json!({})).await;
    let near = biller_at(&demo, "CEDAR").await;
    assert_eq!(lines(&near, second.id).await, []);
    let list = worklist(&near, "leaveOutClosed=true").await;
    let mut entries = list.items.iter();
    let entry = entries.find(|entry| entry.statement_id == second.id);
    assert_eq!(entry.unwrap().also_asked_for_cents, 2_500);
}

/// Nobody is shown the claims and the payments that this is worked out from, and the trail does not say that they were.
#[tokio::test]
async fn whoever_reads_the_list_has_not_looked_at_what_it_is_worked_out_from() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [2_500]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    is_decided(&demo, claim, 2_000).await;
    let first = another(&demo, &about, 2_000, json!({})).await;
    let second = another(&demo, &about, 2_000, json!({})).await;
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(2_000, 0), (2_000, 2_000)]
    );
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    let said = noted(&read);
    let targets = said["targets"].as_array().unwrap().iter();
    let kinds: BTreeSet<_> = targets.map(|target| target["type"].as_str()).collect();
    assert_eq!(kinds, BTreeSet::from([Some("Payment"), Some("Statement")]));
}
