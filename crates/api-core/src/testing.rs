//! What the tests of a group of routes stand on: the routes on a copy of the demo practice, and people
//! who use them.

use std::{
    error::Error,
    fmt,
    future::pending,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::Request,
    http::{
        HeaderMap, HeaderValue, Method, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use openrunic_database::{
    Database, Filter, Order, Practice,
    tables::{Table, records::AuditEvent},
    testing,
};
use openrunic_schema::{Day, Instant, Issue, Reader, document, json};
use schemars::JsonSchema;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::{net::TcpListener, task::yield_now};
use tower_service::Service;
use url::form_urlencoded;
use uuid::Uuid;

use crate::{
    DemoTokens, Permission, Principal, ProblemDocument, Route, Server, SignIn, listen,
    openapi::closed, permission::ROLES, server::PRACTICE, with_query,
};

/// What went wrong with a test before it could test anything.
type Failed = Box<dyn Error + Send + Sync>;

/// Some routes on a copy of the demo practice, which belongs to one test alone.
pub struct Demo {
    /// Where the rows are.
    pub database: Database,
    /// Which practice it is. Its people and records have the names and numbers of the demo practice, and
    /// identifiers of their own.
    pub practice: Uuid,
    router: Router,
    tokens: Arc<DemoTokens>,
    people: Vec<Principal>,
    doors: Vec<Door>,
    log: Arc<Mutex<Vec<String>>>,
    is_quiet: Arc<AtomicBool>,
}

/// What a route says about who may use it and what it reads.
struct Door {
    method: Method,
    path: String,
    needs: Option<Vec<Permission>>,
    has_id: bool,
    has_query: bool,
    /// Whether there is something in the query that cannot be left out.
    needs_query: bool,
    has_body: bool,
}

impl Demo {
    /// These routes on a practice of their own.
    ///
    /// # Errors
    ///
    /// When there is no Postgres for tests, or the routes contradict what is published about them.
    pub async fn new(routes: Vec<Route>) -> Result<Self, Failed> {
        Self::with(routes, |server| server).await
    }

    /// The same for routes that need more than the database, such as a partner:
    /// `Demo::with(routes(), |server| server.with(pharmacy))`.
    ///
    /// # Errors
    ///
    /// Like [`new`](Self::new).
    pub async fn with(
        routes: Vec<Route>,
        equip: impl FnOnce(Server) -> Server,
    ) -> Result<Self, Failed> {
        let database = testing::database().await?;
        let practice = testing::demo(&database).await?;
        Self::of(database.clone(), database, practice, routes, equip).await
    }

    /// The same routes on the practice in the middle of the clinic day that is given: some wait, some sit in a
    /// room, and the inbox is full. The tests of the pages know it on 12 August 2026.
    ///
    /// What is written afterwards is from the day on which every test lives, all the same.
    ///
    /// # Errors
    ///
    /// Like [`new`](Self::new).
    pub async fn on(today: Day, routes: Vec<Route>) -> Result<Self, Failed> {
        let database = testing::database().await?;
        let practice = testing::demonstration(&database, today).await?;
        Self::of(database.clone(), database, practice, routes, |server| {
            server
        })
        .await
    }

    /// The same practice once more, with a server that finds the database at another address, such as one
    /// that a test can take away. What the test reads by itself comes from where it was.
    ///
    /// # Errors
    ///
    /// When this is no address of a database.
    pub async fn reaching(&self, address: &str, routes: Vec<Route>) -> Result<Self, Failed> {
        let (database, reached) = (self.database.clone(), Database::at(address)?);
        Self::of(database, reached, self.practice, routes, |server| server).await
    }

    async fn of(
        database: Database,
        reached: Database,
        practice: Uuid,
        routes: Vec<Route>,
        equip: impl FnOnce(Server) -> Server,
    ) -> Result<Self, Failed> {
        let tokens = Arc::new(DemoTokens::new(database.clone(), practice, true));
        let people = tokens.everybody().await?;
        let doors = routes.iter().map(|route| Door {
            method: route.method().clone(),
            path: route.path().to_owned(),
            needs: route.permissions().map(<[Permission]>::to_vec),
            has_id: route.handler.operation.has_id,
            has_query: route.handler.operation.query.is_some(),
            needs_query: route.handler.operation.query.as_ref().is_some_and(|query| {
                query["required"]
                    .as_array()
                    .is_some_and(|names| !names.is_empty())
            }),
            has_body: route.handler.operation.body.is_some(),
        });
        let doors = doors.collect();
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let lines = Arc::clone(&log);
        let is_quiet: Arc<AtomicBool> = Arc::default();
        let says_nothing = Arc::clone(&is_quiet);
        let write = move |line: &str| {
            // A test that fails shows it, so nobody has to ask the log why an answer was 500.
            if !says_nothing.load(Ordering::Relaxed) {
                eprintln!("{line}");
            }
            let mut lines = lines.lock().unwrap_or_else(PoisonError::into_inner);
            lines.push(line.to_owned());
        };
        let sign_in = SignIn::Demo(Arc::clone(&tokens));
        let server = Server::new(reached, sign_in, routes);
        let router = equip(server.logging_to(Arc::new(write))).router()?;
        Ok(Self {
            database,
            practice,
            router,
            tokens,
            people,
            doors,
            log,
            is_quiet,
        })
    }

    /// Only keeps the [log](Self::log) from here on, for a program that prints something else to be read.
    #[must_use]
    pub fn quietly(self) -> Self {
        self.is_quiet.store(true, Ordering::Relaxed);
        self
    }

    /// Who has this role in the demo practice. Where nobody has it, it is given to the clinician. The patient's
    /// is `patient-portal`.
    ///
    /// # Panics
    ///
    /// When there is no such role. Somebody with a misspelt one may do nothing, and a test that expects a refusal
    /// would be content with that.
    #[must_use]
    pub fn principal(&self, role: &str) -> Principal {
        assert!(ROLES.contains(&role), "there is no role {role}");
        let has_it = |person: &&Principal| person.roles.iter().any(|theirs| theirs == role);
        if let Some(person) = self.people.iter().find(has_it) {
            return person.clone();
        }
        Principal {
            roles: vec![role.to_owned()],
            ..self.principal("clinician")
        }
    }

    /// Somebody with this role, signed in and with every site of the practice.
    #[must_use]
    pub fn signed_in_as(&self, role: &str) -> Person<'_> {
        self.signed_in(self.principal(role))
    }

    /// This person, signed in: `demo.signed_in(Principal { facilities: vec![], ..demo.principal("biller") })`.
    #[must_use]
    pub fn signed_in(&self, principal: Principal) -> Person<'_> {
        let user = Uuid::try_parse(&principal.subject).unwrap_or_default();
        Person {
            demo: self,
            token: Some(self.token(principal)),
            user,
        }
    }

    /// What this person shows when they ask, for an app that asks in their name.
    #[must_use]
    pub fn token(&self, principal: Principal) -> String {
        let token = Uuid::new_v4().to_string();
        self.tokens.add(token.clone(), principal);
        token
    }

    /// The server itself, for something in this program that asks it without the network.
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// Serves the routes over the network, for the tests of an app that talks to them as a program does, and
    /// says at which address.
    ///
    /// Besides the tokens of the demo practice there is one for each role, `token-of-front-desk`, whether
    /// somebody there has it or not.
    ///
    /// # Errors
    ///
    /// When there is no port for it.
    pub async fn serve(&self) -> Result<String, Failed> {
        for role in ROLES {
            self.tokens
                .add(format!("token-of-{role}"), self.principal(role));
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = format!("http://{}", listener.local_addr()?);
        tokio::spawn(listen(self.router.clone(), listener, pending()));
        Ok(address)
    }

    /// Somebody who has not signed in.
    #[must_use]
    pub fn stranger(&self) -> Person<'_> {
        Person {
            demo: self,
            token: None,
            user: Uuid::nil(),
        }
    }

    /// The practice behind the back of the API, to see or to change what no route shows. Nothing that is
    /// changed stays without [`Practice::commit`].
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn open(&self) -> Result<Practice, Failed> {
        Ok(self.database.practice(self.practice).await?)
    }

    /// Adds a row behind the back of the API. The next one is younger, so that a list can be sorted by when its rows
    /// were made.
    ///
    /// # Errors
    ///
    /// When the database refuses it.
    pub async fn insert<T: Table>(&self, row: &impl Serialize) -> Result<T, Failed> {
        let practice = self.open().await?;
        let row = practice.insert(row).await?;
        practice.commit().await?;
        // A moment is a thousandth of a second, and a row is written faster than that.
        let made = Instant::now();
        while Instant::now() == made {
            yield_now().await;
        }
        Ok(row)
    }

    /// Every row that matches, in the order they were made.
    ///
    /// # Errors
    ///
    /// When the database refuses the question.
    pub async fn rows<T: Table>(&self, filter: &Filter) -> Result<Vec<T>, Failed> {
        Ok(self.open().await?.list(filter, &[], 0..u32::MAX).await?)
    }

    /// The identifier of the row with this value in this column:
    /// `demo.id_of::<Facility>("code", "SPR")`.
    ///
    /// # Errors
    ///
    /// When there is no such row.
    pub async fn id_of<T: Table>(&self, column: &'static str, value: &str) -> Result<Uuid, Failed> {
        let filter = Filter::default().is(column, value);
        let ids: Vec<Uuid> = self.open().await?.values::<T, _>("id", &filter).await?;
        let none = || format!("the practice has no {} with the {column} {value}", T::NAME);
        Ok(ids.first().copied().ok_or_else(none)?)
    }

    /// The audit trail, from the first entry to the last.
    ///
    /// # Errors
    ///
    /// When the database does not answer.
    pub async fn trail(&self) -> Result<Vec<AuditEvent>, Failed> {
        let practice = self.open().await?;
        let order = [Order::Rising("seq")];
        Ok(practice
            .list(&Filter::default(), &order, 0..u32::MAX)
            .await?)
    }

    /// Every line of the server's log.
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Tries every route in the ways that must not work: without a token, for another practice, with
    /// each role that lacks the permission, with an identifier, a query or a body that is not what the
    /// route reads, and with an identifier that is nobody's.
    ///
    /// Every group has one test that does nothing but this. A route with a query that cannot be left out is
    /// not asked for an identifier that is nobody's, because only its own tests know what else to ask.
    ///
    /// # Errors
    ///
    /// The first of them that did work.
    pub async fn check_gates(&self) -> Result<(), Failed> {
        let roles: Vec<_> = ROLES.map(str::to_owned).into();
        let everything = Principal {
            roles,
            ..self.principal("clinician")
        };
        let known = self.signed_in(everything);
        for door in &self.doors {
            let Some(needs) = &door.needs else {
                continue;
            };
            let path = door.path.replace("{id}", &Uuid::now_v7().to_string());
            let ask = |path: &str, body: &str| door.ask(path, body);

            let nobody = self.stranger().send(ask(&path, "{}")?).await;
            nobody.is("without a token", 401, door)?;

            let mut elsewhere = ask(&path, "{}")?;
            let practice = HeaderValue::try_from(Uuid::now_v7().to_string())?;
            elsewhere.headers_mut().insert(PRACTICE, practice);
            let elsewhere = known.send(elsewhere).await;
            elsewhere.is("for another practice", 403, door)?;

            for role in ROLES {
                let person = self.principal(role);
                let theirs = person.permissions();
                if needs.iter().all(|permission| theirs.contains(permission)) {
                    continue;
                }
                let refused = self.signed_in(person).send(ask(&path, "{}")?).await;
                refused.is(&format!("as {role}"), 403, door)?;
                let entry = self.last_entry().await?;
                let is_noted = |entry: &AuditEvent| {
                    entry.action == "authorisation.denied"
                        && entry.target_id.as_deref() == Some(path.as_str())
                };
                if !entry.as_ref().is_some_and(is_noted) {
                    let door = door.to_string();
                    return Err(format!("{door} refuses {role} and does not write it down").into());
                }
            }

            if door.has_id {
                let path = door.path.replace("{id}", "not-an-identifier");
                let answer = known.send(ask(&path, "{}")?).await;
                answer.is("with an identifier that is none", 400, door)?;
            }
            if door.has_query {
                let path = format!("{path}?thereIsNoSuchParameter=1");
                let answer = known.send(ask(&path, "{}")?).await;
                answer.is("with an unknown parameter", 400, door)?;
            }
            if door.has_body {
                let answer = known.send(ask(&path, "{")?).await;
                answer.is("with a body that is no JSON", 400, door)?;
                let answer = known.send(ask(&path, r#"{"thereIsNoSuchField":1}"#)?).await;
                answer.is("with an unknown field", 422, door)?;
            }
            if door.has_id && door.method == Method::GET && !door.needs_query {
                let answer = known.get(&path).await;
                answer.is("with an identifier that is nobody's", 404, door)?;
            }
        }
        Ok(())
    }

    async fn last_entry(&self) -> Result<Option<AuditEvent>, Failed> {
        let practice = self.open().await?;
        let order = [Order::Falling("seq")];
        Ok(practice.list(&Filter::default(), &order, 0..1).await?.pop())
    }
}

impl Door {
    fn ask(&self, path: &str, body: &str) -> Result<Request, Failed> {
        let mut request = Request::builder().method(&self.method).uri(path);
        if self.has_body {
            request = request.header(CONTENT_TYPE, "application/json");
        }
        let body = if self.has_body {
            body.to_owned()
        } else {
            String::new()
        };
        Ok(request.body(Body::from(body))?)
    }
}

impl fmt::Display for Door {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.method, self.path)
    }
}

