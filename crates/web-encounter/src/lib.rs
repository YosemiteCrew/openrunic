//! The note of a visit, and the orders that come from it.
//!
//! Every screen is a function that asks the API and draws a page, and everything that is the same on all of them is in
//! `openrunic-app-core`. The README says what somebody would otherwise undo.

mod around;
mod catalogue;
mod commands;
mod composer;
mod draft;
mod note;
mod orders;
mod question;
mod signed;

use axum::Router;
use axum::routing::get;

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(note::NOTE, get(note::show).post(note::write))
        .route(signed::ADDENDA, get(signed::adding).post(signed::add))
        .route(signed::COSIGN, get(signed::cosigning).post(signed::cosign))
        .route(orders::ORDERS, get(orders::show))
        .route(composer::NEW, get(composer::show).post(composer::compose))
        .route(
            orders::TRANSMIT,
            get(orders::transmitting).post(orders::transmit),
        )
        .route(orders::CANCEL, get(orders::cancelling).post(orders::cancel))
}
