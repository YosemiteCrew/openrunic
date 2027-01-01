//! Whose token it is, when an identity provider has signed it.

use std::{
    error::Error,
    future::pending,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use aws_lc_rs::{
    hmac,
    rand::SystemRandom,
    rsa::KeySize,
    signature::{
        ECDSA_P256_SHA256_FIXED_SIGNING, ECDSA_P384_SHA384_FIXED_SIGNING,
        ECDSA_P521_SHA512_FIXED_SIGNING, EcdsaKeyPair, KeyPair, RSA_PKCS1_SHA256, RSA_PKCS1_SHA384,
        RSA_PKCS1_SHA512, RSA_PSS_SHA256, RsaEncoding, RsaKeyPair,
    },
};
use axum::{Router, http::StatusCode, response::Redirect, routing};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use openrunic_api_core::{
    Actor, Caller, Issuer, Json, Method, Principal, Problem, Route, Server, SignIn, listen,
    settings::{Authority, Mode, Oidc, Settings},
    signed_in,
};
use openrunic_database::{Database, testing};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time,
};
use uuid::Uuid;

use crate::tables::{told, with};

const ISSUER: &str = "https://identity.example.org/";
const AUDIENCE: &str = "https://api.example.org/fhir";
const PRACTICE: Uuid = Uuid::from_u128(0x0189_0000_0000_7000_8000_0000_0000_000a);
const SOMEBODY: Uuid = Uuid::from_u128(0x0189_0000_0000_7000_8000_0000_0000_0101);
const SITE: Uuid = Uuid::from_u128(0x0189_0000_0000_7000_8000_0000_0000_00fa);
const PATIENT: Uuid = Uuid::from_u128(0x0189_0000_0000_7000_8000_0000_0000_0001);

/// The moment at which every token here arrives.
fn now() -> Instant {
    "2026-08-13T09:00:00Z".parse().unwrap()
}

/// So many seconds after that moment, as a token writes it.
fn at(seconds: i64) -> i64 {
    now().as_second() + seconds
}

/// What a good token says, with these claims instead of the usual ones.
fn claims(differs: Value) -> Value {
    let usual = json!({
        "iss": ISSUER,
        "aud": AUDIENCE,
        "sub": SOMEBODY,
        "tenant": PRACTICE,
        "exp": at(300),
        "iat": at(-5),
    });
    with(usual, differs)
}

/// The same without one of them.
fn without(name: &str) -> Value {
    let mut claims = claims(json!({}));
    claims.as_object_mut().unwrap().remove(name).unwrap();
    claims
}

