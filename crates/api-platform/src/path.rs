//! Where everything is.
//!
//! An app asks at `path::user(id)`, and the route itself is described with `path::user("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Who is asking, and what they may do.
pub const ME: &str = "/bff/v0/me";

/// Every user.
pub const USERS: &str = "/bff/v0/users";

/// Every role.
pub const ROLES: &str = "/bff/v0/roles";

/// Every role that somebody was given.
pub const ROLE_ASSIGNMENTS: &str = "/bff/v0/role-assignments";

/// Where everybody works.
pub const USER_FACILITIES: &str = "/bff/v0/user-facilities";

/// Every facility.
pub const FACILITIES: &str = "/bff/v0/facilities";

/// Every value set.
pub const VALUE_SETS: &str = "/bff/v0/value-sets";

/// Every code that is loaded.
pub const TERMINOLOGY: &str = "/bff/v0/terminology";

/// Where a code is looked up by its system and by what it is.
pub const LOOKUP: &str = "/bff/v0/terminology/lookup";

/// The audit trail.
pub const AUDIT: &str = "/bff/v0/audit";

/// Where the audit trail is checked.
pub const VERIFICATION: &str = "/bff/v0/audit/verify";

/// Every quality measure.
pub const MEASURES: &str = "/bff/v0/quality/measures";

/// One user.
#[must_use]
pub fn user(id: impl Display) -> String {
    format!("{USERS}/{id}")
}

/// The roles of a user.
#[must_use]
pub fn user_roles(id: impl Display) -> String {
    format!("{USERS}/{id}/roles")
}

/// One role.
#[must_use]
pub fn role(id: impl Display) -> String {
    format!("{ROLES}/{id}")
}

/// One facility.
#[must_use]
pub fn facility(id: impl Display) -> String {
    format!("{FACILITIES}/{id}")
}

/// One value set.
#[must_use]
pub fn value_set(id: impl Display) -> String {
    format!("{VALUE_SETS}/{id}")
}

/// One code.
#[must_use]
pub fn terminology_code(id: impl Display) -> String {
    format!("{TERMINOLOGY}/{id}")
}

/// One entry of the audit trail.
#[must_use]
pub fn audit_event(id: impl Display) -> String {
    format!("{AUDIT}/{id}")
}

/// What a quality measure says about the practice. The measure is named as CMS does, such as `CMS165`.
#[must_use]
pub fn measure_report(measure: impl Display) -> String {
    format!("{MEASURES}/{measure}/report")
}