/// Somebody who uses the routes.
pub struct Person<'a> {
    demo: &'a Demo,
    token: Option<String>,
    /// Who they are: the id of a `User`, or of a `Patient` in the portal.
    pub user: Uuid,
}

impl Person<'_> {
    /// Asks for what is there.
    pub async fn get(&self, path: &str) -> Answered {
        self.ask(Method::GET, path, Body::empty()).await
    }

    /// Adds or starts something. The body is written the way the apps write one.
    pub async fn post(&self, path: &str, body: &impl Serialize) -> Answered {
        match serde_json::to_vec(body) {
            Ok(body) => self.ask(Method::POST, path, body.into()).await,
            Err(error) => Answered::never(&error),
        }
    }

    /// Changes something.
    pub async fn patch(&self, path: &str, body: &impl Serialize) -> Answered {
        match serde_json::to_vec(body) {
            Ok(body) => self.ask(Method::PATCH, path, body.into()).await,
            Err(error) => Answered::never(&error),
        }
    }

    async fn ask(&self, method: Method, path: &str, body: Body) -> Answered {
        match Request::builder().method(method).uri(path).body(body) {
            Ok(request) => self.send(request).await,
            Err(error) => Answered::never(&error),
        }
    }

    /// Any other request. The token is added to it.
    pub async fn send(&self, mut request: Request) -> Answered {
        if let Some(token) = &self.token {
            let bearer = HeaderValue::try_from(format!("Bearer {token}"));
            match bearer {
                Ok(bearer) => request.headers_mut().insert(AUTHORIZATION, bearer),
                Err(error) => return Answered::never(&error),
            };
        }
        let answer = self.demo.router.clone().call(request).await;
        let (parts, body) = match answer {
            Ok(answer) => answer.into_parts(),
            Err(never) => match never {},
        };
        match axum::body::to_bytes(body, usize::MAX).await {
            Ok(body) => Answered {
                status: parts.status.as_u16(),
                headers: parts.headers,
                body,
            },
            Err(error) => Answered::never(&error),
        }
    }
}

