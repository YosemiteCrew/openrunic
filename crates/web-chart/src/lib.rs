//! The chart of a patient: who they are, what nobody may overlook, and what is known about them section by section.
//!
//! Every screen is a function that asks the API and draws a page, and everything that is the same on all of them is in
//! `openrunic-app-core`. The README says what somebody would otherwise undo.

mod allergies;
mod chart;
mod codes;
mod documents;
mod entry;
mod growth;
mod immunisations;
mod medicines;
mod problems;
mod rail;
mod reading;
mod record;
mod results;
mod screening;
mod sheet;
mod summary;
mod visits;
mod vitals;
mod words;

use axum::Router;
use axum::routing::get;
use openrunic_api_clinical::allergies::AllergyAnswer;
use openrunic_api_clinical::immunisations::ImmunisationAnswer;
use openrunic_api_clinical::observations::ObservationAnswer;
use openrunic_api_clinical::problems::ProblemAnswer;
use openrunic_api_medications::statements::MedicationStatementAnswer;

pub use rail::rail;

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route("/patients/{patient}", get(chart::show))
        .route(
            "/patients/{patient}/allergies/new",
            get(allergies::blank).post(allergies::record),
        )
        .route(
            "/patients/{patient}/allergies/{allergy}",
            get(entry::show::<AllergyAnswer>).post(entry::save::<AllergyAnswer>),
        )
        .route(
            "/patients/{patient}/problems/new",
            get(problems::blank).post(problems::record),
        )
        .route(
            "/patients/{patient}/problems/{problem}",
            get(entry::show::<ProblemAnswer>).post(entry::save::<ProblemAnswer>),
        )
        .route(
            "/patients/{patient}/medications/new",
            get(medicines::blank).post(medicines::record),
        )
        .route(
            "/patients/{patient}/medications/{medicine}",
            get(entry::show::<MedicationStatementAnswer>).post(medicines::save),
        )
        .route(
            "/patients/{patient}/immunisations/new",
            get(immunisations::blank).post(immunisations::record),
        )
        .route(
            "/patients/{patient}/immunisations/{immunisation}",
            get(entry::show::<ImmunisationAnswer>).post(entry::save::<ImmunisationAnswer>),
        )
        .route(
            "/patients/{patient}/vitals/new",
            get(vitals::blank).post(vitals::record),
        )
        .route(
            "/patients/{patient}/vitals/{reading}",
            get(entry::show::<ObservationAnswer>).post(entry::save::<ObservationAnswer>),
        )
}
