//! Faxes, which healthcare still runs on.
//!
//! A document is passed on by reference and never as its bytes. The vendor fetches it from where it
//! is stored, with a reference that is signed and soon expires. That keeps a scanned chart out of
//! whatever is handed from function to function on the way, and with that out of every trace, every
//! queue and every record of a call.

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
    /// What a fax vendor does.
    pub trait Fax: FaxConfig, "1.0.0";
    features: Inbound, CoverPage, StatusCallback;
    "sendFax": SendFax => FaxReceipt,
        needs |fax| fax.cover_note.as_ref().map(|_| Feature::CoverPage);
    "getFaxStatus": GetFaxStatus => FaxStatusReport;
    "fetchInboundFaxes": FetchInboundFaxes => InboundFaxBatch, needs |_| Some(Feature::Inbound);
}

config! {
    /// Sets up a fax vendor.
    pub struct FaxConfig {
        /// The number that our faxes come from, in the form of E.164.
        #[schemars(length(min = 4, max = 20))]
        pub caller_number: String,
        /// The number that faxes to us arrive at. It is of use with [`Feature::Inbound`] only.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(length(min = 4, max = 20))]
        pub inbound_number: Option<String>,
    }
}

/// How far a fax has got. One that failed was already tried again by the vendor.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FaxStatus {
    Queued,
    Sending,
    Delivered,
    Failed,
}

/// Sends a fax.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendFax {
    /// The same for every attempt at the same thing, so that the second one does nothing twice.
    #[schemars(length(min = 8, max = 128))]
    pub idempotency_key: String,
    /// In the form of E.164.
    #[schemars(length(min = 4, max = 20))]
    pub to_number: String,
    /// Where the vendor fetches the document. The adapter does not read it.
    #[schemars(length(min = 1, max = 128))]
    pub document_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub content_type: String,
    #[schemars(range(min = 1, max = 500))]
    pub page_count: i32,
    /// What the page in front says. Only a vendor with [`Feature::CoverPage`] has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub cover_note: Option<String>,
}

/// The vendor has the fax.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaxReceipt {
    #[schemars(length(min = 1, max = 128))]
    pub fax_ref: String,
    pub status: FaxStatus,
    #[schemars(range(min = 1))]
    pub page_count: i32,
    pub queued_at: Instant,
}

/// Asks how far a fax has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GetFaxStatus {
    #[schemars(length(min = 1, max = 128))]
    pub fax_ref: String,
}

/// How far a fax has got.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaxStatusReport {
    #[schemars(length(min = 1, max = 128))]
    pub fax_ref: String,
    pub status: FaxStatus,
    /// How often the vendor has tried. A line that is busy a few times has not failed yet.
    #[schemars(range(min = 0))]
    pub attempts: i32,
    pub updated_at: Instant,
    /// Why it failed. It is a code, so that a busy line can be tried again and a number that nobody
    /// answers can be brought to somebody.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub failure_code: Option<String>,
}

fetch! {
    /// Fetches the faxes that have arrived.
    pub struct FetchInboundFaxes, 200
}

/// Faxes that have arrived.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InboundFaxBatch {
    pub faxes: Vec<InboundFax>,
}

/// A fax that has arrived.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InboundFax {
    #[schemars(length(min = 1, max = 128))]
    pub fax_ref: String,
    #[schemars(length(min = 1, max = 20))]
    pub from_number: String,
    pub received_at: Instant,
    #[schemars(range(min = 1))]
    pub page_count: i32,
    /// Where the vendor put the document, for somebody to file it.
    #[schemars(length(min = 1, max = 128))]
    pub document_ref: String,
    #[schemars(length(min = 1, max = 128))]
    pub content_type: String,
}
