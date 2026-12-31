//! What the API is asked, and what is made of its answers.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::ConnectInfo;
use axum::http::Request;
use axum::response;
use axum::routing::{get, post};
use maud::html;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_app_core::{
    Answer, Asked, Change, Entry, Failure, Form, Id, Mistakes, Page, Person, PostForm, Reply,
    SIGN_IN, Visit, field,
};
use openrunic_ui::Button;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::support::{complaint_of, says};

const NUMBERS: &str = "/bff/v0/numbers";
const NAMES: &str = "/bff/v0/names";
const CHECK: &str = "/bff/v0/check";
const SEEN: &str = "/bff/v0/numbers/seen";
const TURNS: &str = "/bff/v0/agent/turns";

/// What a page asks for.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Filter {
    q: Option<String>,
    is_active: Option<bool>,
    status: Vec<String>,
    newest: Option<u32>,
}

async fn some(visit: Visit) -> Answer {
    let filter = Filter {
        q: Some("O'Shea & Söhne".to_owned()),
        is_active: Some(true),
        status: vec!["OPEN".to_owned(), "HELD".to_owned()],
        newest: None,
    };
    let found: Vec<u32> = visit.find(NUMBERS, &filter).await?;
    Ok(Page::new("Some", html! { p { (format!("{found:?}")) } }))
}

/// A page that makes a path out of what somebody typed, which none should.
async fn typed(visit: Visit, Asked(filter): Asked<Filter>) -> Answer {
    visit
        .get(&format!("{NUMBERS}/{}", filter.q.unwrap_or_default()))
        .await
        .map(|()| Page::new("Typed", html! {}))
}

/// Finishes something, which needs no words.
async fn finished(change: Change<()>) -> Answer<Reply> {
    let _: Value = change.check(CHECK, &()).await?;
    change.go("/")
}

#[tokio::test]
async fn whoever_has_nothing_to_say_sends_nothing() {
    let api = StandIn::start().await;
    api.answers("POST", CHECK, &json!({}));
    let app = testing::app(Router::new().route("/finish", post(finished)));
    let form = Request::post("/finish").header("sec-fetch-site", "same-origin");
    let mut visitor = Server::new(app, &api).signed_in("clinician");
    let answer = visitor.send(form.body(String::new()).unwrap()).await;
    assert_eq!(answer.status(), 303);
    assert_eq!(api.took("POST", CHECK).body, "");
}

/// A page about one thing whose identifier is a word.
async fn one(visit: Visit, Id(id): Id<String>) -> Answer {
    let details: Answer<()> = visit.get(&format!("{NUMBERS}/{id}/details")).await;
    details.map(|()| Page::new(id, html! {}))
}

async fn all(visit: Visit) -> Answer {
    let found: Vec<u32> = visit.all(NUMBERS, &()).await?;
    Ok(Page::new("All", html! { p { (format!("{found:?}")) } }))
}

/// How many names to ask for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Many {
    many: u32,
}

async fn named(visit: Visit, Asked(asked): Asked<Many>) -> Answer {
    // Each one twice, the way a list of results repeats its patients.
    let ids = (0..asked.many)
        .chain(0..asked.many)
        .map(|number| Uuid::from_u128(number.into()));
    let names: Vec<String> = visit.named(NAMES, ids).await;
    Ok(Page::new("Named", html! { p { (names.join(" and ")) } }))
}

/// A page with something new on it.
async fn news(visit: Visit) -> Answer {
    visit.seen(SEEN).await;
    Ok(Page::new("News", html! { p { "Something new." } }))
}

async fn change(change: Change<()>) -> Answer<Reply> {
    let made: Result<(), Mistakes> = change.patch(NUMBERS, &json!({ "isActive": false })).await;
    let said = if made.is_ok() {
        "It is done."
    } else {
        "It is not done."
    };
    change.ask(Page::new("Change", html! { p { (said) } }))
}

