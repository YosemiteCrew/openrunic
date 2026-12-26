//! `record.list`, `visits.list` and `bills.list`: what a patient can ask about their own chart.
//!
//! ADR-0006 decides what is on this short list and what is not. Nobody sits beside the reader to put
//! an answer in context, so each of these gives back what is stored and says nothing about it:
//!
//! - **No grading.** How severe a condition or how critical an allergy is stays off, because a list
//!   somebody chose with grades on it is a small step from a list in the order of how bad things
//!   are, which ADR-0004 forbids. The portal's own screen shows the grade beside the practice's
//!   words for it, and every row here leads there.
//! - **No clinician's words.** The dose line of a medicine and the reaction to an allergy are not
//!   here either. Once a model has said such a line in other words the reader cannot tell who wrote
//!   it, and as anybody at the practice or in an imported document may have, it could also hold an
//!   instruction. The rows below do not even read those fields.
//! - **No results.** What a measured value means is for a person to say.
//!
//! None of them names a patient to the API. It gives somebody on the portal the rows of their own
//! chart and no others, by the same code the screens go through, and a filter here would be a second
//! version of that rule.

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};

use super::shared::{Card, Nullable, Owned, Page, Retrieval, cut};
use crate::{Context, Definition, Error, Request, Surface, Tier, Tool};

const RECORD: &str = "record.list";
const VISITS: &str = "visits.list";
const BILLS: &str = "bills.list";

const MOST_OF_A_RECORD: usize = 40;
const MOST_VISITS: usize = 20;
const MOST_BILLS: usize = 12;