/// What the server answered. A request that did not get an answer has the status 0, and the body says
/// why.
#[derive(Clone, Debug)]
pub struct Answered {
    /// The status.
    pub status: u16,
    /// The headers.
    pub headers: HeaderMap,
    /// The body. A stream is read to its end.
    pub body: Bytes,
}

impl Answered {
    fn never(error: &dyn Error) -> Self {
        Self {
            status: 0,
            headers: HeaderMap::new(),
            body: error.to_string().into(),
        }
    }

    /// The body as this type. The type has to hold all of it: written again, it is what was sent.
    ///
    /// # Errors
    ///
    /// When the type cannot read the body, or loses something.
    pub fn json<T: DeserializeOwned + Serialize>(&self) -> Result<T, Failed> {
        let sent: Value = serde_json::from_slice(&self.body).map_err(|_| self.to_string())?;
        let read: T =
            serde_json::from_value(sent.clone()).map_err(|error| format!("{error}, in: {self}"))?;
        let again = written(&read)?;
        if again != sent {
            return Err(format!("{sent} was sent, and what was read of it is {again}").into());
        }
        Ok(read)
    }

    /// The body as a problem.
    ///
    /// # Errors
    ///
    /// When it is none.
    pub fn problem(&self) -> Result<ProblemDocument, Failed> {
        self.json()
    }

