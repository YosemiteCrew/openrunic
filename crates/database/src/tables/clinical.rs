//! What happened at a visit, and what is known about the patient because of it.

use openrunic_schema::{Day, Instant, Measured};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Ambulatory only by product scope; inpatient classes are out of scope forever.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EncounterClass {
    Ambulatory,
    Virtual,
    Home,
    Field,
    Emergency,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EncounterStatus {
    Planned,
    InProgress,
    OnHold,
    Completed,
    Cancelled,
    EnteredInError,
}

impl EncounterStatus {
    /// The states of a visit that can be billed: all but cancelled and entered in error. The charges of such a visit stay
    /// open until somebody voids them, and nobody owes anything for them.
    ///
    /// They are named one by one. From "none of these" Postgres expects next to no rows where a practice has them in few
    /// states, and then goes through all of them for every charge.
    pub const BILLABLE: [Self; 4] = [
        Self::Planned,
        Self::InProgress,
        Self::OnHold,
        Self::Completed,
    ];
}

/// A visit. Checking somebody in does not add one: it begins when somebody begins it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Encounter {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub facility_id: Uuid,
    pub patient_id: Uuid,
    pub provider_id: Uuid,
    pub appointment_id: Option<Uuid>,
    pub class: EncounterClass,
    pub status: EncounterStatus,
    /// Chief complaint / visit reason code. Coded, so a string.
    pub reason_code: Option<String>,
    pub reason_text: Option<String>,
    pub started_at: Instant,
    pub ended_at: Option<Instant>,
    pub signed_at: Option<Instant>,
    pub signed_by_id: Option<Uuid>,
}

/// AI_DRAFT_REVIEW is first class: a machine-produced draft is never
/// indistinguishable from a clinician-authored one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NoteState {
    Draft,
    AiDraftReview,
    Unsigned,
    Signed,
    Amended,
    EnteredInError,
}

/// A block-structured clinical document. `blocks` is a JSONB block list, not
/// HTML and not a serialized template.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, state, createdAt`: the unsigned-note debt board.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClinicalNote {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Uuid,
    pub author_id: Uuid,
    pub title: String,
    pub blocks: Value,
    pub state: NoteState,
    pub cosigner_id: Option<Uuid>,
    pub cosigned_at: Option<Instant>,
    pub signed_at: Option<Instant>,
    pub signed_by_id: Option<Uuid>,
    pub locked_at: Option<Instant>,
}

/// A signed note is immutable. Later corrections are addenda, never edits.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteAddendum {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub note_id: Uuid,
    pub author_id: Uuid,
    pub blocks: Value,
    pub reason: Option<String>,
    pub signed_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConditionCategory {
    ProblemListItem,
    EncounterDiagnosis,
    Surgery,
    Dental,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConditionClinicalStatus {
    Active,
    Recurrence,
    Relapse,
    Inactive,
    Remission,
    Resolved,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConditionVerificationStatus {
    Unconfirmed,
    Provisional,
    Differential,
    Confirmed,
    Refuted,
    EnteredInError,
}

/// Problem list entries and encounter diagnoses. `category` splits the typed
/// issue lists (problems, surgeries, dental) without a polymorphic string key.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub clinical_status: ConditionClinicalStatus,
    pub verification_status: ConditionVerificationStatus,
    pub category: ConditionCategory,
    /// Primary code, normally ICD-10-CM. Coded, so a string plus its system.
    pub code: String,
    pub code_system: String,
    pub display: String,
    /// Optional SNOMED CT equivalent for interop.
    pub snomed_code: Option<String>,
    pub onset_date: Option<Day>,
    pub abatement_date: Option<Day>,
    pub severity_code: Option<String>,
    pub body_site_code: Option<String>,
    pub note: Option<String>,
    pub recorded_at: Instant,
    pub recorded_by_id: Option<Uuid>,
}

/// What happened to a procedure, from the FHIR event-status value set.
///
/// NOT_DONE is the member worth keeping. A procedure recorded as not done is a
/// clinical statement in its own right - the colonoscopy was declined, the
/// biopsy was abandoned - and a schema with no room for it forces that fact
/// into free text or, worse, into the absence of a row, which reads as nobody
/// having considered it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProcedureStatus {
    Preparation,
    InProgress,
    NotDone,
    OnHold,
    Stopped,
    Completed,
    EnteredInError,
    Unknown,
}