/// A page that asks something which is too long for an address.
async fn check(change: Change<()>) -> Answer<Reply> {
    let question = json!({ "display": "Amoxicillin 500 mg" });
    let answer: Answer<Vec<String>> = change.check(CHECK, &question).await;
    let said = match answer {
        Ok(found) => format!("Found: {}", found.join(", ")),
        Err(failure) => failure.explained(change.t, "the check").1,
    };
    change.ask(Page::new("Check", html! { p { (said) } }))
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
struct Question {
    question: String,
}

/// What the assistant says, bit by bit.
#[derive(Deserialize)]
struct Said {
    text: String,
}

async fn conversation(visit: Visit) -> Answer {
    Ok(answered(&visit, &Form::new(&Question::default()), ""))
}

async fn ask(change: Change<Question>) -> Answer<Reply> {
    let question = json!({ "message": change.values.question });
    let mut events = match change.stream(TURNS, &question).await {
        Ok(events) => events,
        Err(mistakes) => {
            let page = answered(&change, &change.form(&mistakes), "");
            return change.again(&mistakes, page);
        }
    };
    if change.takes_pieces() {
        return change.pieces("#answer", "this answer", async move |pieces| {
            pieces.replace_if_stopped("#state", html! { "Stopped." });
            pieces.replace_if_lost("#state", html! { "Lost." });
            while let Some(said) = events.next::<Said>().await? {
                pieces.append("#answer", html! { (said.text) });
            }
            pieces.replace("#state", html! { "Done." });
            Ok(())
        });
    }
    let mut text = String::new();
    while let Some(said) = events.next::<Said>().await? {
        text += &said.text;
    }
    let nothing = Mistakes::default();
    change.ask(answered(&change, &change.form(&nothing), &text))
}

fn answered(visit: &Visit, form: &Form<Question>, text: &str) -> Page {
    let body = html! {
        p id="answer" { (text) }
        p id="state" {}
        (PostForm {
            stream: true,
            ..PostForm::new(visit.t, form, "/ask", html! {
                (field!(form.question).input("Question"))
                (Button { label: "Ask", ..Button::default() })
            })
        })
    };
    Page::new("Assistant", body)
}

/// Something that the program in the browser asks for by itself.
async fn pass(_: Change<()>) -> Answer<Reply> {
    Reply::json(&json!({ "credential": "only once" }))
}

/// Signs in whoever has a token that the API takes, and says what it said otherwise.
async fn enter(entry: Entry<Question>) -> Answer<Reply> {
    let known: Result<Value, Failure> = entry.get(&entry.values.question, "/bff/v0/me").await;
    let said = known.map_or_else(
        |failure| format!("{:?}", failure.kind),
        |_| "somebody".to_owned(),
    );
    entry.again(Page::new(
        "Sign in",
        html! { main id="main" { h1 { "Sign in" } p { (said) } } },
    ))
}

async fn server() -> (StandIn, Server) {
    let api = StandIn::start().await;
    let server = with(api.address());
    (api, server)
}

fn with(api: &str) -> Server {
    let pages = Router::new()
        .route("/some", get(some))
        .route("/typed", get(typed))
        .route("/one/{id}", get(one))
        .route("/all", get(all))
        .route("/named", get(named))
        .route("/news", get(news))
        .route("/change", post(change))
        .route("/check", post(check))
        .route("/ask", get(conversation).post(ask))
        .route("/pass", post(pass))
        .route(SIGN_IN, post(enter));
    Server::with(testing::app(pages), &[("OPENRUNIC_API_INTERNAL_URL", api)])
}

/// Sends a form from one of our pages.
async fn sends(
    visitor: &mut Visitor,
    address: &str,
    body: &str,
    more: &[(&str, &str)],
) -> (u16, String) {
    let mut request = Request::post(address)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded");
    for (name, value) in more {
        request = request.header(*name, *value);
    }
    let answer = visitor.send(request.body(body.to_owned()).unwrap()).await;
    (
        answer.status().as_u16(),
        String::from_utf8(answer.into_body()).unwrap(),
    )
}

#[tokio::test]
async fn the_api_is_asked_in_the_name_of_whoever_is_there() {
    let (api, server) = server().await;
    api.answers("GET", NUMBERS, &[1]);
    for name in ["ana", "boris"] {
        let person = Person {
            subject: name.to_owned(),
            display_name: name.to_owned(),
        };
        let token = format!("token-of-{name}");
        server.signed_in_as(person, &token).open("/some").await;
        assert_eq!(api.took("GET", NUMBERS).token, Some(token));
    }
}

#[tokio::test]
async fn a_filter_says_what_counts_and_nothing_about_the_rest() {
    let (api, server) = server().await;
    api.answers("GET", NUMBERS, &[1]);
    server.signed_in("clinician").open("/some").await;
    let address = api.took("GET", NUMBERS).address;
    let query = address.split_once('?').unwrap().1;
    let query: BTreeMap<_, _> = form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let expected = [
        ("isActive", "true"),
        ("q", "O'Shea & Söhne"),
        ("status", "OPEN,HELD"),
    ];
    assert_eq!(
        query,
        expected
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into()
    );
}

#[tokio::test]
async fn a_list_that_has_to_be_complete_is_read_to_its_end() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    let page = |number: u32, all: u32, rows: &[u32]| {
        let address = format!("{NUMBERS}?page={number}&pageSize=100");
        api.answers(
            "GET",
            &address,
            &json!({ "data": rows, "page": { "total": 4, "totalPages": all } }),
        );
    };
    page(1, 3, &[1, 2]);
    page(2, 3, &[3]);
    page(3, 3, &[4]);
    visitor.open("/all").await;
    visitor.sees("[1, 2, 3, 4]");
    assert_eq!(api.asked().len(), 3);
    // An API that has lost count does not keep anybody here.
    page(1, 900, &[1, 2]);
    page(2, 900, &[]);
    visitor.open("/all").await;
    visitor.sees("[1, 2]");
    assert_eq!(api.asked().len(), 5);
    page(1, 0, &[]);
    visitor.open("/all").await;
    visitor.sees("[]");
    assert_eq!(api.asked().len(), 6);
    // Half of the medicines of a patient look like all of them.
    page(1, 3, &[1, 2]);
    api.is_silent("GET", &format!("{NUMBERS}?page=2&pageSize=100"));
    visitor.open("/all").await;
    assert_eq!(visitor.status(), 503);
    visitor.does_not_see("[1, 2");
}

