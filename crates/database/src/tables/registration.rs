//! Who the patients are, who speaks for them, who pays for them, and the papers they bring.

use chrono::NaiveDate;
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Record sensitivity class. Drives the policy layer's clearance checks
/// (behavioural health, substance use, minor-confidential records).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SensitivityClass {
    Normal,
    Restricted,
    VeryRestricted,
}

/// FHIR R4 administrative gender, a closed value set. Gender identity is a
/// coded concept and lives in `Patient.genderIdentityCode` as a string.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdministrativeGender {
    Female,
    Male,
    Other,
    Unknown,
}

/// Slim patient core. Custom demographics live in a FormSubmission bound to the
/// patient, never in extra columns here and never in an EAV table. The primary
/// address and contact points are inline because every screen needs them;
/// address history becomes a satellite table when history is actually built.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Patient {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// Human-facing medical record number. Unique per organisation.
    pub mrn: String,
    pub primary_facility_id: Option<Uuid>,
    pub given_name: String,
    pub middle_name: Option<String>,
    pub family_name: String,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub preferred_name: Option<String>,
    pub birth_date: NaiveDate,
    pub deceased_at: Option<Instant>,
    pub sex_at_birth: AdministrativeGender,
    /// Coded gender identity (SNOMED CT / US Core value set), so a string.
    pub gender_identity_code: Option<String>,
    pub pronouns: Option<String>,
    /// OMB race and ethnicity codes; repeating by definition.
    #[serde(deserialize_with = "super::list")]
    pub race_codes: Vec<String>,
    #[serde(deserialize_with = "super::list")]
    pub ethnicity_codes: Vec<String>,
    pub language_code: String,
    pub marital_status_code: Option<String>,
    pub email: Option<String>,
    pub phone_mobile: Option<String>,
    pub phone_home: Option<String>,
    pub address_line1: Option<String>,
    pub address_line2: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub postal_code: Option<String>,
    pub country: String,
    pub sensitivity_class: SensitivityClass,
    pub portal_enabled: bool,
    pub active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// FHIR R4 identifier use, a closed value set.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IdentifierUse {
    Usual,
    Official,
    Temp,
    Secondary,
    Old,
}

/// Every identifier that is not the MRN: SSN, driving licence, payer member id,
/// an external EHR's patient id after a migration.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PatientIdentifier {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    pub r#use: IdentifierUse,
    /// Namespace URI, e.g. `http://hl7.org/fhir/sid/us-ssn`. Coded, so a string.
    pub system: String,
    pub value: String,
    /// HL7 v2-0203 identifier type code, e.g. "MR", "SS", "DL". Coded.
    pub type_code: Option<String>,
    pub assigner: Option<String>,
    pub period_start: Option<Instant>,
    pub period_end: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// FHIR RelatedPerson: guardians, emergency contacts, portal proxies.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedPerson {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    /// HL7 v3 RoleCode relationship, e.g. "MTH", "GUARD". Coded, so a string.
    pub relationship_code: String,
    pub relationship_text: Option<String>,
    pub given_name: String,
    pub family_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address_line1: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub postal_code: Option<String>,
    pub country: String,
    pub is_guardian: bool,
    pub is_emergency_contact: bool,
    pub is_portal_proxy: bool,
    pub active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// An insurance company. X12 payer administration lives here.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Payer {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    /// Trading-partner payer id used in the 837 NM109. Coded, so a string.
    pub x12_payer_id: Option<String>,
    /// 837 SBR09 claim filing indicator, e.g. "MC", "CI". Coded.
    pub claim_filing_code: Option<String>,
    pub eligibility_payer_id: Option<String>,
    pub address_line1: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub postal_code: Option<String>,
    pub country: String,
    pub phone: Option<String>,
    pub active: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// Coordination-of-benefits position. Three slots means three Coverage rows.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CoverageRank {
    Primary,
    Secondary,
    Tertiary,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CoverageStatus {
    Draft,
    Active,
    Cancelled,
    EnteredInError,
}

/// One insurance policy in one coordination-of-benefits slot.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coverage {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    pub payer_id: Uuid,
    pub rank: CoverageRank,
    pub status: CoverageStatus,
    pub member_id: String,
    pub group_number: Option<String>,
    pub plan_name: Option<String>,
    /// What the patient is to the subscriber, in the codes FHIR has for that,
    /// e.g. "self", "spouse", "child". Coded.
    pub subscriber_relationship_code: String,
    pub subscriber_given_name: Option<String>,
    pub subscriber_family_name: Option<String>,
    pub subscriber_birth_date: Option<NaiveDate>,
    pub effective_from: Option<NaiveDate>,
    pub effective_to: Option<NaiveDate>,
    pub copay_cents: Option<i32>,
    pub deductible_cents: Option<i32>,
    pub accept_assignment: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DocumentSource {
    Upload,
    Scan,
    Fax,
    Generated,
    Portal,
    Interface,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DocumentStatus {
    Inbox,
    Filed,
    Superseded,
    EnteredInError,
}

/// Any stored binary: uploads, scans, inbound faxes, generated PDFs. Inbound
/// faxes land with status INBOX and are triaged through a Task.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, sha256`: answers "have these exact bytes arrived before", which is what stops a
///   fax received twice becoming two documents in one chart.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub encounter_id: Option<Uuid>,
    /// Document category code (LOINC document type where one exists). Coded.
    pub category: String,
    pub title: String,
    /// Object-storage key. Bytes never live in Postgres.
    pub storage_key: String,
    pub content_type: String,
    pub sha256: String,
    pub byte_size: i32,
    pub source: DocumentSource,
    pub status: DocumentStatus,
    pub sensitivity_class: SensitivityClass,
    pub received_at: Instant,
    pub filed_at: Option<Instant>,
    pub filed_by_id: Option<Uuid>,
    /// The document that replaced this one. Set when status becomes SUPERSEDED,
    /// because a status saying something replaced this is not much use without
    /// saying what.
    pub superseded_by_id: Option<Uuid>,
    /// Why this was marked ENTERED_IN_ERROR. Somebody will ask, and the audit
    /// trail records who and when but not what they saw.
    pub error_reason: Option<String>,
    pub expires_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}
