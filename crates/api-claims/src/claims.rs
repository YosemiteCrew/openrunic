//! Claims: asking a payer for the money, and everything that becomes of it.

use std::{collections::HashSet, slice};

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Id, Ids, Json, MaybeBody, Method, Page,
    Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter, Order,
    tables::financial::{Claim, ClaimFrequency, ClaimLine, ClaimStatus, ClaimStatusHistory},
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    WRONG_STATE,
    charges::{UNITS, can_be_kept},
    open::Others,
    path, total,
};

/// Which claims to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// For this patient.
    pub patient_id: Option<Uuid>,
    /// To this payer.
    pub payer_id: Option<Uuid>,
    /// For this visit.
    pub encounter_id: Option<Uuid>,
    /// For one of these visits.
    pub encounter_ids: Option<Ids>,
    /// In this state.
    pub status: Option<ClaimStatus>,
    /// Which of its moments `from` and `to` are about.
    #[serde(default)]
    pub window: ClaimWindow,
    /// At this moment or later.
    pub from: Option<Instant>,
    /// Before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ClaimSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// Which moment of a claim a period is about.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ClaimWindow {
    /// When it was recorded.
    #[default]
    CreatedAt,
    /// When it was submitted.
    SubmittedAt,
    /// When the payer decided on it. For a claim that was decided on before it was recorded here, that is when it was
    /// recorded.
    AdjudicatedAt,
}

/// What a list of claims can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ClaimSort {
    /// By when it was recorded, so the one that has waited longest comes first.
    #[default]
    CreatedAt,
    /// By when it was submitted.
    SubmittedAt,
    /// By how much it asks for.
    TotalChargedCents,
}

/// A claim to record, with its lines.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewClaim {
    /// What stands in the claim itself.
    #[serde(flatten)]
    pub claim: ClaimFields,
    /// What it asks for, service by service.
    #[schemars(length(min = 1, max = 50))]
    pub lines: Vec<NewClaimLine>,
}

/// What stands in a claim, apart from its lines.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimFields {
    /// Whose visit it is for.
    pub patient_id: Uuid,
    /// Which visit.
    pub encounter_id: Uuid,
    /// Under which policy.
    pub coverage_id: Uuid,
    /// Who is asked to pay.
    pub payer_id: Uuid,
    /// What state it is in. It is a draft unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ClaimStatus>,
    /// Whether it is new, or takes the place of one that was sent before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequency: Option<ClaimFrequency>,
    /// The diagnoses, in an order that the lines refer to.
    #[schemars(length(min = 1, max = 12), inner(length(min = 1, max = 64)))]
    pub diagnosis_codes: Vec<String>,
    /// How much it asks for. That is what the lines add up to unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub total_charged_cents: Option<i32>,
    /// The claim to the payer who was asked first, when this one is to the second.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_of_id: Option<Uuid>,
    /// The claim it takes the place of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prior_claim_id: Option<Uuid>,
    /// The numbers it was sent under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_numbers: Option<Map<String, Value>>,
    /// The claim as it was sent, so that it can be sent once more exactly like that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Map<String, Value>>,
}

impl Rules for NewClaim {
    fn check(&self, broken: &mut Broken<'_>) {
        let Self { claim, lines } = self;
        let replaces = claim.frequency == Some(ClaimFrequency::Replacement);
        broken.unless(
            !replaces || claim.prior_claim_id.is_some(),
            "priorClaimId",
            "a replacement claim must name the claim it replaces",
        );
        let places: HashSet<_> = lines.iter().map(|line| line.sequence).collect();
        broken.unless(
            places.len() == lines.len(),
            "lines",
            "claim line sequences must be unique",
        );
        let diagnoses = claim.diagnosis_codes.len();
        let pointers = lines
            .iter()
            .filter_map(|line| line.diagnosis_pointers.as_ref());
        broken.unless(
            pointers.flatten().all(|&pointer| {
                usize::try_from(pointer).is_ok_and(|place| (1..=diagnoses).contains(&place))
            }),
            "lines",
            "a diagnosis pointer references a diagnosis the claim does not carry",
        );
        broken.unless(
            claim.total_charged_cents.is_some() || charged(lines).is_some(),
            "lines",
            "the lines ask for more than one claim can",
        );
        for (place, line) in lines.iter().enumerate() {
            broken.within(&format!("lines.{place}"), line);
        }
    }
}

