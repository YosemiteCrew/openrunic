//! A server that answers what a test says.

use std::panic::Location;
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::response::Response;
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;
use tokio::net::TcpListener;

use super::fail;

/// Stands in for the API, or for a sign-in server, where a test needs what the real one does not do when one
/// asks it to: refuse, break, or say nothing.
///
/// It is a server of its own on this computer and is asked over the network, so what a page sends is
/// really sent. Whatever a test has not told it is answered with a 500 that says so.
#[derive(Clone)]
pub struct StandIn {
    address: String,
    said: Arc<Mutex<Said>>,
}

#[derive(Default)]
struct Said {
    answers: Vec<Told>,
    asked: Vec<Asked>,
    /// The server that answers everything else, and what asks it. With a client for each question every one of them
    /// would open a connection, and a computer that runs many tests has no ports left at some point.
    behind: Option<(Client, String)>,
}

#[derive(Clone)]
struct Told {
    method: String,
    address: String,
    /// `None` for no answer at all.
    answer: Option<(u16, &'static str, Vec<u8>)>,
    /// Whether the server behind is asked all the same.
    is_done: bool,
    /// Whether it counts for one question only.
    once: bool,
}

/// What a stand-in was asked.
#[derive(Clone, Debug)]
pub struct Asked {
    /// `GET`, `POST` and so on.
    pub method: String,
    /// The path, with the query if there was one.
    pub address: String,
    /// The token that came with it.
    pub token: Option<String>,
    /// What was sent, as text.
    pub body: String,
}

impl Asked {
    /// What was sent, read as JSON. `null` when it is none.
    #[must_use]
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_default()
    }
}

impl StandIn {
    /// Starts one that answers nothing yet.
    #[track_caller]
    pub fn start() -> impl Future<Output = Self> {
        Self::begin(Location::caller(), None)
    }

    /// Starts one in front of another server, which answers everything that a test says nothing about: the
    /// real API, of which one route does not work today.
    #[track_caller]
    pub fn before(address: &str) -> impl Future<Output = Self> {
        Self::begin(Location::caller(), Some(address.to_owned()))
    }

    async fn begin(at: &'static Location<'static>, behind: Option<String>) -> Self {
        let listener = match TcpListener::bind(("127.0.0.1", 0)).await {
            Ok(listener) => listener,
            Err(error) => fail(at, format!("no server could be started: {error}")),
        };
        let port = listener
            .local_addr()
            .map(|address| address.port())
            .unwrap_or_default();
        let said = Said {
            behind: behind.map(|address| (Client::new(), address)),
            ..Said::default()
        };
        let stand_in = Self {
            address: format!("http://127.0.0.1:{port}"),
            said: Arc::new(Mutex::new(said)),
        };
        let router = Router::new().fallback(answer).with_state(stand_in.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        stand_in
    }

    /// Where it is: what `OPENRUNIC_API_INTERNAL_URL` is set to.
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }

    /// Answers with this, from now on. `address` is a path, or one with its query when that counts.
    pub fn answers(&self, method: &str, address: &str, answer: &impl Serialize) {
        self.says(method, address, 200, answer);
    }

    /// Answers with this the next time, and after that with what was said before: somebody else changes a record
    /// between two looks at it.
    pub fn answers_once(&self, method: &str, address: &str, answer: &impl Serialize) {
        self.says_once(method, address, 200, answer);
    }

    /// Answers with this status and this the next time, and after that with what was said before.
    pub fn says_once(&self, method: &str, address: &str, status: u16, answer: &impl Serialize) {
        self.says(method, address, status, answer);
        if let Some(told) = self.said().answers.last_mut() {
            told.once = true;
        }
    }

    /// Answers with this status and this.
    pub fn says(&self, method: &str, address: &str, status: u16, answer: &impl Serialize) {
        let answer = serde_json::to_vec(answer).unwrap_or_default();
        self.tell(method, address, Some((status, "application/json", answer)));
    }

    /// Answers with a text that is no JSON.
    pub fn says_text(&self, method: &str, address: &str, status: u16, text: &str) {
        self.tell(method, address, Some((status, "text/plain", text.into())));
    }

    /// Ends the connection without an answer.
    pub fn is_silent(&self, method: &str, address: &str) {
        self.tell(method, address, None);
    }

