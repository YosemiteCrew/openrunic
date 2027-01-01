//! The one function that serves every request, and the server around it.
//!
//! It gives the request a number, finds out who is asking and for which practice, checks what the route
//! needs, lets the route do its work, keeps or undoes that, writes the audit trail, and turns whatever
//! went wrong into a [`Problem`]. A route sees none of it and can skip none of it.

use std::{
    collections::BTreeMap,
    error::Error,
    future::poll_fn,
    io::Write,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    sync::Arc,
    task::Poll,
    time::Duration,
};

use axum::{
    Extension, Router,
    body::{Body, Bytes},
    extract::Request,
    http::{
        Extensions, HeaderMap, HeaderName, HeaderValue, Method, StatusCode,
        header::{
            ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS,
            ACCESS_CONTROL_ALLOW_ORIGIN, ACCESS_CONTROL_MAX_AGE, AUTHORIZATION, ORIGIN,
            REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, VARY, WWW_AUTHENTICATE,
            X_CONTENT_TYPE_OPTIONS, X_DNS_PREFETCH_CONTROL, X_FRAME_OPTIONS, X_XSS_PROTECTION,
        },
    },
    response::Response,
    routing::{MethodFilter, on},
};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
    service::TowerToHyperService,
};
use openrunic_database::Database;
use openrunic_schema::{Instant, json};
use serde_json::json;
use tokio::{
    net::TcpListener,
    sync::mpsc,
    time::{Instant as Tick, timeout, timeout_at},
};
use uuid::Uuid;

use crate::{
    Caller, Principal, Problem, Route, Shared, SignIn, Visitor,
    answer::{JSON, content},
    anyone,
    input::arrived,
    openapi,
    problem::CHALLENGE,
    route::Service,
    scope::name_kinds,
    trail::{Asked, is_fhir},
};

/// How long the work for a request may take, unless its route says otherwise. Whoever is waiting has
/// given up long before.
pub(crate) const LONGEST: Duration = Duration::from_secs(30);

/// How long a connection may take to say what it wants.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long the requests that are being served when the server is stopped have to finish.
const FAREWELL: Duration = Duration::from_secs(30);

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");
pub(crate) const PRACTICE: HeaderName = HeaderName::from_static("x-openrunic-tenant");

tokio::task_local! {
    /// The number of the request that a task answers.
    static ANSWERED: String;
}

/// The number of the request that is being answered: the one in the log, in the audit trail and in the
/// header `x-request-id`. For what is written down without a [`Caller`] or a [`Visitor`] at hand, such as
/// the record of a call to a partner.
///
/// Outside of a request there is none.
#[must_use]
pub fn current_request() -> Option<String> {
    ANSWERED.try_with(String::clone).ok()
}

/// Where a line for whoever runs this goes. No line has anything in it that a patient could be known
/// by.
pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

/// The API: some routes, and what they need.
///
/// ```no_run
/// # use openrunic_api_core::{Route, Server, SignIn, listen, settings::{Settings, Variables}};
/// # use openrunic_database::Database;
/// # async fn start(
/// #     routes: Vec<Route>,
/// #     listener: tokio::net::TcpListener,
/// #     stop: impl Future<Output = ()>,
/// # ) -> Result<(), Box<dyn std::error::Error>> {
/// let mut variables = Variables::new(|name| std::env::var(name).ok());
/// let settings = Settings::read(&mut variables);
/// // A group with settings of its own reads them here, from the same `variables`.
/// variables.finish()?;
///
/// let database = Database::at(&settings.database)?;
/// let sign_in = SignIn::new(&settings, &database)?;
/// let server = Server::new(database, sign_in, routes).open_to(settings.origins);
/// listen(server.router()?, listener, stop).await;
/// # Ok(())
/// # }
/// ```
pub struct Server {
    database: Database,
    sign_in: SignIn,
    origins: Vec<String>,
    routes: Vec<Route>,
    shared: Extensions,
    log: Log,
}

/// What stays the same from one request to the next.
struct Standing {
    database: Database,
    sign_in: SignIn,
    origins: Vec<String>,
    shared: Extensions,
    log: Log,
}