/// What the lines ask for together.
fn charged(lines: &[NewClaimLine]) -> Option<i32> {
    total(lines.iter().map(|line| line.charged_cents))
}

/// A line of a claim to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewClaimLine {
    /// The charge it asks for.
    pub charge_item_id: Uuid,
    /// Its place among the lines. No other line of the claim has it.
    #[schemars(range(min = 1, max = 50))]
    pub sequence: i32,
    /// The code of the service.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// The system the code is from. That is CPT unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// The modifiers of the code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 4), inner(length(equal = 2)))]
    pub modifiers: Option<Vec<String>>,
    /// How many of it. That is one unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub units: Option<f64>,
    /// How much it asks for.
    #[schemars(range(min = 0))]
    pub charged_cents: i32,
    /// How much of that the contract with the payer allows.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub allowed_cents: Option<i32>,
    /// How much was paid.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub paid_cents: Option<i32>,
    /// By how much the payer changed what is owed. It can be less than nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjusted_cents: Option<i32>,
    /// What it was needed for, as places in the diagnoses of the claim. The first is 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 4), inner(range(min = 1, max = 12)))]
    pub diagnosis_pointers: Option<Vec<i32>>,
    /// The first day of the service.
    pub service_date_from: Day,
    /// The last day, when it took more than one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_date_to: Option<Day>,
    /// Why it was decided on as it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub status_reason: Option<String>,
}

impl Rules for NewClaimLine {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless_refused(can_be_kept(self.units), "units", UNITS);
    }
}

/// What to change about a claim. What is not mentioned stays as it is.
///
/// The state cannot be changed here. Each move has to be one that a claim in its state can make, and
/// leaves an entry in its history. Neither can the patient or the visit: a claim for the wrong one is
/// voided and written anew.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimChange {
    /// Under which policy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage_id: Option<Uuid>,
    /// Who is asked to pay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payer_id: Option<Uuid>,
    /// Whether it is new, or takes the place of one that was sent before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequency: Option<ClaimFrequency>,
    /// The diagnoses, in an order that the lines refer to.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 12), inner(length(min = 1, max = 64)))]
    pub diagnosis_codes: Option<Vec<String>>,
    /// How much it asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub total_charged_cents: Option<i32>,
    /// How much was paid.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub total_paid_cents: Option<i32>,
    /// By how much the payer changed what is owed. It can be less than nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_adjusted_cents: Option<i32>,
    /// How much is left for the patient to pay.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub patient_responsibility_cents: Option<i32>,
    /// The numbers it was sent under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_numbers: Option<Map<String, Value>>,
    /// The claim as it was sent, so that it can be sent once more exactly like that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Map<String, Value>>,
    /// Why it is in the state it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub status_reason: Option<String>,
}

impl Rules for ClaimChange {}

/// What there is to say about a claim that was checked or is submitted. That can be nothing.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimMove {
    /// Why it is in its new state.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub status_reason: Option<String>,
    /// Anything else to keep with the entry in its history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Map<String, Value>>,
}

impl Rules for ClaimMove {}

impl ClaimMove {
    /// The same said about the state that this step leads to.
    fn to(self, status: ClaimStatus) -> ClaimOutcome {
        ClaimOutcome {
            status,
            occurred_at: None,
            source: ClaimSource::System,
            detail: self.detail,
            status_reason: self.status_reason,
        }
    }
}

