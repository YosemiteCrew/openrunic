//! From a request to an answer, whatever the route does.

use std::{
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderValue, Method, StatusCode},
};
use jiff::civil::date;
use openrunic_api_core::{
    AnyJson, Caller, Created, DEMO_FACILITY, DEMO_PATIENT, DEMO_STAFF, DemoTokens, Either, Event,
    Id, Json, Log, NoContent, Outside, Permission, Principal, Problem, ProblemDocument, Route,
    Server, Shared, SignIn, current_request, listen, needs, signed_in,
    testing::{Answered, Demo, Person},
};
use openrunic_database::{
    Database, Filter,
    demo::PRACTICE,
    tables::{
        clinical::Encounter,
        practice::Facility,
        registration::{Patient, RelatedPerson},
        scheduling::{Appointment, AppointmentStatus},
    },
    testing::{self, APPLICATION},
};
use openrunic_schema::Day;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Notify, oneshot},
    task::JoinHandle,
};
use uuid::Uuid;

use crate::{
    reports::{self, REPORTS},
    tables::{Somewhere, actions, all, newcomer, one, over, trail_since},
};

/// A request with one header more.
fn with_header(method: Method, path: &str, name: &'static str, value: &str) -> Request {
    let request = Request::builder().method(method).uri(path);
    let value = HeaderValue::from_bytes(value.as_bytes()).unwrap();
    request.header(name, value).body(Body::empty()).unwrap()
}

async fn asked_with(person: &Person<'_>, name: &'static str, value: &str) -> Answered {
    person
        .send(with_header(Method::GET, REPORTS, name, value))
        .await
}

/// A server whose database is not there.
fn without_database() -> Server {
    let database = Database::at("postgres://nobody@127.0.0.1:1/nothing").unwrap();
    let tokens = DemoTokens::new(database.clone(), PRACTICE, false);
    Server::new(database, SignIn::Demo(Arc::new(tokens)), reports::routes())
}

/// What the server says to a request that is written out in full, over a real connection.
async fn said(address: SocketAddr, request: &str) -> String {
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    connection.read_to_string(&mut answer).await.unwrap();
    answer
}

#[tokio::test]
async fn whether_the_process_is_there_is_told_without_a_token() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let answer = demo.stranger().get("/healthz").await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.header("content-type"), "application/json");
    assert_eq!(
        answer.json::<Value>().unwrap(),
        json!({ "status": "ok", "service": "openrunic-api" })
    );
}

#[tokio::test]
async fn whether_it_can_work_is_told_without_a_token() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let answer = demo.stranger().get("/readyz").await;
    assert_eq!(answer.status, 200);
    assert_eq!(
        answer.json::<Value>().unwrap(),
        json!({ "status": "ok", "service": "openrunic-api", "checked": ["database"] })
    );
}

#[tokio::test]
async fn without_its_database_it_is_there_and_cannot_work_and_does_not_say_why() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let router = without_database()
        .logging_to(Arc::new(|_| {}))
        .router()
        .unwrap();
    let server = tokio::spawn(listen(router, listener, async { stopped.await.unwrap() }));

    let close = "Host: test\r\nConnection: close\r\n\r\n";
    let there = said(address, &format!("GET /healthz HTTP/1.1\r\n{close}")).await;
    assert!(there.starts_with("HTTP/1.1 200 OK"), "{there}");
    let ready = said(address, &format!("GET /readyz HTTP/1.1\r\n{close}")).await;
    assert!(
        ready.starts_with("HTTP/1.1 503 Service Unavailable"),
        "{ready}"
    );
    let (_, body) = ready.split_once("\r\n\r\n").unwrap();
    let body: Value = serde_json::from_str(body).unwrap();
    let expected =
        json!({ "status": "degraded", "service": "openrunic-api", "checked": ["database"] });
    assert_eq!(body, expected);

    stop.send(()).unwrap();
    server.await.unwrap();
}

/// Lets a test wait for a route to have begun, and the route for the test before it goes on.
#[derive(Default)]
struct Pause {
    begun: Notify,
    over: Notify,
}

/// Something that is in nobody's chart.
fn event(action: &'static str) -> Event {
    Event {
        action,
        target: "Test",
        id: "1".to_owned(),
        chart: None,
        facility: None,
        metadata: json!({}),
    }
}

/// Writes something down, but only after a pause.
async fn slow(caller: &mut Caller, Shared(pause): Shared<Pause>) -> Result<Json<String>, Problem> {
    pause.begun.notify_one();
    pause.over.notified().await;
    caller.note(event("slow.done"));
    Ok(Json("done".to_owned()))
}

fn slow_route(pause: &Arc<Pause>) -> Vec<Route> {
    vec![Route::unlisted(Method::GET, "/slow", signed_in(slow)).with(Arc::clone(pause))]
}

/// A server with the slow route and what stops it, once a request to it has begun, and the connection that
/// the request came through.
struct Stoppable {
    demo: Demo,
    pause: Arc<Pause>,
    address: SocketAddr,
    connection: TcpStream,
    stop: oneshot::Sender<()>,
    server: JoinHandle<()>,
}

