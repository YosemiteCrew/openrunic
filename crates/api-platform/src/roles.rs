//! Roles, and who has them.
//!
//! Giving somebody a role is how a person could end up with more than they should have, so it is a
//! route of its own with rules of its own, and what was given can be looked up but not rewritten.

use openrunic_api_core::{
    About, Body, Caller, Change, Created, Direction, Flag, Id, Json, Method, Page, Paging,
    Permission, Problem, Query, Resource, Route, needs, permission::ROLES_ARE_NOT_ENFORCED,
};
use openrunic_database::{
    Filter, Order,
    tables::practice::{self, Facility, Role, RoleAssignment, RolePermission, User},
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// What the key of a role looks like.
const KEY: &str = "^[a-z][a-z0-9-]*$";

/// Which roles to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Whether it came with the software.
    pub is_system: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: RoleSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of roles can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoleSort {
    /// By key.
    #[default]
    Key,
    /// By name.
    Name,
    /// By when it was added.
    CreatedAt,
}

/// A role to add.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRole {
    /// The word it is known by, in small letters and with hyphens: `triage-nurse`.
    #[schemars(length(min = 1, max = 64), regex(pattern = KEY))]
    pub key: String,
    /// What people call it.
    #[schemars(length(min = 1, max = 128))]
    pub name: String,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub description: Option<String>,
    /// Whether it came with the software. It did not unless it is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_system: Option<bool>,
}

impl Rules for NewRole {}

/// What to change about a role. What is not mentioned stays as it is.
///
/// The key cannot be changed. Everybody who has the role would have another one from one moment to the
/// next.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleChange {
    /// What people call it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 128))]
    pub name: Option<String>,
    /// What it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub description: Option<String>,
}

impl Rules for RoleChange {}

/// A role.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// The word it is known by.
    pub key: String,
    /// What people call it.
    pub name: String,
    /// What it is for.
    pub description: Option<String>,
    /// Whether it came with the software.
    pub is_system: bool,
    /// What the practice has written down that it allows, in the order of the keys.
    pub permissions: Vec<RolePermissionAnswer>,
    /// When it was added.
    pub created_at: Instant,
    /// When it was changed last.
    pub updated_at: Instant,
}

/// Something that a role allows.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RolePermissionAnswer {
    /// The word it is known by, such as `patient.read`.
    pub key: String,
    /// What it is, for people.
    pub description: Option<String>,
}

/// Which roles of a user to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAssignmentQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Only this role.
    pub role_id: Option<Uuid>,
    /// Only at this facility. A role for the whole practice is not among them.
    pub facility_id: Option<Uuid>,
    /// What to sort by.
    #[serde(default)]
    pub sort: RoleAssignmentSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of the roles of a user can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoleAssignmentSort {
    /// By when it was given.
    #[default]
    CreatedAt,
}

/// A role to give to a user.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRoleAssignment {
    /// Which role.
    pub role_id: Uuid,
    /// The facility they have it at. Without one they have it in the whole practice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facility_id: Option<Uuid>,
}

impl Rules for NewRoleAssignment {}

/// A role that a user has.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAssignmentAnswer {
    /// Its identifier.
    pub id: Uuid,
    /// Who has it.
    pub user_id: Uuid,
    /// Which role it is.
    pub role_id: Uuid,
    /// The facility they have it at, or nothing for the whole practice.
    pub facility_id: Option<Uuid>,
    /// When it was given.
    pub created_at: Instant,
    /// The same, because nothing about it can be changed.
    pub updated_at: Instant,
}

