//! Where a request came from, as the browser itself tells it.

use axum::http::header::{HOST, ORIGIN, REFERER};
use axum::http::{HeaderMap, HeaderName};

const SEC_FETCH_SITE: HeaderName = HeaderName::from_static("sec-fetch-site");
const FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");

/// The program in the browser sends this with what it asks for by itself: a board that renews itself, the
/// question whether the server or the session is still there.
pub(crate) const UNASKED: HeaderName = HeaderName::from_static("x-openrunic-unasked");

/// A header as text. When several proxies wrote into one, the first entry is the one nearest to the
/// browser.
fn text(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let value = headers.get(name)?.to_str().ok()?;
    value.split(',').next().map(str::trim)
}

/// Whether the address in the browser begins with `https`. The proxy in front says so: this server
/// itself speaks plain http.
pub(crate) fn is_https(headers: &HeaderMap) -> bool {
    text(headers, FORWARDED_PROTO).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https"))
}

/// Whether an address (`https://ehr.example.org/patients`) or an origin is on this server.
///
/// The name of this server is the one the browser asked for. Some proxies put their own name for it into
/// `Host` and the browser's into `X-Forwarded-Host`; a page elsewhere can set neither.
fn is_ours(headers: &HeaderMap, address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once("://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    let same_scheme =
        text(headers, FORWARDED_PROTO).is_none_or(|expected| scheme.eq_ignore_ascii_case(expected));
    same_scheme
        && [HOST, FORWARDED_HOST]
            .into_iter()
            .filter_map(|name| text(headers, name))
            .any(|ours| ours.eq_ignore_ascii_case(host))
}

/// Whether one of our own pages sent this. Every request that changes something needs it.
///
/// Without this check, a page somebody is sent to could post a form to this server, and the browser
/// would add the cookie of whoever is signed in. `Sec-Fetch-Site` cannot be set by a page and every
/// current browser sends it over https. Older ones, and plain http, are asked for `Origin`, which goes
/// with every form that is posted. A request with neither does not come from a browser at work here.
pub(crate) fn from_our_page(headers: &HeaderMap) -> bool {
    match headers.get(SEC_FETCH_SITE) {
        Some(site) => site == "same-origin",
        None => text(headers, ORIGIN).is_some_and(|origin| is_ours(headers, origin)),
    }
}

/// Whether a person at this computer asked for the page: by following a link of ours, or by typing
/// the address.
///
/// Only then does a session begin its quarter of an hour anew. The cookie also comes with links on
/// other pages, so a page elsewhere that opens this application every few minutes would otherwise
/// keep an empty room signed in for the whole day.
pub(crate) fn from_a_person(headers: &HeaderMap) -> bool {
    if headers.contains_key(UNASKED) {
        return false;
    }
    match headers.get(SEC_FETCH_SITE) {
        Some(site) => site == "same-origin" || site == "none",
        None => text(headers, REFERER).is_some_and(|page| is_ours(headers, page)),
    }
}

/// The page of ours that sent this, as a path with its query.
pub(crate) fn page_before(headers: &HeaderMap) -> Option<&str> {
    let page = text(headers, REFERER).filter(|page| is_ours(headers, page))?;
    let host = page.split_once("://")?.1;
    host.find('/').and_then(|path| host.get(path..))
}

/// The origin of an address, for a rule about where a page may connect to. `None` when there is something
/// in it that would begin another rule.
pub(crate) fn of(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
    let is_one = matches!(scheme, "http" | "https" | "ws" | "wss") && !host.is_empty();
    (is_one && host.chars().all(is_plain)).then(|| address.get(..scheme.len() + 3 + host.len()))?
}
