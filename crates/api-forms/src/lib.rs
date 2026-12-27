//! Forms: drawing one up, publishing it, and what was filled in.
//!
//! What is sent and answered is in [`definitions`] and [`submissions`], next to the functions that serve
//! it, and every address is in [`path`]. An app needs nothing else. What a form can be made of, and what
//! is on the page for somebody who fills it in, is in `openrunic-forms-engine`.

pub mod definitions;
pub mod path;
pub mod submissions;

use openrunic_api_core::Route;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = definitions::routes();
    routes.extend(submissions::routes());
    routes
}
