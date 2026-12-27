//! What an operator has to do to have an assistant, and what happens when something is wrong with it.

use std::{
    cell::RefCell,
    collections::BTreeSet,
    future, io,
    sync::{Arc, Mutex},
};

use futures_util::stream;
use openrunic_agent_tools::{ApiClient, Credential, Error, Method, Principal, Surface};
use openrunic_api_assistant::{
    ThisApi, path,
    realtime::{DictationSettings, Minter, TurnDetection},
    set_up,
    turns::{Event, TurnOutcome},
};
use openrunic_api_core::{
    Response, Route,
    axum::{
        Router,
        body::{Body, Bytes},
        extract::Request,
        http,
    },
    content, listen, openapi,
    testing::Demo,
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, time::Instant};
use uuid::Uuid;

use crate::support::{Unasked, events, local, newcomer, question, testina};

/// These settings, and those of a model of one's own where they say nothing.
fn also<'a>(more: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
    move |wanted| {
        let written = more.iter().find(|(name, _)| *name == wanted);
        written.map_or_else(|| local(wanted), |(_, value)| Some((*value).to_owned()))
    }
}

/// The routes there are with these settings, and what the operator is told.
fn routes_with(
    source: impl Fn(&str) -> Option<String>,
    minter: Option<Arc<dyn Minter>>,
) -> (Vec<Route>, Vec<String>) {
    let log = RefCell::new(Vec::new());
    let write = |line: &str| log.borrow_mut().push(line.to_owned());
    let routes = set_up(source, ThisApi::new(), minter, &write);
    (routes, log.into_inner())
}

/// The addresses that are published.
fn published(routes: &[Route]) -> BTreeSet<String> {
    let document = openapi::document(routes).unwrap();
    let paths = document["paths"].as_object().unwrap();
    paths.keys().cloned().collect()
}

