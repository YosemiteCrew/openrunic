//! Code systems, consent, and who looked at what.

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// The bring-your-own terminology cache. Openrunic ships no code content:
/// ICD-10-CM, CPT, LOINC, SNOMED CT and RxNorm all carry their own licences,
/// so each deployment loads only what it is licensed for. Clinical tables store
/// the raw code plus its system and resolve display text through here when it
/// is available, which means a missing code set degrades display, never data.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminologyCode {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// Canonical system URI, e.g. `http://loinc.org`. Deliberately a string and
    /// not an enum: a new system must be loadable without a migration.
    pub system: String,
    pub code: String,
    pub display: String,
    /// Empty string rather than NULL so it participates in the unique key.
    pub version: String,
    pub parent_code: Option<String>,
    pub is_active: bool,
    pub properties: Option<Value>,
}

/// A named set of codes, as the deployment defined it.
///
/// Quality measures name the value sets they read by canonical URL and this is
/// where a deployment says what is in one. The rows are definitions, not
/// expansions: the codes themselves live in "TerminologyCode", and storing a
/// resolved list here would go stale the moment a code system release was
/// loaded and would give one value set two answers.
///
/// NOTHING SHIPS IN THIS TABLE. The measure specifications are public; the code
/// lists behind them are licensed content this project does not redistribute.
/// A deployment obtains them under whatever licence applies to it and loads them
/// here, exactly as it does code systems: see `openrunic-terminology`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueSet {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// Canonical identifier. What a measure names, and what a caller passes.
    pub url: String,
    pub name: Option<String>,
    pub description: Option<String>,
    /// Include and exclude rules, in the shape `openrunic-terminology` reads. JSON
    /// because the shape is that crate's to define, and a column per rule field
    /// would have to migrate every time it gained one.
    pub definition: Value,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConsentStatus {
    Proposed,
    Active,
    Rejected,
    Revoked,
    Expired,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConsentScope {
    Treatment,
    PortalAccess,
    InformationSharing,
    Research,
    Communication,
    Financial,
}

/// A recorded consent or authorization: treatment consent, portal access,
/// information sharing, research participation, communication preferences.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentGrant {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub scope: ConsentScope,
    pub status: ConsentStatus,
    /// Set when a related person granted it on the patient's behalf.
    pub related_person_id: Option<Uuid>,
    /// Signed paper or generated PDF backing the grant.
    pub document_id: Option<Uuid>,
    /// Portal consent forms are FormSubmissions.
    pub form_submission_id: Option<Uuid>,
    pub policy_text: Option<String>,
    pub effective_from: Instant,
    pub effective_to: Option<Instant>,
    pub revoked_at: Option<Instant>,
    pub revoked_reason: Option<String>,
    pub recorded_by_id: Option<Uuid>,
}

/// Deliberate access to a chart the reader has no relationship with.
///
/// Break-glass is a clinical necessity, not a loophole. The patient in front of
/// somebody at three in the morning may have no encounter, no appointment and
/// no care team at that site, and refusing the chart is the dangerous answer.
/// So the control is not refusal: it is that the access is deliberate, carries
/// a stated reason, expires, and is conspicuous afterwards.
///
/// A row here is itself a care relationship, which is what makes the mechanism
/// simple: the reader declares one, and every subsequent read inside the window
/// is authorised the same way any other relationship authorises one. The entry in
/// the audit trail about opening the chart has the mark of an emergency.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, userId, patientId, expiresAt`: the authorisation lookup: has this reader an
///   unexpired grant on this chart.
/// - `tenantId, patientId, grantedAt`: the review query: who broke glass on this patient, and
///   when.
/// - `tenantId, userId, grantedAt`: the rolling count, which the first index cannot serve: it
///   leads with `patientId`, and how many declarations this reader has made names none.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakGlassGrant {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user_id: Uuid,
    pub patient_id: Uuid,
    /// Why. Free text on purpose: the value is that a person wrote it and their
    /// name is on it, and a dropdown of four options would be picked at random.
    pub reason: String,
    pub granted_at: Instant,
    /// Break-glass is for the emergency in front of you, not for the week. A
    /// window that outlived the emergency would be an ordinary grant with a
    /// dramatic name.
    pub expires_at: Instant,
}

/// Append-only, hash-chained audit log. Every security-relevant action lands
/// here: who did what to which record, when, under which purpose of use. How one
/// row is chained to the next is in [`crate::audit`].
///
/// Rows are never updated and never deleted. `updatedAt` exists only for
/// convention; a differing `updatedAt` is itself evidence of tampering, because
/// nothing in the application ever writes an AuditEvent row twice.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    /// Monotonic per tenant, starting at 1. A gap means events were lost.
    pub seq: i64,
    pub occurred_at: Instant,
    /// Kind of principal: "user", "patient", "system", "service", "adapter".
    /// A string rather than an enum so plugins can introduce actor kinds.
    pub actor_type: String,
    pub actor_id: String,
    pub actor_display: Option<String>,
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    pub patient_id: Option<Uuid>,
    pub encounter_id: Option<Uuid>,
    pub facility_id: Option<Uuid>,
    /// HL7 PurposeOfUse code, e.g. "TREAT", "HPAYMT", "HOPERAT". Coded.
    pub purpose_of_use: Option<String>,
    pub breakglass: bool,
    pub outcome: String,
    pub source_ip: Option<String>,
    pub user_agent: Option<String>,
    pub metadata: Option<Value>,
    pub prev_hash: String,
    pub hash: String,
}
