//! What is on the shelf.

use chrono::NaiveDate;
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A thing the practice keeps on a shelf, as its own catalogue knows it.
///
/// There is no quantity column here, and its absence is the whole design. A
/// stored on-hand figure can be set, and once it can be set it will be, by a
/// well-meant repair of a number that looked wrong - leaving no trace of what
/// was wrong or who decided it. For a controlled substance that repair is
/// precisely what an audit exists to detect. On-hand is summed from
/// StockMovement every time it is asked for.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, id` (unique): not a business key - `id` alone is already unique, so this adds
///   no collision. It is the target of StockLot's tenant-carrying foreign key:
///   referential-integrity checks run as the table owner and are filtered by no
///   row-level-security policy, so the shape of the key is the only thing that can forbid a lot
///   in one organisation pointing at another's item.
/// - `tenantId, active, name`: the catalogue screen, filtered to what is still stocked.
/// - `tenantId, ndcCode`: receiving: the clerk scans the carton, and the NDC is what they have.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// The practice's own catalogue code, and the natural key. Theirs rather than
    /// a terminology's: two suppliers' packages of the same drug are one line on
    /// the order sheet and two NDCs.
    pub sku: String,
    pub name: String,
    /// One of the nine units `openrunic-inventory` counts in. Text rather than an
    /// enum because three of them are UCUM codes, and this schema never bakes in a
    /// terminology.
    pub unit: String,
    pub rxnorm_code: Option<String>,
    pub ndc_code: Option<String>,
    /// CDC CVX code, for a vaccine. Coded, so a plain string.
    pub cvx_code: Option<String>,
    /// Stock units in one supplier pack. Null means the pack is the unit. The
    /// conversion happens exactly once, at receipt: `packsToUnits` validates
    /// nothing, and applying it twice silently squares it.
    pub pack_size: Option<f64>,
    /// Flag the item when usable stock falls to or below this. Inclusive, matching
    /// `needsReorder`. Null means never flag, which is a different fact from zero.
    pub reorder_level: Option<f64>,
    /// A controlled substance. Drives one rule today - destroying one is recorded
    /// with a witness - and is the column a controlled register would be built on.
    pub controlled: bool,
    /// DEA schedule as a string ("2".."5"); jurisdictional, so coded. Matches
    /// MedicationRequest.controlledSchedule.
    pub controlled_schedule: Option<String>,
    /// A discontinued item stays, because its ledger does.
    pub active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// Where a lot stands. Recalled stock reading as available is the one mistake
/// here that reaches a patient, so the column itself refuses a status it does not
/// know.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StockLotStatus {
    Available,
    Quarantined,
    Recalled,
    Retired,
}

/// One carton, at one site, with the two clocks that decide when it stops being
/// usable.
///
/// The manufacturer's expiry is printed on the box. The beyond-use window that
/// starts when a multi-dose vial is first pierced is printed on nothing, usually
/// runs out first, and is the one a practice forgets - so both are columns, and
/// the earlier of the two is what counts. An absent `expiresOn` means the
/// item cannot expire, which is not the same fact as a date far in the future.
///
/// `facilityId` is required, and `openrunic-inventory` has no field for it. Stock at
/// another site is stock you cannot physically reach, so every balance and every
/// allocation filters on it exactly as they filter on the practice.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, itemId, facilityId, lotNumber` (unique): receiving the same carton number again
///   is a second delivery into the same box, never a second box. The receipt path
///   finds-or-creates on this key.
/// - `tenantId, id, itemId, facilityId` (unique): the target of StockMovement's foreign key. It
///   constrains nothing on its own and exists so Postgres can prove a movement's denormalised
///   itemId and facilityId are its own lot's.
/// - `tenantId, itemId, facilityId, receivedOn`: the FEFO candidate fetch: every lot of one
///   item at one site.
/// - `tenantId, facilityId, expiresOn`: the expiry tray, across a whole site.
/// - `tenantId, lotNumber`: somebody is holding a carton and does not know what it is.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockLot {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub item_id: Uuid,
    pub facility_id: Uuid,
    /// The number printed on the carton, which is what a recall notice names. Not
    /// unique on its own: suppliers reuse numbers, and the same number at two
    /// sites is two boxes counted separately.
    pub lot_number: String,
    pub status: StockLotStatus,
    pub expires_on: Option<NaiveDate>,
    /// When the vial was first pierced. Stamped by the server on the open
    /// transition and refused a second time, because opening twice would restart
    /// the clock this column exists to run down.
    pub opened_on: Option<NaiveDate>,
    /// Days the contents remain usable after opening. Meaningless without
    /// `openedOn`, and never validated by the package - a negative value silently
    /// produces a last-usable day earlier than the day the vial was opened - so
    /// the write door bounds it.
    pub beyond_use_days: Option<i32>,
    pub manufacturer: Option<String>,
    /// The NDC of the package actually received, which can differ from the item's
    /// default when a generic arrives from a second supplier.
    pub ndc_code: Option<String>,
    /// The day it landed. Also FEFO's tie-break and the "not yet on the shelf"
    /// gate, so it is not nullable.
    pub received_on: NaiveDate,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// Every status a lot has held, and the day each took effect.
