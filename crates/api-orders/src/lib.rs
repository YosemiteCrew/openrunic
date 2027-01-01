//! What a practice asks others to find out about a patient, and what comes back: orders, specimens,
//! results and imaging studies. And what it tells the immunisation registry.
//!
//! What is sent and answered is in [`orders`], [`specimens`], [`results`], [`imaging`] and
//! [`registry`], next to the functions that serve it, and every address is in [`path`]. An app needs
//! nothing else.

pub mod imaging;
pub mod orders;
pub mod path;
pub mod registry;
pub mod results;
pub mod specimens;

use openrunic_api_core::Route;

/// What the document says about a step that cannot be taken from where something is.
const WRONG_STATE: &str = "The record is not in a state that allows this.";

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = orders::routes();
    routes.extend(specimens::routes());
    routes.extend(results::routes());
    routes.extend(imaging::routes());
    routes.extend(registry::routes());
    routes
}