impl Server {
    /// The API with these routes.
    #[must_use]
    pub fn new(
        database: Database,
        sign_in: SignIn,
        routes: impl IntoIterator<Item = Route>,
    ) -> Self {
        let log = |line: &str| {
            // Without anywhere to write to there is nobody to tell either.
            let _ = writeln!(std::io::stdout(), "{line}");
        };
        Self {
            database,
            sign_in,
            origins: Vec::new(),
            routes: routes.into_iter().collect(),
            shared: Extensions::new(),
            log: Arc::new(log),
        }
    }

    /// Lets the pages of these websites ask it directly from a browser, such as
    /// `https://emr.example.org`. No other website can.
    #[must_use]
    pub fn open_to(mut self, origins: Vec<String>) -> Self {
        self.origins = origins;
        self
    }

    /// Gives every route something: a service [`Outside`](crate::Outside), or what they
    /// [share](crate::Shared).
    #[must_use]
    pub fn with<T: ?Sized + Send + Sync + 'static>(mut self, shared: Arc<T>) -> Self {
        self.shared.insert(shared);
        self
    }

    /// Writes its log somewhere else than to the standard output.
    #[must_use]
    pub fn logging_to(mut self, log: Log) -> Self {
        self.log = log;
        self
    }

    /// Everything that answers to a request.
    ///
    /// # Errors
    ///
    /// When the routes contradict what is published about them, see [`openapi::document`], and when a
    /// request could be meant for two of them.
    pub fn router(self) -> Result<Router, String> {
        let document = Published(Bytes::from(openapi::document(&self.routes)?.to_string()));
        let readiness = Readiness(self.database.clone());
        let own = [
            Route::unlisted(Method::GET, "/healthz", anyone(health)),
            Route::unlisted(Method::GET, "/readyz", anyone(ready)).with(Arc::new(readiness)),
            Route::unlisted(Method::GET, "/openapi.json", anyone(description))
                .with(Arc::new(document)),
        ];
        let standing = Arc::new(Standing {
            database: self.database,
            sign_in: self.sign_in,
            origins: self.origins,
            shared: self.shared,
            log: self.log,
        });
        let mut router = Router::new();
        let mut addresses = Addresses::new();
        for route in self.routes.into_iter().chain(own) {
            only_one(&mut addresses, &route)?;
            let method = MethodFilter::try_from(route.method.clone());
            let method = method.map_err(|error| format!("{}: {error}", route.path))?;
            let path = route.path.clone();
            let (route, standing) = (Some(Arc::new(route)), Arc::clone(&standing));
            let served = move |request| serve(Arc::clone(&standing), route.clone(), request);
            router = router.route(&path, on(method, served));
        }
        let nowhere = move |request| serve(Arc::clone(&standing), None, request);
        Ok(router
            .method_not_allowed_fallback(nowhere.clone())
            .fallback(nowhere))
    }
}

/// The addresses there are, without the names of what varies in them, and under each the address as it
/// is written and the methods it answers to.
type Addresses = BTreeMap<String, (String, Vec<Method>)>;

/// Refuses a second route for the same requests. An address is also the same when only the name of what
/// varies in it is another: `/notes/{id}` and `/notes/{note}`.
fn only_one(addresses: &mut Addresses, route: &Route) -> Result<(), String> {
    let unnamed = |part: &str| if part.starts_with('{') { "{}" } else { part }.to_owned();
    let parts: Vec<_> = route.path.split('/').map(unnamed).collect();
    let written = || (route.path.clone(), Vec::new());
    let (path, methods) = addresses.entry(parts.join("/")).or_insert_with(written);
    if *path != route.path {
        return Err(format!("{path} and {} are the same address", route.path));
    }
    if methods.contains(&route.method) {
        return Err(format!("two routes answer to {} {path}", route.method));
    }
    methods.push(route.method.clone());
    Ok(())
}

/// Something that is still being done. Nothing is ever sent: the channel closes with the last of them.
enum Busy {}

