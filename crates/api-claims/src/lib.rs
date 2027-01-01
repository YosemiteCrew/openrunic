//! Coverage, charges, claims and remittances: what is billed, to whom, and what they paid.
//!
//! What is sent and answered is in [`payers`], [`coverage`], [`charges`], [`claims`] and [`remittances`], next
//! to the functions that serve it, and every address is in [`path`]. An app needs nothing else.

pub mod charges;
pub mod claims;
pub mod coverage;
mod open;
pub mod path;
pub mod payers;
pub mod remittances;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = payers::routes();
    routes.extend(coverage::routes());
    routes.extend(charges::routes());
    routes.extend(claims::routes());
    routes.extend(remittances::routes());
    routes
}

/// What a 409 means wherever something is taken from one state to the next.
const WRONG_STATE: &str = "The record is not in a state that allows this.";

/// What amounts add up to, or nothing when a column has no room for that much.
///
/// It can be too much on the way. A payer also takes back what it paid before, and only the end has to fit.
fn total(cents: impl IntoIterator<Item = i32>) -> Option<i32> {
    let total: i64 = cents.into_iter().map(i64::from).sum();
    total.try_into().ok()
}
