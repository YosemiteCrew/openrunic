//! The client that speaks HTTP, against something that listens and answers what a test tells it to.

use std::time::Duration;

use openrunic_agent_tools::{
    ApiClient, Credential, Error, HttpApi, Method, Request,
    testing::{self, PRACTICE},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::Instant,
};

/// Asks an API at this address as the clinician.
async fn ask(address: &str, request: Request) -> Result<Value, Error> {
    let api = HttpApi::new(address)?;
    let credential = Credential::new("Bearer caller-token");
    api.call(request, &testing::principal(), &credential).await
}

fn patients() -> Request {
    let query = vec![
        ("q", "Testina & Pat=ientsson".to_owned()),
        ("pageSize", "25".to_owned()),
    ];
    Request::get("/bff/v0/patients", query)
}

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    (listener, address)
}

/// Reads one request, headers and body, in lower case but for the first line and the body.
async fn request(stream: &mut TcpStream) -> (String, Vec<String>, String) {
    let mut bytes = Vec::new();
    loop {
        let text = String::from_utf8(bytes.clone()).unwrap();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let mut lines = head.lines();
            let first = lines.next().unwrap().to_owned();
            let headers: Vec<_> = lines.map(str::to_ascii_lowercase).collect();
            let length = headers
                .iter()
                .find_map(|header| header.strip_prefix("content-length: "))
                .map_or(0, |length| length.parse().unwrap());
            if body.len() == length {
                return (first, headers, body.to_owned());
            }
        }
        assert_ne!(stream.read_buf(&mut bytes).await.unwrap(), 0);
    }
}

/// Answers one request and says what it was. If nobody asks, the test fails and does not hang.
async fn answer(listener: TcpListener, answer: String) -> (String, Vec<String>, String) {
    let somebody = tokio::time::timeout(Duration::from_secs(30), listener.accept());
    let (mut stream, _) = somebody.await.unwrap().unwrap();
    let asked = request(&mut stream).await;
    stream.write_all(answer.as_bytes()).await.unwrap();
    asked
}

fn response(status: &str, body: &str) -> String {
    let length = body.len();
    format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}")
}

#[tokio::test]
async fn a_request_carries_the_persons_own_credential_and_their_practice() {
    let (listener, address) = listen().await;
    let (answered, (first, headers, body)) = tokio::join!(
        ask(&address, patients()),
        answer(listener, response("200 OK", r#"{"data":[]}"#))
    );
    assert_eq!(answered.unwrap(), json!({ "data": [] }));
    assert_eq!(
        first,
        "GET /bff/v0/patients?q=Testina+%26+Pat%3Dientsson&pageSize=25 HTTP/1.1"
    );
    let is_sent = |header: &str| headers.iter().any(|sent| sent == header);
    assert!(is_sent("authorization: bearer caller-token"));
    assert!(is_sent(&format!("x-openrunic-tenant: {PRACTICE}")));
    assert!(is_sent("accept: application/json"));
    assert!(!headers.iter().any(|sent| sent.starts_with("content-type")));
    assert_eq!(body, "");
}

#[tokio::test]
async fn an_address_may_have_a_path_and_any_slashes_at_its_end() {
    for (end, path) in [
        ("", ""),
        ("/", ""),
        ("////", ""),
        ("/fhir", "/fhir"),
        ("//a//b//", "//a//b"),
    ] {
        let (listener, address) = listen().await;
        let address = format!("{address}{end}");
        let request = Request::get("/bff/v0/patients", Vec::new());
        let (answered, (first, ..)) = tokio::join!(
            ask(&address, request),
            answer(listener, response("200 OK", "[]"))
        );
        assert_eq!(answered.unwrap(), json!([]));
        assert_eq!(first, format!("GET {path}/bff/v0/patients HTTP/1.1"));
    }
}

#[tokio::test]
async fn nothing_follows_a_path_without_a_query() {
    let (listener, address) = listen().await;
    let request = Request::get("/bff/v0/patients", Vec::new());
    let (answered, (first, ..)) = tokio::join!(
        ask(&address, request),
        answer(listener, response("200 OK", "[]"))
    );
    assert_eq!(answered.unwrap(), json!([]));
    assert_eq!(first, "GET /bff/v0/patients HTTP/1.1");
}

#[tokio::test]
async fn what_is_sent_along_is_json_and_says_so() {
    for (method, name) in [(Method::Post, "POST"), (Method::Patch, "PATCH")] {
        let (listener, address) = listen().await;
        let request = Request {
            method,
            path: "/bff/v0/appointments".to_owned(),
            query: Vec::new(),
            body: Some(json!({ "durationMinutes": 20 })),
        };
        let (answered, (first, headers, body)) = tokio::join!(
            ask(&address, request),
            answer(listener, response("201 Created", "{}"))
        );
        assert_eq!(answered.unwrap(), json!({}));
        assert_eq!(first, format!("{name} /bff/v0/appointments HTTP/1.1"));
        assert!(headers.contains(&"content-type: application/json".to_owned()));
        assert_eq!(body, r#"{"durationMinutes":20}"#);
    }
}

#[tokio::test]
async fn a_refusal_says_the_status_and_nothing_the_api_wrote_about_it() {
    let problem = r#"{"detail":"patient Testina Patientsson"}"#;
    for (method, name) in [
        (Method::Get, "GET"),
        (Method::Post, "POST"),
        (Method::Patch, "PATCH"),
    ] {
        let (listener, address) = listen().await;
        let request = Request {
            method,
            ..patients()
        };
        let (answered, _) = tokio::join!(
            ask(&address, request),
            answer(listener, response("403 Forbidden", problem))
        );
        let error = answered.unwrap_err();
        assert!(matches!(error, Error::Refused { status: 403, .. }));
        assert_eq!(error.code(), "AGENT_TOOL_FAILED");
        assert!(!error.ends_turn());
        assert_eq!(
            error.to_string(),
            format!("The openrunic API answered 403 for {name} /bff/v0/patients.")
        );
        assert!(std::error::Error::source(&error).is_none());
    }
}

/// What is said about an API that could not be asked: which one, and why, without what was asked.
fn assert_unreachable(answered: Result<Value, Error>, address: &str) {
    let error = answered.unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_FAILED");
    assert_eq!(
        error.to_string(),
        format!("The openrunic API at {address} could not be reached.")
    );
    let cause = std::error::Error::source(&error).unwrap().to_string();
    assert!(!cause.contains("Testina"), "{cause}");
}

#[tokio::test]
async fn an_api_that_is_not_there_is_named() {
    let (listener, address) = listen().await;
    drop(listener);
    assert_unreachable(ask(&address, patients()).await, &address);
    // The same for something that is no address at all.
    for (written, named) in [("nowhere", "nowhere"), ("", ""), ("////", "")] {
        assert_unreachable(ask(written, patients()).await, named);
    }
}

#[tokio::test]
async fn an_answer_that_stops_half_way_is_no_answer() {
    let (listener, address) = listen().await;
    let half = "HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n{\"data\":[]}".to_owned();
    let (answered, _) = tokio::join!(ask(&address, patients()), answer(listener, half));
    assert_unreachable(answered, &address);
}

#[tokio::test]
async fn an_answer_that_is_not_json_is_refused_and_not_guessed_at() {
    let (listener, address) = listen().await;
    let (answered, _) = tokio::join!(
        ask(&address, patients()),
        answer(listener, response("200 OK", "<html>"))
    );
    let error = answered.unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
    assert_eq!(error.to_string(), "The API response was not valid JSON.");
    assert!(std::error::Error::source(&error).is_some());
}

#[tokio::test(start_paused = true)]
async fn an_api_that_says_nothing_is_given_up_after_fifteen_seconds() {
    let (listener, address) = listen().await;
    let started = Instant::now();
    let answered = ask(&address, patients()).await;
    assert_unreachable(answered, &address);
    assert_eq!(started.elapsed().as_secs(), 15);
    drop(listener);
}

#[tokio::test]
async fn a_question_that_is_dropped_is_not_left_open() {
    let (listener, address) = listen().await;
    let call = ask(&address, patients());
    let served = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        request(&mut stream).await;
        stream
    };
    let mut stream = tokio::select! {
        _ = call => panic!("nobody answered"),
        stream = served => stream,
    };
    // The call is gone, and the API sees that nobody waits any more.
    let mut rest = Vec::new();
    let end = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut rest));
    assert_eq!(end.await.unwrap().unwrap(), 0);
}