/// Serves connections until `stop` is over, and then lets those finish that have begun.
pub async fn listen(router: Router, listener: TcpListener, stop: impl Future<Output = ()>) {
    let (busy, mut idle) = mpsc::channel::<Busy>(1);
    let router = router.layer(Extension(busy));
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new()).header_read_timeout(PATIENCE);
    let open = GracefulShutdown::new();
    let mut stop = pin!(stop);
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = &mut stop => break,
        };
        let Ok((stream, _)) = accepted else {
            // Usually there are too many files open. Trying again at once would only make that worse.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        // Without this the parts of a stream wait for each other.
        if stream.set_nodelay(true).is_err() {
            continue;
        }
        let service = TowerToHyperService::new(router.clone());
        let connection = open.watch(http.serve_connection(TokioIo::new(stream), service));
        // Somebody who goes away in the middle is no error of ours. What happened to the request is in
        // the log already.
        tokio::spawn(async move { connection.await.ok() });
    }
    drop((listener, router));
    let done = async {
        open.shutdown().await;
        // What was begun for somebody who has hung up since goes on without a connection.
        idle.recv().await;
    };
    let _ = timeout(FAREWELL, done).await;
}

async fn serve(standing: Arc<Standing>, route: Option<Arc<Route>>, request: Request) -> Response {
    let (began, at) = (std::time::Instant::now(), Instant::now());
    let id = request_id(request.headers());
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    let origin = standing.trusts(request.headers());

    let is_question = method == Method::OPTIONS && !standing.origins.is_empty();
    let mut response = if is_question {
        preflight()
    } else {
        let answer = answer(Arc::clone(&standing), route, request, id.clone(), at);
        // On its own: somebody who hangs up does not cut short what has begun, such as a message to a
        // pharmacy that was sent and not yet written down.
        match tokio::spawn(ANSWERED.scope(id.clone(), answer)).await {
            Ok(response) => response,
            Err(_) => standing.problem(&Problem::internal(PANICKED), &path, &id),
        }
    };

    let headers = response.headers_mut();
    headers.extend(SECURITY);
    if let Some(origin) = origin {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
    if !standing.origins.is_empty() {
        headers.append(VARY, HeaderValue::from_name(ORIGIN));
    }
    if let Ok(id) = HeaderValue::try_from(&id) {
        headers.insert(REQUEST_ID, id);
    }
    // Without the query, which has names in it.
    let (status, took) = (response.status().as_u16(), began.elapsed().as_millis());
    (standing.log)(&format!("{method} {path} {status} {took}ms {id}"));
    response
}

async fn answer(
    standing: Arc<Standing>,
    route: Option<Arc<Route>>,
    request: Request,
    id: String,
    at: Instant,
) -> Response {
    // It is dropped at the end of this, and the server does not stop before that.
    let _busy = request.extensions().get::<mpsc::Sender<Busy>>().cloned();
    let path = request.uri().path().to_owned();
    let answer = respond(&standing, route.as_deref(), request, &id, at).await;
    answer.unwrap_or_else(|problem| standing.problem(&problem, &path, &id))
}

async fn respond(
    standing: &Standing,
    route: Option<&Route>,
    mut request: Request,
    id: &str,
    at: Instant,
) -> Result<Response, Problem> {
    let longest = route.map_or(LONGEST, |route| route.longest);
    if let Some(route) = route {
        let at_hand = request.extensions_mut();
        at_hand.extend(standing.shared.clone());
        at_hand.extend(route.handler.operation.at_hand.clone());
        at_hand.extend(route.shared.clone());
    }
    let served = route.map(|route| &route.handler.service);
    if let Some(Service::Anyone(run)) = served {
        let mut visitor = Visitor {
            request_id: id.to_owned(),
        };
        return Limit::from_now(longest)
            .of(run(&mut visitor, request))
            .await;
    }

    let known = standing.who(request.headers(), at);
    let principal = Limit::from_now(LONGEST).of(known).await?;
    let named = request.headers().get(PRACTICE).map(HeaderValue::as_bytes);
    let elsewhere =
        named.is_some_and(|named| Uuid::try_parse_ascii(named).ok() != Some(principal.practice));
    let is_limited = name_kinds(&principal.scopes) && !is_fhir(request.uri().path());
    let asked = Asked {
        permissions: principal.permissions(),
        principal,
        id: id.to_owned(),
        method: request.method().to_string(),
        path: request.uri().path().to_owned(),
        at,
        log: Arc::clone(&standing.log),
    };
    let mut caller = Caller::new(asked, standing.database.clone());
    let answer = async {
        if elsewhere {
            let detail = "The request names an organisation this principal cannot access.";
            return Err(caller.turn_away(json!({ "reason": "organisation" }), detail));
        }
        let Some(Service::SignedIn(needed, run)) = served else {
            return Err(Problem::not_found("No route matches this path."));
        };
        if is_limited {
            let detail = "This token is for some of the records only, and no address outside /fhir can keep to that.";
            let problem = caller.turn_away(json!({ "reason": "scope" }), detail);
            return Err(problem.for_reason("scope"));
        }
        for permission in needed {
            caller.needs(*permission)?;
        }
        // The work begins when there is something to work with, however slow the line is.
        let request = arrived(request).await?;
        let answer = run(&mut caller, request);
        Limit::from_now(longest).of(unbroken(answer)).await
    };
    let answer = answer.await;
    caller.finish(answer).await
}

/// Makes an error of a panic. What the route has looked at until then has to be written down as after any
/// other error.
async fn unbroken<T>(work: impl Future<Output = Result<T, Problem>>) -> Result<T, Problem> {
    let mut work = pin!(work);
    poll_fn(|context| {
        // Nothing of what may be half done is used again: the transaction is undone.
        let polled = catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(context)));
        polled.unwrap_or_else(|_| Poll::Ready(Err(Problem::internal(PANICKED))))
    })
    .await
}

