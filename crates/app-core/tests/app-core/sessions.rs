//! How long somebody is signed in, and what the browser keeps for it.

use std::time::Duration;

use axum::http::{Request, Response};
use axum::routing::get;
use jiff::SignedDuration;
use maud::Html;
use openrunic_app_core::testing::{Server, StandIn, Visitor};
use openrunic_app_core::{
    Answer, App, Change, Frame, IDLE, LONGEST, Message, Page, Person, Reply, Visit, is_same_token,
};
use serde_json::json;
use tokio::sync::Notify;
use tokio::time::timeout;

use crate::support::{ME, NewPerson, PEOPLE, api, app, made_up};

const FORM: &str = "application/x-www-form-urlencoded";

async fn server() -> (Server, StandIn) {
    let api = api().await;
    (Server::new(app(), &api), api)
}

/// Whether the visitor still sees the page behind the door.
async fn is_in(visitor: &mut Visitor) -> bool {
    visitor.open("/people").await;
    match visitor.address() {
        "/people" => true,
        "/sign-in?next=%2Fpeople&reason=expired" => false,
        other => panic!("{other}"),
    }
}

fn person(name: &str) -> Person {
    Person {
        subject: "u-1".to_owned(),
        display_name: name.to_owned(),
    }
}

#[tokio::test]
async fn a_session_is_over_after_a_quarter_of_an_hour_without_anybody() {
    assert_eq!(
        (IDLE, LONGEST),
        (
            SignedDuration::from_mins(15),
            SignedDuration::from_hours(12)
        )
    );
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    server.passes(IDLE - SignedDuration::from_millis(1));
    assert!(is_in(&mut visitor).await);
    server.passes(IDLE);
    assert!(!is_in(&mut visitor).await);
    // What is over does not begin again because somebody asks.
    assert!(!is_in(&mut visitor).await);
}

#[tokio::test]
async fn whoever_works_stays_signed_in_until_the_shift_is_over() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let step = SignedDuration::from_mins(10);
    for _ in 1..(LONGEST.as_mins() / step.as_mins()) {
        server.passes(step);
        assert!(is_in(&mut visitor).await, "{}", server.now());
    }
    server.passes(step - SignedDuration::from_millis(1));
    assert!(is_in(&mut visitor).await);
    // Twelve hours, however busy it was a moment ago.
    server.passes(SignedDuration::from_millis(1));
    assert!(!is_in(&mut visitor).await);
}

/// A request for the page behind the door with this header.
fn with(name: &str, value: &str) -> Request<String> {
    Request::get("/people")
        .header(name, value)
        .body(String::new())
        .unwrap()
}

#[tokio::test]
async fn only_somebody_who_is_there_begins_the_quarter_of_an_hour_anew() {
    let (server, _) = server().await;
    let ours = "https://openrunic.example.org/people";
    for (name, value, counts) in [
        // A link that was followed, and an address that was typed.
        ("sec-fetch-site", "same-origin", true),
        ("sec-fetch-site", "none", true),
        // A page elsewhere can open this one as often as it likes.
        ("sec-fetch-site", "cross-site", false),
        ("sec-fetch-site", "same-site", false),
        // The board that renews itself asks from our own page, and nobody may be sitting there.
        ("x-openrunic-unasked", "1", false),
        // An older browser only says from which page.
        ("referer", ours, true),
        ("referer", "https://evil.example.com/", false),
        ("accept", "text/html", false),
    ] {
        let mut visitor = server.signed_in("clinician");
        server.passes(SignedDuration::from_mins(10));
        let mut request = with(name, value);
        if name == "x-openrunic-unasked" {
            request
                .headers_mut()
                .insert("sec-fetch-site", "same-origin".parse().unwrap());
        }
        let answer = visitor.send(request).await;
        // It is answered in any case. It is the clock that is at stake.
        assert_eq!(answer.status(), 200, "{name}: {value}");
        assert_eq!(
            answer.headers().contains_key("set-cookie"),
            counts,
            "{name}: {value}"
        );
        server.passes(SignedDuration::from_mins(10));
        assert_eq!(is_in(&mut visitor).await, counts, "{name}: {value}");
    }
}

