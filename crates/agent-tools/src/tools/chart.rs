//! `chart.search`: from a question in plain words to the records that answer it.
//!
//! It gives back records and never a statement about them. The model turns the question into a
//! query, and what comes back is what is stored. When it goes wrong it finds nothing, and that
//! shows, which no other tool for the practice can say of itself.
//!
//! Visits and appointments are those of the chart that is open. Without one they are those of many
//! patients, and every card says whose it is.

use std::collections::BTreeSet;

use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};
use uuid::Uuid;

use super::{
    providers::{Provider, providers},
    shared::{Card, Moment, Nullable, Page, Retrieval, Terms, given, of_many, written},
};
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
        // As much of the name as somebody has said.
        #[schemars(length(min = 1, max = 128))]
        provider: Option<String>,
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

/// Something that happened or will happen, and to whom. A time can be held for nobody yet.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Happening<Row> {
    patient_id: Nullable<String>,
    #[serde(flatten)]
    row: Row,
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
            let query_ran = format!("patient{}", written(&terms));
            let page: Page<Patient> = ask(&context, PATIENTS, terms).await?;
            let cards = page.data.into_iter().map(|row| patient(row, &context));
            let found = Retrieval::new(query_ran, page.page.total, cards.collect());
            Ok(found.without(page.left_out))
        }
        Query::Appointment {
            from,
            to,
            status,
            provider,
        } => {
            let mut with = None;
            if let Some(name) = &provider {
                let named = providers(ID, name, |_| true, &context).await?;
                let [provider] = named.as_slice() else {
                    // Nothing says which of them is meant, so these people are the answer.
                    let cards: Vec<_> = named.iter().map(Provider::card).collect();
                    let query_ran = format!("provider={name}");
                    return Ok(Retrieval::new(query_ran, cards.len(), cards));
                };
                with = Some(provider.id);
            }
            // Whoever asks from a moment on wants to know what comes next, and everybody else what was last.
            let order = if from.is_some() { "asc" } else { "desc" };
            let terms = given([
                ("from", from.map(|from| from.to_string())),
                ("to", to.map(|to| to.to_string())),
                ("status", status),
                ("provider", provider),
                ("order", Some(order.to_owned())),
            ]);
            let path = "/bff/v0/appointments";
            find(&context, "appointment", path, terms, with, appointment).await
        }
        Query::Encounter { from, to } => {
            let terms = given([
                ("from", from.map(|from| from.to_string())),
                ("to", to.map(|to| to.to_string())),
                ("order", Some("desc".to_owned())),
            ]);
            let path = "/bff/v0/encounters";
            find(&context, "encounter", path, terms, None, encounter).await
        }
    }
}

const PATIENTS: &str = "/bff/v0/patients";

/// Asks the API for a list.
async fn ask<Row: DeserializeOwned + JsonSchema>(
    context: &Context,
    path: &str,
    terms: Terms,
) -> Result<Page<Row>, Error> {
    let mut query = of_many(MOST_ROWS);
    query.extend(terms.into_iter().map(|(name, value)| match name {
        // Two things the API calls by another name than the person who reads the query back.
        "text" => ("q", value),
        "status" => (name, value.to_uppercase()),
        _ => (name, value),
    }));
    let list = Request::get(path, query);
    context.read(ID, "a list", list).await
}

/// Asks for what happens to patients and puts each on a card. Beside an open chart that is what happens to this one, and
/// nobody has to be told whose it is.
async fn find<Row: DeserializeOwned + JsonSchema>(
    context: &Context,
    kind: &str,
    path: &str,
    mut terms: Terms,
    provider: Option<Uuid>,
    card: fn(Row) -> Card,
) -> Result<Retrieval<Card>, Error> {
    let chart = context.principal().chart;
    let of = if chart.is_some() {
        " of the open chart"
    } else {
        ""
    };
    let query_ran = format!("{kind}{of}{}", written(&terms));
    // The API goes by numbers.
    terms.retain(|(name, _)| *name != "provider");
    terms.extend(provider.map(|provider| ("providerId", provider.to_string())));
    terms.extend(chart.map(|chart| ("patientId", chart.to_string())));
    let page: Page<Happening<Row>> = ask(context, path, terms).await?;
    let people = match chart {
        Some(_) => Vec::new(),
        None => people(context, &page.data).await?,
    };
    let cards = page.data.into_iter().map(|Happening { patient_id, row }| {
        let card = card(row);
        match patient_id.0 {
            Some(id) if chart.is_none() => {
                let theirs = people.iter().find(|person| person.id == id);
                let name = theirs.map(|person| called(person, context));
                card.of(name.as_deref().unwrap_or("somebody at another site"))
            }
            _ => card,
        }
    });
    Ok(Retrieval::new(query_ran, page.page.total, cards.collect()).without(page.left_out))
}

/// Everybody whom these are about. The API leaves out who is registered at another site and has nothing to do with whoever
/// asks.
async fn people<Row>(context: &Context, rows: &[Happening<Row>]) -> Result<Vec<Patient>, Error> {
    let ids: BTreeSet<_> = rows
        .iter()
        .filter_map(|row| row.patient_id.0.as_deref())
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = ids.into_iter().collect::<Vec<_>>().join(",");
    let page: Page<Patient> = ask(context, PATIENTS, vec![("ids", ids)]).await?;
    Ok(page.data)
}

/// Whether this person works claims and not charts. Then a patient is a number and a date of birth,
/// because a name is not needed to work a claim. That their role could read it on another screen is
/// no reason to show it here.
fn works_claims_only(principal: &Principal) -> bool {
    let is = |role: &str| principal.roles.iter().any(|held| held == role);
    is("biller") && !is("clinician")
}

/// What a patient goes by for whoever asks.
fn called(row: &Patient, context: &Context) -> String {
    if works_claims_only(context.principal()) {
        row.mrn.clone()
    } else {
        format!("{}, {}", row.name.family, row.name.given)
    }
}

fn patient(row: Patient, context: &Context) -> Card {
    let named = !works_claims_only(context.principal());
    let label = called(&row, context);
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
