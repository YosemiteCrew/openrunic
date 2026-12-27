//! Fills: each time a prescribed medicine was handed out.
//!
//! A fill is written when the medicine leaves the shelf, together with the stock it takes away. So it is
//! read here and never written.

use openrunic_api_core::{
    Caller, Direction, Id, Json, Page, Paging, Permission, Problem, Query, Resource, Route,
};
use openrunic_database::{Filter, tables::clinical::PrescriptionFill};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which fills to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionFillQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// For this patient.
    pub patient_id: Option<Uuid>,
    /// Of this prescription.
    pub prescription_id: Option<Uuid>,
    /// What to sort by.
    #[serde(default)]
    pub sort: PrescriptionFillSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of fills can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PrescriptionFillSort {
    /// By the day the medicine was handed out.
    #[default]
    FilledOn,
    /// By when they were recorded.
    CreatedAt,
}

/// One time that a prescribed medicine was handed out.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrescriptionFillAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who it was for.
    pub patient_id: Uuid,
    /// The prescription.
    pub prescription_id: Uuid,
    /// The entry in the stock book that took the medicine off the shelf.
    pub stock_posting_id: Uuid,
    /// The day it was handed out.
    pub filled_on: Day,
    /// When it was recorded.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<PrescriptionFill> for PrescriptionFillAnswer {
    fn from(row: PrescriptionFill) -> Self {
        Self {
            id: row.id,
            patient_id: row.patient_id,
            prescription_id: row.prescription_id,
            stock_posting_id: row.stock_posting_id,
            filled_on: row.filled_on,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const FILLS: Resource = Resource {
    path: path::FILLS,
    one: "prescription fill",
    many: "prescription fills",
    operation: "PrescriptionFill",
    tag: "medications",
    read: Permission::EncounterRead,
    // No route here writes one.
    write: Permission::EncounterWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        FILLS.list(list).describe(
            "Returns fills recorded on dispense. A fill is append-only and carries the stock posting \
             that created it. Query by `patientId` and/or `prescriptionId`.",
        ),
        FILLS.read(read).describe(
            "Returns the fill with its stock posting reference and the date it was filled.",
        ),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<PrescriptionFillQuery>,
) -> Result<Json<Page<PrescriptionFillAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("patientId", query.patient_id)
        .maybe_is("prescriptionId", query.prescription_id);
    let order = match query.sort {
        PrescriptionFillSort::FilledOn => query.order.of("filledOn"),
        PrescriptionFillSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<PrescriptionFill>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(PrescriptionFillAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<PrescriptionFillAnswer>, Problem> {
    Ok(Json(caller.read::<PrescriptionFill>(id).await?.into()))
}
