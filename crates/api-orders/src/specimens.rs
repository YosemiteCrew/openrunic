//! Specimens: what was taken from a patient for an order, and whether the laboratory could use it.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Handler, Id, Json, MaybeBody, Method, Nothing,
    Page, Paging, Permission, Problem, Query, Resource, Route, needs, transition,
};
use openrunic_database::{
    Filter,
    tables::orders::{Specimen, SpecimenStatus},
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{WRONG_STATE, path};

/// Which specimens to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecimenQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// From this patient.
    pub patient_id: Option<Uuid>,
    /// For this order.
    pub service_request_id: Option<Uuid>,
    /// In this state.
    pub status: Option<SpecimenStatus>,
    /// With exactly this number on the tube.
    #[schemars(length(min = 1, max = 64))]
    pub accession_number: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: SpecimenSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of specimens can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SpecimenSort {
    /// By when they were taken.
    #[default]
    CollectedAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// A specimen to record. What is not given gets the value the table has for it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSpecimen {
    /// Who it is from.
    pub patient_id: Uuid,
    /// For which order it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_request_id: Option<Uuid>,
    /// Whether it can be used. It can unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<SpecimenStatus>,
    /// The code of what it is.
    #[schemars(length(min = 1, max = 64))]
    pub type_code: String,
    /// What it is, in words.
    #[schemars(length(min = 1, max = 512))]
    pub type_display: String,
    /// When it arrived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at: Option<Instant>,
    /// Why it cannot be used. One that is unsatisfactory has to say so.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub rejection_reason: Option<String>,
    /// Everything that can still be corrected later.
    #[serde(flatten)]
    pub details: SpecimenChange,
}

impl Rules for NewSpecimen {
    fn check(&self, broken: &mut Broken<'_>) {
        let unsatisfactory = self.status == Some(SpecimenStatus::Unsatisfactory);
        broken.unless(
            !unsatisfactory || self.rejection_reason.is_some(),
            "rejectionReason",
            "an unsatisfactory specimen must record why it was rejected",
        );
        let (collected, received) = (self.details.collected_at, self.received_at);
        broken.unless(
            collected.is_none() || received.is_none() || received >= collected,
            "receivedAt",
            "receivedAt must not precede collectedAt",
        );
        self.details.check(broken);
    }
}

/// What to correct about a specimen. What is not mentioned stays as it is.
///
/// Its state is not something to correct. It is received and turned down at an address of its own.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecimenChange {
    /// The number on the tube. No other specimen of the practice has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub accession_number: Option<String>,
    /// The code of how it was taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub collection_method_code: Option<String>,
    /// The code of where on the body it was taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub body_site_code: Option<String>,
    /// When it was taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collected_at: Option<Instant>,
    /// Who took it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collected_by_id: Option<Uuid>,
    /// What it is kept in.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub container_type: Option<String>,
    /// How much of it there is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub volume_value: Option<f64>,
    /// The unit that is measured in, such as `mL`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub volume_unit: Option<String>,
    /// What else there is to say about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 20_000))]
    pub note: Option<String>,
}

impl Rules for SpecimenChange {
    fn check(&self, broken: &mut Broken<'_>) {
        // The database has room for seven digits, and three decimals to which it rounds. None at all is not
        // reported here, because the description of the field does.
        let kept = |volume| volume <= 0.0 || (0.000_5..9_999_999.999_5).contains(&volume);
        broken.unless(
            self.volume_value.is_none_or(kept),
            "volumeValue",
            "expected a number from 0.001 to 9999999.999",
        );
    }
}

/// Why a specimen cannot be used.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    /// What was wrong with it, so that whoever took it can do better the next time.
    #[schemars(length(min = 1, max = 256))]
    pub rejection_reason: String,
}

impl Rules for Rejection {}

