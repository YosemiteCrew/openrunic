//! Addresses: whether a statement will arrive at what a patient typed.
//!
//! No other seam is as small and pays for itself as plainly. An address that cannot be reached
//! becomes a statement that is returned, a debt that is written off, and a patient who thinks that
//! no bill ever came.
//!
//! The partner proposes and never corrects. What it would write comes back next to its verdict, and
//! a person decides whether the record changes.

#![expect(missing_docs, reason = "most fields are their own name")]

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Feature, config::config, seam::seam};

seam! {
    /// What a vendor that checks addresses does.
    pub trait AddressVerify: AddressVerifyConfig, "1.0.0";
    features: Suggestions, Geocode, DeliveryPoint;
    "verifyAddress": VerifyAddress => AddressVerificationResult;
    "suggestAddresses": SuggestAddresses => AddressSuggestions,
        needs |_| Some(Feature::Suggestions);
}

config! {
    /// Sets up a vendor that checks addresses.
    pub struct AddressVerifyConfig {
        /// The country of an address that does not name one, as a two-letter code of ISO 3166-1.
        #[schemars(length(equal = 2))]
        pub default_country_code: String,
    }
}

/// An address.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostalAddress {
    #[schemars(length(min = 1, max = 128))]
    pub line1: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub line2: Option<String>,
    #[schemars(length(min = 1, max = 64))]
    pub city: String,
    /// The name or the code of whatever a country is divided into. Every country has its own, so it
    /// is not a closed list.
    #[schemars(length(min = 1, max = 64))]
    pub state: String,
    #[schemars(length(min = 1, max = 16))]
    pub postal_code: String,
    /// A two-letter code of ISO 3166-1.
    #[schemars(length(equal = 2))]
    pub country_code: String,
}

/// Asks whether post arrives at an address.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub struct VerifyAddress(pub PostalAddress);

/// Whether it does.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddressVerificationResult {
    pub status: AddressVerificationStatus,
    /// The address as the post would write it. There is none when the partner could not place it,
    /// and then there is nothing that could go into the record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normalized: Option<PostalAddress>,
    /// The carrier's code for the door, from a vendor with [`Feature::DeliveryPoint`].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub delivery_point_code: Option<String>,
    /// Where it is, from a vendor with [`Feature::Geocode`].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -90, max = 90))]
    pub latitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = -180, max = 180))]
    pub longitude: Option<f64>,
}

/// What a partner thinks of an address. Post arrives at a corrected one when it is written another
/// way, so somebody has to be asked about it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressVerificationStatus {
    Verified,
    Corrected,
    Unverifiable,
}

/// Asks which addresses begin like this.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestAddresses {
    /// What has been typed so far.
    #[schemars(length(min = 1, max = 256))]
    pub query: String,
    #[schemars(length(equal = 2))]
    pub country_code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 20))]
    pub limit: Option<i32>,
}

/// Addresses that begin like it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddressSuggestions {
    pub suggestions: Vec<AddressSuggestion>,
}

/// An address that somebody may mean.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddressSuggestion {
    /// What the partner calls it, when it can be asked about it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub suggestion_ref: Option<String>,
    pub address: PostalAddress,
    /// How sure the partner is, from 0 to 1. A list is sorted by this and by nothing of its own.
    #[schemars(range(min = 0, max = 1))]
    pub score: f64,
}