/// Whoever signs one of the first hundred results moves everything behind it one place forward, and the first row of the
/// next page is on none.
#[tokio::test]
async fn a_list_that_changes_while_it_is_read_is_read_again() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    let address = |page: u32| format!("{NUMBERS}?page={page}&pageSize=100");
    let page = |total: u32, rows: &[u32]| json!({ "data": rows, "page": { "total": total, "totalPages": 2 } });
    // The 2 has gone when the second page is asked for, so the 4 is on the first one by then.
    api.answers("GET", &address(1), &page(4, &[1, 3, 4]));
    api.answers("GET", &address(2), &page(4, &[5]));
    api.answers_once("GET", &address(1), &page(5, &[1, 2, 3]));
    visitor.open("/all").await;
    visitor.sees("[1, 3, 4, 5]");
    assert_eq!(api.asked().len(), 4);
    // One that never holds still is not taken for a whole one, and nobody waits for it for ever.
    api.answers("GET", &address(1), &page(5, &[1, 2, 3]));
    visitor.open("/all").await;
    assert_eq!(visitor.status(), 500);
    visitor.does_not_see("[1, ");
    assert_eq!(api.asked().len(), 4 + 10);
}

#[tokio::test]
async fn an_identifier_cannot_lead_to_another_route_of_the_api() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    let words = [
        "7%2F8",
        "..",
        "%2E%2E",
        "%2e%2e%2fusers",
        "7%3Fall=true",
        "7%23",
        "7%5C8",
        "7%0A8",
        "7%2525",
        "%C3%BC",
        ".7",
    ];
    // What somebody typed somewhere else is no better.
    let typed = [
        "../users",
        "7/../../users",
        "%2e%2e/users",
        "7#",
        "7\\..\\users",
        "7 8",
    ];
    let typed = typed.map(|q| {
        let q = Some(q.to_owned());
        openrunic_app_core::address(
            "/typed",
            &Filter {
                q,
                ..Filter::default()
            },
        )
    });
    for address in words
        .map(|word| format!("/one/{word}"))
        .into_iter()
        .chain(typed)
    {
        let request = Request::get(&address).body(String::new()).unwrap();
        assert_eq!(visitor.send(request).await.status(), 404, "{address}");
    }
    assert!(api.asked().is_empty(), "{:?}", api.asked());
    api.answers("GET", "/bff/v0/numbers/cms122v13.1:a_b-C/details", &());
    visitor.open("/one/cms122v13.1:a_b-C").await;
    assert_eq!(visitor.status(), 200);
}