    /// The body as text.
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// A header as text, empty when it is not there.
    #[must_use]
    pub fn header(&self, name: &str) -> &str {
        let header = self.headers.get(name);
        header
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    fn is(&self, how: &str, expected: u16, door: &Door) -> Result<(), Failed> {
        let is_noted = expected != StatusCode::UNAUTHORIZED.as_u16()
            || self.headers.contains_key("www-authenticate");
        if self.status == expected && is_noted {
            return Ok(());
        }
        Err(format!("{door} {how} answers {self}, and has to answer {expected}").into())
    }
}

impl fmt::Display for Answered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.status, self.text())
    }
}

fn written(value: &impl Serialize) -> Result<Value, Failed> {
    Ok(serde_json::from_slice(&json::write(value)?)?)
}

/// A body as the server reads it, written as an app writes it, and read again: what comes out of it is
/// the same.
///
/// Every group has one test that does this with every type of a body it has.
///
/// # Errors
///
/// When the server refuses what the app writes, or a field is lost on the way.
pub fn there_and_back<T>(body: &Value) -> Result<T, Failed>
where
    T: DeserializeOwned + Serialize + JsonSchema,
{
    let reader = Reader::<T>::of(&closed(document::<T>()));
    let read = |body: Value| reader.read(body).map_err(|issues| complaints(&issues));
    let sent = written(&read(body.clone())?)?;
    let again = read(sent.clone())?;
    same(body, &sent, &written(&again)?)?;
    Ok(again)
}

