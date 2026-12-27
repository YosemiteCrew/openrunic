//! The addresses that people know: the server itself, and the public pages without a language.

use axum::Router;
use axum::extract::RawQuery;
use axum::routing::get;
use openrunic_app_core::{Guest, Reply};

use crate::navigation::HOME;

/// Everything besides signing in that is open to everybody, letter by letter: the public pages, and the addresses
/// that lead to them.
///
/// The last three are what a browser or a search engine asks for by itself. There is nothing there, and it is told so:
/// neither of them can sign in.
pub(crate) const OPEN: [&str; 15] = [
    "/",
    "/for/developers",
    "/for/hospitals",
    "/for/patients",
    "/en",
    "/en/for/developers",
    "/en/for/hospitals",
    "/en/for/patients",
    "/es",
    "/es/for/developers",
    "/es/for/hospitals",
    "/es/for/patients",
    "/favicon.ico",
    "/robots.txt",
    "/sitemap.xml",
];

pub(crate) fn pages() -> Router {
    Router::new()
        .route("/", get(front))
        .route("/for/developers", get(in_a_language))
        .route("/for/hospitals", get(in_a_language))
        .route("/for/patients", get(in_a_language))
}

/// Somebody who works here goes to work, and everybody else to the public page in their language.
async fn front(guest: Guest, query: RawQuery) -> Reply {
    if guest.person.is_some() {
        guest.go(HOME)
    } else {
        in_a_language(guest, query).await
    }
}

/// A browser keeps a redirect for good when it is told to, and then goes on showing a language that the reader has
/// changed since. So it is told that this one is for now.
async fn in_a_language(guest: Guest, RawQuery(query): RawQuery) -> Reply {
    let path = guest.path.trim_end_matches('/');
    let query = query.map_or(String::new(), |query| format!("?{query}"));
    guest.go(format!("/{}{path}{query}", guest.t.tag()))
}
