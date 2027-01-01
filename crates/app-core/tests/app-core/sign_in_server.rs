//! Signing in with the sign-in server of a practice. A stand-in plays that server.

use std::collections::HashMap;

use aws_lc_rs::digest::{SHA256, digest};
use axum::http::Request;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use jiff::SignedDuration;
use openrunic_app_core::testing::{Role, Server, StandIn, Visitor};
use reqwest::Url;
use serde_json::{Value, json};

use crate::support::{PEOPLE, api, app, made_up, says};

/// Where a sign-in server describes itself.
const DESCRIPTION: &str = "/.well-known/openid-configuration";

/// Where it takes the code.
const TOKEN: &str = "/token";

/// Where the browser comes back to.
const BACK: &str = "https://openrunic.example.org/auth/callback";
/// Where somebody is who did not get in.
const FAILED: &str = "/sign-in?reason=failed";
/// Where they are when the sign-in server did not answer.
const UNREACHABLE: &str = "/sign-in?reason=unreachable";

/// What the stand-in gives, and what must not be in any log.
const CODE: &str = "code-of-this-test";
const ACCESS: &str = "access-token-of-this-test";

/// A practice whose people sign in at a server of their own, and one of them in front of a browser.
struct Practice {
    api: StandIn,
    there: StandIn,
    server: Server,
    visitor: Visitor,
    /// What was in the address with which the browser was sent there.
    asked: HashMap<String, String>,
}

/// What a sign-in server says about itself.
fn description(there: &StandIn) -> Value {
    json!({
        "issuer": there.address(),
        "authorization_endpoint": format!("{}/authorize", there.address()),
        "token_endpoint": format!("{}{TOKEN}", there.address()),
        "code_challenge_methods_supported": ["plain", "S256"],
    })
}

