//! What the banner at the top of every page asks, and whatever else watches over the installation.

use std::net::TcpListener;

use axum::http::Request;
use openrunic_app_core::testing::{Server, StandIn};
use serde_json::json;
use tokio::time::{Duration, Instant};

use crate::support::app;

/// What the server says about itself and the API.
async fn health(api: &str) -> (u16, String) {
    said_by(&Server::with(app(), &[("OPENRUNIC_API_INTERNAL_URL", api)])).await
}

async fn said_by(server: &Server) -> (u16, String) {
    let request = Request::get("/api/health").body(String::new()).unwrap();
    let answer = server.visitor().send(request).await;
    // An answer that somebody keeps would say that all is well long after it is not.
    assert_eq!(answer.headers()["cache-control"], "no-store");
    assert_eq!(answer.headers()["content-type"], "application/json");
    (
        answer.status().as_u16(),
        String::from_utf8(answer.into_body()).unwrap(),
    )
}

#[tokio::test]
async fn it_is_well_when_the_api_can_answer() {
    let api = StandIn::start().await;
    api.answers(
        "GET",
        "/readyz",
        &json!({ "status": "ready", "database": "db.internal:5432" }),
    );
    // Not every address ends the same way, and two slashes would be another address.
    for address in [api.address().to_owned(), format!("{}/", api.address())] {
        assert_eq!(
            health(&address).await,
            (200, r#"{"status":"ok"}"#.to_owned())
        );
    }
    let asked = api.asked();
    // Whether it can answer, and not only whether it runs. And nobody is there whose token could be sent.
    assert!(
        asked
            .iter()
            .all(|asked| asked.address == "/readyz" && asked.token.is_none()),
        "it asks for something else, or with a token"
    );
    assert_eq!(asked.len(), 2);
}

#[tokio::test]
async fn an_api_that_cannot_answer_is_told_apart_from_one_that_is_gone() {
    let api = StandIn::start().await;
    let detail = "connection to db.internal:5432 refused for user openrunic";
    api.says("GET", "/readyz", 503, &json!({ "detail": detail }));
    // Everybody may ask, so the answer says what is wrong and not where.
    assert_eq!(
        health(api.address()).await,
        (503, r#"{"status":"degraded","api":503}"#.to_owned())
    );
    api.is_silent("GET", "/readyz");
    assert_eq!(
        health(api.address()).await,
        (502, r#"{"status":"unreachable"}"#.to_owned())
    );
    let nobody = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let address = format!("http://{nobody}");
    let server = Server::with(app(), &[("OPENRUNIC_API_INTERNAL_URL", &address)]);
    assert_eq!(
        said_by(&server).await,
        (502, r#"{"status":"unreachable"}"#.to_owned())
    );
    // Whoever looks after the server reads there what the answer does not say.
    let log = server.log();
    let refused = "the API did not answer /readyz: Connection refused";
    assert!(log[0].starts_with(refused), "{log:?}");
}

/// The clock of this test goes on by itself whenever nobody has anything to do but wait.
#[tokio::test(start_paused = true)]
async fn an_api_that_never_answers_keeps_nobody_waiting() {
    // It takes the connection, and that is all.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let begun = Instant::now();
    assert_eq!(
        health(&address).await,
        (502, r#"{"status":"unreachable"}"#.to_owned())
    );
    let took = begun.elapsed();
    assert!(
        (Duration::from_secs(4)..Duration::from_secs(5)).contains(&took),
        "{took:?}"
    );
}
