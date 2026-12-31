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
//! - **Nothing that is not so.** A diagnosis that was ruled out, a vaccine that was not given, a bill
//!   nobody has sent: the portal's screens leave them out, because a patient would read them as
//!   something they have, had or owe. They are left out here by the same rules, and not counted.
//!
//! None of them names a patient to the API. It gives somebody on the portal the rows of their own
//! chart and no others, by the same code the screens go through, and a filter here would be a second
//! version of that rule.

use openrunic_clinical_safety::is_same_medicine;
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, de::DeserializeOwned};

use super::shared::{Card, Nullable, Owned, Page, Retrieval, Terms, cut};
use crate::{Context, Definition, Error, Request, Surface, Tier, Tool};

const RECORD: &str = "record.list";
const VISITS: &str = "visits.list";
const BILLS: &str = "bills.list";

const MOST_OF_A_RECORD: usize = 40;
const MOST_VISITS: usize = 20;
const MOST_BILLS: usize = 12;

/// Lists one part of the reader's health record. A medicine whose last day is over by `now` is not one that they take.
///
/// When this goes wrong the list is empty, which the reader can check on the screen beside it.
#[must_use]
pub fn record_list(now: fn() -> Instant) -> Tool {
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
    Tool::new(definition, move |asked, context| {
        record(asked, context, now())
    })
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
    verification_status: String,
    recorded_at: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Medicine {
    id: String,
    rxnorm_code: Nullable<String>,
    display: String,
    status: String,
    effective_start: Nullable<String>,
    effective_end: Nullable<Day>,
}

/// What the practice has prescribed, and the list of their medicines says nothing newer about.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Prescription {
    rxnorm_code: Nullable<String>,
    display: String,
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
    status: String,
    administered_at: String,
}

async fn record(
    asked: WhichPart,
    context: Context,
    now: Instant,
) -> Result<Retrieval<Owned<Card>>, Error> {
    let context = &context;
    match asked.part {
        Part::Conditions => {
            let is_so = |row: &Condition| {
                !matches!(
                    row.verification_status.as_str(),
                    "REFUTED" | "ENTERED_IN_ERROR"
                )
            };
            let path = "/bff/v0/problems";
            part(context, "conditions", path, is_so, condition).await
        }
        Part::Medicines => {
            let is_so = |row: &Medicine| {
                !matches!(
                    row.status.as_str(),
                    "INTENDED" | "NOT_TAKEN" | "ENTERED_IN_ERROR"
                )
            };
            let path = "/bff/v0/medications/statements";
            let prescribed = prescribed(context).await?;
            let medicine = |row| medicine(row, &prescribed, now);
            part(context, "medicines", path, is_so, medicine).await
        }
        Part::Allergies => {
            let path = "/bff/v0/allergies";
            part(context, "allergies", path, |_| true, allergy).await
        }
        Part::Vaccinations => {
            let is_so = |row: &Vaccination| row.status == "COMPLETED";
            let path = "/bff/v0/immunisations";
            part(context, "vaccinations", path, is_so, vaccination).await
        }
    }
}

/// What the practice has prescribed and the list of their medicines is older than. Nobody is shown these, so the check on
/// everything a tool gives back does not see whose they are.
async fn prescribed(context: &Context) -> Result<Vec<Prescription>, Error> {
    let query = vec![("besideTheList", true.to_string())];
    let request = Request::get("/bff/v0/medications/prescriptions", query);
    let page: Page<Owned<Prescription>> = context.read(RECORD, "a list", request).await?;
    let chart = context.principal().chart.map(|chart| chart.to_string());
    let rows = page.data.into_iter();
    rows.map(|one| match Some(&one.patient_id) == chart.as_ref() {
        true => Ok(one.row),
        false => Err(Error::OtherChart(RECORD)),
    })
    .collect()
}

/// Reads one part of the record and puts each row that is so on a card.
async fn part<Row: DeserializeOwned + JsonSchema>(
    context: &Context,
    name: &str,
    path: &str,
    is_so: fn(&Row) -> bool,
    card: impl Fn(Row) -> Card,
) -> Result<Retrieval<Owned<Card>>, Error> {
    let query = vec![("pageSize", MOST_OF_A_RECORD.to_string())];
    let page = context
        .read(RECORD, "a list", Request::get(path, query))
        .await?;
    Ok(shown(context, name, page, is_so, card))
}