#[tokio::test]
async fn the_program_in_the_browser_says_that_somebody_is_there() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let present = || {
        let request = Request::post("/session").header("sec-fetch-site", "same-origin");
        request.body(String::new()).unwrap()
    };
    server.passes(SignedDuration::from_mins(14));
    assert_eq!(visitor.send(present()).await.status(), 204);
    server.passes(SignedDuration::from_mins(14));
    assert_eq!(visitor.send(present()).await.status(), 204);
    server.passes(IDLE);
    // It is told so and not sent somewhere else, and nothing begins again.
    assert_eq!(visitor.send(present()).await.status(), 401);
    assert!(!is_in(&mut visitor).await);
    assert_eq!(server.visitor().send(present()).await.status(), 401);
}

#[tokio::test]
async fn a_page_can_ask_whether_it_is_still_that_of_whoever_is_signed_in() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let asks = |who: &str| {
        let request = Request::post("/session")
            .header("sec-fetch-site", "same-origin")
            .header("x-openrunic-unasked", "1");
        request.body(format!("who={who}")).unwrap()
    };
    server.passes(SignedDuration::from_mins(10));
    for (who, status) in [
        ("subject-of-clinician", 204),
        // Somebody else had signed in before in the same browser, and has left a page open.
        ("subject-of-frontdesk", 409),
        // A page does not have to say whose it is.
        ("", 204),
    ] {
        let answer = visitor.send(asks(who)).await;
        assert_eq!(answer.status(), status, "{who}");
        assert!(!answer.headers().contains_key("set-cookie"), "{who}");
    }
    server.passes(SignedDuration::from_mins(5));
    let answer = visitor.send(asks("subject-of-clinician")).await;
    assert_eq!(answer.status(), 401, "a question is no sign of somebody");
}

/// Presses the button that every page has for it.
async fn signs_out(visitor: &mut Visitor) -> Response<Vec<u8>> {
    let request = Request::post("/sign-out").header("sec-fetch-site", "same-origin");
    visitor.send(request.body(String::new()).unwrap()).await
}

#[tokio::test]
async fn signing_out_ends_the_session_and_every_copy_of_its_cookie() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let mut at_another_desk = server.signed_in("clinician");
    assert!(is_in(&mut visitor).await);
    let copy = visitor.cookies();
    let answer = signs_out(&mut visitor).await;
    assert_eq!(
        (answer.status().as_u16(), &answer.headers()["location"]),
        (303, &"/sign-in".parse().unwrap())
    );
    // It is one cookie, so there is one to take away.
    assert_eq!(answer.headers().get_all("set-cookie").iter().count(), 1);
    assert!(visitor.cookies().is_empty());
    assert!(!is_in(&mut visitor).await);
    // Whoever has copied the cookie can bring it back.
    let mut comes_back = async || {
        for (name, value) in &copy {
            visitor.plant(name, value);
        }
        is_in(&mut visitor).await
    };
    assert!(!comes_back().await);
    // Nobody else is signed out by it, not even the same person at another desk.
    assert!(is_in(&mut at_another_desk).await);
    // It stays over when others go home as well.
    signs_out(&mut at_another_desk).await;
    assert!(!comes_back().await);
}

/// Somebody else signs in at the same computer, without anybody having signed out before.
async fn makes_room(visitor: &mut Visitor) -> Response<Vec<u8>> {
    let request = Request::post("/sign-in")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", FORM)
        .body(format!("token={}", made_up()));
    visitor.send(request.unwrap()).await
}

/// Says that somebody is waiting for a page, and has them wait until the test lets it go on.
async fn takes_a_while() {
    IS_WAITED_FOR.notify_one();
    GOES_ON.notified().await;
}

