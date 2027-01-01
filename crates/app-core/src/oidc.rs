//! Signing in with the sign-in server of the practice: OpenID Connect, the authorization code flow
//! with PKCE.
//!
//! What it ends with is the access token the API already checks on every request, against the
//! published keys of the same server.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use jiff::{SignedDuration, Timestamp};
use openrunic_schema::{Place, is_https_or_within};
use reqwest::Client;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::address::{address, query};
use crate::api::why;
use crate::session::Person;

/// How long somebody has for the pages of the sign-in server: enough to type a password.
pub(crate) const PATIENCE: SignedDuration = SignedDuration::from_mins(10);

/// How far the clock of the sign-in server may be from ours. The API allows the same.
const CLOCKS: SignedDuration = SignedDuration::from_secs(60);

/// What the settings say about the sign-in server.
#[derive(Clone)]
pub(crate) struct SignInServer {
    issuer: String,
    client: String,
    /// Our address the browser comes back to.
    back: String,
    scopes: String,
    /// The exchange is safe without one, because of PKCE. Some servers ask for it all the same.
    secret: Option<String>,
}

/// Why a sign-in came to nothing.
pub(crate) struct Failed {
    /// Whether the sign-in server did not answer. Whoever wanted to sign in can only wait then.
    pub no_answer: bool,
    /// What the log says.
    pub why: String,
}

/// It answered, and nobody got in.
impl<T: Into<String>> From<T> for Failed {
    fn from(why: T) -> Self {
        Self {
            no_answer: false,
            why: why.into(),
        }
    }
}

/// The two addresses this needs, as the sign-in server publishes them.
pub(crate) struct Endpoints {
    authorization: String,
    token: String,
}

/// A sign-in that has begun and is not over. The browser keeps it, sealed.
#[derive(Deserialize, Serialize)]
pub(crate) struct Flow {
    /// Sent at the very end, to the token endpoint only. Before that, only its hash travels, so
    /// whoever gets hold of the code cannot do anything with it.
    verifier: String,
    /// Comes back in the address, and proves that this browser began this sign-in.
    pub state: String,
    /// Comes back inside the id token, and proves that the token was made for this sign-in.
    nonce: String,
    /// Where to go afterwards.
    pub next: Option<String>,
    #[serde(with = "jiff::fmt::serde::timestamp::millisecond::required")]
    started: Timestamp,
}

impl SignInServer {
    /// `None` without an issuer, a client and an address to come back to. With one of them missing every
    /// sign-in would fail at the other end, where nobody can say why, so it is not offered and the
    /// log says what is missing. It is not offered either when the issuer is reached without https, unless it
    /// is on this computer.
    pub fn read(given: impl Fn(&str) -> Option<String>, remarks: &mut Vec<String>) -> Option<Self> {
        let names = ["OIDC_ISSUER", "OIDC_CLIENT_ID", "OIDC_REDIRECT_URI"];
        let [issuer, client, back] = names.map(&given);
        match (issuer, client, back) {
            (Some(issuer), Some(_), Some(_)) if !is_https_or_here(&issuer) => {
                remarks.push(
                    "OIDC_ISSUER is not an address that begins with https://, so signing in with the sign-in server \
                     is not offered"
                        .to_owned(),
                );
                None
            }
            (Some(issuer), Some(client), Some(back)) => Some(Self {
                issuer: without_slashes(&issuer).to_owned(),
                client,
                back,
                scopes: given("OIDC_SCOPES").unwrap_or_else(|| "openid profile email".to_owned()),
                secret: given("OIDC_CLIENT_SECRET"),
            }),
            (None, None, None) => None,
            _ => {
                let missing: Vec<_> = names
                    .into_iter()
                    .filter(|name| given(name).is_none())
                    .collect();
                remarks.push(format!(
                    "{} not set, so signing in with the sign-in server is not offered",
                    missing.join(" and ")
                ));
                None
            }
        }
    }

