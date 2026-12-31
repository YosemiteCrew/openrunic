//! The billing screens: fee sheets, claims, remittances, and the insurance of a patient.
//!
//! Every screen is a function that asks the API and draws a page, and everything that is the same on all of them is in
//! `openrunic-app-core`. The README says what somebody would otherwise undo.

mod charges;
mod claim;
mod fee_sheet;
mod insurance;
mod names;
mod overview;
mod picker;
mod queue;
mod remittances;
pub mod shared;
mod stage;

use axum::Router;
use axum::routing::get;

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(shared::BILLING, get(overview::show))
        .route(charges::CHARGES, get(charges::show).post(charges::act))
        .route(queue::CLAIMS, get(queue::show).post(queue::act))
        .route(
            remittances::REMITTANCES,
            get(remittances::show).post(remittances::act),
        )
        .route(
            insurance::INSURANCE,
            get(insurance::show).post(insurance::act),
        )
}