/// The cards of a page, without what is not so. How many there are does not count those either: a
/// patient who is told that there is one more than they see would have to ask which.
fn shown<Row>(
    context: &Context,
    name: &str,
    page: Page<Owned<Row>>,
    is_so: impl Fn(&Row) -> bool,
    card: impl Fn(Row) -> Card,
) -> Retrieval<Owned<Card>> {
    let chart = context.principal().chart.map(|chart| chart.to_string());
    let found = page.data.len();
    // One of another chart stays in every case. The check on everything a tool gives back ends the
    // turn with it, and could not if it was left out here.
    let is_shown = |row: &Owned<Row>| is_so(&row.row) || chart.as_ref() != Some(&row.patient_id);
    let cards = page.data.into_iter().filter(is_shown);
    let cards: Vec<_> = cards.map(|row| row.map(&card)).collect();
    let left_out = found - cards.len();
    Retrieval::new(name, page.page.total.saturating_sub(left_out), cards)
}

fn condition(row: Condition) -> Card {
    // Without this a suspicion would be a diagnosis.
    let is_suspected = row.verification_status != "CONFIRMED";
    Card::new("Condition", row.id, "display", &row.display)
        .with("Status", in_plain_words(&row.clinical_status))
        .with_known(
            "Certainty",
            is_suspected.then_some("Suspected, not confirmed"),
        )
        .with("Written down on", day_of(&row.recorded_at))
}

/// A medicine, in the words that the screen has for it. One that is over on the list and was `prescribed` since is neither
/// over nor to be taken as far as anybody knows here.
fn medicine(row: Medicine, prescribed: &[Prescription], now: Instant) -> Card {
    let last = row.effective_end.0;
    // Nobody may have written down that a course is over.
    let status = match row.status.as_str() {
        "ACTIVE" | "UNKNOWN" if last.is_some_and(|last| last.is_over(now)) => "COMPLETED",
        status => status,
    };
    let is_this = |one: &Prescription| {
        let theirs = (one.rxnorm_code.0.as_deref(), one.display.as_str());
        is_same_medicine(theirs, (row.rxnorm_code.0.as_deref(), &row.display))
    };
    const NOBODY_KNOWS: &str = "Ask your practice whether to take it";
    let (status, last) = match status {
        // What is treated is the illness.
        "ACTIVE" => ("Being taken", last),
        _ if prescribed.iter().any(is_this) => (NOBODY_KNOWS, None),
        "UNKNOWN" => (NOBODY_KNOWS, last),
        // It would read as if they were to take it until then.
        "COMPLETED" | "STOPPED" => (
            in_plain_words(status),
            last.filter(|last| *last <= now.day()),
        ),
        _ => (in_plain_words(status), last),
    };
    Card::new("Medicine", row.id, "display", &row.display)
        .with("Status", status)
        .with_known("Started on", row.effective_start.0.as_deref().map(day_of))
        .with_known("Last day", last.map(|last| last.to_string()))
}

fn allergy(row: Allergy) -> Card {
    // Nobody treats an allergy that is on record. It is one to look out for, or it is not any more.
    let status = match row.clinical_status.as_str() {
        "ACTIVE" => "Current",
        "INACTIVE" | "RESOLVED" => "No longer current",
        other => in_plain_words(other),
    };
    Card::new(
        "Allergy",
        row.id,
        "substanceDisplay",
        &row.substance_display,
    )
    .with("Status", status)
    .with("Written down on", day_of(&row.recorded_at))
}

fn vaccination(row: Vaccination) -> Card {
    Card::new("Vaccination", row.id, "display", &row.display)
        .with("Given on", day_of(&row.administered_at))
}

/// Lists the reader's appointments, those to come or those that were, as `now` divides them.
///
/// The model says which of the two and never from when. A date it worked out would be right most of
/// the time, and a list that is off by a day looks right. An appointment is to come until its time is
/// over, as on the portal's own screen: somebody who is a little late asks for it as well. One that was
/// cancelled is not to come. Booking and changing stay on the portal's own screens.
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
    end: Instant,
    duration_minutes: u32,
}

