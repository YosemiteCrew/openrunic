//! The one function that every request goes through.

use std::borrow::Cow;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use aws_lc_rs::error::Unspecified;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, LOCATION, REFERRER_POLICY, SET_COOKIE,
    STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{Extensions, HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Version};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use jiff::{SignedDuration, Timestamp};
use maud::Html;
use openrunic_i18n::Language;
use openrunic_ui::FOLDER;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};

use crate::address::{Reason, SIGN_IN, for_header, sign_in, tidied};
use crate::api::Api;
use crate::cookie::{Cookie, Way};
use crate::draw::{self, Keeps};
use crate::failure::{Failure, FailureKind};
use crate::kept::{Fate, READER, Typed};
use crate::log::Log;
use crate::origin;
use crate::page::{Drawn, Message, Page};
use crate::seal::Seal;
use crate::session::{Ended, LONGEST, Session};
use crate::settings::Settings;
use crate::signing;
use crate::stream::STREAM;
use crate::visit::{Guest, Visit, arrived};

/// Which of the two apps this is: everything that is different between them.
#[derive(Clone)]
pub struct App {
    /// What the names of its cookies begin with. Both apps may be at the same address.
    pub cookies: &'static str,
    /// Where somebody goes who signs in and did not want to go anywhere in particular.
    pub home: &'static str,
    /// Its addresses that are open to everybody, letter by letter.
    ///
    /// Every other address needs somebody who is signed in, one that does not exist as well. A pattern
    /// would open pages that nobody has thought of yet.
    pub open: &'static [&'static str],
    /// Its pages.
    pub pages: Router,
    /// Draws the app around a page of somebody who is signed in: the same page, with everything as its
    /// body.
    pub frame: Frame,
    /// The id of the element that holds the page, for whoever wants to get past the navigation.
    pub main: &'static str,
    /// What the tab says for a page: "Patients - openrunic".
    pub tab: fn(Language, &str) -> String,
    /// The rules of its own that the stylesheet has after those of the design system: those of the frame,
    /// and those of each part.
    pub styles: &'static [&'static str],
}

/// See [`App::frame`]: `|visit, page| Box::pin(frame(visit, page))`.
pub type Frame = for<'a> fn(&'a Visit, Page) -> Pin<Box<dyn Future<Output = Page> + Send + 'a>>;

