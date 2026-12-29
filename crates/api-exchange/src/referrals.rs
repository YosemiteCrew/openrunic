//! Referrals, and the loop that each of them has to close.
//!
//! What goes wrong with a referral is not that nobody sends it. It is that nobody finds out what came of
//! it: whether the patient was seen, whether the other practice declined, whether a report came back that
//! nobody has read. So every step has an address of its own, and each records the one fact it is about. With
//! a state that could simply be set, a referral could be completed without anybody ever having written down
//! that the patient was seen.

use openrunic_api_core::{
    About, Body, Caller, Created, Direction, Flag, Handler, Held, Id, Json, Method, Paging,
    Permission, Problem, Query, Resource, Route, needs,
    referral::{OPEN, awaiting},
};
use openrunic_database::{
    Filter, Order,
    tables::{
        orders::{
            Referral, ReferralPriority,
            ReferralStatus::{
                self, Accepted, Cancelled, Completed, Declined, Draft, EnteredInError,
            },
            ReferralStatus::{Scheduled, Seen, Sent},
        },
        registration::{Document, DocumentStatus},
    },
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{name, path};

/// Which referrals to list.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferralQuery {
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// By this clinician.
    pub referred_by_id: Option<Uuid>,
    /// In this state.
    pub status: Option<ReferralStatus>,
    /// As urgent as this.
    pub priority: Option<ReferralPriority>,
    /// To this specialty.
    #[schemars(length(min = 1, max = 64))]
    pub specialty_code: Option<String>,
    /// Only those that were sent and are not finished yet.
    pub open_only: Option<Flag>,
    /// The number of the page. The first is 1.
    #[serde(default = "first")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub page: u64,
    /// How many rows one page has at most.
    #[serde(default = "usual")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = 200))]
    pub page_size: u32,
    /// Whether referrals in closed charts are left out and counted in `leftOut`. Without it one of them keeps the whole
    /// list back, with a 404.
    pub leave_out_closed: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ReferralSort,
    /// Which way. The latest and the most urgent come first unless something else is said.
    #[serde(default = "falling")]
    pub order: Direction,
}

const fn first() -> u64 {
    1
}

const fn usual() -> u32 {
    25
}

const fn falling() -> Direction {
    Direction::Desc
}

impl Default for ReferralQuery {
    fn default() -> Self {
        Self {
            patient_id: None,
            encounter_id: None,
            referred_by_id: None,
            status: None,
            priority: None,
            specialty_code: None,
            open_only: None,
            page: first(),
            page_size: usual(),
            leave_out_closed: None,
            sort: ReferralSort::default(),
            order: falling(),
        }
    }
}

/// What a list of referrals can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReferralSort {
    /// By when they were written.
    #[default]
    CreatedAt,
    /// By when they were sent. Those that were not come before all others, or after them.
    SentAt,
    /// By how urgent they are.
    Priority,
}

/// A referral to write. It is a draft until it is sent, because sending is what starts the clock.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReferral {
    /// Who it is for.
    pub patient_id: Uuid,
    /// The visit it comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// The clinician who refers the patient, and who sees to it until a report is back. Often somebody
    /// else writes it down for them.
    pub referred_by_id: Uuid,
    /// How urgent it is. It is routine unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<ReferralPriority>,
    /// The code of the specialty.
    #[schemars(length(min = 1, max = 64))]
    pub specialty_code: String,
    /// The specialty in words.
    #[schemars(length(min = 1, max = 512))]
    pub specialty_display: String,
    /// The practice it goes to. It is hardly ever one that this practice has a record of.
    #[schemars(length(min = 1, max = 200))]
    pub receiving_practice: String,
    /// The National Provider Identifier of that practice.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = r"^\d{10}$"))]
    pub receiving_npi: Option<String>,
    /// Its telephone number.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub receiving_phone: Option<String>,
    /// The diagnoses it is about, as codes.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 12), inner(length(min = 1, max = 64)))]
    pub reason_codes: Option<Vec<String>>,
    /// What it is about, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 2000))]
    pub reason_text: Option<String>,
    /// What else the other practice has to know.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 2000))]
    pub note: Option<String>,
    /// The number under which the insurer has agreed to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub authorisation_number: Option<String>,
}

