//! What a patient was told they owe.

use jiff::SignedDuration;
use openrunic_api_core::testing::Demo;
use openrunic_api_payments::balance::BalanceAnswer;
use openrunic_api_portal::{
    home::HomeAnswer,
    path, routes,
    statements::{Money, Owed, StatementAnswer},
};
use openrunic_database::tables::financial::Statement;
use serde_json::json;

use crate::support::{add, charged, moment, paid_for, patient, statement};

#[tokio::test]
async fn a_statement_says_what_is_left_in_its_own_currency() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let row = json!({
        "status": "SENT",
        "balanceCents": 2_500,
        "currency": "EUR",
        "generatedAt": "2026-01-02T03:04:05.678Z",
    });
    let sent: Statement = add(&demo, id, row).await;
    let statements: Vec<StatementAnswer> = own.get(path::STATEMENTS).await.json().unwrap();
    assert_eq!(
        statements,
        [StatementAnswer {
            id: sent.id,
            reference: sent.id.to_string(),
            issued_on: sent.generated_at,
            due_on: None,
            status: Owed::Due,
            total: None,
            balance: Money {
                amount_minor: 2_500,
                currency: "EUR".to_owned(),
            },
            also_on_later: None,
            lines: Vec::new(),
            details_available: false,
            payment_available: false,
        }]
    );
}

/// The balance on a statement does not change by itself, and two of them can ask for the same visit.
#[tokio::test]
async fn a_statement_says_what_is_left_by_now_and_what_a_later_one_asks_for_as_well() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let charge = charged(&demo, id, 1, 3_300).await;
    let mut sent = Vec::new();
    for seconds_ago in [20, 10] {
        let then = moment(SignedDuration::from_secs(-seconds_ago));
        let row = json!({
            "status": "SENT",
            "balanceCents": 3_300,
            "currency": "USD",
            "createdAt": then,
            "generatedAt": then,
        });
        sent.push(add::<Statement>(&demo, id, row).await.id);
    }
    let dollars = |amount_minor| Money {
        amount_minor,
        currency: "USD".to_owned(),
    };
    for (paid, left) in [(0, 3_300), (1_300, 2_000), (2_000, 0), (500, -500)] {
        if paid > 0 {
            paid_for(&demo, &charge, paid).await;
        }
        let statements: Vec<StatementAnswer> = own.get(path::STATEMENTS).await.json().unwrap();
        let said: Vec<_> = statements
            .into_iter()
            .map(|one| (one.id, one.balance, one.also_on_later, one.status))
            .collect();
        let status = match left {
            ..0 => Owed::Credit,
            0 => Owed::Paid,
            1.. => Owed::Due,
        };
        let also = (left != 0).then(|| dollars(left));
        let expected = [
            (sent[1], dollars(left), None, status),
            (sent[0], dollars(left), also, status),
        ];
        assert_eq!(said, expected);
        let home: HomeAnswer = own.get(path::HOME).await.json().unwrap();
        assert_eq!(home.balance.outstanding, Some(dollars(left)));
        assert_eq!(home.balance.statement_count, 2);
    }
}

/// A debt for one visit and a credit for another can come to nothing on the one, and the credit is on the other as well.
#[tokio::test]
async fn a_credit_on_two_statements_counts_once_whichever_of_them_is_the_later() {
    for first_is_the_later in [false, true] {
        let mut addresses = routes();
        addresses.extend(openrunic_api_payments::routes());
        let demo = Demo::new(addresses).await.unwrap();
        let (id, own) = patient(&demo).await;
        let mut charges = Vec::new();
        for (days_ago, cents) in [(3, 1_000), (2, 1_000), (1, 700)] {
            charges.push(charged(&demo, id, days_ago, cents).await);
        }
        // The one in the middle is on both of them.
        for (is_first, from, to, cents) in [(true, 0, 1, 2_000), (false, 1, 2, 1_700)] {
            let is_later = is_first == first_is_the_later;
            let then = moment(SignedDuration::from_secs(if is_later { -10 } else { -20 }));
            let row = json!({
                "status": "SENT",
                "balanceCents": cents,
                "currency": "USD",
                "periodStart": charges[from].service_date,
                "periodEnd": charges[to].service_date,
                "createdAt": then,
                "generatedAt": then,
            });
            add::<Statement>(&demo, id, row).await;
        }
        let biller = demo.signed_in_as("biller");
        for (paid, altogether) in [(0, 2_700), (1_000, 1_700), (1_000, 700), (1_000, -300)] {
            if paid > 0 {
                paid_for(&demo, &charges[1], paid).await;
            }
            let statements: Vec<StatementAnswer> = own.get(path::STATEMENTS).await.json().unwrap();
            // Somebody who reads the page adds them up like this.
            let added = statements.iter().map(|one| {
                let also = one.also_on_later.as_ref();
                one.balance.amount_minor - also.map_or(0, |also| also.amount_minor)
            });
            let home: HomeAnswer = own.get(path::HOME).await.json().unwrap();
            let chart = openrunic_api_payments::path::balance(id);
            let chart: BalanceAnswer = biller.get(&chart).await.json().unwrap();
            assert_eq!(added.sum::<i64>(), altogether, "{statements:?}");
            assert_eq!(home.balance.outstanding.unwrap().amount_minor, altogether);
            assert_eq!(chart.owed[0].cents, altogether);
            let comes_to_nothing = statements.iter().any(|one| one.status == Owed::Paid);
            assert_eq!(comes_to_nothing, altogether == 700);
        }
    }
}

#[tokio::test]
async fn only_what_was_sent_to_somebody_is_shown_to_them() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let mut expected = Vec::new();
    for (status, cents, owed) in [
        ("DRAFT", 100, None),
        ("GENERATED", 200, None),
        ("VOID", 300, None),
        ("WRITTEN_OFF", 400, None),
        ("SENT", 500, Some(Owed::Due)),
        ("SENT", 0, Some(Owed::Paid)),
        ("SENT", -600, Some(Owed::Credit)),
        ("PAID", 700, Some(Owed::Paid)),
        ("PAID", 0, Some(Owed::Paid)),
        ("PAID", -800, Some(Owed::Credit)),
    ] {
        let row = statement(&demo, id, status, cents).await;
        // The latest comes first.
        if let Some(owed) = owed {
            expected.insert(0, (row.id, i64::from(cents), owed));
        }
    }
    let statements: Vec<StatementAnswer> = own.get(path::STATEMENTS).await.json().unwrap();
    let found = statements.iter();
    let found: Vec<_> = found
        .map(|one| (one.id, one.balance.amount_minor, one.status))
        .collect();
    assert_eq!(found, expected);
}
