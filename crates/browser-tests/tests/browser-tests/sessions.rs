//! A session that is signed in already.

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use openrunic_browser_tests::sealed;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::hash::{BuildHasher, RandomState};

#[test]
fn a_session_is_sealed_as_the_apps_seal_it() {
    let key = format!("{:016x}", RandomState::new().hash_one(()));
    let session = sealed(&key, &json!({ "token": "t" })).unwrap();
    // This is what RFC 2104 says about a seal with SHA-256, written out.
    let padded = |with: u8| {
        let mut block = [with; 64];
        for (padding, letter) in block.iter_mut().zip(key.bytes()) {
            *padding ^= letter;
        }
        Sha256::new().chain_update(block)
    };
    let text = r#"{"token":"t"}"#;
    let inner = padded(0x36).chain_update(text).finalize();
    let seal = padded(0x5c).chain_update(inner).finalize();
    // It is in letters that an address can have, and the session stands behind it.
    let seal = BASE64_URL_SAFE_NO_PAD.encode(seal);
    let is_right = session == format!("{seal}.{text}");
    assert!(is_right, "it is sealed in another way");
}