/// The same for a query string: `query_there_and_back::<PatientQuery>("family=Lee&page=2")`.
///
/// # Errors
///
/// When the server refuses what the app writes, or a parameter is lost on the way.
pub fn query_there_and_back<T>(query: &str) -> Result<T, Failed>
where
    T: DeserializeOwned + Serialize + JsonSchema,
{
    let reader = Reader::<T>::of(&closed(document::<T>()));
    let read = |query: &str| {
        let fields = form_urlencoded::parse(query.as_bytes()).into_owned();
        reader
            .read(reader.from_text(fields))
            .map_err(|issues| complaints(&issues))
    };
    let once = with_query("", &read(query)?)?;
    let once = once.trim_start_matches('?');
    let again = read(once)?;
    let fields = |query: &str| -> Value {
        let fields = form_urlencoded::parse(query.as_bytes()).into_owned();
        fields
            .map(|(name, value)| (name, Value::from(value)))
            .collect()
    };
    let twice = with_query("", &again)?;
    same(
        &fields(query),
        &fields(once),
        &fields(twice.trim_start_matches('?')),
    )?;
    Ok(again)
}

fn complaints(issues: &[Issue]) -> String {
    let said = issues
        .iter()
        .map(|issue| format!("{}: {}", issue.path, issue.message));
    said.collect::<Vec<_>>().join("; ")
}

/// Whether nothing is missing from what was sent, and what was sent is what was read.
fn same(given: &Value, sent: &Value, again: &Value) -> Result<(), Failed> {
    let names = given
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| name);
    let lost: Vec<_> = names
        .filter(|name| sent.get(name.as_str()).is_none())
        .collect();
    if !lost.is_empty() {
        return Err(format!("these are lost: {lost:?}").into());
    }
    if sent != again {
        return Err(format!("{sent} was sent, and what was read of it is {again}").into());
    }
    Ok(())
}
