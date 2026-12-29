//! What an operator can set, and what they are told about it.

use std::sync::LazyLock;

use openrunic_app_core::{Settings, SettingsError};

use crate::support::made_up;

fn read(given: &[(&str, &str)]) -> Result<Settings, SettingsError> {
    let value = |name: &str| {
        given
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| (*value).to_owned())
    };
    Settings::read(3000, value)
}

/// The settings that a server starts with.
fn settings(given: &[(&str, &str)]) -> Settings {
    match read(given) {
        Ok(settings) => settings,
        Err(error) => panic!("{error}"),
    }
}

/// The one setting that no server starts without.
fn key() -> (&'static str, &'static str) {
    static KEY: LazyLock<String> = LazyLock::new(made_up);
    ("SESSION_COOKIE_SECRET", &KEY)
}

#[test]
fn a_server_starts_with_a_key_and_nothing_else() {
    let settings = settings(&[key()]);
    assert_eq!((settings.host.as_str(), settings.port), ("0.0.0.0", 3000));
    assert_eq!(settings.api, "http://localhost:4000");
    assert!(!settings.development && !settings.demonstration && settings.voice.is_none());
    assert!(!settings.has_sign_in_server());
    assert!(settings.remarks.is_empty(), "{:?}", settings.remarks);
}

#[test]
fn everything_can_be_set_and_nothing_counts_as_not_set() {
    let settings_of_a_practice = settings(&[
        ("HOSTNAME", " 127.0.0.1 "),
        ("PORT", "8080"),
        (
            "OPENRUNIC_API_INTERNAL_URL",
            "https://api.example.org/base//",
        ),
        key(),
    ]);
    assert_eq!(
        (
            settings_of_a_practice.host.as_str(),
            settings_of_a_practice.port
        ),
        ("127.0.0.1", 8080)
    );
    assert_eq!(settings_of_a_practice.api, "https://api.example.org/base");
    // A compose file passes on every name it knows, and most of them are empty.
    let empty = settings(&[
        ("PORT", ""),
        ("OPENRUNIC_ENV", " "),
        ("OPENRUNIC_API_INTERNAL_URL", ""),
        key(),
    ]);
    assert_eq!(
        (empty.port, empty.api.as_str()),
        (3000, "http://localhost:4000")
    );
    assert!(!empty.development);
}

#[test]
fn a_server_does_not_start_with_settings_it_cannot_use_and_names_all_of_them() {
    let wrong = [
        ("PORT", "70000"),
        ("OPENRUNIC_ENV", "staging"),
        (
            "OPENRUNIC_API_INTERNAL_URL",
            concat!("postgres://openrunic:hidden", "@db.example.org"),
        ),
    ];
    let said = read(&[&wrong[..], &[key()]].concat())
        .err()
        .expect("a server does not start with this")
        .to_string();
    for (name, value) in wrong {
        assert!(said.contains(name), "{said}");
        // A password can stand in any of them.
        assert!(!said.contains(value), "{said}");
    }
    for address in [
        concat!("http://openrunic:hidden", "@api.example.org"),
        "api.example.org",
        "http://",
        "http://a b/",
    ] {
        assert!(
            read(&[key(), ("OPENRUNIC_API_INTERNAL_URL", address)]).is_err(),
            "{address}"
        );
    }
}

#[test]
fn a_sign_in_server_is_offered_over_https_or_on_this_computer_and_an_app_starts_with_any() {
    let signing_in_with = |issuer| {
        settings(&[
            key(),
            ("OIDC_ISSUER", issuer),
            ("OIDC_CLIENT_ID", "openrunic-web"),
            (
                "OIDC_REDIRECT_URI",
                "https://openrunic.example.org/auth/callback",
            ),
        ])
    };
    for issuer in [
        "https://id.example.org/practice",
        "https://localhost:8443",
        "http://localhost:8080/practice/",
        "http://127.0.0.1:8080",
        "http://[::1]:8080",
    ] {
        let settings = signing_in_with(issuer);
        assert!(settings.has_sign_in_server(), "{issuer}");
        assert!(settings.remarks.is_empty(), "{:?}", settings.remarks);
    }
    for issuer in [
        "http://id.example.org/practice",
        "http://localhost.example.org",
        "http://127.0.0.1.example.org",
        "http://identity:8080/practice",
        "http://10.0.0.5",
        "id.example.org",
    ] {
        let settings = signing_in_with(issuer);
        assert!(!settings.has_sign_in_server(), "{issuer}");
        assert_eq!(
            settings.remarks,
            [
                "OIDC_ISSUER is not an address that begins with https://, so signing in with the sign-in server is not \
                 offered"
            ]
        );
    }
}