fn encoded(bytes: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// A token of these two parts, with whatever stands for its signature.
fn token(header: &Value, claims: &Value, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
    let message = format!(
        "{}.{}",
        encoded(header.to_string()),
        encoded(claims.to_string())
    );
    let signature = encoded(sign(message.as_bytes()));
    format!("{message}.{signature}")
}

/// A key of the provider, which keeps one half of it and publishes the other.
enum Signer {
    Rsa(RsaKeyPair),
    Point(EcdsaKeyPair, &'static str),
}

impl Signer {
    fn rsa() -> Self {
        Self::Rsa(RsaKeyPair::generate(KeySize::Rsa2048).unwrap())
    }

    fn point(curve: &'static str) -> Self {
        let algorithm = match curve {
            "P-256" => &ECDSA_P256_SHA256_FIXED_SIGNING,
            "P-384" => &ECDSA_P384_SHA384_FIXED_SIGNING,
            _ => &ECDSA_P521_SHA512_FIXED_SIGNING,
        };
        Self::Point(EcdsaKeyPair::generate(algorithm).unwrap(), curve)
    }

    /// The half that everybody may have, as a provider writes it.
    fn published(&self, name: &str) -> Value {
        let half = match self {
            Self::Rsa(key) => {
                let key = key.public_key();
                json!({
                    "kty": "RSA",
                    "n": encoded(key.modulus().big_endian_without_leading_zero()),
                    "e": encoded(key.exponent().big_endian_without_leading_zero()),
                })
            }
            Self::Point(key, curve) => {
                let (x, y) =
                    key.public_key().as_ref()[1..].split_at(key.public_key().as_ref().len() / 2);
                json!({ "kty": "EC", "crv": curve, "x": encoded(x), "y": encoded(y) })
            }
        };
        with(json!({ "kid": name, "use": "sig" }), half)
    }

    fn sign(&self, algorithm: &str, message: &[u8]) -> Vec<u8> {
        let chance = SystemRandom::new();
        match self {
            Self::Rsa(key) => {
                let how: &dyn RsaEncoding = match algorithm {
                    "RS256" => &RSA_PKCS1_SHA256,
                    "RS384" => &RSA_PKCS1_SHA384,
                    "RS512" => &RSA_PKCS1_SHA512,
                    _ => &RSA_PSS_SHA256,
                };
                let mut signature = vec![0; key.public_modulus_len()];
                key.sign(how, &chance, message, &mut signature).unwrap();
                signature
            }
            Self::Point(key, _) => key.sign(&chance, message).unwrap().as_ref().to_vec(),
        }
    }

    /// A token that says it was signed in this way, with the key of this name, and was.
    fn token(&self, algorithm: &str, name: &str, claims: &Value) -> String {
        let header = json!({ "alg": algorithm, "kid": name, "typ": "JWT" });
        token(&header, claims, |message| self.sign(algorithm, message))
    }
}

/// An identity provider on this computer that counts how often it is asked for its keys.
struct Provider {
    address: String,
    asked: Arc<AtomicUsize>,
    says: Arc<Mutex<(u16, String)>>,
}

impl Provider {
    async fn new(keys: &[Value]) -> Self {
        let provider = Self {
            address: String::new(),
            asked: Arc::default(),
            says: Arc::default(),
        };
        provider.publishes(keys);
        let (asked, says) = (Arc::clone(&provider.asked), Arc::clone(&provider.says));
        let answer = routing::get(async move || {
            asked.fetch_add(1, Ordering::SeqCst);
            let (status, body) = says.lock().unwrap().clone();
            (StatusCode::from_u16(status).unwrap(), body)
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = format!("http://{}/keys", listener.local_addr().unwrap());
        tokio::spawn(listen(
            Router::new().route("/keys", answer),
            listener,
            pending(),
        ));
        Self {
            address,
            ..provider
        }
    }

    /// Has these keys from now on.
    fn publishes(&self, keys: &[Value]) {
        self.says(200, &json!({ "keys": keys }).to_string());
    }

    fn says(&self, status: u16, body: &str) {
        *self.says.lock().unwrap() = (status, body.to_owned());
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    /// An API that takes the tokens of this provider.
    fn sign_in(&self) -> SignIn {
        self.sign_in_for(&[AUDIENCE], 60)
    }

    fn sign_in_for(&self, audience: &[&str], clock_skew: u32) -> SignIn {
        let oidc = Oidc {
            issuer: ISSUER.to_owned(),
            audience: audience.iter().map(|&one| one.to_owned()).collect(),
            keys: self.address.clone(),
            clock_skew,
        };
        SignIn::Issuer(Box::new(Issuer::new(oidc).unwrap()))
    }
}

/// A provider with one key, the key, and an API that takes its tokens.
async fn provider() -> (Provider, Signer, SignIn) {
    let signer = Signer::rsa();
    let provider = Provider::new(&[signer.published("first")]).await;
    let sign_in = provider.sign_in();
    (provider, signer, sign_in)
}

async fn who(sign_in: &SignIn, token: &str) -> Option<Principal> {
    sign_in.who(token, now()).await.unwrap()
}

/// Lets this much time pass at once. The clock stands still only meanwhile, because asking the provider
/// takes real time.
async fn later(seconds: u64) {
    time::pause();
    time::advance(Duration::from_secs(seconds)).await;
    time::resume();
}

#[tokio::test]
async fn a_token_says_who_somebody_is() {
    let (_provider, signer, sign_in) = provider().await;
    let least = signer.token("RS256", "first", &claims(json!({})));
    let person = claims(json!({ "actor_type": "user" }));
    let person = signer.token("RS256", "first", &person);
    let expected = Principal {
        subject: SOMEBODY.to_string(),
        practice: PRACTICE,
        actor: Actor::User,
        name: None,
        roles: Vec::new(),
        facilities: Vec::new(),
        scopes: Vec::new(),
        own_chart: None,
        purpose_of_use: "TREAT".to_owned(),
    };
    assert_eq!(who(&sign_in, &least).await, Some(expected.clone()));
    assert_eq!(who(&sign_in, &person).await, Some(expected.clone()));

    let everything = claims(json!({
        "name": "Dr. Adaeze Okafor",
        "actor_type": "service",
        "roles": ["clinician"],
        "facilities": [SITE],
        "scope": "openid fhirUser user/Patient.read",
        "purpose_of_use": "HOPERAT",
        // A program that was started from a chart is not confined to it by that alone.
        "patient": PATIENT,
        "whatever": { "else": true },
    }));
    let expected = Principal {
        actor: Actor::Service,
        name: Some("Dr. Adaeze Okafor".to_owned()),
        roles: vec!["clinician".to_owned()],
        facilities: vec![SITE],
        scopes: ["openid", "fhirUser", "user/Patient.read"]
            .map(str::to_owned)
            .into(),
        purpose_of_use: "HOPERAT".to_owned(),
        ..expected
    };
    let everything = signer.token("RS256", "first", &everything);
    assert_eq!(who(&sign_in, &everything).await, Some(expected));
}

#[tokio::test]
async fn every_way_of_signing_with_two_halves_counts() {
    let rsa = Signer::rsa();
    let points = ["P-256", "P-384", "P-521"].map(Signer::point);
    let mut keys: Vec<_> = points.iter().map(|key| key.published("point")).collect();
    for (at, key) in keys.iter_mut().enumerate() {
        key["kid"] = json!(format!("point-{at}"));
    }
    keys.push(rsa.published("rsa"));
    let sign_in = Provider::new(&keys).await.sign_in();
    let good = claims(json!({}));
    for algorithm in ["RS256", "RS384", "RS512"] {
        let token = rsa.token(algorithm, "rsa", &good);
        assert!(who(&sign_in, &token).await.is_some(), "{algorithm}");
    }
    for (at, algorithm) in ["ES256", "ES384", "ES512"].into_iter().enumerate() {
        let token = points[at].token(algorithm, &format!("point-{at}"), &good);
        assert!(who(&sign_in, &token).await.is_some(), "{algorithm}");
        // Each of them goes with one curve only.
        let other = format!("point-{}", (at + 1) % 3);
        let token = points[(at + 1) % 3].token(algorithm, &other, &good);
        assert!(
            who(&sign_in, &token).await.is_none(),
            "{algorithm} with {other}"
        );
    }
}

#[tokio::test]
async fn what_is_not_a_signed_token_is_refused_before_anybody_is_asked() {
    let (provider, signer, sign_in) = provider().await;
    let (good, first) = (claims(json!({})), json!({ "alg": "RS256", "kid": "first" }));
    let whole = signer.token("RS256", "first", &good);
    let parts: Vec<_> = whole.split('.').collect();
    let [header, payload, signature] = parts[..] else {
        panic!("{whole}");
    };
    let unsigned = |algorithm: Value| {
        let header = json!({ "alg": algorithm, "kid": "first" });
        token(&header, &good, |message| signer.sign("RS256", message))
    };
    // With a secret that both sides know, whoever has read what is published could sign.
    let published = signer.published("first");
    let secret = hmac::Key::new(
        hmac::HMAC_SHA256,
        published["n"].as_str().unwrap().as_bytes(),
    );
    let shared = json!({ "alg": "HS256", "kid": "first" });
    // Whoever takes it has to do something with these, and nothing here does.
    let needs_more = json!({ "alg": "RS256", "kid": "first", "crit": ["b64"], "b64": true });
    let wrong = [
        String::new(),
        "token".to_owned(),
        format!("{header}.{payload}"),
        format!("{whole}.{signature}"),
        format!("he+der.{payload}.{signature}"),
        format!("{header}=.{payload}.{signature}"),
        format!("{}.{payload}.{signature}", encoded("no json")),
        format!("{}.{payload}.{signature}", encoded("[]")),
        format!("{header}.{payload}.**"),
        format!("{header}.{payload}.{signature}="),
        token(&json!({ "alg": "none" }), &good, |_| Vec::new()),
        token(&json!({ "kid": "first" }), &good, |message| {
            signer.sign("RS256", message)
        }),
        unsigned(json!("none")),
        unsigned(json!(256)),
        unsigned(json!("rs256")),
        token(&shared, &good, |message| {
            hmac::sign(&secret, message).as_ref().to_vec()
        }),
        signer.token("PS256", "first", &good),
        token(&needs_more, &good, |message| signer.sign("RS256", message)),
    ];
    for (place, token) in wrong.into_iter().enumerate() {
        assert_eq!(who(&sign_in, &token).await, None, "{place}");
    }
    assert_eq!(provider.asked(), 0);
    assert!(
        who(&sign_in, &token(&first, &good, |m| signer.sign("RS256", m)))
            .await
            .is_some()
    );
    assert_eq!(provider.asked(), 1);
}

#[tokio::test]
async fn a_token_counts_only_if_the_provider_has_signed_all_of_it() {
    let (rsa, point, stranger) = (Signer::rsa(), Signer::point("P-256"), Signer::rsa());
    let keys = [
        rsa.published("rsa"),
        point.published("point"),
        // Published, and nobody can use it.
        json!({ "kty": "RSA", "kid": "half" }),
        json!({ "kty": "OKP", "kid": "other", "crv": "Ed25519", "x": "AAAA" }),
        json!({ "kty": "RSA", "kid": "broken", "n": "**", "e": "AQAB" }),
    ];
    let sign_in = Provider::new(&keys).await.sign_in();
    let good = claims(json!({}));
    let whole = rsa.token("RS256", "rsa", &good);
    assert!(who(&sign_in, &whole).await.is_some());
    let parts: Vec<_> = whole.split('.').collect();
    let changed = claims(json!({ "tenant": Uuid::now_v7() }));
    let by_point = point.token("ES256", "point", &good);
    let no_object = json!(["patient/Patient.read"]);
    let header = json!({ "alg": "RS256", "kid": "rsa" });
    let no_json = format!(
        "{}.{}",
        encoded(header.to_string()),
        encoded("not json at all")
    );
    let no_json = format!(
        "{no_json}.{}",
        encoded(rsa.sign("RS256", no_json.as_bytes()))
    );
    let wrong = [
        // Edited after it was signed.
        format!("{}.{}.{}", parts[0], encoded(changed.to_string()), parts[2]),
        format!("{}.{}.", parts[0], parts[1]),
        // Signed by somebody else, or with another key than it says.
        stranger.token("RS256", "rsa", &good),
        rsa.token("RS256", "invented", &good),
        rsa.token("RS256", "point", &good),
        point.token("RS256", "point", &good),
        rsa.token("ES256", "rsa", &good),
        by_point[..by_point.len() - 8].to_owned(),
        rsa.token("RS256", "half", &good),
        rsa.token("RS256", "other", &good),
        rsa.token("RS256", "broken", &good),
        // Signed, and nothing that says anything.
        rsa.token("RS256", "rsa", &no_object),
        no_json,
    ];
    for (place, token) in wrong.into_iter().enumerate() {
        assert_eq!(who(&sign_in, &token).await, None, "{place}");
    }
}

#[tokio::test]
async fn a_token_is_for_this_api_and_for_now() {
    let (provider, signer, sign_in) = provider().await;
    let is_good = async |sign_in: &SignIn, claims: &Value| {
        who(sign_in, &signer.token("RS256", "first", claims))
            .await
            .is_some()
    };
    for (differs, good) in [
        (json!({ "iss": "https://elsewhere.example.org/" }), false),
        (json!({ "iss": "https://identity.example.org" }), false),
        (json!({ "iss": [ISSUER] }), false),
        (json!({ "aud": "https://other.example.org/" }), false),
        (
            json!({ "aud": ["https://other.example.org/", AUDIENCE] }),
            true,
        ),
        (json!({ "aud": [] }), false),
        (json!({ "aud": [17] }), false),
        (json!({ "aud": { "0": AUDIENCE } }), false),
        // Two clocks never agree entirely, so there is a minute between "over" and "not yet".
        (json!({ "exp": at(-60) }), true),
        (json!({ "exp": at(-61) }), false),
        (json!({ "exp": at(0) as f64 - 60.5 }), false),
        (json!({ "exp": "2026-08-13T09:05:00Z" }), false),
        (json!({ "exp": null }), false),
        (json!({ "nbf": at(60) }), true),
        (json!({ "nbf": at(61) }), false),
        (json!({ "nbf": "soon" }), false),
        (json!({ "iat": at(60) }), true),
        (json!({ "iat": at(3600) }), false),
        (json!({ "iat": null }), false),
    ] {
        assert_eq!(
            is_good(&sign_in, &claims(differs.clone())).await,
            good,
            "{differs}"
        );
    }
    for (name, good) in [
        ("iss", false),
        ("aud", false),
        ("exp", false),
        ("iat", true),
    ] {
        assert_eq!(
            is_good(&sign_in, &without(name)).await,
            good,
            "without {name}"
        );
    }
    let two = provider.sign_in_for(&["https://other.example.org/", AUDIENCE], 0);
    assert!(is_good(&two, &claims(json!({ "exp": at(0) }))).await);
    assert!(!is_good(&two, &claims(json!({ "exp": at(-1) }))).await);
}

#[tokio::test]
async fn whoever_it_is_has_a_name_and_a_practice() {
    let (_provider, signer, sign_in) = provider().await;
    for differs in [
        json!({ "sub": "" }),
        json!({ "sub": 7 }),
        json!({ "tenant": "" }),
        json!({ "tenant": "springfield" }),
        json!({ "actor_type": "robot" }),
        json!({ "actor_type": 42 }),
        json!({ "actor_type": null }),
    ] {
        let token = signer.token("RS256", "first", &claims(differs.clone()));
        assert_eq!(who(&sign_in, &token).await, None, "{differs}");
    }
    for name in ["sub", "tenant"] {
        let token = signer.token("RS256", "first", &without(name));
        assert_eq!(who(&sign_in, &token).await, None, "without {name}");
    }
    let blank = claims(json!({ "name": "", "purpose_of_use": "" }));
    let somebody = who(&sign_in, &signer.token("RS256", "first", &blank))
        .await
        .unwrap();
    assert_eq!((somebody.name, &*somebody.purpose_of_use), (None, "TREAT"));
}

#[tokio::test]
async fn a_patient_is_confined_to_the_chart_the_token_names() {
    let (_provider, signer, sign_in) = provider().await;
    let whose = async |differs: Value| {
        let known = who(&sign_in, &signer.token("RS256", "first", &claims(differs))).await;
        known.map(|known| (known.actor, known.own_chart))
    };
    let scope = "launch/patient patient/Observation.rs";
    let own = |actor| Some((actor, Some(PATIENT)));
    let patient = json!({ "actor_type": "patient", "patient": PATIENT, "scope": scope });
    assert_eq!(whose(patient).await, own(Actor::Patient));
    // The role says the same when the provider does not say what kind of person it is.
    let portal = json!({ "roles": ["patient-portal"], "patient": PATIENT, "scope": scope });
    assert_eq!(whose(portal).await, own(Actor::User));
    let both = "patient/Observation.rs user/Observation.rs";
    let both = json!({ "patient": PATIENT, "scope": both });
    assert_eq!(whose(both).await, own(Actor::User));
    let user = json!({ "patient": PATIENT, "scope": "user/Observation.rs" });
    assert_eq!(whose(user).await, Some((Actor::User, None)));

    // Without a chart it could only mean everybody's.
    for differs in [
        json!({ "scope": "patient/Observation.rs" }),
        json!({ "scope": "patient/Observation.rs?category=laboratory" }),
        json!({ "scope": "patient/Observation.rs", "patient": "testina" }),
        json!({ "scope": "user/Observation.rs", "patient": PATIENT, "actor_type": "patient" }),
        json!({ "scope": "user/Observation.rs", "patient": PATIENT, "roles": "patient-portal" }),
        json!({ "patient": PATIENT, "actor_type": "patient" }),
    ] {
        assert_eq!(whose(differs.clone()).await, None, "{differs}");
    }
}

#[tokio::test]
async fn a_list_is_read_however_it_is_written_and_nothing_in_it_is_guessed() {
    let (_provider, signer, sign_in) = provider().await;
    let known = async |differs: Value| {
        who(&sign_in, &signer.token("RS256", "first", &claims(differs)))
            .await
            .unwrap()
    };
    let list = json!({ "roles": ["clinician", "biller"], "facilities": [SITE, PATIENT] });
    let text = format!("{SITE}  {PATIENT} ");
    let text = json!({ "roles": "clinician biller", "facilities": text });
    for written in [list, text] {
        let somebody = known(written).await;
        assert_eq!(somebody.roles, ["clinician", "biller"]);
        assert_eq!(somebody.facilities, [SITE, PATIENT]);
    }
    let odd = json!({
        "roles": ["clinician", 7, null, ""], "facilities": ["springfield", SITE, 7],
    });
    let somebody = known(odd).await;
    assert_eq!(
        (somebody.roles, somebody.facilities),
        (vec!["clinician".to_owned()], vec![SITE])
    );
    let none = known(json!({ "roles": { "admin": true }, "facilities": true })).await;
    assert_eq!((none.roles.len(), none.facilities.len()), (0, 0));

    // Providers call it one or the other, and some send both.
    let both = json!({
        "scope": "user/Patient.read openid",
        "scopes": ["openid", "user/Encounter.read", "user/Patient.read"],
    });
    let scopes = known(both).await.scopes;
    assert_eq!(
        scopes,
        ["user/Patient.read", "openid", "user/Encounter.read"]
    );
    let unknown = known(json!({ "scope": "launch/patient offline_access" }))
        .await
        .scopes;
    assert_eq!(unknown, ["launch/patient", "offline_access"]);
}

#[tokio::test]
async fn the_keys_are_asked_for_once_until_they_are_old() {
    let (provider, signer, sign_in) = provider().await;
    let token = signer.token("RS256", "first", &claims(json!({})));
    // Those who come at the same time wait for one answer.
    let (one, other) = tokio::join!(who(&sign_in, &token), who(&sign_in, &token));
    assert!(one.is_some() && other.is_some());
    assert_eq!(provider.asked(), 1);
    later(299).await;
    assert!(who(&sign_in, &token).await.is_some());
    assert_eq!(provider.asked(), 1);
    later(1).await;
    assert!(who(&sign_in, &token).await.is_some());
    assert_eq!(provider.asked(), 2);
}

#[tokio::test]
async fn a_new_key_is_found_and_made_up_ones_do_not_make_us_ask() {
    let (provider, signer, sign_in) = provider().await;
    let new = Signer::rsa();
    let good = claims(json!({}));
    assert!(
        who(&sign_in, &signer.token("RS256", "first", &good))
            .await
            .is_some()
    );
    provider.publishes(&[signer.published("first"), new.published("second")]);
    for number in 0..25 {
        let made_up = signer.token("RS256", &format!("made-up-{number}"), &good);
        assert_eq!(who(&sign_in, &made_up).await, None);
    }
    let token = new.token("RS256", "second", &good);
    assert_eq!(who(&sign_in, &token).await, None);
    later(9).await;
    assert_eq!(who(&sign_in, &token).await, None);
    assert_eq!(provider.asked(), 1);
    later(1).await;
    assert!(who(&sign_in, &token).await.is_some());
    assert_eq!(provider.asked(), 2);
}

#[tokio::test]
async fn a_token_that_names_no_key_can_only_mean_the_one_there_is() {
    let (provider, signer, sign_in) = provider().await;
    let good = claims(json!({}));
    let nameless = json!({ "alg": "RS256" });
    let nameless = token(&nameless, &good, |message| signer.sign("RS256", message));
    let odd = json!({ "alg": "RS256", "kid": 7 });
    let odd = token(&odd, &good, |message| signer.sign("RS256", message));
    assert!(who(&sign_in, &nameless).await.is_some());
    assert!(who(&sign_in, &odd).await.is_some());

    // What is no key at all does not count, and one that nobody here can use does.
    let mut unnamed = signer.published("first");
    unnamed.as_object_mut().unwrap().remove("kid");
    let rubbish = [
        json!("first"),
        json!(null),
        json!({}),
        json!({ "kty": "" }),
        unnamed.clone(),
    ];
    let sign_in = Provider::new(&rubbish).await.sign_in();
    assert!(who(&sign_in, &nameless).await.is_some());
    let unusable = json!({ "kty": "OKP", "crv": "Ed25519", "x": "AAAA" });
    for keys in [
        vec![],
        vec![unnamed, unusable],
        vec![signer.published("a"), signer.published("b")],
    ] {
        let provider = Provider::new(&keys).await;
        let sign_in = provider.sign_in();
        assert_eq!(who(&sign_in, &nameless).await, None, "{keys:?}");
        // Nobody asks again, because that would not make it any clearer.
        later(20).await;
        assert_eq!(who(&sign_in, &nameless).await, None);
        assert_eq!(provider.asked(), 1);
    }
    assert_eq!(provider.asked(), 1);
}

#[tokio::test]
async fn a_provider_that_does_not_answer_is_not_the_fault_of_whoever_signs_in() {
    let (provider, signer, sign_in) = provider().await;
    let token = signer.token("RS256", "first", &claims(json!({})));
    let address = provider.address.clone();
    let why = async |sign_in: &SignIn| {
        let problem = sign_in.who(&token, now()).await.unwrap_err();
        assert_eq!(problem.kind.status().as_u16(), 500);
        problem.source().unwrap().to_string()
    };
    for (status, body, reason) in [
        (503, "down for maintenance", "returned HTTP 503"),
        (404, "", "returned HTTP 404"),
        (200, "<html>", "returned a body that is not JSON"),
        (200, "[]", r#"returned a document with no "keys" array"#),
        (
            200,
            r#"{"keys":{}}"#,
            r#"returned a document with no "keys" array"#,
        ),
    ] {
        provider.says(status, body);
        assert_eq!(
            why(&sign_in).await,
            format!("JWKS request to {address} {reason}")
        );
    }
    // An error page is not a list without keys, so it is asked again right away.
    provider.publishes(&[signer.published("first")]);
    assert!(who(&sign_in, &token).await.is_some());
    assert_eq!(provider.asked(), 6);

    // Nor do the keys that were known go when they are asked for in vain.
    provider.says(503, "");
    later(10).await;
    let other = signer.token("RS256", "second", &claims(json!({})));
    assert!(sign_in.who(&other, now()).await.is_err());
    assert!(who(&sign_in, &token).await.is_some());

    let gone = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let nobody = format!("http://{}/keys", gone.local_addr().unwrap());
    drop(gone);
    let sign_in = Provider {
        address: nobody.clone(),
        ..provider
    }
    .sign_in();
    let reason = why(&sign_in).await;
    assert!(
        reason.starts_with(&format!("JWKS request to {nobody} failed: ")),
        "{reason}"
    );
    // Down to what the network said, or nobody could tell a wrong address from a firewall.
    assert!(
        reason.to_lowercase().contains("connection refused"),
        "{reason}"
    );

    // Half a list is none, also when it was on its way already.
    let hangs_up = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = format!("http://{}/keys", hangs_up.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = hangs_up.accept().await.unwrap();
        assert_ne!(stream.read(&mut [0; 1024]).await.unwrap(), 0);
        let half = b"HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\n{ \"keys\": [";
        stream.write_all(half).await.unwrap();
    });
    let sign_in = Provider {
        address: address.clone(),
        asked: Arc::default(),
        says: Arc::default(),
    }
    .sign_in();
    let reason = why(&sign_in).await;
    assert!(
        reason.starts_with(&format!("JWKS request to {address} failed: ")),
        "{reason}"
    );
}

#[tokio::test]
async fn keys_that_have_moved_are_fetched_from_there_unless_that_is_outside_without_https() {
    let (provider, signer, _) = provider().await;
    let token = signer.token("RS256", "first", &claims(json!({})));
    let moved_to = async |there: &str| {
        let there = Redirect::temporary(there);
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let address = format!("http://{}/keys", listener.local_addr().unwrap());
        let answer = routing::get(async move || there.clone());
        let routes = Router::new().route("/keys", answer);
        tokio::spawn(listen(routes, listener, pending()));
        Provider {
            address,
            asked: Arc::default(),
            says: Arc::default(),
        }
    };
    let moved = moved_to(&provider.address).await;
    assert!(who(&moved.sign_in(), &token).await.is_some());
    assert_eq!(provider.asked(), 1);

    let moved = moved_to("http://id.example.invalid/keys").await;
    let problem = moved.sign_in().who(&token, now()).await.unwrap_err();
    let why = problem.source().unwrap().to_string();
    let begins = format!("JWKS request to {} failed: ", moved.address);
    let ends = ": it leads outside without https";
    assert!(why.starts_with(&begins) && why.ends_with(ends), "{why}");
}

/// A provider can take ten seconds to not answer. One after the other, the third of those who came
/// together would wait for half a minute.
#[tokio::test]
async fn a_provider_that_does_not_answer_is_asked_once_for_all_who_are_waiting() {
    let (provider, signer, sign_in) = provider().await;
    let token = signer.token("RS256", "first", &claims(json!({})));
    provider.says(503, "");
    let ask = || sign_in.who(&token, now());
    let (one, two, three) = tokio::join!(ask(), ask(), ask());
    for problem in [one, two, three].map(Result::unwrap_err) {
        let reason = problem.source().unwrap().to_string();
        assert!(reason.ends_with(" returned HTTP 503"), "{reason}");
    }
    assert_eq!(provider.asked(), 1);

    // It was no answer for whoever comes after that.
    provider.publishes(&[signer.published("first")]);
    assert!(who(&sign_in, &token).await.is_some());
    assert_eq!(provider.asked(), 2);

    // That there is no such key is one, for both who asked for it.
    later(10).await;
    let other = signer.token("RS256", "second", &claims(json!({})));
    let ask = || who(&sign_in, &other);
    assert_eq!(tokio::join!(ask(), ask()), (None, None));
    assert_eq!(provider.asked(), 3);
}

async fn whoever(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    told(&caller.principal().subject)
}

#[tokio::test]
async fn a_signed_token_opens_the_door_and_no_other_does() {
    let (provider, signer, sign_in) = provider().await;
    let database = testing::database().await.unwrap();
    let practice = testing::practice(&database).await.unwrap();
    let routes = vec![Route::unlisted(Method::GET, "/me", signed_in(whoever))];
    let log: Arc<Mutex<Vec<String>>> = Arc::default();
    let lines = Arc::clone(&log);
    let server = Server::new(database, sign_in, routes).logging_to(Arc::new(move |line: &str| {
        lines.lock().unwrap().push(line.to_owned())
    }));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = format!("http://{}/me", listener.local_addr().unwrap());
    tokio::spawn(listen(server.router().unwrap(), listener, pending()));
    let moment = Instant::now().as_second();
    let claims = claims(json!({ "tenant": practice, "iat": moment, "exp": moment + 300 }));
    let ask = async |token: String| {
        let request = reqwest::Client::new().get(&address).bearer_auth(token);
        let answer = request.send().await.unwrap();
        (answer.status().as_u16(), answer.text().await.unwrap())
    };
    // As long as the provider is down nobody gets in, and nobody is told that their token is bad.
    provider.says(503, "");
    let (status, text) = ask(signer.token("RS256", "first", &claims)).await;
    assert_eq!(status, 500, "{text}");
    assert!(
        !text.contains("JWKS") && !text.contains(&provider.address),
        "{text}"
    );
    let reason = "JWKS request to ";
    assert!(
        log.lock().unwrap().iter().any(|line| line.contains(reason)),
        "{log:?}"
    );

    provider.publishes(&[signer.published("first")]);
    let answer = ask(signer.token("RS256", "first", &claims)).await;
    assert_eq!(answer, (200, json!(SOMEBODY).to_string()));
    let forged = ask(Signer::rsa().token("RS256", "first", &claims)).await;
    let expired = with(claims, json!({ "exp": moment - 3600 }));
    let expired = ask(signer.token("RS256", "first", &expired)).await;
    // Whoever sends one is not told what is wrong with it.
    let told = |(status, text): (u16, String)| {
        let mut problem: Value = serde_json::from_str(&text).unwrap();
        problem.as_object_mut().unwrap().remove("requestId");
        (status, problem)
    };
    let (forged, expired) = (told(forged), told(expired));
    assert_eq!(forged, expired);
    assert_eq!(
        (forged.0, &forged.1["detail"]),
        (401, &json!("The bearer token is not valid."))
    );
}

/// An installation that takes the demo tokens.
fn demonstration(mode: Mode) -> Settings {
    Settings {
        mode,
        port: 4000,
        database: String::new(),
        authority: Authority::DemoTokens,
        launch: None,
        fhir_base: None,
        origins: Vec::new(),
    }
}

/// Its staff can be anybody, because the settings say so. Its patient cannot, whatever they say.
#[tokio::test]
async fn nobody_is_the_demo_patient_unless_somebody_works_on_the_software() {
    let address = testing::empty().await.unwrap();
    let database = Database::at(&address).unwrap();
    database.migrate(testing::APPLICATION).await.unwrap();
    database.seed().await.unwrap();
    for (mode, is_known) in [(Mode::Production, false), (Mode::Development, true)] {
        let sign_in = SignIn::new(&demonstration(mode), &database).unwrap();
        assert!(who(&sign_in, "dev-clinician-a").await.is_some());
        assert_eq!(who(&sign_in, "dev-portal-a").await.is_some(), is_known);
    }
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn the_settings_say_who_signs_people_in() {
    let database = testing::database().await.unwrap();
    let mut settings = demonstration(Mode::Production);
    let sign_in = SignIn::new(&settings, &database).unwrap();
    assert!(matches!(sign_in, SignIn::Demo(_)));
    // The demo practice itself is not in the database that is there for tests.
    assert_eq!(who(&sign_in, "dev-clinician-a").await, None);

    let (provider, signer, _) = provider().await;
    settings.authority = Authority::Issuer(Oidc {
        issuer: ISSUER.to_owned(),
        audience: vec![AUDIENCE.to_owned()],
        keys: provider.address.clone(),
        clock_skew: 60,
    });
    let sign_in = SignIn::new(&settings, &database).unwrap();
    let token = signer.token("RS256", "first", &claims(json!({})));
    assert!(who(&sign_in, &token).await.is_some());
    assert_eq!(who(&sign_in, "dev-clinician-a").await, None);
}
