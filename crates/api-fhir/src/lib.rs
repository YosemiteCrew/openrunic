//! The practice's records for other programs, as FHIR R4: everything under `/fhir`.
//!
//! [`RESOURCES`] is the list of what is served. The routes, what a search can be narrowed by and the
//! capability statement all follow from it. How a kind of resource is written is explained in
//! [`resource`], and at length in the README of this crate.

pub mod export;
mod here;
mod metadata;
pub mod parameter;
pub mod path;
pub mod resource;
mod resources;
pub mod search;
mod serve;
pub mod smart;

use openrunic_api_core::Route;

use crate::resource::Served;

pub use here::Installation;
pub use resources::RESOURCES;

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = vec![metadata::route(), smart::route()];
    routes.extend(export::routes(
        RESOURCES,
        export::AT_A_TIME,
        export::AT_MOST,
        export::ROOM,
    ));
    routes.extend(RESOURCES.iter().flat_map(Served::routes));
    routes.extend(serve::not_served(&routes));
    routes
}
