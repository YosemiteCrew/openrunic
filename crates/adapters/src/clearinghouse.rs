//! Claims to payers: X12 goes out, and X12 comes back.
//!
//! openrunic builds and reads the documents itself, in `crates/x12`. Here they are sealed envelopes
//! that are carried and not opened. A practice that changes its clearinghouse therefore keeps its
//! rules for claims, its ledger and the way it posts payments, because none of that was ever on the
//! other side.

#![expect(missing_docs, reason = "most fields are their own name")]

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Feature,
    config::config,
    seam::{LARGEST_EXACT, fetch, seam},
};

seam! {
    /// What a clearinghouse does.
    ///
    /// Remittances and acknowledgements are fetched, also from a partner that would rather send
    /// them. After an outage, fetching can be done again, and what was sent in the meantime cannot.
    pub trait Clearinghouse: ClearinghouseConfig, "1.0.0";
    features: Eligibility, Remittance, Acknowledgement, Attachments;
    "submitClaim": SubmitClaim => SubmissionReceipt;
    "checkEligibility": CheckEligibility => EligibilityResponse,
        needs |_| Some(Feature::Eligibility);
    "fetchRemittances": FetchRemittances => RemittanceBatch, needs |_| Some(Feature::Remittance);
    "fetchAcknowledgements": FetchAcknowledgements => AcknowledgementBatch,
        needs |_| Some(Feature::Acknowledgement);
}

config! {
    /// Sets up a clearinghouse. The ids of submitter and receiver name the two sides in an
    /// envelope. They are no secret, and what is one is behind `credential_ref`.
    pub struct ClearinghouseConfig {
        #[schemars(length(min = 1, max = 64))]
        pub submitter_id: String,
        #[schemars(length(min = 1, max = 64))]
        pub receiver_id: String,
        /// Marks what is sent as a test, so that no payer ever takes a trial run for a claim.
        pub test_mode: bool,
    }
}

/// Sends a claim.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitClaim {
    /// The 837P envelope. Nothing here reads it.
    #[schemars(length(min = 1))]
    pub edi837p: String,
    pub meta: ClaimMeta,
}

/// What a clearinghouse is told about a claim next to the envelope.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaimMeta {
    #[schemars(length(min = 1, max = 128))]
    pub claim_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub payer_id: String,
    /// Our own number for the claim. Every answer repeats it, so nobody has to guess what belongs
    /// to what.
    #[schemars(length(min = 1, max = 38))]
    pub patient_control_number: String,
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub total_charged_minor_units: i64,
    /// The submission that this one corrects or takes back, when it does.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub replaces_submission_ref: Option<String>,
}

/// The clearinghouse has the claim.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmissionReceipt {
    #[schemars(length(min = 1, max = 128))]
    pub submission_ref: String,
    pub accepted_at: Instant,
    /// How many claims were in the envelope. It is one for now, and an envelope can hold more.
    #[schemars(range(min = 1))]
    pub claim_count: i32,
}

/// Asks a payer whether somebody is covered.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckEligibility {
    /// The 270 envelope.
    #[schemars(length(min = 1))]
    pub edi270: String,
}

/// What the payer says.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EligibilityResponse {
    /// The 271 envelope.
    #[schemars(length(min = 1))]
    pub edi271: String,
    pub checked_at: Instant,
    /// What the clearinghouse calls this check, for whoever has to ask it about one.
    #[schemars(length(min = 1, max = 128))]
    pub trace_ref: String,
}

fetch! {
    /// Fetches what payers have paid.
    pub struct FetchRemittances, 500
}

/// What payers have paid.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemittanceBatch {
    pub files: Vec<RemittanceFile>,
}

/// One payment by a payer, and what it is for.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemittanceFile {
    #[schemars(length(min = 1, max = 128))]
    pub remittance_ref: String,
    /// The 835 envelope. Posting it is up to us, in our ledger.
    #[schemars(length(min = 1))]
    pub edi835: String,
    pub received_at: Instant,
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub total_paid_minor_units: i64,
    #[schemars(length(min = 1, max = 128))]
    pub payer_id: String,
}

fetch! {
    /// Fetches what became of claims that were sent.
    pub struct FetchAcknowledgements, 500
}

/// What became of claims that were sent.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcknowledgementBatch {
    pub acknowledgements: Vec<Acknowledgement>,
}

/// What somebody on the way to the payer said about a claim.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Acknowledgement {
    #[schemars(length(min = 1, max = 128))]
    pub acknowledgement_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub submission_ref: String,
    pub level: AcknowledgementLevel,
    pub status: AcknowledgementStatus,
    pub received_at: Instant,
    /// Why it was rejected, in the code of whoever did.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: Option<String>,
}

/// What an acknowledgement is about.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum AcknowledgementLevel {
    /// Whether the envelope could be read.
    #[serde(rename = "999")]
    Syntax,
    /// What the payer does with the claim in it.
    #[serde(rename = "277")]
    ClaimStatus,
}

/// What an acknowledgement says.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AcknowledgementStatus {
    Accepted,
    Rejected,
    Pending,
}