impl Rules for NewReferral {}

/// What to change about a referral at the moment it is sent. All of it can be left out.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sending {
    /// The practice it goes to, when that is another one than it was written for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub receiving_practice: Option<String>,
    /// The number under which the insurer has agreed to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub authorisation_number: Option<String>,
}

impl Rules for Sending {}

/// Why the other practice does not take a referral.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Refusal {
    /// In words. Somebody has to send it elsewhere, and they need to know whether it was the wrong
    /// specialty, a practice that takes nobody new, or the insurance.
    #[schemars(length(min = 1, max = 500))]
    pub reason: String,
}

impl Rules for Refusal {}

/// The appointment that the other practice gave.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Booking {
    /// When it is.
    pub scheduled_for: Instant,
}

impl Rules for Booking {}

/// That the patient was seen.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attendance {
    /// When that was. It is asked for and not taken from the clock, because it is mostly the report that
    /// this practice learns it from.
    pub seen_at: Instant,
}

impl Rules for Attendance {}

/// The report that came back.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// When it arrived.
    pub report_received_at: Instant,
    /// The report itself, when it is filed in the chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_document_id: Option<Uuid>,
}

impl Rules for Report {}

/// A referral.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferralAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is for.
    pub patient_id: Uuid,
    /// The visit it comes from.
    pub encounter_id: Option<Uuid>,
    /// The clinician who refers the patient.
    pub referred_by_id: Uuid,
    /// How far it has got.
    pub status: ReferralStatus,
    /// How urgent it is.
    pub priority: ReferralPriority,
    /// The code of the specialty.
    pub specialty_code: String,
    /// The specialty in words.
    pub specialty_display: String,
    /// The practice it goes to.
    pub receiving_practice: String,
    /// The National Provider Identifier of that practice.
    pub receiving_npi: Option<String>,
    /// Its telephone number.
    pub receiving_phone: Option<String>,
    /// The diagnoses it is about, as codes.
    pub reason_codes: Vec<String>,
    /// What it is about, in words.
    pub reason_text: Option<String>,
    /// What else the other practice has to know.
    pub note: Option<String>,
    /// The number under which the insurer has agreed to it.
    pub authorisation_number: Option<String>,
    /// When it was sent.
    pub sent_at: Option<Instant>,
    /// When the other practice will see the patient.
    pub scheduled_for: Option<Instant>,
    /// When the patient was seen.
    pub seen_at: Option<Instant>,
    /// When the report came back.
    pub report_received_at: Option<Instant>,
    /// The report, when it is filed in the chart.
    pub report_document_id: Option<Uuid>,
    /// Why the last practice it was sent to did not take it.
    pub declined_reason: Option<String>,
    /// What it still waits for, in words, or nothing when it waits for nothing.
    pub awaiting: Option<String>,
    /// When it was written.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Referral> for ReferralAnswer {
    fn from(row: Referral) -> Self {
        Self {
            awaiting: awaiting(&row).map(str::to_owned),
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            referred_by_id: row.referred_by_id,
            status: row.status,
            priority: row.priority,
            specialty_code: row.specialty_code,
            specialty_display: row.specialty_display,
            receiving_practice: row.receiving_practice,
            receiving_npi: row.receiving_npi,
            receiving_phone: row.receiving_phone,
            reason_codes: row.reason_codes,
            reason_text: row.reason_text,
            note: row.note,
            authorisation_number: row.authorisation_number,
            sent_at: row.sent_at,
            scheduled_for: row.scheduled_for,
            seen_at: row.seen_at,
            report_received_at: row.report_received_at,
            report_document_id: row.report_document_id,
            declined_reason: row.declined_reason,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// One page of referrals. It is laid out differently from every other list.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferralPage {
    /// The referrals on it.
    pub items: Vec<ReferralAnswer>,
    /// How many there are on all pages together.
    pub total: u64,
    /// The number of this page.
    pub page: u64,
    /// How many rows a page has at most.
    pub page_size: u32,
    /// How many more there are in charts that are closed to whoever asks. It is there when they were to be left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<u64>,
}

const REFERRALS: Resource = Resource {
    path: path::REFERRALS,
    one: "referral",
    many: "referrals",
    operation: "Referral",
    tag: "referrals",
    read: Permission::OrderRead,
    write: Permission::OrderWrite,
};

const ID: &str = "Referral id (UUIDv7).";

pub(crate) fn routes() -> Vec<Route> {
    let mut routes = vec![
        REFERRALS
            .list(list)
            .titled("List referrals, or the outstanding ones.")
            .describe(
                "`openOnly=true` is the outstanding-referrals tray: everything sent and not yet closed. \
                 It is a named flag rather than a status list the caller assembles, because \"still \
                 open\" is a clinical question with one right answer, and every caller assembling their \
                 own list is how two screens come to disagree about how many referrals are outstanding.",
            )
            .says(200, "A page of referrals."),
        Route::new(
            Method::GET,
            path::referral("{id}"),
            needs(Permission::OrderRead, read),
            About {
                operation: "getReferral",
                tag: REFERRALS.tag,
                summary: "One referral, and what it is still waiting on.",
                description: "`awaiting` is derived from the timestamps rather than stored, because it is \
                    a restatement of them - and a stored copy goes stale the first time somebody backfills \
                    a date.",
                answers: &[(200, "The referral.")],
            },
        )
        .id_is(ID),
        REFERRALS
            .create(create)
            .titled("Raise a referral.")
            .describe(
                "A referral is born a draft whatever the caller intends, because every other status is \
                 reached through a transition that stamps its own timestamp. One created already sent would \
                 be a referral nobody can say when they sent.",
            )
            .says(201, "The referral, as a draft.")
            .says(404, "No such patient."),
    ];
    let steps = [
        step(
            path::send_referral("{id}"),
            needs(Permission::OrderWrite, send),
            "sendReferral",
            "Send the referral, and start the clock.",
            "`sentAt` is stamped by the server rather than accepted from the caller: a backdated send \
             would hide how long something has been outstanding, which is the number the tray exists to \
             show. Sent on to another practice, it no longer has the telephone number, the NPI and the \
             appointment of the one before.",
        ),
        step(
            path::accept_referral("{id}"),
            needs(Permission::OrderWrite, accept),
            "acceptReferral",
            "Record that the receiving practice accepted it.",
            "Acceptance is optional in practice - many referrals are scheduled without one - so SENT \
             reaches SCHEDULED directly as well.",
        ),
        step(
            path::decline_referral("{id}"),
            needs(Permission::OrderWrite, decline),
            "declineReferral",
            "Record that the receiving practice declined it.",
            "The reason is required rather than optional. A declined referral has to go somewhere else, \
             and the person sending it needs to know whether it was the wrong specialty, a closed list, or \
             an insurance problem.",
        ),
        step(
            path::schedule_referral("{id}"),
            needs(Permission::OrderWrite, schedule),
            "scheduleReferral",
            "Record the appointment the receiving practice gave.",
            "Recorded here rather than as an appointment in this practice's own diary, because the \
             appointment belongs to somebody else's.",
        ),
        step(
            path::see_referral("{id}"),
            needs(Permission::OrderWrite, seen),
            "markReferralSeen",
            "Record that the patient was seen.",
            "The date is supplied rather than stamped: this practice learns it after the fact, usually \
             from the report, and the date that matters is the one the appointment happened on.",
        ),
        step(
            path::report_referral("{id}"),
            needs(Permission::OrderWrite, report),
            "closeReferral",
            "Record the report coming back, which closes the loop.",
            "The only transition into COMPLETED, and it requires a date. A referral marked complete with \
             no report is the exact state this feature exists to make impossible: it looks closed on every \
             screen and nothing came back.",
        ),
        step(
            path::cancel_referral("{id}"),
            needs(Permission::OrderWrite, cancel),
            "cancelReferral",
            "Cancel the referral.",
            "For a referral that is no longer wanted. One that was raised in error is struck out instead, \
             which does not pretend that it was a decision.",
        ),
    ];
    routes.extend(steps);
    routes
}

/// A step from one state to another.
fn step(
    path: String,
    handler: Handler,
    operation: &'static str,
    summary: &'static str,
    description: &'static str,
) -> Route {
    let about = About {
        operation,
        tag: REFERRALS.tag,
        summary,
        description,
        answers: &[(200, "The referral, as it now stands.")],
    };
    Route::new(Method::POST, path, handler, about)
        .id_is(ID)
        .says(
            409,
            "The referral is not in a status this transition may be taken from.",
        )
}

/// What a referral can become from where it is.
///
/// This is not a straight line, because the world is not. Some practices give an appointment without ever
/// saying that they take the patient, and of a small one nothing is heard until the report comes. If the steps
/// between had to be made up, people would find a way around all of it. What is refused is what would spoil the
/// record: nothing that was sent is a draft again, and what is over stays over, except that an entry made by
/// mistake can be struck out from anywhere.
const fn next(status: ReferralStatus) -> &'static [ReferralStatus] {
    match status {
        Draft => &[Sent, Cancelled, EnteredInError],
        Sent => &[
            Accepted,
            Declined,
            Scheduled,
            Seen,
            Cancelled,
            EnteredInError,
        ],
        Accepted => &[Scheduled, Seen, Declined, Cancelled, EnteredInError],
        Scheduled => &[Seen, Declined, Cancelled, EnteredInError],
        Seen => &[Completed, EnteredInError],
        Declined => &[Sent, EnteredInError],
        Completed | Cancelled => &[EnteredInError],
        EnteredInError => &[],
    }
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ReferralQuery>,
) -> Result<Json<ReferralPage>, Problem> {
    let mut filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("referredById", query.referred_by_id)
        .maybe_is("status", query.status)
        .maybe_is("priority", query.priority)
        .maybe_is("specialtyCode", query.specialty_code);
    // Together with a state it is both: of the open ones, those in that state.
    if query.open_only == Some(Flag::True) {
        filter = filter.is_one_of("status", OPEN);
    }
    let order = match (query.sort, query.order) {
        (ReferralSort::CreatedAt, order) => order.of("createdAt"),
        (ReferralSort::Priority, order) => order.of("priority"),
        // Drafts stay together at the end where the oldest are, and out of the way of what was just sent.
        (ReferralSort::SentAt, Direction::Asc) => Order::EmptyThenRising("sentAt"),
        (ReferralSort::SentAt, Direction::Desc) => Order::FallingThenEmpty("sentAt"),
    };
    let paging = Paging {
        page: query.page,
        page_size: query.page_size,
        leave_out_closed: query.leave_out_closed,
    };
    let page = caller.list::<Referral>(&filter, &[order], paging).await?;
    let page = page.map(ReferralAnswer::from);
    Ok(Json(ReferralPage {
        items: page.data,
        total: page.page.total,
        page: page.page.page,
        page_size: page.page.page_size,
        left_out: page.left_out,
    }))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ReferralAnswer>, Problem> {
    Ok(Json(caller.read::<Referral>(id).await?.into()))
}

async fn create(
    caller: &mut Caller,
    Body(new): Body<NewReferral>,
) -> Result<Created<ReferralAnswer>, Problem> {
    let referral: Referral = caller.insert(&new).await?;
    Ok(Created::without_address(referral.into()))
}

/// A referral that can take this step, held for it.
async fn holding(
    caller: &mut Caller,
    id: Uuid,
    to: ReferralStatus,
) -> Result<Held<Referral>, Problem> {
    let referral = caller.hold::<Referral>(id).await?;
    let (from, allowed) = (referral.status, next(referral.status));
    if allowed.contains(&to) {
        return Ok(referral);
    }
    let allowed = match allowed {
        [] => "nothing".to_owned(),
        allowed => allowed.iter().map(name).collect::<Vec<_>>().join(", "),
    };
    let (from, to) = (name(&from), name(&to));
    let why =
        format!("A referral cannot move from {from} to {to}. Permitted from {from}: {allowed}.");
    Err(Problem::conflict(why))
}

async fn send(
    caller: &mut Caller,
    Id(id): Id,
    Body(sending): Body<Sending>,
) -> Result<Json<ReferralAnswer>, Problem> {
    let mut referral = holding(caller, id, Sent).await?;
    // The appointment was with the practice that has declined since. Left there, the tray would say that this
    // one waits for it.
    if referral.status == Declined {
        referral = referral.emptying("scheduledFor");
    }
    // Both belong to the practice it was written for. Somebody who telephones that number about the patient
    // would tell the wrong practice.
    let elsewhere = sending
        .receiving_practice
        .as_ref()
        .is_some_and(|practice| practice.trim() != referral.receiving_practice.trim());
    if elsewhere {
        referral = referral.emptying("receivingNpi").emptying("receivingPhone");
    }
    let sent = json!({
        "status": Sent,
        "sentAt": caller.now(),
        "receivingPractice": sending.receiving_practice,
        "authorisationNumber": sending.authorisation_number,
    });
    Ok(Json(caller.update(referral, &sent).await?.into()))
}

async fn accept(caller: &mut Caller, Id(id): Id) -> Result<Json<ReferralAnswer>, Problem> {
    let referral = holding(caller, id, Accepted).await?;
    let accepted = json!({ "status": Accepted });
    Ok(Json(caller.update(referral, &accepted).await?.into()))
}

async fn decline(
    caller: &mut Caller,
    Id(id): Id,
    Body(refusal): Body<Refusal>,
) -> Result<Json<ReferralAnswer>, Problem> {
    let referral = holding(caller, id, Declined).await?;
    let declined = json!({ "status": Declined, "declinedReason": refusal.reason });
    Ok(Json(caller.update(referral, &declined).await?.into()))
}

async fn schedule(
    caller: &mut Caller,
    Id(id): Id,
    Body(booking): Body<Booking>,
) -> Result<Json<ReferralAnswer>, Problem> {
    let referral = holding(caller, id, Scheduled).await?;
    let scheduled = json!({ "status": Scheduled, "scheduledFor": booking.scheduled_for });
    Ok(Json(caller.update(referral, &scheduled).await?.into()))
}

async fn seen(
    caller: &mut Caller,
    Id(id): Id,
    Body(attendance): Body<Attendance>,
) -> Result<Json<ReferralAnswer>, Problem> {
    let referral = holding(caller, id, Seen).await?;
    let seen = json!({ "status": Seen, "seenAt": attendance.seen_at });
    Ok(Json(caller.update(referral, &seen).await?.into()))
}

async fn report(
    caller: &mut Caller,
    Id(id): Id,
    Body(report): Body<Report>,
) -> Result<Json<ReferralAnswer>, Problem> {
    let referral = holding(caller, id, Completed).await?;
    if let Some(document) = report.report_document_id {
        // Whoever opens the referral follows this to the report. In another chart it would show them
        // somebody else's, and one that was filed by mistake is no report of anybody.
        let filed = caller.find::<Document>(document).await?;
        let is_theirs = |filed: Document| {
            filed.patient_id == Some(referral.patient_id)
                && filed.status != DocumentStatus::EnteredInError
        };
        if !filed.is_some_and(is_theirs) {
            return Err(Problem::invalid(
                "reportDocumentId",
                "there is no such document in this chart",
            ));
        }
    }
    let closed = json!({
        "status": Completed,
        "reportReceivedAt": report.report_received_at,
        "reportDocumentId": report.report_document_id,
    });
    Ok(Json(caller.update(referral, &closed).await?.into()))
}

async fn cancel(caller: &mut Caller, Id(id): Id) -> Result<Json<ReferralAnswer>, Problem> {
    let referral = holding(caller, id, Cancelled).await?;
    let cancelled = json!({ "status": Cancelled });
    Ok(Json(caller.update(referral, &cancelled).await?.into()))
}
