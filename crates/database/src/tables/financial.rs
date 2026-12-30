//! From a charge to a payment.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// A charge is never deleted; it is VOIDED with a reason plus an AuditEvent.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChargeItemStatus {
    Open,
    Billed,
    Voided,
}

/// A fee-sheet line. `diagnosisPointers` are 1-based indices into the claim's
/// diagnosis list, matching 837P SV107, which is what "justify" means on the
/// fee sheet.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChargeItem {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub facility_id: Uuid,
    pub encounter_id: Uuid,
    pub patient_id: Uuid,
    /// CPT or HCPCS code. Coded, so a string plus its system.
    pub code: String,
    pub code_system: String,
    pub display: String,
    /// CPT modifiers, up to four in 837P. Repeating by definition.
    #[serde(deserialize_with = "super::list")]
    pub modifiers: Vec<String>,
    pub units: f64,
    pub unit_price_cents: i32,
    pub total_price_cents: i32,
    #[serde(deserialize_with = "super::list")]
    pub diagnosis_pointers: Vec<i32>,
    pub rendering_provider_id: Uuid,
    pub supervising_provider_id: Option<Uuid>,
    pub place_of_service_code: Option<String>,
    pub service_date: Day,
    pub status: ChargeItemStatus,
    pub void_reason: Option<String>,
    pub voided_by_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ClaimStatus {
    Draft,
    Scrubbed,
    Submitted,
    Acknowledged,
    Rejected,
    Denied,
    Paid,
    Partial,
    Rebilled,
    Void,
}

/// 837P CLM05-3 claim frequency: original, replacement, void.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ClaimFrequency {
    Original,
    Replacement,
    Void,
}

/// The claim lifecycle spine. `snapshot` is the as-built 837P payload so a
/// resubmission is byte-reproducible even after the encounter is edited.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, status, submittedAt`: the accounts-receivable work queue: claims by status,
///   oldest first.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Uuid,
    pub coverage_id: Uuid,
    pub payer_id: Uuid,
    pub status: ClaimStatus,
    pub frequency: ClaimFrequency,
    /// Claim-level diagnosis list; ChargeItem.diagnosisPointers index into it.
    #[serde(deserialize_with = "super::list")]
    pub diagnosis_codes: Vec<String>,
    pub total_charged_cents: i32,
    pub total_paid_cents: i32,
    pub total_adjusted_cents: i32,
    pub patient_responsibility_cents: i32,
    /// Secondary claim cascaded from this one's primary adjudication.
    pub secondary_of_id: Option<Uuid>,
    /// Corrected or voided claim that this one replaces.
    pub prior_claim_id: Option<Uuid>,
    /// ISA/GS/ST and payer claim control numbers, keyed by segment.
    pub control_numbers: Value,
    pub snapshot: Value,
    pub status_reason: Option<String>,
    pub submitted_at: Option<Instant>,
    pub acknowledged_at: Option<Instant>,
    pub adjudicated_at: Option<Instant>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimLine {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub claim_id: Uuid,
    pub charge_item_id: Uuid,
    pub sequence: i32,
    pub code: String,
    pub code_system: String,
    #[serde(deserialize_with = "super::list")]
    pub modifiers: Vec<String>,
    pub units: f64,
    pub charged_cents: i32,
    pub allowed_cents: Option<i32>,
    pub paid_cents: i32,
    pub adjusted_cents: i32,
    #[serde(deserialize_with = "super::list")]
    pub diagnosis_pointers: Vec<i32>,
    pub service_date_from: Day,
    pub service_date_to: Option<Day>,
    pub status_reason: Option<String>,
}

/// Every claim transition, whatever produced it. This replaces the separate
/// EDI history screen: 999, 277 and 835 all write here.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimStatusHistory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub claim_id: Uuid,
    pub status: ClaimStatus,
    pub occurred_at: Instant,
    /// What caused the transition: "system", "999", "277", "835", "user".
    pub source: String,
    pub detail: Option<Value>,
    pub by_user_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentSource {
    Patient,
    PayerEra,
    Adapter,
    Adjustment,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentMethod {
    Cash,
    Check,
    Card,
    Ach,
    Eft,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentStatus {
    Pending,
    Posted,
    Failed,
    Refunded,
    Voided,
}

/// Money received, from a patient or from a payer. Allocation to specific
/// charges is a separate table so one cheque can pay many claims.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Option<Uuid>,
    pub payer_id: Option<Uuid>,
    pub remittance_id: Option<Uuid>,
    pub source: PaymentSource,
    pub method: PaymentMethod,
    pub status: PaymentStatus,
    pub amount_cents: i32,
    pub currency: String,
    /// Cheque number or EFT trace number.
    pub reference: Option<String>,
    /// Opaque gateway reference from the payments adapter. Never card data.
    pub adapter_ref: Option<String>,
    pub received_at: Instant,
    pub posted_at: Option<Instant>,
    pub posted_by_id: Option<Uuid>,
    pub note: Option<String>,
}

/// Applies part of a Payment to a claim, claim line or charge. The signed
/// running balance for a patient is charges minus allocations, so there is one
/// ledger and no second source of truth.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentAllocation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub payment_id: Uuid,
    pub patient_id: Uuid,
    pub claim_id: Option<Uuid>,
    pub claim_line_id: Option<Uuid>,
    pub charge_item_id: Option<Uuid>,
    pub amount_cents: i32,
    /// X12 CAS group code when this allocation records a contractual write-off.
    pub adjustment_group_code: Option<String>,
    /// X12 CARC reason code. Coded.
    pub adjustment_reason_code: Option<String>,
    pub applied_at: Instant,
    pub note: Option<String>,
    /// The allocation of the same payment that this one takes back.
    pub reverses_allocation_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RemittanceStatus {
    Received,
    Parsed,
    Posted,
    Exceptions,
}

/// An 835 electronic remittance advice. Parsing produces RemittanceLine rows;
/// posting produces Payment plus PaymentAllocation rows.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remittance {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub payer_id: Uuid,
    pub status: RemittanceStatus,
    pub check_or_eft_number: Option<String>,
    pub total_paid_cents: i32,
    pub received_at: Instant,
    pub paid_at: Option<Instant>,
    /// Object-storage key for the raw 835 payload.
    pub raw_storage_key: Option<String>,
    pub parsed: Option<Value>,
    pub exception_count: i32,
    pub posted_at: Option<Instant>,
    pub posted_by_id: Option<Uuid>,
}