/// Everything that stays the same from one request to the next.
pub(crate) struct Server {
    pub app: App,
    pub settings: Settings,
    pub api: Api,
    pub http: Client,
    pub log: Log,
    pub cookies: Cookies,
    /// What the stylesheet is called today.
    pub style: String,
    /// By their addresses.
    files: HashMap<String, (&'static str, Bytes)>,
    ended: Ended,
    clock: Clock,
}

/// The time. It is given to the server so that a test can set it.
pub(crate) type Clock = Box<dyn Fn() -> Timestamp + Send + Sync>;

pub(crate) struct Cookies {
    pub session: Cookie,
    /// A sign-in that is going on at the sign-in server.
    pub flow: Cookie,
    /// What the next page has to say.
    said: Cookie,
    /// What somebody has typed when their session ends. It is in a page, because a cookie is too small for it.
    pub kept: Seal,
}

/// A message, and the address of the page that has to say it.
#[derive(Deserialize, Serialize)]
struct Said {
    at: String,
    message: Message,
}

impl Cookies {
    fn new(app: &str, secret: &str) -> Result<Self, Unspecified> {
        let cookie = |name: &str, lasts| -> Result<_, Unspecified> {
            let name = format!("{app}_{name}");
            let seal = Seal::new(secret, &name)?;
            Ok(Cookie { name, lasts, seal })
        };
        Ok(Self {
            session: cookie("session", LONGEST)?,
            flow: cookie("oidc_flow", crate::oidc::PATIENCE)?,
            // The next page is asked for at once. A message that nobody has picked up by then is about
            // something that they have left.
            said: cookie("said", SignedDuration::from_mins(1))?,
            kept: Seal::new(secret, &format!("{app}_kept"))?,
        })
    }
}

/// The addresses that both apps have, and that nobody has to be signed in for.
const OWN: [&str; 6] = [
    SIGN_IN,
    signing::SIGN_OUT,
    signing::PRESENT,
    signing::START,
    signing::CALLBACK,
    signing::HEALTH,
];

/// The rules for what this crate draws. They come before those of the app.
const STYLES: &str = include_str!("styles.css");

const PERMISSIONS_POLICY: HeaderName = HeaderName::from_static("permissions-policy");

impl Server {
    pub fn new(
        app: App,
        settings: Settings,
        clock: Clock,
        log: Log,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let http = crate::api::client()?;
        let cookies = Cookies::new(app.cookies, &settings.secret);
        let style = openrunic_ui::stylesheet(&[&[STYLES], app.styles].concat().concat());
        let program = [
            openrunic_client_files::SCRIPT,
            openrunic_client_files::PROGRAM,
        ];
        let program = program.map(|file| {
            let bytes = Cow::Borrowed(file.bytes);
            (file.name.to_owned(), file.content_type, bytes)
        });
        let files = openrunic_ui::files().cloned().chain([style.clone()]);
        let files = files
            .map(|file| (file.name, file.content_type, file.bytes))
            .chain(program);
        let files = files.map(|(name, content_type, bytes)| {
            let bytes = match bytes {
                Cow::Borrowed(bytes) => Bytes::from_static(bytes),
                Cow::Owned(bytes) => Bytes::from(bytes),
            };
            (format!("{FOLDER}{name}"), (content_type, bytes))
        });
        Ok(Self {
            api: Api::new(http.clone(), settings.api.clone(), log.clone()),
            http,
            log,
            cookies: cookies.map_err(|_| "the sessions cannot be sealed")?,
            files: files.collect(),
            style: style.name,
            ended: Ended::default(),
            clock,
            app,
            settings,
        })
    }

