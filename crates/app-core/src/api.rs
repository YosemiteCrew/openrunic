//! Calling the API.

use std::error::Error;
use std::iter::successors;
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, Response, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::failure::{Failure, FailureKind};
use crate::log::Log;
use crate::stream::Events;

/// How long to wait for one answer of the API.
///
/// It ends everything by itself, after half a minute or after the time that a route has asked for, and the longest is
/// twelve minutes. Whoever gave up before that would say that nobody knows whether something was saved, and it would be
/// there a moment later.
const PATIENCE: Duration = Duration::from_secs(13 * 60);

/// How long until another computer takes a connection, and until a server that is not the API has answered.
const SOON: Duration = Duration::from_secs(10);

/// The way to the API. It is not public, because it would let a page ask without a session: `Visit`
/// is the way in.
#[derive(Clone)]
pub(crate) struct Api {
    client: Client,
    address: String,
    log: Log,
}

/// An HTTP client for talking to one server that was named in the settings.
///
/// It follows no redirects. What it sends is a token or a secret, and a redirect would carry it to
/// wherever the answer points.
pub(crate) fn client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .redirect(Policy::none())
        .connect_timeout(SOON)
        .timeout(SOON)
        .user_agent("openrunic")
        .build()
}

/// What went wrong on the way to another server, down to its cause: "Connection refused (os error 61)".
///
/// The error itself names the address, and what somebody searched for stands in that.
pub(crate) fn why(error: &reqwest::Error) -> String {
    let causes = successors(error.source(), |&cause| cause.source());
    causes.last().map(ToString::to_string).unwrap_or_default()
}

impl Api {
    pub fn new(client: Client, address: String, log: Log) -> Self {
        Self {
            client,
            address,
            log,
        }
    }

    /// Asks for something and reads the answer as what it should be.
    pub async fn ask<T: DeserializeOwned>(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Option<&(impl Serialize + Sync)>,
    ) -> Result<T, Failure> {
        let answer = self.send(token, method, path, body).await?;
        let body = answer.bytes().await;
        let body = body.map_err(|error| self.silent(path, &error))?;
        // An answer without content has nothing to say, which is what `()` reads.
        let body: &[u8] = if body.is_empty() { b"null" } else { &body };
        serde_json::from_slice(body).map_err(|error| {
            // Where it stopped, never what was there: that is somebody's record.
            self.log.write(&format!(
                "the answer of the API to {} could not be read, line {} column {}",
                without_query(path),
                error.line(),
                error.column()
            ));
            Failure::new(FailureKind::Unreadable)
        })
    }

    /// Asks for something that the API answers bit by bit.
    pub async fn stream(
        &self,
        token: &str,
        path: &str,
        body: &(impl Serialize + Sync),
    ) -> Result<Events, Failure> {
        let answer = self.send(token, Method::POST, path, Some(body)).await?;
        Ok(Events::new(answer, self.clone(), path))
    }

    /// Asks for something. The answer has begun by then, and is not a refusal.
    async fn send(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Option<&(impl Serialize + Sync)>,
    ) -> Result<Response, Failure> {
        let plain = without_query(path);
        // Two dots in something that was typed would lead to another route, and a number sign would end the path. There
        // is nothing to change about a path the way we write it, so one that would be changed on its way is not ours.
        let is_ours = |address: &Url| address.path().ends_with(plain);
        let address = Url::parse(&format!("{}{path}", self.address));
        let Some(address) = address.ok().filter(is_ours) else {
            self.log.write(&format!(
                "a page asked the API for {plain}, which is no path"
            ));
            return Err(Failure::new(FailureKind::NotFound));
        };
        let mut request = self
            .client
            .request(method, address)
            .timeout(PATIENCE)
            .bearer_auth(token)
            .header(
                ACCEPT,
                "application/json, application/problem+json, text/event-stream",
            );
        if let Some(body) = body {
            let body = serde_json::to_vec(body).map_err(|_| Failure::new(FailureKind::Refused))?;
            // `&()` has nothing to say, and that is what the API gets. It takes `null` for a mistake.
            let body = if body == b"null" { Vec::new() } else { body };
            request = request.header(CONTENT_TYPE, "application/json").body(body);
        }
        let answer = request.send().await;
        let answer = answer.map_err(|error| self.silent(path, &error))?;
        let status = answer.status();
        if status.is_success() {
            return Ok(answer);
        }
        let body = answer.bytes().await;
        let body = body.map_err(|error| self.silent(path, &error))?;
        Err(Failure::answered(status, &body))
    }

    /// Whether the API and what it needs are there: the status of its own answer to that question.
    pub async fn is_ready(&self) -> Result<reqwest::StatusCode, Failure> {
        let path = "/readyz";
        let request = self.client.get(format!("{}{path}", self.address));
        // Less than the patience of whoever asks this server, so that they get the answer.
        let answer = request.timeout(Duration::from_secs(4)).send().await;
        let answer = answer.map_err(|error| self.silent(path, &error))?;
        Ok(answer.status())
    }

    /// Nobody answers, or not to the end.
    pub fn silent(&self, path: &str, error: &reqwest::Error) -> Failure {
        let (path, why) = (without_query(path), why(error));
        self.log
            .write(&format!("the API did not answer {path}: {why}"));
        Failure::new(FailureKind::Unreachable)
    }
}

/// What somebody searched for is a name or a birth date, and has no business in a log.
fn without_query(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}
