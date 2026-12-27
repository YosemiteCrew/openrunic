//! Where everything is.
//!
//! An app asks at `path::patient(id)`, and the route itself is described with `path::patient("{id}")`.
//! So neither can move without the other.

use std::fmt::Display;

/// Every patient.
pub const PATIENTS: &str = "/bff/v0/patients";

/// Every appointment.
pub const APPOINTMENTS: &str = "/bff/v0/appointments";

/// One patient.
#[must_use]
pub fn patient(id: impl Display) -> String {
    format!("{PATIENTS}/{id}")
}

/// Where an emergency with one patient is declared.
#[must_use]
pub fn break_glass(id: impl Display) -> String {
    format!("{PATIENTS}/{id}/break-glass")
}

/// One appointment.
#[must_use]
pub fn appointment(id: impl Display) -> String {
    format!("{APPOINTMENTS}/{id}")
}