    /// The pages, with `serve` around all of them and around every address that is none.
    pub fn router(self: Arc<Self>) -> Router {
        Router::new()
            .route(signing::SIGN_OUT, post(signing::leave))
            .route(signing::PRESENT, post(signing::present))
            .route(signing::HEALTH, get(signing::health))
            .merge(self.app.pages.clone())
            .layer(from_fn_with_state(self, serve))
            .layer(CompressionLayer::new().compress_when(gets_smaller()))
    }
}

/// Which answers travel compressed: pages, styles and programs, which are a fraction of their size then.
///
/// Pictures and fonts are compressed already. An answer that comes in pieces is left as it is, because its
/// pieces would wait here for one another.
fn gets_smaller() -> impl Predicate {
    let comes_at_once = |_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions| {
        !headers.contains_key(STREAM)
    };
    DefaultPredicate::new()
        .and(NotForContentType::const_new("font/"))
        .and(comes_at_once)
}

/// Every request goes through here, and nothing is served beside it.
async fn serve(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    let is_https = origin::is_https(request.headers());
    let path = request.uri().path().to_owned();
    let mut answer = match server.files.get(&path) {
        Some((content_type, content)) => file(content_type, content.clone()),
        None => {
            // On its own: a change that has begun is finished even if the browser is gone, and a page that
            // breaks takes nothing else with it.
            let t = signing::language(request.headers());
            match tokio::spawn(answer(Arc::clone(&server), t, request, next)).await {
                Ok(answer) => answer,
                Err(_) => broken(&server, t, &path),
            }
        }
    };
    let headers = answer.headers_mut();
    for (name, value) in [
        (CACHE_CONTROL, "no-store"),
        (
            CONTENT_SECURITY_POLICY,
            "default-src 'none'; frame-ancestors 'none'",
        ),
        (PERMISSIONS_POLICY, NOTHING),
        // Not `no-referrer`: a browser that is told so says `Origin: null` with every form, and `Origin` is
        // how an older one tells us that the form is ours.
        (REFERRER_POLICY, "same-origin"),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (X_FRAME_OPTIONS, "DENY"),
    ] {
        // A page has said some of it itself, because it needs more than nothing.
        headers
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }
    if is_https {
        let year = HeaderValue::from_static("max-age=31536000");
        headers.insert(STRICT_TRANSPORT_SECURITY, year);
    }
    answer
}

/// What a page may use of the device: nothing.
const NOTHING: &str =
    "camera=(), display-capture=(), geolocation=(), microphone=(), payment=(), usb=()";

/// Somebody who is signed in can dictate. A browser keeps the rules that came with the first page, and our
/// program fetches the others into it, so the rules are the same on all of them.
const MICROPHONE: &str =
    "camera=(), display-capture=(), geolocation=(), microphone=(self), payment=(), usb=()";

/// Who is asking, may they, what does the page say, what does the browser keep, how does it look.
async fn answer(server: Arc<Server>, t: Language, request: Request, next: Next) -> Response {
    let asking = Asking::read(server, t, &request);
    let visit = asking.visit.as_ref();
    let reader = visit.map(|visit| visit.person.subject.clone());
    READER
        .scope(reader, answer_to(&asking, request, next))
        .await
}

async fn answer_to(asking: &Asking, request: Request, next: Next) -> Response {
    let fate = asking.visit.as_ref().map(|visit| visit.fate.clone());
    let typed = Typed::new(
        &asking.server,
        asking.kept.as_ref(),
        fate.unwrap_or_default(),
    );
    let mut answer = match asking.refusal() {
        Some(drawn) => {
            // Nobody reads what a page elsewhere has sent, not even to give it back.
            if asking.is_ours()
                && !asking.reads()
                && let Ok(sent) = arrived(request, &()).await
            {
                typed.set_aside(&sent);
            }
            drawn.into_response()
        }
        None => next.run(asking.introduced(request, &typed)).await,
    };
    let drawn = answer.extensions_mut().remove::<Drawn>();
    let drawn = drawn.unwrap_or_else(|| undrawn(answer.status()));
    let mut cookies = HeaderMap::new();
    let (goes_on, message) = asking.remember(&drawn, &mut cookies);
    // A sign-in that is going on has a cookie of its own, and has written it already.
    let written = answer.headers().get_all(SET_COOKIE);
    cookies.extend(written.iter().map(|cookie| (SET_COOKIE, cookie.clone())));
    let mut answer = asking.draw(drawn, message, answer, &typed).await;
    answer.headers_mut().remove(SET_COOKIE);
    if let Some(session) = goes_on {
        // Somebody may have signed out while this was on its way. Then the browser keeps nothing of it, neither their
        // session nor what was done, because by now it may be somebody else who sits there.
        if asking.server.ended.has(session) {
            return answer;
        }
        let session = Session {
            seen: asking.now,
            ..session.clone()
        };
        let kept = &asking.server.cookies.session;
        kept.write(&mut cookies, asking.way, &session);
    }
    answer.headers_mut().extend(cookies);
    answer
}

/// A request, and what is known before anybody looks at what it wants.
struct Asking {
    server: Arc<Server>,
    t: Language,
    now: Timestamp,
    way: Way,
    headers: HeaderMap,
    method: Method,
    path: String,
    /// The path with the query.
    address: String,
    /// Whether everybody may be here.
    is_open: bool,
    /// The session in the cookie, dead or alive.
    kept: Option<Session>,
    /// The same, if it still counts.
    visit: Option<Visit>,
}

impl Asking {
    fn read(server: Arc<Server>, t: Language, request: &Request) -> Self {
        let headers = request.headers().clone();
        let now = (server.clock)();
        let way = Way {
            https: origin::is_https(&headers),
            secure: !server.settings.development,
        };
        let path = request.uri().path().to_owned();
        let address = request.uri().path_and_query();
        let address = address.map_or("/", |address| address.as_str()).to_owned();
        let kept: Option<Session> = server.cookies.session.read(&headers, way);
        let live = kept
            .as_ref()
            .filter(|kept| kept.is_live(now) && !server.ended.has(kept));
        let visit = live.map(|session| Visit {
            t,
            person: session.person.clone(),
            now,
            path: path.clone(),
            again: Some(address.clone()),
            ends: session.started + LONGEST,
            token: session.token.clone(),
            takes_pieces: headers.contains_key(STREAM),
            fate: Fate::default(),
            server: State(Arc::clone(&server)),
        });
        Self {
            t,
            now,
            way,
            method: request.method().clone(),
            address,
            is_open: OWN.contains(&path.as_str()) || server.app.open.contains(&path.as_str()),
            path,
            headers,
            kept,
            visit,
            server,
        }
    }

