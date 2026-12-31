//! Prescriptions to a pharmacy: a finished one goes out, and what became of it comes back.
//!
//! This is much less than prescribing. Choosing the drug, checking what it interacts with and
//! writing the directions happen in openrunic, because a practice has to be able to trust and to
//! check them. What passes here is an order that is complete, and what the network says about its
//! delivery. That is the one part that a network is better at.

#![expect(missing_docs, reason = "most fields are their own name")]

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Feature,
    config::config,
    seam::{LARGEST_EXACT, seam},
};

seam! {
    /// What a prescription network does.
    pub trait Erx: ErxConfig, "1.0.0";
    features: Epcs, Cancel, Formulary;
    "transmitPrescription": TransmitPrescription => TransmissionReceipt,
        needs |prescription| prescription.controlled_schedule.as_ref().map(|_| Feature::Epcs);
    "checkFormulary": CheckFormulary => FormularyResult, needs |_| Some(Feature::Formulary);
    "getTransmissionStatus": GetTransmissionStatus => TransmissionStatusReport;
    "cancelPrescription": CancelPrescription => CancelPrescriptionResult,
        needs |_| Some(Feature::Cancel);
}

config! {
    /// Sets up a prescription network.
    pub struct ErxConfig {
        #[schemars(length(min = 1, max = 64))]
        pub network_account_id: String,
        /// Whether this practice is enrolled to prescribe controlled substances. That the network
        /// can carry them is another matter, and a practice that is not enrolled has to be able to
        /// say so.
        pub epcs: bool,
    }
}

/// How far a prescription has got. It goes no further once it is filled, cancelled or rejected.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PrescriptionTransmissionStatus {
    Queued,
    Transmitted,
    Filled,
    CancelRequested,
    Cancelled,
    Rejected,
}

/// Sends a prescription.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransmitPrescription {
    /// Our own id. The network repeats it, so that a callback needs no table to be matched.
    #[schemars(length(min = 1, max = 128))]
    pub prescription_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub patient_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub prescriber_ref: String,
    /// The pharmacy that the prescriber chose from the directory.
    #[schemars(length(min = 1, max = 128))]
    pub pharmacy_ref: String,
    #[schemars(length(min = 1, max = 64))]
    pub drug_code: String,
    #[schemars(length(min = 1, max = 128))]
    pub drug_code_system: String,
    /// What the chart calls the drug. The pharmacy hands out what the code says, and with the name beside it somebody there can
    /// see when the two are not the same.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// The directions as a sentence. In parts they stay in the chart, because a network would make
    /// a sentence of them anyway.
    #[schemars(length(min = 1, max = 1000))]
    pub sig_text: String,
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub quantity: f64,
    #[schemars(length(min = 1, max = 32))]
    pub quantity_unit: String,
    #[schemars(range(min = 0, max = 99))]
    pub refills: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 365))]
    pub days_supply: Option<i32>,
    pub dispense_as_written: bool,
    /// The schedule of a controlled substance. Every jurisdiction has its own, so it is not a
    /// closed list. Only a vendor with [`Feature::Epcs`] can send one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 8))]
    pub controlled_schedule: Option<String>,
    pub written_at: Instant,
}

/// What the network says to a prescription. It has it, unless the status is `rejected`.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransmissionReceipt {
    /// What the network calls it. Whatever is asked about it later is asked by this name.
    #[schemars(length(min = 1, max = 128))]
    pub transmission_ref: String,
    pub status: PrescriptionTransmissionStatus,
    pub accepted_at: Instant,
}

/// Asks whether a patient's plan pays for a drug.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckFormulary {
    #[schemars(length(min = 1, max = 128))]
    pub patient_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub coverage_ref: String,
    #[schemars(length(min = 1, max = 64))]
    pub drug_code: String,
    #[schemars(length(min = 1, max = 128))]
    pub drug_code_system: String,
}

/// What a plan says about a drug.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormularyResult {
    pub status: FormularyStatus,
    /// Many plans do not publish it, so nothing is wrong when it is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 9))]
    pub tier: Option<i32>,
    pub prior_auth_required: bool,
    /// What the patient pays, when the plan is precise enough to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub copay_minor_units: Option<i64>,
    pub alternatives: Vec<FormularyAlternative>,
}

/// Whether a drug is on the list of a plan.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FormularyStatus {
    OnFormulary,
    OffFormulary,
    Unknown,
}

/// A drug that the plan would rather pay for.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormularyAlternative {
    #[schemars(length(min = 1, max = 64))]
    pub drug_code: String,
    #[schemars(length(min = 1, max = 128))]
    pub drug_code_system: String,
    #[schemars(length(min = 1, max = 256))]
    pub display: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 9))]
    pub tier: Option<i32>,
}

/// Asks how far a prescription has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetTransmissionStatus {
    #[schemars(length(min = 1, max = 128))]
    pub transmission_ref: String,
}

/// How far a prescription has got, and how it got there.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransmissionStatusReport {
    #[schemars(length(min = 1, max = 128))]
    pub transmission_ref: String,
    pub status: PrescriptionTransmissionStatus,
    pub updated_at: Instant,
    /// Every status that the network reported. The oldest is first, so that an audit can follow it.
    pub history: Vec<TransmissionEvent>,
}

/// A status that a prescription had, and since when.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransmissionEvent {
    pub status: PrescriptionTransmissionStatus,
    pub at: Instant,
}

/// Takes a prescription back. Where the network cannot do that, somebody has to telephone the
/// pharmacy.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelPrescription {
    #[schemars(length(min = 1, max = 128))]
    pub transmission_ref: String,
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: String,
}

/// What came of taking a prescription back. Only `cancelled` means that it is not going to be
/// filled.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelPrescriptionResult {
    #[schemars(length(min = 1, max = 128))]
    pub transmission_ref: String,
    pub status: PrescriptionTransmissionStatus,
    pub requested_at: Instant,
}
