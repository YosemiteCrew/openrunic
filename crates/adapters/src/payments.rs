//! Payments by patients: a card is asked for an amount, charged, refunded, and kept for a plan.
//!
//! No operation takes the number of a card. The processor has its own field for that on the page,
//! and what reaches us is a reference. So the digits that would make a practice answerable for card
//! data never enter the application, and an adapter that wants them does not belong at this seam.
//!
//! A card that is declined is an answer and not an error. The call did what it should, and whoever
//! is at the desk needs the code to know what to ask for next.
//!
//! Amounts are in the smallest unit of the currency, and whole. No partner can bring a rounding
//! error into the ledger that way.

#![expect(missing_docs, reason = "most fields are their own name")]

use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Feature,
    config::config,
    seam::{LARGEST_EXACT, seam},
};

seam! {
    /// What a card processor does.
    pub trait Payments: PaymentsConfig, "1.0.0";
    features: CardOnFile, PaymentPlans, Refunds, CardPresent;
    "authorize": Authorize => AuthorizationResult;
    "capture": Capture => CaptureResult;
    "refund": Refund => RefundResult, needs |_| Some(Feature::Refunds);
    "storeCardOnFile": StoreCardOnFile => StoredCard, needs |_| Some(Feature::CardOnFile);
    "createPaymentPlan": CreatePaymentPlan => PaymentPlan, needs |_| Some(Feature::PaymentPlans);
}

config! {
    /// Sets up a card processor.
    pub struct PaymentsConfig {
        #[schemars(length(min = 1, max = 64))]
        pub merchant_id: String,
        /// What the merchant account is kept in, as a code of ISO 4217.
        #[schemars(length(equal = 3))]
        pub currency: String,
    }
}

/// Asks whether a card is good for an amount, and holds it.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Authorize {
    /// The same for every attempt at the same thing, so that the second one does nothing twice. It
    /// is not optional, because it is after a timeout that somebody tries again, and this is money.
    #[schemars(length(min = 8, max = 128))]
    pub idempotency_key: String,
    #[schemars(range(min = 1, max = LARGEST_EXACT))]
    pub amount_minor_units: i64,
    /// A code of ISO 4217.
    #[schemars(length(equal = 3))]
    pub currency: String,
    /// What the processor calls the card. It is never the number of it.
    #[schemars(length(min = 1, max = 128))]
    pub card_reference: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub patient_ref: Option<String>,
    /// What the statement of the card says it was for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 22))]
    pub descriptor_code: Option<String>,
}

/// Whether the card is good for the amount.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthorizationResult {
    #[schemars(length(min = 1, max = 128))]
    pub authorization_ref: String,
    pub status: AuthorizationStatus,
    /// Why it was declined, in the processor's own code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub decline_code: Option<String>,
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub amount_minor_units: i64,
    #[schemars(length(equal = 3))]
    pub currency: String,
    pub authorized_at: Instant,
}

/// What a processor says about a card.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorizationStatus {
    Authorized,
    Declined,
}

/// Takes what was authorised.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capture {
    #[schemars(length(min = 1, max = 128))]
    pub authorization_ref: String,
    /// It can be less than was authorised, when something was taken off the bill in between.
    #[schemars(range(min = 1, max = LARGEST_EXACT))]
    pub amount_minor_units: i64,
    #[schemars(length(min = 8, max = 128))]
    pub idempotency_key: String,
}

/// A payment.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureResult {
    #[schemars(length(min = 1, max = 128))]
    pub payment_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub authorization_ref: String,
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub amount_minor_units: i64,
    #[schemars(length(equal = 3))]
    pub currency: String,
    pub captured_at: Instant,
}

/// Gives back a payment, or part of one.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Refund {
    #[schemars(length(min = 1, max = 128))]
    pub payment_ref: String,
    #[schemars(range(min = 1, max = LARGEST_EXACT))]
    pub amount_minor_units: i64,
    #[schemars(length(min = 8, max = 128))]
    pub idempotency_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: Option<String>,
}

/// What was given back.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefundResult {
    #[schemars(length(min = 1, max = 128))]
    pub refund_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub payment_ref: String,
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub amount_minor_units: i64,
    #[schemars(length(equal = 3))]
    pub currency: String,
    pub refunded_at: Instant,
}

/// Has the processor keep a card.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreCardOnFile {
    #[schemars(length(min = 1, max = 128))]
    pub patient_ref: String,
    /// What the processor's field returned. It is good for one use.
    #[schemars(length(min = 1, max = 128))]
    pub card_reference: String,
    /// The record of the patient agreeing to it. It is kept here, and whoever calls has made sure
    /// of it.
    #[schemars(length(min = 1, max = 128))]
    pub consent_ref: String,
}

/// A card that the processor keeps.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoredCard {
    #[schemars(length(min = 1, max = 128))]
    pub card_on_file_ref: String,
    /// The card's network, for showing and never for deciding anything.
    #[schemars(length(min = 1, max = 32))]
    pub brand_code: String,
    /// The last four digits. No others may exist on our side.
    #[schemars(regex(pattern = r"^[0-9]{4}$"))]
    pub last4: String,
    #[schemars(range(min = 1, max = 12))]
    pub expiry_month: i32,
    #[schemars(range(min = 2000, max = 2100))]
    pub expiry_year: i32,
    pub stored_at: Instant,
}

/// Has the processor charge a card that it keeps, month after month.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreatePaymentPlan {
    #[schemars(length(min = 1, max = 128))]
    pub patient_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub card_on_file_ref: String,
    #[schemars(range(min = 1, max = LARGEST_EXACT))]
    pub total_minor_units: i64,
    #[schemars(range(min = 1, max = LARGEST_EXACT))]
    pub installment_minor_units: i64,
    #[schemars(range(min = 1, max = 60))]
    pub installments: i32,
    /// The day of the first charge. At what time is up to the processor.
    pub first_charge_on: Day,
}

/// A plan, and how much of it is left.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PaymentPlan {
    #[schemars(length(min = 1, max = 128))]
    pub plan_ref: String,
    pub status: PaymentPlanStatus,
    #[schemars(range(min = 0, max = LARGEST_EXACT))]
    pub remaining_minor_units: i64,
    #[schemars(range(min = 0))]
    pub installments_remaining: i32,
    pub next_charge_on: Day,
    pub created_at: Instant,
}

/// What has become of a plan.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentPlanStatus {
    Active,
    Completed,
    Cancelled,
}