/// A token that says this about itself.
fn id_token(claims: &str) -> String {
    let part = |part: &str| BASE64_URL_SAFE_NO_PAD.encode(part);
    format!("{}.{}.signature", part(r#"{"alg":"RS256"}"#), part(claims))
}

impl Practice {
    async fn new() -> Self {
        Self::with(&[]).await
    }

    async fn with(settings: &[(&str, &str)]) -> Self {
        let (api, there) = (api().await, StandIn::start().await);
        there.answers("GET", DESCRIPTION, &description(&there));
        // Some people end the address with a slash, and some with two.
        let issuer = format!("{}//", there.address());
        let mut all = vec![
            ("OPENRUNIC_API_INTERNAL_URL", api.address()),
            ("OIDC_ISSUER", issuer.as_str()),
            ("OIDC_CLIENT_ID", "openrunic-web"),
            ("OIDC_REDIRECT_URI", BACK),
        ];
        all.extend_from_slice(settings);
        let server = Server::with(app(), &all);
        let (visitor, asked) = (server.visitor(), HashMap::new());
        Self {
            api,
            there,
            server,
            visitor,
            asked,
        }
    }

    /// Begins a sign-in at this address of ours.
    async fn begins(&mut self, address: &str) {
        self.visitor.open(address).await;
        self.is_sent_there();
    }

    /// Reads the address with which the browser was sent to the sign-in server.
    fn is_sent_there(&mut self) {
        let address = self
            .visitor
            .elsewhere()
            .expect("the browser is sent to the sign-in server");
        let begins = format!("{}/authorize?", self.there.address());
        assert!(address.starts_with(&begins), "{address}");
        let address = Url::parse(address).unwrap();
        self.asked = address.query_pairs().into_owned().collect();
    }

    /// What a good id token says about somebody.
    fn claims(&self) -> Value {
        json!({
            "iss": self.there.address(),
            "aud": "openrunic-web",
            "nonce": self.asked["nonce"],
            "exp": self.server.now().as_second() + 300,
            "sub": "u-7",
            "name": "Dr. Alex Example",
        })
    }

    /// The browser comes back with a good code, which the sign-in server takes for this answer. What it gives is
    /// where the browser goes then.
    async fn comes_back(&mut self, tokens: &Value) -> String {
        self.there.answers("POST", TOKEN, tokens);
        self.follows(&format!("code={CODE}&state={}", self.asked["state"]))
            .await
    }

    /// The same with an id token that says this.
    async fn comes_back_as(&mut self, claims: &Value) -> String {
        let id_token = id_token(&claims.to_string());
        self.comes_back(&json!({ "access_token": ACCESS, "id_token": id_token }))
            .await
    }

    /// Follows the link of the other server back to this one, as a browser says it.
    async fn follows(&mut self, query: &str) -> String {
        let request = Request::get(format!("/auth/callback?{query}"))
            .header("sec-fetch-site", "cross-site")
            .body(String::new())
            .unwrap();
        let answer = self.visitor.send(request).await;
        assert_eq!(answer.status(), 303);
        let cookies: Vec<_> = answer.headers().get_all("set-cookie").iter().collect();
        let is_gone = |cookie: &&&axum::http::HeaderValue| {
            cookie
                .as_bytes()
                .starts_with(b"__Host-test_oidc_flow=; Path=/; Max-Age=0;")
        };
        assert_eq!(
            cookies.iter().filter(is_gone).count(),
            1,
            "a sign-in is tried once"
        );
        answer.headers()["location"].to_str().unwrap().to_owned()
    }

    /// Whether the sign-in server was given the code.
    fn has_spent_the_code(&self) -> bool {
        self.there
            .asked()
            .iter()
            .any(|asked| asked.address == TOKEN)
    }

    /// Why nobody got in, as the log says it.
    fn why(&self) -> String {
        let log = self.server.log();
        let said = log.last().expect("the log says why");
        said.strip_prefix("signing in with the sign-in server: ")
            .expect(said)
            .to_owned()
    }
}

impl Drop for Practice {
    /// Whatever a test does, nothing that lets somebody in is written down.
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let numbers =
            ["state", "nonce", "code_challenge"].map(|name| self.asked.get(name).cloned());
        let numbers = numbers
            .into_iter()
            .flatten()
            .chain([CODE.to_owned(), ACCESS.to_owned()]);
        for (place, number) in numbers.enumerate() {
            let log = self.server.log();
            let is_there = log.iter().any(|line| line.contains(&number));
            assert!(!is_there, "the log has number {place} of them");
        }
    }
}

#[tokio::test]
async fn somebody_signs_in_at_the_sign_in_server_and_goes_on_where_they_wanted_to() {
    let mut practice = Practice::new().await;
    practice.visitor.open("/people?view=all").await;
    practice.visitor.press("Sign in elsewhere").await;
    practice.is_sent_there();
    let claims = practice.claims();
    assert_eq!(practice.comes_back_as(&claims).await, "/people?view=all");
    practice.visitor.open("/people").await;
    practice.visitor.sees("Signed in as Dr. Alex Example");
    // The API is asked with the token that the sign-in server gave, which it can check by itself.
    assert_eq!(
        practice.api.took("GET", PEOPLE).token.as_deref(),
        Some(ACCESS)
    );
}

#[tokio::test]
async fn only_a_hash_of_the_secret_goes_through_the_browser() {
    let hash = |text: &str| BASE64_URL_SAFE_NO_PAD.encode(digest(&SHA256, text.as_bytes()));
    // The example in appendix B of RFC 7636, so that this test reckons as a sign-in server does.
    assert_eq!(
        hash("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let mut practice = Practice::new().await;
    practice.begins("/auth/start").await;
    let asked = practice.asked.clone();
    for (name, value) in [
        ("response_type", "code"),
        ("client_id", "openrunic-web"),
        ("redirect_uri", BACK),
        ("scope", "openid profile email"),
        ("code_challenge_method", "S256"),
    ] {
        assert_eq!(asked[name], value, "{name}");
    }
    assert_eq!(asked.len(), 8, "{:?}", asked.keys());
    let claims = practice.claims();
    practice.comes_back_as(&claims).await;
    let sent = practice.there.took("POST", TOKEN).body;
    let sent: HashMap<_, _> = form_urlencoded::parse(sent.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(hash(&sent["code_verifier"]), asked["code_challenge"]);
    for (name, value) in [
        ("grant_type", "authorization_code"),
        ("code", CODE),
        ("redirect_uri", BACK),
        ("client_id", "openrunic-web"),
    ] {
        assert_eq!(sent[name], value, "{name}");
    }
    // Nobody has set a secret for the application, so none is made up.
    assert_eq!(sent.len(), 5, "{:?}", sent.keys());
}

#[tokio::test]
async fn an_application_with_a_secret_and_scopes_of_its_own_says_so() {
    let password = made_up();
    let settings = [
        ("OIDC_CLIENT_SECRET", password.as_str()),
        ("OIDC_SCOPES", "openid clinician"),
    ];
    let mut practice = Practice::with(&settings).await;
    practice.begins("/auth/start").await;
    assert_eq!(practice.asked["scope"], "openid clinician");
    assert!(!practice.visitor.elsewhere().unwrap().contains(&password));
    let claims = practice.claims();
    practice.comes_back_as(&claims).await;
    let sent = practice.there.took("POST", TOKEN).body;
    let is_sent = sent.contains(&format!("client_secret={password}"));
    assert!(is_sent, "the application says who it is");
}

#[tokio::test]
async fn every_sign_in_has_numbers_of_its_own_that_nobody_can_guess() {
    let mut practice = Practice::new().await;
    let mut seen = Vec::new();
    for _ in 0..3 {
        practice.begins("/auth/start").await;
        for name in ["state", "nonce", "code_challenge"] {
            let number = practice.asked[name].clone();
            // 32 bytes, in signs that need no escaping anywhere.
            assert_eq!(number.len(), 43, "{name}");
            let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            assert!(number.chars().all(is_plain), "{name} needs escaping");
            seen.push(number);
        }
    }
    let all = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), all);
}

#[tokio::test]
async fn nobody_is_sent_to_another_server_afterwards() {
    for (next, arrives_at) in [
        ("/people?q=1", "/people?q=1"),
        ("", "/people"),
        ("//example.com/people", "/people"),
        ("/\\example.com", "/people"),
        ("https://example.com/", "/people"),
        ("javascript:alert(1)", "/people"),
        ("/people\nSet-Cookie: a=b", "/people"),
        ("/sign-in?next=/people", "/people"),
    ] {
        let mut practice = Practice::new().await;
        let next: String = form_urlencoded::byte_serialize(next.as_bytes()).collect();
        practice.begins(&format!("/auth/start?next={next}")).await;
        let claims = practice.claims();
        assert_eq!(practice.comes_back_as(&claims).await, arrives_at, "{next}");
    }
    // The link to the sign-in server does not carry such an address either.
    let mut visitor = Practice::new().await.server.visitor();
    for (next, address) in [
        ("%2Fpeople", "/auth/start?next=%2Fpeople"),
        ("%2F%2Fexample.com%2Fpeople", "/auth/start"),
    ] {
        visitor.open(&format!("/sign-in?next={next}")).await;
        let link = visitor.find("Sign in elsewhere");
        assert_eq!(link.attribute("href"), Some(address));
    }
}

#[tokio::test]
async fn whoever_did_not_get_in_is_told_so_and_goes_where_they_wanted_to_the_next_time() {
    let mut practice = Practice::new().await;
    practice.visitor.open("/people?view=all").await;
    practice.visitor.press("Sign in elsewhere").await;
    practice.is_sent_there();
    let query = format!("error=access_denied&state={}", practice.asked["state"]);
    let back = practice.follows(&query).await;
    let page = "/sign-in?next=%2Fpeople%3Fview%3Dall&reason=";
    assert_eq!(back, format!("{page}failed"));
    // The next time it does not answer, and the time after that it does.
    practice.visitor.open(&back).await;
    practice.there.is_silent("GET", DESCRIPTION);
    practice.visitor.press("Sign in elsewhere").await;
    assert_eq!(practice.visitor.address(), format!("{page}unreachable"));
    practice
        .there
        .answers("GET", DESCRIPTION, &description(&practice.there));
    practice.visitor.press("Sign in elsewhere").await;
    practice.is_sent_there();
    let claims = practice.claims();
    assert_eq!(practice.comes_back_as(&claims).await, "/people?view=all");
}

#[tokio::test]
async fn an_address_too_long_to_be_kept_keeps_nobody_out() {
    let mut practice = Practice::new().await;
    let next = format!("/people?q={}", "x".repeat(20_000));
    let start = format!("/auth/start?next={next}");
    practice.begins(&start).await;
    let claims = practice.claims();
    assert_eq!(practice.comes_back_as(&claims).await, "/people");

    // While nobody answers there, the page for signing in has it in its own address, and the next attempt goes on.
    practice.there.is_silent("GET", DESCRIPTION);
    practice.visitor = practice.server.visitor();
    practice.visitor.open(&start).await;
    let page = practice.visitor.address();
    assert!(page.starts_with("/sign-in?next=%2Fpeople%3Fq%3Dxxx"));
    assert!(page.ends_with("xxx&reason=unreachable"));
    practice
        .there
        .answers("GET", DESCRIPTION, &description(&practice.there));
    practice.visitor.press("Sign in elsewhere").await;
    practice.is_sent_there();
    let claims = practice.claims();
    assert_eq!(practice.comes_back_as(&claims).await, "/people");
}

#[tokio::test]
async fn only_the_browser_that_has_begun_a_sign_in_can_end_it() {
    let mut practice = Practice::new().await;
    practice.begins("/auth/start").await;
    let state = practice.asked["state"].clone();
    // Somebody sends their own link to somebody else, who would work in the wrong account from then on.
    practice.visitor = practice.server.visitor();
    assert_eq!(
        practice
            .follows(&format!("code={CODE}&state={state}"))
            .await,
        FAILED
    );
    assert_eq!(
        practice.why(),
        "this browser has not begun one, or its cookie was changed"
    );
    practice
        .visitor
        .plant("__Host-test_oidc_flow", "1bWFkZSB1cA");
    assert_eq!(
        practice
            .follows(&format!("code={CODE}&state={state}"))
            .await,
        FAILED
    );
    assert_eq!(
        practice.why(),
        "this browser has not begun one, or its cookie was changed"
    );
    for query in [
        format!("code={CODE}&state=made-up"),
        format!("code={CODE}"),
        format!("state={state}"),
        String::new(),
    ] {
        practice.begins("/auth/start").await;
        let query = query.replace(&state, &practice.asked["state"]);
        assert_eq!(practice.follows(&query).await, FAILED, "{query}");
        assert_eq!(
            practice.why(),
            "the answer belongs to another sign-in",
            "{query}"
        );
        // The cookie is gone, so the right number does not help any more.
        let right = format!("code={CODE}&state={}", practice.asked["state"]);
        assert_eq!(practice.follows(&right).await, FAILED);
    }
    assert!(!practice.has_spent_the_code());
    practice.visitor.open("/people").await;
    practice.visitor.find(Role::Heading.named("Sign in"));
}

#[tokio::test]
async fn whoever_takes_longer_than_ten_minutes_begins_anew() {
    let mut practice = Practice::new().await;
    practice.begins("/auth/start").await;
    // A browser throws the cookie away by itself after ten minutes. This one has kept it.
    let cookies = practice.visitor.cookies();
    practice.server.passes(SignedDuration::from_mins(10));
    for (name, value) in &cookies {
        practice.visitor.plant(name, value);
    }
    let claims = practice.claims();
    assert_eq!(practice.comes_back_as(&claims).await, "/people");

    let mut practice = Practice::new().await;
    practice.begins("/auth/start").await;
    let cookies = practice.visitor.cookies();
    practice
        .server
        .passes(SignedDuration::from_mins(10) + SignedDuration::from_millis(1));
    for (name, value) in &cookies {
        practice.visitor.plant(name, value);
    }
    let claims = practice.claims();
    assert_eq!(practice.comes_back_as(&claims).await, FAILED);
    assert_eq!(practice.why(), "it took longer than ten minutes");
    assert!(!practice.has_spent_the_code());
}

#[tokio::test]
async fn the_log_says_what_the_sign_in_server_refused_and_repeats_nothing_else() {
    for (error, why) in [
        ("access_denied", "the sign-in server answered access_denied"),
        ("Call+0123+now", "the sign-in server answered an error"),
        ("%0Asigned+in", "the sign-in server answered an error"),
    ] {
        let mut practice = Practice::new().await;
        practice.begins("/auth/start").await;
        // The code is there as well, and is not spent.
        let query = format!(
            "error={error}&code={CODE}&state={}",
            practice.asked["state"]
        );
        assert_eq!(practice.follows(&query).await, FAILED);
        assert_eq!(practice.why(), why);
        assert!(!practice.has_spent_the_code());
    }
}

#[tokio::test]
async fn an_id_token_has_to_be_made_for_this_sign_in() {
    let mut practice = Practice::new().await;
    let now = practice.server.now().as_second();
    for (name, value, why) in [
        (
            "iss",
            json!("https://id.example.org"),
            "the id token is for another issuer",
        ),
        ("iss", Value::Null, "the id token is for another issuer"),
        (
            "aud",
            json!("another-app"),
            "the id token is for another application",
        ),
        (
            "aud",
            json!(["another-app"]),
            "the id token is for another application",
        ),
        (
            "aud",
            Value::Null,
            "the id token is for another application",
        ),
        (
            "azp",
            json!("another-app"),
            "the id token is for another application",
        ),
        (
            "nonce",
            json!("made-up"),
            "the id token is for another sign-in",
        ),
        ("nonce", json!(42), "the id token is for another sign-in"),
        ("nonce", Value::Null, "the id token is for another sign-in"),
        (
            "exp",
            json!(now - 60),
            "the id token is for a time that is over",
        ),
        (
            "exp",
            json!("tomorrow"),
            "the id token is for a time that is over",
        ),
        (
            "exp",
            Value::Null,
            "the id token is for a time that is over",
        ),
        (
            "sub",
            json!(""),
            "the id token does not say who it is about",
        ),
        (
            "sub",
            Value::Null,
            "the id token does not say who it is about",
        ),
    ] {
        practice.begins("/auth/start").await;
        let mut claims = practice.claims();
        claims[name] = value.clone();
        assert_eq!(
            practice.comes_back_as(&claims).await,
            FAILED,
            "{name}: {value}"
        );
        assert_eq!(practice.why(), why, "{name}: {value}");
    }
    for (name, value) in [
        ("iss", json!(format!("{}/", practice.there.address()))),
        ("aud", json!(["another-app", "openrunic-web"])),
        ("azp", json!("openrunic-web")),
        // The clocks of two servers are never quite the same.
        ("exp", json!(now - 59)),
    ] {
        practice.begins("/auth/start").await;
        let mut claims = practice.claims();
        claims[name] = value.clone();
        assert_eq!(
            practice.comes_back_as(&claims).await,
            "/people",
            "{name}: {value}"
        );
        // Whoever is signed in begins the next one as somebody who is not.
        practice.visitor = practice.server.visitor();
    }
}

#[tokio::test]
async fn an_answer_that_cannot_be_read_lets_nobody_in() {
    let mut practice = Practice::new().await;
    practice.begins("/auth/start").await;
    let good = id_token(&practice.claims().to_string());
    let unreadable = "the id token cannot be read";
    let answers = [
        (
            json!({ "access_token": ACCESS, "id_token": "a.b" }),
            unreadable,
        ),
        (
            json!({ "access_token": ACCESS, "id_token": format!("{good}.d") }),
            unreadable,
        ),
        (
            json!({ "access_token": ACCESS, "id_token": "a.!!!.c" }),
            unreadable,
        ),
        (
            json!({ "access_token": ACCESS, "id_token": id_token("not json") }),
            unreadable,
        ),
        (
            json!({ "access_token": ACCESS, "id_token": id_token("42") }),
            unreadable,
        ),
        // Without an id token nobody knows for whom the access token was made.
        (
            json!({ "access_token": ACCESS }),
            "its answer to the code cannot be read",
        ),
        (
            json!({ "id_token": good }),
            "its answer to the code cannot be read",
        ),
        (json!("made up"), "its answer to the code cannot be read"),
    ];
    for (place, (answer, why)) in answers.into_iter().enumerate() {
        practice.begins("/auth/start").await;
        let address = practice.comes_back(&answer).await;
        assert_eq!(address, FAILED, "answer {place}");
        assert_eq!(practice.why(), why, "answer {place}");
    }
    practice.begins("/auth/start").await;
    let claims = practice.claims();
    let tokens = json!({ "access_token": "", "id_token": id_token(&claims.to_string()) });
    assert_eq!(practice.comes_back(&tokens).await, FAILED);
    assert_eq!(practice.why(), "there is no access token");
    // More than a browser keeps. Without a word it would throw the session away and ask to sign in again.
    practice.begins("/auth/start").await;
    let claims = practice.claims();
    let long = "x".repeat(20_000);
    let tokens = json!({ "access_token": long, "id_token": id_token(&claims.to_string()) });
    assert_eq!(practice.comes_back(&tokens).await, FAILED);
    assert_eq!(
        practice.why(),
        "the access token is longer than a browser keeps"
    );
}

#[tokio::test]
async fn a_code_that_is_not_taken_lets_nobody_in() {
    let mut practice = Practice::new().await;
    practice.begins("/auth/start").await;
    let query = format!("code={CODE}&state={}", practice.asked["state"]);
    practice
        .there
        .says("POST", TOKEN, 400, &json!({ "error": "invalid_grant" }));
    assert_eq!(practice.follows(&query).await, FAILED);
    assert_eq!(
        practice.why(),
        "it sent the status 400 instead of its answer to the code"
    );
    practice.begins("/auth/start").await;
    let query = format!("code={CODE}&state={}", practice.asked["state"]);
    practice.there.is_silent("POST", TOKEN);
    assert_eq!(practice.follows(&query).await, UNREACHABLE);
    let why = practice.why();
    assert!(
        why.starts_with("it did not send its answer to the code: "),
        "{why}"
    );
}

/// What came so far is no answer, and whoever runs this server needs to know that it was the connection.
#[tokio::test]
async fn an_answer_of_the_sign_in_server_that_breaks_off_is_none() {
    let there = says("HTTP/1.1 200 OK\r\nContent-Length: 900\r\n\r\n{\"issuer\":".to_owned());
    let settings = [
        ("OIDC_ISSUER", there.as_str()),
        ("OIDC_CLIENT_ID", "openrunic-web"),
        ("OIDC_REDIRECT_URI", BACK),
    ];
    let server = Server::with(app(), &settings);
    let mut visitor = server.visitor();
    visitor.open("/auth/start").await;
    assert_eq!(
        (visitor.address(), visitor.elsewhere()),
        (UNREACHABLE, None)
    );
    let log = server.log();
    assert!(
        log[0].contains("it did not send its description: "),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_sign_in_server_that_does_not_describe_itself_is_not_used() {
    let without = |there: &StandIn, name: &str| {
        let mut said = description(there);
        said.as_object_mut().unwrap().remove(name);
        said
    };
    let unreadable = "its description cannot be read";
    let without_https = "its description has an address without https";
    let descriptions = [
        (None, "it did not send its description: "),
        (
            Some(("status", json!(500))),
            "it sent the status 500 instead of its description",
        ),
        (
            Some(("without", json!("authorization_endpoint"))),
            unreadable,
        ),
        (Some(("without", json!("token_endpoint"))), unreadable),
        (Some(("all", json!("made up"))), unreadable),
        (
            Some(("issuer", json!("https://id.example.org"))),
            "the description is one of another issuer",
        ),
        // The other method sends the secret itself through the browser.
        (
            Some(("code_challenge_methods_supported", json!(["plain"]))),
            "it does not support the code challenge method S256",
        ),
        // The code and the secret go to the one, and whoever signs in goes to the other.
        (
            Some(("token_endpoint", json!("http://id.example.org/token"))),
            without_https,
        ),
        (
            Some((
                "authorization_endpoint",
                json!("http://id.example.org/authorize"),
            )),
            without_https,
        ),
    ];
    for (place, (change, why)) in descriptions.into_iter().enumerate() {
        let mut practice = Practice::new().await;
        practice.begins("/auth/start").await;
        let there = practice.there.clone();
        match &change {
            None => there.is_silent("GET", DESCRIPTION),
            Some(("status", status)) => {
                let status = u16::try_from(status.as_u64().unwrap()).unwrap();
                there.says("GET", DESCRIPTION, status, &json!({}));
            }
            Some(("without", name)) => {
                there.answers("GET", DESCRIPTION, &without(&there, name.as_str().unwrap()));
            }
            Some(("all", all)) => there.answers("GET", DESCRIPTION, all),
            Some((name, value)) => {
                let mut said = description(&there);
                said[*name] = value.clone();
                there.answers("GET", DESCRIPTION, &said);
            }
        }
        let arrives_at = match &change {
            None | Some(("status", _)) => UNREACHABLE,
            Some(_) => FAILED,
        };
        // On the way back it is asked once more, and gets no code when it is not what it was.
        let query = format!("code={CODE}&state={}", practice.asked["state"]);
        assert_eq!(
            practice.follows(&query).await,
            arrives_at,
            "description {place}"
        );
        assert!(practice.why().starts_with(why), "description {place}");
        assert!(!practice.has_spent_the_code(), "description {place}");
        practice.visitor.open("/auth/start").await;
        assert_eq!(
            (practice.visitor.address(), practice.visitor.elsewhere()),
            (arrives_at, None),
            "description {place}"
        );
        assert!(practice.why().starts_with(why), "description {place}");
    }
    // One that does not say which methods it knows is an older one that knows this one.
    let mut practice = Practice::new().await;
    let there = practice.there.clone();
    there.answers(
        "GET",
        DESCRIPTION,
        &without(&there, "code_challenge_methods_supported"),
    );
    practice.begins("/auth/start").await;
}

#[tokio::test]
async fn the_name_is_the_one_that_the_sign_in_server_gives() {
    let mut practice = Practice::new().await;
    for (claims, name) in [
        (
            json!({ "preferred_username": "alex", "email": "alex@example.org" }),
            "Dr. Alex Example",
        ),
        (
            json!({ "name": "", "preferred_username": "alex", "email": "alex@example.org" }),
            "alex",
        ),
        (
            json!({ "name": null, "email": "alex@example.org" }),
            "alex@example.org",
        ),
        (json!({ "name": null }), "u-7"),
    ] {
        practice.visitor = practice.server.visitor();
        practice.begins("/auth/start").await;
        let mut all = practice.claims();
        for (name, value) in claims.as_object().unwrap() {
            all[name] = value.clone();
        }
        assert_eq!(practice.comes_back_as(&all).await, "/people", "{claims}");
        practice.visitor.open("/people").await;
        let said = practice.visitor.text();
        assert!(
            said.ends_with(&format!("Signed in as {name}")),
            "{claims}: {said}"
        );
    }
}

#[tokio::test]
async fn where_there_is_no_sign_in_server_nobody_is_sent_to_one() {
    for (settings, why) in [
        (vec![("OIDC_ISSUER", "")], "no sign-in server is set up"),
        (
            vec![("OIDC_CLIENT_ID", "   ")],
            "no sign-in server is set up",
        ),
        (
            vec![("OIDC_REDIRECT_URI", "")],
            "no sign-in server is set up",
        ),
    ] {
        let mut practice = Practice::with(&settings).await;
        practice.visitor.open("/sign-in").await;
        practice
            .visitor
            .finds_no(Role::Link.named("Sign in elsewhere"));
        practice.visitor.open("/auth/start").await;
        assert_eq!(
            (practice.visitor.address(), practice.visitor.elsewhere()),
            (FAILED, None)
        );
        assert_eq!(practice.why(), why);
        let request = Request::get(format!("/auth/callback?code={CODE}&state=made-up"));
        let answer = practice
            .visitor
            .send(request.body(String::new()).unwrap())
            .await;
        assert_eq!(
            (answer.status().as_u16(), &answer.headers()["location"]),
            (303, &FAILED.parse().unwrap())
        );
        assert_eq!(practice.why(), why);
        assert!(practice.there.asked().is_empty());
    }
}
