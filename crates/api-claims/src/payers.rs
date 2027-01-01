//! Payers: who can be billed, and what each of them is called.

use openrunic_api_core::{
    Caller, Direction, Flag, Ids, Json, Page, Paging, Permission, Problem, Query, Resource, Route,
};
use openrunic_database::{Filter, tables::registration::Payer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which payers to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayerQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// These, by their identifiers, for the names in a list of claims.
    pub ids: Option<Ids>,
    /// Whether the practice still bills them.
    pub active: Option<Flag>,
    /// Which way they are sorted by name.
    #[serde(default)]
    pub order: Direction,
}

/// A payer.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PayerAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it is called.
    pub name: String,
    /// The number that claims to it are addressed with.
    pub x12_payer_id: Option<String>,
    /// Whether the practice still bills it.
    pub active: bool,
}

impl From<Payer> for PayerAnswer {
    fn from(row: Payer) -> Self {
        Self {
            id: row.id,
            name: row.name,
            x12_payer_id: row.x12_payer_id,
            active: row.active,
        }
    }
}

const PAYERS: Resource = Resource {
    path: path::PAYERS,
    one: "payer",
    many: "payers",
    operation: "Payer",
    tag: "coverage",
    read: Permission::CoverageRead,
    write: Permission::CoverageWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![PAYERS.list(list).describe(
        "Coverage, claims and remittances name a payer by its id. `ids` names a set of them, \
         comma-separated, for a caller holding a page of claims and needing the names on them.",
    )]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<PayerQuery>,
) -> Result<Json<Page<PayerAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("active", query.active.map(bool::from))
        .given(query.ids, |filter, ids| filter.is_one_of("id", ids));
    let order = [query.order.of("name")];
    let page = caller.list::<Payer>(&filter, &order, query.paging).await?;
    Ok(Json(page.map(PayerAnswer::from)))
}
