//! Who is asking, and what they may do.

use openrunic_api_core::{About, Caller, Json, Method, Permission, Problem, Route, signed_in};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// Whoever is asking.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeAnswer {
    /// The roles they signed in with.
    pub roles: Vec<String>,
    /// Everything these roles allow, in the order of the names.
    pub permissions: Vec<Permission>,
    /// Which user they are. A patient is none, and neither is a program, nor somebody whom the practice does not know.
    pub user_id: Option<Uuid>,
    /// The site they work at most, for a screen that shows one site at a time.
    pub primary_facility_id: Option<Uuid>,
    /// The sites that their sign-in names, or `null` for whoever may use every one.
    pub facility_ids: Option<Vec<Uuid>>,
}

pub(crate) fn routes() -> Vec<Route> {
    vec![Route::new(
        Method::GET,
        path::ME,
        signed_in(who_is_asking),
        About {
            operation: "readOwnCapabilities",
            tag: "platform",
            summary: "What the caller may do.",
            description: "Returns the caller's own roles and the permissions the API resolved from \
                them. Requires a bearer token and no capability: a principal may always read its own. \
                Published so a client can disable an action it knows will be refused rather than \
                offering it and failing after the click. It is not a security boundary - every route \
                still enforces its own permission. It also carries the caller's own `User` id, null \
                unless the caller is staff, because a surface defined in terms of the caller - a \
                personal inbox, work assigned to me - cannot be asked for by a client that cannot \
                name itself. For the same reason it says which facility is the caller's main one: that is \
                where a day view opens. It also names the facilities the caller has a grant for, so that a \
                client offers no other.",
            answers: &[
                (200, "The caller, as this deployment sees them."),
                (401, "No bearer token, or not a valid one."),
            ],
        },
    )]
}

/// The permissions are the ones that every other route asks about, and not a second list that could say
/// something else. They are sorted by name, so that two answers can be compared.
async fn who_is_asking(caller: &mut Caller) -> Result<Json<MeAnswer>, Problem> {
    let mut permissions: Vec<_> = caller.permissions().iter().copied().collect();
    permissions.sort_by_key(ToString::to_string);
    let some = !caller.may(Permission::FacilityAll);
    Ok(Json(MeAnswer {
        roles: caller.principal().roles.clone(),
        permissions,
        user_id: caller.staff().await?,
        primary_facility_id: caller.main_site().await?,
        facility_ids: some.then(|| caller.principal().facilities.clone()),
    }))
}
