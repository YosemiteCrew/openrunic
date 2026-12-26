//! What a partner sends without being asked, and how to know that it did.

use std::collections::BTreeMap;

use hmac::{Hmac, KeyInit, Mac};
use openrunic_schema::{Instant, read};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;

use crate::{Failure, MisconfiguredReason, UnauthorizedReason, issue_paths};

/// The header that carries the signature of a callback.
pub const SIGNATURE_HEADER: &str = "x-openrunic-signature";

/// A callback as it arrived.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CallbackRequest {
    /// The headers, by their names in lower case.
    pub headers: BTreeMap<String, String>,
    /// The body, byte for byte. That is what is signed, and whoever has read it as JSON and written
    /// it again no longer has it.
    pub body: Vec<u8>,
    /// When it arrived, for a partner whose signature covers the time.
    pub received_at: Instant,
}

/// A callback that comes from the partner. Nothing may act on one that has not become this.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VerifiedCallback {
    /// The same however often the partner sends the event, so this is what a repeat is known by.
    #[schemars(length(min = 1, max = 128))]
    pub event_id: String,
    /// What happened, in the partner's words.
    #[schemars(length(min = 1, max = 128))]
    pub event_type: String,
    /// When it happened.
    pub occurred_at: Instant,
    /// What the partner says about it. The adapter hands it on unread, and it is null when there is
    /// nothing.
    #[serde(default)]
    pub data: Value,
}

/// The signature of a body, in hexadecimal digits.
///
/// Whoever receives callbacks needs this to test that a good one gets through. Without it a test
/// would leave the signature out, and then nothing shows that a bad one is refused.
#[must_use]
pub fn sign_callback(secret: &str, body: &[u8]) -> String {
    let digits = |mac: Hmac<Sha256>| {
        let bytes = mac.finalize().into_bytes();
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    };
    authenticator(secret, body).map(digits).unwrap_or_default()
}

impl CallbackRequest {
    /// Reads the callback, when it is signed with this secret.
    ///
    /// The signature comes first and the reading second, so nothing here reads what a stranger
    /// sent.
    ///
    /// # Errors
    ///
    /// [`Failure::Unauthorized`] when the signature is missing or wrong, and
    /// [`Failure::MalformedResponse`] when what is signed is not a callback. Without a secret, or
    /// with an empty one, nothing can be checked, so everything is refused as
    /// [`Failure::Misconfigured`].
    pub fn verify(&self, secret: Option<&str>) -> Result<VerifiedCallback, Failure> {
        // Everybody can sign with an empty secret.
        let secret = secret.filter(|secret| !secret.is_empty());
        let secret = secret.ok_or_else(|| Failure::Misconfigured {
            reason: MisconfiguredReason::SecretUnresolved,
            issue_paths: vec!["callbackSecretRef".to_owned()],
        })?;
        let signature = self.headers.get(SIGNATURE_HEADER);
        let signed = signature
            .and_then(|digits| bytes(digits))
            .zip(authenticator(secret, &self.body))
            .is_some_and(|(signature, mac)| mac.verify_slice(&signature).is_ok());
        if !signed {
            let reason = UnauthorizedReason::BadSignature;
            return Err(Failure::Unauthorized { reason });
        }
        let refuse = |issue_paths| Failure::MalformedResponse { issue_paths };
        let sent = serde_json::from_slice(&self.body).map_err(|_| refuse(vec!["$".to_owned()]))?;
        read(sent).map_err(|issues| refuse(issue_paths(&issues)))
    }
}

/// What a body is signed with. There is one for every secret, because a key may have any length.
fn authenticator(secret: &str, body: &[u8]) -> Option<Hmac<Sha256>> {
    let mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).ok()?;
    Some(mac.chain_update(body))
}

/// The bytes that hexadecimal digits stand for. A signature is in lower case, so nothing else is
/// one.
fn bytes(digits: &str) -> Option<Vec<u8>> {
    let value = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    let byte = |pair: &[u8]| match *pair {
        [high, low] => Some(value(high)? * 16 + value(low)?),
        _ => None,
    };
    digits.as_bytes().chunks(2).map(byte).collect()
}
