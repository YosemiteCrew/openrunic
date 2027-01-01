//! What a patient owes altogether: how much of each bill counts, and who is told.

use std::collections::BTreeSet;

use openrunic_api_core::testing::{Demo, Person};
use openrunic_api_payments::{
    balance::{BalanceAnswer, Owed},
    path,
    worklist::WorklistEntry,
};
use openrunic_database::{Filter, tables::financial::Statement};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bills::{
        CHARGE, a_day_with, another, is_claimed, is_decided, made_before, pays, pays_apart, says,
    },
    own_day::DAY,
    support::{
        alter, biller_at, clinic_day, entries, in_the_portal, noted, patient, practice, refusal,
        statement, stranger,
    },
    worklist::worklist,
};

async fn balance(person: &Person<'_>, patient: Uuid) -> BalanceAnswer {
    let answer = person.get(&path::balance(patient)).await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json().unwrap()
}

/// What they owe in dollars, and nothing in any other currency. They are told the same themselves.
async fn dollars(demo: &Demo, patient: Uuid) -> i64 {
    let told = balance(&in_the_portal(demo, patient), patient).await;
    let answer = balance(&demo.signed_in_as("biller"), patient).await;
    assert_eq!(told.owed, answer.owed);
    let [Owed { currency, cents }] = answer.owed.as_slice() else {
        panic!("{answer:?}");
    };
    assert_eq!(currency, "USD");
    *cents
}

/// A day with a service for each of these prices, whose patient owes nothing for any other.
async fn only_a_day_with<const N: usize>(demo: &Demo, prices: [i32; N]) -> (Statement, [Uuid; N]) {
    let day = a_day_with(demo, DAY, prices).await;
    let theirs = Filter::default().is("patientId", day.0.patient_id);
    alter::<Statement>(demo, &theirs, json!({ "status": "PAID" })).await;
    day
}

