//! What is planned for a patient, by whom, and what they carry with them.

use chrono::NaiveDate;
use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CareTeamStatus {
    Proposed,
    Active,
    Suspended,
    Inactive,
    EnteredInError,
}

/// Who is looking after this patient, and in what capacity.
///
/// Not derivable from the rows that already exist, which is why it is a table.
/// An encounter names the provider who saw the patient once; a referral names
/// one hand-off. Neither answers "who is on this patient's team right now",
/// which is the question a receiving system asks and the one a care manager
/// asks every morning. A team also outlives every encounter in it.
///
/// Indexes that are there for a reason:
///
/// - `id, patientId` (unique): not a business key - `id` alone is already unique, so this adds
///   no collision. It is the target of CareTeamParticipant's patient-carrying foreign key,
///   which is what makes that row's denormalised `patientId` unable to disagree with this one.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CareTeam {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    pub status: CareTeamStatus,
    /// What the practice calls this team, e.g. "Diabetes care". Optional because
    /// most practices run one unnamed team per patient and naming it adds nothing.
    pub name: Option<String>,
    /// When the team took over and when it stood down. Both null for the ordinary
    /// standing team, which has no start anybody recorded.
    pub period_start: Option<Instant>,
    pub period_end: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// Which kind of person a participant is, and so which member column is set.
///
/// Three, not four. FHIR also allows an Organization, and an outside agency on
/// a patient's team is a real arrangement, but this deployment has exactly one
/// Organisation row and it is the practice itself. A member pointing at it says
/// nothing. Carrying the agency as free text instead would produce a
/// `participant.member` with a display and no reference a receiving system can
/// resolve, which is worse than the absence: a client would list a team member
/// it can never contact.
///
/// PATIENT needs no column. The team already names its subject, so a second id
/// could only agree with it or be wrong.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CareTeamMemberType {
    User,
    RelatedPerson,
    Patient,
}

/// One person on one team, with the role they hold on it.
///
/// A row per member rather than columns on the team, because the membership is
/// the part that changes: a physician goes on leave, a care coordinator picks
/// the patient up, the daughter who manages the appointments is added. Each of
/// those is one row appearing or its period closing.
///
/// `memberType` picks which member column is set, the way `Task.assigneeType`
/// picks between its two assignees. The alternative, one untyped id beside a
/// type string, cannot carry a foreign key, and a team member that no longer
/// exists is exactly the row nobody notices until a clinician calls a number
/// that belongs to somebody else now.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CareTeamParticipant {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub care_team_id: Uuid,
    /// The patient whose team this is, copied from the team.
    ///
    /// Denormalised on purpose. A patient-scoped token is narrowed by one column
    /// equality and this layer performs no join, so without the column a patient
    /// reading their own care team was served the team and none of its members:
    /// no error, no empty-result signal, just a team that appears to have nobody
    /// on it. That is the portal's own user seeing the wrong answer.
    ///
    /// It cannot drift, because the foreign key is composite: `(careTeamId,
    /// patientId)` references `CareTeam(id, patientId)`, so a participant whose
    /// patient disagrees with its team's has no row to point at. Same technique
    /// as StockLot's tenant-carrying key, and for the same reason: referential
    /// integrity is checked below row-level security, so the shape of the key is
    /// the only thing that can forbid the mismatch.
    pub patient_id: Uuid,
    pub member_type: CareTeamMemberType,
    pub member_user_id: Option<Uuid>,
    pub member_related_person_id: Option<Uuid>,
    /// The role held on this team, e.g. a NUCC taxonomy code for a clinician or a
    /// SNOMED role for a caregiver. Coded, so a string.
    pub role_code: String,
    /// Which vocabulary `roleCode` belongs to. Stored rather than inferred from
    /// the member type, because a nurse care coordinator and a daughter acting as
    /// one hold the same role from different code systems.
    pub role_system: String,
    pub role_text: Option<String>,
    /// When this member joined and when they left. A member who left keeps their
    /// row: deleting it would rewrite who was responsible at the time, which is
    /// the question asked after something went wrong.
    pub period_start: Option<Instant>,
    pub period_end: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// FHIR's request-status value set, as this schema spells it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CarePlanStatus {
    Draft,
    Active,
    OnHold,
    Revoked,
    Completed,
    EnteredInError,
    Unknown,
}

