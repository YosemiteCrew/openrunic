//! The reports of the practice, the forms it draws up, and the pages for its integrations and developers.
//!
//! Every screen is a function that asks the API and draws a page, and everything that is the same on all of them is in
//! `openrunic-app-core`. The README says what somebody would otherwise undo.

mod builder;
mod condition;
mod dashboard;
mod developer;
mod drawn;
mod fields;
mod forms;
mod integrations;
mod new_form;
mod preview;
mod publish;
mod reports;
pub mod shared;
mod visits;

use axum::Router;
use axum::routing::get;

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(reports::REPORTS, get(reports::show))
        .route(visits::FILE, get(visits::export))
        .route(forms::FORMS, get(forms::show).post(forms::edit))
        .route(new_form::NEW, get(new_form::blank).post(new_form::create))
        .route(publish::PUBLISH, get(publish::ask).post(publish::publish))
        .route(integrations::INTEGRATIONS, get(integrations::show))
        .route(developer::DEVELOPER, get(developer::show))
}