/// Gives a payment back, or takes it back, and no bill hears of it.
async fn is_undone(demo: &Demo, address: String) {
    let without_a_word = json!({ "settles": false });
    let biller = demo.signed_in_as("biller");
    let answer = biller.post(&address, &without_a_word).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// The list adds them up in the same way.
#[tokio::test]
async fn a_visit_on_two_bills_is_owed_once() {
    let demo = clinic_day().await;
    let (about, [one, other]) = only_a_day_with(&demo, [2_500, 1_000]).await;
    let whose = about.patient_id;
    let first = another(&demo, &about, 3_500, json!({})).await;
    assert_eq!(dollars(&demo, whose).await, 3_500);
    // Another program may write the three letters of a currency small. It is the same money.
    let second = another(&demo, &about, 3_500, json!({ "currency": "usd" })).await;
    assert_eq!(dollars(&demo, whose).await, 3_500);
    pays(&demo, &first, CHARGE, &[(one, 500)]).await;
    pays_apart(&demo, &first, CHARGE, other, 1_000).await;
    assert_eq!(dollars(&demo, whose).await, 2_000);

    let list = worklist(&demo.signed_in_as("biller"), "").await;
    let theirs = list.items.iter().filter(|entry| entry.patient_id == whose);
    let theirs: Vec<_> = theirs
        .map(|entry| (entry.statement_id, entry.adds()))
        .collect();
    assert_eq!(theirs, [(first.id, 2_000), (second.id, 0)]);
}

/// A payment can be recorded without a word to the bill. Releases before 0.6.0 never said one.
#[tokio::test]
async fn what_was_paid_since_is_not_owed_on_a_single_bill() {
    let demo = clinic_day().await;
    for is_older in [false, true] {
        let (about, [charge]) = only_a_day_with(&demo, [3_500]).await;
        let whose = about.patient_id;
        let bill = if is_older {
            let sent = json!({ "status": "SENT", "balanceCents": 3_500 });
            made_before(&demo, &about, sent).await
        } else {
            another(&demo, &about, 3_500, json!({})).await
        };
        assert_eq!(bill.asked_for().is_none(), is_older);
        assert_eq!(dollars(&demo, whose).await, 3_500);
        pays_apart(&demo, &bill, CHARGE, charge, 1_000).await;
        assert_eq!(dollars(&demo, whose).await, 2_500);
        pays_apart(&demo, &bill, CHARGE, charge, 2_500).await;
        assert_eq!(dollars(&demo, whose).await, 0);
        assert_eq!(says(&demo, bill.id).await, 3_500);
    }
}

/// An older debt can be in a balance besides its visits, and so can money that the practice owes to the patient.
#[tokio::test]
async fn what_is_for_no_visit_stays_in_it() {
    let demo = clinic_day().await;
    for (says, besides) in [(5_000, 2_500), (-700, -700)] {
        let (about, [charge]) = only_a_day_with(&demo, [2_500]).await;
        let paid_before = says < 0;
        if paid_before {
            pays_apart(&demo, &about, CHARGE, charge, 2_500).await;
        }
        let bill = another(&demo, &about, says, json!({})).await;
        assert_eq!(
            dollars(&demo, about.patient_id).await,
            i64::from(bill.balance_cents)
        );
        if !paid_before {
            pays_apart(&demo, &about, CHARGE, charge, 2_500).await;
        }
        assert_eq!(dollars(&demo, about.patient_id).await, besides);
    }
}

/// Nobody has told them about what has come back since, and a credit is gone when they have got it.
#[tokio::test]
async fn nothing_is_owed_that_no_bill_says() {
    let demo = clinic_day().await;
    let (about, [charge]) = only_a_day_with(&demo, [3_500]).await;
    let whose = about.patient_id;
    let bills = [
        another(&demo, &about, 3_500, json!({})).await,
        another(&demo, &about, 3_500, json!({})).await,
    ];
    let [bill, _] = &bills;
    let paid = pays(&demo, bill, CHARGE, &[(charge, 1_000)]).await;
    assert_eq!(dollars(&demo, whose).await, 2_500);
    is_undone(&demo, path::void_payment(paid)).await;
    assert_eq!(dollars(&demo, whose).await, 2_500);
    let list = worklist(&demo.signed_in_as("biller"), "").await;
    let theirs = list.items.iter().filter(|entry| entry.patient_id == whose);
    assert_eq!(theirs.map(WorklistEntry::adds).sum::<i64>(), 2_500);

    pays(&demo, bill, CHARGE, &[(charge, 3_500)]).await;
    let too_much = pays(&demo, bill, CHARGE, &[(charge, 600)]).await;
    for bill in &bills {
        assert_eq!(says(&demo, bill.id).await, -600);
    }
    assert_eq!(dollars(&demo, whose).await, -600);
    is_undone(&demo, path::refund_payment(too_much)).await;
    assert_eq!(dollars(&demo, whose).await, 0);
    assert_eq!(says(&demo, bill.id).await, -600);
}

/// A bill that was paid keeps what it came to, and one that nobody has sent is not owed yet.
#[tokio::test]
async fn only_what_has_gone_out_and_is_not_paid_is_owed() {
    let demo = practice().await;
    let biller = demo.signed_in_as("biller");
    let all = [
        ("DRAFT", 100),
        ("GENERATED", 200),
        ("VOID", 300),
        ("WRITTEN_OFF", 400),
    ];
    for (sent, owed) in [
        (&[][..], None),
        (&[("SENT", 0)][..], Some(0)),
        (&[("PAID", 3_200)][..], Some(0)),
        (&[("PAID", -1_200)][..], Some(-1_200)),
        (&[("SENT", 8_450), ("PAID", 3_200)][..], Some(8_450)),
        (
            &[("SENT", 8_450), ("SENT", 1_000), ("PAID", -1_200)][..],
            Some(8_250),
        ),
    ] {
        let patient = patient(&demo).await;
        for (status, cents) in all.iter().chain(sent) {
            let bill = json!({ "status": status, "balanceCents": cents });
            statement(&demo, patient, bill).await;
        }
        let owed = owed.map(|cents| Owed {
            currency: "USD".to_owned(),
            cents,
        });
        let expected = BalanceAnswer {
            owed: Vec::from_iter(owed),
            statement_count: all.len() + sent.len(),
        };
        assert_eq!(balance(&biller, patient).await, expected, "{sent:?}");
    }
}

/// It was there first and asks for the same visit, and the patient has never seen it or has nothing more to do with it.
#[tokio::test]
async fn nothing_comes_off_for_one_that_they_do_not_owe() {
    let demo = clinic_day().await;
    let (about, _) = only_a_day_with(&demo, [2_500]).await;
    for status in ["DRAFT", "GENERATED", "VOID", "WRITTEN_OFF", "PAID"] {
        let before = another(&demo, &about, 2_500, json!({})).await;
        let it = Filter::default().is("id", before.id);
        alter::<Statement>(&demo, &it, json!({ "status": status })).await;
    }
    another(&demo, &about, 2_500, json!({})).await;
    assert_eq!(dollars(&demo, about.patient_id).await, 2_500);
}

/// Nobody here knows what one of them is worth in the other.
#[tokio::test]
async fn amounts_in_two_currencies_are_not_added_up() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    for (currency, cents) in [("USD", 8_450), ("eur", 500), ("usd", -1_250)] {
        let bill = json!({ "status": "SENT", "currency": currency, "balanceCents": cents });
        statement(&demo, patient, bill).await;
    }
    let owed = balance(&demo.signed_in_as("biller"), patient).await.owed;
    let owed: Vec<_> = owed
        .iter()
        .map(|owed| (&*owed.currency, owed.cents))
        .collect();
    assert_eq!(owed, [("EUR", 500), ("USD", 7_200)]);
}

