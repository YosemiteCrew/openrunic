//! The public pages: what openrunic is, and what it does for hospitals, for patients and for developers.
//!
//! They are the only pages that a stranger is meant to find. Each is there once in every language, at an address that
//! says which one, so whoever follows a link reads the words that its sender has read. They ask the API for nothing, and
//! nobody has to sign in for them.
//!
//! A page is not a function here but a value: its texts, its links and its bands, in the order of the page. One function
//! draws all of them.

mod audience;
mod developers;
mod frame;
mod home;
mod hospitals;
mod links;
mod page;
mod patients;

use axum::Router;
use axum::routing::get;
use openrunic_app_core::{Answer, Guest};
use openrunic_i18n::Language;

use crate::audience::address;
use crate::page::PublicPage;

/// The rules for what is only there on these pages.
pub const STYLES: &str = include_str!("styles.css");

const PAGES: [&PublicPage; 4] = [
    &home::PAGE,
    &hospitals::PAGE,
    &patients::PAGE,
    &developers::PAGE,
];

/// The public pages, each in every language.
///
/// The app names their addresses among those that are open to everybody. One that it leaves out leads to the page for
/// signing in.
pub fn pages() -> Router {
    let in_every_language = Language::ALL
        .into_iter()
        .flat_map(|t| PAGES.into_iter().map(move |page| (t, page)));
    in_every_language.fold(Router::new(), |pages, (t, page)| {
        pages.route(
            &address(t, page.path),
            get(async move |_: Guest| Answer::Ok(page.draw(t))),
        )
    })
}