async fn begun() -> Stoppable {
    let pause = Arc::new(Pause::default());
    let demo = Demo::new(Vec::new()).await.unwrap();
    let tokens = DemoTokens::new(demo.database.clone(), demo.practice, false);
    let sign_in = SignIn::Demo(Arc::new(tokens));
    let server = Server::new(demo.database.clone(), sign_in, slow_route(&pause));
    let router = server.logging_to(Arc::new(|_| {})).router().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(listen(router, listener, async { stopped.await.unwrap() }));

    let request =
        "GET /slow HTTP/1.1\r\nHost: test\r\nAuthorization: Bearer dev-clinician-a\r\n\r\n";
    let mut connection = TcpStream::connect(address).await.unwrap();
    connection.write_all(request.as_bytes()).await.unwrap();
    pause.begun.notified().await;
    Stoppable {
        demo,
        pause,
        address,
        connection,
        stop,
        server,
    }
}

/// Stops it, and sees to it that it is waiting then.
async fn stopped(stop: oneshot::Sender<()>, address: SocketAddr, server: &JoinHandle<()>) {
    stop.send(()).unwrap();
    // Nobody new is let in from then on.
    while TcpStream::connect(address).await.is_ok() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!server.is_finished(), "it did not wait");
}

#[tokio::test]
async fn whoever_stops_the_server_lets_a_request_finish_that_has_begun() {
    let mut begun = begun().await;
    stopped(begun.stop, begun.address, &begun.server).await;

    begun.pause.over.notify_one();
    let mut answer = String::new();
    begun.connection.read_to_string(&mut answer).await.unwrap();
    assert!(
        answer.starts_with("HTTP/1.1 200 OK") && answer.ends_with("\"done\""),
        "{answer}"
    );
    begun.server.await.unwrap();
}

#[tokio::test]
async fn whoever_stops_the_server_lets_work_finish_whose_browser_has_gone() {
    let begun = begun().await;
    drop(begun.connection);
    stopped(begun.stop, begun.address, &begun.server).await;

    begun.pause.over.notify_one();
    begun.server.await.unwrap();
    let trail = begun.demo.trail().await.unwrap();
    assert!(trail.iter().any(|entry| entry.action == "slow.done"));
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_says_nothing_is_closed() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = without_database().router().unwrap();
    tokio::spawn(listen(router, listener, std::future::pending()));
    // The clock runs ahead as soon as nobody has anything to do.
    let began = tokio::time::Instant::now();
    assert_eq!(said(address, "GET /healthz HTT").await, "");
    assert_eq!(began.elapsed().as_secs(), 30);
}

#[tokio::test]
async fn every_answer_has_the_number_of_its_request() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    for answer in [
        demo.stranger().get("/healthz").await,
        demo.stranger().get(REPORTS).await,
        clinician.get(REPORTS).await,
        clinician.get("/nowhere").await,
    ] {
        let id = Uuid::parse_str(answer.header("x-request-id")).unwrap();
        assert_eq!(id.get_version_num(), 7, "{answer}");
        if answer.status >= 400 {
            assert_eq!(answer.problem().unwrap().request_id, id.to_string());
        }
    }
}

/// A route whose work is done by something that has never heard of a request.
async fn which_request(_: &mut Caller) -> Result<Json<Option<String>>, Problem> {
    Ok(Json(current_request()))
}

#[tokio::test]
async fn whatever_a_route_calls_can_tell_which_request_it_is_for() {
    let route = Route::unlisted(Method::GET, "/which", signed_in(which_request));
    let demo = Demo::new(vec![route]).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let (one, another) = tokio::join!(clinician.get("/which"), clinician.get("/which"));
    for answer in [&one, &another] {
        let number: String = answer.json().unwrap();
        assert_eq!(number, answer.header("x-request-id"));
    }
    assert_ne!(one.header("x-request-id"), another.header("x-request-id"));
    assert_eq!(current_request(), None);
}

/// It is there already and there is nothing to say, or it is made now.
async fn there_or_made(
    _: &mut Caller,
    AnyJson(asked): AnyJson,
) -> Result<Either<NoContent, Created<Value>>, Problem> {
    Ok(if asked == json!("Cedar") {
        Either::Left(NoContent)
    } else {
        Either::Right(Created::without_address(asked))
    })
}

#[tokio::test]
async fn a_route_can_answer_in_one_of_two_ways() {
    let route = Route::unlisted(Method::POST, "/rooms", signed_in(there_or_made));
    let demo = Demo::new(vec![route]).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let there = clinician.post("/rooms", &"Cedar").await;
    assert_eq!((there.status, there.text()), (204, String::new()));
    let made = clinician.post("/rooms", &"Birch").await;
    assert_eq!((made.status, made.header("location")), (201, ""));
    assert_eq!(made.json::<Value>().unwrap(), json!("Birch"));
}

