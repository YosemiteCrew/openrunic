//! An app on the desk of a test.

use std::future::pending;
use std::io;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use axum::Router;
use axum::http::HeaderMap;
use axum::http::header::SET_COOKIE;
use jiff::{SignedDuration, Timestamp, civil::date, tz::Offset};
use maud::html;
use openrunic_api_core::testing::Demo;
use openrunic_api_core::{Principal, listen};
use tokio::net::TcpListener;

use super::stand_in::StandIn;
use super::visitor::Visitor;
use crate::cookie::Way;
use crate::log::Log;
use crate::serve::{App, Server as Inner};
use crate::session::{Person, Session};
use crate::settings::Settings;

/// The key the cookies of every test are sealed with. The servers of one run have the same, as two servers of one
/// practice do.
static KEY: LazyLock<String> = LazyLock::new(|| crate::oidc::random().unwrap_or_default());

/// When every test begins.
pub(super) fn morning() -> Timestamp {
    let morning = Offset::UTC.to_timestamp(date(2026, 8, 12).at(10, 20, 0, 0));
    morning.unwrap_or_default()
}

/// A server of an app, with a clock that a test can turn.
///
/// It is Wednesday, 12 August 2026, twenty past ten in the morning, until a test says otherwise. That is the day
/// of the demo practice.
#[derive(Clone)]
pub struct Server {
    pub(super) router: Router,
    inner: Arc<Inner>,
    clock: Arc<Mutex<Timestamp>>,
    log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// A server as it stands in a practice, asking this API.
    #[must_use]
    #[track_caller]
    pub fn new(app: App, api: &StandIn) -> Self {
        Self::with(app, &[("OPENRUNIC_API_INTERNAL_URL", api.address())])
    }

    /// The same with these settings, by the names of the environment. A session key is there unless one of them
    /// says otherwise.
    ///
    /// # Panics
    ///
    /// When the server would not start with them.
    #[must_use]
    #[track_caller]
    pub fn with(app: App, settings: &[(&str, &str)]) -> Self {
        let given = |name: &str| {
            let value = settings.iter().rfind(|(known, _)| *known == name);
            let value = value.map(|(_, value)| (*value).to_owned());
            value.or_else(|| (name == "SESSION_COOKIE_SECRET").then(|| KEY.clone()))
        };
        let clock = Arc::new(Mutex::new(morning()));
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let (told, written) = (Arc::clone(&clock), Arc::clone(&log));
        let now = Box::new(move || *told.lock().unwrap_or_else(PoisonError::into_inner));
        let write = Log::new(move |line| {
            written
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(line.to_owned());
        });
        let server = Settings::read(3000, given)
            .map_err(Into::into)
            .and_then(|settings| Inner::new(app, settings, now, write));
        let inner = match server {
            Ok(server) => Arc::new(server),
            Err(error) => super::fail(std::panic::Location::caller(), error),
        };
        Self {
            router: Arc::clone(&inner).router(),
            inner,
            clock,
            log,
        }
    }

    /// Somebody who opens a browser that has never been here.
    #[must_use]
    pub fn visitor(&self) -> Visitor {
        Visitor::new(self.clone())
    }

    /// Somebody who has just signed in, with a role and with the token `token-of-<role>`, which the demo
    /// practice of [`demo`](super::demo) knows too.
    #[must_use]
    #[track_caller]
    pub fn signed_in(&self, role: &str) -> Visitor {
        let person = Person {
            subject: format!("subject-of-{role}"),
            display_name: "Alex Example".to_owned(),
        };
        self.signed_in_as(person, &format!("token-of-{role}"))
    }

    /// This person of the demo practice, who has just signed in:
    /// `server.signed_in_with(&demo, Principal { facilities: vec![site], ..demo.principal("biller") })`.
    #[must_use]
    #[track_caller]
    pub fn signed_in_with(&self, demo: &Demo, who: Principal) -> Visitor {
        let person = Person {
            subject: who.subject.clone(),
            display_name: "Alex Example".to_owned(),
        };
        self.signed_in_as(person, &demo.token(who))
    }

    /// The same with everything chosen.
    ///
    /// # Panics
    ///
    /// When the token is longer than a browser keeps.
    #[must_use]
    #[track_caller]
    pub fn signed_in_as(&self, person: Person, token: &str) -> Visitor {
        let mut visitor = self.visitor();
        let cookies = self.session(person, token, true);
        visitor.arrives_with(cookies.iter().map(String::as_str), token);
        visitor
    }

    /// Serves it over the network, for a test that looks at it with a real browser, and says at which address.
    /// It is there as long as the runtime.
    ///
    /// # Errors
    ///
    /// When there is no port for it.
    pub async fn serve(&self) -> io::Result<String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = format!("http://{}", listener.local_addr()?);
        tokio::spawn(listen(self.router.clone(), listener, pending()));
        Ok(address)
    }

    /// What a real browser holds at that address once this person has signed in: names and values.
    ///
    /// # Panics
    ///
    /// When the token is longer than a browser keeps.
    #[must_use]
    #[track_caller]
    pub fn cookies(&self, person: Person, token: &str) -> Vec<(String, String)> {
        let cookies = self.session(person, token, false);
        let cookies = cookies.iter().filter_map(|cookie| {
            let (cookie, _) = cookie.split_once(';')?;
            cookie.split_once('=')
        });
        cookies
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    /// The cookies of a session that begins now, as the server writes them to somebody who came by `https` or not.
    #[track_caller]
    fn session(&self, person: Person, token: &str, https: bool) -> Vec<String> {
        let now = self.now();
        let session = Session {
            number: crate::oidc::random().unwrap_or_default(),
            token: token.to_owned(),
            person,
            started: now,
            seen: now,
        };
        let way = Way {
            https,
            secure: true,
        };
        let mut answer = HeaderMap::new();
        let cookie = &self.inner.cookies.session;
        if cookie.write(&mut answer, way, &session).is_none() {
            super::fail(
                std::panic::Location::caller(),
                "a browser does not keep a token as long as this one",
            );
        }
        let cookies = answer.get_all(SET_COOKIE).iter();
        cookies
            .filter_map(|cookie| Some(cookie.to_str().ok()?.to_owned()))
            .collect()
    }

    /// What time it is.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets time pass.
    pub fn passes(&self, time: SignedDuration) {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) += time;
    }

    /// Sets the clock.
    pub fn is_at(&self, now: Timestamp) {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    /// What it has written into its log.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// An app with these pages and nothing around them but what every page has: a heading, the actions, the page, and
/// the commands. It is enough for the pages of one part, whose tests then need no other part.
#[must_use]
pub fn app(pages: Router) -> App {
    App {
        cookies: "test",
        home: "/",
        open: &[],
        pages,
        frame: |_, page| {
            Box::pin(async move {
                let body = html! {
                    main id="main" tabindex="-1" {
                        h1 { (page.title) }
                        @if !page.description.is_empty() { p { (page.description) } }
                        @if let Some(controls) = &page.controls { (controls) }
                        @if let Some(actions) = &page.actions { (actions) }
                        (page.body)
                    }
                    @if let Some(rail) = &page.rail { aside aria-label="Beside the page" { (rail) } }
                    @if let Some(commands) = &page.commands {
                        div role="listbox" aria-label="Commands" { (commands) }
                    }
                };
                crate::Page { body, ..page }
            })
        },
        main: "main",
        tab: |_, title| title.to_owned(),
        styles: &[],
    }
}
