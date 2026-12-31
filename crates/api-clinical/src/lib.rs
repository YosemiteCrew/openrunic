//! What happens at a visit, and what is known about a patient because of it: visits, clinical notes,
//! problems, allergies, immunisations, observations and growth charts.
//!
//! What is sent and answered is in one module for each of them, next to the functions that serve it, and
//! every address is in [`path`]. An app needs nothing else.

pub mod allergies;
pub mod encounters;
pub mod growth;
pub mod immunisations;
pub mod notes;
pub mod observations;
pub mod path;
pub mod problems;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = encounters::routes();
    routes.extend(notes::routes());
    routes.extend(problems::routes());
    routes.extend(allergies::routes());
    routes.extend(immunisations::routes());
    routes.extend(observations::routes());
    routes.push(growth::route());
    routes
}
