//! Users: everybody who works with the software. A clinician is a user who sees patients.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Json, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, needs,
};
use openrunic_database::{
    Filter,
    tables::practice::{User, UserFacility, UserStatus},
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Which users to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// In this state.
    pub status: Option<UserStatus>,
    /// Whether they see patients.
    pub is_provider: Option<Flag>,
    /// This is somewhere in the given name, the family name or the email address.
    #[schemars(length(min = 1, max = 128))]
    pub q: Option<String>,
    /// What to sort by.
    #[serde(default)]
    pub sort: UserSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of users can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UserSort {
    /// By family name, and by given name among those who share it.
    #[default]
    FamilyName,
    /// By email address.
    Email,
    /// By when they were added.
    CreatedAt,
}

/// A user to add.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewUser {
    /// The address they are known by.
    #[schemars(email, length(max = 320))]
    pub email: String,
    /// The given name.
    #[schemars(length(min = 1, max = 128))]
    pub given_name: String,
    /// The family name.
    #[schemars(length(min = 1, max = 128))]
    pub family_name: String,
    /// Everything that can be told later.
    #[serde(flatten)]
    pub details: UserDetails,
}

impl Rules for NewUser {}

/// What to change about a user. What is not mentioned stays as it is.
///
/// The email address cannot be changed. It is what says who somebody is, and everything that was ever
/// done under it would then be the work of somebody else.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserChange {
    /// The given name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub given_name: Option<String>,
    /// The family name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub family_name: Option<String>,
    /// Everything else.
    #[serde(flatten)]
    pub details: UserDetails,
}

impl Rules for UserChange {}

/// What there may be to say about a user besides the name.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDetails {
    /// What stands behind the name, such as `MD` or `RN`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub credential: Option<String>,
    /// The number that payers and pharmacies know a clinician by.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub npi: Option<String>,
    /// The number a clinician prescribes controlled medicines under. No answer ever has it in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub dea: Option<String>,
    /// What a clinician is trained in, as a code of the provider taxonomy.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 64))]
    pub taxonomy_code: Option<String>,
    /// Whether they see patients. They do not unless it is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_provider: Option<bool>,
    /// The language and the region they work in, such as `en-US`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 2, max = 16))]
    pub locale: Option<String>,
    /// Whether they are invited, at work, or not any more. They are invited unless something else is
    /// said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<UserStatus>,
}

/// A user.
///
/// That they have a number to prescribe controlled medicines under is left out on purpose. It is one
/// that somebody else could use, and this answer goes to everybody who picks a clinician from a list.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// The address they are known by.
    pub email: String,
    /// The given name.
    pub given_name: String,
    /// The family name.
    pub family_name: String,
    /// What stands behind the name.
    pub credential: Option<String>,
    /// The number that payers and pharmacies know a clinician by.
    pub npi: Option<String>,
    /// What a clinician is trained in, as a code of the provider taxonomy.
    pub taxonomy_code: Option<String>,
    /// Whether they see patients.
    pub is_provider: bool,
    /// The language and the region they work in.
    pub locale: String,
    /// Whether they are invited, at work, or not any more.
    pub status: UserStatus,
    /// When they signed in last.
    pub last_login_at: Option<Instant>,
    /// When they were added.
    pub created_at: Instant,
    /// When anything about them was changed last.
    pub updated_at: Instant,
}

impl From<User> for UserAnswer {
    fn from(row: User) -> Self {
        Self {
            id: row.id,
            email: row.email,
            given_name: row.given_name,
            family_name: row.family_name,
            credential: row.credential,
            npi: row.npi,
            taxonomy_code: row.taxonomy_code,
            is_provider: row.is_provider,
            locale: row.locale,
            status: row.status,
            last_login_at: row.last_login_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Whose places of work to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserFacilityQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Only those of this user.
    pub user_id: Option<Uuid>,
    /// Only at this facility.
    pub facility_id: Option<Uuid>,
    /// What to sort by.
    #[serde(default)]
    pub sort: UserFacilitySort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of the places where people work can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UserFacilitySort {
    /// By when they began there.
    #[default]
    CreatedAt,
}

/// A facility where a user works.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserFacilityAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// Who works there.
    pub user_id: Uuid,
    /// Which facility it is.
    pub facility_id: Uuid,
    /// Whether it is the one where they are most of the time.
    pub is_primary: bool,
    /// When it was written down.
    pub created_at: Instant,
    /// When it was changed last.
    pub updated_at: Instant,
}

impl From<UserFacility> for UserFacilityAnswer {
    fn from(row: UserFacility) -> Self {
        Self {
            id: row.id,
            user_id: row.user_id,
            facility_id: row.facility_id,
            is_primary: row.is_primary,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const USERS: Resource = Resource {
    path: path::USERS,
    one: "user",
    many: "users",
    operation: "User",
    tag: "users",
    read: Permission::UserRead,
    write: Permission::UserWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        USERS.list(list).describe(
            "`isProvider=true` is the clinician picker; `q` is free text over given name, family \
             name and email.",
        ),
        USERS
            .create(add)
            .says(409, "That email is already registered."),
        USERS.read(read),
        USERS.update(correct),
        Route::new(
            Method::GET,
            path::USER_FACILITIES,
            needs(Permission::UserRead, where_they_work),
            About {
                operation: "listUserFacilities",
                tag: "users",
                summary: "List where everybody works.",
                description: "For a list of the staff, without one question for each of them. Somebody \
                              can work at several facilities, and at most one of them is their main one.",
                answers: &[(200, "One page of the facilities of users.")],
            },
        ),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<UserQuery>,
) -> Result<Json<Page<UserAnswer>>, Problem> {
    let sought = |filter: Filter, sought: String| {
        let columns = ["givenName", "familyName", "email"];
        filter.either(columns.map(|column| Filter::default().contains(column, &sought)))
    };
    let filter = Filter::default()
        .maybe_is("status", query.status)
        .maybe_is("isProvider", query.is_provider)
        .given(query.q, sought);
    let way = query.order;
    let order = match query.sort {
        UserSort::FamilyName => vec![way.of("familyName"), way.of("givenName")],
        UserSort::Email => vec![way.of("email")],
        UserSort::CreatedAt => vec![way.of("createdAt")],
    };
    let page = caller.list::<User>(&filter, &order, query.paging).await?;
    Ok(Json(page.map(UserAnswer::from)))
}

async fn add(
    caller: &mut Caller,
    Body(new): Body<NewUser>,
) -> Result<Created<UserAnswer>, Problem> {
    let user = caller.insert::<User>(&new).await?;
    Ok(Created::at(path::user(user.id), user.into()))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<UserAnswer>, Problem> {
    Ok(Json(caller.read::<User>(id).await?.into()))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<UserChange>,
) -> Result<Json<UserAnswer>, Problem> {
    let user = caller.hold::<User>(id).await?;
    Ok(Json(caller.update(user, &change).await?.into()))
}

async fn where_they_work(
    caller: &mut Caller,
    Query(query): Query<UserFacilityQuery>,
) -> Result<Json<Page<UserFacilityAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("userId", query.user_id)
        .maybe_is("facilityId", query.facility_id);
    let order = match query.sort {
        UserFacilitySort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<UserFacility>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(UserFacilityAnswer::from)))
}
