//! The stockroom: what the practice keeps, which carton of it is on which shelf, what came in, what left
//! and for whom, and what a count found.
//!
//! How much there is of something is stored nowhere. It is added up from the movements whenever somebody
//! asks. So nobody can set it, and whoever wonders how it came about finds every step. The rules for that
//! are in `openrunic-inventory`; this crate brings them together with the tables and with whoever is
//! asking.
//!
//! What is sent and answered is in [`items`], [`lots`], [`balances`], [`receipts`], [`removals`],
//! [`counts`], [`status_changes`] and [`postings`], next to the functions that serve it, and every
//! address is in [`path`]. An app needs nothing else.

pub mod balances;
pub mod counts;
mod fields;
pub mod items;
pub mod lots;
pub mod path;
pub mod postings;
pub mod receipts;
pub mod removals;
mod shelf;
pub mod status_changes;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = items::routes();
    routes.push(lots::route());
    routes.extend(balances::routes());
    routes.push(receipts::route());
    routes.extend(removals::routes());
    routes.push(counts::route());
    routes.push(status_changes::route());
    routes
}