/// What became of a claim.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimOutcome {
    /// The state it is in now.
    pub status: ClaimStatus,
    /// When that happened. It is now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occurred_at: Option<Instant>,
    /// Who says so.
    pub source: ClaimSource,
    /// Anything else to keep with the entry in its history, such as what the payer sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Map<String, Value>>,
    /// Why it is in its new state.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub status_reason: Option<String>,
}

impl Rules for ClaimOutcome {}

/// Who says what became of a claim. The numbers are those of the messages payers send.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum ClaimSource {
    /// The payer, asked how far the claim is.
    #[serde(rename = "277")]
    StatusResponse,
    /// The payer, with the remittance advice.
    #[serde(rename = "835")]
    Remittance,
    /// Whoever took the claim in, about whether it could be read.
    #[serde(rename = "999")]
    Acknowledgement,
    /// This program.
    #[serde(rename = "system")]
    System,
    /// A person.
    #[serde(rename = "user")]
    User,
}

/// A claim.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimAnswer {
    /// Which one.
    pub id: Uuid,
    /// Whose visit it is for.
    pub patient_id: Uuid,
    /// Which visit.
    pub encounter_id: Uuid,
    /// Under which policy.
    pub coverage_id: Uuid,
    /// Who is asked to pay.
    pub payer_id: Uuid,
    /// What state it is in.
    pub status: ClaimStatus,
    /// Whether it is new, or takes the place of one that was sent before.
    pub frequency: ClaimFrequency,
    /// The diagnoses, in an order that the lines refer to.
    pub diagnosis_codes: Vec<String>,
    /// The money.
    pub totals: ClaimTotals,
    /// The claim to the payer who was asked first, when this one is to the second.
    pub secondary_of_id: Option<Uuid>,
    /// The claim it takes the place of.
    pub prior_claim_id: Option<Uuid>,
    /// The numbers it was sent under.
    pub control_numbers: Option<Map<String, Value>>,
    /// The claim as it was sent.
    pub snapshot: Option<Map<String, Value>>,
    /// Why it is in the state it is in.
    pub status_reason: Option<String>,
    /// Since when it is in that state, going by its history. A claim that was recorded in its state is in it from then on.
    pub status_since: Instant,
    /// The first day of the service, going by its lines.
    pub service_date: Option<Day>,
    /// When it was submitted.
    pub submitted_at: Option<Instant>,
    /// When the payer said that it has arrived.
    pub acknowledged_at: Option<Instant>,
    /// When the payer decided on it.
    pub adjudicated_at: Option<Instant>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

/// The money of a claim, in cents.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimTotals {
    /// How much it asks for.
    pub charged_cents: i32,
    /// How much was paid.
    pub paid_cents: i32,
    /// By how much the payer changed what is owed. It can be less than nothing.
    pub adjusted_cents: i32,
    /// How much is left for the patient to pay.
    pub patient_responsibility_cents: i32,
    /// How much the payer has still to pay or to decide about. What it has denied is among that until the claim is void or is
    /// billed again.
    ///
    /// What one payer after the other is asked for is open once. Of a charge that an earlier claim asks for as well, a claim to
    /// a second payer has no more open than that one has left, and nothing until that one is decided on. A charge that no earlier
    /// claim asks for is open in full, whichever claim `secondaryOfId` names. A claim that another one has replaced has nothing
    /// open.
    ///
    /// Whoever records a claim for somebody whose account they may not open does not get to know this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_cents: Option<i64>,
    /// Whether that was worked out from what the payers before have left. The payer of this claim has not confirmed it. It is
    /// there when something is open and depends on them, also on a corrected claim that does not name the first one itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub open_is_worked_out: bool,
}

impl ClaimTotals {
    /// What is open on a claim in a list. An API of the version before does not say that, and then a claim counts by itself.
    #[must_use]
    pub fn open(&self) -> i64 {
        let settled = [
            self.paid_cents,
            self.adjusted_cents,
            self.patient_responsibility_cents,
        ];
        let settled: i64 = settled.into_iter().map(i64::from).sum();
        self.open_cents
            .unwrap_or(i64::from(self.charged_cents) - settled)
    }
}