    /// Ends the connection without an answer the next time, after the server behind has done what it was asked for.
    pub fn loses_the_answer(&self, method: &str, address: &str) {
        self.tell(method, address, None);
        if let Some(told) = self.said().answers.last_mut() {
            (told.is_done, told.once) = (true, true);
        }
    }

    fn tell(&self, method: &str, address: &str, answer: Option<(u16, &'static str, Vec<u8>)>) {
        self.said().answers.push(Told {
            method: method.to_owned(),
            address: address.to_owned(),
            answer,
            is_done: false,
            once: false,
        });
    }

    /// Everything it was asked, in order.
    #[must_use]
    pub fn asked(&self) -> Vec<Asked> {
        self.said().asked.clone()
    }

    /// What it was sent the last time somebody asked for this path.
    #[must_use]
    #[track_caller]
    pub fn took(&self, method: &str, path: &str) -> Asked {
        let asked = self.asked();
        let is_it = |asked: &&Asked| {
            asked.method == method && asked.address.split('?').next() == Some(path)
        };
        match asked.iter().rfind(is_it) {
            Some(found) => found.clone(),
            None => {
                let asked: Vec<_> = asked
                    .iter()
                    .map(|asked| format!("{} {}", asked.method, asked.address))
                    .collect();
                let asked = if asked.is_empty() {
                    "nothing".into()
                } else {
                    asked.join(", ")
                };
                fail(
                    Location::caller(),
                    format!("nobody asked {method} {path}, only {asked}"),
                )
            }
        }
    }

    fn said(&self) -> std::sync::MutexGuard<'_, Said> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

async fn answer(State(stand_in): State<StandIn>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .unwrap_or_default();
    let address = parts
        .uri
        .path_and_query()
        .map_or("/", |address| address.as_str())
        .to_owned();
    let method = parts.method.to_string();
    let token = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    let token = token
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_owned);
    let (told, behind) = {
        let mut said = stand_in.said();
        said.asked.push(Asked {
            method: method.clone(),
            address: address.clone(),
            token: token.clone(),
            body: String::from_utf8_lossy(&body).into_owned(),
        });
        let path = address.split('?').next().unwrap_or_default();
        // What was said last counts, so a test can change its mind.
        let is_it = |told: &&Told| {
            told.method == method && (told.address == address || told.address == path)
        };
        let found = said.answers.iter().rposition(|told| is_it(&told));
        let told = found.and_then(|at| said.answers.get(at).cloned());
        if let Some(at) = found.filter(|_| told.as_ref().is_some_and(|told| told.once)) {
            said.answers.remove(at);
        }
        (told, said.behind.clone())
    };
    let is_lost = match told {
        Some(Told {
            answer: Some((status, content_type, body)),
            ..
        }) => return made(status, content_type, body.into()),
        Some(told) if !told.is_done => silence(),
        told => told.is_some(),
    };
    match behind {
        Some((client, behind)) => {
            let content_type = parts.headers.get(CONTENT_TYPE).cloned();
            let mut request = client.request(parts.method, format!("{behind}{address}"));
            if let Some(token) = token {
                request = request.bearer_auth(token);
            }
            if let Some(content_type) = content_type {
                request = request.header(CONTENT_TYPE, content_type).body(body);
            }
            match request.send().await {
                Ok(answer) if !is_lost => {
                    let status = answer.status().as_u16();
                    made(
                        status,
                        "application/json",
                        answer.bytes().await.unwrap_or_default(),
                    )
                }
                _ => silence(),
            }
        }
        None => {
            let detail = format!("The test does not say what the answer to {method} {address} is.");
            let problem = serde_json::json!({ "detail": detail });
            made(500, "application/problem+json", problem.to_string().into())
        }
    }
}

fn made(status: u16, content_type: &'static str, body: Bytes) -> Response {
    let mut answer = Response::new(Body::from(body));
    *answer.status_mut() =
        StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let content_type = axum::http::HeaderValue::from_static(content_type);
    answer.headers_mut().insert(CONTENT_TYPE, content_type);
    answer
}

/// Ends the connection. The task that serves it stops here, without the message of a panic.
fn silence() -> ! {
    std::panic::resume_unwind(Box::new(()))
}
