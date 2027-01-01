//! The worklist: what is on it, in which order, and what it says to do.

use jiff::SignedDuration;
use openrunic_api_core::testing::{Demo, Person};
use openrunic_api_payments::{
    path,
    statements::StatementAnswer,
    worklist::{AgeingBucket, NextAction, Worklist, WorklistEntry},
};
use openrunic_database::{
    Filter,
    tables::{
        financial::{Statement, StatementStatus},
        scheduling::Appointment,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    alter, bill, biller_at, book, days_ago, entries, fifty_dollars, in_the_portal, noted, patient,
    payment, practice, refusal, sent, statement, stranger,
};

/// The demo practice on a day on which everybody has paid.
async fn paid_up() -> Demo {
    let demo = practice().await;
    alter::<Statement>(&demo, &Filter::default(), json!({ "status": "PAID" })).await;
    demo
}

/// The list as this person gets it for this question.
pub async fn worklist(person: &Person<'_>, query: &str) -> Worklist {
    let answer = person.get(&format!("{}?{query}", path::WORKLIST)).await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json().unwrap()
}

fn ids(list: &Worklist) -> Vec<Uuid> {
    assert_eq!(list.total, list.items.len());
    list.items.iter().map(|entry| entry.statement_id).collect()
}

#[tokio::test]
async fn the_oldest_debt_comes_first() {
    use AgeingBucket::{Current, Over90, To30, To60, To90};
    let demo = paid_up().await;
    let patient = patient(&demo).await;
    let ages = [
        (40, To60),
        (100, Over90),
        (0, Current),
        (75, To90),
        (12, To30),
    ];
    for (days, _) in ages {
        sent(&demo, patient, days, json!({})).await;
    }
    let list = worklist(&demo.signed_in_as("biller"), "").await;
    let found: Vec<_> = list
        .items
        .iter()
        .map(|entry| (entry.days_overdue, entry.bucket))
        .collect();
    let mut expected = ages.to_vec();
    expected.sort_by_key(|(days, _)| -days);
    assert_eq!(found, expected);
}

/// Of the same age, what still waits for its first letter comes before what has had one, and what was
/// generated first comes before what was generated later.
#[tokio::test]
async fn debts_of_the_same_age_always_come_in_the_same_order() {
    let demo = paid_up().await;
    let patient = patient(&demo).await;
    let later = sent(&demo, patient, 5, json!({ "generatedAt": days_ago(7) }))
        .await
        .id;
    let waiting = json!({ "status": "GENERATED", "generatedAt": days_ago(5) });
    let waiting = statement(&demo, patient, waiting).await.id;
    let earlier = sent(&demo, patient, 5, json!({ "generatedAt": days_ago(9) }))
        .await
        .id;
    let list = worklist(&demo.signed_in_as("biller"), "").await;
    assert_eq!(ids(&list), [waiting, earlier, later]);
}

#[tokio::test]
async fn every_balance_says_what_is_to_be_done_about_it_and_when() {
    let demo = paid_up().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let until = days_ago(-14);
    let ways = [
        (NextAction::Wait, 29, json!({})),
        (NextAction::Notice, 30, json!({})),
        (
            NextAction::WriteOff,
            90,
            json!({ "dunningCycle": 3, "balanceCents": 500 }),
        ),
        (
            NextAction::Escalate,
            90,
            json!({ "dunningCycle": 3, "balanceCents": 501 }),
        ),
        (
            NextAction::Held,
            40,
            json!({ "holdUntil": until, "holdReason": "Disputed." }),
        ),
        (NextAction::Settled, 50, json!({ "balanceCents": 0 })),
    ];
    for (action, days, row) in &ways {
        let row = sent(&demo, patient, *days, row.clone()).await;
        let list = worklist(
            &biller,
            &format!("action={}", json!(action).as_str().unwrap()),
        )
        .await;
        assert_eq!(ids(&list), [row.id], "{action:?} finds it and nothing else");
        let expected = WorklistEntry {
            statement_id: row.id,
            patient_id: patient,
            status: row.status,
            balance_cents: row.balance_cents,
            also_asked_for_cents: 0,
            currency: row.currency.clone(),
            days_overdue: *days,
            bucket: list.items[0].bucket,
            notices_sent: row.dunning_cycle,
            last_notice_at: row.last_notice_at,
            action: *action,
            actionable_at: match action {
                NextAction::Wait => Some(Instant::from(
                    *row.last_notice_at.unwrap() + SignedDuration::from_hours(24 * 30),
                )),
                NextAction::Held => Some(until),
                _ => None,
            },
            last_payment_at: None,
            last_payment_cents: None,
            last_payment_currency: None,
        };
        assert_eq!(list.items, [expected]);
    }
    let all = worklist(&biller, "").await;
    assert_eq!(
        ids(&all).len(),
        ways.len(),
        "without a question it has all of them"
    );
    let nothing = biller
        .get(&format!("{}?action=shout", path::WORKLIST))
        .await;
    assert_eq!(nothing.status, 400, "{nothing}");
}

#[tokio::test]
async fn what_is_over_or_not_yet_a_bill_is_not_on_the_list() {
    let demo = paid_up().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    for status in ["DRAFT", "PAID", "VOID", "WRITTEN_OFF"] {
        sent(&demo, patient, 100, json!({ "status": status })).await;
    }
    let nothing = worklist(&biller, "").await;
    assert_eq!((nothing.total, nothing.items.len()), (0, 0));

    let debt = sent(&demo, patient, 100, json!({})).await.id;
    assert_eq!(ids(&worklist(&biller, "").await), [debt]);
    let why = json!({ "reason": "Uncollectable." });
    let answer = biller.post(&path::write_off_statement(debt), &why).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(worklist(&biller, "").await, nothing);
}

/// A bill that was sent long ago and reminded of today has been owed since long ago.
#[tokio::test]
async fn a_debt_keeps_its_place_after_a_reminder() {
    let demo = paid_up().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let old = sent(&demo, patient, 80, json!({})).await.id;
    let newer = sent(&demo, patient, 20, json!({})).await.id;
    let notice = json!({ "deliveredVia": "EMAIL" });
    let answer = biller.post(&path::send_notice(old), &notice).await;
    assert_eq!(answer.json::<StatementAnswer>().unwrap().dunning_cycle, 2);
    let list = worklist(&biller, "").await;
    assert_eq!(ids(&list), [old, newer]);
    let first = &list.items[0];
    assert_eq!((first.days_overdue, first.bucket), (80, AgeingBucket::To90));
    assert_eq!(first.action, NextAction::Wait);
}

/// Money that has not arrived, was given back or came from an insurer is no payment of the patient, and
/// neither is money that the practice paid them.
#[tokio::test]
async fn every_balance_says_what_the_patient_paid_last() {
    let demo = paid_up().await;
    let (paid, never) = (patient(&demo).await, patient(&demo).await);
    let waiting = json!({ "status": "GENERATED", "generatedAt": days_ago(1), "currency": "EUR" });
    statement(&demo, paid, waiting).await;
    sent(&demo, never, 9, json!({})).await;
    let last = days_ago(4);
    for (status, source, amount, at) in [
        ("POSTED", "PATIENT", 700, days_ago(20)),
        ("POSTED", "ADAPTER", 900, last),
        ("POSTED", "PATIENT", 800, days_ago(12)),
        ("PENDING", "PATIENT", 1, days_ago(3)),
        ("VOIDED", "PATIENT", 2, days_ago(2)),
        ("POSTED", "PAYER_ERA", 3, days_ago(1)),
        ("POSTED", "PATIENT", -700, days_ago(1)),
        ("POSTED", "PATIENT", 0, days_ago(1)),
    ] {
        let said = json!({
            "status": status, "source": source, "amountCents": amount, "receivedAt": at,
        });
        payment(&demo, paid, said).await;
    }
    let list = worklist(&demo.signed_in_as("biller"), "").await.items;
    let said = |entry: &WorklistEntry| {
        let last = entry.last_payment_at.zip(entry.last_payment_cents);
        let last = last.zip(entry.last_payment_currency.clone());
        (entry.patient_id, entry.status, entry.currency.clone(), last)
    };
    let found: Vec<_> = list.iter().map(said).collect();
    let expected = [
        (never, StatementStatus::Sent, "USD".to_owned(), None),
        (
            paid,
            StatementStatus::Generated,
            "EUR".to_owned(),
            Some(((last, 900), "USD".to_owned())),
        ),
    ];
    assert_eq!(found, expected);
}

/// Whoever records a statement can name any day there is. One of them must not take the list away from
/// everybody else.
#[tokio::test]
async fn no_day_is_too_early_or_too_late_for_the_list() {
    let demo = paid_up().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let (first, last) = ("0001-01-01T00:00:00.000Z", "9999-12-30T22:00:00.000Z");
    for (generated, notice, hold, action) in [
        (first, first, first, NextAction::Notice),
        (last, last, first, NextAction::Wait),
        (first, last, last, NextAction::Held),
    ] {
        let said = json!({
            "status": "SENT", "dunningCycle": 1, "generatedAt": generated, "lastNoticeAt": notice,
            "holdUntil": hold, "holdReason": "Disputed.",
        });
        let answer = biller.post(path::STATEMENTS, &bill(patient, &said)).await;
        assert_eq!(answer.status, 201, "{answer}");
        let id = answer.json::<StatementAnswer>().unwrap().id;
        let list = worklist(&biller, "").await;
        let entry = list.items.iter().find(|entry| entry.statement_id == id);
        assert_eq!(entry.unwrap().action, action);
        let asked = if action == NextAction::Notice {
            200
        } else {
            409
        };
        let notice = json!({ "deliveredVia": "PRINT" });
        let answer = biller.post(&path::send_notice(id), &notice).await;
        assert_eq!(answer.status, asked, "{answer}");
    }
}

/// Leaving a row out would show a list that looks complete and is not.
#[tokio::test]
async fn one_closed_chart_closes_the_whole_list() {
    let demo = paid_up().await;
    let near = biller_at(&demo, "RIV").await;
    let theirs = stranger(&demo).await;
    book(&demo, theirs, "RIV").await;
    let bill = sent(&demo, theirs, 90, json!({})).await;
    assert_eq!(ids(&worklist(&near, "").await), [bill.id]);

    let closed = patient(&demo).await;
    sent(&demo, closed, 1, json!({})).await;
    for query in ["", "action=write-off"] {
        let answer = near.get(&format!("{}?{query}", path::WORKLIST)).await;
        assert_eq!(
            refusal(&answer),
            (404, "No such patient.".to_owned(), vec![])
        );
    }
    let denied = async || {
        let denied = entries(&demo, "chart.access.denied").await;
        assert!(denied.iter().all(|entry| entry.patient_id == Some(closed)));
        denied.len()
    };
    assert_eq!(denied().await, 2);

    // Whoever asks for what is open to them gets that, and hears how much there is besides, whatever is to be done about it.
    let open = worklist(&near, "leaveOutClosed=true").await;
    assert_eq!((ids(&open), open.left_out), (vec![bill.id], Some(1)));
    let open = worklist(&near, "leaveOutClosed=true&action=wait").await;
    assert_eq!((ids(&open), open.left_out), (vec![], Some(1)));
    assert_eq!(denied().await, 2);

    // One that was paid long ago keeps its state. Nobody has to look at it, so nobody is told that it is missing.
    let theirs = Filter::default().is("patientId", closed);
    alter::<Statement>(&demo, &theirs, json!({ "balanceCents": 0 })).await;
    let open = worklist(&near, "leaveOutClosed=true").await;
    assert_eq!((ids(&open), open.left_out), (vec![bill.id], Some(0)));

    book(&demo, closed, "RIV").await;
    let open = worklist(&near, "leaveOutClosed=true").await;
    assert_eq!((ids(&open).len(), open.left_out), (2, Some(0)));
    let all = worklist(&near, "").await;
    assert_eq!((ids(&all).len(), all.left_out), (2, None));
}

/// Somebody who came once, years ago, and still owes something. One such bill used to close the list for everybody.
#[tokio::test]
async fn what_is_owed_from_years_ago_is_in_the_list_and_can_be_paid() {
    let demo = paid_up().await;
    let (near, far) = (biller_at(&demo, "SPR").await, biller_at(&demo, "RIV").await);
    let who = patient(&demo).await;
    let years_ago = json!({ "start": days_ago(800), "end": days_ago(799) });
    let theirs = Filter::default().is("patientId", who);
    alter::<Appointment>(&demo, &theirs, years_ago).await;
    let bill = sent(&demo, who, 790, json!({})).await;
    assert_eq!(ids(&worklist(&near, "").await), [bill.id]);
    let payment = near
        .post(path::PAYMENTS, &fifty_dollars(who, &json!({})))
        .await;
    assert_eq!(payment.status, 201, "{}", payment.text());

    let answer = far.get(path::WORKLIST).await;
    assert_eq!(
        refusal(&answer),
        (404, "No such patient.".to_owned(), vec![])
    );
}

#[tokio::test]
async fn patients_see_what_they_owe_themselves() {
    let demo = paid_up().await;
    let (patient, other) = (stranger(&demo).await, stranger(&demo).await);
    let own = sent(&demo, patient, 10, json!({})).await.id;
    sent(&demo, other, 20, json!({})).await;
    let list = worklist(&in_the_portal(&demo, patient), "").await;
    assert_eq!(ids(&list), [own]);
}

/// Also when there is nothing to do about somebody: whether they owe anything was looked up.
#[tokio::test]
async fn whoever_reads_the_list_has_looked_at_everybody_who_owes_something() {
    let demo = paid_up().await;
    let (one, other) = (patient(&demo).await, patient(&demo).await);
    let rows = [
        (sent(&demo, one, 10, json!({})).await.id, one),
        (sent(&demo, other, 20, json!({})).await.id, other),
    ];
    let biller = demo.signed_in_as("biller");
    assert_eq!(worklist(&biller, "action=settled").await.total, 0);
    let [read] = entries(&demo, "phi.read").await.try_into().unwrap();
    let said = noted(&read);
    let targets = said["targets"].as_array().unwrap();
    assert_eq!(targets.len(), rows.len());
    for (statement, patient) in rows {
        let target: Value = json!({ "type": "Statement", "id": statement, "patientId": patient });
        assert!(targets.contains(&target), "{said}");
    }
}
