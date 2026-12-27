//! A session that is signed in already.

use openrunic_browser_tests::sealed;
use serde_json::json;

#[test]
fn a_session_is_sealed_as_the_apps_seal_it() {
    // The seal is what `openssl dgst -sha256 -hmac 'a key for a test' -binary` makes of the session,
    // in letters an address can have.
    let session = sealed("a key for a test", &json!({ "token": "t" })).unwrap();
    assert_eq!(
        session,
        "0ahagesxZslzOlBzUzKoj8jr-MiPQmD47AUG9yI3KgE.{\"token\":\"t\"}"
    );
}