/// A specimen.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpecimenAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it is from.
    pub patient_id: Uuid,
    /// For which order it is.
    pub service_request_id: Option<Uuid>,
    /// Whether it can be used.
    pub status: SpecimenStatus,
    /// The number on the tube.
    pub accession_number: Option<String>,
    /// The code of what it is.
    pub type_code: String,
    /// What it is, in words.
    pub type_display: String,
    /// The code of how it was taken.
    pub collection_method_code: Option<String>,
    /// The code of where on the body it was taken.
    pub body_site_code: Option<String>,
    /// When it was taken.
    pub collected_at: Option<Instant>,
    /// Who took it.
    pub collected_by_id: Option<Uuid>,
    /// When it arrived.
    pub received_at: Option<Instant>,
    /// What it is kept in.
    pub container_type: Option<String>,
    /// How much of it there is.
    pub volume_value: Option<f64>,
    /// The unit that is measured in.
    pub volume_unit: Option<String>,
    /// Why it cannot be used.
    pub rejection_reason: Option<String>,
    /// What else there is to say about it.
    pub note: Option<String>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Specimen> for SpecimenAnswer {
    fn from(row: Specimen) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            service_request_id: row.service_request_id,
            status: row.status,
            accession_number: row.accession_number,
            type_code: row.type_code,
            type_display: row.type_display,
            collection_method_code: row.collection_method_code,
            body_site_code: row.body_site_code,
            collected_at: row.collected_at,
            collected_by_id: row.collected_by_id,
            received_at: row.received_at,
            container_type: row.container_type,
            volume_value: row.volume_value,
            volume_unit: row.volume_unit,
            rejection_reason: row.rejection_reason,
            note: row.note,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const SPECIMENS: Resource = Resource {
    path: path::SPECIMENS,
    one: "specimen",
    many: "specimens",
    operation: "Specimen",
    tag: "orders",
    read: Permission::OrderRead,
    write: Permission::OrderWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    let taken = "That accession number belongs to another specimen.";
    vec![
        SPECIMENS.list(list).describe(
            "The collection worklist is `serviceRequestId`; the accessioning desk looks a tube up by \
             `accessionNumber`.",
        ),
        SPECIMENS.create(record).says(409, taken),
        SPECIMENS.read(read),
        SPECIMENS.update(correct).says(409, taken),
        step(
            path::receive_specimen("{id}"),
            needs(SPECIMENS.write, receive),
            "receiveSpecimen",
            "Accession a specimen.",
            "Stamps `receivedAt`. Refused when the specimen carries no collection time, because a \
             specimen cannot arrive before it exists.",
        ),
        step(
            path::reject_specimen("{id}"),
            needs(SPECIMENS.write, reject),
            "rejectSpecimen",
            "Reject a specimen as unsatisfactory.",
            "Requires `rejectionReason`, mirroring the refinement on the create contract: \
             \"rejected\" on its own tells the collecting clinician nothing about what to do \
             differently.",
        ),
    ]
}

fn step(
    path: String,
    handler: Handler,
    operation: &'static str,
    summary: &'static str,
    description: &'static str,
) -> Route {
    let about = About {
        operation,
        tag: SPECIMENS.tag,
        summary,
        description,
        answers: &[(200, "The specimen after the move.")],
    };
    Route::new(Method::POST, path, handler, about)
        .id_is("The specimen's id (UUIDv7).")
        .says(409, WRONG_STATE)
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<SpecimenQuery>,
) -> Result<Json<Page<SpecimenAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("serviceRequestId", query.service_request_id)
        .maybe_is("status", query.status)
        .maybe_is("accessionNumber", query.accession_number);
    let order = query.order.of(match query.sort {
        SpecimenSort::CollectedAt => "collectedAt",
        SpecimenSort::CreatedAt => "createdAt",
    });
    let page = caller
        .list::<Specimen>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(SpecimenAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<SpecimenAnswer>, Problem> {
    Ok(Json(caller.read::<Specimen>(id).await?.into()))
}

async fn record(
    caller: &mut Caller,
    Body(new): Body<NewSpecimen>,
) -> Result<Created<SpecimenAnswer>, Problem> {
    let specimen: Specimen = caller.insert(&new).await?;
    Ok(Created::at(path::specimen(specimen.id), specimen.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<SpecimenChange>,
) -> Result<Json<SpecimenAnswer>, Problem> {
    let specimen = caller.hold::<Specimen>(id).await?;
    Ok(Json(caller.update(specimen, &change).await?.into()))
}

async fn receive(
    caller: &mut Caller,
    Id(id): Id,
    _: MaybeBody<Nothing>,
) -> Result<Json<SpecimenAnswer>, Problem> {
    let specimen = caller.hold::<Specimen>(id).await?;
    if specimen.collected_at.is_none() {
        // Nothing arrives before it exists. Somebody has scanned the wrong label, and has to hear that.
        return Err(Problem::conflict(
            "That specimen has no collection time, so it cannot be received.",
        ));
    }
    let received = json!({ "receivedAt": caller.now() });
    Ok(Json(caller.update(specimen, &received).await?.into()))
}

/// What can become of a specimen.
///
/// One that was turned down stays turned down. It cannot be made good again, and somebody has to take
/// another.
const fn next(status: SpecimenStatus) -> &'static [SpecimenStatus] {
    use SpecimenStatus::{Available, EnteredInError, Unavailable, Unsatisfactory};
    match status {
        Available => &[Unavailable, Unsatisfactory, EnteredInError],
        Unavailable => &[Available, Unsatisfactory, EnteredInError],
        Unsatisfactory => &[EnteredInError],
        EnteredInError => &[],
    }
}

async fn reject(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(rejection): MaybeBody<Rejection>,
) -> Result<Json<SpecimenAnswer>, Problem> {
    let specimen = caller.hold::<Specimen>(id).await?;
    let to = SpecimenStatus::Unsatisfactory;
    transition("specimen", specimen.status, to, next(specimen.status))?;
    let rejected = json!({ "status": to, "rejectionReason": rejection.rejection_reason });
    Ok(Json(caller.update(specimen, &rejected).await?.into()))
}