#[tokio::test]
async fn without_a_model_there_is_no_assistant_and_nothing_else_is_different() {
    let (none, told) = routes_with(|_| None, Some(Arc::new(Unasked)));
    assert_eq!((none.len(), told), (0, Vec::new()));
    let demo = Demo::new(openrunic_api_patients::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let id = Uuid::now_v7();
    // It is as if there were no such thing. Another answer would say that there is something to get at.
    let nowhere = clinician
        .get("/bff/v0/no-such-page")
        .await
        .problem()
        .unwrap();
    let answers = [
        clinician.get(path::TOOLS).await,
        clinician.post(path::TURNS, &question()).await,
        clinician.post(&path::approve(id), &json!({})).await,
        clinician.post(&path::reject(id), &json!({})).await,
        clinician
            .post(path::REALTIME_SESSIONS, &json!({ "language": "en-US" }))
            .await,
    ];
    for answer in answers {
        let problem = answer.problem().unwrap();
        assert_eq!(
            (answer.status, problem.detail),
            (404, nowhere.detail.clone())
        );
    }
    let patients = clinician.get(openrunic_api_patients::path::PATIENTS).await;
    assert_eq!(patients.status, 200);
}

#[test]
fn an_assistant_that_is_set_up_is_published() {
    let (routes, told) = routes_with(local, None);
    assert_eq!(told, [""; 0]);
    let expected = BTreeSet::from([
        path::TOOLS.to_owned(),
        path::TURNS.to_owned(),
        path::approve("{id}"),
        path::reject("{id}"),
    ]);
    assert_eq!(published(&routes), expected);
}

/// An operator who has made a mistake is told, and the practice goes on.
#[test]
fn a_mistake_in_the_settings_stops_the_assistant_and_nothing_else() {
    let secret = "OPENRUNIC_AGENT_APPROVAL_SECRET";
    let model = "OPENRUNIC_AGENT_BASE_URL";
    let elsewhere = "OPENRUNIC_AGENT_API_BASE_URL";
    let mistakes = [
        // Confirmations are signed with it.
        (secret, "", secret),
        (secret, "short", secret),
        // Nobody has said that a patient's record may go there.
        (
            model,
            "https://model.example.org/v1",
            "OPENRUNIC_AGENT_PHI_EGRESS",
        ),
        (elsewhere, "somewhere", elsewhere),
    ];
    for (place, (name, value, named)) in mistakes.into_iter().enumerate() {
        let settings = [(name, value)];
        let (routes, told) = routes_with(also(&settings), None);
        assert_eq!(routes.len(), 0, "mistake {place}");
        let [told] = &told[..] else {
            panic!("{told:?}");
        };
        let disabled = told.strip_prefix("openrunic agent subsystem disabled: ");
        assert!(disabled.unwrap().contains(named), "{told}");
    }
    // Nothing written there is nothing wrong.
    let settings = [(elsewhere, " ")];
    assert_eq!(routes_with(also(&settings), None).0.len(), 4);
}

const DICTATION: [(&str, &str); 4] = [
    (
        "OPENRUNIC_REALTIME_ENDPOINT",
        "wss://dictation.example.org/v1",
    ),
    ("OPENRUNIC_REALTIME_PHI_EGRESS_AGREEMENT", "BAA-2026-01"),
    (
        "OPENRUNIC_REALTIME_PHI_EGRESS_RESPONSIBLE_PARTY",
        "Example Org",
    ),
    ("OPENRUNIC_REALTIME_LANGUAGES", " en-US, es-US ,"),
];

/// It takes an assistant to dictate to, somebody who asks the service, and everything there is to say about
/// that service.
#[test]
fn dictation_is_there_when_all_three_parts_are() {
    let minter = || Some(Arc::new(Unasked) as Arc<dyn Minter>);
    let there = |routes: &[Route]| published(routes).contains(path::REALTIME_SESSIONS);
    let (all, told) = routes_with(also(&DICTATION), minter());
    assert_eq!((there(&all), told), (true, Vec::new()));

    let (routes, told) = routes_with(also(&DICTATION), None);
    assert_eq!((routes.len(), there(&routes), told), (4, false, Vec::new()));
    let (routes, told) = routes_with(local, minter());
    assert_eq!((routes.len(), there(&routes), told), (4, false, Vec::new()));
    let only_dictation = |name: &str| also(&DICTATION)(name).filter(|_| local(name).is_none());
    let (routes, told) = routes_with(only_dictation, minter());
    assert_eq!((routes.len(), told), (0, Vec::new()));

    // Half of it is a mistake, and the assistant is there all the same.
    let (routes, told) = routes_with(also(&DICTATION[..1]), minter());
    assert_eq!((routes.len(), there(&routes)), (4, false));
    let [told] = &told[..] else {
        panic!("{told:?}");
    };
    assert!(told.starts_with("openrunic realtime dictation disabled: "));
}

#[test]
fn the_service_for_dictation_is_described_completely_or_not_at_all() {
    let read = |more: &[(&str, &str)]| {
        let settings = [more, &DICTATION].concat();
        DictationSettings::read(also(&settings))
    };
    assert_eq!(DictationSettings::read(|_| None).unwrap(), None);
    let expected = DictationSettings {
        endpoint: "wss://dictation.example.org/v1".to_owned(),
        agreement: "BAA-2026-01".to_owned(),
        responsible_party: "Example Org".to_owned(),
        languages: vec!["en-US".to_owned(), "es-US".to_owned()],
        turn_detection: TurnDetection::Server,
        longest: 60,
        daily_sessions: 500,
    };
    assert_eq!(read(&[]).unwrap(), Some(expected.clone()));
    let more = [
        (
            "OPENRUNIC_REALTIME_ENDPOINT",
            "https://dictation.example.org",
        ),
        ("OPENRUNIC_REALTIME_TURN_DETECTION", "manual"),
        ("OPENRUNIC_REALTIME_MAX_TTL_SECONDS", "600"),
        ("OPENRUNIC_REALTIME_DAILY_SESSIONS", "12"),
    ];
    let chosen = DictationSettings {
        endpoint: "https://dictation.example.org".to_owned(),
        turn_detection: TurnDetection::Manual,
        longest: 600,
        daily_sessions: 12,
        ..expected
    };
    assert_eq!(read(&more).unwrap(), Some(chosen));

    for (name, value) in [
        (
            "OPENRUNIC_REALTIME_ENDPOINT",
            "ws://dictation.example.org/v1",
        ),
        (
            "OPENRUNIC_REALTIME_ENDPOINT",
            "http://dictation.example.org/v1",
        ),
        ("OPENRUNIC_REALTIME_ENDPOINT", "dictation"),
        ("OPENRUNIC_REALTIME_PHI_EGRESS_AGREEMENT", " "),
        ("OPENRUNIC_REALTIME_PHI_EGRESS_RESPONSIBLE_PARTY", ""),
        ("OPENRUNIC_REALTIME_LANGUAGES", " , "),
        ("OPENRUNIC_REALTIME_TURN_DETECTION", "sometimes"),
        ("OPENRUNIC_REALTIME_MAX_TTL_SECONDS", "0"),
        ("OPENRUNIC_REALTIME_MAX_TTL_SECONDS", "601"),
        ("OPENRUNIC_REALTIME_MAX_TTL_SECONDS", "1.5"),
        ("OPENRUNIC_REALTIME_DAILY_SESSIONS", "0"),
        ("OPENRUNIC_REALTIME_DAILY_SESSIONS", "many"),
    ] {
        let wrong = read(&[(name, value)]).unwrap_err().to_string();
        assert!(
            wrong.contains(&format!("\n  {name} must ")),
            "{name}={value}: {wrong}"
        );
        assert_eq!(wrong.matches("\n  ").count(), 1, "{wrong}");
    }
    // An address alone does not send anybody's voice away, and everything that is missing is named at once.
    let alone = DictationSettings::read(also(&DICTATION[..1]))
        .unwrap_err()
        .to_string();
    assert_eq!(alone.matches("\n  ").count(), 3, "{alone}");
}

/// A request that came to a server of this test: which one, and what it said about who is asking.
type Asked = (String, Option<String>, Option<String>);

/// A server that is a model in one place and an API in another, and remembers what it was asked.
async fn somewhere_else(asked: Arc<Mutex<Vec<Asked>>>) -> String {
    let answer = move |request: Request| {
        let header = |name: &str| {
            let value = request.headers().get(name);
            value.map(|value| value.to_str().unwrap().to_owned())
        };
        let line = format!("{} {}", request.method(), request.uri());
        let mut asked = asked.lock().unwrap();
        asked.push((line, header("authorization"), header("x-openrunic-tenant")));
        let is_first = asked.len() == 1;
        std::future::ready(said(request.uri(), is_first))
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let server = Router::new().fallback(answer);
    tokio::spawn(listen(server, listener, std::future::pending()));
    address
}

/// The model first wants to look for patients, and then has nothing to say about them. The API has none.
fn said(address: &http::Uri, is_first: bool) -> Response {
    if !address.path().starts_with("/v1/") {
        let nothing =
            json!({ "items": [], "page": 1, "pageSize": 25, "total": 0, "totalPages": 0 });
        return content("application/json", nothing.to_string());
    }
    let search = json!({
        "index": 0,
        "id": "1",
        "function": { "name": "chart_search", "arguments": r#"{"resource":"patient"}"# },
    });
    let (delta, reason) = if is_first {
        (json!({ "tool_calls": [search] }), "tool_calls")
    } else {
        (json!({ "content": "Nobody." }), "stop")
    };
    let piece: Value =
        json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }] });
    content(
        "text/event-stream",
        format!("data: {piece}\n\ndata: [DONE]\n\n"),
    )
}

