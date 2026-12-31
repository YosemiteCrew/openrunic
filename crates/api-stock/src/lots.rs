//! The cartons at a site: which there are, when they go off, and which of them may be used.

use openrunic_api_core::{
    About, Caller, Direction, Json, Method, Page, Paging, Permission, Problem, Query, Route, needs,
};
use openrunic_database::{
    Filter,
    tables::stock::{StockLot, StockLotStatus},
};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    fields::{refused, sought},
    path,
    shelf::{day, on_the_shelf, status_of},
};

/// Which cartons to list.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockLotQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// At this site. It has to be said, because stock at another one is stock nobody here can reach.
    pub facility_id: Uuid,
    /// Of this item.
    pub item_id: Option<Uuid>,
    /// In this state now. It cannot be asked together with a day.
    pub status: Option<StockLotStatus>,
    /// With exactly this number on it.
    #[serde(default, deserialize_with = "sought")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub lot_number: Option<String>,
    /// That go off before this day. One that never does is not among them.
    pub expiring_before: Option<Day>,
    /// The day on which they are in the state that is reported. Today at the site, unless one is said.
    pub as_of: Option<Day>,
    /// What to sort by.
    #[serde(default)]
    pub sort: StockLotSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What the cartons can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StockLotSort {
    /// By when they go off. Those that never do come last, or first when it goes the other way.
    #[default]
    ExpiresOn,
    /// By when they came.
    ReceivedOn,
    /// By the number on them.
    LotNumber,
    /// By when they were booked in.
    CreatedAt,
}

/// One carton.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockLotAnswer {
    /// Which one.
    pub id: Uuid,
    /// What is in it.
    pub item_id: Uuid,
    /// Where it is.
    pub facility_id: Uuid,
    /// The number printed on it, which is what a recall names.
    pub lot_number: String,
    /// What state it was in on the day that was asked about.
    pub status: StockLotStatus,
    /// The last day it may be used, as printed on it. Nothing when it does not go off.
    pub expires_on: Option<Day>,
    /// When it was opened.
    pub opened_on: Option<Day>,
    /// How many days it may be used once it is open.
    pub beyond_use_days: Option<i32>,
    /// Who made it.
    pub manufacturer: Option<String>,
    /// The NDC code of the package that came.
    pub ndc_code: Option<String>,
    /// When it came.
    pub received_on: Day,
    /// When it was booked in.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl StockLotAnswer {
    /// The carton in the state it was in on some day. The state is asked for, and not taken from the
    /// row, because the row only knows the one it is in now.
    fn in_state(row: StockLot, status: StockLotStatus) -> Self {
        Self {
            id: row.id,
            item_id: row.item_id,
            facility_id: row.facility_id,
            lot_number: row.lot_number,
            status,
            expires_on: row.expires_on,
            opened_on: row.opened_on,
            beyond_use_days: row.beyond_use_days,
            manufacturer: row.manufacturer,
            ndc_code: row.ndc_code,
            received_on: row.received_on,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::LOTS,
        needs(Permission::InventoryRead, list),
        About {
            operation: "listStockLots",
            tag: "inventory",
            summary: "List the cartons at one site.",
            description: "`facilityId` is required rather than optional, so that a site without a grant \
                is refused rather than answered with an empty list.\n\n`status` on each lot is the status \
                in force on `asOf`, resolved from the recorded history rather than read off the column, \
                so a question about the first of the month is answered with the state on the first. \
                `asOf` defaults to today at the site. The `status` *filter* narrows on the column the \
                database can index, which is the status now, so the two cannot be combined: the pair \
                would page one question and answer another.",
            answers: &[(200, "One page of lots.")],
        },
    )
    .says(404, "No such facility.")
    .says(422, "A status and a day were asked for at once.")
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<StockLotQuery>,
) -> Result<Json<Page<StockLotAnswer>>, Problem> {
    // The list is narrowed by the state the cartons are in now, and says the one they were in then. For
    // most cartons that is the same, so nobody would notice that the page answers half of each question.
    if query.status.is_some() && query.as_of.is_some() {
        return Err(refused(
            "Ask for a status filter or an as-of date, not both.",
            "asOf",
            "cannot be combined with status",
        ));
    }
    let filter = Filter::default()
        .is("facilityId", query.facility_id)
        .maybe_is("itemId", query.item_id)
        .maybe_is("status", query.status)
        .maybe_is("lotNumber", query.lot_number)
        .within("expiresOn", None::<Day>, query.expiring_before);
    let order = match query.sort {
        StockLotSort::ExpiresOn => query.order.of("expiresOn"),
        StockLotSort::ReceivedOn => query.order.of("receivedOn"),
        StockLotSort::LotNumber => query.order.of("lotNumber"),
        StockLotSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<StockLot>(&filter, &[order], query.paging)
        .await?;
    let day = day(caller, query.facility_id, query.as_of).await?;
    let lots = on_the_shelf(caller, &page).await?;
    let mut states = lots.iter().map(|lot| status_of(lot, day));
    Ok(Json(page.map(|row| {
        let now = row.status;
        StockLotAnswer::in_state(row, states.next().unwrap_or(now))
    })))
}