///
/// `StockLot.status` is one mutable value, so before this table every as-of
/// question was answered with today's answer. A lot retired on the 10th dropped
/// out of a query about the 1st, and a reconciliation of the 1st then came up
/// short against a shelf that had been correct - with the discrepancy pointing
/// at nothing, because the lot that explained it had been filtered out of the
/// answer. The direction is the dangerous one.
///
/// Append-only by intent: the spec that reads it declares an empty patch, so a
/// row cannot be edited into saying something else happened. A correction is a
/// new row, which is also what makes the sequence readable as a history rather
/// than as a current value with extra steps.
///
/// `effectiveOn` is a DATE and not a timestamp, because every other stock date
/// is a day and the package compares them lexicographically. Two changes on one
/// day are ordered by `lotSeq`, which is monotonic per lot: without it a recall
/// and the quarantine it followed could not be told apart on the day they both
/// happened.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, lotId, lotSeq` (unique): one sequence number per lot, so the total order is
///   enforced rather than assumed by whatever wrote last.
/// - `tenantId, lotId, effectiveOn`: the whole history of one lot, oldest first: what `toLot`
///   fetches.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockLotStatusChange {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub lot_id: Uuid,
    pub status: StockLotStatus,
    /// The first day this status was in force, inclusive.
    pub effective_on: NaiveDate,
    /// Order within one lot, so two changes on the same day still have a sequence.
    pub lot_seq: i32,
    /// Why. A recall notice number, a cold-chain excursion, an inspection outcome.
    pub reason: Option<String>,
    /// Who acted. Nullable, and the nullability is load bearing: rows written by
    /// the backfill describe lots whose transitions predate this table, and there
    /// is nobody to name for them. Inventing one would be a fact the record never
    /// stated.
    pub actor_id: Option<Uuid>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// The business event a set of movements records.
///
/// Deliberately not the same set as StockMovementKind, and the difference is why
/// the posting table exists: one count produces surpluses on some lots and
/// shortfalls on others, and stock sent back to a supplier leaves as a
/// TRANSFER_OUT while tablets handed back by a patient arrive as a RETURN. The
/// movement says which way the stock went; this says what happened.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StockPostingKind {
    Opening,
    Receipt,
    Dispense,
    Administration,
    Wastage,
    Count,
    Correction,
    SupplierReturn,
    PatientReturn,
    StatusChange,
}

/// One thing that happened in the stockroom, and the ledger lines it produced.
///
/// A composite aggregate for the same reason a claim is one: a dispense of
/// thirty tablets drawn from two lots is two ledger lines and one act, and two
/// lines written by two requests are a half-recorded dispense nobody can tell
/// from a whole one. On an append-only table a half-recorded act cannot be
/// repaired, only apologised for. The lines are written in this row's own
/// transaction or not at all.
///
/// It also owns every fact belonging to the act rather than to the lot - the
/// patient, the prescription, the site, the supplier's packing slip, who posted
/// it and who witnessed it - so none of them can disagree between two lines of
/// one dispense.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, facilityId, occurredOn`: the stockroom day book.
/// - `tenantId, patientId, occurredOn`: what a patient was given, from the stock side.
/// - `tenantId, kind, occurredOn`: the receipt log, the wastage report, the count history.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockPosting {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub kind: StockPostingKind,
    pub facility_id: Uuid,
    /// Null on a receipt and on a count. Present on anything that left the shelf
    /// for somebody.
    pub patient_id: Option<Uuid>,
    pub encounter_id: Option<Uuid>,
    /// The prescription this fill was against, when there was one. The clinical
    /// record stays where it is; this is the stock side of it.
    pub prescription_id: Option<Uuid>,
    /// The immunisation this dose was drawn for. Optional in both directions on
    /// purpose: a vaccine can be recorded clinically before the stockroom catches
    /// up, and refusing the clinical record because the ledger disagreed would be
    /// the wrong failure in the wrong direction.
    pub immunization_id: Option<Uuid>,
    pub occurred_on: NaiveDate,
    pub posted_by_id: Uuid,
    /// The second person on the destruction of a controlled substance. Recorded
    /// rather than derived, because who watched is a fact about the event.
    pub witnessed_by_id: Option<Uuid>,
    /// The supplier's packing slip, the count sheet, the invoice. Free text,
    /// because it is whatever the piece of paper says.
    pub reference: Option<String>,
    pub note: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// What a movement did to the shelf: the nine kinds `openrunic-inventory` knows,