impl From<RoleAssignment> for RoleAssignmentAnswer {
    fn from(row: RoleAssignment) -> Self {
        Self {
            id: row.id,
            user_id: row.user_id,
            role_id: row.role_id,
            facility_id: row.facility_id,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const ROLES: Resource = Resource {
    path: path::ROLES,
    one: "role",
    many: "roles",
    operation: "Role",
    tag: "roles",
    read: Permission::RoleRead,
    write: Permission::RoleWrite,
};

const USER_ID: &str = "User id (UUIDv7).";

pub(crate) fn routes() -> Vec<Route> {
    vec![
        ROLES.list(list).describe(&format!(
            "`isSystem=true` are the roles that shipped with the deployment; a tenant may fork them \
             into its own. {ROLES_ARE_NOT_ENFORCED}"
        )),
        ROLES
            .create(add)
            .describe(ROLES_ARE_NOT_ENFORCED)
            .says(409, "That role key is taken."),
        ROLES.read(read).describe(ROLES_ARE_NOT_ENFORCED),
        ROLES.update(correct).describe(ROLES_ARE_NOT_ENFORCED),
        Route::new(
            Method::GET,
            path::ROLE_ASSIGNMENTS,
            needs(Permission::RoleRead, given),
            About {
                operation: "listRoleAssignments",
                tag: "roles",
                summary: "List everybody's role assignments.",
                description: "",
                answers: &[(200, "One page of role assignments.")],
            },
        )
        .describe(&format!(
            "For a list of the staff that says who has which role, without one question for each of \
             them. A grant with no facility is organisation-wide. {ROLES_ARE_NOT_ENFORCED}"
        )),
        Route::new(
            Method::GET,
            path::user_roles("{id}"),
            needs(Permission::RoleRead, roles_of),
            About {
                operation: "listUserRoles",
                tag: "users",
                summary: "List a user's role assignments.",
                description: "",
                answers: &[(200, "One page of role assignments.")],
            },
        )
        .describe(&format!(
            "A grant with no facility is organisation-wide. {ROLES_ARE_NOT_ENFORCED}"
        ))
        .id_is(USER_ID),
        Route::new(
            Method::POST,
            path::user_roles("{id}"),
            needs(Permission::RoleWrite, give),
            About {
                operation: "assignUserRole",
                tag: "users",
                summary: "Grant a user a role.",
                description: "",
                answers: &[
                    (201, "The grant."),
                    (409, "That user already holds this role there."),
                ],
            },
        )
        .describe(&format!(
            "Optionally narrowed to one facility; omitting the facility grants it across the \
             organisation. The same grant cannot be handed out twice. {ROLES_ARE_NOT_ENFORCED}"
        ))
        .id_is(USER_ID),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<RoleQuery>,
) -> Result<Json<Page<RoleAnswer>>, Problem> {
    let filter = Filter::default().maybe_is("isSystem", query.is_system);
    let order = query.order.of(match query.sort {
        RoleSort::Key => "key",
        RoleSort::Name => "name",
        RoleSort::CreatedAt => "createdAt",
    });
    let page = caller.list::<Role>(&filter, &[order], query.paging).await?;
    let granted: Vec<RolePermission> = caller.parts(&page.data, &[]).await?;
    let known = known(caller, &granted).await?;
    Ok(Json(page.map(|role| answer(role, &granted, &known))))
}

async fn add(
    caller: &mut Caller,
    Body(new): Body<NewRole>,
) -> Result<Created<RoleAnswer>, Problem> {
    let role = caller.insert::<Role>(&new).await?;
    let address = path::role(role.id);
    Ok(Created::at(address, one(caller, role).await?))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<RoleAnswer>, Problem> {
    let role = caller.read::<Role>(id).await?;
    Ok(Json(one(caller, role).await?))
}

async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<RoleChange>,
) -> Result<Json<RoleAnswer>, Problem> {
    let role = caller.hold::<Role>(id).await?;
    let role = caller.update(role, &change).await?;
    Ok(Json(one(caller, role).await?))
}

/// The answer about one role.
async fn one(caller: &mut Caller, role: Role) -> Result<RoleAnswer, Problem> {
    let granted: Vec<RolePermission> = caller.parts([&role], &[]).await?;
    let known = known(caller, &granted).await?;
    Ok(answer(role, &granted, &known))
}

/// What the permissions are that were granted, in the order of their keys.
async fn known(
    caller: &mut Caller,
    granted: &[RolePermission],
) -> Result<Vec<practice::Permission>, Problem> {
    let these = granted.iter().map(|grant| grant.permission_id);
    let these = Filter::default().is_one_of("id", these);
    caller.all(&these, &[Order::Rising("key")]).await
}

fn answer(role: Role, granted: &[RolePermission], known: &[practice::Permission]) -> RoleAnswer {
    let allows = |permission: &&practice::Permission| {
        let grants = |grant: &RolePermission| {
            grant.role_id == role.id && grant.permission_id == permission.id
        };
        granted.iter().any(grants)
    };
    let permissions = known.iter().filter(allows);
    let permissions = permissions.map(|permission| RolePermissionAnswer {
        key: permission.key.clone(),
        description: permission.description.clone(),
    });
    let permissions = permissions.collect();
    RoleAnswer {
        id: role.id,
        permissions,
        key: role.key,
        name: role.name,
        description: role.description,
        is_system: role.is_system,
        created_at: role.created_at,
        updated_at: role.updated_at,
    }
}

async fn given(
    caller: &mut Caller,
    Query(query): Query<RoleAssignmentQuery>,
) -> Result<Json<Page<RoleAssignmentAnswer>>, Problem> {
    assignments(caller, Filter::default(), query).await
}

/// The user is read first. An empty list for somebody who does not exist would say that they have no
/// roles.
async fn roles_of(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<RoleAssignmentQuery>,
) -> Result<Json<Page<RoleAssignmentAnswer>>, Problem> {
    caller.read::<User>(id).await?;
    assignments(caller, Filter::default().is("userId", id), query).await
}

/// One page of those that match `whose` and what was asked for.
async fn assignments(
    caller: &mut Caller,
    whose: Filter,
    query: RoleAssignmentQuery,
) -> Result<Json<Page<RoleAssignmentAnswer>>, Problem> {
    let filter = whose
        .maybe_is("roleId", query.role_id)
        .maybe_is("facilityId", query.facility_id);
    let order = match query.sort {
        RoleAssignmentSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<RoleAssignment>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(RoleAssignmentAnswer::from)))
}

/// Gives a user a role.
///
/// The user is held while this looks whether they have it already, so that two requests for the same
/// role wait for each other. The index of the table does not see to that: to Postgres two empty
/// facilities are different ones, and the second role for the whole practice would be stored as well.
///
/// The table does not see to it either that the facility is one of this practice.
async fn give(
    caller: &mut Caller,
    Id(id): Id,
    Body(new): Body<NewRoleAssignment>,
) -> Result<Created<RoleAssignmentAnswer>, Problem> {
    let user = caller.hold::<User>(id).await?;
    if caller.find::<Role>(new.role_id).await?.is_none() {
        let missing = "no such role in this organisation";
        return Err(Problem::invalid("roleId", missing));
    }
    let same = Filter::default()
        .is("userId", user.id)
        .is("roleId", new.role_id);
    let (same, taken) = match new.facility_id {
        None => (
            same.is_set("facilityId", false),
            "That user already holds this role across the organisation.",
        ),
        Some(site) => {
            if caller.find::<Facility>(site).await?.is_none() {
                let missing = "no such facility in this organisation";
                return Err(Problem::invalid("facilityId", missing));
            }
            (
                same.is("facilityId", site),
                "That user already holds this role at that facility.",
            )
        }
    };
    if caller.first::<RoleAssignment>(&same, &[]).await?.is_some() {
        return Err(Problem::conflict(taken));
    }
    let given = serde_json::json!({
        "userId": user.id,
        "roleId": new.role_id,
        "facilityId": new.facility_id,
    });
    let given = caller.insert::<RoleAssignment>(&given).await?;
    Ok(Created::at(path::user_roles(user.id), given.into()))
}
