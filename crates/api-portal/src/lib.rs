//! The patient portal: what somebody sees of their own chart, and how they answer the practice.
//!
//! What is sent and answered is in the module of each page, next to the functions that serve it, and
//! every address is in [`path`]. An app needs nothing else.
//!
//! No address here names a patient. Whose record it is follows from who has signed in, and nothing that
//! is sent has a say in it.

pub mod appointments;
pub mod forms;
pub mod health_record;
pub mod home;
pub mod messages;
pub mod path;
pub mod patient;
pub mod statements;

use openrunic_api_core::Route;

/// The heading of every route here in the published document.
const TAG: &str = "patient portal";

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let routes = vec![
        patient::route(),
        home::route(),
        health_record::route(),
        messages::list_route(),
        messages::reply_route(),
        appointments::route(),
        forms::route(),
        statements::route(),
    ];
    let refused = "This is not an enabled patient portal session.";
    routes
        .into_iter()
        .map(|route| route.says(403, refused))
        .collect()
}
