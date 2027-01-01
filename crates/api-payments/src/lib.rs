//! Payments, statements, and which unpaid balances have to be chased.
//!
//! What is sent and answered is in [`payments`], [`statements`], [`lines`], [`balance`] and [`worklist`], next to the
//! functions that serve it, and every address is in [`path`]. An app needs nothing else.

pub mod balance;
pub mod lines;
pub mod path;
pub mod payments;
pub mod statements;
pub mod worklist;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = payments::routes();
    routes.extend(statements::routes());
    routes.push(lines::route());
    routes.push(balance::route());
    routes.push(worklist::route());
    routes
}
