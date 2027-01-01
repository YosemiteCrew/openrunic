//! Allergies: what a patient must not be given, and what happened when they were.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Query,
    Resource, Route,
};
use openrunic_database::{
    Filter,
    tables::clinical::{
        AllergyCategory, AllergyClinicalStatus, AllergyCriticality, AllergyIntolerance,
        AllergyType, ReactionSeverity,
    },
};
use openrunic_schema::{Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which allergies to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllergyQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// In this state.
    pub clinical_status: Option<AllergyClinicalStatus>,
    /// This dangerous.
    pub criticality: Option<AllergyCriticality>,
    /// What to sort by.
    #[serde(default)]
    pub sort: AllergySort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of allergies can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AllergySort {
    /// By when somebody wrote them down.
    #[default]
    RecordedAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// An allergy to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAllergy {
    /// Who has it.
    pub patient_id: Uuid,
    /// Whether it is an allergy or an intolerance. It is an allergy unless something else is said.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<AllergyType>,
    /// What it is to. That is a medicine unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<AllergyCategory>,
    /// How dangerous it can become. Nobody can tell unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub criticality: Option<AllergyCriticality>,
    /// What state it is in. It is active unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clinical_status: Option<AllergyClinicalStatus>,
    /// The code of the substance.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub substance_code: Option<String>,
    /// Where the code is from.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 255))]
    pub substance_code_system: Option<String>,
    /// What the substance is called.
    #[schemars(length(min = 1, max = 512))]
    pub substance_display: String,
    /// The codes of what happened.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(length(min = 1, max = 64)))]
    pub reaction_codes: Option<Vec<String>>,
    /// What happened, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reaction_text: Option<String>,
    /// How bad it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<ReactionSeverity>,
    /// The day it began.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onset_date: Option<Day>,
    /// Whatever else there is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
}

impl Rules for NewAllergy {}

/// What to change about an allergy. What is not mentioned stays as it is.
///
/// The substance cannot be changed. Another substance is another allergy, and every prescription since
/// was checked against this one.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllergyChange {
    /// What state it is in now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clinical_status: Option<AllergyClinicalStatus>,
    /// How dangerous it can become.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub criticality: Option<AllergyCriticality>,
    /// What it is to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<AllergyCategory>,
    /// How bad it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<ReactionSeverity>,
    /// The codes of what happened. These replace the ones that are there.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64), inner(length(min = 1, max = 64)))]
    pub reaction_codes: Option<Vec<String>>,
    /// What happened, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reaction_text: Option<String>,
    /// Whatever else there is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
}

impl Rules for AllergyChange {}

/// An allergy.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllergyAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who has it.
    pub patient_id: Uuid,
    /// Whether it is an allergy or an intolerance.
    #[serde(rename = "type")]
    pub kind: AllergyType,
    /// What it is to.
    pub category: AllergyCategory,
    /// How dangerous it can become.
    pub criticality: AllergyCriticality,
    /// What state it is in.
    pub clinical_status: AllergyClinicalStatus,
    /// The code of the substance.
    pub substance_code: Option<String>,
    /// Where the code is from.
    pub substance_code_system: Option<String>,
    /// What the substance is called.
    pub substance_display: String,
    /// The codes of what happened.
    pub reaction_codes: Vec<String>,
    /// What happened, in words.
    pub reaction_text: Option<String>,
    /// How bad it was.
    pub severity: Option<ReactionSeverity>,
    /// The day it began.
    pub onset_date: Option<Day>,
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

impl From<AllergyIntolerance> for AllergyAnswer {
    fn from(row: AllergyIntolerance) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            kind: row.r#type,
            category: row.category,
            criticality: row.criticality,
            clinical_status: row.clinical_status,
            substance_code: row.substance_code,
            substance_code_system: row.substance_code_system,
            substance_display: row.substance_display,
            reaction_codes: row.reaction_codes,
            reaction_text: row.reaction_text,
            severity: row.severity,
            onset_date: row.onset_date,
            note: row.note,
            recorded_at: row.recorded_at,
            recorded_by_id: row.recorded_by_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const ALLERGIES: Resource = Resource {
    path: path::ALLERGIES,
    one: "allergy",
    many: "allergies",
    operation: "Allergy",
    tag: "allergies",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        ALLERGIES.list(list).describe(
            "The banner list is `patientId` plus `clinicalStatus=ACTIVE`; `criticality=HIGH` is the \
             subset a prescribing check must never miss.",
        ),
        ALLERGIES.create(record),
        ALLERGIES.read(read),
        ALLERGIES.update(change),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<AllergyQuery>,
) -> Result<Json<Page<AllergyAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("clinicalStatus", query.clinical_status)
        .maybe_is("criticality", query.criticality);
    let order = match query.sort {
        AllergySort::RecordedAt => query.order.of("recordedAt"),
        AllergySort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<AllergyIntolerance>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(AllergyAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<AllergyAnswer>, Problem> {
    Ok(Json(caller.read::<AllergyIntolerance>(id).await?.into()))
}

/// Nobody is asked to say how bad it was, and nothing is put there when they do not. A reaction that
/// nobody described is not a mild one.
///
/// Who wrote it down stays empty as well, and is in the audit trail, for the same reason as at a problem.
async fn record(
    caller: &mut Caller,
    Body(new): Body<NewAllergy>,
) -> Result<Created<AllergyAnswer>, Problem> {
    let allergy: AllergyIntolerance = caller.insert(&new).await?;
    Ok(Created::at(path::allergy(allergy.id), allergy.into()))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<AllergyChange>,
) -> Result<Json<AllergyAnswer>, Problem> {
    let allergy = caller.hold::<AllergyIntolerance>(id).await?;
    Ok(Json(caller.update(allergy, &change).await?.into()))
}
