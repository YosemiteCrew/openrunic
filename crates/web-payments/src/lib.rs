//! The screens for what patients owe: taking a payment, and sending statements.
//!
//! Every screen is a function that asks the API and draws a page, and everything that is the same on all of them is in
//! `openrunic-app-core`. The README says what somebody would otherwise undo.

mod accounts;
mod desk;
mod money;
mod receipt;
mod run;
mod statement;
mod statements;

use axum::Router;
use axum::routing::{get, post};

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(desk::PAYMENTS, get(desk::show).post(desk::act))
        .route(
            &format!("{}/{{id}}/void", desk::PAYMENTS),
            post(receipt::void),
        )
        .route(
            &format!("{}/{{id}}/refund", desk::PAYMENTS),
            post(receipt::refund),
        )
        .route(
            statements::STATEMENTS,
            get(statements::show).post(statements::act),
        )
}