/// Something done to a patient, as opposed to something ordered or billed.
///
/// It is a separate table from `ServiceRequest` and from `ChargeItem` because it
/// answers a different question from either. The request says what was asked
/// for and may never have happened; the charge says what is being claimed for
/// and exists only when somebody bills. A procedure performed and not billed,
/// which is most of what a practice does, has a row here and nowhere else.
///
/// `performedEnd` is nullable because most procedures are a moment rather than
/// a span, and FHIR splits that into `performedDateTime` and `performedPeriod`.
/// One nullable column carries both rather than two columns that can disagree.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Procedure {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    /// Primary code, normally CPT. Coded, so a string plus its system.
    pub code: String,
    pub code_system: String,
    pub display: String,
    /// Optional SNOMED CT equivalent, which is what US Core prefers.
    pub snomed_code: Option<String>,
    pub status: ProcedureStatus,
    /// When it was performed. The start of the period when there is one.
    pub performed_start: Instant,
    /// The end, for a procedure that took a measurable span.
    pub performed_end: Option<Instant>,
    pub body_site_code: Option<String>,
    pub outcome_code: Option<String>,
    /// Why it was not done, for the status that needs one.
    pub not_done_reason: Option<String>,
    pub note: Option<String>,
    /// Who performed it. Nullable for a procedure recorded from outside records.
    pub performed_by_id: Option<Uuid>,
    pub recorded_at: Instant,
    pub recorded_by_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MedicationStatementStatus {
    Active,
    Completed,
    EnteredInError,
    Intended,
    Stopped,
    OnHold,
    NotTaken,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MedicationSource {
    Reported,
    Prescribed,
    Reconciled,
    Imported,
}

/// What the patient reports taking, including outside prescriptions.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationStatement {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    /// RxNorm concept id. Coded, so a string.
    pub rxnorm_code: Option<String>,
    pub display: String,
    pub sig_text: Option<String>,
    pub status: MedicationStatementStatus,
    pub source: MedicationSource,
    pub effective_start: Option<Day>,
    pub effective_end: Option<Day>,
    pub reported_at: Instant,
    pub note: Option<String>,
}

/// Prescription lifecycle. PENDED / SIGNED / TRANSMITTED are ours; the rest
/// align with FHIR MedicationRequest.status.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MedicationRequestStatus {
    Draft,
    Pended,
    Signed,
    Transmitted,
    Active,
    OnHold,
    Cancelled,
    Completed,
    Stopped,
    Error,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MedicationRequestIntent {
    Proposal,
    Plan,
    Order,
    OriginalOrder,
    Refill,
}

/// A prescription. Shaped like FHIR MedicationRequest so the eRx vendor behind
/// the `erx` adapter seam stays swappable.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub prescriber_id: Uuid,
    pub rxnorm_code: Option<String>,
    pub ndc_code: Option<String>,
    pub display: String,
    /// Structured sig, authored by the sig builder and rendered into sigText.
    pub sig: Value,
    pub sig_text: String,
    pub quantity: f64,
    pub quantity_unit: String,
    pub refills: i32,
    pub days_supply: Option<i32>,
    pub dispense_as_written: bool,
    /// DEA schedule as a string ("2", "3", "4", "5"); jurisdictional, so coded.
    pub controlled_schedule: Option<String>,
    pub pharmacy_name: Option<String>,
    /// NCPDP pharmacy id from the address book. Coded.
    pub pharmacy_ncpdp_id: Option<String>,
    pub status: MedicationRequestStatus,
    pub intent: MedicationRequestIntent,
    /// Opaque reference returned by the eRx adapter. Never PHI.
    pub erx_ref: Option<String>,
    pub written_at: Instant,
    pub transmitted_at: Option<Instant>,
}

