//! The screens of what waits for somebody: results to review, and the inbox.
//!
//! What cannot wait is never left out because of a limit, and whatever is left out is counted on the page. The README
//! says what else somebody would otherwise undo.

mod inbox;
mod people;
mod queue;
mod reading;
mod results;
mod stream;
mod written;

use axum::Router;
use axum::routing::get;

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(results::RESULTS, get(results::show).post(results::sign))
        .route(inbox::INBOX, get(inbox::show).post(inbox::act))
}
