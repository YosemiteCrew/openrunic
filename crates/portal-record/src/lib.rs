//! Pages of the patient portal: the health record, the forms that a patient fills in, and the workspace for an expert.
//!
//! Every page is a function that asks the API and draws a page. What stands around it is in `openrunic-portal`, and
//! everything that is the same on all of them is in `openrunic-app-core`. The README says what somebody would otherwise
//! undo.

mod expert;
mod forms;
mod health_record;
mod questionnaire;

use axum::Router;
use axum::routing::{get, post};

/// The rules that these pages add to the stylesheet of the portal.
pub const STYLES: &str = include_str!("styles.css");

/// Where somebody writes to their care team. It belongs to another area, so this knows its address and nothing else about
/// it.
const MESSAGES: &str = "/messages";

/// The pages at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(health_record::HEALTH_RECORD, get(health_record::show))
        .route(forms::FORMS, get(forms::show))
        .route(
            &format!("{}/{{id}}", forms::FORMS),
            get(questionnaire::show).post(questionnaire::answer),
        )
        .route(
            &format!("{}/{{id}}/check", forms::FORMS),
            post(questionnaire::check),
        )
        .route(expert::EXPERT, get(expert::show).post(expert::submit))
}