#[tokio::test]
async fn the_number_a_request_comes_with_is_kept_if_it_can_be_written_down() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let longest = "x".repeat(128);
    for id in ["from-the-gateway:42", longest.as_str()] {
        let answer = asked_with(&clinician, "x-request-id", id).await;
        assert_eq!(answer.header("x-request-id"), id);
    }
    let too_long = "x".repeat(129);
    for id in [
        "",
        "two words",
        "tab\there",
        "sm\u{f6}rg\u{e5}s",
        too_long.as_str(),
    ] {
        let answer = asked_with(&clinician, "x-request-id", id).await;
        assert!(
            Uuid::parse_str(answer.header("x-request-id")).is_ok(),
            "{id:?} was kept"
        );
    }
    let trail = demo.trail().await.unwrap();
    let numbers = trail
        .iter()
        .filter_map(|entry| entry.metadata.as_ref()?.get("requestId"));
    assert!(
        numbers.clone().any(|id| id == "from-the-gateway:42"),
        "{numbers:?}"
    );
}

#[tokio::test]
async fn a_token_is_a_bearer_token_whatever_the_case_of_the_word() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let stranger = demo.stranger();
    for header in [
        "Bearer dev-clinician-a",
        "bearer dev-clinician-a",
        "BEARER \t dev-clinician-a",
    ] {
        let answer = asked_with(&stranger, "authorization", header).await;
        assert_eq!(answer.status, 200, "{header}: {answer}");
    }
    let without = [
        "",
        "Bearer",
        "Bearer ",
        "Basic dev-clinician-a",
        "dev-clinician-a",
        "Bearer dev-clinician-a dev-clinician-a",
        "Bearerdev-clinician-a",
    ];
    for header in without {
        let answer = asked_with(&stranger, "authorization", header).await;
        assert_eq!(answer.status, 401, "{header}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "A bearer token is required.",
            "{header}"
        );
        assert_eq!(
            answer.header("www-authenticate"),
            r#"Bearer realm="openrunic""#
        );
    }
    let answer = asked_with(&stranger, "authorization", "Bearer nobody-knows-this").await;
    assert_eq!(answer.status, 401);
    assert_eq!(
        answer.problem().unwrap().detail,
        "The bearer token is not valid."
    );
    assert_eq!(
        answer.header("www-authenticate"),
        r#"Bearer realm="openrunic""#
    );
}

#[tokio::test]
async fn an_address_that_is_not_there_is_told_only_to_whoever_has_signed_in() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    for path in [
        "/nowhere",
        "/healthz/",
        "/healthz/more",
        "/openapi.jsonx",
        "/",
    ] {
        assert_eq!(demo.stranger().get(path).await.status, 401, "{path}");
        let answer = clinician.get(path).await;
        assert_eq!(answer.status, 404, "{path}");
        assert_eq!(answer.header("content-type"), "application/problem+json");
        let problem = ProblemDocument {
            request_id: answer.header("x-request-id").to_owned(),
            ..serde_json::from_value(json!({
                "type": "https://openrunic.org/problems/not-found",
                "title": "Not found",
                "status": 404,
                "detail": "No route matches this path.",
                "instance": path,
                "requestId": "",
            }))
            .unwrap()
        };
        assert_eq!(answer.problem().unwrap(), problem);
    }
    // An address that is there for another method is not there for this one.
    assert_eq!(clinician.patch(REPORTS, &json!({})).await.status, 404);
}

#[tokio::test]
async fn a_problem_speaks_fhir_where_fhir_is_spoken() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    for answer in [
        clinician.get("/fhir/Nonsense/1").await,
        clinician.post("/fhir/Nonsense", &json!({})).await,
        clinician.get("/fhir").await,
    ] {
        assert_eq!(answer.status, 404);
        assert_eq!(answer.header("content-type"), "application/fhir+json");
        let number = format!("requestId: {}", answer.header("x-request-id"));
        let expected = json!({
            "resourceType": "OperationOutcome",
            "issue": [
                {
                    "severity": "error",
                    "code": "not-found",
                    "diagnostics": "No route matches this path.",
                },
                { "severity": "information", "code": "informational", "diagnostics": number },
            ],
        });
        assert_eq!(answer.json::<Value>().unwrap(), expected);
    }
    let elsewhere = clinician.get("/fhirside").await;
    assert_eq!(elsewhere.header("content-type"), "application/problem+json");
}

#[tokio::test]
async fn the_practice_may_be_named_and_has_to_be_ones_own() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let own = demo.practice.to_string();
    for named in [own.clone(), own.to_uppercase()] {
        let answer = asked_with(&clinician, "x-openrunic-tenant", &named).await;
        assert_eq!(answer.status, 200, "{answer}");
    }
    let other = PRACTICE.to_string();
    for named in [other.as_str(), "none", ""] {
        let answer = asked_with(&clinician, "x-openrunic-tenant", named).await;
        assert_eq!(answer.status, 403, "{named}");
        assert_eq!(
            answer.problem().unwrap().detail,
            "The request names an organisation this principal cannot access."
        );
        let trail = demo.trail().await.unwrap();
        let last = trail.last().unwrap();
        assert_eq!(last.action, "authorisation.denied");
        assert_eq!(last.metadata.as_ref().unwrap()["reason"], "organisation");
    }
}

async fn nothing(_: &mut Caller) -> Result<NoContent, Problem> {
    Ok(NoContent)
}