/// One completed fill against a prescription.
///
/// This is the chart-side fact used to count fills. The stock posting remains
/// the inventory record with its facility, lots and movements; keeping the
/// count here prevents a clinician's facility grants from changing how many
/// fills the same prescription appears to have.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionFill {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub prescription_id: Uuid,
    pub stock_posting_id: Uuid,
    pub filled_on: Day,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AllergyType {
    Allergy,
    Intolerance,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AllergyCategory {
    Food,
    Medication,
    Environment,
    Biologic,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AllergyCriticality {
    Low,
    High,
    UnableToAssess,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AllergyClinicalStatus {
    Active,
    Inactive,
    Resolved,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReactionSeverity {
    Mild,
    Moderate,
    Severe,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllergyIntolerance {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub r#type: AllergyType,
    pub category: AllergyCategory,
    pub criticality: AllergyCriticality,
    pub clinical_status: AllergyClinicalStatus,
    /// RxNorm or SNOMED CT substance code. Coded, so a string plus its system.
    pub substance_code: Option<String>,
    pub substance_code_system: Option<String>,
    pub substance_display: String,
    /// SNOMED CT manifestation codes; repeating by definition.
    #[serde(deserialize_with = "super::list")]
    pub reaction_codes: Vec<String>,
    pub reaction_text: Option<String>,
    pub severity: Option<ReactionSeverity>,
    pub onset_date: Option<Day>,
    pub note: Option<String>,
    pub recorded_at: Instant,
    pub recorded_by_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ImmunizationStatus {
    Completed,
    NotDone,
    EnteredInError,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Immunization {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub administered_at: Instant,
    pub administered_by_id: Option<Uuid>,
    pub status: ImmunizationStatus,
    /// CDC CVX vaccine code. Coded.
    pub cvx_code: String,
    /// CDC MVX manufacturer code. Coded.
    pub mvx_code: Option<String>,
    pub ndc_code: Option<String>,
    pub display: String,
    pub lot_number: Option<String>,
    pub expiration_date: Option<Day>,
    pub site_code: Option<String>,
    pub route_code: Option<String>,
    pub dose_quantity: Option<f64>,
    pub dose_unit: Option<String>,
    /// Vaccine Information Statement publication date, required for reporting.
    pub vis_date: Option<Day>,
    pub refusal_reason_code: Option<String>,
    pub reported_to_registry_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObservationCategory {
    VitalSigns,
    Laboratory,
    Imaging,
    SocialHistory,
    Sdoh,
    Survey,
    Exam,
    Procedure,
    Therapy,
    Activity,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObservationStatus {
    Registered,
    Preliminary,
    Final,
    Amended,
    Corrected,
    Cancelled,
    EnteredInError,
}

/// Vitals, in-house labs, SDOH answers and survey scores. Discrete values that
/// arrive from an outside lab land in ResultObservation under a
/// DiagnosticReport instead, so a report's lines can never orphan.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, patientId, effectiveAt`: results by patient and date, plus the flowsheet /
///   growth-chart path.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub effective_at: Instant,
    pub issued_at: Option<Instant>,
    pub performer_id: Option<Uuid>,
    pub category: ObservationCategory,
    pub status: ObservationStatus,
    /// LOINC code where one exists. Coded, so a string plus its system.
    pub loinc_code: Option<String>,
    pub code: String,
    pub code_system: String,
    pub display: String,
    pub body_site_code: Option<String>,
    pub value_number: Option<f64>,
    pub value_text: Option<String>,
    pub value_code: Option<String>,
    pub value_boolean: Option<bool>,
    /// UCUM unit. Coded.
    pub unit: Option<String>,
    pub reference_low: Option<f64>,
    pub reference_high: Option<f64>,
    /// HL7 ObservationInterpretation code, e.g. "H", "L", "A". Coded.
    pub interpretation_code: Option<String>,
    /// Set when the value was promoted out of a form submission.
    pub form_submission_id: Option<Uuid>,
}

impl Observation {
    /// The number with everything that can say something else than it: the words, or else what came out as a code, the unit,
    /// and how the laboratory reads it. `None` when there is no number.
    #[must_use]
    pub fn measured(&self) -> Option<Measured<'_>> {
        Some(Measured {
            number: self.value_number?,
            words: self.value_text.as_deref().or(self.value_code.as_deref()),
            unit: self.unit.as_deref(),
            code: self.interpretation_code.as_deref(),
        })
    }
}