/// including the two for a transfer, which no endpoint produces yet.
///
/// Direction is the kind's job and never the sign of the quantity, so a removal
/// cannot be entered as a receipt with a minus in front of it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StockMovementKind {
    Receipt,
    Return,
    TransferIn,
    CountSurplus,
    Dispense,
    Administer,
    Waste,
    TransferOut,
    CountShortfall,
}

/// One append-only ledger line. The only place a stock quantity lives.
///
/// A mistake is corrected by a compensating row carrying `correctsMovementId`
/// and a reason; both rows stay, the balance moves and the history does not.
/// That is not left as a convention: the migration creating this table revokes
/// UPDATE and DELETE from the application role, exactly as the row-level
/// security migration already does for AuditEvent.
///
/// Six indexes on a write-heavy table is more than this schema usually carries,
/// and it is affordable because the table is append-only: index maintenance is
/// insert-only, with no update churn and no bloat.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, lotId, lotSeq` (unique): the concurrency guard, and the ledger's order. Also
///   makes the ledger provably gapless per lot, so "did we read every movement from inception"
///   is answerable as max(lotSeq) == count.
/// - `tenantId, correctsMovementId` (unique): a movement is corrected at most once. Postgres
///   treats NULLs as distinct in a unique index, so this needs no partial index and binds only
///   corrections.
/// - `tenantId, itemId, facilityId, occurredOn`: the hot path: every movement for one item at
///   one site from inception, which is what a balance and an allocation
///   both need.
/// - `tenantId, postingId`: one posting's own lines. Postgres does not index a foreign key by itself.
/// - `tenantId, kind, occurredOn`: the wastage report and the receipt log.
/// - `tenantId, createdAt`: entered-versus-occurred, for finding back-dated entries.
/// - `tenantId, actorId, createdAt`: a diversion investigation starts from a person, not from a
///   lot.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockMovement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// The business event this line belongs to. Restrict, because a line that
    /// outlived its posting would be stock nobody can account for.
    pub posting_id: Uuid,
    pub lot_id: Uuid,
    /// Denormalised from the lot, and it has to be: `balancesByLot` filters
    /// movements on `itemId` and this layer does no joins. The composite foreign
    /// key below keeps the copy true. The package cross-checks nothing here and
    /// its failure is silent - a movement filed under the wrong item vanishes from
    /// `balancesByLot`, and `allocate` then reports a shortfall against a full
    /// shelf.
    pub item_id: Uuid,
    /// The same argument and the same key: the ledger has to be readable per site
    /// without a join.
    pub facility_id: Uuid,
    pub kind: StockMovementKind,
    /// Always positive; direction is the kind's job. Scale 6 is exactly the grid
    /// `toStockPrecision` rounds to, so a value the package accepted cannot be
    /// re-rounded on the way into the column.
    pub quantity: f64,
    /// When it happened, not when it was typed. `createdAt` is when it was typed,
    /// and the gap between the two is what a back-dated entry is made of - the
    /// package has no field for it at all.
    pub occurred_on: NaiveDate,
    /// Who did it, from the verified principal and never from a request body. A
    /// provenance stamp, so no relation.
    pub actor_id: Uuid,
    /// Required for waste, both count variances, and any correction.
    pub reason: Option<String>,
    /// The line this one reverses.
    pub corrects_movement_id: Option<Uuid>,
    /// This row's position in its lot's ledger, from 1. Two jobs at once: the
    /// total order of a lot's history, and the concurrency guard. An allocation is
    /// computed from a snapshot, and the sequence derived from that snapshot is an
    /// assertion that nothing has touched the lot since it looked.
    pub lot_seq: i32,
    pub created_at: Instant,
    /// Carried because every model carries it. It never changes: the application
    /// role holds no UPDATE privilege on this table.
    pub updated_at: Instant,
}
