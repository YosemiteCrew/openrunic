//! `audit.query`: the entries of the audit trail that match, and the query that found them.
//!
//! It can say that a query matched so many entries. It has nowhere to say that nobody looked at
//! anything they should not have, because that is for the person investigating to conclude. And
//! there is no tool that adds to the trail, takes something out of it or links it up again.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Number;
use uuid::Uuid;

use super::shared::{Moment, Page, given, written};
use crate::{Context, Definition, Error, Request, Surface, Tier, Tool};

const ID: &str = "audit.query";

const MOST_ROWS: usize = 100;

/// Runs a query over the audit trail.
///
/// Whoever holds no `audit.query` permission does not see that this exists, whatever their role.
#[must_use]
pub fn audit_query() -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["audit.query"],
        summary: "Runs an audit query and returns the rows it matched, with the query that ran.",
        activity: "Running an audit query",
        most_rows: MOST_ROWS,
        open_chart_only: false,
    };
    Tool::new(definition, query)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Query {
    actor_id: Option<Uuid>,
    #[schemars(length(min = 1, max = 64))]
    action: Option<String>,
    #[schemars(length(min = 1, max = 64))]
    target_type: Option<String>,
    #[schemars(extend("enum" = ["success", "failure"]))]
    outcome: Option<String>,
    from: Option<Moment>,
    to: Option<Moment>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entries {
    /// What was asked, word for word, so that the question can be checked as well as the answer.
    #[schemars(length(max = 512))]
    query_ran: String,
    row_count: usize,
    rows: Vec<Entry>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    seq: Sequence,
    occurred_at: String,
    actor_id: String,
    actor_type: String,
    action: String,
    target_type: String,
    #[schemars(extend("x-null" = true))]
    target_id: Option<String>,
    outcome: String,
}

/// The place of an entry in the trail. It outgrows a number in time, so it can also be text.
#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(untagged)]
enum Sequence {
    Text(String),
    Number(Number),
}

async fn query(asked: Query, context: Context) -> Result<Entries, Error> {
    let terms = given([
        ("actorId", asked.actor_id.map(|id| id.to_string())),
        ("action", asked.action),
        ("targetType", asked.target_type),
        ("outcome", asked.outcome),
        ("from", asked.from.map(|from| from.to_string())),
        ("to", asked.to.map(|to| to.to_string())),
    ]);
    let query_ran = written(&terms).trim_start().to_owned();
    let mut query = vec![("pageSize", MOST_ROWS.to_string())];
    query.extend(terms);
    let request = Request::get("/bff/v0/audit-events", query);
    let page: Page<Entry> = context.read(ID, "a list", request).await?;
    Ok(Entries {
        query_ran,
        row_count: page.page.total,
        rows: page.data,
    })
}