#[tokio::test]
async fn another_address_the_api_points_at_is_not_asked() {
    let (listener, address) = listen().await;
    let (elsewhere, other_address) = listen().await;
    let redirect = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nlocation: {other_address}/x\r\ncontent-length: 0\r\n\r\n"
    );
    let request = Request {
        method: Method::Post,
        body: Some(json!({ "name": "Testina" })),
        ..patients()
    };
    let answered = tokio::select! {
        (answered, _) = async { tokio::join!(ask(&address, request), answer(listener, redirect)) } => answered,
        asked = answer(elsewhere, response("200 OK", "{}")) => panic!("{asked:?}"),
    };
    assert_eq!(
        answered.unwrap_err().to_string(),
        "The openrunic API answered 307 for POST /bff/v0/patients."
    );
}

#[tokio::test]
async fn an_address_that_asks_for_encryption_is_not_asked_without() {
    let (listener, address) = listen().await;
    let address = address.replace("http:", "https:");
    let served = async {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut start = [0; 3];
        stream.read_exact(&mut start).await.unwrap();
        start
    };
    let (answered, start) = tokio::join!(ask(&address, patients()), served);
    assert_unreachable(answered, &address);
    // How a TLS connection begins, and nothing of the request.
    assert_eq!(start, [0x16, 0x03, 0x01]);
}

#[test]
fn only_a_refusal_says_that_nothing_was_done() {
    let refused = |status| Error::Refused {
        status,
        method: Method::Post,
        path: "/bff/v0/appointments".to_owned(),
    };
    let not_json = serde_json::from_str::<Value>("<html>").unwrap_err();
    for (error, may_have_been_done) in [
        (refused(307), false),
        (refused(403), false),
        (refused(409), false),
        (refused(499), false),
        (refused(500), true),
        (refused(504), true),
        (Error::NotJson(not_json), true),
        (
            Error::Unreachable("this server".to_owned(), "it took too long".into()),
            true,
        ),
        // These are said before anybody is asked.
        (Error::Arguments("appointments.propose"), false),
        (Error::Failed("There is no such time.".to_owned()), false),
    ] {
        assert_eq!(error.may_have_been_done(), may_have_been_done, "{error}");
    }
}

#[test]
fn a_credential_does_not_print() {
    let shown = format!("{:?}", Credential::new("Bearer caller-token"));
    assert_eq!(shown, "Credential");
}