#[tokio::test]
async fn nobody_can_write_a_line_of_their_own_into_the_log() {
    let (_, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor
        .open("/typed?q=7%0D%0Athe%09session%1B%5B2Jof%0Aadministrator")
        .await;
    let log = server.log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(
        log[0].starts_with("a page asked the API for /bff/v0/numbers/7"),
        "{log:?}"
    );
    assert!(!log[0].contains(char::is_control), "{log:?}");
}

#[tokio::test]
async fn nothing_that_was_typed_cuts_a_path_of_the_api_short() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    for typed in ["%23", "7%23", "7%23/more"] {
        visitor.open(&format!("/typed?q={typed}")).await;
        assert_eq!(visitor.status(), 404, "{typed}");
    }
    assert!(api.asked().is_empty(), "{:?}", api.asked());
}

#[tokio::test]
async fn the_names_for_a_list_are_one_question() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.answers(
        "GET",
        NAMES,
        &json!({ "data": ["Tess", "Boris"], "page": { "total": 2, "totalPages": 1 } }),
    );
    visitor.open("/named?many=2").await;
    visitor.sees("Tess and Boris");
    let ids = format!("{}%2C{}", Uuid::from_u128(0), Uuid::from_u128(1));
    assert_eq!(api.asked().len(), 1);
    assert!(
        api.took("GET", NAMES)
            .address
            .contains(&format!("ids={ids}&")),
        "{:?}",
        api.asked()
    );
    visitor.open("/named?many=0").await;
    assert_eq!(api.asked().len(), 1, "there is nobody to ask for");
    // A list of work without the names is still a list of work.
    api.is_silent("GET", NAMES);
    visitor.open("/named?many=2").await;
    assert_eq!(visitor.status(), 200);
    visitor.does_not_see("Tess");
}

/// The API refuses to name more than a hundred at once. Whoever was left out would be missing on the page without a word.
#[tokio::test]
async fn the_names_for_a_long_list_are_as_many_questions_as_it_takes() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    let rows = |names: &[&str]| json!({ "data": names, "page": { "total": names.len(), "totalPages": 1 } });
    api.answers("GET", NAMES, &rows(&["Tess"]));
    visitor.open("/named?many=250").await;
    visitor.sees("Tess and Tess and Tess");
    let asked: Vec<Vec<String>> = api
        .asked()
        .iter()
        .map(|asked| ids_in(&asked.address))
        .collect();
    let counts: Vec<usize> = asked.iter().map(Vec::len).collect();
    assert_eq!(counts, [100, 100, 50]);
    assert_eq!(BTreeSet::from_iter(asked.concat()).len(), 250);
    // Those that did come are still there when the others did not.
    api.is_silent("GET", NAMES);
    api.answers_once("GET", NAMES, &rows(&["Boris"]));
    visitor.open("/named?many=250").await;
    visitor.sees("Boris");
    visitor.does_not_see("Tess");
}

/// The identifiers that somebody has asked the API about.
fn ids_in(address: &str) -> Vec<String> {
    let (_, ids) = address.split_once("ids=").unwrap();
    let ids = ids.split('&').next().unwrap();
    ids.split("%2C").map(str::to_owned).collect()
}

/// Somebody else changes a record between two looks at it.
#[tokio::test]
async fn a_stand_in_can_change_its_answer_after_the_next_question() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    let names = |name: &str| json!({ "data": [name], "page": { "total": 1, "totalPages": 1 } });
    api.answers("GET", NAMES, &names("Boris"));
    api.answers_once("GET", NAMES, &names("Tess"));
    for name in ["Tess", "Boris", "Boris"] {
        visitor.open("/named?many=1").await;
        visitor.sees(name);
    }
}

