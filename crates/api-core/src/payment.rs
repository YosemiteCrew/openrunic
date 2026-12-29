//! What two groups of routes say about money that came in.
//!
//! Payments have a group of their own, and posting a remittance makes one too and answers with it. An
//! answer is described once, and no group depends on another, so it is described here.

use openrunic_database::tables::financial::{Payment, PaymentMethod, PaymentSource, PaymentStatus};
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A payment.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAnswer {
    /// Which one.
    pub id: Uuid,
    /// The patient it is from.
    pub patient_id: Option<Uuid>,
    /// The payer it is from.
    pub payer_id: Option<Uuid>,
    /// The remittance it was posted from.
    pub remittance_id: Option<Uuid>,
    /// Where it comes from.
    pub source: PaymentSource,
    /// How it was paid.
    pub method: PaymentMethod,
    /// What state it is in.
    pub status: PaymentStatus,
    /// How much it is. It is less than nothing when money went back.
    pub amount_cents: i32,
    /// In which currency, in three letters.
    pub currency: String,
    /// The number of the cheque or of the transfer.
    pub reference: Option<String>,
    /// What the payment service calls it.
    pub adapter_ref: Option<String>,
    /// When it came in.
    pub received_at: Instant,
    /// When it was posted.
    pub posted_at: Option<Instant>,
    /// Who posted it.
    pub posted_by_id: Option<Uuid>,
    /// Whether the statements about what it pays were lowered by it when it was posted.
    pub settles: bool,
    /// Whatever else somebody wrote down about it.
    pub note: Option<String>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Payment> for PaymentAnswer {
    fn from(row: Payment) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            payer_id: row.payer_id,
            remittance_id: row.remittance_id,
            source: row.source,
            method: row.method,
            status: row.status,
            amount_cents: row.amount_cents,
            currency: row.currency,
            reference: row.reference,
            adapter_ref: row.adapter_ref,
            received_at: row.received_at,
            posted_at: row.posted_at,
            posted_by_id: row.posted_by_id,
            settles: row.settles,
            note: row.note,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Whose doing it is that a payer paid less than was asked for. The letters are those of X12, which a
/// remittance is written in.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AdjustmentGroup {
    /// The contract says so, and nobody has to pay the rest.
    Co,
    /// An earlier decision was corrected.
    Cr,
    /// Something else.
    Oa,
    /// The payer decided so.
    Pi,
    /// It is for the patient to pay.
    Pr,
}

impl AdjustmentGroup {
    /// The one that a column names. The column is text, and a word that is none of them is nothing.
    #[must_use]
    pub fn named(column: Option<&str>) -> Option<Self> {
        serde_json::from_value(column?.into()).ok()
    }
}
