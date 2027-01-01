//! Whose form it is: what somebody types while their session ends, and a page that somebody has left open.

use axum::Router;
use axum::http::Request;
use axum::http::request::Builder;
use axum::routing::{get, post};
use jiff::SignedDuration;
use maud::html;
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_app_core::{
    Answer, Change, Form, IDLE, Mistakes, Page, PostForm, Reply, SIGN_OUT, Visit, field,
};
use openrunic_ui::Button;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::task::yield_now;

/// Where the API keeps the note.
const KEPT: &str = "/bff/v0/note";

/// Where it keeps whom the note is about.
const PATIENT: &str = "/bff/v0/patient";

const TEXT: &str = "Rash on <b>both</b> arms & neck.\nNo fever.";

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Note {
    text: String,
}

/// A form at `/note` that is kept, one at `/draft` that saves itself, and one at `/mark` that is neither. The ones at
/// `/chart` and `/ward` are kept and need to know whom they are about: before the text is saved, and afterwards.
fn page(visit: &Visit, form: &Form<Note>) -> Page {
    let text = field!(form.text);
    let fields = html! {
        (text.textarea("Text"))
        (Button { label: "Save", ..Button::default() })
    };
    let form = PostForm {
        saves: visit.path == "/draft",
        kept: matches!(&*visit.path, "/note" | "/chart" | "/ward"),
        ..PostForm::new(visit.t, form, &visit.path, fields)
    };
    Page::new("Note", html! { (form) })
}

async fn show(visit: Visit) -> Answer {
    Ok(page(&visit, &Form::new(&Note::default())))
}

async fn save(change: Change<Note>) -> Answer<Reply> {
    let saved = change.post::<Value>(KEPT, &change.values).await;
    answer(&change, saved)
}

fn answer(change: &Change<Note>, saved: Result<Value, Mistakes>) -> Answer<Reply> {
    let mistakes = saved.err().unwrap_or_default();
    let page = page(change, &change.form(&mistakes));
    if mistakes.is_empty() {
        change.ask(page)
    } else {
        change.again(&mistakes, page)
    }
}

async fn look_and_save(change: Change<Note>) -> Answer<Reply> {
    change.get::<Value>(PATIENT).await?;
    save(change).await
}

async fn save_and_look(change: Change<Note>) -> Answer<Reply> {
    let saved = change.post::<Value>(KEPT, &change.values).await;
    change.get::<Value>(PATIENT).await?;
    answer(&change, saved)
}

/// Somebody who has typed a text into the form at this address, and an API that would take it.
async fn writer(address: &str) -> (Server, StandIn, Visitor) {
    let api = StandIn::start().await;
    api.answers("POST", KEPT, &json!({}));
    let pages = Router::new()
        .route("/note", get(show).post(save))
        .route("/draft", get(show).post(save))
        .route("/mark", get(show).post(save))
        .route("/chart", get(show).post(look_and_save))
        .route("/ward", get(show).post(save_and_look));
    let server = Server::new(testing::app(pages), &api);
    let mut visitor = server.signed_in("clinician");
    visitor.open(address).await;
    visitor.fill("Text", TEXT);
    (server, api, visitor)
}

/// Somebody with this role signs in in another tab of the same browser.
fn signs_in_beside(role: &str, server: &Server, visitor: &mut Visitor) {
    for (name, value) in server.signed_in(role).cookies() {
        visitor.plant(&name, &value);
    }
}

/// A request that one of our own pages makes.
fn from_our_page(request: Builder) -> Builder {
    request
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
}

/// The page has the text, and whoever comes to the screen next cannot read it.
#[track_caller]
fn has_it_and_hides_it(visitor: &Visitor) {
    assert_eq!(visitor.status(), 401);
    visitor.sees("Your session has ended.");
    visitor.sees("What you typed is still here and is not shown.");
    visitor.does_not_see("Rash");
    assert!(visitor.cookies().is_empty(), "nobody is signed in");
    let link = visitor.find(Role::Link.named("Sign in in a new tab"));
    assert_eq!(link.attribute("href"), Some("/sign-in?reason=expired"));
    // This page is the only place where the text is, so signing in must not take its place.
    assert_eq!(link.attribute("target"), Some("_blank"));
}

