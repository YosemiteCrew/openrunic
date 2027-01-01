//! The statements of a patient, and what is on one of them.
//!
//! Nothing can be paid here, because the API takes no payment from a patient.

use maud::{Html, html};
use openrunic_api_portal::path;
use openrunic_api_portal::statements::{Money, Owed, StatementAnswer, StatementLine};
use openrunic_app_core::{Answer, Failure, FailureKind, Id, Page, Visit};
use openrunic_i18n::{Language, Number, say};
use openrunic_ui::{
    Align, Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon, Press, Table,
};
use uuid::Uuid;

use crate::sections::BILLS;
use crate::words;

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let statements: Vec<StatementAnswer> = visit.get(path::STATEMENTS).await?;
    let body = html! {
        @if statements.is_empty() {
            (EmptyState {
                title: say!(t, "portal.bills.empty.title"),
                message: say!(t, "portal.bills.empty.message"),
                icon: Some(Icon::Receipt),
                action: None,
            })
        } @else {
            div class="portal-stack" {
                @for statement in &statements { (short(t, statement)) }
            }
        }
    };
    Ok(page(t, body))
}

/// The API gives a patient their own statements and no others, so the number of somebody else's leads nowhere, and
/// neither does one whose details it does not have.
pub(crate) async fn show_one(Id(id): Id<Uuid>, visit: Visit) -> Answer {
    let statements: Vec<StatementAnswer> = visit.get(path::STATEMENTS).await?;
    let statement = statements.iter().find(|statement| statement.id == id);
    let found = statement.and_then(|statement| Some((statement, details(statement)?)));
    let (statement, total) = found.ok_or_else(|| Failure::new(FailureKind::NotFound))?;
    Ok(page(visit.t, in_full(visit.t, statement, total)))
}

fn page(t: Language, body: Html) -> Page {
    Page {
        description: say!(t, "portal.bills.lede").into(),
        ..Page::new(say!(t, "portal.bills.title"), body)
    }
}

/// What the lines of a statement come to, when the API has them.
fn details(statement: &StatementAnswer) -> Option<&Money> {
    let total = statement.total.as_ref();
    total.filter(|_| statement.details_available)
}

/// What is left to pay. The API leaves the amount on a statement that was paid, and nobody owes that any more.
fn left_to_pay(statement: &StatementAnswer) -> Money {
    let balance = &statement.balance;
    let is_paid = statement.status == Owed::Paid;
    Money {
        amount_minor: if is_paid { 0 } else { balance.amount_minor },
        currency: balance.currency.clone(),
    }
}

/// A statement as one of many.
fn short(t: Language, statement: &StatementAnswer) -> Html {
    let (tone, status) = match statement.status {
        Owed::Due => (BadgeTone::Neutral, say!(t, "portal.bills.status.due")),
        Owed::Paid => (BadgeTone::Success, say!(t, "portal.bills.status.paid")),
        Owed::Credit => (BadgeTone::Success, say!(t, "portal.bills.status.credit")),
    };
    let due = statement.due_on.map(|day| t.long_date(*day));
    let due = due.unwrap_or_else(|| say!(t, "portal.bills.statement.noDueDate").to_owned());
    let variant = match statement.status {
        Owed::Due => ButtonVariant::Primary,
        Owed::Paid | Owed::Credit => ButtonVariant::Secondary,
    };
    card(
        t,
        statement,
        html! {
            (words::facts(&[
                (
                    say!(t, "portal.bills.statement.status"),
                    html! { (Badge { label: status, tone, ..Badge::default() }) },
                ),
                (say!(t, "portal.bills.statement.dueBy"), html! { (due) }),
                (
                    say!(t, "portal.bills.statement.stillToPay"),
                    words::amount_with_code(t, &left_to_pay(statement)),
                ),
            ]))
            @if let Some(also) = &statement.also_on_later {
                @let amount = words::amount_in_words(t, also);
                p class="or-body" {
                    @if also.amount_minor < 0 {
                        (say!(t, "portal.bills.statement.creditOnLater", amount = amount))
                    } @else {
                        (say!(t, "portal.bills.statement.alsoOnLater", amount = amount))
                    }
                }
            }
            @if details(statement).is_some() {
                div class="portal-actions" {
                    (Button {
                        label: say!(t, "portal.bills.statement.open"),
                        icon: Some(Icon::Receipt),
                        variant,
                        press: Press::Open(&format!("{BILLS}/{}", statement.id)),
                        ..Button::default()
                    })
                }
            }
        },
    )
}

/// A statement with its lines.
fn in_full(t: Language, statement: &StatementAnswer, total: &Money) -> Html {
    let currency = &total.currency;
    let sum = |label: &str, money: &Money| {
        html! {
            div class="portal-total-row" {
                p class="portal-total-row__label" { (label) }
                (words::amount_with_code(t, money))
            }
        }
    };
    card(
        t,
        statement,
        html! {
            (lines(t, statement, currency))
            p class="portal-table-note" { (say!(t, "portal.bills.lines.note", currency = currency)) }
            (sum(say!(t, "portal.bills.statement.total"), total))
            (sum(say!(t, "portal.bills.statement.stillToPay"), &left_to_pay(statement)))
            div class="portal-actions" {
                (Button {
                    label: say!(t, "portal.bills.back"),
                    icon: Some(Icon::ArrowLeft),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open(BILLS),
                    ..Button::default()
                })
            }
        },
    )
}

/// Two of them can be issued on one day, so a screen reader calls each of them by its reference as well.
fn card(t: Language, statement: &StatementAnswer, body: Html) -> Html {
    let reference = &statement.reference;
    let reference = say!(t, "portal.bills.statement.overline", reference = reference);
    let issued = words::day(t, statement.issued_on);
    let issued = say!(t, "portal.bills.statement.title", date = issued);
    html! {
        (Card {
            overline: &reference,
            title: &format!("{reference}, {issued}"),
            heading: Some(html! { (issued) }),
            body,
            id: &format!("statement-{}", statement.id),
            ..Card::default()
        })
    }
}

fn lines(t: Language, statement: &StatementAnswer, currency: &str) -> Html {
    let reference = &statement.reference;
    html! {
        (Table {
            rows: &statement.lines,
            row_id: &|line| format!("line-{}", line.id),
            caption: &say!(t, "portal.bills.lines.caption", reference = reference),
            columns: &[
                Column {
                    header: say!(t, "portal.bills.lines.description"),
                    cell: &|line: &StatementLine| html! { (line.description) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "portal.bills.lines.code"),
                    mono: true,
                    cell: &|line| html! { (line.code) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "portal.bills.lines.quantity"),
                    numeric: true,
                    cell: &|line| html! { (quantity(t, line.quantity)) },
                    ..Column::default()
                },
                Column {
                    header: &say!(t, "portal.bills.lines.amount", currency = currency),
                    align: Some(Align::Right),
                    cell: &|line| words::amount(t, &line.amount),
                    ..Column::default()
                },
            ],
            ..Table::default()
        })
    }
}

/// How many of something. It is written with all its digits, because half a unit is not one.
fn quantity(t: Language, quantity: f64) -> String {
    let number = Number::try_from(quantity);
    number.map_or_else(|_| quantity.to_string(), |number| t.exact_number(number))
}
