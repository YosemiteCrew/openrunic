//! Patients and appointments: finding and registering somebody, booking them, and declaring an
//! emergency to open the chart of somebody one has nothing to do with.
//!
//! What is sent and answered is in [`patients`], [`break_glass`] and [`appointments`], next to the
//! functions that serve it, and every address is in [`path`]. An app needs nothing else.
//!
//! ```
//! # use openrunic_api_core::with_query;
//! # use openrunic_api_patients::{path, patients::PatientQuery};
//! let sought = PatientQuery { family: Some("Lee".to_owned()), ..PatientQuery::default() };
//! let address = with_query(path::PATIENTS, &sought)?;
//! assert!(address.starts_with("/bff/v0/patients?") && address.contains("&family=Lee&"));
//! # Ok::<(), serde_json::Error>(())
//! ```
//!
//! This is also the crate to copy from when a new group of routes is written. How it is all done is
//! explained in the README of `openrunic-api-core`.

pub mod appointments;
pub mod break_glass;
pub mod path;
pub mod patients;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = patients::routes();
    routes.push(break_glass::route());
    routes.extend(appointments::routes());
    routes
}
