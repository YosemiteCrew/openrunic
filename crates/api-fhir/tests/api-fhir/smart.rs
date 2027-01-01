//! How a program is told where somebody signs in.

use std::sync::Arc;

use openrunic_api_core::{
    axum::{body::Body, http::Request},
    settings::{Launch, Settings, Variables},
    testing::Demo,
};
use openrunic_api_fhir::{Installation, path, routes, smart::SmartConfiguration};

use crate::support::demo;

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// The practice has no place to sign in, so no program is sent to one.
#[tokio::test]
async fn an_installation_without_a_place_to_sign_in_promises_none() {
    let demo = demo().await;
    let answer = demo.stranger().get(path::SMART_CONFIGURATION).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.header("content-type"), "application/json");
    assert_eq!(answer.header("cache-control"), "public, max-age=300");
    let expected = SmartConfiguration {
        issuer: "/fhir".to_owned(),
        authorization_endpoint: None,
        token_endpoint: None,
        capabilities: words(&["permission-patient", "permission-user"]),
        // Anything weaker would let a program accept what somebody else was given.
        code_challenge_methods_supported: words(&["S256"]),
        grant_types_supported: words(&["authorization_code"]),
        scopes_supported: words(&[
            "openid",
            "fhirUser",
            "launch/patient",
            "patient/*.read",
            "user/*.read",
            "user/*.write",
        ]),
        response_types_supported: words(&["code"]),
    };
    assert_eq!(answer.json::<SmartConfiguration>().unwrap(), expected);
    assert!(!answer.text().contains("endpoint"), "{}", answer.text());
}

#[tokio::test]
async fn an_installation_with_a_place_to_sign_in_names_it() {
    let launch = Launch {
        authorization_endpoint: "https://sign-in.example.org/authorize".to_owned(),
        token_endpoint: "https://sign-in.example.org/token".to_owned(),
    };
    let installation = Installation {
        launch: Some(launch.clone()),
        base: None,
    };
    let equip = |server: openrunic_api_core::Server| server.with(Arc::new(installation));
    let demo = Demo::with(routes(), equip).await.unwrap();
    let request = Request::get(path::SMART_CONFIGURATION).header("host", "fhir.example.org");
    let answer = demo
        .stranger()
        .send(request.body(Body::empty()).unwrap())
        .await;
    let read: SmartConfiguration = answer.json().unwrap();
    assert_eq!(read.issuer, "http://fhir.example.org/fhir");
    assert_eq!(
        read.authorization_endpoint,
        Some(launch.authorization_endpoint)
    );
    assert_eq!(read.token_endpoint, Some(launch.token_endpoint));
    // Starting from within the record is something else, which this server cannot do.
    let expected = words(&[
        "launch-standalone",
        "client-public",
        "context-standalone-patient",
        "permission-patient",
        "permission-user",
    ]);
    assert_eq!(read.capabilities, expected);
}

/// Whoever starts the server and forgets to say what it is would have it promise the wrong thing.
#[tokio::test]
async fn a_server_that_was_not_told_what_it_is_does_not_answer() {
    let demo = Demo::new(routes()).await.unwrap();
    let answer = demo.stranger().get(path::SMART_CONFIGURATION).await;
    assert_eq!(answer.status, 500);
    let answer = demo.signed_in_as("clinician").get("/fhir/Patient").await;
    assert_eq!(answer.status, 500);
}

#[test]
fn an_installation_is_what_the_settings_say() {
    let settings = |variables: &'static [(&str, &str)]| {
        let read = |name: &str| {
            let mut variables = variables.iter();
            let found = variables.find(|(known, _)| *known == name);
            found.map(|(_, value)| (*value).to_owned())
        };
        let mut variables = Variables::new(read);
        let settings = Settings::read(&mut variables);
        variables.finish().unwrap();
        settings
    };
    let installation = Installation::from(&settings(&[
        ("DATABASE_URL", "postgres://example.invalid/practice"),
        ("OPENRUNIC_AUTH_MODE", "demo-tokens"),
        ("OPENRUNIC_FHIR_BASE_URL", "https://forms.example.org/fhir/"),
    ]));
    let expected = Installation {
        launch: None,
        base: Some("https://forms.example.org/fhir".to_owned()),
    };
    assert_eq!(installation, expected);
}