/// How binding the plan is. `PLAN` is what a clinician writes at a visit;
/// `ORDER` is a plan somebody is obliged to carry out, and `OPTION` is one of
/// several offered. The distinction is not decoration: a receiving system
/// treats an order as work to do.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CarePlanIntent {
    Proposal,
    Plan,
    Order,
    Option,
}

/// The assessment and plan: what the clinician concluded and what happens next.
///
/// A table because there is nowhere else for it. A `ServiceRequest` is one
/// order and says nothing about why; a `Condition` is a problem and says
/// nothing about what is being done. The narrative that ties them together is
/// the part a clinician actually writes and the part a receiving system reads
/// first, and this system had no room for it at all: the C-CDA plan-of-treatment
/// section is assembled empty because nothing anywhere could fill it.
///
/// This does not fill that section yet. `openrunic-ccda` builds it from coded
/// activities with a scheduled date, and a narrative plan is a different shape,
/// so wiring the two together is a change to the section rather than a lookup.
///
/// Not read out of `ClinicalNote.blocks`. That column is the editor's document
/// format and this schema deliberately holds no opinion about its shape, so a
/// projection that dug a plan out of it would be inventing a contract the
/// editor never made, and would lose content silently the first time the editor
/// changed. The plan is authored here, as text, by the person answerable for it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CarePlan {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    /// The visit it was written at, when there was one. Null for a plan revised
    /// between visits, which is most of chronic care.
    pub encounter_id: Option<Uuid>,
    pub status: CarePlanStatus,
    pub intent: CarePlanIntent,
    pub title: Option<String>,
    /// The assessment and plan, as the clinician wrote it. Plain text: it is
    /// wrapped as XHTML at the FHIR boundary, and storing markup would mean
    /// storing whatever a client sent and serving it back to another one.
    pub narrative: String,
    pub period_start: Option<Instant>,
    pub period_end: Option<Instant>,
    pub author_id: Option<Uuid>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// Where the goal is in its life, from FHIR's goal-status value set.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GoalLifecycleStatus {
    Proposed,
    Planned,
    Accepted,
    Active,
    OnHold,
    Completed,
    Cancelled,
    EnteredInError,
    Rejected,
}

/// How it is going. Separate from the lifecycle on purpose: an active goal can
/// be improving or worsening, and collapsing the two would lose whichever the
/// other was set from.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GoalAchievementStatus {
    InProgress,
    Improving,
    Worsening,
    NoChange,
    Achieved,
    Sustaining,
    NotAchieved,
    NoProgress,
    NotAttainable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GoalPriority {
    High,
    Medium,
    Low,
}