/// What kind of record an address is about is only said under `/fhir`.
#[tokio::test]
async fn a_token_for_single_kinds_of_records_is_good_for_nothing_else() {
    let demo = Demo::new(vec![
        Route::unlisted(Method::GET, REPORTS, signed_in(nothing)),
        Route::unlisted(Method::GET, "/fhir/Observation", signed_in(nothing)),
    ]);
    let demo = demo.await.unwrap();
    let asks = async |scopes: &[&str], path: &str| {
        let program = demo.signed_in(Principal {
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
            ..demo.principal("clinician")
        });
        program.get(path).await
    };
    let narrow = ["openid", "user/Observation.rs"];
    for (scopes, path, expected) in [
        (&narrow[..], REPORTS, 403),
        (&narrow, "/fhir/Observation", 204),
        (&["openid profile"], REPORTS, 204),
        (&["user/Observation.rs", "user/*.read"], REPORTS, 204),
        // It is for every kind, and nobody here can keep to its condition.
        (&["user/*.rs?category=laboratory"], REPORTS, 403),
    ] {
        let answer = asks(scopes, path).await;
        assert_eq!(answer.status, expected, "{scopes:?} {path}: {answer}");
    }
    let problem = asks(&narrow, REPORTS).await.problem().unwrap();
    assert_eq!(
        problem.detail,
        "This token is for some of the records only, and no address outside /fhir can keep to that."
    );
    assert_eq!(problem.reason.as_deref(), Some("scope"));
    let last = demo.trail().await.unwrap().pop().unwrap();
    assert_eq!(last.action, "authorisation.denied");
    assert_eq!(last.metadata.unwrap()["reason"], "scope");
}

#[tokio::test]
async fn a_permission_that_is_missing_is_named_and_the_refusal_is_written_down() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let auditor = demo.signed_in_as("auditor");
    let answer = auditor.get(REPORTS).await;
    assert_eq!(answer.status, 403);
    let problem = answer.problem().unwrap();
    assert_eq!(
        problem.detail,
        "This role does not hold the result.read permission."
    );
    assert_eq!(problem.title, "Not permitted");

    let trail = demo.trail().await.unwrap();
    let last = trail.last().unwrap();
    assert_eq!(last.action, "authorisation.denied");
    assert_eq!(
        (last.target_type.as_str(), last.target_id.as_deref()),
        ("Route", Some(REPORTS))
    );
    assert_eq!(last.actor_id, auditor.user.to_string());
    let expected = json!({
        "requestId": answer.header("x-request-id"),
        "method": "GET",
        "path": REPORTS,
        "permission": "result.read",
        "roles": ["auditor"],
    });
    assert_eq!(last.metadata, Some(expected));
}

#[tokio::test]
async fn every_permission_a_route_needs_is_needed() {
    let both = needs(Permission::PatientRead, nothing).and(Permission::AuditRead);
    let demo = Demo::new(vec![Route::unlisted(Method::GET, "/both", both)]);
    let demo = demo.await.unwrap();
    // Each of the first two has one of them. Whoever has neither is told about the first.
    for (role, missing) in [
        ("clinician", "audit.read"),
        ("auditor", "patient.read"),
        ("stock-keeper", "patient.read"),
    ] {
        let refused = demo.signed_in_as(role).get("/both").await;
        let expected = format!("This role does not hold the {missing} permission.");
        let detail = refused.problem().unwrap().detail;
        assert_eq!((refused.status, detail), (403, expected), "{role}");
    }
    assert_eq!(demo.signed_in_as("admin").get("/both").await.status, 204);
}

#[tokio::test]
async fn a_role_that_nobody_knows_lets_somebody_do_nothing() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let stranger = Principal {
        roles: vec!["wizard".to_owned()],
        ..demo.principal("clinician")
    };
    let wizard = demo.signed_in(stranger);
    assert_eq!(wizard.get(REPORTS).await.status, 403);
    // They have signed in all the same.
    assert_eq!(wizard.get("/bff/v0/bell").await.status, 200);
}

#[tokio::test]
async fn what_went_wrong_inside_is_in_the_log_and_not_in_the_answer() {
    async fn broken(_: &mut Caller) -> Result<Json<String>, Problem> {
        let inner = std::io::Error::other("the disk of Testina Patientsson is full");
        Err(Problem::internal(inner))
    }
    let routes = vec![Route::unlisted(Method::GET, "/broken", signed_in(broken))];
    let demo = Demo::new(routes).await.unwrap();
    let answer = demo.signed_in_as("clinician").get("/broken").await;
    assert_eq!(answer.status, 500);
    let problem = answer.problem().unwrap();
    assert_eq!(problem.title, "Internal error");
    assert_eq!(
        problem.detail,
        "The request could not be completed. Quote the request id when reporting it."
    );
    assert!(!answer.text().contains("disk"), "{answer}");

    let id = answer.header("x-request-id");
    let line = format!("{id} /broken: the disk of Testina Patientsson is full");
    assert!(demo.log().contains(&line), "{:?}", demo.log());
}