    /// Whether it only wants to see something.
    fn reads(&self) -> bool {
        matches!(self.method, Method::GET | Method::HEAD)
    }

    /// Whether it may go on: it only wants to see something, or one of our own pages has sent it.
    fn is_ours(&self) -> bool {
        self.reads() || origin::from_our_page(&self.headers)
    }

    /// Who the app is drawn around the page for. Nothing is asked of the API on behalf of a form from
    /// somewhere else, and an open page brings everything it needs.
    fn framed(&self) -> Option<&Visit> {
        self.visit
            .as_ref()
            .filter(|_| !self.is_open && self.is_ours())
    }

    /// What is answered without looking for a page.
    fn refusal(&self) -> Option<Drawn> {
        if !self.is_ours() {
            return Some(Drawn::Refused(StatusCode::FORBIDDEN));
        }
        if self.reads()
            && let Some(address) = tidied(&self.address)
        {
            return Some(Drawn::Go(StatusCode::PERMANENT_REDIRECT, address));
        }
        match &self.visit {
            None if !self.is_open => Some(Failure::new(FailureKind::SignedOut).into()),
            Some(_) if self.reads() && self.path == SIGN_IN => {
                let home = self.server.app.home.to_owned();
                Some(Drawn::Go(StatusCode::TEMPORARY_REDIRECT, home))
            }
            _ => None,
        }
    }

    /// The request with the answers to who is there, for the extractors, and a place for what somebody has typed.
    fn introduced(&self, mut request: Request, typed: &Typed) -> Request {
        let known = request.extensions_mut();
        known.insert(typed.clone());
        known.insert(Guest {
            t: self.t,
            now: self.now,
            path: self.path.clone(),
            person: self.visit.as_ref().map(|visit| visit.person.clone()),
            way: self.way,
            server: State(Arc::clone(&self.server)),
        });
        if let Some(visit) = &self.visit {
            known.insert(visit.clone());
        }
        request
    }

    /// Writes the cookies the browser goes on with, and takes out the message that this page has to say. A session that
    /// goes on is not written yet, because it can still end before the whole answer is there.
    fn remember(
        &self,
        drawn: &Drawn,
        answer: &mut HeaderMap,
    ) -> (Option<&Session>, Option<Message>) {
        let cookies = &self.server.cookies;
        // What a page elsewhere sends is no sign that anybody is here.
        let by_a_person =
            origin::from_a_person(&self.headers) && !matches!(drawn, Drawn::Refused(_));
        let begun = match drawn {
            Drawn::Begin(session, _) => Some(session),
            _ => None,
        };
        let has_left = begun.is_some() || matches!(drawn, Drawn::End(_));
        let is_over = has_left
            || matches!(drawn, Drawn::Failure(failure) if failure.kind == FailureKind::SignedOut);
        let live = self.kept.as_ref().filter(|_| self.visit.is_some());
        // Whoever signs out, or lets somebody else sign in, has left for good, also when their time was over already. A
        // page that they had opened before that can still be on its way.
        let ended = if has_left {
            self.kept.as_ref()
        } else {
            live.filter(|_| is_over)
        };
        if let Some(ended) = ended {
            self.server.ended.add(ended, self.now);
        }
        let live = live.filter(|_| !is_over);
        if let Some(begun) = begun {
            cookies.session.write(answer, self.way, begun);
        } else if live.is_none() && self.kept.is_some() {
            // Only one that this server has written. What it cannot read may be the session of another
            // instance, which was given another key.
            cookies.session.clear(&self.headers, answer, self.way);
        }
        let goes_on = live.filter(|_| by_a_person);

        if let Drawn::Done(at, message) = drawn {
            let said = Said {
                // As the browser asks for it a moment later.
                at: for_header(at.split('#').next().unwrap_or_default()),
                message: message.clone(),
            };
            if cookies.said.write(answer, self.way, &said).is_none() {
                let log = &self.server.log;
                log.write(&format!("the message of {} is too long", self.path));
            }
            return (goes_on, None);
        }
        let said: Option<Said> = cookies.said.read(&self.headers, self.way);
        let Some(said) = said else {
            return (goes_on, None);
        };
        // Beside something that did not come it counts all the more: whoever does not read that it was done does it again.
        let is_heard = by_a_person
            && self.method == Method::GET
            && said.at == self.address
            && matches!(drawn, Drawn::Page(_) | Drawn::Failure(_));
        if is_heard || is_over {
            cookies.said.clear(&self.headers, answer, self.way);
        }
        (goes_on, is_heard.then_some(said.message))
    }

