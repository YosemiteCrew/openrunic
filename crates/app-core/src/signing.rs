//! The addresses both apps have besides their pages: signing out, saying that somebody is there, the way
//! over the sign-in server, and whether the API is there.

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::digest::{SHA256, digest};
use axum::Router;
use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use maud::{Html, html};
use openrunic_i18n::{LANGUAGE_COOKIE, Language};
use openrunic_ui::{Button, Input, InputKind};
use serde::{Deserialize, Serialize};

use crate::address::{Reason, SIGN_IN, safe, sign_in};
use crate::failure::Failure;
use crate::oidc::{Failed, Flow, SignInServer};
use crate::origin;
use crate::page::{Answer, Drawn, Reply};
use crate::session::Person;
use crate::visit::{Asked, Entry, Guest};
use crate::{Form, PostForm, field};

/// Where a form is sent that ends the session. A link does not: a page elsewhere could otherwise sign people out by
/// showing a picture with this address.
pub const SIGN_OUT: &str = "/sign-out";

/// The program in the browser asks this while somebody works on one page for longer, and when they come back to it.
pub(crate) const PRESENT: &str = "/session";

pub(crate) const START: &str = "/auth/start";
pub(crate) const CALLBACK: &str = "/auth/callback";

/// Whether this server and the API are there. The banner at the top of every page asks it, and so can
/// whatever watches over the installation.
pub(crate) const HEALTH: &str = "/api/health";

/// Whether somebody typed this token.
///
/// How long it takes to say so depends on neither of the two. From a comparison that stops at the first
/// wrong letter, somebody could find out the right ones one after the other.
#[must_use]
pub fn is_same_token(typed: &str, known: &str) -> bool {
    let [typed, known] = [typed, known].map(|token| digest(&SHA256, token.as_bytes()));
    verify_slices_are_equal(typed.as_ref(), known.as_ref()).is_ok()
}

