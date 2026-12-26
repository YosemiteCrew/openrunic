//! The only way a tool reaches anything.
//!
//! A tool asks the API that the screens ask, as the person who is asking the assistant and with
//! that person's own credential. Whose rows they may see, what the patient agreed to, what their
//! role allows and what the audit trail records are therefore decided where they are decided for
//! everybody, and the assistant has no way around any of it.

use std::{error, fmt, future::Future, pin::Pin, time::Duration};

use reqwest::{
    Client, Url,
    header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE},
    redirect::Policy,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Credential, Error, Principal};

/// How long one request may take. A tool that hangs is a turn that hangs.
const TIMEOUT: Duration = Duration::from_secs(15);

/// How the API is asked. Nothing here deletes, because no tool ever may.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    /// To read.
    Get,
    /// To add.
    Post,
    /// To change.
    Patch,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
        })
    }
}

/// One thing asked of the API.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// Whether it reads, adds or changes.
    pub method: Method,
    /// The path under the API's address, such as `/bff/v0/patients`.
    pub path: String,
    /// What follows the question mark, as names and values that are not encoded yet.
    pub query: Vec<(&'static str, String)>,
    /// What is sent along.
    pub body: Option<Value>,
}

impl Request {
    /// Asks to read.
    #[must_use]
    pub fn get(path: impl Into<String>, query: Vec<(&'static str, String)>) -> Self {
        Self {
            method: Method::Get,
            path: path.into(),
            query,
            body: None,
        }
    }
}

/// What the API answers, which may take a network to find out.
pub type Answer<'a> = Pin<Box<dyn Future<Output = Result<Value, Error>> + Send + 'a>>;

/// Something that answers as the API does.
pub trait ApiClient: Send + Sync {
    /// Asks as this person, with their own credential.
    ///
    /// Only the body of a success is an answer. A refusal or a failure of the API is an error.
    /// Dropping the answer before it is there gives the request up.
    fn call<'a>(
        &'a self,
        request: Request,
        principal: &'a Principal,
        credential: &'a Credential,
    ) -> Answer<'a>;
}

/// The API, over HTTP.
pub struct HttpApi {
    address: String,
    client: Client,
}

impl HttpApi {
    /// An API at an address such as `http://127.0.0.1:4000`.
    ///
    /// # Errors
    ///
    /// When the address asks for encryption and this machine has no certificates to check it with.
    pub fn new(address: &str) -> Result<Self, Error> {
        let address = address.trim_end_matches('/').to_owned();
        // The person's credential and what is asked for them go to the address the operator wrote
        // down and nowhere else: not through a proxy the environment names, and not on to wherever an
        // answer points.
        let client = Client::builder().timeout(TIMEOUT).no_proxy();
        let mut client = client.redirect(Policy::none());
        if !address.to_ascii_lowercase().starts_with("https:") {
            // Reading the system's certificates fails where there are none, and an API on the same
            // machine or the same private network does not need any.
            client = client.tls_certs_only([]);
        }
        match client.build() {
            Ok(client) => Ok(Self { address, client }),
            Err(cause) => Err(Error::Unreachable(address, cause.into())),
        }
    }

    async fn ask(
        &self,
        request: Request,
        principal: &Principal,
        credential: &Credential,
    ) -> Result<Value, Error> {
        let mut url = Url::parse(&format!("{}{}", self.address, request.path))
            .map_err(|cause| self.unreachable(cause))?;
        if !request.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&request.query);
        }
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Patch => reqwest::Method::PATCH,
        };
        let mut asked = self
            .client
            .request(method, url)
            .header(AUTHORIZATION, credential.authorization())
            // The API compares this with the practice the credential belongs to and refuses when
            // they differ, so a mix-up here is a refusal there and never somebody else's rows.
            .header("x-openrunic-tenant", principal.practice.to_string())
            .header(ACCEPT, "application/json");
        if let Some(body) = &request.body {
            asked = asked
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_string());
        }

        // The address in the client's own message can hold what was searched for.
        let failed = |cause: reqwest::Error| self.unreachable(cause.without_url());
        let answer = asked.send().await.map_err(failed)?;
        let status = answer.status();
        if !status.is_success() {
            return Err(Error::Refused {
                status: status.as_u16(),
                method: request.method,
                path: request.path,
            });
        }
        let body = answer.bytes().await.map_err(failed)?;
        serde_json::from_slice(&body).map_err(Error::NotJson)
    }

    fn unreachable(&self, cause: impl error::Error + Send + Sync + 'static) -> Error {
        Error::Unreachable(self.address.clone(), Box::new(cause))
    }
}

impl ApiClient for HttpApi {
    fn call<'a>(
        &'a self,
        request: Request,
        principal: &'a Principal,
        credential: &'a Credential,
    ) -> Answer<'a> {
        Box::pin(self.ask(request, principal, credential))
    }
}