#[tokio::test]
async fn a_text_outlives_the_session_it_was_typed_in() {
    for address in ["/note", "/draft"] {
        let (server, api, mut visitor) = writer(address).await;
        server.passes(IDLE);
        visitor.press("Save").await;
        has_it_and_hides_it(&visitor);
        assert!(api.asked().is_empty());
        // Whoever presses it too early loses nothing.
        visitor.press("Send it again").await;
        has_it_and_hides_it(&visitor);
        signs_in_beside("clinician", &server, &mut visitor);
        visitor.press("Send it again").await;
        assert_eq!((visitor.status(), visitor.address()), (200, address));
        assert_eq!(api.took("POST", KEPT).json(), json!({ "text": TEXT }));
        assert_eq!(visitor.find(Role::TextBox.named("Text")).value(), TEXT);
    }
}

#[tokio::test]
async fn a_text_outlives_a_session_that_the_api_has_ended() {
    let (server, api, mut visitor) = writer("/note").await;
    let refusal = json!({ "detail": "The bearer token is not valid." });
    api.says("POST", KEPT, 401, &refusal);
    visitor.press("Save").await;
    has_it_and_hides_it(&visitor);
    api.answers("POST", KEPT, &json!({}));
    signs_in_beside("clinician", &server, &mut visitor);
    visitor.press("Send it again").await;
    assert_eq!(visitor.status(), 200);
    assert_eq!(api.took("POST", KEPT).json(), json!({ "text": TEXT }));
}

#[tokio::test]
async fn a_text_outlives_an_api_that_is_away_for_a_moment() {
    let (_server, api, mut visitor) = writer("/chart").await;
    let has_it = |visitor: &Visitor, status, why| {
        assert_eq!(visitor.status(), status);
        visitor.sees(why);
        visitor.sees("What you typed is still here and is not shown.");
        visitor.does_not_see("Rash");
        visitor.finds_no(Role::Link.named("Sign in in a new tab"));
        assert!(!visitor.cookies().is_empty(), "they are still signed in");
    };
    api.is_silent("GET", PATIENT);
    visitor.press("Save").await;
    has_it(&visitor, 503, "No connection to the server");
    // Whoever presses it too early loses nothing.
    let broken = json!({ "title": "Broken", "requestId": "req-7" });
    api.says("GET", PATIENT, 500, &broken);
    visitor.press("Send it again").await;
    has_it(&visitor, 500, "The server could not answer");
    visitor.sees("req-7");
    assert!(api.asked().iter().all(|asked| asked.method == "GET"));
    api.answers("GET", PATIENT, &json!({}));
    visitor.press("Send it again").await;
    assert_eq!((visitor.status(), visitor.address()), (200, "/chart"));
    assert_eq!(api.took("POST", KEPT).json(), json!({ "text": TEXT }));
    assert_eq!(visitor.find(Role::TextBox.named("Text")).value(), TEXT);
}

/// How often the API was asked to save something.
fn saves(api: &StandIn) -> usize {
    let asked = api.asked();
    asked.iter().filter(|asked| asked.method == "POST").count()
}

/// The form is there again with the text in it. Nothing says that it is saved, or that it is not.
#[track_caller]
fn has_it_and_is_not_sure(visitor: &Visitor) {
    assert_eq!((visitor.status(), visitor.address()), (422, "/ward"));
    visitor.sees("It is not certain whether this was saved.");
    visitor.sees("Check the record before you send it again.");
    assert_eq!(visitor.find(Role::TextBox.named("Text")).value(), TEXT);
}

