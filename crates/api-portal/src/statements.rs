//! What a patient owes the practice, as it was told them.

use openrunic_api_core::{About, Caller, Json, Method, Permission, Problem, Route, needs};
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
    /// What everything on it came to. A statement keeps only what is left of that.
    pub total: Option<Money>,
    /// What is left to pay. Below zero, the practice owes it to the patient.
    pub balance: Money,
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

/// The statements of whoever has signed in, the latest first.
///
/// One that was not sent yet is the practice's own business, and so is one that was taken back or written
/// off: nobody has told the patient about it.
pub(crate) async fn theirs(caller: &mut Caller) -> Result<Vec<StatementAnswer>, Problem> {
    let sent = [StatementStatus::Sent, StatementStatus::Paid];
    let sent = Filter::default().is_one_of("status", sent);
    let latest = [Order::Falling("generatedAt")];
    let rows: Vec<Statement> = caller.all(&sent, &latest).await?;
    Ok(rows.into_iter().map(StatementAnswer::from).collect())
}

/// What a patient owes altogether, or none when that cannot be said in one number: when nothing was sent,
/// and when there are several currencies, because nobody here knows what one of them is worth in another.
///
/// A statement that was paid keeps the amount that was on it, so it does not count.
pub(crate) fn outstanding(statements: &[StatementAnswer]) -> Option<Money> {
    let (first, others) = statements.split_first()?;
    let currency = &first.balance.currency;
    if others
        .iter()
        .any(|other| other.balance.currency != *currency)
    {
        return None;
    }
    let owed = statements.iter().filter(|one| one.status != Owed::Paid);
    Some(Money {
        amount_minor: owed.map(|one| one.balance.amount_minor).sum(),
        currency: currency.clone(),
    })
}

impl From<Statement> for StatementAnswer {
    fn from(row: Statement) -> Self {
        let is_paid = row.status == StatementStatus::Paid;
        Self {
            id: row.id,
            reference: row.id.to_string(),
            issued_on: row.generated_at,
            due_on: None,
            status: match row.balance_cents {
                ..0 => Owed::Credit,
                0 => Owed::Paid,
                1.. if is_paid => Owed::Paid,
                1.. => Owed::Due,
            },
            total: None,
            balance: Money {
                amount_minor: row.balance_cents.into(),
                currency: row.currency,
            },
            lines: Vec::new(),
            details_available: false,
            payment_available: false,
        }
    }
}
