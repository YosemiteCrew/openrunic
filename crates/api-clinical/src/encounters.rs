//! Visits: opening one, what happens to it, and signing it when it is over.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Id, Json, Method, Page, Paging, Permission,
    Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::clinical::{Encounter, EncounterClass, EncounterStatus},
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::path;

/// Which visits to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this patient.
    pub patient_id: Option<Uuid>,
    /// At this site.
    pub facility_id: Option<Uuid>,
    /// With this provider.
    pub provider_id: Option<Uuid>,
    /// In this state.
    pub status: Option<EncounterStatus>,
    /// Begun at this moment or later.
    pub from: Option<Instant>,
    /// Begun before this moment. So a day is from its midnight to the next one.
    pub to: Option<Instant>,
    /// What to sort by.
    #[serde(default)]
    pub sort: EncounterSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of visits can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EncounterSort {
    /// By when they began.
    #[default]
    StartedAt,
    /// By when they were recorded.
    CreatedAt,
}

/// A visit to record.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewEncounter {
    /// Where it is.
    pub facility_id: Uuid,
    /// Whose it is.
    pub patient_id: Uuid,
    /// Who it is with.
    pub provider_id: Uuid,
    /// What it was booked as. A booking has one visit and no more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appointment_id: Option<Uuid>,
    /// How it takes place. The patient comes here unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<EncounterClass>,
    /// What state it is in. It is planned unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<EncounterStatus>,
    /// The code of the reason for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: Option<String>,
    /// The reason in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reason_text: Option<String>,
    /// When it began.
    pub started_at: Instant,
    /// When it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Instant>,
}

impl Rules for NewEncounter {
    fn check(&self, broken: &mut Broken<'_>) {
        let in_order = self.ended_at.is_none_or(|end| end >= self.started_at);
        broken.unless(in_order, "endedAt", ENDS_AFTER_IT_BEGAN);
    }
}

const ENDS_AFTER_IT_BEGAN: &str = "endedAt must not precede startedAt";

/// What to change about a visit. What is not mentioned stays as it is.
///
/// The patient and the site cannot be changed. A visit in the wrong chart was entered in error, and the
/// right one is recorded next to it, so that whoever reads the chart later can see both.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterChange {
    /// What state it is in now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<EncounterStatus>,
    /// How it takes place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<EncounterClass>,
    /// Who it is with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<Uuid>,
    /// The code of the reason for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub reason_code: Option<String>,
    /// The reason in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub reason_text: Option<String>,
    /// When it ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Instant>,
}

impl Rules for EncounterChange {}