static IS_WAITED_FOR: Notify = Notify::const_new();
static GOES_ON: Notify = Notify::const_new();

async fn slow(_: Visit) -> Answer {
    takes_a_while().await;
    Ok(Page::new("Slow", Html::default()))
}

async fn quick(_: Visit) -> Answer {
    Ok(Page::new("Quick", Html::default()))
}

async fn slowly_done(change: Change<NewPerson>) -> Answer<Reply> {
    takes_a_while().await;
    change.done(
        "/about",
        Message::done("Added", "Tess Patientsson is on the list."),
    )
}

/// Two tabs of one browser. What is in it afterwards is the business of whoever sits there then.
#[tokio::test]
async fn nothing_that_is_still_on_its_way_stays_in_the_browser_of_whoever_has_left() {
    let pages = || {
        let app = app();
        let pages = app.pages.route("/slow", get(slow).post(slowly_done));
        let pages = pages.route("/quick", get(quick));
        App { pages, ..app }
    };
    // What stands around a page is asked for after the page itself.
    let frame: Frame = |visit, page| {
        Box::pin(async move {
            takes_a_while().await;
            (app().frame)(visit, page).await
        })
    };
    let around = App { frame, ..pages() };
    for (asks, app, idle, is_followed) in [
        ("GET /slow", pages(), 0, false),
        ("POST /slow", pages(), 0, false),
        ("GET /quick", around, 0, false),
        // Their quarter of an hour was over before they left, and not yet when they opened the page.
        ("GET /slow", pages(), 10, false),
        ("GET /slow", pages(), 10, true),
    ] {
        let api = StandIn::start().await;
        let boris = json!({ "subject": "u-2", "name": "Boris Testov" });
        api.answers("GET", ME, &boris);
        let server = Server::new(app, &api);
        let mut visitor = server.signed_in("clinician");
        let mut other_tab = server.visitor();
        for (name, value) in visitor.cookies() {
            other_tab.plant(&name, &value);
        }
        server.passes(SignedDuration::from_mins(10));
        let (method, address) = asks.split_once(' ').unwrap();
        let request = Request::builder()
            .method(method)
            .uri(address)
            .header("sec-fetch-site", "same-origin")
            .header("content-type", FORM)
            .body("fullName=Tess".to_owned());
        let (late, left) = tokio::join!(other_tab.send(request.unwrap()), async {
            let is_waited_for = timeout(Duration::from_secs(60), IS_WAITED_FOR.notified());
            is_waited_for.await.unwrap();
            server.passes(SignedDuration::from_mins(idle));
            let answer = if is_followed {
                makes_room(&mut visitor).await
            } else {
                signs_out(&mut visitor).await
            };
            GOES_ON.notify_one();
            answer
        });
        let case = format!("{asks}, after {idle} minutes more, {is_followed}");
        assert_eq!(left.status(), 303, "{case}");
        // Whoever comes after them has a session, and nobody else.
        assert_eq!(visitor.cookies().len(), usize::from(is_followed), "{case}");
        let is_done = if method == "GET" { 200 } else { 303 };
        assert_eq!(late.status(), is_done, "{case}");
        assert!(!late.headers().contains_key("set-cookie"), "{case}");
    }
}

#[tokio::test]
async fn an_empty_room_is_signed_out_with_the_way_back_to_the_page() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/people?page=2").await;
    let form = Request::post("/sign-out")
        .header("sec-fetch-site", "same-origin")
        .header("referer", "https://openrunic.example.org/people?page=2")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("reason=idle".to_owned());
    let answer = visitor.send(form.unwrap()).await;
    assert_eq!(
        answer.headers()["location"],
        "/sign-in?next=%2Fpeople%3Fpage%3D2&reason=idle"
    );
    assert!(visitor.cookies().is_empty());
}