#[tokio::test]
async fn a_route_that_gives_up_altogether_still_answers() {
    async fn gives_up(_: &mut Caller) -> Result<Json<String>, Problem> {
        panic!("nobody thought of this")
    }
    let routes = vec![Route::unlisted(
        Method::GET,
        "/gives-up",
        signed_in(gives_up),
    )];
    let demo = Demo::new(routes).await.unwrap();
    let answer = demo.signed_in_as("clinician").get("/gives-up").await;
    assert_eq!(answer.status, 500);
    assert_eq!(answer.problem().unwrap().title, "Internal error");
    assert!(!answer.text().contains("nobody thought"), "{answer}");
    assert_eq!(answer.header("x-content-type-options"), "nosniff");
    let told = demo
        .log()
        .iter()
        .any(|line| line.contains("/gives-up: ") && line.contains("panic"));
    assert!(told, "{:?}", demo.log());
}

#[tokio::test]
async fn what_a_route_looked_at_before_it_gave_up_is_written_down() {
    async fn gives_up(caller: &mut Caller, Id(patient): Id) -> Result<Json<String>, Problem> {
        caller.read::<Patient>(patient).await?;
        caller.note(event("something.done"));
        panic!("nobody thought of {}", "Testina Patientsson")
    }
    let gives_up = needs(Permission::PatientRead, gives_up);
    let route = Route::unlisted(Method::GET, "/gives-up/{id}", gives_up);
    let demo = Demo::new(vec![route]).await.unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let before = demo.trail().await.unwrap().len();
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&format!("/gives-up/{patient}")).await;
    assert_eq!(answer.status, 500);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
    // A panic can quote what it is about, and no name belongs into the log.
    let log = demo.log().join("\n");
    assert!(
        log.contains(": the route panicked, and the error output says where"),
        "{log}"
    );
    assert!(!log.contains("Testina"), "{log}");
}

/// What is refused is refused because it is written down. When it cannot be, that is what is wrong with the
/// request, and what was wrong with it before that is still known.
#[tokio::test]
async fn a_refusal_that_cannot_be_written_down_hides_nothing() {
    async fn fails(caller: &mut Caller, Id(patient): Id) -> Result<Json<String>, Problem> {
        caller.read::<Patient>(patient).await?;
        Err(Problem::internal("the disk is full"))
    }
    let fails = needs(Permission::PatientRead, fails);
    let route = Route::unlisted(Method::GET, "/fails/{id}", fails);
    let demo = Demo::new(vec![route]).await.unwrap();
    let practice = demo.open().await.unwrap();
    let there = Somewhere::of(&demo).await;
    let patient = newcomer(&practice).await;
    let visit = there.visit(patient);
    practice.insert::<Encounter>(&visit).await.unwrap();
    practice.commit().await.unwrap();
    // The database keeps no text with this character in it.
    let nameless = Principal {
        subject: "\u{0}".to_owned(),
        ..demo.principal("clinician")
    };
    let before = demo.trail().await.unwrap().len();
    let answer = demo
        .signed_in(nameless)
        .get(&format!("/fails/{patient}"))
        .await;
    assert!(answer.status >= 400, "{answer}");
    assert_eq!(trail_since(&demo, before).await, []);
    let (id, refused) = (
        answer.header("x-request-id"),
        "the database refused a value",
    );
    for line in [
        format!("{id} /fails/{patient}: it was undone: the disk is full"),
        format!("{id} /fails/{patient}: {refused}"),
        format!("{id} what was read was not written down: "),
    ] {
        let told = |told: &String| told.starts_with(&line);
        assert!(
            demo.log().iter().any(told),
            "{line} is not in {:?}",
            demo.log()
        );
    }
}

/// The routes of one table, whose rows come from this database while everybody signs in at another.
fn apart(demo: &Demo, rows: Database, routes: Vec<Route>, log: Log) -> Router {
    let tokens = DemoTokens::new(demo.database.clone(), demo.practice, false);
    let server = Server::new(rows, SignIn::Demo(Arc::new(tokens)), routes);
    server.logging_to(log).router().unwrap()
}

/// What this path answers to the clinician.
async fn answered(router: &Router, path: &str) -> (StatusCode, String) {
    let bearer = "Bearer dev-clinician-a";
    let request = with_header(Method::GET, path, "authorization", bearer);
    let answer = tower_service::Service::call(&mut router.clone(), request);
    let (parts, body) = answer.await.unwrap().into_parts();
    let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    (parts.status, String::from_utf8(body.to_vec()).unwrap())
}

/// Somewhere to write the lines of the log, and those lines.
fn lines() -> (Log, Arc<Mutex<Vec<String>>>) {
    let lines: Arc<Mutex<Vec<String>>> = Arc::default();
    let written = Arc::clone(&lines);
    let log = move |line: &str| written.lock().unwrap().push(line.to_owned());
    (Arc::new(log), lines)
}

#[tokio::test]
async fn when_the_database_is_away_the_answer_says_only_that_it_did_not_work() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let nowhere = Database::at("postgres://nobody@127.0.0.1:1/nothing").unwrap();
    let (log, lines) = lines();
    let router = apart(&demo, nowhere, over::<Patient>(), log);
    for path in [all::<Patient>(), one::<Patient>(Uuid::now_v7())] {
        let (status, text) = answered(&router, &path).await;
        assert_eq!(status, 500);
        let problem: ProblemDocument = serde_json::from_str(&text).unwrap();
        let detail = "The request could not be completed. Quote the request id when reporting it.";
        assert_eq!(problem.detail, detail);
        assert!(
            !text.contains("database") && !text.contains("127.0.0.1"),
            "{text}"
        );
        let reason = format!(
            "{} {path}: no connection to the database: ",
            problem.request_id
        );
        let told = |line: &String| line.starts_with(&reason);
        assert!(lines.lock().unwrap().iter().any(told), "{lines:?}");
    }
}