/// Somebody else's account is not there for them, whether there is one or not.
#[tokio::test]
async fn only_who_may_open_the_account_is_told() {
    let demo = practice().await;
    let (own, other) = (patient(&demo).await, stranger(&demo).await);
    for patient in [own, other] {
        for status in ["SENT", "GENERATED"] {
            statement(&demo, patient, json!({ "status": status })).await;
        }
    }
    let portal = in_the_portal(&demo, own);
    let theirs = balance(&portal, own).await;
    // They are not told about one that has not gone out to them.
    assert_eq!((theirs.owed[0].cents, theirs.statement_count), (2_500, 1));
    let far = biller_at(&demo, "RIV").await;
    for (person, patient) in [(&portal, other), (&far, own), (&far, Uuid::now_v7())] {
        let answer = person.get(&path::balance(patient)).await;
        let list = format!("{}?patientId={patient}", path::STATEMENTS);
        assert_eq!(
            refusal(&answer),
            (404, "No such patient.".to_owned(), vec![])
        );
        assert_eq!(refusal(&answer), refusal(&person.get(&list).await));
    }
}

/// Nobody is shown the claims and the payments that this is worked out from, and the trail does not say that they were.
#[tokio::test]
async fn whoever_reads_it_has_looked_at_the_bills_and_at_nothing_else() {
    let demo = clinic_day().await;
    let (about, [charge]) = only_a_day_with(&demo, [2_500]).await;
    let claim = is_claimed(&demo, &[charge]).await;
    is_decided(&demo, claim, 2_000).await;
    let bill = another(&demo, &about, 2_000, json!({})).await;
    pays_apart(&demo, &bill, CHARGE, charge, 300).await;
    assert_eq!(dollars(&demo, about.patient_id).await, 1_700);
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    let said = noted(&read);
    let targets = said["targets"].as_array().unwrap().iter();
    let kinds: BTreeSet<_> = targets.map(|target| target["type"].as_str()).collect();
    assert_eq!(kinds, BTreeSet::from([Some("Statement")]));
    assert!(said["targets"].to_string().contains(&bill.id.to_string()));
    let whose = |said: &Value| said.to_string().contains(&about.patient_id.to_string());
    assert!(read.patient_id == Some(about.patient_id) || whose(&said));
}
