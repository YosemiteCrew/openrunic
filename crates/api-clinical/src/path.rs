//! Where everything is.
//!
//! An app asks at `path::note(id)`, and the route itself is described with `path::note("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Every visit.
pub const ENCOUNTERS: &str = "/bff/v0/encounters";

/// Every clinical note.
pub const NOTES: &str = "/bff/v0/notes";

/// Every problem and every diagnosis.
pub const PROBLEMS: &str = "/bff/v0/problems";

/// Every allergy.
pub const ALLERGIES: &str = "/bff/v0/allergies";

/// Every immunisation.
pub const IMMUNISATIONS: &str = "/bff/v0/immunisations";

/// Every observation.
pub const OBSERVATIONS: &str = "/bff/v0/observations";

/// One visit.
#[must_use]
pub fn encounter(id: impl Display) -> String {
    format!("{ENCOUNTERS}/{id}")
}

/// Where a visit is signed.
#[must_use]
pub fn sign_encounter(id: impl Display) -> String {
    format!("{ENCOUNTERS}/{id}/sign")
}

/// One clinical note.
#[must_use]
pub fn note(id: impl Display) -> String {
    format!("{NOTES}/{id}")
}

/// Where a note is signed.
#[must_use]
pub fn sign_note(id: impl Display) -> String {
    format!("{NOTES}/{id}/sign")
}

/// Where a note is cosigned.
#[must_use]
pub fn cosign_note(id: impl Display) -> String {
    format!("{NOTES}/{id}/cosign")
}

/// What was added to a note after it was signed.
#[must_use]
pub fn addenda(note: impl Display) -> String {
    format!("{NOTES}/{note}/addenda")
}

/// One problem.
#[must_use]
pub fn problem(id: impl Display) -> String {
    format!("{PROBLEMS}/{id}")
}

/// One allergy.
#[must_use]
pub fn allergy(id: impl Display) -> String {
    format!("{ALLERGIES}/{id}")
}

/// One immunisation.
#[must_use]
pub fn immunisation(id: impl Display) -> String {
    format!("{IMMUNISATIONS}/{id}")
}

/// One observation.
#[must_use]
pub fn observation(id: impl Display) -> String {
    format!("{OBSERVATIONS}/{id}")
}

/// The growth charts of one patient.
#[must_use]
pub fn growth(patient: impl Display) -> String {
    format!("/bff/v0/patients/{patient}/growth")
}