impl Appointment {
    /// Whether it is over, or will not take place.
    fn is_over(&self, now: Instant) -> bool {
        let is_done = matches!(
            self.status.as_str(),
            "CANCELLED" | "CHECKED_OUT" | "FULFILLED" | "NOSHOW"
        );
        is_done || self.end <= now
    }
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
    let (name, wants_past) = match asked.when {
        When::Upcoming => ("upcoming", false),
        When::Past => ("past", true),
    };
    let found = if wants_past {
        // The screen has what was cancelled among those that were, whenever it would have been.
        let cancelled = vec![
            ("status", "CANCELLED".to_owned()),
            ("from", now.to_string()),
        ];
        let (mut found, before) = tokio::try_join!(
            these(&context, "desc", cancelled),
            these(&context, "desc", vec![("to", now.to_string())]),
        )?;
        let room = MOST_VISITS.saturating_sub(found.data.len());
        found.data.extend(before.data.into_iter().take(room));
        found.page.total += before.page.total;
        found
    } else {
        these(&context, "asc", vec![("endsAfter", now.to_string())]).await?
    };
    let is_so =
        |row: &Appointment| row.status != "ENTERED_IN_ERROR" && row.is_over(now) == wants_past;
    Ok(shown(&context, name, found, is_so, visit))
}

/// The reader's appointments that these terms are true of, by when they begin.
async fn these(
    context: &Context,
    order: &str,
    terms: Terms,
) -> Result<Page<Owned<Appointment>>, Error> {
    let mut query = vec![
        ("pageSize", MOST_VISITS.to_string()),
        ("sort", "start".to_owned()),
        ("order", order.to_owned()),
    ];
    query.extend(terms);
    let request = Request::get("/bff/v0/appointments", query);
    let found: Page<Appointment> = context.read(VISITS, "a list", request).await?;
    Ok(Page {
        data: found.data.into_iter().filter_map(of_somebody).collect(),
        page: found.page,
        left_out: found.left_out,
    })
}

/// An appointment, unless it is a time held for nobody yet. That one has no chart to check and so is
/// not shown.
fn of_somebody(mut row: Appointment) -> Option<Owned<Appointment>> {
    let patient_id = row.patient_id.0.take()?;
    Some(Owned { patient_id, row })
}

fn visit(row: Appointment) -> Card {
    Card::new("Appointment", row.id, "start", &row.kind.display)
        // As it is stored. What time that is on a clock depends on where the reader is, which this
        // program does not know, and a wrong time is a missed appointment. The screen the row leads
        // to knows.
        .with("Starts", row.start)
        .with("How long", format!("{} minutes", row.duration_minutes))
        .with("Status", in_plain_words(&row.status))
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
            // when the first page has nothing on it. A bill that was paid stays sent.
            query.push(("status", "SENT".to_owned()));
            query.push(("isOwed", true.to_string()));
            "unpaid"
        }
        Which::All => "all",
    };
    let request = Request::get("/bff/v0/statements", query);
    let page = context.read(BILLS, "a list", request).await?;
    let was_sent = |row: &Statement| matches!(row.status.as_str(), "SENT" | "PAID");
    Ok(shown(&context, name, page, was_sent, bill))
}

fn bill(row: Statement) -> Card {
    let label = format!("Bill dated {}", day_of(&row.generated_at));
    // As on the page of the portal: what is on a bill that was paid is what it came to once, and what is
    // less than nothing is the reader's.
    let (line, cents) = match row.balance_cents {
        credit @ ..0 => ("Credit", credit),
        _ if row.status == "PAID" => ("Still to pay", 0),
        owed => ("Still to pay", owed),
    };
    let status = if row.balance_cents == 0 {
        "PAID"
    } else {
        &row.status
    };
    Card::new("Bill", row.id, "balanceCents", &label)
        .with(line, amount(cents, &row.currency))
        .with("Status", in_plain_words(status))
        .with_known("Paid on", row.paid_at.0.as_deref().map(day_of))
}

/// An amount with the code of its currency and no symbol, which somebody could repeat without the
/// code. It has no sign, because the line it is on says whose it is.
fn amount(cents: i64, currency: &str) -> String {
    let cents = cents.unsigned_abs();
    format!("{}.{:02} {currency}", cents / 100, cents % 100)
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
        "ON_HOLD" => "Paused",
        "PROPOSED" | "PENDING" => "Being arranged",
        "BOOKED" => "Booked",
        "ARRIVED" => "You arrived",
        "CHECKED_IN" => "You checked in",
        "ROOMED" => "You were called through",
        "IN_PROGRESS" => "Happening now",
        "COMPLETED" | "CHECKED_OUT" | "FULFILLED" => "Finished",
        "CANCELLED" => "Cancelled",
        "NOSHOW" => "Missed",
        "SENT" => "Sent to you",
        "PAID" => "Paid",
        _ => "Recorded",
    }
}
