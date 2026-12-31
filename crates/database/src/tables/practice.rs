//! The practice, its sites, the people who work there and what each may do.

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// How a tenant is hosted. Same image either way; this only drives defaults.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrganisationMode {
    Saas,
    SelfHost,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrganisationStatus {
    Active,
    Suspended,
    Archived,
}

/// The tenant root. Every other model hangs off exactly one Organisation via
/// `tenantId`; deleting an Organisation purges the tenant.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Organisation {
    pub id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub slug: String,
    pub name: String,
    pub mode: OrganisationMode,
    pub status: OrganisationStatus,
    pub timezone: String,
    /// Per-tenant feature flags; also the canary-rollout switch on SaaS.
    pub flags: Value,
}

/// A place of service. Unlimited per organisation; scheduling, encounters and
/// charges are all facility-scoped.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Facility {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub name: String,
    /// Short code used in the UI and on printed documents.
    pub code: String,
    pub npi: Option<String>,
    /// CMS place-of-service code, e.g. "11" for office. Coded, so a string.
    pub pos_code: Option<String>,
    pub timezone: String,
    pub address_line1: Option<String>,
    pub address_line2: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub postal_code: Option<String>,
    pub country: String,
    pub phone: Option<String>,
    pub active: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UserStatus {
    Invited,
    Active,
    Suspended,
    Deactivated,
}

/// Staff and clinicians. A practitioner is a User with `isProvider = true`;
/// there is no separate Practitioner table, because in an ambulatory practice
/// every clinician is also a system user.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub email: String,
    pub given_name: String,
    pub family_name: String,
    /// Display credential suffix, e.g. "MD", "NP", "RN". Free text by design.
    pub credential: Option<String>,
    pub npi: Option<String>,
    pub dea: Option<String>,
    /// NUCC provider taxonomy code. Coded, so a string.
    pub taxonomy_code: Option<String>,
    pub is_provider: bool,
    pub locale: String,
    pub status: UserStatus,
    pub last_login_at: Option<Instant>,
}

/// Where somebody works, and which of these places is the main one. What they may reach is said by the
/// sign-in and not by these rows.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserFacility {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user_id: Uuid,
    pub facility_id: Uuid,
    pub is_primary: bool,
}

/// A named bundle of permissions. Seeded system roles are per tenant so a
/// tenant can fork them without affecting anyone else.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Role {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub key: String,
    pub name: String,
    pub description: Option<String>,
    pub is_system: bool,
}

/// One atomic capability, e.g. `patient.read`, `claim.submit`. These rows are there to be shown: what
/// somebody may do goes by the list in the code of the API.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permission {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub key: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RolePermission {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub role_id: Uuid,
    pub permission_id: Uuid,
}

/// Binds a user to a role, optionally narrowed to one facility. A NULL
/// facilityId means organisation-wide. Postgres treats NULLs as distinct in a
/// unique index, so the one on this table does not stop somebody from being given
/// the same organisation-wide role twice, and whoever gives it has to look first.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleAssignment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub user_id: Uuid,
    pub role_id: Uuid,
    pub facility_id: Option<Uuid>,
}
