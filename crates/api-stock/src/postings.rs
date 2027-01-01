//! What was done in the stockroom: one entry for each thing that happened, with the lines it put into the
//! ledger.
//!
//! Nothing here is ever changed or taken back. A mistake is put right by another entry, and both stay.

use openrunic_api_core::{Caller, Event, Problem};
use openrunic_database::tables::{
    Table,
    clinical::PrescriptionFill,
    stock::{
        StockLotStatusChange, StockMovement, StockMovementKind, StockPosting, StockPostingKind,
    },
};
use openrunic_inventory::{Movement, MovementKind, Postable, Quantity};
use openrunic_schema::{Day, Instant, Issue};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::shelf::Ends;

/// One thing that happened in the stockroom.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockPostingAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it was.
    pub kind: StockPostingKind,
    /// Where it happened.
    pub facility_id: Uuid,
    /// The patient it was for, if it was for one.
    pub patient_id: Option<Uuid>,
    /// At which visit.
    pub encounter_id: Option<Uuid>,
    /// Against which prescription.
    pub prescription_id: Option<Uuid>,
    /// For which immunisation.
    pub immunization_id: Option<Uuid>,
    /// The day it happened, which need not be the day it was written down.
    pub occurred_on: Day,
    /// Who wrote it down.
    pub posted_by_id: Uuid,
    /// Who watched.
    pub witnessed_by_id: Option<Uuid>,
    /// The number of the paper that goes with it.
    pub reference: Option<String>,
    /// Whatever else there is to say.
    pub note: Option<String>,
    /// When it was written down.
    pub created_at: Instant,
    /// The lines it put into the ledger, which are what changed how much there is.
    pub movements: Vec<StockMovementAnswer>,
}

/// One line of the ledger: so much went into a carton, or out of it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockMovementAnswer {
    /// Which one.
    pub id: Uuid,
    /// The entry it belongs to.
    pub posting_id: Uuid,
    /// The carton.
    pub lot_id: Uuid,
    /// What is in it.
    pub item_id: Uuid,
    /// Where it is.
    pub facility_id: Uuid,
    /// What happened, which also says whether it went in or out.
    pub kind: StockMovementKind,
    /// How much. It is never below zero.
    pub quantity: f64,
    /// The day it happened.
    pub occurred_on: Day,
    /// Who did it.
    pub actor_id: Uuid,
    /// Why.
    pub reason: Option<String>,
    /// The line it puts right.
    pub corrects_movement_id: Option<Uuid>,
    /// Its place among the lines of this carton. The first is 1.
    pub lot_seq: i32,
    /// When it was written down.
    pub created_at: Instant,
}

impl StockPostingAnswer {
    fn new(row: StockPosting, movements: Vec<StockMovement>) -> Self {
        Self {
            id: row.id,
            kind: row.kind,
            facility_id: row.facility_id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            prescription_id: row.prescription_id,
            immunization_id: row.immunization_id,
            occurred_on: row.occurred_on,
            posted_by_id: row.posted_by_id,
            witnessed_by_id: row.witnessed_by_id,
            reference: row.reference,
            note: row.note,
            created_at: row.created_at,
            movements: movements
                .into_iter()
                .map(StockMovementAnswer::from)
                .collect(),
        }
    }
}

impl From<StockMovement> for StockMovementAnswer {
    fn from(row: StockMovement) -> Self {
        Self {
            id: row.id,
            posting_id: row.posting_id,
            lot_id: row.lot_id,
            item_id: row.item_id,
            facility_id: row.facility_id,
            kind: row.kind,
            quantity: row.quantity,
            occurred_on: row.occurred_on,
            actor_id: row.actor_id,
            reason: row.reason,
            corrects_movement_id: row.corrects_movement_id,
            lot_seq: row.lot_seq,
            created_at: row.created_at,
        }
    }
}

/// Something that happened, before it is written down. Its fields are the columns.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Act {
    pub(crate) kind: StockPostingKind,
    pub(crate) facility_id: Uuid,
    pub(crate) patient_id: Option<Uuid>,
    pub(crate) encounter_id: Option<Uuid>,
    pub(crate) prescription_id: Option<Uuid>,
    pub(crate) immunization_id: Option<Uuid>,
    pub(crate) occurred_on: Day,
    pub(crate) posted_by_id: Uuid,
    pub(crate) witnessed_by_id: Option<Uuid>,
    pub(crate) reference: Option<String>,
    pub(crate) note: Option<String>,
}