    /// Asks the sign-in server for its addresses.
    ///
    /// They are asked for at every sign-in, which is rare, because a copy would go on being used after
    /// the server has moved.
    pub async fn discover(&self, http: &Client) -> Result<Endpoints, Failed> {
        #[derive(Deserialize)]
        struct Published {
            issuer: String,
            authorization_endpoint: String,
            token_endpoint: String,
            code_challenge_methods_supported: Option<Vec<String>>,
        }
        let address = format!("{}/.well-known/openid-configuration", self.issuer);
        let request = http.get(address).header(ACCEPT, "application/json");
        let published: Published = read(request, "description").await?;
        if without_slashes(&published.issuer) != self.issuer {
            return Err("the description is one of another issuer".into());
        }
        let addresses = [&published.authorization_endpoint, &published.token_endpoint];
        if !addresses.iter().all(|address| is_https_or_here(address)) {
            return Err("its description has an address without https".into());
        }
        // The other method sends the verifier itself instead of its hash, which is what PKCE is there
        // to prevent. Falling back to it would look like protection and be none.
        if let Some(methods) = published.code_challenge_methods_supported
            && !methods.iter().any(|method| method == "S256")
        {
            return Err("it does not support the code challenge method S256".into());
        }
        Ok(Endpoints {
            authorization: published.authorization_endpoint,
            token: published.token_endpoint,
        })
    }

    /// Begins a sign-in: what the browser has to keep, and where it goes.
    pub fn begin(
        &self,
        endpoints: &Endpoints,
        next: Option<String>,
        now: Timestamp,
    ) -> Option<(Flow, String)> {
        #[derive(Serialize)]
        struct Query<'a> {
            response_type: &'a str,
            client_id: &'a str,
            redirect_uri: &'a str,
            scope: &'a str,
            state: &'a str,
            nonce: &'a str,
            code_challenge: String,
            code_challenge_method: &'a str,
        }
        let flow = Flow {
            verifier: random()?,
            state: random()?,
            nonce: random()?,
            next,
            started: now,
        };
        let there = address(
            &endpoints.authorization,
            &Query {
                response_type: "code",
                client_id: &self.client,
                redirect_uri: &self.back,
                scope: &self.scopes,
                state: &flow.state,
                nonce: &flow.nonce,
                code_challenge: BASE64_URL_SAFE_NO_PAD
                    .encode(digest(&SHA256, flow.verifier.as_bytes())),
                code_challenge_method: "S256",
            },
        );
        Some((flow, there))
    }

    /// Ends it: exchanges the code for a token, and finds out who came.
    pub async fn finish(
        &self,
        http: &Client,
        flow: &Flow,
        code: &str,
        now: Timestamp,
    ) -> Result<(String, Person), Failed> {
        #[derive(Serialize)]
        struct Exchange<'a> {
            grant_type: &'a str,
            code: &'a str,
            redirect_uri: &'a str,
            client_id: &'a str,
            code_verifier: &'a str,
            client_secret: Option<&'a str>,
        }
        #[derive(Deserialize)]
        struct Tokens {
            access_token: String,
            id_token: String,
        }
        let endpoints = self.discover(http).await?;
        let exchange = Exchange {
            grant_type: "authorization_code",
            code,
            redirect_uri: &self.back,
            client_id: &self.client,
            code_verifier: &flow.verifier,
            client_secret: self.secret.as_deref(),
        };
        let request = http
            .post(endpoints.token)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(query(&exchange));
        let tokens: Tokens = read(request, "answer to the code").await?;
        let claims = claims(&tokens.id_token).ok_or("the id token cannot be read")?;
        self.check(&claims, flow, now)?;
        let person = person(&claims).ok_or("the id token does not say who it is about")?;
        if tokens.access_token.is_empty() {
            return Err("there is no access token".into());
        }
        Ok((tokens.access_token, person))
    }

    /// Whether the id token was made by this server, for this application, for this sign-in, and is
    /// not over.
    ///
    /// Its signature is not checked, and need not be: it came from the token endpoint itself, over https
    /// or from this computer, in the answer to a request that carried the verifier, and never went through
    /// the browser. What is in it is a name for the corner of the page, and a number that tells whoever is
    /// signed in from the next person. What opens a chart is the access token, and the API checks that one,
    /// signature included.
    fn check(
        &self,
        claims: &Map<String, Value>,
        flow: &Flow,
        now: Timestamp,
    ) -> Result<(), String> {
        let is =
            |name: &str, expected: &str| claims.get(name).and_then(Value::as_str) == Some(expected);
        let issuer = claims
            .get("iss")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let for_us = match claims.get("aud") {
            Some(Value::Array(all)) => all.iter().any(|one| one.as_str() == Some(&self.client)),
            _ => is("aud", &self.client),
        };
        let ends = claims
            .get("exp")
            .and_then(Value::as_f64)
            .unwrap_or_default();
        let checks = [
            (without_slashes(issuer) == self.issuer, "another issuer"),
            (
                for_us && (!claims.contains_key("azp") || is("azp", &self.client)),
                "another application",
            ),
            (is("nonce", &flow.nonce), "another sign-in"),
            (
                ((now - CLOCKS).as_second() as f64) < ends,
                "a time that is over",
            ),
        ];
        match checks.into_iter().find(|(holds, _)| !holds) {
            Some((_, what)) => Err(format!("the id token is for {what}")),
            None => Ok(()),
        }
    }
}

