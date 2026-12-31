//! What waits for somebody: incoming documents, tasks, messages, and the worklist of the practice.
//!
//! What is sent and answered is in [`documents`], [`tasks`], [`messages`] and [`worklist`], next to the
//! functions that serve it, and every address is in [`path`]. An app needs nothing else.

pub mod documents;
pub mod messages;
pub mod path;
pub mod tasks;
pub mod worklist;

use openrunic_api_core::Route;

/// What it means when a step is refused with a 409.
const WRONG_STATE: &str = "The record is not in a state that allows this.";

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = documents::routes();
    routes.extend(tasks::routes());
    routes.extend(messages::routes());
    routes.push(worklist::route());
    routes
}