/// What it said is not repeated, because it can quote a name. Rust writes it to the error output, with the
/// line it came from.
const PANICKED: &str = "the route panicked, and the error output says where";

/// How long the work for a request may take from beginning to end.
///
/// What comes after that, keeping what was done and writing it down, is not cut short. Nobody could say
/// then whether it had been kept, and the database has a limit of its own for each of these statements.
struct Limit {
    longest: Duration,
    until: Tick,
}

impl Limit {
    fn from_now(longest: Duration) -> Self {
        let until = Tick::now() + longest;
        Self { longest, until }
    }

    /// Ends a part of the request that is not done in time.
    async fn of<T>(&self, work: impl Future<Output = Result<T, Problem>>) -> Result<T, Problem> {
        let seconds = self.longest.as_secs();
        let late = |_| Problem::internal(format!("it was not done after {seconds} seconds"));
        timeout_at(self.until, work).await.map_err(late)?
    }
}

impl Standing {
    /// Who is asking, by the token in the request.
    async fn who(&self, headers: &HeaderMap, at: Instant) -> Result<Principal, Problem> {
        let token = headers.get(AUTHORIZATION).and_then(bearer);
        let token = token.ok_or_else(|| Problem::unauthenticated("A bearer token is required."))?;
        let principal = self.sign_in.who(token, at).await?;
        principal.ok_or_else(|| Problem::unauthenticated("The bearer token is not valid."))
    }

    /// The website that is asking, when it is one of those that may.
    fn trusts(&self, headers: &HeaderMap) -> Option<HeaderValue> {
        let origin = headers.get(ORIGIN)?;
        let is_known = self
            .origins
            .iter()
            .any(|known| known.as_bytes() == origin.as_bytes());
        is_known.then(|| origin.clone())
    }

    /// The answer that says what is wrong. Why, as far as that is our own affair, goes to the log.
    fn problem(&self, problem: &Problem, path: &str, id: &str) -> Response {
        if let Some(cause) = problem.source() {
            (self.log)(&format!("{id} {path}: {}", reasons(cause)));
        }
        let (body, kind) = if is_fhir(path) {
            let outcome = problem.operation_outcome(id);
            (json::write(&outcome), "application/fhir+json")
        } else {
            let document = problem.document(path, id);
            (json::write(&document), "application/problem+json")
        };
        let mut response = content(kind, body.unwrap_or_default());
        *response.status_mut() = problem.kind.status();
        if response.status() == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(WWW_AUTHENTICATE, CHALLENGE);
        }
        response
    }
}

