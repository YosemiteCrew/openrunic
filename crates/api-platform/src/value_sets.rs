//! Value sets: which codes count as hypertension, or as an office visit.
//!
//! What is in one is said by rules and not by a list of codes, because a list would be out of date as
//! soon as another release of a code system is loaded. The rules are those of
//! [`openrunic_terminology::ValueSet`].

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Query,
    Resource, Route,
};
use openrunic_database::{Filter, tables::records::ValueSet};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::path;

/// Which value sets to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueSetQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// The one with this address.
    #[schemars(length(min = 1, max = 512))]
    pub url: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ValueSetSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of value sets can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ValueSetSort {
    /// By address.
    #[default]
    Url,
    /// By when it was loaded.
    CreatedAt,
}

/// A value set to load.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewValueSet {
    /// The address that a measure names it by.
    #[schemars(length(min = 1, max = 512))]
    pub url: String,
    /// What people call it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub description: Option<String>,
    /// Which codes are in it. It is stored as it is sent.
    #[schemars(with = "openrunic_terminology::ValueSet")]
    pub definition: Map<String, Value>,
}

impl Rules for NewValueSet {}

/// What to change about a value set. What is not mentioned stays as it is.
///
/// The address cannot be changed. A measure that names it would find another set there, or none.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueSetChange {
    /// What people call it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1024))]
    pub description: Option<String>,
    /// Which codes are in it. This takes the place of the whole definition.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<openrunic_terminology::ValueSet>")]
    pub definition: Option<Map<String, Value>>,
}

impl Rules for ValueSetChange {}

/// A value set.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueSetAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// The address that a measure names it by.
    pub url: String,
    /// What people call it.
    pub name: Option<String>,
    /// What it is for.
    pub description: Option<String>,
    /// Which codes are in it, as it is stored. It was checked when it came in through here, and one that
    /// came in another way can be anything.
    pub definition: Value,
    /// When it was loaded.
    pub created_at: Instant,
    /// When it was changed last.
    pub updated_at: Instant,
}

impl From<ValueSet> for ValueSetAnswer {
    fn from(row: ValueSet) -> Self {
        Self {
            id: row.id,
            url: row.url,
            name: row.name,
            description: row.description,
            definition: row.definition,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const VALUE_SETS: Resource = Resource {
    path: path::VALUE_SETS,
    one: "value set",
    many: "value sets",
    operation: "ValueSet",
    tag: "terminology",
    read: Permission::TerminologyRead,
    write: Permission::TerminologyWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        VALUE_SETS.list(list).describe(
            "What a quality measure means by a code list. Nothing ships here: measure specifications \
             are public, the value sets behind them are licensed, and a deployment loads the ones it \
             holds a licence for. A measure whose value sets are absent reports that it cannot be \
             computed rather than a rate from a partial list.",
        ),
        VALUE_SETS
            .create(load)
            .says(409, "A value set with that canonical URL already exists."),
        VALUE_SETS.read(read),
        VALUE_SETS.update(correct),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ValueSetQuery>,
) -> Result<Json<Page<ValueSetAnswer>>, Problem> {
    let filter = Filter::default().maybe_is("url", query.url);
    let order = query.order.of(match query.sort {
        ValueSetSort::Url => "url",
        ValueSetSort::CreatedAt => "createdAt",
    });
    let page = caller
        .list::<ValueSet>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(ValueSetAnswer::from)))
}

async fn load(
    caller: &mut Caller,
    Body(new): Body<NewValueSet>,
) -> Result<Created<ValueSetAnswer>, Problem> {
    let set = caller.insert::<ValueSet>(&new).await?;
    Ok(Created::at(path::value_set(set.id), set.into()))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ValueSetAnswer>, Problem> {
    Ok(Json(caller.read::<ValueSet>(id).await?.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ValueSetChange>,
) -> Result<Json<ValueSetAnswer>, Problem> {
    let set = caller.hold::<ValueSet>(id).await?;
    Ok(Json(caller.update(set, &change).await?.into()))
}