impl ClaimAnswer {
    /// The claim with what is in its lines and in its history, and with what the others say about it. There may be some of
    /// other claims among all of them, because a list asks for them at once.
    fn new(
        row: Claim,
        lines: &[ClaimLine],
        entries: &[ClaimStatusHistory],
        others: Option<&Others>,
    ) -> Self {
        let days = lines.iter().filter(|line| line.claim_id == row.id);
        // A claim can come to the same state more than once. What was recorded last counts, whatever moment it is about,
        // because a payer says itself when it decided.
        let entered = entries
            .iter()
            .filter(|entry| entry.claim_id == row.id && entry.status == row.status)
            .max_by_key(|entry| entry.created_at);
        let open = others.map(|others| others.open(&row));
        Self {
            status_since: entered.map_or(row.created_at, |entry| entry.occurred_at),
            service_date: days.map(|line| line.service_date_from).min(),
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            coverage_id: row.coverage_id,
            payer_id: row.payer_id,
            status: row.status,
            frequency: row.frequency,
            diagnosis_codes: row.diagnosis_codes,
            totals: ClaimTotals {
                charged_cents: row.total_charged_cents,
                paid_cents: row.total_paid_cents,
                adjusted_cents: row.total_adjusted_cents,
                patient_responsibility_cents: row.patient_responsibility_cents,
                open_cents: open.map(|(cents, _)| cents),
                open_is_worked_out: open.is_some_and(|(_, is_worked_out)| is_worked_out),
            },
            secondary_of_id: row.secondary_of_id,
            prior_claim_id: row.prior_claim_id,
            control_numbers: object(row.control_numbers),
            snapshot: object(row.snapshot),
            status_reason: row.status_reason,
            submitted_at: row.submitted_at,
            acknowledged_at: row.acknowledged_at,
            adjudicated_at: row.adjudicated_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// A column that can hold any JSON and should hold an object.
pub(crate) fn object(column: Value) -> Option<Map<String, Value>> {
    match column {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

/// A line of a claim.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimLineAnswer {
    /// Which one.
    pub id: Uuid,
    /// Of which claim.
    pub claim_id: Uuid,
    /// The charge it asks for.
    pub charge_item_id: Uuid,
    /// Its place among the lines.
    pub sequence: i32,
    /// The code of the service.
    pub code: String,
    /// The system the code is from.
    pub code_system: String,
    /// The modifiers of the code.
    pub modifiers: Vec<String>,
    /// How many of it.
    pub units: f64,
    /// How much it asks for.
    pub charged_cents: i32,
    /// How much of that the contract with the payer allows.
    pub allowed_cents: Option<i32>,
    /// How much was paid.
    pub paid_cents: i32,
    /// By how much the payer changed what is owed. It can be less than nothing.
    pub adjusted_cents: i32,
    /// What it was needed for, as places in the diagnoses of the claim. The first is 1.
    pub diagnosis_pointers: Vec<i32>,
    /// The first day of the service.
    pub service_date_from: Day,
    /// The last day, when it took more than one.
    pub service_date_to: Option<Day>,
    /// Why it was decided on as it was.
    pub status_reason: Option<String>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<ClaimLine> for ClaimLineAnswer {
    fn from(row: ClaimLine) -> Self {
        Self {
            id: row.id,
            claim_id: row.claim_id,
            charge_item_id: row.charge_item_id,
            sequence: row.sequence,
            code: row.code,
            code_system: row.code_system,
            modifiers: row.modifiers,
            units: row.units,
            charged_cents: row.charged_cents,
            allowed_cents: row.allowed_cents,
            paid_cents: row.paid_cents,
            adjusted_cents: row.adjusted_cents,
            diagnosis_pointers: row.diagnosis_pointers,
            service_date_from: row.service_date_from,
            service_date_to: row.service_date_to,
            status_reason: row.status_reason,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// A state a claim got into, and how.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimHistoryAnswer {
    /// Which entry.
    pub id: Uuid,
    /// Of which claim.
    pub claim_id: Uuid,
    /// The state.
    pub status: ClaimStatus,
    /// When it got there.
    pub occurred_at: Instant,
    /// Who said so. In what was entered here that is one of [`ClaimSource`].
    pub source: String,
    /// Anything else that was kept with it, such as what the payer sent.
    pub detail: Option<Map<String, Value>>,
    /// Which member of staff recorded it.
    pub by_user_id: Option<Uuid>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<ClaimStatusHistory> for ClaimHistoryAnswer {
    fn from(row: ClaimStatusHistory) -> Self {
        Self {
            id: row.id,
            claim_id: row.claim_id,
            status: row.status,
            occurred_at: row.occurred_at,
            source: row.source,
            detail: row.detail.and_then(object),
            by_user_id: row.by_user_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const CLAIMS: Resource = Resource {
    path: path::CLAIMS,
    one: "claim",
    many: "claims",
    operation: "Claim",
    tag: "claims",
    read: Permission::ClaimRead,
    write: Permission::ClaimWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let id = "Claim id (UUIDv7).";
    vec![
        CLAIMS.list(list).describe(
            "This list is the accounts-receivable work queue: `status` plus a window on `createdAt`, \
             `submittedAt` or `adjudicatedAt`, oldest first by default, because the oldest unpaid claim is \
             the one costing money. A claim that was recorded as decided already counts for `adjudicatedAt` \
             by when it was recorded. Creating a claim writes its lines in the same request and derives \
             `totals.chargedCents` from them.",
        ),
        CLAIMS.create(record),
        CLAIMS.read(read),
        CLAIMS.update(change),
        Route::new(
            Method::POST,
            path::scrub_claim("{id}"),
            needs(CLAIMS.write, scrub),
            About {
                operation: "scrubClaim",
                tag: CLAIMS.tag,
                summary: "Mark a claim as scrubbed.",
                description: "DRAFT becomes SCRUBBED. The transition is appended to the claim history.",
                answers: &[(200, "The scrubbed claim.")],
            },
        )
        .id_is(id)
        .says(409, WRONG_STATE),
        Route::new(
            Method::POST,
            path::submit_claim("{id}"),
            needs(CLAIMS.write, submit),
            About {
                operation: "submitClaim",
                tag: CLAIMS.tag,
                summary: "Submit a scrubbed claim.",
                description: "SCRUBBED becomes SUBMITTED and `submittedAt` is stamped. Submitting a \
                              claim that has not been scrubbed is refused; that refusal is the reason \
                              the two states exist.",
                answers: &[(200, "The submitted claim.")],
            },
        )
        .id_is(id)
        .says(409, WRONG_STATE),
        Route::new(
            Method::POST,
            path::claim_status("{id}"),
            needs(CLAIMS.write, conclude),
            About {
                operation: "recordClaimStatus",
                tag: CLAIMS.tag,
                summary: "Record an adjudication outcome.",
                description: "The transition an inbound 999, 277 or 835 produced, or one a person \
                              made; `source` says which. `acknowledgedAt` and `adjudicatedAt` are \
                              stamped on the states that mean them, and every move is appended to the \
                              claim history.",
                answers: &[(200, "The claim in its new state.")],
            },
        )
        .id_is(id)
        .says(409, WRONG_STATE),
        Route::new(
            Method::GET,
            path::claim_lines("{id}"),
            needs(CLAIMS.read, lines),
            About {
                operation: "listClaimLines",
                tag: CLAIMS.tag,
                summary: "List a claim's service lines.",
                description: "Ordered by `sequence`, which is the order the 837P carries them in.",
                answers: &[(200, "The claim lines.")],
            },
        )
        .id_is(id),
        Route::new(
            Method::GET,
            path::claim_history("{id}"),
            needs(CLAIMS.read, history),
            About {
                operation: "listClaimHistory",
                tag: CLAIMS.tag,
                summary: "List a claim's transitions.",
                description: "Oldest first. This replaces a separate transaction-history screen: \
                              everything that ever moved the claim, whether a person or an inbound \
                              999, 277 or 835, wrote here.",
                answers: &[(200, "The claim transitions.")],
            },
        )
        .id_is(id),
    ]
}

/// The claims that wait for money, and the one that has waited longest comes first.
async fn list(
    caller: &mut Caller,
    Query(query): Query<ClaimQuery>,
) -> Result<Json<Page<ClaimAnswer>>, Problem> {
    use ClaimStatus::{Denied, Paid, Partial};

    let within = |moment| Filter::default().within(moment, query.from, query.to);
    let period = match query.window {
        ClaimWindow::CreatedAt => within("createdAt"),
        ClaimWindow::SubmittedAt => within("submittedAt"),
        ClaimWindow::AdjudicatedAt => {
            let recorded_as_decided = within("createdAt")
                .is_set("adjudicatedAt", false)
                .is_one_of("status", [Paid, Partial, Denied]);
            Filter::default().either([within("adjudicatedAt"), recorded_as_decided])
        }
    };
    let filter = period
        .maybe_is("patientId", query.patient_id)
        .maybe_is("payerId", query.payer_id)
        .maybe_is("encounterId", query.encounter_id)
        .given(query.encounter_ids, |filter, visits| {
            filter.is_one_of("encounterId", visits)
        })
        .maybe_is("status", query.status);
    let order = match query.sort {
        ClaimSort::CreatedAt => query.order.of("createdAt"),
        ClaimSort::SubmittedAt => query.order.of("submittedAt"),
        ClaimSort::TotalChargedCents => query.order.of("totalChargedCents"),
    };
    let page = caller
        .list::<Claim>(&filter, &[order], query.paging)
        .await?;
    let lines = caller.parts(&page.data, &[]).await?;
    let entries = caller.parts(&page.data, &[]).await?;
    let others = Others::of(caller, &page.data).await?;
    Ok(Json(page.map(|claim| {
        ClaimAnswer::new(claim, &lines, &entries, Some(&others))
    })))
}

/// The answer about one claim.
async fn answer(caller: &mut Caller, claim: Claim) -> Result<Json<ClaimAnswer>, Problem> {
    let lines = caller.parts([&claim], &[]).await?;
    let entries = caller.parts([&claim], &[]).await?;
    let others = Others::of(caller, slice::from_ref(&claim)).await?;
    Ok(Json(ClaimAnswer::new(
        claim,
        &lines,
        &entries,
        Some(&others),
    )))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ClaimAnswer>, Problem> {
    let claim = caller.read(id).await?;
    answer(caller, claim).await
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewClaim>,
) -> Result<Created<ClaimAnswer>, Problem> {
    let NewClaim { mut claim, lines } = new;
    claim.total_charged_cents = claim.total_charged_cents.or_else(|| charged(&lines));
    let claim: Claim = caller.insert(&claim).await?;
    let lines = caller.insert_parts(&claim, lines).await?;
    // What is open can say what another payer has left. That is for those who may open the account, and recording takes less.
    let others = if caller.may_open_account(claim.patient_id).await? {
        Some(Others::of(caller, slice::from_ref(&claim)).await?)
    } else {
        None
    };
    Ok(Created::at(
        path::claim(claim.id),
        ClaimAnswer::new(claim, &lines, &[], others.as_ref()),
    ))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ClaimChange>,
) -> Result<Json<ClaimAnswer>, Problem> {
    let claim = caller.hold::<Claim>(id).await?;
    let claim = caller.update(claim, &change).await?;
    answer(caller, claim).await
}

async fn scrub(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(step): MaybeBody<ClaimMove>,
) -> Result<Json<ClaimAnswer>, Problem> {
    advance(caller, id, step.to(ClaimStatus::Scrubbed)).await
}

async fn submit(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(step): MaybeBody<ClaimMove>,
) -> Result<Json<ClaimAnswer>, Problem> {
    advance(caller, id, step.to(ClaimStatus::Submitted)).await
}

async fn conclude(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(outcome): MaybeBody<ClaimOutcome>,
) -> Result<Json<ClaimAnswer>, Problem> {
    advance(caller, id, outcome).await
}

/// Where a claim can go from here.
///
/// SCRUBBED is there so that SUBMITTED means that somebody looked at the claim first.
const fn next(status: ClaimStatus) -> &'static [ClaimStatus] {
    use ClaimStatus::{
        Acknowledged, Denied, Draft, Paid, Partial, Rebilled, Rejected, Scrubbed, Submitted, Void,
    };
    match status {
        Draft => &[Scrubbed, Void],
        Scrubbed => &[Submitted, Draft],
        Submitted => &[Acknowledged, Rejected, Denied],
        Acknowledged => &[Paid, Partial, Denied],
        Rejected | Denied => &[Rebilled, Void],
        Partial => &[Paid, Denied],
        Paid => &[Void],
        Rebilled => &[Scrubbed],
        Void => &[],
    }
}

/// Takes a claim to another state, and adds that to its history.
///
/// This is the only way from one state to another, whether somebody pressed a button or a payer sent a
/// message. So no message takes a claim to where a person could not have taken it. The claim itself
/// only knows the state it is in now, and whoever asks why the money has not come has to know what
/// happened before.
async fn advance(
    caller: &mut Caller,
    id: Uuid,
    outcome: ClaimOutcome,
) -> Result<Json<ClaimAnswer>, Problem> {
    use ClaimStatus::{Acknowledged, Denied, Paid, Partial, Submitted};

    let claim = caller.hold::<Claim>(id).await?;
    let status = outcome.status;
    transition("claim", claim.status, status, next(claim.status))?;

    let at = outcome.occurred_at.unwrap_or(caller.now());
    // A claim that was rejected was not decided on. The payer could not even read it.
    let when = |reached: &[ClaimStatus]| reached.contains(&status).then_some(at);
    let moved = json!({
        "status": status,
        "statusReason": outcome.status_reason,
        "submittedAt": when(&[Submitted]),
        "acknowledgedAt": when(&[Acknowledged]),
        "adjudicatedAt": when(&[Paid, Partial, Denied]),
    });
    let claim = caller.update(claim, &moved).await?;
    let entry = json!({
        "status": status,
        "occurredAt": at,
        "source": outcome.source,
        "detail": outcome.detail,
        "byUserId": caller.staff().await?,
    });
    caller
        .insert_parts::<_, ClaimStatusHistory>(&claim, [entry])
        .await?;
    answer(caller, claim).await
}

async fn lines(caller: &mut Caller, Id(id): Id) -> Result<Json<Page<ClaimLineAnswer>>, Problem> {
    let claim: Claim = caller.read(id).await?;
    let order = [Order::Rising("sequence")];
    let lines: Vec<ClaimLine> = caller.parts([&claim], &order).await?;
    Ok(Json(Page::whole(lines, 50).map(ClaimLineAnswer::from)))
}

async fn history(
    caller: &mut Caller,
    Id(id): Id,
) -> Result<Json<Page<ClaimHistoryAnswer>>, Problem> {
    let claim: Claim = caller.read(id).await?;
    let order = [Order::Rising("occurredAt")];
    let entries: Vec<ClaimStatusHistory> = caller.parts([&claim], &order).await?;
    Ok(Json(
        Page::whole(entries, 200).map(ClaimHistoryAnswer::from),
    ))
}