/// Boris has left a page open, and somebody else works in another tab of the same browser. The word that this tells the
/// tabs is not for his page, so its time runs out.
#[tokio::test]
async fn a_page_that_somebody_else_has_left_open_signs_nobody_out() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/people?page=2").await;
    let mut runs_out = async |who: &str, page: Option<&str>| {
        let form = Request::post("/sign-out")
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded");
        let form = match page {
            Some(page) => form.header("referer", format!("https://openrunic.example.org{page}")),
            None => form,
        };
        let form = form.body(format!("reason=idle&who={who}")).unwrap();
        let answer = visitor.send(form).await;
        assert_eq!(answer.status(), 303);
        (
            answer.headers()["location"].clone(),
            visitor.cookies().len(),
        )
    };
    // Whoever is there now has not asked for this page, and gets the first one of the app.
    let page = Some("/people?page=2");
    for page in [page, None] {
        let first = "/people".parse().unwrap();
        assert_eq!(runs_out("boris", page).await, (first, 1));
    }
    let (address, cookies) = runs_out("subject-of-clinician", page).await;
    assert_eq!(address, "/sign-in?next=%2Fpeople%3Fpage%3D2&reason=idle");
    assert_eq!(cookies, 0);
}

#[tokio::test]
async fn the_api_can_end_a_session_as_well() {
    let (server, api) = server().await;
    let mut visitor = server.signed_in("clinician");
    api.says(
        "GET",
        PEOPLE,
        401,
        &json!({ "detail": "The bearer token is not valid." }),
    );
    visitor.open("/people").await;
    assert_eq!(visitor.address(), "/sign-in?next=%2Fpeople&reason=expired");
    visitor.sees("Reason: Expired");
    assert!(visitor.cookies().is_empty());
}

#[tokio::test]
async fn the_cookie_of_a_session_can_be_read_by_nobody_but_this_server() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let answer = visitor.send(with("sec-fetch-site", "none")).await;
    let set = answer.headers()["set-cookie"].to_str().unwrap().to_owned();
    let (pair, rest) = set.split_once("; ").unwrap();
    let (name, value) = pair.split_once('=').unwrap();
    assert_eq!(name, "__Host-test_session");
    assert_eq!(
        rest,
        "Path=/; Max-Age=43200; HttpOnly; SameSite=Lax; Secure"
    );
    assert!(
        value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)),
        "it needs escaping"
    );
    // Encrypted, and not the same twice: neither the token nor the name can be found in it.
    let again = visitor.send(with("sec-fetch-site", "none")).await;
    assert_ne!(again.headers()["set-cookie"], set.as_str());
    use base64::Engine;
    let bytes = base64::prelude::BASE64_URL_SAFE_NO_PAD
        .decode(&value[1..])
        .unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains("token") && !text.contains("Example"),
        "{text}"
    );
}

#[tokio::test]
async fn a_name_in_any_alphabet_survives_the_cookie() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in_as(person("Zoë Łukasiewicz-山田"), "a-token");
    visitor.open("/people").await;
    visitor.sees("Signed in as Zoë Łukasiewicz-山田");
}

/// That one comes over the network, and to this computer without `https`.
#[tokio::test]
async fn a_real_browser_is_let_in_with_what_it_is_given_to_hold() {
    let (server, _) = server().await;
    let address = server.serve().await.unwrap();
    let arrives = async |held: Vec<(String, String)>| {
        let held = held.iter().map(|(name, value)| format!("{name}={value}"));
        let held = held.collect::<Vec<_>>().join("; ");
        let browser = reqwest::Client::new().get(format!("{address}/people"));
        let answer = browser.header("cookie", held).send().await.unwrap();
        (answer.url().path().to_owned(), answer.text().await.unwrap())
    };
    let (path, page) = arrives(server.cookies(person("Exampla Newcomer"), "a-token")).await;
    assert_eq!(path, "/people");
    assert!(page.contains("Signed in as Exampla Newcomer"), "{page}");
    assert_eq!(arrives(vec![]).await.0, "/sign-in");
}

