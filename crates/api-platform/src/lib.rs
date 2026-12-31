//! What a practice is set up with: users, roles, facilities and code sets. And what can be asked about
//! the practice as a whole: the audit trail, the quality measures, and who is asking.
//!
//! What is sent and answered is in [`users`], [`roles`], [`facilities`], [`value_sets`],
//! [`terminology`], [`audit`], [`quality`] and [`session`], next to the functions that serve it, and
//! every address is in [`path`]. An app needs nothing else.

pub mod audit;
pub mod facilities;
pub mod path;
pub mod quality;
pub mod roles;
pub mod session;
pub mod terminology;
pub mod users;
pub mod value_sets;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = session::routes();
    routes.extend(users::routes());
    routes.extend(roles::routes());
    routes.extend(facilities::routes());
    routes.extend(value_sets::routes());
    routes.extend(terminology::routes());
    routes.extend(audit::routes());
    routes.extend(quality::routes());
    routes
}
