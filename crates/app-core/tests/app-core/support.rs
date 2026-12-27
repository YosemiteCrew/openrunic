//! Small apps to test with, and what a step says that fails.

use std::future::poll_fn;
use std::hash::{BuildHasher, RandomState};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::Poll;

use axum::Router;
use axum::http::{Method, StatusCode, Uri};
use axum::routing::{any, get};
use maud::{Html, html};
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_app_core::{
    Answer, App, Asked, Change, Entry, Failure, Form, Guest, Link, Message, Mistakes, Page, Person,
    PostForm, Reason, Reply, SIGN_IN, Visit, field, name, sign_in_server, sign_in_server_address,
};
use openrunic_ui::Button;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Every request that a form or a link has sent: `POST /people name=Tess`.
#[derive(Clone, Default)]
pub struct Received(Arc<Mutex<Vec<String>>>);

impl Received {
    /// The last one.
    pub fn last(&self) -> String {
        self.0.lock().unwrap().last().cloned().unwrap_or_default()
    }

    /// How many there were.
    pub fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

/// Somebody who looks at a page with this on it. Whatever they send to another address is only written down.
pub async fn shown_and_received(body: Html) -> (Visitor, Received) {
    let api = StandIn::start().await;
    let received = Received::default();
    let write = received.clone();
    let page = move |_: Visit| async move { Answer::Ok(Page::new("Test", body)) };
    let take = move |method: Method, address: Uri, body: String| async move {
        let line = format!("{method} {address} {body}");
        write.0.lock().unwrap().push(line.trim_end().to_owned());
        StatusCode::NO_CONTENT
    };
    let pages = Router::new()
        .route("/", get(page))
        .route("/{*rest}", any(take));
    let mut visitor = Server::new(testing::app(pages), &api).signed_in("clinician");
    visitor.open("/").await;
    (visitor, received)
}

/// Somebody who looks at a page with this on it.
pub async fn shown(body: Html) -> Visitor {
    shown_and_received(body).await.0
}

/// Where the API has the people of the small app.
pub const PEOPLE: &str = "/bff/v0/people";

/// Where the API says who somebody is.
pub const ME: &str = "/bff/v0/me";

/// An app like the two real ones, small enough to see all of it: a first page, a list with a form to add
/// somebody to it, a page that breaks, and one for signing in.
pub fn app() -> App {
    App {
        cookies: "test",
        home: "/people",
        open: &["/about"],
        ..testing::app(
            Router::new()
                .route("/people", get(people).post(add))
                .route("/about", get(about))
                .route("/breaks", get(breaks))
                .route("/answers-a-form-with-a-page", get(people).post(people))
                .route("/file", get(file))
                .route(SIGN_IN, get(enter).post(entered))
                .merge(sign_in_server()),
        )
    }
}

async fn people(visit: Visit) -> Answer {
    let people: Vec<String> = visit.get(PEOPLE).await?;
    let new = NewPerson::default();
    Ok(list(&visit, &people, &Form::new(&new)))
}

/// Somebody to add to the list.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NewPerson {
    full_name: String,
}

fn list(visit: &Visit, people: &[String], form: &Form<NewPerson>) -> Page {
    let t = visit.t;
    let body = html! {
        ul { @for person in people { li { (person) } } }
        (PostForm::new(t, form, "/people", html! {
            (field!(form.full_name).input("Full name"))
            (Button { label: "Add", ..Button::default() })
        }))
        p { "Signed in as " (visit.person.display_name) }
        p { "Roles: " (visit.person.roles.join(", ")) }
    };
    Page::new("People", body)
}

async fn add(change: Change<NewPerson>) -> Answer<Reply> {
    let mut mistakes = Mistakes::default();
    if change.values.full_name.is_empty() {
        let person = &change.values;
        mistakes.at(name!(person.full_name), "Enter a name.");
    } else {
        match change.post::<Value>(PEOPLE, &change.values).await {
            Ok(added) => {
                let name = added["fullName"].as_str().unwrap_or_default();
                let message = Message {
                    link: Some(Link::new("Open", "/people?open=1")),
                    ..Message::done("Added", format!("{name} is on the list."))
                };
                return change.done("/people", message);
            }
            Err(refused) => mistakes = refused,
        }
    }
    let page = list(&change, &[], &change.form(&mistakes));
    change.again(&mistakes, page)
}

