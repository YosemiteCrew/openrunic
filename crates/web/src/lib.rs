//! The app for the staff: the frame around every screen, signing in, and the way to the screens.
//!
//! The screens themselves are in the crates whose names begin with `web-`, one for each area. The README says how
//! one more is added.

mod frame;
mod front_door;
mod navigation;
mod palette;
mod sign_in;

use axum::Router;
use openrunic_app_core::{App, sign_in_server};

/// The app, ready to be run.
#[must_use]
pub fn app() -> App {
    App {
        cookies: "or",
        home: navigation::HOME,
        open: &front_door::OPEN,
        pages: Router::new()
            .merge(front_door::pages())
            .merge(sign_in::pages())
            .merge(sign_in_server())
            .merge(openrunic_web_public::pages())
            .merge(palette::pages())
            .merge(openrunic_web_front_desk::pages())
            .merge(openrunic_web_chart::pages())
            .merge(openrunic_web_claims::pages())
            .merge(openrunic_web_encounter::pages())
            .merge(openrunic_web_payments::pages())
            .merge(openrunic_web_worklists::pages())
            .merge(openrunic_web_assistant::pages())
            .merge(openrunic_web_admin::pages())
            .merge(openrunic_web_reports::pages()),
        frame: |visit, page| Box::pin(frame::around(visit, page)),
        main: frame::MAIN,
        tab: |_, page| format!("{page} - openrunic"),
        styles: &[
            include_str!("styles.css"),
            openrunic_web_public::STYLES,
            openrunic_web_front_desk::STYLES,
            openrunic_web_chart::STYLES,
            openrunic_web_claims::STYLES,
            openrunic_web_encounter::STYLES,
            openrunic_web_payments::STYLES,
            openrunic_web_worklists::STYLES,
            openrunic_web_assistant::STYLES,
            openrunic_web_admin::STYLES,
            openrunic_web_reports::STYLES,
        ],
    }
}