/// What an error says, and what the errors behind it say about why.
pub(crate) fn reasons(error: &(dyn Error + 'static)) -> String {
    let behind = std::iter::successors(error.source(), |&error| error.source());
    behind.fold(error.to_string(), |said, error| format!("{said}: {error}"))
}

/// The token of `Bearer <token>`.
fn bearer(header: &HeaderValue) -> Option<&str> {
    let (scheme, token) = header.to_str().ok()?.split_once([' ', '\t'])?;
    let token = token.trim_start_matches([' ', '\t']);
    let is_one = !token.is_empty() && !token.contains([' ', '\t']);
    (scheme.eq_ignore_ascii_case("bearer") && is_one).then_some(token)
}

/// The number of the request: the one it came with, if that can be written into a log and a header, or
/// a new one.
fn request_id(headers: &HeaderMap) -> String {
    let given = headers.get(REQUEST_ID).and_then(|id| id.to_str().ok());
    let is_usable = |id: &&str| id.len() <= 128 && !id.is_empty() && !id.contains([' ', '\t']);
    given
        .filter(is_usable)
        .map_or_else(|| Uuid::now_v7().to_string(), str::to_owned)
}

/// The answer to a browser that asks whether a page may ask.
fn preflight() -> Response {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    let headers = response.headers_mut();
    for (name, value) in [
        (ACCESS_CONTROL_MAX_AGE, "600"),
        (
            ACCESS_CONTROL_ALLOW_METHODS,
            "GET,HEAD,POST,PUT,PATCH,DELETE",
        ),
        (ACCESS_CONTROL_ALLOW_HEADERS, "authorization,content-type"),
        (VARY, "Access-Control-Request-Headers"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// What every answer tells a browser that should ever show it.
const SECURITY: [(HeaderName, HeaderValue); 11] = [
    header("cross-origin-resource-policy", "same-origin"),
    header("cross-origin-opener-policy", "same-origin"),
    header("origin-agent-cluster", "?1"),
    (REFERRER_POLICY, HeaderValue::from_static("no-referrer")),
    (
        STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=15552000; includeSubDomains"),
    ),
    (X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
    (X_DNS_PREFETCH_CONTROL, HeaderValue::from_static("off")),
    header("x-download-options", "noopen"),
    (X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN")),
    header("x-permitted-cross-domain-policies", "none"),
    (X_XSS_PROTECTION, HeaderValue::from_static("0")),
];

const fn header(name: &'static str, value: &'static str) -> (HeaderName, HeaderValue) {
    (
        HeaderName::from_static(name),
        HeaderValue::from_static(value),
    )
}

const SERVICE: &str = "openrunic-api";

/// That the process is there. Whether it can do anything is the other question.
async fn health(_: &mut Visitor) -> Result<Response, Problem> {
    let told = json!({ "status": "ok", "service": SERVICE });
    Ok(content(JSON, told.to_string()))
}

/// Whether the API can do its work. It is private, so that no route can take the database from here.
struct Readiness(Database);

async fn ready(_: &mut Visitor, Shared(readiness): Shared<Readiness>) -> Result<Response, Problem> {
    let (status, word) = match readiness.0.ping().await {
        Ok(()) => (StatusCode::OK, "ok"),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "degraded"),
    };
    let told = json!({ "status": word, "service": SERVICE, "checked": ["database"] });
    let mut response = content(JSON, told.to_string());
    *response.status_mut() = status;
    Ok(response)
}

/// The published document, written once.
struct Published(Bytes);

async fn description(
    _: &mut Visitor,
    Shared(document): Shared<Published>,
) -> Result<Response, Problem> {
    Ok(content(JSON, document.0.clone()))
}
