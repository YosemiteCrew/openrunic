//! Bills that ask for the same visit. Whoever adds them up finds out what each of them adds to the others, so that nobody owes
//! anything twice.

use std::collections::BTreeSet;

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{financial::Statement, practice::Facility},
};
use serde_json::json;

use crate::{
    bills::{
        CHARGE, a_day_with, another, charged_late, is_changed, is_claimed, is_decided, is_voided,
        made_before, pays, pays_apart,
    },
    own_day::{DAY, has_copay, has_plan_with},
    support::{alter, biller_at, clinic_day, days_ago, entries, lines, noted, sent},
    worklist::worklist,
};

/// What this list says about these bills: the balance of each, and what it adds to those before it.
async fn listed(demo: &Demo, query: &str, bills: &[&Statement]) -> Vec<(i32, i64)> {
    let list = worklist(&demo.signed_in_as("biller"), query).await;
    let about = |bill: &&Statement| {
        let mut entries = list.items.iter();
        let entry = entries.find(|entry| entry.statement_id == bill.id);
        let entry = entry.unwrap();
        (entry.balance_cents, entry.adds())
    };
    bills.iter().map(about).collect()
}

/// Two bills about the same day, and a third one. All of them ask for the same, and whoever pays one has paid all.
#[tokio::test]
async fn a_visit_on_several_bills_is_owed_once() {
    let demo = clinic_day().await;
    let (about, [one, other]) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let first = another(&demo, &about, 3_500, json!({})).await;
    assert_eq!(listed(&demo, "", &[&first]).await, [(3_500, 3_500)]);
    let second = another(&demo, &about, 3_500, json!({})).await;
    // Another program may write the three letters of a currency small. It is the same money.
    let third = another(&demo, &about, 3_500, json!({ "currency": "usd" })).await;
    let all = [&first, &second, &third];
    assert_eq!(
        listed(&demo, "", &all).await,
        [(3_500, 3_500), (3_500, 0), (3_500, 0)]
    );
    pays(&demo, &first, CHARGE, &[(one, 500)]).await;
    assert_eq!(
        listed(&demo, "", &all).await,
        [(3_000, 3_000), (3_000, 0), (3_000, 0)]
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
        [(2_500, 2_500), (3_200, 700), (4_200, 1_000)]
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
        [(2_500, 2_500), (700, 700)]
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
        [(2_500, 2_500), (3_700, 1_200), (1_200, 0)]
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
        [(3_500, 3_500), (5_000, 1_500), (-900, -900)]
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
        [(2_500, 2_500), (2_500, 2_500)]
    );
}

/// Bills from before 0.6.0 do not say what they ask for. It is found out for the list as it is for their lines.
#[tokio::test]
async fn a_visit_on_two_older_bills_is_owed_once() {
    let demo = clinic_day().await;
    let (about, [charge, _]) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let says = json!({ "balanceCents": 3_500 });
    let first = made_before(&demo, &about, says.clone()).await;
    let second = made_before(&demo, &about, says).await;
    assert!(first.asked_for().is_none() && second.asked_for().is_none());
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(3_500, 3_500), (3_500, 0)]
    );
    pays_apart(&demo, &first, CHARGE, charge, 2_500).await;
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(3_500, 1_000), (3_500, 0)]
    );
}

/// The debt is with the bill that the patient has had for longer, whichever was made first. Whoever asks only for some of the
/// balances gets these compared with each other, so they still come to what is owed on them.
#[tokio::test]
async fn the_older_debt_has_the_visit_and_only_what_is_listed_counts() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500]).await;
    let not_sent_yet = json!({ "status": "GENERATED" });
    let newer = another(&demo, &about, 2_500, not_sent_yet).await;
    let older = another(&demo, &about, 2_500, json!({})).await;
    let was_sent = json!({
        "generatedAt": days_ago(40), "dunningCycle": 1, "lastNoticeAt": days_ago(1),
    });
    let older_one = Filter::default().is("id", older.id);
    alter::<Statement>(&demo, &older_one, was_sent).await;
    assert_eq!(
        listed(&demo, "", &[&older, &newer]).await,
        [(2_500, 2_500), (2_500, 0)]
    );
    // The next letter about the older one is not due yet.
    assert_eq!(
        listed(&demo, "action=wait", &[&older]).await,
        [(2_500, 2_500)]
    );
    assert_eq!(
        listed(&demo, "action=notice", &[&newer]).await,
        [(2_500, 2_500)]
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
    assert_eq!(entry.unwrap().adds_cents, Some(0));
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
        [(2_000, 2_000), (2_000, 0)]
    );
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    let said = noted(&read);
    let targets = said["targets"].as_array().unwrap().iter();
    let kinds: BTreeSet<_> = targets.map(|target| target["type"].as_str()).collect();
    assert_eq!(kinds, BTreeSet::from([Some("Payment"), Some("Statement")]));
}