/// Somebody who runs the API in several parts says where the tools have to ask. They still ask as the person.
#[tokio::test]
async fn the_tools_ask_where_the_operator_says() {
    let asked = Arc::<Mutex<Vec<Asked>>>::default();
    let address = somewhere_else(Arc::clone(&asked)).await;
    let model = format!("{address}/v1");
    let settings = [
        ("OPENRUNIC_AGENT_BASE_URL", &*model),
        ("OPENRUNIC_AGENT_API_BASE_URL", &*address),
    ];
    let (routes, told) = routes_with(also(&settings), None);
    assert_eq!(told, [""; 0]);
    let demo = Demo::new(routes).await.unwrap();
    demo.serve().await.unwrap();
    let request = http::Request::post(path::TURNS)
        .header("authorization", "Bearer token-of-clinician")
        .header("content-type", "application/json")
        .body(json!(question()).to_string().into())
        .unwrap();
    let events = events(&demo.stranger().send(request).await);
    let last = events.last().unwrap();
    assert!(
        matches!(
            last,
            Event::TurnFinished {
                outcome: TurnOutcome::Completed,
                ..
            }
        ),
        "{events:?}"
    );

    let asked = asked.lock().unwrap();
    let practice = demo.principal("clinician").practice.to_string();
    let of_the_api: Vec<_> = asked
        .iter()
        .filter(|(line, ..)| !line.contains(" /v1/"))
        .collect();
    let [(line, credential, named)] = &of_the_api[..] else {
        panic!("{asked:?}");
    };
    assert!(line.starts_with("GET /bff/v0/patients"), "{line}");
    assert_eq!(credential.as_deref(), Some("Bearer token-of-clinician"));
    assert_eq!(named.as_deref(), Some(&*practice));
    // The model is not told who is asking.
    let of_the_model = asked.iter().filter(|(line, ..)| line.contains(" /v1/"));
    for (_, credential, named) in of_the_model {
        assert_eq!((credential, named), (&None, &None));
    }
}

