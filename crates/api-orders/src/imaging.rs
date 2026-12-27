//! Imaging studies: that pictures were taken, and where a viewer finds them.
//!
//! The pictures themselves are not here and never pass through here. They are in an archive of their
//! own, and what is recorded is enough to find a study there and to know which order asked for it.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Query,
    Resource, Route,
};
use openrunic_database::{
    Filter,
    tables::orders::{ImagingStudy, ImagingStudyStatus},
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// What the identifier of a study looks like: numbers with dots between them.
const STUDY_INSTANCE_UID: &str = r"^\d+(\.\d+)*$";

/// Which imaging studies to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Started at this moment or later.
    pub from: Option<Instant>,
    /// Started before this moment.
    pub to: Option<Instant>,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// For this order.
    pub service_request_id: Option<Uuid>,
    /// With exactly this number, which the order has as well.
    #[schemars(length(min = 1, max = 64))]
    pub accession_number: Option<String>,
    /// With exactly this identifier.
    #[schemars(length(min = 1, max = 64), regex(pattern = STUDY_INSTANCE_UID))]
    pub study_instance_uid: Option<String>,
    /// In this state.
    pub status: Option<ImagingStudyStatus>,
    /// What to sort by.
    #[serde(default)]
    pub sort: StudySort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of imaging studies can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StudySort {
    /// By when they started.
    #[default]
    StartedAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// An imaging study to record. What is not given gets the value the table has for it.
///
/// It never names a report. Reading the pictures comes after taking them, and a study that arrived with
/// a report already would never be on the list of those nobody has read.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewStudy {
    /// Who is on the pictures.
    pub patient_id: Uuid,
    /// The identifier that the device gave the study. No other study has it, and it never changes.
    #[schemars(length(min = 1, max = 64), regex(pattern = STUDY_INSTANCE_UID))]
    pub study_instance_uid: String,
    /// The kinds of device that took the pictures, such as `CT`.
    #[schemars(length(min = 1, max = 20), inner(length(min = 1, max = 16)))]
    pub modalities: Vec<String>,
    /// When it started.
    pub started_at: Instant,
    /// Everything that can also be told later.
    #[serde(flatten)]
    pub details: StudyDetails,
}

impl Rules for NewStudy {}

/// What to correct about an imaging study. What is not mentioned stays as it is.
///
/// The patient and the identifier cannot be corrected, because a study is found in the archive by its
/// identifier. One that is in the wrong chart is marked as an error with its status.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyChange {
    /// The report that says what is on the pictures.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic_report_id: Option<Uuid>,
    /// The kinds of device that took the pictures, such as `CT`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20), inner(length(min = 1, max = 16)))]
    pub modalities: Option<Vec<String>>,
    /// Everything else.
    #[serde(flatten)]
    pub details: StudyDetails,
}

impl Rules for StudyChange {}

/// What there may be to say about an imaging study, when it is recorded and later.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDetails {
    /// From which visit it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// Which order asked for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_request_id: Option<Uuid>,
    /// The number that connects it with that order.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub accession_number: Option<String>,
    /// What it is, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub description: Option<String>,
    /// Whether the pictures can be looked at. They can unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ImagingStudyStatus>,
    /// How many series of pictures there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 10_000))]
    pub number_of_series: Option<i32>,
    /// How many pictures there are.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 1_000_000))]
    pub number_of_instances: Option<i32>,
    /// Where a viewer gets the pictures.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(url, length(max = 2048))]
    pub retrieve_url: Option<String>,
}

/// An imaging study.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who is on the pictures.
    pub patient_id: Uuid,
    /// From which visit it is.
    pub encounter_id: Option<Uuid>,
    /// Which order asked for it.
    pub service_request_id: Option<Uuid>,
    /// The report that says what is on the pictures. Without one nobody has read them yet.
    pub diagnostic_report_id: Option<Uuid>,
    /// The identifier that the device gave the study.
    pub study_instance_uid: String,
    /// The number that connects it with the order.
    pub accession_number: Option<String>,
    /// The kinds of device that took the pictures.
    pub modalities: Vec<String>,
    /// What it is, in words.
    pub description: Option<String>,
    /// Whether the pictures can be looked at.
    pub status: ImagingStudyStatus,
    /// When it started.
    pub started_at: Instant,
    /// How many series of pictures there are.
    pub number_of_series: i32,
    /// How many pictures there are.
    pub number_of_instances: i32,
    /// Where a viewer gets the pictures.
    #[schemars(url)]
    pub retrieve_url: Option<String>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<ImagingStudy> for StudyAnswer {
    fn from(row: ImagingStudy) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            service_request_id: row.service_request_id,
            diagnostic_report_id: row.diagnostic_report_id,
            study_instance_uid: row.study_instance_uid,
            accession_number: row.accession_number,
            modalities: row.modalities,
            description: row.description,
            status: row.status,
            started_at: row.started_at,
            number_of_series: row.number_of_series,
            number_of_instances: row.number_of_instances,
            retrieve_url: row.retrieve_url,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const STUDIES: Resource = Resource {
    path: path::IMAGING_STUDIES,
    one: "imaging study",
    many: "imaging studies",
    operation: "ImagingStudy",
    tag: "imaging",
    read: Permission::ResultRead,
    write: Permission::ResultWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let taken = "That study instance UID is already recorded.";
    vec![
        STUDIES.list(list).describe(
            "The unread list is `status=AVAILABLE` with no `diagnosticReportId`. openrunic is not a \
             PACS: a study here records that pictures exist and where a viewer retrieves them, and \
             holds no image data. `accessionNumber` is what reconciles a study arriving from a \
             modality with the order that asked for it.",
        ),
        STUDIES.create(record).says(409, taken),
        STUDIES.read(read),
        STUDIES.update(correct).says(409, taken),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<StudyQuery>,
) -> Result<Json<Page<StudyAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("serviceRequestId", query.service_request_id)
        .maybe_is("accessionNumber", query.accession_number)
        .maybe_is("studyInstanceUid", query.study_instance_uid)
        .maybe_is("status", query.status)
        .within("startedAt", query.from, query.to);
    let order = query.order.of(match query.sort {
        StudySort::StartedAt => "startedAt",
        StudySort::CreatedAt => "createdAt",
    });
    let page = caller
        .list::<ImagingStudy>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(StudyAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<StudyAnswer>, Problem> {
    Ok(Json(caller.read::<ImagingStudy>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewStudy>,
) -> Result<Created<StudyAnswer>, Problem> {
    let study: ImagingStudy = caller.insert(&new).await?;
    Ok(Created::at(path::imaging_study(study.id), study.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<StudyChange>,
) -> Result<Json<StudyAnswer>, Problem> {
    let study = caller.hold::<ImagingStudy>(id).await?;
    Ok(Json(caller.update(study, &change).await?.into()))
}
