//! The API that the assistant's tools ask: this one.

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use openrunic_agent_tools::{Answer, ApiClient, Credential, Error, Method, Principal, Request};
use openrunic_api_core::{
    axum::{
        self, Router,
        body::{Body, Bytes},
        http::{
            self, StatusCode,
            header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE},
        },
    },
    current_request,
};
use serde_json::Value;
use tokio::time::timeout;
use tower_service::Service;
use url::form_urlencoded::Serializer;

/// How long a tool waits. One that hangs is a turn that hangs.
const PATIENCE: Duration = Duration::from_secs(15);

/// What this server is called when it could not be asked.
const HERE: &str = "this server";

/// This server, for the assistant's tools.
///
/// What a tool asks goes in where a request from outside goes in, with the credential of the person who is
/// asking the assistant. Who that is, for which practice, what they may do, whom they look after and what is
/// written down is therefore decided by the one function that decides it for everybody, once more for every
/// request. Only the network is left out. There is no other way from a tool to a row, and there must not be
/// one: a second way would need the same checks a second time.
///
/// The routes of the assistant are among those of the server, so the server is ready after them. That is
/// why the requests are told [afterwards](Self::open) where to go.
#[derive(Default)]
pub struct ThisApi(OnceLock<Router>);

impl ThisApi {
    /// One that nobody can ask yet.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Lets the tools ask this server, once all its routes are there. A second call changes nothing.
    pub fn open(&self, server: Router) {
        self.0.get_or_init(|| server);
    }

    async fn ask(
        &self,
        asked: Request,
        principal: &Principal,
        credential: &Credential,
    ) -> Result<Value, Error> {
        let unasked = |cause: Box<dyn std::error::Error + Send + Sync>| {
            Error::Unreachable(HERE.to_owned(), cause)
        };
        let Some(server) = self.0.get() else {
            return Err(unasked("it has not started yet".into()));
        };
        let request =
            written(&asked, principal, credential).map_err(|cause| unasked(cause.into()))?;
        let answer = timeout(PATIENCE, served(server.clone(), request)).await;
        let (status, body) = answer
            .map_err(|late| unasked(late.into()))?
            .map_err(|cause| unasked(cause.into()))?;
        if !status.is_success() {
            return Err(Error::Refused {
                status: status.as_u16(),
                method: asked.method,
                path: asked.path,
            });
        }
        serde_json::from_slice(&body).map_err(Error::NotJson)
    }
}

impl ApiClient for ThisApi {
    fn call<'a>(
        &'a self,
        request: Request,
        principal: &'a Principal,
        credential: &'a Credential,
    ) -> Answer<'a> {
        Box::pin(self.ask(request, principal, credential))
    }
}

/// The request as a program would send it.
fn written(
    asked: &Request,
    principal: &Principal,
    credential: &Credential,
) -> Result<http::Request<Body>, http::Error> {
    let mut address = asked.path.clone();
    if !asked.query.is_empty() {
        address.push('?');
        address = Serializer::for_suffix(address, asked.path.len() + 1)
            .extend_pairs(&asked.query)
            .finish();
    }
    let mut request = http::Request::builder()
        .method(match asked.method {
            Method::Get => http::Method::GET,
            Method::Post => http::Method::POST,
            Method::Patch => http::Method::PATCH,
        })
        .uri(address)
        .header(AUTHORIZATION, credential.authorization())
        // This is compared with the practice the credential belongs to. When they differ, something was
        // mixed up here, and it ends as a refusal and not as somebody else's rows.
        .header("x-openrunic-tenant", principal.practice.to_string())
        .header(ACCEPT, "application/json");
    if let Some(number) = current_request() {
        // What is asked for a request that is being answered has its number, so that whoever finds a change in
        // the log or in the audit trail finds who confirmed it. A turn goes on after its answer has begun, and
        // what is asked in one has numbers of its own.
        request = request.header("x-request-id", number);
    }
    match &asked.body {
        Some(body) => request
            .header(CONTENT_TYPE, "application/json")
            .body(body.to_string().into()),
        None => request.body(Body::empty()),
    }
}

async fn served(
    mut server: Router,
    request: http::Request<Body>,
) -> Result<(StatusCode, Bytes), axum::Error> {
    let answer = match server.call(request).await {
        Ok(answer) => answer,
        Err(never) => match never {},
    };
    let status = answer.status();
    let body = axum::body::to_bytes(answer.into_body(), usize::MAX).await?;
    Ok((status, body))
}
