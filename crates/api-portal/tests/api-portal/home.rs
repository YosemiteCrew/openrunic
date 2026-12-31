//! What a patient sees first.

use jiff::SignedDuration;
use openrunic_api_core::testing::{Demo, Person};
use openrunic_api_portal::{
    home::{BalanceAnswer, HomeAnswer},
    path, routes,
    statements::Money,
};
use openrunic_database::tables::financial::Statement;
use serde_json::json;

use crate::support::{add, book, fill, patient, said, statement, thread};

async fn home(own: &Person<'_>) -> HomeAnswer {
    own.get(path::HOME).await.json().unwrap()
}

fn euros(amount_minor: i64) -> Option<Money> {
    Some(Money {
        amount_minor,
        currency: "EUR".to_owned(),
    })
}

#[tokio::test]
async fn the_first_page_says_what_is_next_what_is_owed_and_what_is_unread() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let empty = home(&own).await;
    assert_eq!(empty.patient.id, id);
    assert_eq!((&empty.next_appointment, empty.unread_messages), (&None, 0));
    assert_eq!(
        (empty.action_items, empty.appointment_requests_supported),
        (Vec::new(), false)
    );
    let nothing = BalanceAnswer {
        outstanding: None,
        due_on: None,
        statement_count: 0,
    };
    assert_eq!(empty.balance, nothing);

    fill(&demo, id).await;
    let minutes = SignedDuration::from_mins;
    let sooner = book(&demo, id, minutes(20), json!({})).await;
    let cancelled = json!({ "status": "CANCELLED" });
    book(&demo, id, minutes(10), cancelled).await;
    book(&demo, id, minutes(-31), json!({})).await;
    let read = thread(&demo, id, "PATIENT", 1).await;
    said(&demo, &read, true).await;
    let page = home(&own).await;
    assert_eq!(page.next_appointment.unwrap().id, sooner.id);
    assert_eq!(page.unread_messages, 1);
    let owed = BalanceAnswer {
        outstanding: euros(2_500),
        due_on: None,
        statement_count: 1,
    };
    assert_eq!(page.balance, owed);

    // Whoever is late still finds the one that has begun.
    let under_way = book(&demo, id, minutes(-10), json!({})).await;
    // The page counts messages, and these are two in one conversation.
    said(&demo, &read, false).await;
    said(&demo, &read, false).await;
    let page = home(&own).await;
    assert_eq!(page.next_appointment.unwrap().id, under_way.id);
    assert_eq!(page.unread_messages, 3);
}

/// A statement that was paid still says what was on it.
#[tokio::test]
async fn what_was_paid_is_not_owed_and_a_credit_is_taken_off() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    statement(&demo, id, "PAID", 4_000).await;
    let balance = home(&own).await.balance;
    assert_eq!(
        (balance.outstanding, balance.statement_count),
        (euros(0), 1)
    );
    statement(&demo, id, "SENT", 2_500).await;
    statement(&demo, id, "SENT", 1_000).await;
    statement(&demo, id, "SENT", -700).await;
    statement(&demo, id, "GENERATED", 9_000).await;
    statement(&demo, id, "WRITTEN_OFF", 9_000).await;
    let balance = home(&own).await.balance;
    assert_eq!(
        (balance.outstanding, balance.statement_count),
        (euros(2_800), 4)
    );
}

/// Another program may write the three letters small. It is the same money.
#[tokio::test]
async fn amounts_in_two_currencies_are_not_added_up() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    statement(&demo, id, "SENT", 2_500).await;
    let small = json!({ "status": "SENT", "balanceCents": 1_000, "currency": "eur" });
    add::<Statement>(&demo, id, small).await;
    let owed = home(&own).await.balance.outstanding.unwrap();
    assert_eq!(owed.amount_minor, 3_500);
    assert!(owed.currency.eq_ignore_ascii_case("eur"), "{owed:?}");

    let dollars = json!({ "status": "SENT", "balanceCents": 2_500, "currency": "USD" });
    add::<Statement>(&demo, id, dollars).await;
    let balance = home(&own).await.balance;
    assert_eq!((balance.outstanding, balance.statement_count), (None, 3));
}
