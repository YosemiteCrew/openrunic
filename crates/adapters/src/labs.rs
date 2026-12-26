//! Tests by a laboratory: an order goes out, and results come back.
//!
//! A result arrives here as observations and not as the message that the laboratory sent. All of
//! them write the same standard and no two write it alike, and to translate that is what an adapter
//! is for. Whoever reads results gets the same shape from every laboratory, and so there is one
//! flowsheet, one inbox with the abnormal ones on top, and one way to sign them off.

#![expect(missing_docs, reason = "most fields are their own name")]

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Feature,
    config::config,
    seam::{fetch, seam},
};

seam! {
    /// What a laboratory does.
    pub trait Labs: LabsConfig, "1.0.0";
    features: Aoe, Cancel, PdfReport, Reflex;
    "placeOrder": PlaceOrder => OrderReceipt;
    "cancelOrder": CancelOrder => CancelOrderResult, needs |_| Some(Feature::Cancel);
    "fetchResults": FetchResults => ResultBatch;
    "getOrderStatus": GetOrderStatus => OrderStatusReport;
}

config! {
    /// Sets up a laboratory.
    pub struct LabsConfig {
        /// The practice's account with the laboratory.
        #[schemars(length(min = 1, max = 64))]
        pub account_number: String,
        /// The edition of the laboratory's catalogue that ours was made from. When the laboratory
        /// has another one, ours has to be imported again.
        #[schemars(length(min = 1, max = 32))]
        pub compendium_version: String,
    }
}

/// How far an order has got.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabOrderStatus {
    Received,
    InTransit,
    InProgress,
    Resulted,
    Cancelled,
}

/// How a value compares with what is usual.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AbnormalFlag {
    Normal,
    Low,
    High,
    CriticalLow,
    CriticalHigh,
}

/// Orders a test.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaceOrder {
    /// Our own id. The laboratory repeats it, so nobody has to guess which order a result is for.
    #[schemars(length(min = 1, max = 128))]
    pub order_id: String,
    #[schemars(length(min = 1, max = 128))]
    pub patient_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub ordering_provider_ref: String,
    #[schemars(length(min = 1, max = 64))]
    pub test_code: String,
    #[schemars(length(min = 1, max = 128))]
    pub test_code_system: String,
    pub priority: LabOrderPriority,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub specimen_type_code: Option<String>,
    /// The diagnoses that make the test necessary.
    #[schemars(inner(length(min = 1, max = 16)))]
    pub reason_codes: Vec<String>,
    /// What the laboratory wants to know about the patient before it starts.
    pub aoe_answers: Vec<AoeAnswer>,
    pub requested_at: Instant,
}

/// How soon a result is needed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabOrderPriority {
    Routine,
    Urgent,
    Stat,
}

/// The answer to a question that a laboratory asks with an order.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AoeAnswer {
    #[schemars(length(min = 1, max = 64))]
    pub question_code: String,
    #[schemars(length(min = 1, max = 512))]
    pub answer: String,
}

/// The laboratory has the order.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrderReceipt {
    #[schemars(length(min = 1, max = 128))]
    pub order_ref: String,
    /// It is on the paper that the patient takes along to have blood drawn.
    #[schemars(length(min = 1, max = 64))]
    pub requisition_number: String,
    pub status: LabOrderStatus,
    pub accepted_at: Instant,
}

/// Takes an order back. Some laboratories accept that on the telephone only.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelOrder {
    #[schemars(length(min = 1, max = 128))]
    pub order_ref: String,
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: String,
}

/// What came of taking an order back.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelOrderResult {
    #[schemars(length(min = 1, max = 128))]
    pub order_ref: String,
    pub status: LabOrderStatus,
    pub cancelled_at: Instant,
}

/// Asks how far an order has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetOrderStatus {
    #[schemars(length(min = 1, max = 128))]
    pub order_ref: String,
}

/// How far an order has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrderStatusReport {
    #[schemars(length(min = 1, max = 128))]
    pub order_ref: String,
    pub status: LabOrderStatus,
    pub updated_at: Instant,
    /// When the sample was taken. The report on orders that are still open is made from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collected_at: Option<Instant>,
}

fetch! {
    /// Fetches results.
    pub struct FetchResults, 500
}

/// Results that are there.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResultBatch {
    pub results: Vec<LabResult>,
}

/// What a laboratory found.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabResult {
    #[schemars(length(min = 1, max = 128))]
    pub result_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub order_ref: String,
    pub status: LabResultStatus,
    pub reported_at: Instant,
    /// Whether any of the observations is out of the ordinary, so that an inbox can sort by it
    /// without looking into them.
    pub abnormal: bool,
    pub observations: Vec<LabObservation>,
}

/// Whether a result can still change.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabResultStatus {
    Preliminary,
    Final,
    /// It replaces a value that somebody may have acted on already.
    Corrected,
}

/// One value.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LabObservation {
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    #[schemars(length(min = 1, max = 128))]
    pub code_system: String,
    #[schemars(length(min = 1, max = 256))]
    pub display: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_number: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 1000))]
    pub value_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reference_range: Option<String>,
    pub flag: AbnormalFlag,
}