/// One service line within an 835. One that matches no claim stays, and counts in the
/// `exception_count` of its remittance.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemittanceLine {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub remittance_id: Uuid,
    pub claim_id: Option<Uuid>,
    pub claim_line_id: Option<Uuid>,
    pub sequence: i32,
    /// Payer's claim control number from CLP01, used for matching.
    pub payer_control_number: Option<String>,
    pub code: Option<String>,
    pub charged_cents: i32,
    pub allowed_cents: i32,
    pub paid_cents: i32,
    pub patient_responsibility_cents: i32,
    pub adjustment_group_code: Option<String>,
    pub adjustment_reason_code: Option<String>,
    /// X12 RARC remark codes. Repeating by definition.
    #[serde(deserialize_with = "super::list")]
    pub remark_codes: Vec<String>,
    pub service_date_from: Option<Day>,
    pub matched: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatementStatus {
    Draft,
    Generated,
    Sent,
    Paid,
    Void,
    /// The debt was real and the practice stopped pursuing it. Distinct from VOID,
    /// which means the statement should never have been sent. Collapsing the two
    /// would make bad debt indistinguishable from billing errors, and those are
    /// the two numbers a practice most needs to tell apart.
    WrittenOff,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatementDelivery {
    Print,
    Email,
    Sms,
    Portal,
}

/// What a statement asked for when somebody said what its balance is.
///
/// A lot can happen once the patient has the statement: a charge comes in late, another one is voided, an insurer decides.
/// The other rows only say how things are now. So the statement keeps what it was about, and nothing gets on it that the
/// patient was never told.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    /// The balance that this is about. Release 0.5.0 knows nothing of all this, and a practice may have gone back to it for a
    /// while. When the statement has another balance by now, that was said there, and this says nothing about it.
    pub balance_cents: i64,
    /// For each visit that was on it.
    pub visits: BTreeMap<Uuid, AskedForVisit>,
    /// Besides these visits, such as an older debt. Less than nothing is what the practice owed the patient.
    pub besides_cents: i64,
    /// How much less it asked for than the visits came to.
    pub let_off_cents: i64,
    /// Whether what the patient had paid too much for one visit was taken off the others.
    pub takes_off_credits: bool,
}

/// What a statement asked for, for one visit.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskedForVisit {
    /// For each claim that was decided and left something to the patient, and for each charge that was on none. A claim that
    /// was not decided yet is there when they were asked for its copay.
    pub shares: BTreeMap<Uuid, AskedForShare>,
    /// The allocations with which the patient had paid for these by then.
    pub paid: BTreeSet<Uuid>,
    /// Those with which they had paid for something else, and those with which the practice had given up something for anything
    /// else, such as for a claim that was void. What had been paid ahead for a claim that nobody had decided yet is there only
    /// when it was off the balance.
    pub for_others: BTreeSet<Uuid>,
}

/// What a statement asked for, for one claim or one charge.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskedForShare {
    /// The patient's share of it, whether they had paid that or not.
    pub cents: i64,
    /// What had been taken off it by then, such as by an adjustment. It is asked for again when that is taken back.
    pub taken_off_cents: i64,
}

/// A patient statement, including its text-to-pay link token.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Statement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub status: StatementStatus,
    pub balance_cents: i32,
    /// Statements from before 0.6.0 do not say it, and neither does one that was recorded by somebody who may not open the
    /// account of the patient. Whoever wants to know asks [`asked_for`](Self::asked_for).
    pub asked: Option<Asked>,
    /// ISO 4217 currency for every amount on this statement.
    pub currency: String,
    /// How many notices have gone out. Zero until the first one does.
    pub dunning_cycle: i32,
    /// When the last notice went out, which is what the interval is measured from.
    pub last_notice_at: Option<Instant>,
    /// Set while the practice has agreed not to chase: a dispute, or hardship.
    pub hold_until: Option<Instant>,
    pub hold_reason: Option<String>,
    /// Why pursuit stopped, recorded when the statement is written off.
    pub closed_reason: Option<String>,
    pub period_start: Option<Day>,
    pub period_end: Option<Day>,
    pub generated_at: Instant,
    pub delivered_via: Option<StatementDelivery>,
    pub delivered_at: Option<Instant>,
    pub pdf_storage_key: Option<String>,
    /// Single-use token behind the pay link. Rotated on every regeneration.
    pub pay_link_token: Option<String>,
    pub pay_link_expires_at: Option<Instant>,
    pub paid_at: Option<Instant>,
}

impl Statement {
    /// What it asked for, when it says that about the balance that it has.
    #[must_use]
    pub fn asked_for(&self) -> Option<&Asked> {
        let asked = self.asked.as_ref();
        asked.filter(|asked| asked.balance_cents == i64::from(self.balance_cents))
    }
}