/// The Postgres for tests with a network in between, where the answer to the first `COMMIT` takes this long.
async fn slow_to_confirm(late: Duration) -> Database {
    let address = testing::address(APPLICATION).await.unwrap();
    let (login, rest) = address.split_once('@').unwrap();
    let (server, name) = rest.split_once('/').unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let near = listener.local_addr().unwrap();
    let (server, first) = (server.to_owned(), Arc::new(AtomicBool::new(true)));
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let server = TcpStream::connect(&server).await.unwrap();
            let ((mut asks, mut hears), (mut says, mut is_told)) =
                (client.into_split(), server.into_split());
            let (first, is_slow) = (Arc::clone(&first), Arc::new(AtomicBool::new(false)));
            let slow = Arc::clone(&is_slow);
            tokio::spawn(async move {
                let mut bytes = vec![0; 65536];
                while let Ok(count @ 1..) = asks.read(&mut bytes).await {
                    let is_commit = bytes[..count].windows(6).any(|word| word == b"COMMIT");
                    if is_commit && first.swap(false, Ordering::SeqCst) {
                        slow.store(true, Ordering::SeqCst);
                    }
                    if is_told.write_all(&bytes[..count]).await.is_err() {
                        break;
                    }
                }
            });
            tokio::spawn(async move {
                let mut bytes = vec![0; 65536];
                while let Ok(count @ 1..) = says.read(&mut bytes).await {
                    if is_slow.swap(false, Ordering::SeqCst) {
                        tokio::time::sleep(late).await;
                    }
                    if hears.write_all(&bytes[..count]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    Database::at(&format!("{login}@{near}/{name}")).unwrap()
}

/// The time is up just when the database has kept what was done and has not said so yet.
#[tokio::test]
async fn what_was_kept_when_the_time_ran_out_is_not_written_down_twice() {
    async fn tells(
        caller: &mut Caller,
        Id(patient): Id,
        partner: Outside<Pause>,
    ) -> Result<Json<String>, Problem> {
        caller.read::<Patient>(patient).await?;
        caller.note(event("letter.prepared"));
        partner.after(caller, "There is no partner.").await?;
        Ok(Json("told".to_owned()))
    }
    let demo = Demo::new(Vec::new()).await.unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let tells = needs(Permission::PatientRead, tells);
    let route = Route::unlisted(Method::GET, "/tells/{id}", tells)
        .with(Arc::new(Pause::default()))
        .may_take(Duration::from_secs(4));
    let rows = slow_to_confirm(Duration::from_secs(5)).await;
    let (log, lines) = lines();
    let router = apart(&demo, rows, vec![route], log);
    let before = demo.trail().await.unwrap().len();
    let (status, _) = answered(&router, &format!("/tells/{patient}")).await;
    assert_eq!(status, 500);
    let late = |line: &String| line.ends_with(": it was not done after 4 seconds");
    assert!(lines.lock().unwrap().iter().any(late), "{lines:?}");
    let entries = trail_since(&demo, before).await;
    let expected = ["chart.access", "letter.prepared", "phi.read"];
    assert_eq!(actions(&entries), expected);
}

#[tokio::test]
async fn a_request_that_takes_too_long_is_ended_and_what_it_did_before_is_undone() {
    async fn endless(caller: &mut Caller, Id(patient): Id) -> Result<Json<String>, Problem> {
        caller.read::<Patient>(patient).await?;
        let sibling = json!({
            "patientId": patient,
            "relationshipCode": "SIB",
            "relationshipText": "Sibling",
            "givenName": "Testo",
            "familyName": "Patientsson",
        });
        caller.insert::<RelatedPerson>(&sibling).await?;
        std::future::pending().await
    }
    let route = Route::unlisted(
        Method::GET,
        "/endless/{id}",
        needs(Permission::PatientRead, endless),
    );
    let demo = Demo::new(vec![route.may_take(Duration::from_secs(4))])
        .await
        .unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let before = demo
        .rows::<RelatedPerson>(&Filter::default())
        .await
        .unwrap()
        .len();

    let answer = demo
        .signed_in_as("clinician")
        .get(&format!("/endless/{patient}"))
        .await;
    assert_eq!(answer.status, 500);
    let told = |line: &String| line.ends_with(": it was not done after 4 seconds");
    assert!(demo.log().iter().any(told), "{:?}", demo.log());
    let after = demo
        .rows::<RelatedPerson>(&Filter::default())
        .await
        .unwrap()
        .len();
    assert_eq!(after, before);
    let actions: Vec<_> = demo
        .trail()
        .await
        .unwrap()
        .into_iter()
        .map(|entry| entry.action)
        .collect();
    assert!(
        actions.iter().any(|action| action == "chart.access"),
        "{actions:?}"
    );
    assert!(
        !actions
            .iter()
            .any(|action| action == "relatedPerson.created"),
        "{actions:?}"
    );
}

#[tokio::test]
async fn whoever_hangs_up_does_not_leave_half_of_it_done() {
    let pause = Arc::new(Pause::default());
    let demo = Demo::new(slow_route(&pause)).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    tokio::select! {
        answer = clinician.get("/slow") => panic!("it did not wait: {answer}"),
        () = pause.begun.notified() => {}
    }
    // The request is gone now, as when a browser is closed.
    pause.over.notify_one();

    let is_done = async || {
        let trail = demo.trail().await.unwrap();
        trail.iter().any(|entry| entry.action == "slow.done")
    };
    let patience = Duration::from_secs(20);
    let done = tokio::time::timeout(patience, async {
        while !is_done().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    done.await.expect("it was given up half way");
}

#[tokio::test]
async fn every_answer_tells_a_browser_to_be_careful() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    for answer in [
        demo.stranger().get("/healthz").await,
        clinician.get("/nowhere").await,
    ] {
        for (name, value) in [
            ("cross-origin-resource-policy", "same-origin"),
            ("cross-origin-opener-policy", "same-origin"),
            ("origin-agent-cluster", "?1"),
            ("referrer-policy", "no-referrer"),
            (
                "strict-transport-security",
                "max-age=15552000; includeSubDomains",
            ),
            ("x-content-type-options", "nosniff"),
            ("x-dns-prefetch-control", "off"),
            ("x-download-options", "noopen"),
            ("x-frame-options", "SAMEORIGIN"),
            ("x-permitted-cross-domain-policies", "none"),
            ("x-xss-protection", "0"),
        ] {
            assert_eq!(answer.header(name), value, "{name}");
        }
    }
}

const WEBSITE: &str = "https://emr.example.invalid";

async fn open_to_a_website() -> Demo {
    let website = vec![WEBSITE.to_owned()];
    Demo::with(reports::routes(), |server| server.open_to(website))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_website_is_told_nothing_when_none_was_named() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let question = with_header(Method::OPTIONS, REPORTS, "origin", WEBSITE);
    let answer = demo.stranger().send(question).await;
    assert_eq!(answer.status, 401);
    assert_eq!(answer.header("access-control-allow-origin"), "");
    let answer = asked_with(&demo.signed_in_as("clinician"), "origin", WEBSITE).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.header("access-control-allow-origin"), "");
    assert_eq!(answer.header("vary"), "");
}

#[tokio::test]
async fn a_browser_may_ask_first_without_a_token() {
    let demo = open_to_a_website().await;
    let question = with_header(Method::OPTIONS, REPORTS, "origin", WEBSITE);
    let answer = demo.stranger().send(question).await;
    assert_eq!(answer.status, 204);
    assert!(answer.body.is_empty());
    for (name, value) in [
        ("access-control-allow-origin", WEBSITE),
        (
            "access-control-allow-methods",
            "GET,HEAD,POST,PUT,PATCH,DELETE",
        ),
        ("access-control-allow-headers", "authorization,content-type"),
        ("access-control-max-age", "600"),
        ("content-type", ""),
    ] {
        assert_eq!(answer.header(name), value, "{name}");
    }
    let vary: Vec<_> = answer.headers.get_all("vary").iter().collect();
    assert_eq!(vary, ["Access-Control-Request-Headers", "origin"]);
}

#[tokio::test]
async fn a_website_that_was_named_may_read_the_answer_and_still_needs_a_token() {
    let demo = open_to_a_website().await;
    let answer = asked_with(&demo.stranger(), "origin", WEBSITE).await;
    assert_eq!(answer.status, 401);
    assert_eq!(answer.header("access-control-allow-origin"), WEBSITE);
    let answer = asked_with(&demo.signed_in_as("clinician"), "origin", WEBSITE).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.header("access-control-allow-origin"), WEBSITE);
    assert_eq!(answer.header("vary"), "origin");
    assert_eq!(answer.header("access-control-allow-credentials"), "");
}

#[tokio::test]
async fn any_other_website_may_not() {
    let demo = open_to_a_website().await;
    let others = [
        "https://other.example.invalid",
        "https://emr.example.invalid.evil.invalid",
        "null",
    ];
    for other in others {
        let answer = asked_with(&demo.signed_in_as("clinician"), "origin", other).await;
        assert_eq!(answer.header("access-control-allow-origin"), "", "{other}");
        assert_eq!(answer.header("vary"), "origin", "{other}");
        let question = with_header(Method::OPTIONS, REPORTS, "origin", other);
        let answer = demo.stranger().send(question).await;
        assert_eq!(answer.header("access-control-allow-origin"), "", "{other}");
    }
}

#[tokio::test]
async fn the_log_has_a_line_for_each_request_and_no_query_in_it() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let answer = demo
        .signed_in_as("clinician")
        .get(&format!("{REPORTS}?pageSize=7"))
        .await;
    assert_eq!(answer.status, 200);
    let log = demo.log();
    assert_eq!(log.len(), 1, "{log:?}");
    let words: Vec<_> = log[0].split(' ').collect();
    let id = answer.header("x-request-id");
    assert!(words.len() == 5 && words[3].ends_with("ms"), "{log:?}");
    assert_eq!(
        [words[0], words[1], words[2], words[4]],
        ["GET", REPORTS, "200", id]
    );
}

#[tokio::test]
async fn without_anywhere_else_to_go_the_log_is_the_standard_output() {
    let lines = Arc::new(Mutex::new(0));
    let counted = Arc::clone(&lines);
    let count = Arc::new(move |_: &str| *counted.lock().unwrap() += 1);
    // The one that is not told to write elsewhere has nothing to count, and does not fail.
    for server in [without_database(), without_database().logging_to(count)] {
        let router = server.router().unwrap();
        let request = Request::builder()
            .uri("/healthz")
            .body(Body::empty())
            .unwrap();
        let answer = tower_service::Service::call(&mut router.clone(), request)
            .await
            .unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
    }
    assert_eq!(*lines.lock().unwrap(), 1);
}

#[tokio::test]
async fn a_request_cannot_be_meant_for_two_routes() {
    async fn nothing(_: &mut Caller) -> Result<Json<String>, Problem> {
        Ok(Json(String::new()))
    }
    let demo = Demo::new(Vec::new()).await.unwrap();
    let refused = |routes: [(Method, &str); 2]| {
        let routes = routes.map(|(method, path)| Route::unlisted(method, path, signed_in(nothing)));
        let tokens = DemoTokens::new(demo.database.clone(), demo.practice, false);
        let server = Server::new(
            demo.database.clone(),
            SignIn::Demo(Arc::new(tokens)),
            routes,
        );
        server.router().err()
    };
    let lines = "/notes/{id}/lines";
    let twice = refused([(Method::GET, lines), (Method::GET, lines)]);
    assert_eq!(twice.unwrap(), "two routes answer to GET /notes/{id}/lines");
    let otherwise = refused([(Method::GET, lines), (Method::POST, "/notes/{note}/lines")]);
    let same = "/notes/{id}/lines and /notes/{note}/lines are the same address";
    assert_eq!(otherwise.unwrap(), same);
    let ours = refused([(Method::GET, lines), (Method::GET, "/healthz")]);
    assert_eq!(ours.unwrap(), "two routes answer to GET /healthz");

    assert_eq!(refused([(Method::GET, lines), (Method::POST, lines)]), None);
    assert_eq!(
        refused([(Method::GET, lines), (Method::GET, "/notes/new/lines")]),
        None
    );
}

#[tokio::test]
async fn the_demo_people_are_called_what_the_practice_calls_them() {
    let demo = Demo::new(Vec::new()).await.unwrap();
    let tokens = DemoTokens::new(demo.database.clone(), demo.practice, true);
    for known in DEMO_STAFF.iter().chain([&DEMO_PATIENT]) {
        let person = tokens
            .who(known.token)
            .await
            .ok()
            .flatten()
            .expect(known.token);
        assert_eq!(person.name.as_deref(), Some(known.name));
        assert_eq!(person.roles, [known.role]);
    }
}

#[tokio::test]
async fn the_practice_can_be_in_the_middle_of_a_day() {
    let today = Day::from(date(2026, 8, 12));
    let demo = Demo::on(today, reports::routes()).await.unwrap();
    let visits = demo.rows::<Appointment>(&Filter::default()).await.unwrap();
    let here = [AppointmentStatus::Arrived, AppointmentStatus::Roomed];
    let is_here = |visit: &&Appointment| visit.start.day() == today && here.contains(&visit.status);
    assert!(visits.iter().filter(is_here).count() > 1);
    // All of them are in the building whose name an app shows.
    let sites = demo.rows::<Facility>(&Filter::default()).await.unwrap();
    let site = sites.iter().find(|site| site.name == DEMO_FACILITY);
    let site = site.unwrap().id;
    assert!(
        visits
            .iter()
            .filter(is_here)
            .all(|visit| visit.facility_id == site)
    );
    // It is a practice like the other one: the same people sign in, and the routes are there.
    let clinician = demo.signed_in_as("clinician");
    assert_eq!(clinician.get(REPORTS).await.status, 200);
}

/// It is the same server with the same checks, and it is in the same log.
#[tokio::test]
async fn something_in_the_same_program_can_ask_without_the_network() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    for (token, status) in [("dev-clinician-a", 200), ("nobody", 401)] {
        let request = Request::builder()
            .uri(REPORTS)
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        let answer = tower_service::Service::call(&mut demo.router(), request)
            .await
            .unwrap();
        assert_eq!(answer.status(), status);
        let line = format!("GET {REPORTS} {status} ");
        assert!(demo.log().iter().any(|told| told.starts_with(&line)));
    }
}

#[tokio::test]
async fn an_app_can_ask_the_demo_practice_over_the_network() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let address = demo.serve().await.unwrap();
    let address = address.strip_prefix("http://").unwrap().parse().unwrap();
    let people = [
        ("dev-clinician-a", "200 OK"),
        // Nobody in the demo practice has this role, and an app has to be tried with it all the same.
        ("token-of-admin", "200 OK"),
        ("token-of-nobody", "401 Unauthorized"),
    ];
    for (place, (token, status)) in people.into_iter().enumerate() {
        let request = format!(
            "GET {REPORTS} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\
             Authorization: Bearer {token}\r\n\r\n"
        );
        let answer = said(address, &request).await;
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{place}: {answer}"
        );
    }
}
