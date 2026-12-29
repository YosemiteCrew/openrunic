//! The microphone, the voice, and whether there is an assistant at all.

use std::net::TcpListener;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::Request;
use axum::routing::{get, post};
use maud::html;
use openrunic_api_assistant::path::{REALTIME_SESSIONS, TOOLS};
use openrunic_api_assistant::tools::DictationAnswer;
use openrunic_app_core::testing::{self, Server, StandIn};
use openrunic_app_core::{Answer, Page, Visit, Voice};
use openrunic_assistant_panel::{
    Dictation, DictationWords, ReadAloud, ReadAloudWords, configured, host, pass,
};
use serde_json::{Value, json};

const ENDPOINT: &str = "https://voice.example.org/v1/listen";

fn service(turns: &str) -> DictationAnswer {
    let service = json!({
        "endpoint": ENDPOINT,
        "agreement": "BAA-2026-04",
        "languages": ["en-GB", "es"],
        "turnDetection": turns,
    });
    serde_json::from_value(service).unwrap()
}

fn dictation(service: Option<&DictationAnswer>) -> String {
    let words = DictationWords {
        speak: "Speak",
        stop: "Stop",
        hint: "Your device does it.",
        ..DictationWords::default()
    };
    let control = Dictation {
        field: "question",
        record: "patient-1",
        service,
        pass: "/pass",
        class: "voice",
        text: "small",
        words,
    };
    html! { (control) }.into_string()
}

fn read_aloud(service: Option<&Voice>, text: &str) -> String {
    let words = ReadAloudWords {
        label: "Read answers aloud",
        hint: "What is on the screen.",
        stop: "Stop reading",
        ..ReadAloudWords::default()
    };
    let control = ReadAloud {
        record: "patient-1",
        service,
        class: "voice",
        text,
        words,
    };
    html! { (control) }.into_string()
}

fn has(html: &str, parts: &[&str]) {
    for part in parts {
        assert!(html.contains(part), "{part} is not in {html}");
    }
}

#[test]
fn without_a_service_the_device_writes_down_what_somebody_says() {
    let html = dictation(None);
    has(
        &html,
        &[
            "<div class=\"voice\" data-dictate=\"#question\" data-for=\"patient-1\" hidden",
            "data-hint=\"Your device does it.\"",
            "<div class=\"voice-live\">",
            "data-part=\"start\"",
            "data-part=\"stop\"",
            "<output class=\"small voice-status\" data-part=\"status\">",
            "<p class=\"small voice-heard\" data-part=\"heard\" hidden>",
            "<p class=\"small voice-note\" data-part=\"note\">",
        ],
    );
    for name in [
        "data-service=",
        "data-agreement=",
        "data-languages=",
        "data-turns=",
        "data-mint=",
    ] {
        assert!(!html.contains(name), "{name} in {html}");
    }
}

#[test]
fn a_service_is_named_with_its_agreement_and_its_languages() {
    for turns in ["server", "manual"] {
        has(
            &dictation(Some(&service(turns))),
            &[
                &format!("data-service=\"{ENDPOINT}\""),
                "data-agreement=\"BAA-2026-04\"",
                "data-languages=\"en-GB,es\"",
                &format!("data-turns=\"{turns}\""),
                "data-mint=\"/pass\"",
            ],
        );
    }
}

#[test]
fn the_voice_reads_from_the_conversation() {
    let html = read_aloud(None, "");
    has(
        &html,
        &[
            "<div class=\"voice\" data-read-aloud=\"#assistant-turns\" data-for=\"patient-1\" hidden",
            "data-part=\"switch\"",
            "Read answers aloud",
            "What is on the screen.",
            "<p class=\"voice-note\" data-part=\"note\" hidden>",
            "<output class=\"voice-status\" data-part=\"status\">",
            "Stop reading",
        ],
    );
    // Nobody is read to who has not asked for it.
    assert!(!html.contains("checked"), "{html}");
    assert!(!html.contains("data-service"), "{html}");
    let service = Voice {
        endpoint: "https://voice.example.org/read".to_owned(),
        agreement: "BAA-2026-05".to_owned(),
        languages: vec!["en".to_owned()],
    };
    has(
        &read_aloud(Some(&service), "small"),
        &[
            "data-service=\"https://voice.example.org/read\"",
            "data-agreement=\"BAA-2026-05\"",
            "data-languages=\"en\"",
            "<p class=\"small voice-note\"",
        ],
    );
}

#[test]
fn a_service_is_called_by_its_host() {
    for (endpoint, name) in [
        (ENDPOINT, "voice.example.org"),
        ("https://voice.example.org", "voice.example.org"),
        ("https://voice.example.org?a=b", "voice.example.org"),
        ("http://127.0.0.1:8080/", "127.0.0.1:8080"),
        ("voice.example.org/v1", "voice.example.org"),
    ] {
        assert_eq!(host(endpoint), name);
    }
}