/// What was paid without a word to the bills is still in their balances, and nobody owes it any more.
#[tokio::test]
async fn what_was_paid_since_is_not_owed_on_any_of_them() {
    let demo = clinic_day().await;
    let (about, [one, other]) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let first = another(&demo, &about, 3_500, json!({})).await;
    let with_an_older_debt = another(&demo, &about, 5_000, json!({})).await;
    let both = [&first, &with_an_older_debt];
    pays_apart(&demo, &first, CHARGE, one, 2_000).await;
    assert_eq!(
        listed(&demo, "", &both).await,
        [(3_500, 1_500), (5_000, 1_500)]
    );
    pays_apart(&demo, &first, CHARGE, one, 500).await;
    pays_apart(&demo, &first, CHARGE, other, 1_000).await;
    assert_eq!(listed(&demo, "", &both).await, [(3_500, 0), (5_000, 1_500)]);
}

/// An insurer leaves less to the patient than they were asked for ahead, and a service turns out to be a mistake.
#[tokio::test]
async fn what_has_come_off_since_is_not_owed_on_any_of_them() {
    let demo = clinic_day().await;
    let (about, [claimed, charge]) = a_day_with(&demo, DAY, [9_000, 1_000]).await;
    let claim = is_claimed(&demo, &[claimed]).await;
    has_copay(&demo, claim, 2_500).await;
    let first = another(&demo, &about, 3_500, json!({})).await;
    let second = another(&demo, &about, 3_500, json!({})).await;
    let both = [&first, &second];
    is_decided(&demo, claim, 1_500).await;
    assert_eq!(listed(&demo, "", &both).await, [(3_500, 2_500), (3_500, 0)]);
    is_voided(&demo, charge).await;
    assert_eq!(listed(&demo, "", &both).await, [(3_500, 1_500), (3_500, 0)]);
}

/// The practice has let them off a part on the one bill, and asks for all of it on the other.
#[tokio::test]
async fn what_they_were_let_off_on_one_of_them_is_owed_on_the_other() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500, 1_000]).await;
    let less = another(&demo, &about, 3_000, json!({})).await;
    let all = another(&demo, &about, 3_500, json!({})).await;
    assert_eq!(
        listed(&demo, "", &[&less, &all]).await,
        [(3_000, 3_000), (3_500, 500)]
    );
}

/// Each visit is on one bill, so nobody has compared the two. Their balances count as they stand, also when something was paid
/// since.
#[tokio::test]
async fn balances_that_share_no_visit_count_as_they_stand() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [2_500]).await;
    let (next, _) = a_day_with(&demo, "2026-01-11", [1_000]).await;
    let first = another(&demo, &about, 2_500, json!({})).await;
    let second = another(&demo, &next, 1_000, json!({})).await;
    pays_apart(&demo, &first, CHARGE, charge, 2_500).await;
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(2_500, 2_500), (1_000, 1_000)]
    );
    let list = worklist(&demo.signed_in_as("biller"), "").await;
    let mut theirs = list
        .items
        .iter()
        .filter(|entry| entry.patient_id == first.patient_id);
    assert!(theirs.all(|entry| entry.adds_cents.is_none()));
}

/// They have paid too much for the one day, and that is there for the other. It is taken off once, whichever bills ask for the
/// two.
#[tokio::test]
async fn a_credit_for_one_visit_is_taken_off_once() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [2_500]).await;
    let (next, _) = a_day_with(&demo, "2026-01-11", [4_000]).await;
    let both_days = json!({ "periodEnd": "2026-01-11" });
    let both = another(&demo, &about, 6_500, both_days).await;
    let one = another(&demo, &about, 2_500, json!({})).await;
    let other = another(&demo, &next, 4_000, json!({})).await;
    pays(&demo, &one, CHARGE, &[(charge, 3_500)]).await;
    assert_eq!(
        listed(&demo, "", &[&both, &one, &other]).await,
        [(3_000, 3_000), (-1_000, 0), (4_000, 0)]
    );
}

/// Somebody has paid the same bill twice. They get back what they have paid too much, and that is not as much for each bill.
#[tokio::test]
async fn what_was_paid_too_much_for_a_visit_is_there_once() {
    let demo = clinic_day().await;
    let (about, [charge]) = a_day_with(&demo, DAY, [2_500]).await;
    let first = another(&demo, &about, 2_500, json!({})).await;
    let second = another(&demo, &about, 2_500, json!({})).await;
    for _ in 0..2 {
        pays(&demo, &first, CHARGE, &[(charge, 2_500)]).await;
    }
    assert_eq!(
        listed(&demo, "", &[&first, &second]).await,
        [(-2_500, -2_500), (-2_500, 0)]
    );
}

/// Whoever may not open an account hears only that something is owed on it. The others come to the same as without it, and the
/// trail does not say that anything of it was shown.
#[tokio::test]
async fn a_closed_account_is_not_compared_for_whoever_may_not_open_it() {
    let demo = clinic_day().await;
    let (about, _) = a_day_with(&demo, DAY, [2_500]).await;
    let far = biller_at(&demo, "RIV").await;
    let before = worklist(&far, "leaveOutClosed=true").await;
    for _ in 0..2 {
        another(&demo, &about, 2_500, json!({})).await;
    }
    let after = worklist(&far, "leaveOutClosed=true").await;
    assert_eq!(after.items, before.items);
    assert_eq!(after.left_out, before.left_out.map(|more| more + 2));
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    assert_ne!(read.patient_id, Some(about.patient_id));
    assert!(
        !noted(&read)
            .to_string()
            .contains(&about.patient_id.to_string())
    );
}
