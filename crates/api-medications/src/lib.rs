//! Medicines: what a patient takes, what was prescribed for them and how it gets to the pharmacy, what
//! was handed out, and whether something in the chart speaks against one.
//!
//! What is sent and answered is in [`statements`], [`prescriptions`], [`fills`] and [`screening`], next
//! to the functions that serve it, and every address is in [`path`]. An app needs nothing else. Whoever
//! starts the server also needs [`Network`], if there is one.

pub mod fills;
mod network;
pub mod path;
pub mod prescriptions;
pub mod screening;
pub mod statements;

pub use network::Network;
use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = statements::routes();
    routes.extend(prescriptions::routes());
    routes.extend(fills::routes());
    routes.push(screening::route());
    routes
}