#[tokio::test]
async fn a_text_that_may_be_saved_already_is_not_saved_a_second_time() {
    let is_saved: fn(&StandIn) = |api| api.answers("POST", KEPT, &json!({}));
    let is_lost: fn(&StandIn) = |api| api.is_silent("POST", KEPT);
    for happens in [is_saved, is_lost] {
        let (_server, api, mut visitor) = writer("/ward").await;
        happens(&api);
        api.is_silent("GET", PATIENT);
        for button in ["Save", "Open it again"] {
            visitor.press(button).await;
            assert_eq!(visitor.status(), 503);
            visitor.sees("No connection to the server");
            visitor.sees("It is not certain whether this was saved.");
            visitor.does_not_see("Rash");
            visitor.finds_no(Role::Button.named("Send it again"));
            assert_eq!(saves(&api), 1);
        }
        api.answers("GET", PATIENT, &json!({}));
        api.answers("POST", KEPT, &json!({}));
        visitor.press("Open it again").await;
        has_it_and_is_not_sure(&visitor);
        assert_eq!(saves(&api), 1);
        // Whoever has looked decides.
        visitor.press("Save").await;
        assert_eq!(visitor.status(), 200);
        assert_eq!(saves(&api), 2);
    }
}

#[tokio::test]
async fn a_text_that_was_saved_before_the_session_ended_is_not_saved_a_second_time() {
    let (server, api, mut visitor) = writer("/ward").await;
    let refusal = json!({ "detail": "The bearer token is not valid." });
    api.says("GET", PATIENT, 401, &refusal);
    visitor.press("Save").await;
    has_it_and_hides_it(&visitor);
    api.answers("GET", PATIENT, &json!({}));
    signs_in_beside("clinician", &server, &mut visitor);
    visitor.press("Send it again").await;
    has_it_and_is_not_sure(&visitor);
    assert_eq!(saves(&api), 1);
}

/// When the API has said no, it is certain that nothing was saved.
#[tokio::test]
async fn a_text_that_was_refused_can_be_sent_again() {
    for status in [400, 401, 403, 404] {
        let (_server, api, mut visitor) = writer("/ward").await;
        api.says("POST", KEPT, status, &json!({ "title": "No" }));
        api.is_silent("GET", PATIENT);
        visitor.press("Save").await;
        assert_eq!(visitor.status(), 503, "{status}");
        visitor.sees("It was not saved this time, so send it again.");
        api.answers("GET", PATIENT, &json!({}));
        api.answers("POST", KEPT, &json!({}));
        visitor.press("Send it again").await;
        assert_eq!(visitor.status(), 200, "{status}");
        assert_eq!(saves(&api), 2, "{status}");
    }
}

#[tokio::test]
async fn what_can_never_be_saved_is_not_sent_again() {
    let (_server, api, mut visitor) = writer("/chart").await;
    for status in [403, 404] {
        visitor.open("/chart").await;
        api.says("GET", PATIENT, status, &json!({ "title": "No" }));
        visitor.press("Save").await;
        assert_eq!(visitor.status(), status);
        visitor.finds_no(Role::Button.named("Send it again"));
    }
}

