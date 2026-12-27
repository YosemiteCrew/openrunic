//! Facilities: the places where a practice sees patients.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Flag, Id, Json, Page, Paging, Permission, Problem,
    Query, Resource, Route, time_zone,
};
use openrunic_database::{Filter, tables::practice::Facility};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which facilities to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacilityQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Whether it is open.
    pub active: Option<Flag>,
    /// This is somewhere in the name or the code.
    #[schemars(length(min = 1, max = 128))]
    pub q: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: FacilitySort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of facilities can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FacilitySort {
    /// By name.
    #[default]
    Name,
    /// By code.
    Code,
    /// By when it was added.
    CreatedAt,
}

/// A facility to add.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewFacility {
    /// What it is called.
    #[schemars(length(min = 1, max = 256))]
    pub name: String,
    /// The short name on the screen and on what is printed.
    #[schemars(length(min = 1, max = 32))]
    pub code: String,
    /// Everything that can be told later.
    #[serde(flatten)]
    pub details: FacilityDetails,
}

impl Rules for NewFacility {
    fn check(&self, broken: &mut Broken<'_>) {
        self.details.check(broken);
    }
}

/// What to change about a facility. What is not mentioned stays as it is.
///
/// The code cannot be changed. It stands on documents that were printed long ago.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacilityChange {
    /// What it is called.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub name: Option<String>,
    /// Everything else.
    #[serde(flatten)]
    pub details: FacilityDetails,
}

impl Rules for FacilityChange {
    fn check(&self, broken: &mut Broken<'_>) {
        self.details.check(broken);
    }
}

/// What there may be to say about a facility besides its name and its code.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacilityDetails {
    /// The number that payers know it by.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub npi: Option<String>,
    /// What kind of place it is on a claim, such as `11` for an office.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 8))]
    pub pos_code: Option<String>,
    /// Its time zone, such as `America/New_York`. It is UTC unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub timezone: Option<String>,
    /// The first line of the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub address_line1: Option<String>,
    /// The second line of the address.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub address_line2: Option<String>,
    /// The city.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub city: Option<String>,
    /// The state.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub state: Option<String>,
    /// The postal code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 16))]
    pub postal_code: Option<String>,
    /// The country, in two letters. It is the United States unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(equal = 2))]
    pub country: Option<String>,
    /// The number to call.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 3, max = 32))]
    pub phone: Option<String>,
    /// Whether it is open. It is unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}

/// A time zone has to be one that everything else can work with. The day of a visit, of a dose and of a
/// bill is the day it is at the facility, and with a zone that nobody knows there would be none.
impl Rules for FacilityDetails {
    fn check(&self, broken: &mut Broken<'_>) {
        let is_known = |zone: &String| time_zone(zone).is_some();
        broken.unless(
            self.timezone.as_ref().is_none_or(is_known),
            "timezone",
            "must be an IANA time zone name, such as America/New_York",
        );
    }
}

/// What somebody had seen of a facility when they changed it. Without it the change is made whatever anybody else
/// has written there since.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the facility as it was read. When somebody has changed it since then, nothing is done.
    pub unchanged_since: Option<Instant>,
}

/// A facility.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacilityAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// What it is called.
    pub name: String,
    /// The short name on the screen and on what is printed.
    pub code: String,
    /// The number that payers know it by.
    pub npi: Option<String>,
    /// What kind of place it is on a claim.
    pub pos_code: Option<String>,
    /// Its time zone.
    pub timezone: String,
    /// Where it is.
    pub address: FacilityAddress,
    /// The number to call.
    pub phone: Option<String>,
    /// Whether it is open.
    pub active: bool,
    /// When it was added.
    pub created_at: Instant,
    /// When it was changed last.
    pub updated_at: Instant,
}

/// Where a facility is.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FacilityAddress {
    /// The first line.
    pub line1: Option<String>,
    /// The second line.
    pub line2: Option<String>,
    /// The city.
    pub city: Option<String>,
    /// The state.
    pub state: Option<String>,
    /// The postal code.
    pub postal_code: Option<String>,
    /// The country, in two letters.
    pub country: String,
}

impl From<Facility> for FacilityAnswer {
    fn from(row: Facility) -> Self {
        Self {
            id: row.id,
            name: row.name,
            code: row.code,
            npi: row.npi,
            pos_code: row.pos_code,
            timezone: row.timezone,
            address: FacilityAddress {
                line1: row.address_line1,
                line2: row.address_line2,
                city: row.city,
                state: row.state,
                postal_code: row.postal_code,
                country: row.country,
            },
            phone: row.phone,
            active: row.active,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const FACILITIES: Resource = Resource {
    path: path::FACILITIES,
    one: "facility",
    many: "facilities",
    operation: "Facility",
    tag: "facilities",
    read: Permission::FacilityRead,
    write: Permission::FacilityWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        FACILITIES
            .list(list)
            .describe("`q` is free text over the name and the short code."),
        FACILITIES
            .create(add)
            .says(409, "That facility code is taken."),
        FACILITIES.read(read),
        FACILITIES
            .update(correct)
            .says(409, "Somebody has changed the facility since it was read."),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<FacilityQuery>,
) -> Result<Json<Page<FacilityAnswer>>, Problem> {
    let sought = |filter: Filter, sought: String| {
        filter.either(["name", "code"].map(|column| Filter::default().contains(column, &sought)))
    };
    let filter = Filter::default()
        .maybe_is("active", query.active)
        .given(query.q, sought);
    let order = query.order.of(match query.sort {
        FacilitySort::Name => "name",
        FacilitySort::Code => "code",
        FacilitySort::CreatedAt => "createdAt",
    });
    let page = caller
        .list::<Facility>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(FacilityAnswer::from)))
}

async fn add(
    caller: &mut Caller,
    Body(new): Body<NewFacility>,
) -> Result<Created<FacilityAnswer>, Problem> {
    let facility = caller.insert::<Facility>(&new).await?;
    Ok(Created::at(path::facility(facility.id), facility.into()))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<FacilityAnswer>, Problem> {
    Ok(Json(caller.read::<Facility>(id).await?.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    Change(change): Change<FacilityChange>,
) -> Result<Json<FacilityAnswer>, Problem> {
    let facility = caller.hold::<Facility>(id).await?;
    if seen
        .unchanged_since
        .is_some_and(|at| at != facility.updated_at)
    {
        let why = "Somebody has changed this facility since it was read. Read it again first.";
        return Err(Problem::conflict(why));
    }
    Ok(Json(caller.update(facility, &change).await?.into()))
}