/// A computer has only so many ports, and many tests run on it at the same time.
#[tokio::test]
async fn a_stand_in_does_not_open_a_connection_for_each_question_that_it_passes_on() {
    let callers = Arc::new(Mutex::new(BTreeSet::new()));
    let seen = callers.clone();
    let real = async move |ConnectInfo(caller): ConnectInfo<SocketAddr>| {
        seen.lock().unwrap().insert(caller);
        "[]"
    };
    let real = Router::new().route(NUMBERS, get(real));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let real = real.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, real).await });
    let api = StandIn::before(&address).await;
    for _ in 0..20 {
        let answer = reqwest::get(format!("{}{NUMBERS}", api.address()));
        assert_eq!(answer.await.unwrap().text().await.unwrap(), "[]");
    }
    let connections = callers.lock().unwrap().len();
    assert!(
        connections < 5,
        "{connections} connections for 20 questions"
    );
}

#[tokio::test]
async fn a_token_goes_to_the_api_and_nowhere_else() {
    let elsewhere = StandIn::start().await;
    let location = format!("{}{NUMBERS}", elsewhere.address());
    let address = says(format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"
    ));
    let mut visitor = with(&address).signed_in("clinician");
    visitor.open("/some").await;
    assert_eq!(visitor.status(), 500);
    assert!(elsewhere.asked().is_empty(), "{:?}", elsewhere.asked());
}

#[tokio::test]
async fn whom_somebody_looks_for_is_in_no_log() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.is_silent("GET", NUMBERS);
    visitor.open("/some").await;
    api.answers("GET", NUMBERS, &json!({ "name": "O'Shea" }));
    visitor.open("/some").await;
    let log = server.log();
    assert_eq!(log.len(), 2, "{log:?}");
    assert!(
        log.iter()
            .all(|line| line.contains(NUMBERS) && !line.contains("Shea")),
        "{log:?}"
    );
}

#[tokio::test]
async fn a_change_can_be_answered_with_nothing_but_that_it_is_made() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.says_text("PATCH", NUMBERS, 204, "");
    let (status, page) = sends(&mut visitor, "/change", "", &[]).await;
    assert_eq!(status, 200);
    assert!(page.contains("It is done."), "{page}");
    assert_eq!(
        api.took("PATCH", NUMBERS).json(),
        json!({ "isActive": false })
    );
    api.says("PATCH", NUMBERS, 409, &json!({ "title": "Conflict" }));
    assert!(
        sends(&mut visitor, "/change", "", &[])
            .await
            .1
            .contains("It is not done.")
    );
}

#[tokio::test]
async fn the_api_is_told_what_was_shown_and_the_page_stands_without_its_answer() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("patient-portal");
    let steps: [fn(&StandIn); 4] = [
        |api| api.answers("POST", SEEN, &json!({ "readAt": "2026-08-12T10:20:00Z" })),
        |api| api.says_text("POST", SEEN, 204, ""),
        |api| api.says("POST", SEEN, 409, &json!({ "title": "Conflict" })),
        |api| api.is_silent("POST", SEEN),
    ];
    for (told, step) in (1..).zip(steps) {
        step(&api);
        visitor.open("/news").await;
        assert_eq!(visitor.status(), 200);
        visitor.sees("Something new.");
        let asked = api.asked();
        assert_eq!(asked.len(), told);
        let last = &asked[told - 1];
        assert_eq!((&*last.method, &*last.address), ("POST", SEEN));
        assert_eq!(last.body, "");
    }
}

#[tokio::test]
async fn what_only_asks_is_posted_and_its_failure_is_something_to_say() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.answers("POST", CHECK, &json!(["Penicillin"]));
    let (status, page) = sends(&mut visitor, "/check", "", &[]).await;
    assert_eq!(status, 200);
    assert!(page.contains("Found: Penicillin"), "{page}");
    assert_eq!(
        api.took("POST", CHECK).json(),
        json!({ "display": "Amoxicillin 500 mg" })
    );
    api.is_silent("POST", CHECK);
    let (status, page) = sends(&mut visitor, "/check", "", &[]).await;
    assert_eq!(status, 200);
    assert!(page.contains("the check did not load"), "{page}");
}