#[tokio::test]
async fn nobody_gets_in_with_a_cookie_that_this_server_has_not_written() {
    let (server, api) = server().await;
    let visitor = server.signed_in("clinician");
    let (name, value) = visitor.cookies().remove(0);
    let changed = |at: usize| {
        let mut changed = value.clone().into_bytes();
        changed[at] = if changed[at] == b'A' { b'B' } else { b'A' };
        String::from_utf8(changed).unwrap()
    };
    // The same app with another key, and another app with the same one.
    let elsewhere = Server::with(app(), &[("SESSION_COOKIE_SECRET", &made_up())]);
    let elsewhere = elsewhere.signed_in("clinician").cookies().remove(0).1;
    let portal = Server::new(
        openrunic_app_core::App {
            cookies: "portal",
            ..app()
        },
        &api,
    );
    let portal = portal.signed_in("clinician").cookies().remove(0).1;
    let mut made_up = vec![
        String::new(),
        "1".to_owned(),
        "0".to_owned(),
        "9".to_owned(),
        "1AAAA".to_owned(),
        "2".to_owned() + &value[1..],
        "%00".to_owned(),
        r#"{"token":"token-of-clinician"}"#.to_owned(),
        value[..value.len() - 1].to_owned(),
        value.clone() + "A",
        elsewhere,
        portal,
    ];
    made_up.extend([1, value.len() / 2, value.len() - 2].map(changed));
    for (place, value) in made_up.into_iter().enumerate() {
        let mut visitor = server.visitor();
        visitor.plant(&name, &value);
        let answer = visitor
            .send(Request::get("/people").body(String::new()).unwrap())
            .await;
        assert_eq!(answer.status(), 307, "cookie {place}");
        // Another instance may have written it, with a key of its own. It is not ours to take away.
        let is_changed = answer.headers().contains_key("set-cookie");
        assert!(!is_changed, "cookie {place}");
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn a_cookie_of_ours_is_taken_away_once_it_is_over() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    server.passes(IDLE);
    let answer = visitor
        .send(Request::get("/people").body(String::new()).unwrap())
        .await;
    assert_eq!(
        answer.headers()["set-cookie"],
        "__Host-test_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax; Secure"
    );
    assert!(visitor.cookies().is_empty());
}

/// Signs in on the page for it, with a token the API knows.
async fn signs_in(visitor: &mut Visitor) {
    visitor.open("/sign-in").await;
    visitor.fill("Token", "good-token");
    visitor.press("Sign in").await;
    assert_eq!(visitor.address(), "/people");
}

#[tokio::test]
async fn signing_in_begins_a_new_session_whatever_was_there_before() {
    let (server, _) = server().await;
    // Somebody puts the cookie of a session of their own into the browser of somebody else.
    let mut attacker = server.signed_in_as(person("Mallory"), "token-of-mallory");
    let mut victim = server.visitor();
    for (name, value) in attacker.cookies() {
        victim.plant(&name, &value);
    }
    server.passes(SignedDuration::from_hours(1));
    signs_in(&mut victim).await;
    victim.sees("Signed in as Dr. Alex Example");
    victim.does_not_see("Mallory");
    attacker.open("/people").await;
    assert_eq!(attacker.address(), "/sign-in?next=%2Fpeople&reason=expired");
}

#[tokio::test]
async fn somebody_who_signs_in_over_another_session_ends_that_one() {
    let (server, api) = server().await;
    let mut visitor = server.visitor();
    signs_in(&mut visitor).await;
    let first = visitor.cookies();
    api.answers(
        "GET",
        ME,
        &json!({ "subject": "u-2", "name": "Boris Testov" }),
    );
    // The page for signing in leads away from itself now, so the form is sent as it was before.
    let form = Request::post("/sign-in")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("token=other-token".to_owned());
    assert_eq!(visitor.send(form.unwrap()).await.status(), 303);
    visitor.open("/people").await;
    visitor.sees("Signed in as Boris Testov");
    let mut copy = server.visitor();
    for (name, value) in first {
        copy.plant(&name, &value);
    }
    assert!(!is_in(&mut copy).await);
}

#[tokio::test]
async fn a_long_token_is_kept_in_several_cookies_and_a_longer_one_is_refused_out_loud() {
    let (server, api) = server().await;
    let token = "t".repeat(7000);
    let mut visitor = server.signed_in_as(person("Alex"), &token);
    let names: Vec<_> = visitor
        .cookies()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        [
            "__Host-test_session",
            "__Host-test_session.1",
            "__Host-test_session.2"
        ]
    );
    assert!(is_in(&mut visitor).await);
    assert_eq!(api.took("GET", PEOPLE).token, Some(token));
    // A shorter session after it is read without what the longer one has left behind.
    let mut short = server.signed_in("clinician");
    for (name, value) in visitor.cookies().into_iter().skip(1) {
        short.plant(&name, &value);
    }
    assert!(is_in(&mut short).await);
    // Without one of its parts it is nothing.
    let mut torn = server.visitor();
    for (name, value) in visitor
        .cookies()
        .into_iter()
        .filter(|(name, _)| !name.ends_with(".1"))
    {
        torn.plant(&name, &value);
    }
    assert!(!is_in(&mut torn).await);
    // Nothing of it stays behind in the browser.
    signs_out(&mut visitor).await;
    assert!(visitor.cookies().is_empty());
    // Nobody is told that they are signed in while the browser drops the cookie.
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    visitor.fill("Token", &"t".repeat(20_000));
    visitor.press("Sign in").await;
    assert_eq!(visitor.status(), 500);
    assert!(visitor.cookies().is_empty());
}