impl Act {
    /// Something that this person did there on that day, and nothing else to say about it yet.
    pub(crate) const fn new(
        kind: StockPostingKind,
        facility_id: Uuid,
        occurred_on: Day,
        posted_by_id: Uuid,
    ) -> Self {
        Self {
            kind,
            facility_id,
            patient_id: None,
            encounter_id: None,
            prescription_id: None,
            immunization_id: None,
            occurred_on,
            posted_by_id,
            witnessed_by_id: None,
            reference: None,
            note: None,
        }
    }
}

/// A line of the ledger, before it is written down. Its fields are the columns.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    id: Uuid,
    lot_id: Uuid,
    item_id: Uuid,
    kind: MovementKind,
    quantity: Quantity,
    occurred_on: Day,
    actor_id: Uuid,
    reason: Option<&'a str>,
    corrects_movement_id: Option<Uuid>,
    lot_seq: i32,
}

/// Writes every line that something puts into the ledger, once an [`Act`] says that it happened.
///
/// All of it is kept or none. A dispense from two cartons is two lines and one thing that happened, and
/// half of it could not be told from a whole one afterwards. This is the only place where a line is
/// written, and nothing gets past the check: a line cannot be taken out again, only answered by another.
///
/// `ends` has to be read while the cartons are held, or two lines would take the same place.
pub(crate) async fn post(
    caller: &mut Caller,
    posting: StockPosting,
    movements: Vec<Movement>,
    ends: &mut Ends,
    states: &[StockLotStatusChange],
) -> Result<StockPostingAnswer, Problem> {
    let mut lines = Vec::new();
    let mut issues = Vec::new();
    for (place, movement) in movements.into_iter().enumerate() {
        match Postable::new(movement) {
            Ok(line) => lines.push(line),
            Err(problems) => issues.extend(problems.into_iter().map(|message| Issue {
                path: format!("lines.{place}"),
                message,
            })),
        }
    }
    if !issues.is_empty() {
        let detail = "One of the stock movements in this posting is not valid.";
        return Err(Problem::validation(detail, issues));
    }

    let lines = lines.iter().map(|line| {
        let movement = line.movement();
        Line {
            id: movement.id,
            lot_id: movement.lot_id,
            item_id: movement.item_id,
            kind: movement.kind,
            quantity: movement.quantity,
            occurred_on: movement.occurred_on.into(),
            actor_id: movement.actor_id,
            reason: movement.reason.as_deref(),
            corrects_movement_id: movement.corrects_movement_id,
            lot_seq: ends.next(movement.lot_id),
        }
    });
    let lines: Vec<Line<'_>> = lines.collect();
    let movements: Vec<StockMovement> = caller.insert_parts(&posting, lines).await?;
    if let Some(prescription) = posting.prescription_id {
        let fill = json!({ "prescriptionId": prescription, "filledOn": posting.occurred_on });
        let _: Vec<PrescriptionFill> = caller.insert_parts(&posting, [fill]).await?;
    }
    caller.note(moved(&posting, &movements, states));
    Ok(StockPostingAnswer::new(posting, movements))
}

/// What the audit trail says about it, besides that there is a new entry: which cartons it touched, and
/// how. Whoever looks into missing stock begins here.
fn moved(
    posting: &StockPosting,
    movements: &[StockMovement],
    states: &[StockLotStatusChange],
) -> Event {
    let movements = movements.iter().map(|line| {
        json!({ "id": line.id, "lotId": line.lot_id, "kind": line.kind, "quantity": line.quantity })
    });
    let movements: Vec<Value> = movements.collect();
    let kind = posting.kind;
    let metadata = if kind == StockPostingKind::StatusChange {
        // A recall moves nothing, so without this the trail would say that there was one and not of what.
        let states = states
            .iter()
            .map(|state| json!({ "id": state.id, "lotId": state.lot_id, "status": state.status }));
        let states: Vec<Value> = states.collect();
        json!({ "kind": kind, "movements": movements, "statusChanges": states })
    } else {
        json!({ "kind": kind, "movements": movements })
    };
    Event {
        action: "stock.posted",
        target: StockPosting::NAME,
        id: posting.id.to_string(),
        chart: posting.patient_id,
        facility: Some(posting.facility_id),
        metadata,
    }
}
