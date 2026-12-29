//! The keys an identity provider publishes, to check with which it signed a token.

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED, ECDSA_P384_SHA384_FIXED, ECDSA_P521_SHA512_FIXED,
    RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_2048_8192_SHA384, RSA_PKCS1_2048_8192_SHA512,
    RsaPublicKeyComponents, UnparsedPublicKey,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::redirect::Policy;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::Instant;

use crate::{Problem, settings::is_for_a_provider};

/// How long the keys count before they are fetched again. A provider changes them a few times a year,
/// and publishes a new one before it uses it.
const FRESH: Duration = Duration::from_secs(300);

/// How long to wait before asking again because of a key nobody published. Whoever makes up names of
/// keys would otherwise make this server ask with every request.
const AGAIN: Duration = Duration::from_secs(10);

/// How long the provider may take to answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// How a token can be signed.
///
/// Only with a key that the provider keeps to itself and whose other half is public. A token that is
/// not signed, or with a secret both sides know, is not one of these.
#[derive(Clone, Copy, Debug, Deserialize)]
pub(crate) enum Algorithm {
    RS256,
    RS384,
    RS512,
    ES256,
    ES384,
    ES512,
}

/// A key as it is published.
#[derive(Clone, Deserialize)]
#[serde(tag = "kty")]
enum Key {
    #[serde(rename = "RSA")]
    Rsa { n: String, e: String },
    #[serde(rename = "EC")]
    Point { crv: String, x: String, y: String },
}

impl Key {
    /// Whether this key made this signature. A key of another kind did not.
    fn signed(&self, algorithm: Algorithm, message: &[u8], signature: &[u8]) -> Option<()> {
        let bytes = |text: &String| URL_SAFE_NO_PAD.decode(text).ok();
        match self {
            Self::Rsa { n, e } => {
                let parameters = match algorithm {
                    Algorithm::RS256 => &RSA_PKCS1_2048_8192_SHA256,
                    Algorithm::RS384 => &RSA_PKCS1_2048_8192_SHA384,
                    Algorithm::RS512 => &RSA_PKCS1_2048_8192_SHA512,
                    _ => return None,
                };
                let (n, e) = (bytes(n)?, bytes(e)?);
                let key = RsaPublicKeyComponents { n: &n, e: &e };
                key.verify(parameters, message, signature).ok()
            }
            Self::Point { crv, x, y } => {
                let parameters = match (algorithm, crv.as_str()) {
                    (Algorithm::ES256, "P-256") => &ECDSA_P256_SHA256_FIXED,
                    (Algorithm::ES384, "P-384") => &ECDSA_P384_SHA384_FIXED,
                    (Algorithm::ES512, "P-521") => &ECDSA_P521_SHA512_FIXED,
                    _ => return None,
                };
                // A point that is written out in full begins with 4.
                let point = [vec![4], bytes(x)?, bytes(y)?].concat();
                let key = UnparsedPublicKey::new(parameters, point);
                key.verify(message, signature).ok()
            }
        }
    }
}

/// A key and what the provider calls it. One of a kind nobody here can use still counts as a key.
#[derive(Clone)]
struct Published {
    name: Option<String>,
    key: Option<Key>,
}

/// The keys of one provider, fetched when they are needed.
pub(crate) struct Keys {
    address: String,
    client: reqwest::Client,
    held: Mutex<Option<(Instant, Vec<Published>)>>,
    /// Whoever asks the provider holds this. In it is when that last came to nothing, and why.
    fetching: tokio::sync::Mutex<Option<(Instant, String)>>,
}

/// What is known about a key without asking anybody.
enum Known {
    This(Published),
    ThereIsNone,
    AskAgain,
}

impl Keys {
    /// The keys at an address.
    pub fn new(address: String) -> Result<Self, reqwest::Error> {
        // A provider can have moved its keys. The new address is held to the same rule as the one in the settings.
        let follows = Policy::custom(|moved| {
            if is_for_a_provider(moved.url().as_str()) {
                Policy::default().redirect(moved)
            } else {
                moved.error("it leads outside without https")
            }
        });
        let client = reqwest::Client::builder().redirect(follows);
        Ok(Self {
            address,
            client: client.timeout(PATIENCE).build()?,
            held: Mutex::default(),
            fetching: tokio::sync::Mutex::default(),
        })
    }