/// Lists one part of the reader's health record.
///
/// When this goes wrong the list is empty, which the reader can check on the screen beside it.
#[must_use]
pub fn record_list() -> Tool {
    let definition = Definition {
        id: RECORD,
        tier: Tier::Read,
        surface: Surface::Patient,
        scopes: &["encounter.read"],
        summary: "Lists one part of your own health record: conditions, medicines, allergies or vaccinations.",
        activity: "Reading your health record",
        most_rows: MOST_OF_A_RECORD,
        open_chart_only: true,
    };
    Tool::new(definition, record)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WhichPart {
    part: Part,
}

// In the words a patient has for them, because the model sees these and so does the patient.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Part {
    Conditions,
    Medicines,
    Allergies,
    Vaccinations,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Condition {
    id: String,
    display: String,
    clinical_status: String,
    recorded_at: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Medicine {
    id: String,
    display: String,
    status: String,
    effective_start: Nullable<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Allergy {
    id: String,
    substance_display: String,
    clinical_status: String,
    recorded_at: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Vaccination {
    id: String,
    display: String,
    administered_at: String,
}

async fn record(asked: WhichPart, context: Context) -> Result<Retrieval<Owned<Card>>, Error> {
    let context = &context;
    match asked.part {
        Part::Conditions => part(context, "conditions", "/bff/v0/problems", condition).await,
        Part::Medicines => {
            part(
                context,
                "medicines",
                "/bff/v0/medications/statements",
                medicine,
            )
            .await
        }
        Part::Allergies => part(context, "allergies", "/bff/v0/allergies", allergy).await,
        Part::Vaccinations => {
            part(
                context,
                "vaccinations",
                "/bff/v0/immunisations",
                vaccination,
            )
            .await
        }
    }
}

/// Reads one part of the record and puts each row on a card.
async fn part<Row: DeserializeOwned + JsonSchema>(
    context: &Context,
    name: &str,
    path: &str,
    card: fn(Row) -> Card,
) -> Result<Retrieval<Owned<Card>>, Error> {
    let query = vec![("pageSize", MOST_OF_A_RECORD.to_string())];
    let page: Page<Owned<Row>> = context
        .read(RECORD, "a list", Request::get(path, query))
        .await?;
    let cards = page.data.into_iter().map(|row| row.map(card)).collect();
    Ok(Retrieval::new(name, page.page.total, cards))
}

fn condition(row: Condition) -> Card {
    Card::new("Condition", row.id, "display", &row.display)
        .with("Status", in_plain_words(&row.clinical_status))
        .with("Written down on", day_of(&row.recorded_at))
}

fn medicine(row: Medicine) -> Card {
    Card::new("Medicine", row.id, "display", &row.display)
        .with("Status", in_plain_words(&row.status))
        .with_known("Started on", row.effective_start.0.as_deref().map(day_of))
}

fn allergy(row: Allergy) -> Card {
    Card::new(
        "Allergy",
        row.id,
        "substanceDisplay",
        &row.substance_display,
    )
    .with("Status", in_plain_words(&row.clinical_status))
    .with("Written down on", day_of(&row.recorded_at))
}

fn vaccination(row: Vaccination) -> Card {
    Card::new("Vaccination", row.id, "display", &row.display)
        .with("Given on", day_of(&row.administered_at))
}

/// Lists the reader's appointments, those to come or those that were, as `now` divides them.
///
/// The model says which of the two and never from when. A date it worked out would be right most of
/// the time, and a list that is off by a day looks right. Booking and changing stay on the portal's
/// own screens.
#[must_use]
pub fn visits_list(now: fn() -> Instant) -> Tool {
    let definition = Definition {
        id: VISITS,
        tier: Tier::Read,
        surface: Surface::Patient,
        scopes: &["appointment.read"],
        summary: "Lists your own appointments, either the ones coming up or the ones already past.",
        activity: "Reading your appointments",
        most_rows: MOST_VISITS,
        open_chart_only: true,
    };
    Tool::new(definition, move |asked, context| {
        visits(asked, context, now())
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WhichVisits {
    when: When,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum When {
    Upcoming,
    Past,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Appointment {
    id: String,
    patient_id: Nullable<String>,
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

async fn visits(
    asked: WhichVisits,
    context: Context,
    now: Instant,
) -> Result<Retrieval<Owned<Card>>, Error> {
    let (name, order, from_or_to) = match asked.when {
        When::Upcoming => ("upcoming", "asc", "from"),
        When::Past => ("past", "desc", "to"),
    };
    let query = vec![
        ("pageSize", MOST_VISITS.to_string()),
        ("sort", "start".to_owned()),
        ("order", order.to_owned()),
        (from_or_to, now.to_string()),
    ];
    let request = Request::get("/bff/v0/appointments", query);
    let page: Page<Appointment> = context.read(VISITS, "a list", request).await?;
    let visits = page.data.into_iter().filter_map(visit).collect();
    Ok(Retrieval::new(name, page.page.total, visits))
}

/// An appointment, unless it is a time held for nobody yet. That one has no chart to check and so is
/// not shown.
fn visit(row: Appointment) -> Option<Owned<Card>> {
    Some(Owned {
        patient_id: row.patient_id.0?,
        row: Card::new("Appointment", row.id, "start", &row.kind.display)
            // As it is stored. What time that is on a clock depends on where the reader is, which
            // this program does not know, and a wrong time is a missed appointment. The screen the
            // row leads to knows.
            .with("Starts", row.start)
            .with("How long", format!("{} minutes", row.duration_minutes))
            .with("Status", in_plain_words(&row.status)),
    })
}

/// Lists the reader's bills and what is left to pay on each.
///
/// Paying stays on the portal's own screen, where the amount and the currency are shown by code no
/// model has touched.
#[must_use]
pub fn bills_list() -> Tool {
    let definition = Definition {
        id: BILLS,
        tier: Tier::Read,
        surface: Surface::Patient,
        scopes: &["payment.read"],
        summary: "Lists your own bills and what is still to pay on each one.",
        activity: "Reading your bills",
        most_rows: MOST_BILLS,
        open_chart_only: true,
    };
    Tool::new(definition, bills)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WhichBills {
    which: Which,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Which {
    Unpaid,
    All,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Statement {
    id: String,
    status: String,
    balance_cents: i64,
    #[schemars(length(equal = 3))]
    currency: String,
    generated_at: String,
    paid_at: Nullable<String>,
}

async fn bills(asked: WhichBills, context: Context) -> Result<Retrieval<Owned<Card>>, Error> {
    let mut query = vec![
        ("pageSize", MOST_BILLS.to_string()),
        ("sort", "generatedAt".to_owned()),
        ("order", "desc".to_owned()),
    ];
    let name = match asked.which {
        Which::Unpaid => {
            // The API leaves out the others. Doing that here would say that there is nothing to pay
            // when the first page has nothing on it.
            query.push(("status", "SENT".to_owned()));
            "unpaid"
        }
        Which::All => "all",
    };
    let request = Request::get("/bff/v0/statements", query);
    let page: Page<Owned<Statement>> = context.read(BILLS, "a list", request).await?;
    let bills = page.data.into_iter().map(|row| row.map(bill)).collect();
    Ok(Retrieval::new(name, page.page.total, bills))
}

fn bill(row: Statement) -> Card {
    let label = format!("Bill dated {}", day_of(&row.generated_at));
    Card::new("Bill", row.id, "balanceCents", &label)
        .with("Still to pay", amount(row.balance_cents, &row.currency))
        .with("Status", in_plain_words(&row.status))
        .with_known("Paid on", row.paid_at.0.as_deref().map(day_of))
}

/// An amount with the code of its currency and no symbol, which somebody could repeat without the
/// code.
fn amount(cents: i64, currency: &str) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{}.{:02} {currency}", cents / 100, cents % 100)
}

/// The day of a stored moment. The time of day would be when somebody saved a row, and a reader
/// could take it to mean something.
fn day_of(moment: &str) -> String {
    cut(moment, 10)
}

/// What a stored status is called on the portal.
///
/// ADR-0004 wants a list somebody went through for this, and not a model that translates. A status
/// that is not on the list is `Recorded`, which says that the row is there and makes nothing up.
fn in_plain_words(status: &str) -> &'static str {
    match status.to_uppercase().as_str() {
        "ACTIVE" | "RECURRENCE" | "RELAPSE" => "Being treated",
        "INACTIVE" | "REMISSION" => "Not being treated now",
        "RESOLVED" => "Resolved",
        "STOPPED" => "Stopped",
        "INTENDED" => "Planned",
        "NOT_TAKEN" => "Not taken",
        "ON_HOLD" => "Paused",
        "ENTERED_IN_ERROR" => "Recorded by mistake",
        "PROPOSED" | "PENDING" => "Being arranged",
        "BOOKED" => "Booked",
        "ARRIVED" => "You arrived",
        "CHECKED_IN" => "You checked in",
        "ROOMED" => "You were called through",
        "IN_PROGRESS" => "Happening now",
        "COMPLETED" | "CHECKED_OUT" | "FULFILLED" => "Finished",
        "CANCELLED" | "VOID" => "Cancelled",
        "NOSHOW" => "Missed",
        "DRAFT" | "GENERATED" => "Not sent to you yet",
        "SENT" => "Sent to you",
        "PAID" => "Paid",
        _ => "Recorded",
    }
}
