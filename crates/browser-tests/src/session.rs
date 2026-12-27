//! A session that is signed in already.

use crate::Failure;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;

/// Seals what a session holds, as the apps do with the key they were started with.
///
/// An app that was built to be used has no sign-in for a demonstration, and its gate makes no
/// exception for a test. So a test brings what the sign-in would have given, and goes through the real
/// gate with it. If the seal ever changes, the gate refuses this one and every test stands at the
/// sign-in page, so it cannot go unnoticed.
pub fn sealed(key: &str, session: &Value) -> Result<String, Failure> {
    let session = session.to_string();
    let mut seal = Hmac::<Sha256>::new_from_slice(key.as_bytes())
        .map_err(|error| Failure::CouldNotRun(format!("a session cannot be sealed: {error}")))?;
    seal.update(session.as_bytes());
    let seal = BASE64_URL_SAFE_NO_PAD.encode(seal.finalize().into_bytes());
    Ok(format!("{seal}.{session}"))
}
