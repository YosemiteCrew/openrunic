//! What a patient takes, however it was learned: they said so, it was prescribed, or it came with
//! papers from elsewhere.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Id, Json, Page, Paging, Permission, Problem, Query,
    Resource, Route, screening::Listed,
};
use openrunic_database::{
    Filter,
    tables::clinical::{MedicationSource, MedicationStatement, MedicationStatementStatus},
};
use openrunic_schema::{Day, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{path, prescriptions::keeps_its_name};

/// Which medication statements to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationStatementQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// In the chart of this patient.
    pub patient_id: Option<Uuid>,
    /// From this visit.
    pub encounter_id: Option<Uuid>,
    /// In this state. What a patient takes now is active.
    pub status: Option<MedicationStatementStatus>,
    /// What to sort by.
    #[serde(default)]
    pub sort: MedicationStatementSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of medication statements can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MedicationStatementSort {
    /// By when it was learned.
    #[default]
    ReportedAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// A medicine that a patient takes, took, or is going to take.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewMedicationStatement {
    /// Who takes it.
    pub patient_id: Uuid,
    /// At which visit it came up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encounter_id: Option<Uuid>,
    /// The RxNorm code of the medicine.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub rxnorm_code: Option<String>,
    /// What the medicine is called.
    #[schemars(length(min = 1, max = 512))]
    pub display: String,
    /// How they take it, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub sig_text: Option<String>,
    /// Whether they take it. They do now unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<MedicationStatementStatus>,
    /// How it was learned. The patient said so unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<MedicationSource>,
    /// The first day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_start: Option<Day>,
    /// The last day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_end: Option<Day>,
    /// What else there is to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
}

impl Rules for NewMedicationStatement {}

/// What to change about a medication statement. What is not mentioned stays as it is.
///
/// Neither the patient nor the code can be changed. Another medicine is another statement, and one in
/// the wrong chart was entered in error.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationStatementChange {
    /// Whether they take it. When they do, or are going to, a last day that is over is taken away, unless one comes with
    /// the change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<MedicationStatementStatus>,
    /// How it was learned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<MedicationSource>,
    /// What the medicine is called. Only one without a code can be called something else, because the code stays as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 512))]
    pub display: Option<String>,
    /// How they take it, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub sig_text: Option<String>,
    /// The last day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_end: Option<Day>,
    /// What else there is to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
}

impl Rules for MedicationStatementChange {}

/// A medicine that a patient takes, took, or is going to take.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationStatementAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who takes it.
    pub patient_id: Uuid,
    /// At which visit it came up.
    pub encounter_id: Option<Uuid>,
    /// The RxNorm code of the medicine.
    pub rxnorm_code: Option<String>,
    /// What the medicine is called.
    pub display: String,
    /// How they take it, in words.
    pub sig_text: Option<String>,
    /// Whether they take it.
    pub status: MedicationStatementStatus,
    /// How it was learned.
    pub source: MedicationSource,
    /// The first day.
    pub effective_start: Option<Day>,
    /// The last day.
    pub effective_end: Option<Day>,
    /// When it was learned.
    pub reported_at: Instant,
    /// What else there is to say.
    pub note: Option<String>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<MedicationStatement> for MedicationStatementAnswer {
    fn from(row: MedicationStatement) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            encounter_id: row.encounter_id,
            rxnorm_code: row.rxnorm_code,
            display: row.display,
            sig_text: row.sig_text,
            status: row.status,
            source: row.source,
            effective_start: row.effective_start,
            effective_end: row.effective_end,
            reported_at: row.reported_at,
            note: row.note,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

impl Listed for MedicationStatementAnswer {
    fn medicine(&self) -> (Option<&str>, &str) {
        (self.rxnorm_code.as_deref(), &self.display)
    }

    fn status(&self) -> MedicationStatementStatus {
        self.status
    }

    fn last_day(&self) -> Option<Day> {
        self.effective_end
    }

    fn changed_at(&self) -> Instant {
        self.updated_at
    }
}

const STATEMENTS: Resource = Resource {
    path: path::STATEMENTS,
    one: "medication statement",
    many: "medication statements",
    operation: "MedicationStatement",
    tag: "medications",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        STATEMENTS.list(list).describe(
            "What the patient is taking, however it was learned. The active medication list is \
             `patientId` plus `status=ACTIVE`.",
        ),
        STATEMENTS.create(report),
        STATEMENTS.read(read),
        STATEMENTS.update(amend),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<MedicationStatementQuery>,
) -> Result<Json<Page<MedicationStatementAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("encounterId", query.encounter_id)
        .maybe_is("status", query.status);
    let order = match query.sort {
        MedicationStatementSort::ReportedAt => query.order.of("reportedAt"),
        MedicationStatementSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<MedicationStatement>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(MedicationStatementAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<MedicationStatementAnswer>, Problem> {
    Ok(Json(caller.read::<MedicationStatement>(id).await?.into()))
}

/// What is written when somebody reports a medicine, which is what they said and when.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reported {
    #[serde(flatten)]
    new: NewMedicationStatement,
    reported_at: Instant,
}

async fn report(
    caller: &mut Caller,
    Body(new): Body<NewMedicationStatement>,
) -> Result<Created<MedicationStatementAnswer>, Problem> {
    let reported_at = caller.now();
    let statement: MedicationStatement = caller.insert(&Reported { new, reported_at }).await?;
    Ok(Created::at(path::statement(statement.id), statement.into()))
}

/// Whether somebody takes a medicine, or is about to.
#[must_use]
pub const fn is_taken(status: MedicationStatementStatus) -> bool {
    matches!(
        status,
        MedicationStatementStatus::Active | MedicationStatementStatus::Intended
    )
}

/// Whether the last day of a medicine is over. On the day itself they still take it, unless they have stopped already.
///
/// To whoever reads the chart elsewhere an end means that it is over. So one that they take again does not keep a day
/// like that.
#[must_use]
pub fn is_over(status: MedicationStatementStatus, last_day: Option<Day>, today: Day) -> bool {
    last_day.is_some_and(|last| last < today || (last == today && !is_taken(status)))
}

async fn amend(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<MedicationStatementChange>,
) -> Result<Json<MedicationStatementAnswer>, Problem> {
    let mut statement = caller.hold::<MedicationStatement>(id).await?;
    let is_coded = statement.rxnorm_code.is_some();
    keeps_its_name(is_coded, &statement.display, change.display.as_deref())?;
    let goes_on = change.status.is_some_and(is_taken) && change.effective_end.is_none();
    let (status, last_day) = (statement.status, statement.effective_end);
    if goes_on && is_over(status, last_day, caller.now().day()) {
        statement = statement.emptying("effectiveEnd");
    }
    Ok(Json(caller.update(statement, &change).await?.into()))
}