/// The language somebody reads: what they have chosen, or else what their browser asks for.
pub(crate) fn language(headers: &HeaderMap) -> Language {
    // A cookie of another program on the same host may hold anything, and must not hide ours.
    let chosen = crate::cookie::find(headers, LANGUAGE_COOKIE);
    let chosen = chosen.map(|tag| format!("{LANGUAGE_COOKIE}={tag}"));
    let asked_for = headers
        .get(ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok());
    Language::for_request(chosen.as_deref(), asked_for)
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Leave {
    /// `idle` when nobody was there and the browser did it.
    reason: Option<Reason>,
    /// Whose page it comes from.
    who: Whose,
}

pub(crate) async fn leave(headers: HeaderMap, leave: Entry<Leave>) -> Reply {
    let Leave { reason, who } = &leave.values;
    let page = origin::page_before(&headers);
    let address = match reason {
        // Nobody has touched this page for a while, and somebody else has signed in since in another tab of the same
        // browser. Their session goes on. They have not asked for this page, which may be a chart, so they get their own
        // first one.
        Some(Reason::Idle) if leave.person.as_ref().is_some_and(|person| !who.is(person)) => {
            let home = leave.server.app.home.to_owned();
            return Reply::new(Drawn::Go(StatusCode::SEE_OTHER, home));
        }
        // Whoever comes back goes on where they were.
        Some(Reason::Idle) => sign_in(page, Some(Reason::Idle)),
        _ => SIGN_IN.to_owned(),
    };
    Reply::new(Drawn::End(address))
}

/// For whom a page was made that is still open somewhere: the subject of a person, or nothing when it does not say so.
#[derive(Default, Deserialize)]
#[serde(transparent)]
struct Whose(String);

impl Whose {
    fn is(&self, person: &Person) -> bool {
        self.0.is_empty() || self.0 == person.subject
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Present {
    /// Whose page asks.
    who: Whose,
}

/// Whether the session is still there, and still that of whoever the page is for: in another tab of the same browser
/// somebody else may have signed in since.
///
/// The quarter of an hour begins anew with this as with everything else that somebody does, which is for `serve` to see to.
pub(crate) async fn present(page: Entry<Present>) -> Reply {
    let status = match &page.person {
        Some(person) if page.values.who.is(person) => StatusCode::NO_CONTENT,
        Some(_) => StatusCode::CONFLICT,
        None => StatusCode::UNAUTHORIZED,
    };
    Reply::raw(status, "text/plain", "")
}

/// The answer says no more than that, because anybody may ask here. Why the API is not there is in the log, and why it
/// is not ready is in its own.
pub(crate) async fn health(guest: Guest) -> Reply {
    let (status, said) = match guest.server.api.is_ready().await {
        Ok(status) if status.is_success() => (StatusCode::OK, r#"{"status":"ok"}"#.to_owned()),
        Ok(status) => (
            StatusCode::SERVICE_UNAVAILABLE,
            format!(r#"{{"status":"degraded","api":{}}}"#, status.as_u16()),
        ),
        Err(_) => (
            StatusCode::BAD_GATEWAY,
            r#"{"status":"unreachable"}"#.to_owned(),
        ),
    };
    Reply::raw(status, "application/json", said)
}

/// What the address of the page for signing in says: where somebody wanted to go, and why they are here.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Coming {
    /// An address of this app. It is looked at when somebody has signed in, not before.
    pub next: Option<String>,
    /// Why they have to sign in again.
    pub reason: Option<Reason>,
}

/// What somebody signs in with who has a token.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct WithToken {
    /// The token, as it was typed.
    pub token: String,
    /// Where they wanted to go.
    pub next: Option<String>,
}

/// The form for it. Only its words and its looks belong to an app.
pub struct TokenForm<'a> {
    /// The class of the form.
    pub class: &'a str,
    /// What the field is called.
    pub label: &'a str,
    /// Where somebody gets a token.
    pub hint: &'a str,
    /// The button.
    pub submit: &'a str,
    /// The button while the answer is on its way.
    pub busy: &'a str,
}

impl TokenForm<'_> {
    /// The form with what was typed into it and what is wrong with that.
    #[must_use]
    pub fn draw(&self, t: Language, form: &Form<'_, WithToken>) -> Html {
        let (token, next) = (field!(form.token), field!(form.next));
        html! {
            (PostForm {
                // This page has no app around it and the next one has, so the browser itself has to go there.
                plain: true,
                class: self.class,
                ..PostForm::new(t, form, SIGN_IN, html! {
                    (Input {
                        kind: InputKind::Password,
                        hint: self.hint,
                        autocomplete: "off",
                        ..token.input(self.label)
                    })
                    (next.hidden())
                    (Button {
                        label: self.submit,
                        busy: self.busy,
                        needs: &token.id,
                        full_width: true,
                        ..Button::default()
                    })
                })
            })
        }
    }
}

/// The addresses for signing in with the sign-in server of the practice.
///
/// An app that offers it merges them into its pages, and shows a link to them when
/// [`Settings::has_sign_in_server`](crate::Settings::has_sign_in_server) says that there is one.
pub fn sign_in_server() -> Router {
    Router::new()
        .route(START, get(start))
        .route(CALLBACK, get(callback))
}

/// The link to the sign-in server, for somebody who wants to go to `next` afterwards. Give it `data-plain`: it
/// leaves this server.
#[must_use]
pub fn sign_in_server_address(next: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Query<'a> {
        next: Option<&'a str>,
    }
    crate::address(
        START,
        &Query {
            next: next.and_then(safe),
        },
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Start {
    next: Option<String>,
}

/// Sends the browser to the sign-in server, with a cookie by which we know it again.
async fn start(guest: Guest, Asked(asked): Asked<Start>) -> Response {
    let begun = begin(&guest, asked.next.clone()).await;
    begun.unwrap_or_else(|failed| back(&guest, asked.next.as_deref(), &failed))
}

async fn begin(guest: &Guest, next: Option<String>) -> Result<Response, Failed> {
    let server = &guest.server;
    let there = configured(guest)?;
    let endpoints = there.discover(&server.http).await?;
    // Whether that is a place to go is decided when somebody has signed in.
    let begun = there.begin(&endpoints, next, guest.now);
    let (mut flow, address) = begun.ok_or("there are no random numbers")?;
    let mut answer = Drawn::Go(StatusCode::SEE_OTHER, address).into_response();
    let cookie = &server.cookies.flow;
    if cookie
        .write(answer.headers_mut(), guest.way, &flow)
        .is_none()
    {
        // An address that long has no room in a cookie. Signing in matters more than where it leads.
        flow.next = None;
        let written = cookie.write(answer.headers_mut(), guest.way, &flow);
        written.ok_or("the cookie for it is too long")?;
    }
    Ok(answer)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Callback {
    code: String,
    state: String,
    error: String,
}

/// The browser comes back from the sign-in server.
///
/// Whatever is wrong, the answer is the page for signing in, which says so and still knows where somebody wanted to go.
/// The log says what it was. The cookie is gone in every case: a sign-in is tried once.
async fn callback(guest: Guest, headers: HeaderMap, Asked(asked): Asked<Callback>) -> Response {
    let cookie = &guest.server.cookies.flow;
    let flow: Option<Flow> = cookie.read(&headers, guest.way);
    let mut answer = match finish(&guest, flow.as_ref(), &asked).await {
        Ok(drawn) => drawn.into_response(),
        Err(failed) => {
            let next = flow.as_ref().and_then(|flow| flow.next.as_deref());
            back(&guest, next, &failed)
        }
    };
    cookie.clear(&headers, answer.headers_mut(), guest.way);
    answer
}

/// The order matters. Nothing is asked of the sign-in server before it is certain that this browser has
/// begun this sign-in, so nobody can have us spend a code that belongs to somebody else.
async fn finish(guest: &Guest, flow: Option<&Flow>, asked: &Callback) -> Result<Drawn, Failed> {
    let there = configured(guest)?;
    let flow = flow.ok_or("this browser has not begun one, or its cookie was changed")?;
    if flow.is_over(guest.now) {
        return Err("it took longer than ten minutes".into());
    }
    if !asked.error.is_empty() {
        let said = code(&asked.error);
        return Err(format!("the sign-in server answered {said}").into());
    }
    if asked.code.is_empty() || asked.state != flow.state {
        return Err("the answer belongs to another sign-in".into());
    }
    let done = there.finish(&guest.server.http, flow, &asked.code, guest.now);
    let (token, person) = done.await?;
    let begun: Answer<Drawn> = guest.enter(token, person, flow.next.as_deref());
    begun.map_err(|_: Failure| "the access token is longer than a browser keeps".into())
}

/// The codes of the standard are words like `access_denied`. Anything else came from whoever wrote the
/// address, and is not repeated.
fn code(error: &str) -> &str {
    let is_code = error.len() <= 64 && error.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if is_code { error } else { "an error" }
}

fn configured(guest: &Guest) -> Result<&SignInServer, &'static str> {
    let there = guest.settings().sign_in_server.as_ref();
    there.ok_or("no sign-in server is set up")
}

/// Back to the page for signing in, from where the next attempt leads to `next` as well.
fn back(guest: &Guest, next: Option<&str>, failed: &Failed) -> Response {
    let why = &failed.why;
    guest
        .server
        .log
        .write(&format!("signing in with the sign-in server: {why}"));
    let reason = match failed.no_answer {
        true => Reason::Unreachable,
        false => Reason::Failed,
    };
    Drawn::Go(StatusCode::SEE_OTHER, sign_in(next, Some(reason))).into_response()
}
