//! The form engine.

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormStatus {
    Draft,
    Published,
    Retired,
}

/// The four consumers of one form engine.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormBinding {
    Patient,
    Encounter,
    Portal,
    Referral,
}

/// A versioned form. Publishing freezes the row: a change is a new version, so
/// an in-flight submission always keeps the definition it was authored against.
///
/// `definition` is the authored document. `compiled` is what whoever published
/// it made of it, kept and given back as it came. `promotionManifest` is the
/// list of fields to materialize; see FormPromotedValue for the promotion rule.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormDefinition {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub key: String,
    pub version: i32,
    pub status: FormStatus,
    pub title: String,
    pub description: Option<String>,
    pub bind_to: FormBinding,
    pub definition: Value,
    pub compiled: Option<Value>,
    pub promotion_manifest: Option<Value>,
    pub published_at: Option<Instant>,
    pub published_by_id: Option<Uuid>,
    pub retired_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormSubmissionStatus {
    InProgress,
    Completed,
    Signed,
    Amended,
    EnteredInError,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormCompletedByType {
    User,
    Patient,
    RelatedPerson,
    System,
}

/// A completed form. `values` is one JSONB document validated against the
/// pinned definition. This is deliberately NOT EAV:
/// there is exactly one row per submission, never one row per answered field.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormSubmission {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub form_definition_id: Uuid,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub status: FormSubmissionStatus,
    pub values: Value,
    pub completed_by_type: FormCompletedByType,
    pub completed_by_user_id: Option<Uuid>,
    pub completed_at: Option<Instant>,
    pub signed_at: Option<Instant>,
    pub signed_by_id: Option<Uuid>,
    /// Clinically effective instant, which is what promoted values are graphed
    /// against; it may differ from when the form was keyed in.
    pub effective_at: Instant,
}

/// Promoted values: the indexed, queryable projection of selected form fields.
///
/// Completing a form does not write these rows yet: only the demo practice has
/// some. This is the rule for whoever writes them:
///
///   1. A field is promoted if and only if the published definition's
///      promotion manifest lists it. Authors opt in per field by marking it
///      graphable, searchable or reportable; nothing is promoted implicitly.
///   2. Promotion runs on write, inside the same transaction as the
///      FormSubmission upsert. Rows for a submission are replaced wholesale on
///      every save, so a re-save can never leave a stale value behind.
///   3. Exactly one row per (submission, fieldKey, repeatIndex). A field inside
///      a repeating group produces one row per repetition, indexed from 0.
///   4. Exactly one typed value column is populated, chosen by the field's
///      declared type. Quantity fields populate valueQuantity plus valueUnit;
///      coded fields populate valueCode plus valueCodeSystem.
///   5. An answer that is null, missing or empty text produces no row at all,
///      so every row is an answer and the table stays sparse.
///   6. `effectiveAt` is copied from the submission, so graphing a promoted
///      field over time is one index scan and never an EAV join tree.
///
/// This is a fixed table with typed columns rather than per-form dynamic DDL,
/// because dynamic DDL would fight the expand/contract migration discipline.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormPromotedValue {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub form_submission_id: Uuid,
    pub form_definition_id: Uuid,
    pub patient_id: Uuid,
    /// Denormalized from the definition so a query needs no join to filter.
    pub definition_key: String,
    pub definition_version: i32,
    pub field_key: String,
    pub repeat_index: i32,
    pub value_text: Option<String>,
    pub value_number: Option<f64>,
    pub value_date: Option<Instant>,
    pub value_boolean: Option<bool>,
    pub value_code: Option<String>,
    pub value_code_system: Option<String>,
    pub value_quantity: Option<f64>,
    pub value_unit: Option<String>,
    pub effective_at: Instant,
}
