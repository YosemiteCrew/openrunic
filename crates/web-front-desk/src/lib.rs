//! The screens of the front desk: finding a patient and registering one, the day with its visits, and the flow board.
//!
//! Every screen is a function that asks the API and draws a page, and everything that is the same on all of them is in
//! `openrunic-app-core`. The README says what somebody would otherwise undo.

mod booking;
mod check_in;
mod clock;
mod day;
mod duplicates;
mod finding;
mod flow_board;
mod grid;
#[macro_use]
mod places;
mod registration;
mod request;
mod roster;
mod schedule;
mod states;

use axum::Router;
use axum::routing::{get, post};
use openrunic_app_core::{Failure, FailureKind, Mistakes};
use openrunic_ui::Press;
use uuid::Uuid;

/// The rules that these screens add to the stylesheet of the app.
pub const STYLES: &str = concat!(include_str!("styles.css"), places!());

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(roster::PATIENTS, get(roster::show).post(roster::search))
        .route(
            registration::NEW,
            get(registration::blank).post(registration::register),
        )
        .route(registration::CHECK, post(registration::check))
        .route(schedule::SCHEDULE, get(schedule::show))
        .route(finding::FIND, get(finding::open).post(finding::search))
        .route(booking::BOOK, get(booking::open).post(booking::book))
        .route(
            check_in::CHECK_IN,
            get(check_in::ask).post(check_in::check_in),
        )
        .route(
            flow_board::BOARD,
            get(flow_board::show).post(flow_board::step),
        )
}

/// The chart of a patient. It belongs to another area, so this knows its address and nothing else about it.
fn chart(patient: Uuid) -> String {
    format!("{}/{patient}", roster::PATIENTS)
}

/// The button that sends its form with this step.
const fn step(value: &'static str) -> Press<'static> {
    Press::SubmitAs {
        name: "step",
        value,
    }
}

/// What a page refuses by itself, because what it was asked for is not possible any more. Nothing was sent to the API.
fn refused(why: &str) -> Mistakes {
    let mut failure = Failure::new(FailureKind::Refused);
    why.clone_into(&mut failure.detail);
    failure.into()
}