impl Flow {
    pub fn is_over(&self, now: Timestamp) -> bool {
        now - self.started > PATIENCE
    }
}

/// Whether nobody on the way can read or change what is said to this address. The code, the secret of the application and
/// a token go there.
fn is_https_or_here(address: &str) -> bool {
    is_https_or_within(address, Place::ThisComputer)
}

fn without_slashes(issuer: &str) -> &str {
    issuer.trim_end_matches('/')
}

/// Sends a request to the sign-in server and reads the JSON of its answer. The reason why it failed
/// names what was asked for and never what was sent or came back: there are tokens in both.
async fn read<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
    what: &str,
) -> Result<T, Failed> {
    let silent = |error| Failed {
        no_answer: true,
        why: format!("it did not send its {what}: {}", why(&error)),
    };
    let answer = request.send().await.map_err(silent)?;
    let status = answer.status();
    if !status.is_success() {
        return Err(Failed {
            // That comes from a server that is down, or from whatever stands in front of it.
            no_answer: status.is_server_error(),
            why: format!(
                "it sent the status {} instead of its {what}",
                status.as_u16()
            ),
        });
    }
    let body = answer.bytes().await.map_err(silent)?;
    serde_json::from_slice(&body).map_err(|_| format!("its {what} cannot be read").into())
}

/// 32 random bytes, written so that they need no escaping in an address or a cookie.
pub(crate) fn random() -> Option<String> {
    let mut bytes = [0; 32];
    rand::fill(&mut bytes).ok()?;
    Some(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// What a token says about itself.
fn claims(token: &str) -> Option<Map<String, Value>> {
    let mut parts = token.split('.');
    let (_, claims, _) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let claims = BASE64_URL_SAFE_NO_PAD
        .decode(claims.trim_end_matches('='))
        .ok()?;
    serde_json::from_slice(&claims).ok()
}

/// Who the claims are about. Without `sub` they are about nobody: making one up would let two people
/// share a session.
fn person(claims: &Map<String, Value>) -> Option<Person> {
    let text = |name: &str| {
        let text = claims.get(name)?.as_str()?;
        (!text.is_empty()).then(|| text.to_owned())
    };
    let subject = text("sub")?;
    let display_name = ["name", "preferred_username", "email"]
        .into_iter()
        .find_map(text)
        .unwrap_or_else(|| subject.clone());
    Some(Person {
        subject,
        display_name,
    })
}