#[test]
fn a_server_does_not_start_without_a_key_that_nobody_else_can_know() {
    let name = "SESSION_COOKIE_SECRET";
    for given in [vec![], vec![(name, "generate-me")], vec![(name, "  ")]] {
        let said = read(&given)
            .err()
            .expect("a server does not start with this");
        assert_eq!(
            said.to_string(),
            "Invalid environment configuration. Fix these variables and restart: \
             SESSION_COOKIE_SECRET (has to be set to a generated value)"
        );
    }
    // On somebody's own desk it makes one up, and says what comes of that.
    let desk = ("OPENRUNIC_ENV", "development");
    for given in [vec![desk], vec![desk, (name, "generate-me")]] {
        assert_eq!(
            settings(&given).remarks,
            [
                "SESSION_COOKIE_SECRET is not set, so this server has made up a key, and every session ends when it is stopped"
            ]
        );
    }
    assert!(settings(&[desk, key()]).remarks.is_empty());
}

#[test]
fn only_one_word_makes_a_demonstration() {
    for (word, is_one) in [
        ("true", true),
        ("TRUE", false),
        ("1", false),
        ("yes", false),
        ("", false),
    ] {
        assert_eq!(
            settings(&[key(), ("OPENRUNIC_DEMO_MODE", word)]).demonstration,
            is_one,
            "{word}"
        );
    }
}

#[test]
fn a_sign_in_server_needs_all_of_its_settings_and_the_log_names_the_missing_ones() {
    let all = [
        ("OIDC_ISSUER", "https://id.example.org"),
        ("OIDC_CLIENT_ID", "openrunic-web"),
        (
            "OIDC_REDIRECT_URI",
            "https://openrunic.example.org/auth/callback",
        ),
    ];
    let complete = settings(&[&all[..], &[key()]].concat());
    assert!(complete.has_sign_in_server() && complete.remarks.is_empty());
    let half = settings(&[all[0], ("OIDC_CLIENT_ID", "  "), key()]);
    assert!(!half.has_sign_in_server());
    assert_eq!(
        half.remarks,
        [
            "OIDC_CLIENT_ID and OIDC_REDIRECT_URI not set, so signing in with the sign-in server is not offered"
        ]
    );
}

#[test]
fn a_voice_needs_an_address_and_an_agreement() {
    let endpoint = (
        "OPENRUNIC_HOSTED_VOICE_ENDPOINT",
        "https://voice.example.org/session",
    );
    let agreement = ("OPENRUNIC_HOSTED_VOICE_AGREEMENT", "agreement 7");
    let voice = settings(&[key(), endpoint, agreement]).voice.unwrap();
    assert_eq!(
        (voice.endpoint.as_str(), voice.agreement.as_str()),
        (endpoint.1, agreement.1)
    );
    assert_eq!(voice.languages, ["en-GB"]);
    let languages = ("OPENRUNIC_HOSTED_VOICE_LANGUAGES", "es, en-US ,,");
    assert_eq!(
        settings(&[key(), endpoint, agreement, languages])
            .voice
            .unwrap()
            .languages,
        ["es", "en-US"]
    );
    for one in [endpoint, agreement, languages] {
        let half = settings(&[key(), one]);
        assert!(half.voice.is_none());
        assert_eq!(half.remarks.len(), 1);
        assert!(
            half.remarks[0].ends_with("together, so no hosted voice is used"),
            "{:?}",
            half.remarks
        );
    }
}
