//! The codes a practice has loaded, and what each of them means.
//!
//! None come with openrunic. The code systems that are used most have licences of their own, and every
//! practice loads what it has a licence for. A chart keeps the code and its system in any case, so a
//! code that was never loaded is shown without its meaning and is not lost.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Json, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, needs,
};
use openrunic_database::{Filter, tables::records::TerminologyCode};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::path;

/// Which codes to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminologyCodeQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this code system.
    #[schemars(length(min = 1, max = 255))]
    pub system: Option<String>,
    /// Exactly this code.
    #[schemars(length(min = 1, max = 64))]
    pub code: Option<String>,
    /// Whether it is still in use.
    pub is_active: Option<Flag>,
    /// This is somewhere in what it means.
    #[schemars(length(min = 1, max = 128))]
    pub q: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: TerminologyCodeSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of codes can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminologyCodeSort {
    /// By what they mean.
    #[default]
    Display,
    /// By the code itself.
    Code,
    /// By when they were loaded.
    CreatedAt,
}

/// A code to load.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTerminologyCode {
    /// The address of the code system it belongs to.
    #[schemars(length(min = 1, max = 255))]
    pub system: String,
    /// The code itself.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// What it means, for people.
    #[schemars(length(min = 1, max = 256))]
    pub display: String,
    /// The release it comes from. The same code in another release is another row.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 32))]
    pub version: Option<String>,
    /// The code one level above it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub parent_code: Option<String>,
    /// Whether it is still in use. It is unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    /// What else the publisher says about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<Map<String, Value>>,
}

impl Rules for NewTerminologyCode {}

/// What to change about a code. What is not mentioned stays as it is.
///
/// The system, the code and the release cannot be changed. Together they are what a chart cites.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminologyCodeChange {
    /// What it means, for people.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub display: Option<String>,
    /// The code one level above it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub parent_code: Option<String>,
    /// Whether it is still in use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_active: Option<bool>,
    /// What else the publisher says about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<Map<String, Value>>,
}

impl Rules for TerminologyCodeChange {}

/// A code.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminologyCodeAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// The address of the code system it belongs to.
    pub system: String,
    /// The code itself.
    pub code: String,
    /// What it means, for people.
    pub display: String,
    /// The release it comes from. Empty when nobody said.
    pub version: String,
    /// The code one level above it.
    pub parent_code: Option<String>,
    /// Whether it is still in use.
    pub is_active: bool,
    /// What else the publisher says about it.
    pub properties: Option<Map<String, Value>>,
    /// When it was loaded.
    pub created_at: Instant,
    /// When it was changed last.
    pub updated_at: Instant,
}

impl From<TerminologyCode> for TerminologyCodeAnswer {
    fn from(row: TerminologyCode) -> Self {
        Self {
            id: row.id,
            system: row.system,
            code: row.code,
            display: row.display,
            version: row.version,
            parent_code: row.parent_code,
            is_active: row.is_active,
            properties: match row.properties {
                Some(Value::Object(properties)) => Some(properties),
                _ => None,
            },
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Which code to look up.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupQuery {
    /// The address of the code system.
    #[schemars(length(min = 1, max = 255))]
    pub system: String,
    /// The code itself.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
}

/// What a code means.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupAnswer {
    /// The address of the code system.
    pub system: String,
    /// The code itself.
    pub code: String,
    /// What it means, for people.
    pub display: String,
    /// The release it comes from. Empty when nobody said.
    pub version: String,
    /// Whether it is still in use.
    pub is_active: bool,
}

impl From<TerminologyCode> for LookupAnswer {
    fn from(row: TerminologyCode) -> Self {
        Self {
            system: row.system,
            code: row.code,
            display: row.display,
            version: row.version,
            is_active: row.is_active,
        }
    }
}

const CODES: Resource = Resource {
    path: path::TERMINOLOGY,
    one: "terminology code",
    many: "terminology codes",
    operation: "TerminologyCode",
    tag: "terminology",
    read: Permission::TerminologyRead,
    write: Permission::TerminologyWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        CODES.list(list).describe(
            "Terminology is bring-your-own: this repository ships no code content, so this list holds \
             exactly what the deployment loaded and is licensed for.",
        ),
        CODES
            .create(load)
            .says(409, "That system, code and version are already loaded."),
        Route::new(
            Method::GET,
            path::LOOKUP,
            needs(Permission::TerminologyRead, look_up),
            About {
                operation: "lookupTerminologyCode",
                tag: "terminology",
                summary: "Resolve one code to its display.",
                description: "Terminology is bring-your-own: this repository ships no code content, \
                    because the widely used clinical code sets carry their own licences and each \
                    deployment loads only what it is licensed for. A code the deployment has not \
                    loaded answers 404, which degrades display and never data - the raw code and its \
                    system are stored on the clinical row either way.",
                answers: &[
                    (200, "The resolved code."),
                    (404, "That code set is not loaded in this deployment."),
                ],
            },
        ),
        CODES.read(read),
        CODES.update(correct),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<TerminologyCodeQuery>,
) -> Result<Json<Page<TerminologyCodeAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("system", query.system)
        .maybe_is("code", query.code)
        .maybe_is("isActive", query.is_active)
        .given(query.q, |filter, sought| {
            filter.contains("display", &sought)
        });
    let order = query.order.of(match query.sort {
        TerminologyCodeSort::Display => "display",
        TerminologyCodeSort::Code => "code",
        TerminologyCodeSort::CreatedAt => "createdAt",
    });
    let page = caller
        .list::<TerminologyCode>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(TerminologyCodeAnswer::from)))
}

async fn load(
    caller: &mut Caller,
    Body(new): Body<NewTerminologyCode>,
) -> Result<Created<TerminologyCodeAnswer>, Problem> {
    let code = caller.insert::<TerminologyCode>(&new).await?;
    Ok(Created::at(path::terminology_code(code.id), code.into()))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<TerminologyCodeAnswer>, Problem> {
    Ok(Json(caller.read::<TerminologyCode>(id).await?.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<TerminologyCodeChange>,
) -> Result<Json<TerminologyCodeAnswer>, Problem> {
    let code = caller.hold::<TerminologyCode>(id).await?;
    Ok(Json(caller.update(code, &change).await?.into()))
}

/// What a code means, from the release that was loaded first when there are several.
async fn look_up(
    caller: &mut Caller,
    Query(query): Query<LookupQuery>,
) -> Result<Json<LookupAnswer>, Problem> {
    let LookupQuery { system, code } = &query;
    let filter = Filter::default().is("system", system).is("code", code);
    let found = caller.first::<TerminologyCode>(&filter, &[]).await?;
    let found = found.ok_or_else(|| {
        Problem::not_found(format!(
            "The code {code} from {system} is not loaded in this deployment."
        ))
    })?;
    Ok(Json(found.into()))
}