    /// Whether the key of this name made this signature.
    ///
    /// A provider that cannot be reached is an error here and not a bad token: the person did nothing
    /// wrong, and somebody has to look at it.
    pub async fn signed(
        &self,
        name: Option<&str>,
        algorithm: Algorithm,
        message: &[u8],
        signature: &[u8],
    ) -> Result<bool, Problem> {
        let key = match self.known(name) {
            Known::This(key) => Some(key),
            Known::ThereIsNone => None,
            Known::AskAgain => self.asked(name).await?,
        };
        let key = key.and_then(|published| published.key);
        Ok(key.is_some_and(|key| key.signed(algorithm, message, signature).is_some()))
    }

    fn known(&self, name: Option<&str>) -> Known {
        let held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        match &*held {
            Some((at, keys)) if at.elapsed() < FRESH => match pick(keys, name) {
                Some(key) => Known::This(key.clone()),
                // Several keys and no name do not become clearer by asking again.
                None if name.is_none() || at.elapsed() < AGAIN => Known::ThereIsNone,
                None => Known::AskAgain,
            },
            _ => Known::AskAgain,
        }
    }

    /// Asks the provider, or waits for somebody who is asking already and goes by what they find out.
    async fn asked(&self, name: Option<&str>) -> Result<Option<Published>, Problem> {
        let came = Instant::now();
        let mut failed = self.fetching.lock().await;
        match self.known(name) {
            Known::This(key) => return Ok(Some(key)),
            Known::ThereIsNone => return Ok(None),
            Known::AskAgain => {}
        }
        // Asking once more for each of those who waited would keep the last of them for a minute.
        if let Some((at, why)) = &*failed
            && *at >= came
        {
            return Err(Problem::internal(why.clone()));
        }
        // What is held stays when this fails: an error page is not an empty list of keys.
        let keys = self.fetch().await.map_err(|why| {
            *failed = Some((Instant::now(), why.clone()));
            Problem::internal(why)
        })?;
        let key = pick(&keys, name).cloned();
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), keys));
        Ok(key)
    }

    async fn fetch(&self) -> Result<Vec<Published>, String> {
        let address = &self.address;
        let failed = |what: String| format!("JWKS request to {address} {what}");
        let request = self
            .client
            .get(address)
            .header("accept", "application/json");
        let answer = request.send().await;
        let answer = answer.map_err(|error| failed(format!("failed: {}", reason(&error))))?;
        if !answer.status().is_success() {
            let status = answer.status().as_u16();
            return Err(failed(format!("returned HTTP {status}")));
        }
        let body = answer.bytes().await;
        let body = body.map_err(|error| failed(format!("failed: {}", reason(&error))))?;
        let body: Value = serde_json::from_slice(&body)
            .map_err(|_| failed("returned a body that is not JSON".to_owned()))?;
        let Some(Value::Array(keys)) = body.get("keys") else {
            return Err(failed(
                r#"returned a document with no "keys" array"#.to_owned(),
            ));
        };
        let named = |key: &Value| {
            key.get("kty")?.as_str().filter(|kind| !kind.is_empty())?;
            Some(Published {
                name: key.get("kid").and_then(Value::as_str).map(str::to_owned),
                key: Key::deserialize(key).ok(),
            })
        };
        Ok(keys.iter().filter_map(named).collect())
    }
}

/// The key of this name. Without a name it is the only one there is, and among several nobody guesses.
fn pick<'a>(keys: &'a [Published], name: Option<&str>) -> Option<&'a Published> {
    match (name, keys) {
        (Some(_), keys) => keys.iter().find(|key| key.name.as_deref() == name),
        (None, [only]) => Some(only),
        (None, _) => None,
    }
}

/// Why a request did not get through, down to what the network said.
fn reason(error: &reqwest::Error) -> String {
    let mut words = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(error) = source {
        words.push_str(&format!(": {error}"));
        source = error.source();
    }
    words
}