#[tokio::test]
async fn nobody_finds_the_text_in_the_page_that_keeps_it() {
    let (server, _, mut visitor) = writer("/note").await;
    server.passes(IDLE);
    let sent = from_our_page(Request::post("/note")).body("kept=true&text=Rash".to_owned());
    let answer = visitor.send(sent.unwrap()).await;
    assert_eq!(answer.status(), 401);
    let page = String::from_utf8_lossy(answer.body()).into_owned();
    assert!(page.contains(r#"<input type="hidden" name="kept" value=""#));
    // The browser asks before it closes this page.
    assert!(page.contains(" data-keeps>"), "{page}");
    for word in ["Rash", "clinician", "signed-in-as"] {
        assert!(!page.contains(word), "{page}");
    }
}

#[tokio::test]
async fn only_whoever_has_typed_a_text_can_send_it() {
    let (server, api, mut visitor) = writer("/note").await;
    server.passes(IDLE);
    visitor.press("Save").await;
    signs_in_beside("front-desk", &server, &mut visitor);
    visitor.press("Send it again").await;
    assert_eq!(visitor.status(), 403);
    visitor.sees("Somebody else is signed in now.");
    visitor.sees("Only whoever typed it can send it");
    visitor.does_not_see("Rash");
    visitor.finds_no(Role::Link.named("Sign in in a new tab"));
    assert!(api.asked().is_empty());
    assert!(!visitor.cookies().is_empty(), "they are still signed in");
    // The text is not lost by that.
    signs_in_beside("clinician", &server, &mut visitor);
    visitor.press("Send it again").await;
    assert_eq!(visitor.status(), 200);
    let taken = api.took("POST", KEPT);
    assert_eq!(taken.json(), json!({ "text": TEXT }));
    assert_eq!(taken.token.as_deref(), Some("token-of-clinician"));
}

/// The name on the page is what somebody goes by, and it is still that of the one before.
#[tokio::test]
async fn nothing_goes_out_under_another_name_from_a_page_that_was_left_open() {
    let (server, api, mut visitor) = writer("/mark").await;
    signs_in_beside("front-desk", &server, &mut visitor);
    visitor.press("Save").await;
    assert_eq!(visitor.status(), 400);
    visitor.sees("Somebody else has signed in since this page was opened. Nothing was changed.");
    assert!(api.asked().is_empty());
    // They are still signed in, and on a page of their own everything goes on.
    visitor.open("/mark").await;
    visitor.fill("Text", TEXT);
    visitor.press("Save").await;
    assert_eq!(visitor.status(), 200);
    let taken = api.took("POST", KEPT);
    assert_eq!(taken.token.as_deref(), Some("token-of-front-desk"));
}

#[tokio::test]
async fn a_text_on_a_page_that_was_left_open_waits_for_whoever_has_typed_it() {
    for address in ["/note", "/draft"] {
        let (server, api, mut visitor) = writer(address).await;
        signs_in_beside("front-desk", &server, &mut visitor);
        visitor.press("Save").await;
        assert_eq!(visitor.status(), 403);
        visitor.sees("Somebody else is signed in now.");
        visitor.does_not_see("Rash");
        assert!(api.asked().is_empty());
        signs_in_beside("clinician", &server, &mut visitor);
        visitor.press("Send it again").await;
        assert_eq!((visitor.status(), visitor.address()), (200, address));
        let taken = api.took("POST", KEPT);
        assert_eq!(taken.json(), json!({ "text": TEXT }));
        assert_eq!(taken.token.as_deref(), Some("token-of-clinician"));
    }
}

#[tokio::test]
async fn whoever_wants_to_leave_can_do_so_from_any_page() {
    let (_, _, mut visitor) = writer("/note").await;
    let sent = "signed-in-as=somebody-else".to_owned();
    let answer = visitor.send(from_our_page(Request::post(SIGN_OUT)).body(sent).unwrap());
    assert_eq!(answer.await.headers()["location"], "/sign-in");
    assert!(visitor.cookies().is_empty());
}

/// Offers a form in an answer that arrives bit by bit.
async fn offer(change: Change<Note>) -> Answer<Reply> {
    let t = change.t;
    change.pieces("#place", "this offer", async move |pieces| {
        // The page around it has been drawn by then.
        yield_now().await;
        let (note, button) = (Note::default(), html! { (Button::default()) });
        pieces.append(
            "#place",
            html! { (PostForm::new(t, &Form::new(&note), "/note", button)) },
        );
        Ok(())
    })
}

#[tokio::test]
async fn a_form_that_arrives_later_says_whose_it_is_as_well() {
    let api = StandIn::start().await;
    let server = Server::new(
        testing::app(Router::new().route("/offer", post(offer))),
        &api,
    );
    let request = from_our_page(Request::post("/offer")).body(String::new());
    let answer = server.signed_in("clinician").send(request.unwrap()).await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    let field = r#"<input type="hidden" name="signed-in-as" value="subject-of-clinician">"#;
    assert!(page.contains(field), "{page}");
}

/// With the first answer after that the browser has no session any more: when the page asks whether the server is there
/// again, or when another tab says that the session is over.
#[tokio::test]
async fn a_text_outlives_the_cookie_of_its_session() {
    let sign_out = || from_our_page(Request::post(SIGN_OUT));
    let over = [
        (IDLE, Request::get("/api/health")),
        (IDLE, from_our_page(Request::post("/session"))),
        (IDLE, Request::get("/mark")),
        (SignedDuration::ZERO, sign_out()),
    ];
    for (time, request) in over {
        let (server, api, mut visitor) = writer("/draft").await;
        server.passes(time);
        let request = request.body(String::new()).unwrap();
        let which = request.uri().to_string();
        visitor.send(request).await;
        assert!(visitor.cookies().is_empty(), "{which}");
        visitor.press("Save").await;
        has_it_and_hides_it(&visitor);
        // It is still theirs and nobody else's.
        signs_in_beside("front-desk", &server, &mut visitor);
        visitor.press("Send it again").await;
        assert_eq!(visitor.status(), 403, "{which}");
        visitor.sees("Only whoever typed it can send it");
        visitor.does_not_see("Rash");
        assert!(
            !api.asked().iter().any(|asked| asked.address == KEPT),
            "{which}"
        );
        signs_in_beside("clinician", &server, &mut visitor);
        visitor.press("Send it again").await;
        let taken = api.took("POST", KEPT);
        assert_eq!(taken.json(), json!({ "text": TEXT }));
        assert_eq!(taken.token.as_deref(), Some("token-of-clinician"));
    }
}

#[tokio::test]
async fn nothing_is_kept_of_a_form_that_says_nobodys_name() {
    let (server, api, _) = writer("/note").await;
    let form = from_our_page(Request::post("/note")).body("kept=true&text=Rash".to_owned());
    let answer = server.visitor().send(form.unwrap()).await;
    assert_eq!(answer.status(), 303);
    assert_eq!(answer.headers()["location"], "/sign-in?reason=expired");
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn a_text_that_this_server_has_not_closed_is_refused() {
    let (_, api, mut visitor) = writer("/note").await;
    for made_up in ["", "false", "cnVuaWM"] {
        let sent = format!("kept={made_up}&text=Rash");
        let sent = from_our_page(Request::post("/note")).body(sent);
        assert_eq!(visitor.send(sent.unwrap()).await.status(), 400, "{made_up}");
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn nothing_is_given_back_to_a_page_elsewhere() {
    let (server, api, _) = writer("/note").await;
    let form = Request::post("/note")
        .header("sec-fetch-site", "cross-site")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("kept=true&signed-in-as=clinician&text=planted".to_owned());
    let answer = server.visitor().send(form.unwrap()).await;
    assert_eq!(answer.status(), 403);
    let page = String::from_utf8_lossy(answer.body());
    for given_back in ["planted", r#"name="kept""#] {
        assert!(!page.contains(given_back), "{page}");
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn a_form_that_saves_itself_goes_on_with_it_after_a_refusal() {
    let (_, api, mut visitor) = writer("/draft").await;
    api.says("POST", KEPT, 503, &json!({}));
    let open = from_our_page(Request::get("/draft")).body(String::new());
    let send = from_our_page(Request::post("/draft")).body("kept=true&text=Rash".to_owned());
    for (request, status) in [(open, 200), (send, 422)] {
        let answer = visitor.send(request.unwrap()).await;
        assert_eq!(answer.status(), status);
        let page = String::from_utf8_lossy(answer.body()).into_owned();
        assert!(page.contains(r#"data-live="" data-saves"#), "{page}");
    }
}

/// Says whether the form comes from the page that had kept it.
async fn tell(change: Change<Note>) -> Answer<Reply> {
    let text = if change.is_sent_again() {
        "This was sent again."
    } else {
        "This was sent once."
    };
    change.ask(Page::new("Note", maud::html! { p { (text) } }))
}

#[tokio::test]
async fn a_page_can_tell_that_a_form_was_sent_again() {
    let api = StandIn::start().await;
    let pages = Router::new().route("/note", get(show).post(tell));
    let server = Server::new(testing::app(pages), &api);
    let mut visitor = server.signed_in("clinician");
    visitor.open("/note").await;
    visitor.fill("Text", TEXT);
    visitor.press("Save").await;
    visitor.sees("This was sent once.");
    visitor.open("/note").await;
    visitor.fill("Text", TEXT);
    server.passes(IDLE);
    visitor.press("Save").await;
    signs_in_beside("clinician", &server, &mut visitor);
    visitor.press("Send it again").await;
    visitor.sees("This was sent again.");
}
