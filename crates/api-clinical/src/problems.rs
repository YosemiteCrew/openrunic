//! Problems: what a patient has or had, and what a visit found.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Flag, Id, Json, Page, Paging, Permission, Problem,
    Query, Resource, Route,
};
use openrunic_database::{
    Filter,
    tables::clinical::{
        Condition, ConditionCategory, ConditionClinicalStatus, ConditionVerificationStatus,
    },
};
use openrunic_schema::{Broken, Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which problems to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// Found at this visit.
    pub encounter_id: Option<Uuid>,
    /// Of this kind.
    pub category: Option<ConditionCategory>,
    /// In this state.
    pub clinical_status: Option<ConditionClinicalStatus>,
    /// Only what the patient has now: what is active or has come back, and was neither ruled out nor entered in error.
    pub current_only: Option<Flag>,
    /// With this code.
    #[schemars(length(min = 1, max = 64))]
    pub code: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ProblemSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of problems can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProblemSort {
    /// By when somebody wrote them down.
    #[default]
    RecordedAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// What there may be to say about a problem, when it is recorded and later.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemDetails {
    /// The day it was over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abatement_date: Option<Day>,
    /// The code of how bad it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub severity_code: Option<String>,
    /// The code of the part of the body.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub body_site_code: Option<String>,
    /// Whatever else there is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
}

/// A problem to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProblem {
    /// Who has it.
    pub patient_id: Uuid,
    /// The visit it was found at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Of what kind it is. It goes on the problem list unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<ConditionCategory>,
    /// Its code.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// Where the code is from. That is ICD-10-CM unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub code_system: Option<String>,
    /// What it is called.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// The same in SNOMED CT.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub snomed_code: Option<String>,
    /// What state it is in. It is active unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clinical_status: Option<ConditionClinicalStatus>,
    /// How sure it is. It is confirmed unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_status: Option<ConditionVerificationStatus>,
    /// The day it began.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onset_date: Option<Day>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: ProblemDetails,
}

impl Rules for NewProblem {
    fn check(&self, broken: &mut Broken<'_>) {
        let in_order = self.onset_date.is_none()
            || self.details.abatement_date.is_none()
            || self.details.abatement_date >= self.onset_date;
        broken.unless(in_order, "abatementDate", OVER_AFTER_IT_BEGAN);
    }
}

/// A charge names the diagnoses that it is for by their places in the list of its visit. With one more or one less in
/// between, it would name others.
const NUMBERED: &str = "The diagnoses of a visit are numbered, and its charges point at those numbers, so none can join \
    or leave them. Record another problem of the other kind instead.";

const OVER_AFTER_IT_BEGAN: &str = "abatementDate must not precede onsetDate";

/// What to change about a problem. What is not mentioned stays as it is.
///
/// The patient, the visit and the code cannot be changed. Another code is another problem.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemChange {
    /// Of what kind it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<ConditionCategory>,
    /// What it is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 512))]
    pub display: Option<String>,
    /// What state it is in now. A problem that is active again, or has come back, loses its `abatementDate` unless the
    /// change brings one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clinical_status: Option<ConditionClinicalStatus>,
    /// How sure it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification_status: Option<ConditionVerificationStatus>,
    /// Whatever else there is to say about it.
    #[serde(flatten)]
    pub details: ProblemDetails,
}

impl Rules for ProblemChange {}