#[tokio::test]
async fn a_token_that_somebody_types_is_shown_to_the_api_as_it_is() {
    let (api, server) = server().await;
    let mut visitor = server.visitor();
    api.answers("GET", "/bff/v0/me", &json!({}));
    assert!(
        sends(&mut visitor, "/sign-in", "question=typed", &[])
            .await
            .1
            .contains("somebody")
    );
    assert_eq!(
        api.took("GET", "/bff/v0/me").token.as_deref(),
        Some("typed")
    );
    api.says(
        "GET",
        "/bff/v0/me",
        401,
        &json!({ "title": "Unauthorized" }),
    );
    assert!(
        sends(&mut visitor, "/sign-in", "question=typed", &[])
            .await
            .1
            .contains("SignedOut")
    );
    // A line break in it would begin another header.
    let asked = api.asked().len();
    assert!(
        sends(&mut visitor, "/sign-in", "question=a%0D%0AX-More:+b", &[])
            .await
            .1
            .contains("Unreachable")
    );
    assert_eq!(api.asked().len(), asked);
}

/// An answer as the assistant gives it: the ends of the lines are of both kinds, one value stands on two of them,
/// there are lines and values that say nothing, and the last one is not ended.
const PIECES: &str = "data: {\"text\":\"One \"}\r\n\r\nevent: said\nid: 4\n: a remark\ndata: {\"text\":\n\
                      data: \"two \"}\n\ndata: made up\n\ndata: {\"step\":1}\n\ndata:{\"text\":\"<three>\"}";

#[tokio::test]
async fn an_answer_that_comes_bit_by_bit_is_written_bit_by_bit() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.says_text("POST", TURNS, 200, PIECES);
    let stream = [("x-openrunic-stream", "1")];
    let request = Request::post("/ask")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        // Packed, the first piece would wait for the last one.
        .header("accept-encoding", "gzip")
        .header(stream[0].0, stream[0].1);
    let answer = visitor
        .send(request.body("question=Why".to_owned()).unwrap())
        .await;
    for (name, value) in [
        ("content-type", "text/html; charset=utf-8"),
        ("x-openrunic-stream", "1"),
        ("cache-control", "no-store"),
    ] {
        assert_eq!(answer.headers()[name], value, "{name}");
    }
    assert_eq!(
        String::from_utf8(answer.into_body()).unwrap(),
        concat!(
            r##"<template data-into="#state" data-how="replace" data-when="stopped">Stopped.</template>"##,
            r##"<template data-into="#state" data-how="replace" data-when="lost">Lost.</template>"##,
            r##"<template data-into="#answer" data-how="append">One </template>"##,
            r##"<template data-into="#answer" data-how="append">two </template>"##,
            r##"<template data-into="#answer" data-how="append">&lt;three&gt;</template>"##,
            r##"<template data-into="#state" data-how="replace">Done.</template>"##,
        )
    );
    assert_eq!(api.took("POST", TURNS).json(), json!({ "message": "Why" }));
}

#[tokio::test]
async fn without_the_program_the_whole_answer_is_one_page() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.says_text("POST", TURNS, 200, PIECES);
    visitor.open("/ask").await;
    visitor.fill("Question", "Why");
    visitor.press("Ask").await;
    visitor.sees("One two <three>");
    // An API that does not even begin has refused, and the question is still there.
    api.says("POST", TURNS, 403, &json!({ "title": "Forbidden" }));
    visitor.press("Ask").await;
    assert_eq!(visitor.status(), 422);
    visitor.find(Role::Alert).says("Your role cannot open this");
    assert_eq!(visitor.find("Question").value(), "Why");
}

#[tokio::test]
async fn an_event_that_arrives_in_two_halves_is_one_event() {
    let parts = [
        "data: {\"te",
        "xt\":\"One \"}\r",
        "\n\r",
        "\ndata: {\"text\":\"two\"}\n\n",
    ];
    let parts = parts.map(|part| format!("{:x}\r\n{part}\r\n", part.len()));
    let head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
    let server = with(&says(format!("{head}{}0\r\n\r\n", parts.concat())));
    let mut visitor = server.signed_in("clinician");
    let (status, said) = sends(&mut visitor, "/ask", "question=Why", &[]).await;
    assert_eq!(status, 200);
    assert!(said.contains("One two"), "{said}");
}