/// What the patient and the clinician agreed to aim at.
///
/// A goal is not a plan and not an order. The plan says what will be done, the
/// order says do it, and the goal says what would count as it having worked.
/// Nothing else here records that, so a receiving system can see every
/// medication and every visit and still not know what anybody was trying to
/// achieve, which is the first thing a clinician taking over asks.
///
/// ## The target is a choice, and the columns say so
///
/// FHIR's `Goal.target.detail[x]` is a choice: a single value, a range, a code,
/// or nothing at all. A goal can be "HbA1c below 7%", "systolic between 110 and
/// 130", or "walk daily", and those are three different shapes rather than one
/// shape with holes. `targetValue` and the `targetLow`/`targetHigh` pair are
/// mutually exclusive, enforced by a check constraint, because a row carrying
/// both would serialise as a resource carrying both and a client reading
/// whichever it prefers would get a different answer from one reading the other.
///
/// The numeric columns mirror `Observation`: same precision, same unit column,
/// deliberately. A goal is compared against observations, and two different
/// numeric shapes for the same quantity is how the comparison quietly stops
/// being apples to apples.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    /// The plan this goal belongs to, when it belongs to one. Standing goals
    /// outlive any single plan, so this is nullable rather than the parent.
    pub care_plan_id: Option<Uuid>,
    pub lifecycle_status: GoalLifecycleStatus,
    /// How it is going. Null while nobody has assessed it, which is different
    /// from assessing it as no progress.
    pub achievement_status: Option<GoalAchievementStatus>,
    pub priority: Option<GoalPriority>,
    /// What the goal is, in the words it was agreed in. Required: a goal nobody
    /// can read is not a goal.
    pub description: String,
    /// A code for the goal when there is one, e.g. SNOMED. Most are narrative.
    pub description_code: Option<String>,
    pub description_system: Option<String>,
    /// What is being measured, e.g. a LOINC code for HbA1c. Null for a goal that
    /// is not measured against anything.
    pub target_measure_code: Option<String>,
    pub target_measure_system: Option<String>,
    /// The single value aimed at. Excludes the range columns.
    pub target_value: Option<f64>,
    /// The range aimed at. Excludes the single value.
    pub target_low: Option<f64>,
    pub target_high: Option<f64>,
    /// UCUM unit for whichever of the two is set. Coded.
    pub target_unit: Option<String>,
    pub start_date: Option<NaiveDate>,
    /// When the target is meant to be reached. The one target element US Core
    /// requires support for.
    pub due_date: Option<NaiveDate>,
    /// Why it was given up on, for a goal that was. Only meaningful when the
    /// lifecycle status says so.
    pub status_reason: Option<String>,
    pub expressed_by_user_id: Option<Uuid>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// FHIR's device-status value set, which says whether the record is in force
/// rather than whether the device is working.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeviceStatus {
    Active,
    Inactive,
    EnteredInError,
    Unknown,
}

/// A device implanted in a patient, and the identifier a recall arrives by.
///
/// The last of the US Core profiles, and the one with the sharpest reason to
/// exist. When a manufacturer recalls a batch of pacemaker leads, the question
/// is "which of our patients has one", and every other table in this schema
/// answers a different question: `StockLot` knows what the practice bought and
/// `StockPosting` knows what left the shelf, but neither knows what is still
/// inside somebody. A device outlives the inventory record of it by twenty
/// years.
///
/// So `deviceIdentifier` is indexed, and that index is the point of the table.
///
/// ## The UDI is stored, not parsed
///
/// A Unique Device Identifier carries the device identifier and the production
/// identifiers - lot, serial, expiry, manufacture date - in one string, encoded
/// by whichever issuing agency the manufacturer uses. Parsing that is a codec:
/// GS1 application identifiers and HIBCC have different grammars, variable
/// length fields and no self-description, and a half-parser that mis-splits a
/// lot number produces a wrong lot with no error, which is worse for a recall
/// than an unparsed string. The carrier is kept exactly as scanned, and the
/// fields beside it are what somebody recorded.
///
/// ## No implant date, deliberately
///
/// FHIR has nowhere to put one on this resource, and the standard's own answer
/// is a `Procedure` referencing the device. That resource is already served
/// here, so the date lives where a receiving system will look for it rather
/// than in an extension only this server understands.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, deviceIdentifier`: the recall query. Tenant-first like every other index here,
///   so one practice's search does not scan another's rows.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub patient_id: Uuid,
    pub status: DeviceStatus,
    /// SNOMED CT code for the kind of device. Coded, so a string.
    pub type_code: Option<String>,
    pub type_system: Option<String>,
    pub type_text: String,
    /// The device identifier half of the UDI: the part a recall names. Indexed,
    /// because "which of our patients has one of these" is the question.
    pub device_identifier: Option<String>,
    /// The UDI exactly as it was scanned or read off the label, in whichever
    /// form the issuing agency uses. Never reconstructed from the parts.
    pub udi_carrier_hrf: Option<String>,
    /// The distinct identifier, for a device that is a single instance of a
    /// biological product rather than a manufactured lot.
    pub distinct_identifier: Option<String>,
    pub lot_number: Option<String>,
    pub serial_number: Option<String>,
    pub manufacturer: Option<String>,
    pub model_number: Option<String>,
    pub manufacture_date: Option<NaiveDate>,
    pub expiration_date: Option<NaiveDate>,
    pub created_at: Instant,
    pub updated_at: Instant,
}