/// A visit.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncounterAnswer {
    /// Which one.
    pub id: Uuid,
    /// Where it is.
    pub facility_id: Uuid,
    /// Whose it is.
    pub patient_id: Uuid,
    /// Who it is with.
    pub provider_id: Uuid,
    /// What it was booked as.
    pub appointment_id: Option<Uuid>,
    /// How it takes place.
    pub class: EncounterClass,
    /// What state it is in.
    pub status: EncounterStatus,
    /// The code of the reason for it.
    pub reason_code: Option<String>,
    /// The reason in words.
    pub reason_text: Option<String>,
    /// When it began.
    pub started_at: Instant,
    /// When it ended.
    pub ended_at: Option<Instant>,
    /// When it was signed.
    pub signed_at: Option<Instant>,
    /// Who signed it.
    pub signed_by_id: Option<Uuid>,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Encounter> for EncounterAnswer {
    fn from(row: Encounter) -> Self {
        Self {
            id: row.id,
            facility_id: row.facility_id,
            patient_id: row.patient_id,
            provider_id: row.provider_id,
            appointment_id: row.appointment_id,
            class: row.class,
            status: row.status,
            reason_code: row.reason_code,
            reason_text: row.reason_text,
            started_at: row.started_at,
            ended_at: row.ended_at,
            signed_at: row.signed_at,
            signed_by_id: row.signed_by_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const ENCOUNTERS: Resource = Resource {
    path: path::ENCOUNTERS,
    one: "encounter",
    many: "encounters",
    operation: "Encounter",
    tag: "encounters",
    read: Permission::EncounterRead,
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        ENCOUNTERS.list(list).describe(
            "The visit list for a chart is `patientId`; a site day is `facilityId` plus \
             `from`/`to`, where `from` is inclusive and `to` exclusive.",
        ),
        ENCOUNTERS
            .create(open)
            .says(409, "The appointment has a visit already."),
        ENCOUNTERS.read(read),
        ENCOUNTERS
            .update(change)
            .says(409, "The visit cannot move to that status from this one."),
        Route::new(
            Method::POST,
            path::sign_encounter("{id}"),
            needs(Permission::EncounterWrite, sign),
            About {
                operation: "signEncounter",
                tag: "encounters",
                summary: "Sign a completed visit.",
                description: "Records the attestation against the acting principal. Only a \
                              `COMPLETED` visit can be signed, and only once: a second signature \
                              is refused rather than silently ignored.",
                answers: &[(200, "The encounter, as it now stands.")],
            },
        )
        .id_is("Encounter id (UUIDv7).")
        .says(409, "The visit is not completed, or it is already signed."),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<EncounterQuery>,
) -> Result<Json<Page<EncounterAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("facilityId", query.facility_id)
        .maybe_is("providerId", query.provider_id)
        .maybe_is("status", query.status)
        .within("startedAt", query.from, query.to);
    let order = match query.sort {
        EncounterSort::StartedAt => query.order.of("startedAt"),
        EncounterSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Encounter>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(EncounterAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<EncounterAnswer>, Problem> {
    Ok(Json(caller.read::<Encounter>(id).await?.into()))
}

async fn open(
    caller: &mut Caller,
    Body(new): Body<NewEncounter>,
) -> Result<Created<EncounterAnswer>, Problem> {
    let visit: Encounter = caller.insert(&new).await?;
    Ok(Created::at(path::encounter(visit.id), visit.into()))
}

/// What can become of a visit.
///
/// Every one of them can turn out to have been entered in error, also one that was cancelled. It is not
/// deleted then, because a note, a charge or a result that names it has to keep pointing at something.
/// A visit that was cancelled and takes place after all is another visit, and the diary has to show two.
const fn next(status: EncounterStatus) -> &'static [EncounterStatus] {
    use EncounterStatus::{Cancelled, Completed, EnteredInError, InProgress, OnHold, Planned};
    match status {
        Planned => &[InProgress, Cancelled, EnteredInError],
        InProgress => &[OnHold, Completed, Cancelled, EnteredInError],
        OnHold => &[InProgress, Cancelled, EnteredInError],
        Completed | Cancelled => &[EnteredInError],
        EnteredInError => &[],
    }
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<EncounterChange>,
) -> Result<Json<EncounterAnswer>, Problem> {
    let visit = caller.hold::<Encounter>(id).await?;
    // Naming the state it is in already moves nothing.
    if let Some(status) = change.status.filter(|status| *status != visit.status) {
        transition("visit", visit.status, status, next(visit.status))?;
    }
    if change.ended_at.is_some_and(|end| end < visit.started_at) {
        return Err(Problem::invalid("endedAt", ENDS_AFTER_IT_BEGAN));
    }
    Ok(Json(caller.update(visit, &change).await?.into()))
}

/// A signature is for what was written down about a visit, so there can be none before it is over.
async fn sign(caller: &mut Caller, Id(id): Id) -> Result<Json<EncounterAnswer>, Problem> {
    let visit = caller.hold::<Encounter>(id).await?;
    let over = EncounterStatus::Completed;
    let signable: &[_] = if visit.status == over { &[over] } else { &[] };
    transition("visit", visit.status, over, signable)?;
    if visit.signed_at.is_some() {
        // It is not answered as if it were the first one again. Whoever sends it believes that their own
        // name goes under the visit, and the name that stays there is the first.
        transition("visit's signature", "SIGNED", "SIGNED", &[])?;
    }
    let signature = json!({ "signedAt": caller.now(), "signedById": caller.user().await? });
    Ok(Json(caller.update(visit, &signature).await?.into()))
}