    async fn draw(
        &self,
        drawn: Drawn,
        message: Option<Message>,
        answer: Response,
        typed: &Typed,
    ) -> Response {
        match drawn {
            Drawn::AsItIs => answer,
            Drawn::Go(status, address) => go(status, &address),
            Drawn::Begin(_, address) | Drawn::End(address) | Drawn::Done(address, _) => {
                go(StatusCode::SEE_OTHER, &address)
            }
            Drawn::Failure(failure) if failure.kind == FailureKind::SignedOut => {
                if let Some(page) = self.kept(typed, &Keeps::SignedOut) {
                    return page;
                }
                let (status, next) = if self.reads() {
                    (StatusCode::TEMPORARY_REDIRECT, Some(self.address.as_str()))
                } else {
                    // The address a form goes to is often none that can be opened.
                    (StatusCode::SEE_OTHER, origin::page_before(&self.headers))
                };
                go(status, &sign_in(next, Some(Reason::Expired)))
            }
            Drawn::Failure(failure) => {
                let why = if typed.is_by_somebody_else() {
                    Some(Keeps::ForSomebodyElse)
                } else if !failure.may_pass() {
                    None
                } else if typed.may_be_saved() {
                    Some(Keeps::Unsure(&failure))
                } else {
                    Some(Keeps::Unsaved(&failure))
                };
                if let Some(page) = why.and_then(|why| self.kept(typed, &why)) {
                    return page;
                }
                self.failed(failure.status(), &failure, message).await
            }
            Drawn::Refused(status) => {
                self.failed(status, &Failure::new(FailureKind::Refused), None)
                    .await
            }
            Drawn::Again(status, page) => self.page(status, page, None).await,
            Drawn::Page(page) if self.reads() => self.page(StatusCode::OK, page, message).await,
            Drawn::Page(_) => {
                let log = &self.server.log;
                log.write(&format!("{} answered a form with a page", self.path));
                self.failed(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &Failure::new(FailureKind::Broken),
                    None,
                )
                .await
            }
        }
    }

    /// The page that keeps what somebody has typed, if there is something to keep. Nothing is drawn around it, because
    /// it shows nothing of whoever is signed in.
    fn kept(&self, typed: &Typed, why: &Keeps<'_>) -> Option<Response> {
        let page = draw::kept(self.t, &self.address, &typed.closed()?, why);
        let page = draw::alone(self.server.app.main, page);
        let html = draw::document(&self.server, self.t, &page, None, None);
        let status = match why {
            Keeps::SignedOut => StatusCode::UNAUTHORIZED,
            Keeps::ForSomebodyElse => StatusCode::FORBIDDEN,
            Keeps::Unsaved(failure) | Keeps::Unsure(failure) => failure.status(),
        };
        let mut answer = html_answer(status, html);
        let headers = answer.headers_mut();
        headers.insert(CONTENT_SECURITY_POLICY, rules(&page.connects));
        Some(answer)
    }