#[tokio::test]
async fn in_development_the_cookie_travels_over_plain_http() {
    let api = api().await;
    let settings = [
        ("OPENRUNIC_ENV", "development"),
        ("OPENRUNIC_API_INTERNAL_URL", api.address()),
    ];
    let server = Server::with(app(), &settings);
    let mut visitor = server.visitor();
    visitor.arrives_at("http://localhost:3000");
    signs_in(&mut visitor).await;
    assert_eq!(visitor.cookies().remove(0).0, "test_session");
    // In production a browser would not even take it.
    let server = Server::new(app(), &api);
    let mut visitor = server.visitor();
    visitor.arrives_at("http://localhost:3000");
    let request = Request::post("/sign-in")
        .header("origin", "http://localhost:3000")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("token=good-token".to_owned());
    let said = crate::support::complaint_of(async move {
        visitor.send(request.unwrap()).await;
    });
    assert!(
        said.await
            .contains("it is `Secure`, and the address begins with http")
    );
}

#[test]
fn a_token_is_the_same_only_when_every_letter_is() {
    assert!(is_same_token("dev-clinic", "dev-clinic"));
    for typed in ["", "dev", "dev-clinic-b", "dev-clinic ", "Dev-clinic"] {
        assert!(!is_same_token(typed, "dev-clinic"), "{typed:?}");
    }
    assert!(!is_same_token("dev-clinic", ""));
}

#[tokio::test]
async fn a_key_that_a_server_has_made_up_ends_with_it() {
    let api = api().await;
    let key = made_up();
    for (key, is_still_in) in [(key.as_str(), true), ("", false)] {
        let start = || {
            let settings = [
                ("OPENRUNIC_ENV", "development"),
                ("SESSION_COOKIE_SECRET", key),
                ("OPENRUNIC_API_INTERNAL_URL", api.address()),
            ];
            let mut visitor = Server::with(app(), &settings).visitor();
            visitor.arrives_at("http://localhost:3000");
            visitor
        };
        let mut visitor = start();
        signs_in(&mut visitor).await;
        let (name, value) = visitor.cookies().remove(0);
        // The same browser, and the server was started again.
        let mut visitor = start();
        visitor.plant(&name, &value);
        assert_eq!(is_in(&mut visitor).await, is_still_in);
    }
}