/// Somebody of this practice, as a tool knows them.
fn somebody_of(practice: Uuid) -> Principal {
    Principal {
        practice,
        user: Uuid::now_v7(),
        roles: Vec::new(),
        surface: Surface::Staff,
        purpose_of_use: "TREAT".to_owned(),
        chart: None,
        scopes: Vec::new(),
    }
}

/// There is no other way from a tool to a row, so nothing that a tool forgets can open one.
#[tokio::test]
async fn what_a_tool_asks_is_checked_like_a_request_from_outside() {
    let demo = Demo::new(openrunic_api_patients::routes()).await.unwrap();
    let this_api = ThisApi::new();
    this_api.open(demo.router());
    let here = demo.principal("clinician").practice;
    let known = testina(&demo).await;
    // Nobody looks after them, and it makes no difference that the clinician works where they are registered.
    let unknown = newcomer(&demo, "SPR").await;
    let (clinician, stock_keeper) = ("Bearer dev-clinician-a", "Bearer dev-stockkeeper-a");
    for (credential, practice, patient, expected) in [
        (clinician, here, known, None),
        (clinician, here, unknown, Some(404)),
        (stock_keeper, here, known, Some(403)),
        ("Bearer nobody", here, known, Some(401)),
        (clinician, Uuid::now_v7(), known, Some(403)),
    ] {
        let request = openrunic_agent_tools::Request {
            method: Method::Get,
            path: openrunic_api_patients::path::patient(patient),
            query: Vec::new(),
            body: None,
        };
        let who = somebody_of(practice);
        let credential = Credential::new(credential);
        let refused = match this_api.call(request, &who, &credential).await {
            Ok(answer) => {
                assert_eq!(answer["id"], json!(patient));
                None
            }
            Err(Error::Refused { status, .. }) => Some(status),
            Err(error) => panic!("{error}"),
        };
        assert_eq!(refused, expected);
    }
    let entries = demo.trail().await.unwrap();
    let denied = entries
        .iter()
        .filter(|entry| entry.action == "chart.access.denied");
    let denied: Vec<_> = denied.map(|entry| entry.patient_id).collect();
    assert_eq!(denied, [Some(unknown)]);
}

/// A tool that asks before the server is there is told so. It does not wait for ever, and nothing breaks.
#[tokio::test]
async fn a_server_that_was_never_opened_cannot_be_asked() {
    let request = || openrunic_agent_tools::Request {
        method: Method::Get,
        path: "/bff/v0/patients".to_owned(),
        query: vec![("query", "a b&c=d".to_owned())],
        body: None,
    };
    let who = somebody_of(Uuid::now_v7());
    let credential = Credential::new("Bearer nobody");
    let this_api = ThisApi::new();
    let error = this_api
        .call(request(), &who, &credential)
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Unreachable(..)), "{error}");

    // What is searched for arrives as it was written.
    let echo = |request: Request| async move {
        content(
            "application/json",
            json!(request.uri().to_string()).to_string(),
        )
    };
    this_api.open(Router::new().fallback(echo));
    let answer = this_api.call(request(), &who, &credential).await.unwrap();
    assert_eq!(answer, "/bff/v0/patients?query=a+b%26c%3Dd");
    // Whoever opens it again changes nothing.
    this_api.open(Router::new());
    assert!(this_api.call(request(), &who, &credential).await.is_ok());
}

/// A request that hangs is a turn that hangs, and half an answer is none.
#[tokio::test(start_paused = true)]
async fn a_tool_gives_up_what_does_not_answer() {
    let server = |request: Request| async move {
        if request.uri().path() == "/never" {
            future::pending::<()>().await;
        }
        let half = [Ok(Bytes::from("{")), Err(io::Error::other("cut off"))];
        Response::new(Body::from_stream(stream::iter(half)))
    };
    let this_api = ThisApi::new();
    this_api.open(Router::new().fallback(server));
    let who = somebody_of(Uuid::now_v7());
    let credential = Credential::new("Bearer nobody");
    for (path, seconds) in [("/never", 15), ("/cut-off", 0)] {
        let started = Instant::now();
        let request = openrunic_agent_tools::Request::get(path, Vec::new());
        let error = this_api.call(request, &who, &credential).await.unwrap_err();
        assert!(matches!(error, Error::Unreachable(..)), "{path}: {error}");
        assert_eq!(started.elapsed().as_secs(), seconds, "{path}");
    }
}
