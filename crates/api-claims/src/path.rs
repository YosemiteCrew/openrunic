//! Where everything is.
//!
//! An app asks at `path::claim(id)`, and the route itself is described with `path::claim("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Everybody who can be billed.
pub const PAYERS: &str = "/bff/v0/payers";

/// Every coverage record.
pub const COVERAGE: &str = "/bff/v0/coverage";

/// Every charge.
pub const CHARGES: &str = "/bff/v0/charges";

/// Every claim.
pub const CLAIMS: &str = "/bff/v0/claims";

/// Every remittance.
pub const REMITTANCES: &str = "/bff/v0/remittances";

/// One coverage record.
#[must_use]
pub fn coverage(id: impl Display) -> String {
    format!("{COVERAGE}/{id}")
}

/// Where somebody asks whether a policy covers a day.
#[must_use]
pub fn eligibility(id: impl Display) -> String {
    format!("{COVERAGE}/{id}/eligibility")
}

/// One charge.
#[must_use]
pub fn charge(id: impl Display) -> String {
    format!("{CHARGES}/{id}")
}

/// Where a charge is voided.
#[must_use]
pub fn void_charge(id: impl Display) -> String {
    format!("{CHARGES}/{id}/void")
}

/// Where a voided charge is restored.
#[must_use]
pub fn restore_charge(id: impl Display) -> String {
    format!("{CHARGES}/{id}/restore")
}

/// One claim.
#[must_use]
pub fn claim(id: impl Display) -> String {
    format!("{CLAIMS}/{id}")
}

/// Where a claim is marked as checked.
#[must_use]
pub fn scrub_claim(id: impl Display) -> String {
    format!("{CLAIMS}/{id}/scrub")
}

/// Where a checked claim is submitted.
#[must_use]
pub fn submit_claim(id: impl Display) -> String {
    format!("{CLAIMS}/{id}/submit")
}

/// Where it is recorded what became of a submitted claim.
#[must_use]
pub fn claim_status(id: impl Display) -> String {
    format!("{CLAIMS}/{id}/status")
}

/// The service lines of a claim.
#[must_use]
pub fn claim_lines(id: impl Display) -> String {
    format!("{CLAIMS}/{id}/lines")
}

/// Every state a claim has been in.
#[must_use]
pub fn claim_history(id: impl Display) -> String {
    format!("{CLAIMS}/{id}/history")
}

/// One remittance.
#[must_use]
pub fn remittance(id: impl Display) -> String {
    format!("{REMITTANCES}/{id}")
}

/// Where the lines of a remittance are looked through.
#[must_use]
pub fn parse_remittance(id: impl Display) -> String {
    format!("{REMITTANCES}/{id}/parse")
}

/// Where the money of a remittance is posted.
#[must_use]
pub fn post_remittance(id: impl Display) -> String {
    format!("{REMITTANCES}/{id}/post")
}

/// The service lines of a remittance.
#[must_use]
pub fn remittance_lines(id: impl Display) -> String {
    format!("{REMITTANCES}/{id}/lines")
}
