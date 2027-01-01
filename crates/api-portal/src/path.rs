//! Where everything is.
//!
//! An app asks at `path::replies(id)`, and the route itself is described with `path::replies("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// The patient who has signed in.
pub const PATIENT: &str = "/bff/v0/portal/patient";

/// What they see first.
pub const HOME: &str = "/bff/v0/portal/home";

/// Their health record.
pub const HEALTH_RECORD: &str = "/bff/v0/portal/health-record";

/// Their conversations with the practice.
pub const MESSAGES: &str = "/bff/v0/portal/messages";

/// Their appointments.
pub const APPOINTMENTS: &str = "/bff/v0/portal/appointments";

/// The forms they have filled in.
pub const FORMS: &str = "/bff/v0/portal/forms";

/// Their statements.
pub const STATEMENTS: &str = "/bff/v0/portal/statements";

/// Where one conversation is answered.
#[must_use]
pub fn replies(thread: impl Display) -> String {
    format!("{MESSAGES}/{thread}/replies")
}
