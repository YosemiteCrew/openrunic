//! The patient portal: the frame around every page, signing in, the first page, appointments, messages and bills.
//!
//! An area that is bigger has a crate of its own, such as the health record with the forms, and the assistant. The README
//! says how one more is added.

mod appointments;
mod bills;
mod frame;
mod home;
mod messages;
mod sections;
mod sign_in;
mod words;

use axum::Router;
use axum::routing::get;
use openrunic_app_core::App;
use openrunic_i18n::say;

use crate::sections::{APPOINTMENTS, BILLS, HOME, MESSAGES};

/// The portal, ready to be run.
#[must_use]
pub fn app() -> App {
    App {
        cookies: "or_portal",
        home: HOME,
        open: &[],
        pages: Router::new()
            .merge(sign_in::pages())
            .route(HOME, get(home::show))
            .route(APPOINTMENTS, get(appointments::show))
            .route(MESSAGES, get(messages::show_first))
            .route(
                &format!("{MESSAGES}/{{id}}"),
                get(messages::show).post(messages::reply),
            )
            .route(BILLS, get(bills::show))
            .route(&format!("{BILLS}/{{id}}"), get(bills::show_one))
            .merge(openrunic_portal_assistant::pages())
            .merge(openrunic_portal_record::pages()),
        frame: |visit, page| Box::pin(frame::around(visit, page)),
        main: frame::MAIN,
        tab: |t, page| say!(t, "portal.app.titleTemplate", page = page),
        styles: &[
            include_str!("styles.css"),
            openrunic_portal_assistant::STYLES,
            openrunic_portal_record::STYLES,
        ],
    }
}
