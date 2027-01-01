//! Cookies nobody can read or change.

use aws_lc_rs::aead::{AES_256_GCM_SIV, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use aws_lc_rs::error::Unspecified;
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Encrypts what one kind of cookie holds, so that a browser keeps it without being able to read or
/// change it.
///
/// Each kind has a key of its own, made from the secret of the installation and the name of the
/// kind. A sign-in that is still going on is therefore not a session, and a session of the patient
/// portal is nothing at all in the staff app, even when both were given the same secret.
///
/// The cipher is AES-256-GCM-SIV. A page with a session writes its cookie anew, and with plain GCM the
/// random numbers a busy practice draws would in time repeat, which breaks that cipher and not this
/// one.
pub(crate) struct Seal(RandomizedNonceKey);

impl Seal {
    pub fn new(secret: &str, kind: &str) -> Result<Self, Unspecified> {
        let algorithm = &AES_256_GCM_SIV;
        let mut key = [0; 32];
        Salt::new(HKDF_SHA256, b"openrunic")
            .extract(secret.as_bytes())
            .expand(&[kind.as_bytes()], algorithm)?
            .fill(&mut key)?;
        RandomizedNonceKey::new(algorithm, &key).map(Self)
    }

    /// What goes into the cookie: letters, digits, `-` and `_` only.
    pub fn close(&self, content: &impl Serialize) -> Option<String> {
        let mut sealed = serde_json::to_vec(content).ok()?;
        let nonce = self
            .0
            .seal_in_place_append_tag(Aad::empty(), &mut sealed)
            .ok()?;
        sealed.extend_from_slice(nonce.as_ref());
        Some(BASE64_URL_SAFE_NO_PAD.encode(sealed))
    }

    /// Reads it back. Whatever this server did not write, and whatever somebody changed, is nothing:
    /// there is no other answer, so nobody learns what was wrong with it.
    pub fn open<T: DeserializeOwned>(&self, cookie: &str) -> Option<T> {
        let mut sealed = BASE64_URL_SAFE_NO_PAD.decode(cookie).ok()?;
        let split = sealed.len().checked_sub(NONCE_LEN)?;
        let (content, nonce) = sealed.split_at_mut_checked(split)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let content = self.0.open_in_place(nonce, Aad::empty(), content).ok()?;
        serde_json::from_slice(content).ok()
    }
}