async fn about(guest: Guest) -> Answer {
    let who = guest.person.map_or("nobody", |_| "somebody");
    Ok(alone("About", html! { p { "Open to " (who) "." } }))
}

/// A page without the app around it.
fn alone(title: &str, body: Html) -> Page {
    Page::new(title, html! { main id="main" { h1 { (title) } (body) } })
}

async fn breaks(_: Visit) -> Answer {
    panic!("this page breaks on purpose")
}

async fn file(_: Visit) -> Reply {
    Reply::file(
        "list of \"all\"\r\nSet-Cookie: a=b.csv",
        "text/csv",
        b"name\n".to_vec(),
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Coming {
    next: Option<String>,
    reason: Option<Reason>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Token {
    token: String,
    next: Option<String>,
}

async fn enter(guest: Guest, Asked(coming): Asked<Coming>) -> Answer {
    let token = Token {
        token: String::new(),
        next: coming.next,
    };
    Ok(entrance(&guest, &Form::new(&token), coming.reason))
}

async fn entered(entry: Entry<Token>) -> Answer<Reply> {
    let Token { token, next } = &entry.values;
    let who: Result<Value, Failure> = entry.get(token, ME).await;
    match who {
        Ok(who) => {
            let person = Person {
                subject: who["subject"].as_str().unwrap_or_default().to_owned(),
                display_name: who["name"].as_str().unwrap_or_default().to_owned(),
                roles: vec!["clinician".to_owned()],
            };
            entry.enter(token.clone(), person, next.as_deref())
        }
        Err(failure) => {
            let mistakes = Mistakes::from(failure);
            let page = entrance(&entry, &entry.form(&mistakes), None);
            entry.again(page)
        }
    }
}

fn entrance(guest: &Guest, form: &Form<Token>, reason: Option<Reason>) -> Page {
    let next = form.values.next.as_deref();
    let body = html! {
        @if let Some(reason) = reason { p { "Reason: " (format!("{reason:?}")) } }
        (PostForm::new(guest.t, form, SIGN_IN, html! {
            (field!(form.token).input("Token"))
            @if let Some(next) = next { input type="hidden" name="next" value=(next); }
            (Button { label: "Sign in", ..Button::default() })
        }))
        @if guest.settings().has_sign_in_server() {
            a href=(sign_in_server_address(next)) data-plain { "Sign in elsewhere" }
        }
    };
    alone("Sign in", body)
}

/// An API that knows one person, by the token `good-token`, and has two people on its list.
pub async fn api() -> StandIn {
    let api = StandIn::start().await;
    api.answers(
        "GET",
        ME,
        &json!({ "subject": "u-1", "name": "Dr. Alex Example" }),
    );
    api.answers("GET", PEOPLE, &["Tess", "Boris"]);
    api
}

/// A server that answers the first request with these bytes and hangs up.
pub fn says(answer: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let (mut asked, mut part) = (Vec::new(), [0; 1024]);
        // All of the question is read first. Hanging up before would break the connection for both.
        while !is_complete(&asked) {
            let length = socket.read(&mut part).unwrap();
            asked.extend_from_slice(&part[..length]);
        }
        socket.write_all(answer.as_bytes()).unwrap();
    });
    address
}

fn is_complete(asked: &[u8]) -> bool {
    let asked = String::from_utf8_lossy(asked).to_lowercase();
    let Some((head, body)) = asked.split_once("\r\n\r\n") else {
        return false;
    };
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length: "));
    body.len() >= length.map_or(0, |length| length.parse().unwrap())
}

/// A key or a password that nobody has seen before.
pub fn made_up() -> String {
    format!("{:016x}", RandomState::new().hash_one(()))
}

/// What a step says when it ends the test. The step has to fail.
#[track_caller]
pub fn complaint(step: impl FnOnce()) -> String {
    said(catch_unwind(AssertUnwindSafe(step)).err())
}

/// The same for one that waits for something.
pub async fn complaint_of(step: impl Future<Output = ()>) -> String {
    let mut step = pin!(step);
    let ended =
        poll_fn(
            |context| match catch_unwind(AssertUnwindSafe(|| step.as_mut().poll(context))) {
                Ok(polled) => polled.map(|()| None),
                Err(panic) => Poll::Ready(Some(panic)),
            },
        );
    said(ended.await)
}

#[track_caller]
fn said(panic: Option<Box<dyn std::any::Any + Send>>) -> String {
    let panic = panic.expect("the step should have ended the test");
    *panic.downcast::<String>().expect("it should say why")
}