    async fn failed(
        &self,
        status: StatusCode,
        failure: &Failure,
        message: Option<Message>,
    ) -> Response {
        // The address a form goes to is often none that can be opened. The page it stood on can.
        let again = if self.reads() {
            Some(self.address.as_str())
        } else {
            origin::page_before(&self.headers)
        };
        let page = draw::failed(self.t, failure, again);
        let page = match self.framed() {
            Some(_) => page,
            None => draw::alone(self.server.app.main, page),
        };
        self.page(status, page, message).await
    }

    async fn page(&self, status: StatusCode, page: Page, message: Option<Message>) -> Response {
        let visit = self.framed();
        let page = match visit {
            Some(visit) => (self.server.app.frame)(visit, page).await,
            None => page,
        };
        let html = draw::document(&self.server, self.t, &page, message.as_ref(), visit);
        let mut answer = html_answer(status, html);
        let headers = answer.headers_mut();
        headers.insert(CONTENT_SECURITY_POLICY, rules(&page.connects));
        if visit.is_some() {
            headers.insert(PERMISSIONS_POLICY, HeaderValue::from_static(MICROPHONE));
        } else if page.public.is_some() && self.visit.is_none() {
            headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        }
        answer
    }
}

/// What an answer means that no page has drawn: an address that does not exist, a form sent to a page that
/// takes none.
fn undrawn(status: StatusCode) -> Drawn {
    match status {
        StatusCode::NOT_FOUND => Failure::new(FailureKind::NotFound).into(),
        status if status.is_client_error() => Drawn::Refused(status),
        status if status.is_server_error() => Failure::new(FailureKind::Broken).into(),
        _ => Drawn::AsItIs,
    }
}

fn go(status: StatusCode, address: &str) -> Response {
    let mut answer = status.into_response();
    // `for_header` leaves nothing that a header cannot hold.
    if let Ok(address) = HeaderValue::from_str(&for_header(address)) {
        answer.headers_mut().insert(LOCATION, address);
    }
    answer
}

fn html_answer(status: StatusCode, html: Html) -> Response {
    let mut answer = Response::new(Body::from(html.into_string()));
    *answer.status_mut() = status;
    let html = HeaderValue::from_static("text/html; charset=utf-8");
    answer.headers_mut().insert(CONTENT_TYPE, html);
    answer
}

/// A file of the app. The hash of its content is in its name, so a browser may keep it for good.
fn file(content_type: &'static str, content: Bytes) -> Response {
    let mut answer = Response::new(Body::from(content));
    let headers = answer.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    let forever = HeaderValue::from_static("public, max-age=31536000, immutable");
    headers.insert(CACHE_CONTROL, forever);
    answer
}

/// Where a page may get things from: from this server, and its program besides that from the servers the
/// practice has named.
fn rules(others: &[String]) -> HeaderValue {
    let mut connect = String::new();
    let mut media = "'none'";
    for origin in others.iter().filter_map(|address| origin::of(address)) {
        connect.push(' ');
        connect.push_str(origin);
        media = "'self' blob:";
    }
    HeaderValue::from_str(&format!(
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; font-src 'self'; \
         img-src 'self'; connect-src 'self'{connect}; media-src {media}; form-action 'self'; \
         frame-ancestors 'none'; base-uri 'none'"
    ))
    .unwrap_or(HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"))
}

/// The page when drawing one has broken. It asks nobody for anything, because that may be what broke.
fn broken(server: &Server, t: Language, path: &str) -> Response {
    let reference = draw::reference();
    server
        .log
        .write(&format!("reference {reference}: {path} broke"));
    let page = draw::broken(t, server.app.main, &reference);
    let html = draw::document(server, t, &page, None, None);
    let mut answer = html_answer(StatusCode::INTERNAL_SERVER_ERROR, html);
    answer
        .headers_mut()
        .insert(CONTENT_SECURITY_POLICY, rules(&[]));
    answer
}