/// A problem, or a diagnosis that was made at a visit.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who has it.
    pub patient_id: Uuid,
    /// The visit it was found at.
    pub encounter_id: Option<Uuid>,
    /// Of what kind it is.
    pub category: ConditionCategory,
    /// Its code.
    pub code: String,
    /// Where the code is from.
    pub code_system: String,
    /// What it is called.
    pub display: String,
    /// The same in SNOMED CT.
    pub snomed_code: Option<String>,
    /// What state it is in.
    pub clinical_status: ConditionClinicalStatus,
    /// How sure it is.
    pub verification_status: ConditionVerificationStatus,
    /// The day it began.
    pub onset_date: Option<Day>,
    /// The day it was over.
    pub abatement_date: Option<Day>,
    /// The code of how bad it is.
    pub severity_code: Option<String>,
    /// The code of the part of the body.
    pub body_site_code: Option<String>,
    /// Whatever else there is to say about it.
    pub note: Option<String>,
    /// When somebody wrote it down.
    pub recorded_at: Instant,
    /// Who did.
    pub recorded_by_id: Option<Uuid>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Condition> for ProblemAnswer {
    fn from(row: Condition) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            category: row.category,
            code: row.code,
            code_system: row.code_system,
            display: row.display,
            snomed_code: row.snomed_code,
            clinical_status: row.clinical_status,
            verification_status: row.verification_status,
            onset_date: row.onset_date,
            abatement_date: row.abatement_date,
            severity_code: row.severity_code,
            body_site_code: row.body_site_code,
            note: row.note,
            recorded_at: row.recorded_at,
            recorded_by_id: row.recorded_by_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const PROBLEMS: Resource = Resource {
    path: path::PROBLEMS,
    one: "problem",
    many: "problems",
    operation: "Problem",
    tag: "problems",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        PROBLEMS.list(list).describe(
            "What a patient has now is `patientId` plus `currentOnly=true`. Not everything of that is \
             `ACTIVE`, because an illness can come back, and what was ruled out can still be. A visit's \
             diagnoses are `patientId` plus `category=ENCOUNTER_DIAGNOSIS`.",
        ),
        PROBLEMS.create(record),
        PROBLEMS.read(read),
        PROBLEMS.update(change),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ProblemQuery>,
) -> Result<Json<Page<ProblemAnswer>>, Problem> {
    let mut filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("category", query.category)
        .maybe_is("clinicalStatus", query.clinical_status)
        .maybe_is("code", query.code);
    if query.current_only == Some(Flag::True) {
        filter = filter
            .is_one_of("clinicalStatus", GOING_ON)
            .is_none_of("verificationStatus", UNTRUE);
    }
    let order = match query.sort {
        ProblemSort::RecordedAt => query.order.of("recordedAt"),
        ProblemSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Condition>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(ProblemAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ProblemAnswer>, Problem> {
    Ok(Json(caller.read::<Condition>(id).await?.into()))
}

/// Who wrote it down stays empty, and is in the audit trail. Whoever sends it may be a program that brings
/// in what somebody else wrote down years ago, and its name in that column would be wrong.
async fn record(
    caller: &mut Caller,
    Body(new): Body<NewProblem>,
) -> Result<Created<ProblemAnswer>, Problem> {
    let problem: Condition = caller.insert(&new).await?;
    Ok(Created::at(path::problem(problem.id), problem.into()))
}

/// The states of a problem that somebody has now.
const GOING_ON: [ConditionClinicalStatus; 3] = [
    ConditionClinicalStatus::Active,
    ConditionClinicalStatus::Recurrence,
    ConditionClinicalStatus::Relapse,
];

/// What a problem is called that they never had, whatever its state says.
const UNTRUE: [ConditionVerificationStatus; 2] = [
    ConditionVerificationStatus::Refuted,
    ConditionVerificationStatus::EnteredInError,
];

/// Whether somebody has a problem in this state now.
#[must_use]
pub fn goes_on(status: ConditionClinicalStatus) -> bool {
    GOING_ON.contains(&status)
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ProblemChange>,
) -> Result<Json<ProblemAnswer>, Problem> {
    let mut problem = caller.hold::<Condition>(id).await?;
    let is_diagnosis = |kind| kind == ConditionCategory::EncounterDiagnosis;
    let joins_or_leaves = change
        .category
        .is_some_and(|new| is_diagnosis(new) != is_diagnosis(problem.category));
    if joins_or_leaves && problem.encounter_id.is_some() {
        return Err(Problem::invalid("category", NUMBERED));
    }
    // The day it began cannot be changed, so the day it was over has to fit the one that is there.
    let both = change.details.abatement_date.zip(problem.onset_date);
    if both.is_some_and(|(over, began)| over < began) {
        return Err(Problem::invalid("abatementDate", OVER_AFTER_IT_BEGAN));
    }
    // What has come back is not over, so it does not keep the day on which it was.
    if change.clinical_status.is_some_and(goes_on) && change.details.abatement_date.is_none() {
        problem = problem.emptying("abatementDate");
    }
    Ok(Json(caller.update(problem, &change).await?.into()))
}
