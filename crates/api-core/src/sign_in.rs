//! From the token in a request to the person who sent it.

use std::{collections::BTreeSet, sync::Arc};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use openrunic_database::{Database, demo::PRACTICE};
use openrunic_schema::Instant;
use serde::Deserialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    Problem,
    demo::DemoTokens,
    keys::{Algorithm, Keys},
    principal::{Actor, Principal},
    scope,
    settings::{Authority, Mode, Oidc, Settings},
};

/// Who says that a token is good.
pub enum SignIn {
    /// An identity provider that signs them.
    Issuer(Box<Issuer>),
    /// The demo tokens, for the people of the demo practice.
    Demo(Arc<DemoTokens>),
}

impl SignIn {
    /// What the settings ask for.
    ///
    /// # Errors
    ///
    /// When this computer has no certificates to check the provider with.
    pub fn new(settings: &Settings, database: &Database) -> Result<Self, reqwest::Error> {
        Ok(match &settings.authority {
            Authority::Issuer(oidc) => Self::Issuer(Box::new(Issuer::new(oidc.clone())?)),
            Authority::DemoTokens => {
                let portal = settings.mode == Mode::Development;
                let tokens = DemoTokens::new(database.clone(), PRACTICE, portal);
                Self::Demo(Arc::new(tokens))
            }
        })
    }

    /// Whose token this is, or nobody's. Why it is nobody's is not said, because only somebody who
    /// makes one up would want to know.
    ///
    /// # Errors
    ///
    /// When it cannot be found out: the provider or the database does not answer.
    pub async fn who(&self, token: &str, now: Instant) -> Result<Option<Principal>, Problem> {
        match self {
            Self::Issuer(issuer) => issuer.who(token, now).await,
            Self::Demo(tokens) => tokens.who(token).await,
        }
    }
}

/// An identity provider, and what its tokens have to say.
pub struct Issuer {
    oidc: Oidc,
    keys: Keys,
}

impl Issuer {
    /// The provider that is described there.
    ///
    /// # Errors
    ///
    /// When this computer has no certificates to check the provider with.
    pub fn new(oidc: Oidc) -> Result<Self, reqwest::Error> {
        let keys = Keys::new(oidc.keys.clone())?;
        Ok(Self { oidc, keys })
    }

    async fn who(&self, token: &str, now: Instant) -> Result<Option<Principal>, Problem> {
        let Some(token) = Token::read(token) else {
            return Ok(None);
        };
        let Token {
            name, algorithm, ..
        } = &token;
        let signed = self
            .keys
            .signed(name.as_deref(), *algorithm, token.message, &token.signature);
        if !signed.await? {
            return Ok(None);
        }
        // What the token says is read only now that somebody stands by it.
        let claims = object(token.claims).filter(|claims| self.accepts(claims, now));
        Ok(claims.as_ref().and_then(principal))
    }

    /// Whether these claims are from this provider, for this API, and for now.
    fn accepts(&self, claims: &Map<String, Value>, now: Instant) -> bool {
        let issuer = claims.get("iss").and_then(Value::as_str) == Some(&self.oidc.issuer);
        let audience = match claims.get("aud") {
            Some(Value::String(one)) => self.oidc.audience.contains(one),
            Some(Value::Array(several)) => several.iter().any(|one| {
                let known = |known: &String| one.as_str() == Some(known);
                self.oidc.audience.iter().any(known)
            }),
            _ => false,
        };
        // The claims count seconds, and may have a fraction.
        let now = now.as_millisecond() as f64 / 1000.0;
        let skew = f64::from(self.oidc.clock_skew);
        let has_begun = |name| match claims.get(name) {
            None => true,
            Some(from) => from.as_f64().is_some_and(|from| now >= from - skew),
        };
        let expires = claims.get("exp").and_then(Value::as_f64);
        issuer
            && audience
            && expires.is_some_and(|until| now <= until + skew)
            && has_begun("nbf")
            && has_begun("iat")
    }
}

/// A token taken apart: `header.claims.signature`.
struct Token<'a> {
    name: Option<String>,
    algorithm: Algorithm,
    claims: &'a str,
    message: &'a [u8],
    signature: Vec<u8>,
}

impl<'a> Token<'a> {
    fn read(token: &'a str) -> Option<Self> {
        let (message, signature) = token.rsplit_once('.')?;
        let (header, claims) = message.split_once('.')?;
        if claims.contains('.') {
            return None;
        }
        let header = object(header)?;
        // What stands there has to be understood by whoever takes the token (RFC 7515, 4.1.11), and
        // nothing is.
        if header.contains_key("crit") {
            return None;
        }
        Some(Self {
            // Which key it says it was signed with. Anything but a name is as good as none.
            name: header.get("kid").and_then(Value::as_str).map(str::to_owned),
            algorithm: Algorithm::deserialize(header.get("alg")?).ok()?,
            claims,
            message: message.as_bytes(),
            signature: URL_SAFE_NO_PAD.decode(signature).ok()?,
        })
    }
}

/// A part of a token that is a JSON object.
fn object(part: &str) -> Option<Map<String, Value>> {
    let json = URL_SAFE_NO_PAD.decode(part).ok()?;
    serde_json::from_slice(&json).ok()
}

/// Who the claims describe, or nobody when they leave out something that matters.
///
/// What is wrong with a token is wrong with the sign-in and not with the request, so a practice that is
/// not one is found out here and not in the database.
fn principal(claims: &Map<String, Value>) -> Option<Principal> {
    let text = |name| claims.get(name).and_then(Value::as_str);
    let text = |name| text(name).filter(|text| !text.is_empty());
    let actor = match claims.get("actor_type") {
        None => Actor::User,
        Some(Value::String(name)) if name == "user" => Actor::User,
        Some(Value::String(name)) if name == "patient" => Actor::Patient,
        Some(Value::String(name)) if name == "service" => Actor::Service,
        Some(_) => return None,
    };
    let mut known = BTreeSet::new();
    let scopes = ["scope", "scopes"].into_iter();
    let scopes = scopes.flat_map(|name| words(claims.get(name)));
    let scopes: Vec<_> = scopes.filter(|scope| known.insert(scope.clone())).collect();
    let roles = words(claims.get("roles"));

    // A scope about one patient needs that patient. Without one it could only mean everybody.
    let own_chart = if scope::confine(&scopes) {
        Some(Uuid::try_parse(text("patient")?).ok()?)
    } else {
        None
    };
    let facilities = words(claims.get("facilities")).into_iter();
    let principal = Principal {
        subject: text("sub")?.to_owned(),
        practice: Uuid::try_parse(text("tenant")?).ok()?,
        actor,
        name: text("name").map(str::to_owned),
        roles,
        // One that is not an identifier belongs to no row.
        facilities: facilities
            .filter_map(|site| Uuid::try_parse(&site).ok())
            .collect(),
        scopes,
        own_chart,
        purpose_of_use: text("purpose_of_use").unwrap_or("TREAT").to_owned(),
    };
    // Without a chart of their own nothing would keep a patient out of those of the others.
    let is_somebody = !principal.is_patient() || principal.own_chart.is_some();
    is_somebody.then_some(principal)
}

/// Several words, with spaces between them or as a list. What is not a word is left out: it can only
/// have allowed something.
fn words(claim: Option<&Value>) -> Vec<String> {
    match claim {
        Some(Value::String(text)) => text.split_whitespace().map(str::to_owned).collect(),
        Some(Value::Array(entries)) => {
            let words = entries.iter().filter_map(Value::as_str);
            words
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
                .collect()
        }
        _ => Vec::new(),
    }
}