#[tokio::test]
async fn the_service_gets_a_language_and_nothing_about_anybody() {
    let api = StandIn::start().await;
    api.answers(
        "POST",
        REALTIME_SESSIONS,
        &json!({
            "endpoint": ENDPOINT,
            "credential": "only once",
            "expiresAt": "2026-08-12T10:21:00Z",
            "language": "en-GB",
            "turnDetection": "server",
            "agreement": "BAA-2026-04",
        }),
    );
    let server = Server::new(testing::app(Router::new().route("/pass", post(pass))), &api);
    let mut visitor = server.signed_in("clinician");
    let mut wants = async |body: &str| {
        let request = Request::post("/pass")
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded");
        let answer = visitor.send(request.body(body.to_owned()).unwrap()).await;
        (
            answer.status().as_u16(),
            String::from_utf8(answer.into_body()).unwrap(),
        )
    };
    // There is no field for anything else.
    let (status, _) = wants("language=en-GB&chartPatientId=somebody").await;
    assert_eq!((status, api.asked().len()), (400, 0));
    let (status, answer) = wants("language=en-GB").await;
    assert_eq!(status, 200, "{answer}");
    let answer: Value = serde_json::from_str(&answer).unwrap();
    // The browser needs where to go and what opens it. The rest stays here.
    assert_eq!(
        answer,
        json!({ "endpoint": ENDPOINT, "credential": "only once" })
    );
    assert_eq!(
        api.took("POST", REALTIME_SESSIONS).json(),
        json!({ "language": "en-GB" })
    );
    api.says(
        "POST",
        REALTIME_SESSIONS,
        429,
        &json!({ "title": "Too many", "status": 429 }),
    );
    let (status, answer) = wants("language=en-GB").await;
    assert_ne!(status, 200);
    assert!(!answer.contains("credential"), "{answer}");
}

/// A page that is there already waits for no answer. But whoever has something open must not lose it because the API was
/// slow once, so a page can tell that there is no assistant from not knowing whether there is one.
#[tokio::test]
async fn an_assistant_that_does_not_answer_is_not_the_same_as_none() {
    async fn show(visit: Visit) -> Answer {
        let is_there = match configured(&visit).await {
            Ok(Some(tools)) => format!("{} tools", tools.tools.len()),
            Ok(None) => "There is none.".to_owned(),
            Err(_) => "Nobody knows.".to_owned(),
        };
        Ok(Page::new("Day", html! { p { (is_there) } }))
    }
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = StandIn::before(&format!("http://{}", nobody.local_addr().unwrap())).await;
    let server = Server::new(testing::app(Router::new().route("/day", get(show))), &api);
    let mut visitor = server.signed_in("clinician");
    // It takes longer than a page waits, and the page is there all the same.
    let asked = Instant::now();
    visitor.open("/day").await;
    visitor.sees("Nobody knows.");
    assert!(asked.elapsed() < Duration::from_secs(8));
    let has = |tools: Value| {
        json!({
            "model": {
                "modelId": "small-model",
                "endpointHost": "127.0.0.1",
                "remote": false,
                "dataLeavesDeployment": false,
            },
            "tools": tools,
        })
    };
    // It could read nothing for somebody whose role has none of its tools.
    api.answers("GET", TOOLS, &has(json!([])));
    visitor.open("/day").await;
    visitor.sees("There is none.");
    let search = json!({
        "id": "chart.search",
        "tier": "READ",
        "summary": "Looks up patients.",
        "requiredScopes": ["patient.read"],
        "approval": "never",
    });
    api.answers("GET", TOOLS, &has(json!([search])));
    visitor.open("/day").await;
    visitor.sees("1 tools");
    // What somebody may use of it depends on who they are.
    assert_eq!(
        api.took("GET", TOOLS).token.as_deref(),
        Some("token-of-clinician")
    );
    for (status, says) in [
        (401, "Nobody knows."),
        (403, "There is none."),
        (404, "There is none."),
        (429, "Nobody knows."),
        (500, "Nobody knows."),
        (501, "There is none."),
        (503, "Nobody knows."),
    ] {
        let problem = json!({ "title": "No", "status": status });
        api.says("GET", TOOLS, status, &problem);
        visitor.open("/day").await;
        visitor.sees(says);
    }
    api.answers("GET", TOOLS, &json!({ "model": "something else" }));
    visitor.open("/day").await;
    visitor.sees("Nobody knows.");
    api.is_silent("GET", TOOLS);
    visitor.open("/day").await;
    visitor.sees("Nobody knows.");
}
