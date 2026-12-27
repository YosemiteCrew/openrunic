//! The administration: who works here and what each role allows, the facilities, and the audit trail.
//!
//! - `hub`: the first page, which leads to all the others.
//! - `users`: the people who work here. `account` is one of them, `invitation` adds one, and `roles` says what
//!   each role allows. `directory` knows who has which role and works where.
//! - `facilities`: the places where the practice sees patients.
//! - `audit`: who did what, with `event` for one entry of it, `export` for a file, and `trail` for the words.
//!
//! The form builder, the integrations and the pages for developers belong to the administration as well, and are in
//! `openrunic-web-reports`, together with what the pages of both share.

mod account;
mod audit;
mod directory;
mod event;
mod export;
mod facilities;
mod hub;
mod invitation;
mod roles;
mod trail;
mod users;

use axum::Router;
use axum::routing::get;
use maud::{Html, html};
use openrunic_web_reports::shared::ADMIN;

/// The rules that these screens add to the stylesheet of the app. Those that they share with the other pages of the
/// administration are in [`openrunic_web_reports::STYLES`].
pub const STYLES: &str = include_str!("styles.css");

/// The screens at their addresses.
pub fn pages() -> Router {
    Router::new()
        .route(ADMIN, get(hub::show))
        .route(users::USERS, get(users::show).post(users::search))
        .route(
            invitation::NEW,
            get(invitation::blank).post(invitation::add),
        )
        .route(roles::ROLES, get(roles::show))
        .route(
            "/admin/users/{id}",
            get(account::show).post(account::change),
        )
        .route(facilities::FACILITIES, get(facilities::show))
        .route(
            facilities::NEW,
            get(facilities::blank).post(facilities::add),
        )
        .route(
            "/admin/facilities/{id}",
            get(facilities::edit).post(facilities::save),
        )
        .route(audit::AUDIT, get(audit::show).post(audit::ask))
        .route(export::FILE, get(export::file))
        .route("/admin/audit/{id}", get(event::show))
}

/// One line of what is known about something.
struct Line<'a> {
    term: &'a str,
    value: Html,
    /// Whether it is a code, in which every character counts.
    mono: bool,
}

impl<'a> Line<'a> {
    fn new(term: &'a str, value: Html) -> Self {
        Self {
            term,
            value,
            mono: false,
        }
    }

    fn code(term: &'a str, value: &str) -> Self {
        Self {
            term,
            value: html! { (value) },
            mono: true,
        }
    }
}

/// What is known about something, in one column or in two where there is room.
fn details(columns: u8, lines: &[Line<'_>]) -> Html {
    html! {
        dl class="or-details" data-columns=(columns) {
            @for line in lines {
                div class="or-details__row" {
                    dt class="or-small or-details__label" { (line.term) }
                    dd class={ (if line.mono { "or-mono" } else { "or-body" }) " or-details__value" } { (line.value) }
                }
            }
        }
    }
}
