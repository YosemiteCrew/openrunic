//! Where everything is.
//!
//! An app asks at `path::prescription(id)`, and the route itself is described with
//! `path::prescription("{id}")`. So neither can move without the other.

use std::fmt::Display;

/// Every medication statement.
pub const STATEMENTS: &str = "/bff/v0/medications/statements";

/// Every prescription.
pub const PRESCRIPTIONS: &str = "/bff/v0/medications/prescriptions";

/// Every fill of a prescription.
pub const FILLS: &str = "/bff/v0/medications/prescription-fills";

/// Where a medicine is checked against a chart before it is prescribed.
pub const SCREEN: &str = "/bff/v0/medications/screen";

/// One medication statement.
#[must_use]
pub fn statement(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}")
}

/// One prescription.
#[must_use]
pub fn prescription(id: impl Display) -> String {
    format!("{PRESCRIPTIONS}/{id}")
}

/// Where a prescription is signed.
#[must_use]
pub fn sign(id: impl Display) -> String {
    format!("{PRESCRIPTIONS}/{id}/sign")
}

/// Where a prescription is sent to the pharmacy, and where to ask what became of it.
#[must_use]
pub fn transmit(id: impl Display) -> String {
    format!("{PRESCRIPTIONS}/{id}/transmit")
}

/// Where a prescription is cancelled.
#[must_use]
pub fn cancel(id: impl Display) -> String {
    format!("{PRESCRIPTIONS}/{id}/cancel")
}

/// How often a prescription can still be repeated.
#[must_use]
pub fn refills_remaining(id: impl Display) -> String {
    format!("{PRESCRIPTIONS}/{id}/refills-remaining")
}

/// One fill of a prescription.
#[must_use]
pub fn fill(id: impl Display) -> String {
    format!("{FILLS}/{id}")
}
