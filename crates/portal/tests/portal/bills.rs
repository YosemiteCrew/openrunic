//! The statements of a patient.

use openrunic_api_portal::path;
use openrunic_api_portal::statements::{Owed, StatementAnswer};
use openrunic_app_core::testing::{Element, Role, StandIn, Visitor};

use crate::support::{id, money, offers, signed_in, statement, statement_in_full};

async fn opened(statements: &[StatementAnswer]) -> (Visitor, StandIn) {
    let (mut visitor, api) = signed_in().await;
    api.answers("GET", path::STATEMENTS, &statements);
    visitor.open("/bills").await;
    assert_eq!(visitor.status(), 200);
    (visitor, api)
}

#[tokio::test]
async fn a_statement_says_in_words_how_it_stands() {
    let (visitor, _) = opened(&[
        statement(1, Owed::Due, 3_800),
        statement(2, Owed::Paid, 0),
        // The practice owes it to the patient, and a minus is easily overlooked.
        statement(3, Owed::Credit, -2_000),
    ])
    .await;
    visitor.sees("Every statement the practice has issued and what each charge was for.");
    for (reference, words) in [
        (
            "Statement ST-1",
            "Status Due Due by No due date recorded Still to pay $38.00 USD",
        ),
        (
            "Statement ST-2",
            "Status Paid Due by No due date recorded Still to pay $0.00 USD",
        ),
        (
            "Statement ST-3",
            "Status In credit Due by No due date recorded Still to pay $20.00 USD credit",
        ),
    ] {
        let card = visitor.find(Role::Region.named(&format!("{reference}, Issued August 1, 2026")));
        card.says(&format!("{reference} Issued August 1, 2026 {words}"));
    }
    for sign in ["-$", "$-", "-2,", "-20.00", "\u{2212}", "("] {
        visitor.does_not_see(sign);
    }
}

/// Whoever adds them up would pay twice for it.
#[tokio::test]
async fn what_a_later_statement_asks_for_as_well_is_said_to_count_once() {
    let (visitor, _) = opened(&[
        statement(1, Owed::Due, 3_800),
        StatementAnswer {
            also_on_later: Some(money(3_300, "USD")),
            ..statement(2, Owed::Due, 4_500)
        },
        // What they have paid too much for one visit is as much as they owe for another.
        StatementAnswer {
            also_on_later: Some(money(-1_000, "USD")),
            ..statement(3, Owed::Paid, 0)
        },
    ])
    .await;
    let note = "is on a later bill as well. It counts once.";
    let card = |reference: &str| {
        let name = format!("{reference}, Issued August 1, 2026");
        visitor.find(Role::Region.named(&name)).text()
    };
    let later = card("Statement ST-1");
    assert!(!later.contains(note), "{later}");
    for (reference, says) in [
        ("Statement ST-2", "Still to pay $45.00 USD $33.00 USD"),
        (
            "Statement ST-3",
            "Still to pay $0.00 USD A credit of $10.00 USD",
        ),
    ] {
        let before = card(reference);
        assert!(before.contains(&format!("{says} {note}")), "{before}");
    }
}

#[tokio::test]
async fn nothing_is_left_to_pay_on_a_statement_that_was_paid() {
    // The API leaves on it what was to be paid.
    let paid = StatementAnswer {
        status: Owed::Paid,
        ..statement_in_full(1)
    };
    let (mut visitor, _) = opened(&[paid]).await;
    visitor.sees("Status Paid Due by September 15, 2026 Still to pay $0.00 USD");
    visitor.press("See what this was for").await;
    visitor.sees("Total $1,234.50 USD Still to pay $0.00 USD");
}

#[tokio::test]
async fn a_day_it_is_due_is_written_out() {
    let (visitor, _) = opened(&[statement_in_full(1)]).await;
    visitor.sees("Due by September 15, 2026");
    visitor.does_not_see("No due date recorded");
}