#[tokio::test]
async fn with_the_program_every_piece_of_the_answer_stands_where_it_belongs() {
    let (api, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor.takes_pieces();
    api.says_text("POST", TURNS, 200, PIECES);
    visitor.open("/ask").await;
    visitor.fill("Question", "Why");
    visitor.press("Ask").await;
    visitor.sees("One two <three>");
    visitor.sees("Done.");
    // It was sent, so the field is empty again.
    assert_eq!(visitor.find("Question").value(), "");
    visitor.open("/ask").await;
    visitor.fill("Question", "Why not");
    visitor.stops_at("One two");
    visitor.press("Ask").await;
    visitor.sees("Stopped.");
    visitor.does_not_see("<three>");
    // Nobody can stop at something that is never said.
    visitor.open("/ask").await;
    visitor.fill("Question", "Why at all");
    visitor.stops_at("Four");
    let said = complaint_of(visitor.press("Ask")).await;
    assert!(said.contains("“Four” never stood on the page"), "{said}");
}

#[tokio::test]
async fn a_dialog_that_an_answer_has_replaced_covers_nothing_any_more() {
    let page = async |_: Visit| -> Answer {
        let body = html! {
            button { "Beside" }
            div id="place" {
                dialog aria-label="Assistant" data-modal open {
                    form method="post" action="/" data-stream { button { "Ask" } }
                }
            }
        };
        Ok(Page::new("Test", body))
    };
    let answer = async || {
        let piece = r##"<template data-into="#place" data-how="replace">Done.</template>"##;
        ([("x-openrunic-stream", "1")], response::Html(piece))
    };
    let app = testing::app(Router::new().route("/", get(page).post(answer)));
    let mut visitor = Server::new(app, &StandIn::start().await).signed_in("clinician");
    visitor.takes_pieces();
    visitor.open("/").await;
    visitor.finds_no("Beside");
    visitor.press("Ask").await;
    visitor.sees("Done.");
    assert_eq!(visitor.find("Beside").name(), "Beside");
}

#[tokio::test]
async fn what_the_program_asks_for_by_itself_is_no_page() {
    let (_, server) = server().await;
    let mut visitor = server.signed_in("clinician");
    let request = Request::post("/pass").header("sec-fetch-site", "same-origin");
    let answer = visitor.send(request.body("").unwrap()).await;
    assert_eq!(answer.headers()["content-type"], "application/json");
    assert_eq!(answer.headers()["cache-control"], "no-store");
    assert_eq!(answer.body(), br#"{"credential":"only once"}"#);
}

#[tokio::test]
async fn an_answer_that_breaks_off_says_so_where_it_was_to_stand() {
    let broken = || {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
        let first = "data: {\"text\":\"One \"}\n\n";
        // The length of the next part is there, and the part is not.
        says(format!(
            "{head}{:x}\r\n{first}\r\n40\r\ndata: ",
            first.len()
        ))
    };
    let server = with(&broken());
    let mut visitor = server.signed_in("clinician");
    let (_, said) = sends(
        &mut visitor,
        "/ask",
        "question=Why",
        &[("x-openrunic-stream", "1")],
    )
    .await;
    let (before, after) = said
        .split_once("One </template>")
        .expect("what came is not taken back");
    assert!(before.contains("Stopped."));
    assert!(
        after.starts_with(r##"<template data-into="#answer" data-how="append">"##),
        "{after}"
    );
    assert!(
        after.contains("openrunic could not reach the server, so this answer did not load."),
        "{after}"
    );
    assert!(!after.contains("Done."), "{after}");
    let log = server.log();
    let why = log[0].strip_prefix("the API did not answer /bff/v0/agent/turns: ");
    assert!(why.is_some_and(|why| !why.is_empty()), "{log:?}");
    // As one page it is no answer at all.
    let mut visitor = with(&broken()).signed_in("clinician");
    assert_eq!(
        sends(&mut visitor, "/ask", "question=Why", &[]).await.0,
        503
    );
}
