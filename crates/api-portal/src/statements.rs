//! What a patient owes the practice, as it was told them.

use openrunic_api_core::{About, Caller, Json, Method, Permission, Problem, Route, needs};
use openrunic_api_payments::lines::{Left, left_on};
use openrunic_database::{
    Filter, Order,
    tables::financial::{Statement, StatementStatus},
};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{TAG, path, patient::signed_in};

/// A statement that was sent to the patient.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementAnswer {
    /// Which one.
    pub id: Uuid,
    /// What to name when somebody asks about it.
    pub reference: String,
    /// When it was made.
    pub issued_on: Instant,
    /// Until when it is to be paid.
    pub due_on: Option<Day>,
    /// Whether anything is owed.
    pub status: Owed,
    /// What everything on it came to. Nothing is said about that yet.
    pub total: Option<Money>,
    /// What is left to pay by now, or what it came to when it was paid. Below zero, the practice owes it to the patient.
    pub balance: Money,
    /// How much of that is left on a later statement as well, when it is. The patient pays it once. Below zero, it is a
    /// credit, and the balance can come to nothing with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also_on_later: Option<Money>,
    /// What it is for. Nothing is shown of that yet.
    pub lines: Vec<StatementLine>,
    /// Whether there is more to see about it here.
    pub details_available: bool,
    /// Whether it can be paid here.
    pub payment_available: bool,
}

/// Whether anything is owed on a statement.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Owed {
    /// The patient owes something.
    Due,
    /// Nobody owes anything.
    Paid,
    /// The practice owes the patient something.
    Credit,
}

/// One thing a statement is for.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementLine {
    /// Which one.
    pub id: String,
    /// What it was.
    pub description: String,
    /// Its code.
    pub code: String,
    /// How many of it.
    pub quantity: f64,
    /// What it came to.
    pub amount: Money,
}

/// An amount of money.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Money {
    /// How much, in the smallest unit of the currency: cents.
    pub amount_minor: i64,
    /// The currency, in the three letters of ISO 4217.
    #[schemars(length(equal = 3))]
    pub currency: String,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::STATEMENTS,
        needs(Permission::PaymentRead, list),
        About {
            operation: "listPortalStatements",
            tag: TAG,
            summary: "List the signed-in patient's delivered statements.",
            description: "",
            answers: &[(200, "The delivered patient statements.")],
        },
    )
}

async fn list(caller: &mut Caller) -> Result<Json<Vec<StatementAnswer>>, Problem> {
    signed_in(caller).await?;
    Ok(Json(theirs(caller).await?))
}

/// The statements of whoever has signed in, the latest first: those that the practice has sent them.
pub(crate) async fn theirs(caller: &mut Caller) -> Result<Vec<StatementAnswer>, Problem> {
    let latest = [Order::Falling("generatedAt")];
    let rows: Vec<Statement> = caller.all(&Filter::default(), &latest).await?;
    let left = left_on(caller, &rows).await?;
    let answer = |row: Statement| StatementAnswer::new(left.get(&row.id).copied(), row);
    Ok(rows.into_iter().map(answer).collect())
}

/// What a patient owes altogether, or none when that cannot be said in one number: when nothing was sent,
/// and when there are several currencies, because nobody here knows what one of them is worth in another.
///
/// A statement that was paid keeps the amount that was on it, so it does not count. What is on two of them counts once, also
/// when it is a credit and the rest of one of them is as much, so that it comes to nothing.
pub(crate) fn outstanding(statements: &[StatementAnswer]) -> Option<Money> {
    let (first, others) = statements.split_first()?;
    let currency = &first.balance.currency;
    // Another program may write the three letters small. It is the same money.
    let is_same = |other: &StatementAnswer| other.balance.currency.eq_ignore_ascii_case(currency);
    if !others.iter().all(is_same) {
        return None;
    }
    let adds = statements.iter().map(|one| {
        let is_paid = one.status == Owed::Paid;
        let left = if is_paid { 0 } else { one.balance.amount_minor };
        let also = one.also_on_later.as_ref();
        left - also.map_or(0, |also| also.amount_minor)
    });
    Some(Money {
        amount_minor: adds.sum(),
        currency: currency.clone(),
    })
}

impl StatementAnswer {
    /// A statement of which so much is left to pay by now, or as it is when it does not ask for anything any more.
    fn new(left: Option<Left>, row: Statement) -> Self {
        let is_paid = row.status == StatementStatus::Paid;
        let cents = left.map_or(row.balance_cents.into(), |left| left.cents);
        let known = left.map(|left| left.known).filter(|known| *known != 0);
        let money = |amount_minor| Money {
            amount_minor,
            currency: row.currency.clone(),
        };
        Self {
            id: row.id,
            reference: row.id.to_string(),
            issued_on: row.generated_at,
            due_on: None,
            status: match cents {
                ..0 => Owed::Credit,
                0 => Owed::Paid,
                1.. if is_paid => Owed::Paid,
                1.. => Owed::Due,
            },
            total: None,
            balance: money(cents),
            also_on_later: known.map(money),
            lines: Vec::new(),
            details_available: false,
            payment_available: false,
        }
    }
}
