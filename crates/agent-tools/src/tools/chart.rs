//! `chart.search`: from a question in plain words to the records that answer it.
//!
//! It gives back records and never a statement about them. The model turns the question into a
//! query, and what comes back is what is stored. When it goes wrong it finds nothing, and that
//! shows, which no other tool for the practice can say of itself.

use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};

use super::shared::{Card, Moment, Page, Retrieval, Terms, given, written};
use crate::{Context, Definition, Error, Principal, Request, Surface, Tier, Tool};

const ID: &str = "chart.search";

/// What somebody needs to find a record. It is not a first page.
const MOST_ROWS: usize = 25;

/// Finds patients, appointments and encounters.
#[must_use]
pub fn chart_search() -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["patient.read"],
        summary: "Finds records in the chart from a plain-language description and returns the records.",
        activity: "Searching the chart",
        most_rows: MOST_ROWS,
        open_chart_only: false,
    };
    Tool::new(definition, search)
}

// There is no practice in here and no patient identifier. The practice comes from the session and
// the chart from the screen, and a model that could name either could reach any.
#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "resource",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Query {
    Patient {
        // Part of a name or of a medical record number, as the search on the screen takes it.
        #[schemars(length(min = 1, max = 120))]
        text: Option<String>,
        #[schemars(length(min = 1, max = 80))]
        family: Option<String>,
        #[schemars(length(min = 1, max = 80))]
        given: Option<String>,
        birth_date: Option<Day>,
        active: Option<bool>,
    },
    Appointment {
        from: Option<Moment>,
        to: Option<Moment>,
        #[schemars(extend("enum" = ["proposed", "booked", "arrived", "fulfilled", "cancelled", "noshow"]))]
        status: Option<String>,
        provider_id: Option<uuid::Uuid>,
    },
    Encounter {
        from: Option<Moment>,
        to: Option<Moment>,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Patient {
    id: String,
    mrn: String,
    name: Name,
    birth_date: String,
    active: bool,
}

#[derive(Deserialize, JsonSchema)]
struct Name {
    given: String,
    family: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Appointment {
    id: String,
    #[serde(rename = "type")]
    kind: Kind,
    status: String,
    start: String,
    duration_minutes: u32,
}

#[derive(Deserialize, JsonSchema)]
struct Kind {
    display: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Encounter {
    id: String,
    status: Option<String>,
    class: Option<String>,
    started_at: Option<String>,
}

async fn search(query: Query, context: Context) -> Result<Retrieval<Card>, Error> {
    match query {
        Query::Patient {
            text,
            family,
            given: first,
            birth_date,
            active,
        } => {
            let terms = given([
                ("text", text),
                ("family", family),
                ("given", first),
                ("birthDate", birth_date.map(|date| date.to_string())),
                ("active", active.map(|active| active.to_string())),
            ]);
            let named = !works_claims_only(context.principal());
            let card = move |row| patient(row, named);
            find(&context, "patient", "/bff/v0/patients", terms, card).await
        }
        Query::Appointment {
            from,
            to,
            status,
            provider_id,
        } => {
            let terms = given([
                ("from", from.map(|from| from.to_string())),
                ("to", to.map(|to| to.to_string())),
                ("status", status),
                ("providerId", provider_id.map(|id| id.to_string())),
            ]);
            find(
                &context,
                "appointment",
                "/bff/v0/appointments",
                terms,
                appointment,
            )
            .await
        }
        Query::Encounter { from, to } => {
            let terms = given([
                ("from", from.map(|from| from.to_string())),
                ("to", to.map(|to| to.to_string())),
            ]);
            find(
                &context,
                "encounter",
                "/bff/v0/encounters",
                terms,
                encounter,
            )
            .await
        }
    }
}

/// Asks for records of one kind and puts each on a card.
async fn find<Row: DeserializeOwned + JsonSchema>(
    context: &Context,
    kind: &str,
    path: &str,
    terms: Terms,
    card: impl Fn(Row) -> Card + Send,
) -> Result<Retrieval<Card>, Error> {
    let query_ran = format!("{kind}{}", written(&terms));
    let mut query = vec![("pageSize", MOST_ROWS.to_string())];
    query.extend(terms.into_iter().map(|(name, value)| match name {
        // Two things the API calls by another name than the person who reads the query back.
        "text" => ("q", value),
        "status" => (name, value.to_uppercase()),
        _ => (name, value),
    }));
    let page: Page<Row> = context
        .read(ID, "a list", Request::get(path, query))
        .await?;
    let cards = page.data.into_iter().map(card).collect();
    Ok(Retrieval::new(query_ran, page.page.total, cards))
}

/// Whether this person works claims and not charts. Then a patient is a number and a date of birth,
/// because a name is not needed to work a claim. That their role could read it on another screen is
/// no reason to show it here.
fn works_claims_only(principal: &Principal) -> bool {
    let is = |role: &str| principal.roles.iter().any(|held| held == role);
    is("biller") && !is("clinician")
}

fn patient(row: Patient, named: bool) -> Card {
    let label = if named {
        format!("{}, {}", row.name.family, row.name.given)
    } else {
        row.mrn.clone()
    };
    Card::new("Patient", row.id, "mrn", &label)
        .with("Medical record number", row.mrn)
        .with("Date of birth", row.birth_date)
        .with_known("Active", named.then_some(row.active))
}

fn appointment(row: Appointment) -> Card {
    let label = format!("{} - {}", row.kind.display, row.start);
    Card::new("Appointment", row.id, "start", &label)
        .with("Status", row.status)
        .with("Starts", row.start)
        .with("Minutes", row.duration_minutes)
}

fn encounter(row: Encounter) -> Card {
    let or_unknown = |known: Option<String>| known.unwrap_or_else(|| "unknown".to_owned());
    let label = row.class.as_deref().unwrap_or("Encounter");
    Card::new("Encounter", row.id, "startedAt", label)
        .with("Status", or_unknown(row.status))
        .with("Started", or_unknown(row.started_at))
}
