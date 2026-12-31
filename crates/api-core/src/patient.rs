//! What can be said about a patient who is registered, and within which limits.
//!
//! The desk registers patients, and other programs send them as FHIR. Both end up in the same columns and
//! have to keep to the same limits, and no group of routes depends on another, so they are here.

use openrunic_database::tables::registration::{AdministrativeGender, SensitivityClass};
use openrunic_schema::{Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Somebody to register. What is not given gets the value the table has for it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPatient {
    /// The number of the chart. No other patient of the practice has it, and it never changes.
    #[schemars(length(min = 1, max = 32))]
    pub mrn: String,
    /// The given name.
    #[schemars(length(min = 1, max = 128))]
    pub given_name: String,
    /// The family name.
    #[schemars(length(min = 1, max = 128))]
    pub family_name: String,
    /// The date of birth.
    pub birth_date: Day,
    /// Everything that can be told later.
    #[serde(flatten)]
    pub details: PatientDetails,
}

impl Rules for NewPatient {}

/// An address, of a person or of a facility.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddressDetails {
    /// The first line of the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub address_line1: Option<String>,
    /// The second line of the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub address_line2: Option<String>,
    /// The city.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub city: Option<String>,
    /// The state.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub state: Option<String>,
    /// The postal code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 16))]
    pub postal_code: Option<String>,
    /// The country, in two letters. It is the United States unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(equal = 2))]
    pub country: Option<String>,
}

/// What there may be to say about a patient besides the name and the date of birth.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientDetails {
    /// The site that looks after the registration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_facility_id: Option<Uuid>,
    /// The middle name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub middle_name: Option<String>,
    /// What comes before the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 16))]
    pub prefix: Option<String>,
    /// What comes after the name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 16))]
    pub suffix: Option<String>,
    /// What they want to be called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub preferred_name: Option<String>,
    /// When they died. Midnight in UTC says that only the day is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deceased_at: Option<Instant>,
    /// The sex that was recorded at birth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex_at_birth: Option<AdministrativeGender>,
    /// The code of their gender identity.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub gender_identity_code: Option<String>,
    /// Their pronouns.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub pronouns: Option<String>,
    /// The codes of the races they named.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(length(min = 1, max = 64)))]
    pub race_codes: Option<Vec<String>>,
    /// The codes of the ethnicities they named.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(length(min = 1, max = 64)))]
    pub ethnicity_codes: Option<Vec<String>>,
    /// The language they want to be spoken to in, such as `es`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 2, max = 16))]
    pub language_code: Option<String>,
    /// The code of their marital status.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub marital_status_code: Option<String>,
    /// The address for mail.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(email, length(max = 320))]
    pub email: Option<String>,
    /// The number of the mobile phone.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 3, max = 32))]
    pub phone_mobile: Option<String>,
    /// The number at home.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 3, max = 32))]
    pub phone_home: Option<String>,
    /// Where they live.
    #[serde(flatten)]
    pub address: AddressDetails,
    /// How closely the chart is guarded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sensitivity_class: Option<SensitivityClass>,
    /// Whether they may use the portal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portal_enabled: Option<bool>,
    /// Whether the chart is in use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}
