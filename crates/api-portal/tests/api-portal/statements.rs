//! What a patient was told they owe.

use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    path, routes,
    statements::{Money, Owed, StatementAnswer},
};
use openrunic_database::tables::financial::Statement;
use serde_json::json;

use crate::support::{add, patient, statement};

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
            lines: Vec::new(),
            details_available: false,
            payment_available: false,
        }]
    );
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