#[tokio::test]
async fn nothing_is_offered_that_the_practice_does_not_take_here() {
    let payable = StatementAnswer {
        payment_available: true,
        ..statement_in_full(2)
    };
    let (mut visitor, _) = opened(&[statement(1, Owed::Due, 3_800), payable]).await;
    // Only one of them has its lines, and none can be paid.
    assert_eq!(offers(&visitor), ["See what this was for"]);
    visitor.press("See what this was for").await;
    assert_eq!(offers(&visitor), ["Back to your statements"]);
    visitor.does_not_see("Pay this statement");
}

#[tokio::test]
async fn the_lines_of_a_statement_are_in_plain_words_with_the_code_beside_them() {
    let (mut visitor, _) = opened(&[statement(1, Owed::Paid, 0), statement_in_full(2)]).await;
    visitor.press("See what this was for").await;
    assert_eq!(visitor.address(), format!("/bills/{}", id(2)));
    visitor.sees("Statement ST-2 Issued August 1, 2026");
    let table = visitor.find(Role::Table.named("Charges on statement ST-2"));
    let columns = table.all(Role::ColumnHeader);
    let columns: Vec<_> = columns.iter().map(Element::name).collect();
    assert_eq!(
        columns,
        ["What it was for", "Code", "Quantity", "Amount (USD)"]
    );
    assert_eq!(
        table.rows(),
        [
            ["A visit of 20 minutes", "99213", "1", "$1,250.00"],
            ["A dose of a vaccine", "90471", "2.5", "$15.50 credit"],
        ]
    );
    visitor.sees("Amounts are in USD. A figure marked credit is money owed back to you.");
    visitor.sees("Total $1,234.50 USD Still to pay $38.00 USD");
    visitor.press("Back to your statements").await;
    assert_eq!(visitor.address(), "/bills");
    visitor.sees("Statement ST-1");
}

#[tokio::test]
async fn the_currency_is_that_of_the_money() {
    let mut one = statement_in_full(1);
    one.total = Some(money(123_450, "EUR"));
    one.balance = money(3_800, "EUR");
    for line in &mut one.lines {
        line.amount.currency = "EUR".to_owned();
    }
    let (mut visitor, _) = opened(&[one]).await;
    visitor.press("See what this was for").await;
    visitor.sees("Amount (EUR)");
    visitor.sees("Total €1,234.50 EUR Still to pay €38.00 EUR");
    visitor.sees("Amounts are in EUR.");
    visitor.does_not_see("USD");
    visitor.does_not_see("$");
}

#[tokio::test]
async fn an_amount_stands_the_way_the_reader_writes_it() {
    let (mut visitor, _) = opened(&[statement_in_full(1)]).await;
    visitor.reads("es");
    visitor.press("See what this was for").await;
    visitor.sees("Importe (USD)");
    visitor.sees("1250,00 $");
    visitor.sees("15,50 $ a su favor");
    visitor.sees("Total 1234,50 $ USD");
}

#[tokio::test]
async fn only_an_own_statement_opens_and_only_one_with_details() {
    let without_total = StatementAnswer {
        total: None,
        ..statement_in_full(3)
    };
    let without_details = StatementAnswer {
        details_available: false,
        ..statement_in_full(4)
    };
    let short = statement(1, Owed::Due, 100);
    let all = [short, statement_in_full(2), without_total, without_details];
    let (mut visitor, _) = opened(&all).await;
    // Of the four only one leads anywhere.
    assert_eq!(offers(&visitor), ["See what this was for"]);
    for (number, status) in [(1, 404), (2, 200), (3, 404), (4, 404), (5, 404)] {
        visitor.open(&format!("/bills/{}", id(number))).await;
        assert_eq!(visitor.status(), status, "{number}");
        if status == 404 {
            visitor.sees("This page is not here.");
            visitor.does_not_see("ST-");
        }
    }
}

#[tokio::test]
async fn whoever_has_no_statement_is_told_when_there_will_be_one() {
    let (visitor, _) = opened(&[]).await;
    visitor.sees("You have no statements.");
    visitor.sees("When the practice bills you for a visit, the statement appears here.");
    assert_eq!(offers(&visitor), Vec::<String>::new());
}
