//! What a patient owes altogether.

use std::collections::BTreeMap;

use openrunic_api_core::{About, Caller, Id, Json, Method, Permission, Problem, Route, needs};
use openrunic_database::{
    Filter,
    tables::financial::{Statement, StatementStatus},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{lines::left_on, path};

/// What a patient owes altogether.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceAnswer {
    /// How much, in every currency of the statements that have gone out to them. There is none before the first of these.
    pub owed: Vec<Owed>,
    /// How many statements there are for them, also those that have not gone out.
    pub statement_count: usize,
}

/// What a patient owes in one currency.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Owed {
    /// The currency, in three letters.
    pub currency: String,
    /// How much. Below zero, the practice owes it to them.
    pub cents: i64,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::balance("{id}"),
        needs(Permission::PaymentRead, balance),
        About {
            operation: "readPatientBalance",
            tag: "statements",
            summary: "Read what a patient owes altogether.",
            description: "What is left to pay by now on the statements that have gone out to them. A \
                visit that is on two of these counts once, and what was paid since does not count, also \
                when a statement still says it. Nothing counts that no statement says. Below zero, the \
                practice owes it to the patient.",
            answers: &[(200, "The balance.")],
        },
    )
    .id_is("Patient id (UUIDv7).")
}

async fn balance(caller: &mut Caller, Id(patient): Id) -> Result<Json<BalanceAnswer>, Problem> {
    let theirs = Filter::default().is("patientId", patient);
    let statements: Vec<Statement> = caller.all(&theirs, &[]).await?;
    let left = left_on(caller, &statements).await?;
    let mut owed: BTreeMap<String, i64> = BTreeMap::new();
    let gone_out = |statement: &&Statement| {
        matches!(
            statement.status,
            StatementStatus::Sent | StatementStatus::Paid
        )
    };
    for statement in statements.iter().filter(gone_out) {
        // Another program may write the three letters small. It is the same money.
        let currency = statement.currency.to_ascii_uppercase();
        let adds = left.get(&statement.id).map_or(0, |left| left.adds());
        *owed.entry(currency).or_default() += adds;
    }
    let owed = owed.into_iter();
    Ok(Json(BalanceAnswer {
        owed: owed
            .map(|(currency, cents)| Owed { currency, cents })
            .collect(),
        statement_count: statements.len(),
    }))
}
