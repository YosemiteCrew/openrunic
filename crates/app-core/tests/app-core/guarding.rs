//! Who gets to which address, and what every answer has with it.

use std::convert::Infallible;
use std::io::Read;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request};
use axum::routing::get;
use flate2::read::GzDecoder;
use futures_core::Stream;
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_app_core::{Answer, App, Change, Frame, Guest, Message, Reply};
use tokio::time::{Instant, timeout};

use crate::support::{PEOPLE, api, app};

/// A request as whoever makes one up can send it, with these headers besides the cookies.
fn made_up(method: Method, address: &str, headers: &[(&str, &str)]) -> Request<String> {
    let mut request = Request::builder().method(method).uri(address);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let form = "application/x-www-form-urlencoded";
    request
        .header("content-type", form)
        .body("fullName=Mallory".to_owned())
        .unwrap()
}

const FROM_US: (&str, &str) = ("sec-fetch-site", "same-origin");

async fn server() -> (Server, StandIn) {
    let api = api().await;
    (Server::new(app(), &api), api)
}

/// What a browser begins to send and never ends.
struct Endless;

impl Stream for Endless {
    type Item = Result<Bytes, Infallible>;

    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Pending
    }
}

#[tokio::test(start_paused = true)]
async fn a_form_that_never_ends_is_given_up() {
    let (server, _api) = server().await;
    let mut visitor = server.visitor();
    // What a page elsewhere sends is not read at all.
    for (site, status, waited) in [(FROM_US.1, 400, 30), ("cross-site", 403, 0)] {
        let form = Request::post("/sign-out").header(FROM_US.0, site);
        let form = form.body(Body::from_stream(Endless)).unwrap();
        let begun = Instant::now();
        // The clock runs ahead as soon as nobody has anything to do.
        let answer = timeout(Duration::from_secs(60), visitor.send(form)).await;
        assert_eq!(answer.unwrap().status(), status, "{site}");
        assert_eq!(begun.elapsed().as_secs(), waited, "{site}");
    }
}

#[tokio::test]
async fn whoever_is_not_signed_in_is_sent_to_sign_in_from_every_other_address() {
    let (server, api) = server().await;
    let mut visitor = server.visitor();
    for (address, next) in [
        ("/people", "%2Fpeople"),
        (
            "/people?q=Tess%20O%27Shea&page=2",
            "%2Fpeople%3Fq%3DTess%2520O%2527Shea%26page%3D2",
        ),
        ("/", "%2F"),
        // What nobody has written yet is not open either, and neither is it said that it does not exist.
        ("/patients/123/chart", "%2Fpatients%2F123%2Fchart"),
        ("/assets/no-such-file.js", "%2Fassets%2Fno-such-file.js"),
        // The beginning of an open address, or something that looks like one, is none.
        ("/about/us", "%2Fabout%2Fus"),
        ("/aboutus", "%2Faboutus"),
        ("/About", "%2FAbout"),
        ("/about%2F", "%2Fabout%252F"),
        // Neither the page for signing in nor another server is a place to go back to.
        ("/sign-in/people", ""),
        ("/\\example.com/people", ""),
        ("/api/health/details", "%2Fapi%2Fhealth%2Fdetails"),
    ] {
        for method in [Method::GET, Method::HEAD] {
            let answer = visitor.send(made_up(method.clone(), address, &[])).await;
            let to = answer.headers()["location"].to_str().unwrap();
            let expected = if next.is_empty() {
                "/sign-in?reason=expired".to_owned()
            } else {
                format!("/sign-in?next={next}&reason=expired")
            };
            assert_eq!(
                (answer.status().as_u16(), to),
                (307, expected.as_str()),
                "{method} {address}"
            );
            assert_eq!(answer.headers()["cache-control"], "no-store");
        }
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn an_address_with_a_slash_too_many_leads_to_the_page_without_it() {
    let (server, _api) = server().await;
    let mut visitor = server.visitor();
    for (address, to) in [
        ("/about/", "/about"),
        ("/people/?q=a//b/&page=2", "/people?q=a//b/&page=2"),
        ("//people///", "/people"),
        ("/people//new", "/people/new"),
        ("//", "/"),
        ("/sign-in/?reason=idle", "/sign-in?reason=idle"),
        ("/nobody/has/written/this/", "/nobody/has/written/this"),
        // For a browser this was another server, and is an address of ours now.
        ("//example.com/", "/example.com"),
    ] {
        for method in [Method::GET, Method::HEAD] {
            let answer = visitor.send(made_up(method.clone(), address, &[])).await;
            let to_where = answer.headers()["location"].to_str().unwrap();
            assert_eq!(
                (answer.status().as_u16(), to_where),
                (308, to),
                "{method} {address}"
            );
            assert_eq!(answer.headers()["cache-control"], "no-store");
        }
    }
    // A browser takes the other kind of slash for one as well, so this would still be another server.
    for address in ["/\\example.com/", "//\\example.com//?q=a"] {
        let answer = visitor.send(made_up(Method::GET, address, &[])).await;
        let to_where = answer.headers()["location"].to_str().unwrap();
        assert_eq!(to_where, "/sign-in?reason=expired", "{address}");
    }
    // A browser that is told so with a form sends it to the other address by itself.
    let answer = visitor
        .send(made_up(Method::POST, "/about/", &[FROM_US]))
        .await;
    assert_eq!(answer.status(), 303);

    let mut visitor = server.signed_in("clinician");
    visitor.open("/people/").await;
    assert_eq!(visitor.address(), "/people");
    visitor.sees("People");
}

#[tokio::test]
async fn an_open_page_is_there_for_everybody() {
    let (server, _) = server().await;
    let mut visitor = server.visitor();
    visitor.open("/about").await;
    visitor.sees("Open to nobody.");
    visitor.open("/sign-in").await;
    visitor.find("Token");
    let mut visitor = server.signed_in("clinician");
    visitor.open("/about").await;
    visitor.sees("Open to somebody.");
}

#[tokio::test]
async fn whoever_is_signed_in_does_not_need_the_page_for_it() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/sign-in?next=/about").await;
    assert_eq!((visitor.address(), visitor.status()), ("/people", 200));
}

#[tokio::test]
async fn a_form_sent_by_nobody_leads_to_signing_in_and_back_to_the_page_with_the_form() {
    let (server, api) = server().await;
    let mut visitor = server.visitor();
    let before = ("referer", "https://openrunic.example.org/people?page=2");
    let answer = visitor
        .send(made_up(Method::POST, "/people", &[FROM_US, before]))
        .await;
    assert_eq!(answer.status(), 303);
    assert_eq!(
        answer.headers()["location"],
        "/sign-in?next=%2Fpeople%3Fpage%3D2&reason=expired"
    );
    // Where it came from may be made up as well.
    for before in [
        "https://evil.example.com/people",
        "https://openrunic.example.org.evil.example.com/",
        "x",
    ] {
        let request = made_up(Method::POST, "/people", &[FROM_US, ("referer", before)]);
        let answer = visitor.send(request).await;
        assert_eq!(
            answer.headers()["location"],
            "/sign-in?reason=expired",
            "{before}"
        );
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn a_form_that_no_page_of_ours_has_sent_does_nothing() {
    let (server, api) = server().await;
    let ours = "https://openrunic.example.org";
    for headers in [
        // A browser says where a form comes from, and a page cannot change what it says.
        vec![("sec-fetch-site", "cross-site")],
        vec![("sec-fetch-site", "same-site"), ("origin", ours)],
        vec![("sec-fetch-site", "none")],
        vec![("sec-fetch-site", "")],
        vec![("sec-fetch-site", "same-origin, cross-site")],
        // An older one only says from which server.
        vec![],
        vec![("origin", "null")],
        vec![("origin", "https://evil.example.com")],
        vec![("origin", "https://openrunic.example.org.evil.example.com")],
        vec![("origin", "https://evil.example.com/openrunic.example.org")],
        vec![("origin", "http://openrunic.example.org")],
        vec![("origin", "https://openrunic.example.org:8443")],
        vec![("origin", "openrunic.example.org")],
        vec![("referer", "https://openrunic.example.org/people")],
    ] {
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let mut visitor = server.signed_in("clinician");
            let answer = visitor
                .send(made_up(method.clone(), "/people", &headers))
                .await;
            assert_eq!(answer.status(), 403, "{method} {headers:?}");
            assert!(
                !answer.headers().contains_key("set-cookie"),
                "{method} {headers:?}"
            );
            let page = String::from_utf8(answer.into_body()).unwrap();
            assert!(
                page.contains("That request was refused"),
                "{method} {headers:?}: {page}"
            );
        }
        // Signing somebody out, or in as somebody else, is a change like every other.
        for address in ["/sign-out", "/sign-in", "/session"] {
            let mut visitor = server.signed_in("clinician");
            let answer = visitor.send(made_up(Method::POST, address, &headers)).await;
            assert_eq!(answer.status(), 403, "{address} {headers:?}");
            visitor.open("/about").await;
            visitor.sees("Open to somebody.");
        }
    }
    assert!(api.asked().is_empty(), "{:?}", api.asked());
}

#[tokio::test]
async fn a_form_of_ours_is_let_through_whatever_the_browser_can_say() {
    let (server, api) = server().await;
    let answer = serde_json::json!({ "fullName": "Mallory" });
    api.says("POST", PEOPLE, 201, &answer);
    for headers in [
        vec![FROM_US],
        vec![("origin", "https://openrunic.example.org")],
        vec![("origin", "HTTPS://OPENRUNIC.EXAMPLE.ORG")],
        // Some proxies ask this server by a name of their own and say what the browser asked for.
        vec![
            ("origin", "https://ehr.example.org"),
            ("x-forwarded-host", "ehr.example.org"),
        ],
        // Behind two of them the first word is what the browser asked for.
        vec![
            ("origin", "https://ehr.example.org"),
            ("x-forwarded-host", "ehr.example.org, inside.example.org"),
        ],
    ] {
        let mut visitor = server.signed_in("clinician");
        let answer = visitor
            .send(made_up(Method::POST, "/people", &headers))
            .await;
        assert_eq!(answer.status(), 303, "{headers:?}");
        assert_eq!(answer.headers()["location"], "/people", "{headers:?}");
    }
    assert_eq!(api.asked().len(), 5);
}

#[tokio::test]
async fn an_address_that_is_followed_never_changes_anything() {
    let (server, api) = server().await;
    let mut visitor = server.signed_in("clinician");
    // `/people` takes a form as well. What stands in its address is not one.
    visitor.open("/people?fullName=Mallory").await;
    visitor.sees("Tess Boris");
    let asked: Vec<_> = api.asked().into_iter().map(|asked| asked.method).collect();
    assert_eq!(asked, ["GET"]);
    // Neither does a picture with the address for signing out sign anybody out.
    visitor.open("/sign-out").await;
    assert_eq!(visitor.status(), 405);
    visitor.open("/people").await;
    assert_eq!(visitor.status(), 200);
}

async fn remove(change: Change<()>) -> Answer<Reply> {
    let removed: Result<serde_json::Value, _> = change.post("/bff/v0/removals", &()).await;
    let message = Message::done("Removed", format!("{removed:?}"));
    change.done("/", message)
}

#[tokio::test]
async fn a_change_that_was_put_at_an_address_to_follow_is_not_made() {
    let api = StandIn::start().await;
    api.answers("POST", "/bff/v0/removals", &());
    let pages = Router::new().route("/remove", get(remove).post(remove));
    let server = Server::new(testing::app(pages), &api);
    let mut visitor = server.signed_in("clinician");
    visitor.open("/remove").await;
    assert_eq!(visitor.status(), 500);
    assert!(api.asked().is_empty());
    let form = Request::post("/remove").header(FROM_US.0, FROM_US.1);
    let answer = visitor.send(form.body(String::new()).unwrap()).await;
    assert_eq!(answer.status(), 303);
    assert_eq!(api.asked().len(), 1);
}

/// The app with something in its frame that the API has to say.
fn with_a_frame_that_asks() -> App {
    let frame: Frame = |visit, page| {
        Box::pin(async move {
            let _: Answer<serde_json::Value> = visit.get("/bff/v0/frame").await;
            (app().frame)(visit, page).await
        })
    };
    App { frame, ..app() }
}

#[tokio::test]
async fn nothing_is_asked_in_the_name_of_somebody_who_has_not_come_to_our_pages() {
    let api = crate::support::api().await;
    api.answers("GET", "/bff/v0/frame", &());
    let server = Server::new(with_a_frame_that_asks(), &api);
    let mut visitor = server.signed_in("clinician");
    let forged = made_up(Method::POST, "/people", &[("sec-fetch-site", "cross-site")]);
    assert_eq!(visitor.send(forged).await.status(), 403);
    // A page that is open to everybody is the same for whoever is signed in.
    visitor.open("/about").await;
    assert!(api.asked().is_empty(), "{:?}", api.asked());
    visitor.open("/people").await;
    let _ = api.took("GET", "/bff/v0/frame");
}

#[tokio::test]
async fn an_address_that_does_not_exist_says_so_and_so_does_one_that_takes_no_form() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/no-such-page").await;
    assert_eq!(visitor.status(), 404);
    visitor.sees("Not found");
    let answer = visitor
        .send(made_up(Method::POST, "/breaks", &[FROM_US]))
        .await;
    assert_eq!(answer.status(), 405);
    assert_eq!(answer.headers()["allow"], "GET,HEAD");
}

#[tokio::test]
async fn a_page_that_breaks_says_so_and_takes_nothing_else_with_it() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/breaks").await;
    assert_eq!(visitor.status(), 500);
    visitor.sees("could not be displayed");
    assert_eq!(visitor.tab(), "This did not load");
    let log = server.log().join("\n");
    let reference = log
        .strip_prefix("reference ")
        .and_then(|log| log.split(':').next());
    let reference = reference.unwrap_or_else(|| panic!("{log}"));
    assert_eq!(reference.len(), 6);
    visitor.sees(reference);
    assert_eq!(log, format!("reference {reference}: /breaks broke"));
    visitor.does_not_see("on purpose");
    visitor.open("/people").await;
    visitor.sees("Tess Boris");
}

#[tokio::test]
async fn a_form_is_never_answered_with_a_page_that_would_send_it_again() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let request = made_up(Method::POST, "/answers-a-form-with-a-page", &[FROM_US]);
    let answer = visitor.send(request).await;
    assert_eq!(answer.status(), 500);
    assert_eq!(
        server.log(),
        ["/answers-a-form-with-a-page answered a form with a page"]
    );
}

/// The headers of an answer that say what a browser may do with it.
fn rules_of(answer: &axum::http::Response<Vec<u8>>) -> Vec<(&str, String)> {
    let names = [
        "cache-control",
        "content-security-policy",
        "permissions-policy",
        "referrer-policy",
        "strict-transport-security",
        "x-content-type-options",
        "x-frame-options",
    ];
    let said = names.map(|name| (name, answer.headers().get(name)));
    said.into_iter()
        .filter_map(|(name, value)| Some((name, value?.to_str().unwrap().to_owned())))
        .collect()
}

#[tokio::test]
async fn every_answer_says_what_a_browser_may_do_with_it() {
    let (server, _) = server().await;
    let page = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; font-src 'self'; \
                img-src 'self'; connect-src 'self'; media-src 'none'; form-action 'self'; \
                frame-ancestors 'none'; base-uri 'none'";
    let nothing = "default-src 'none'; frame-ancestors 'none'";
    let device = |microphone: &str| {
        format!(
            "camera=(), display-capture=(), geolocation=(), microphone={microphone}, payment=(), usb=()"
        )
    };
    let mut nobody = server.visitor();
    let mut somebody = server.signed_in("clinician");
    for (who, visitor, address, status, cache, policy, microphone) in [
        (
            "somebody",
            &mut somebody,
            "/people",
            200,
            "no-store",
            page,
            "(self)",
        ),
        (
            "somebody",
            &mut nobody,
            "/people",
            307,
            "no-store",
            nothing,
            "()",
        ),
    ] {
        let answer = visitor.send(made_up(Method::GET, address, &[])).await;
        assert_eq!(answer.status(), status, "{who} {address}");
        let expected = [
            ("cache-control", cache.to_owned()),
            ("content-security-policy", policy.to_owned()),
            ("permissions-policy", device(microphone)),
            ("referrer-policy", "same-origin".to_owned()),
            ("strict-transport-security", "max-age=31536000".to_owned()),
            ("x-content-type-options", "nosniff".to_owned()),
            ("x-frame-options", "DENY".to_owned()),
        ];
        assert_eq!(rules_of(&answer), expected, "{who} {address}");
    }
    // The same for whatever else there is.
    for address in [
        "/no-such-page",
        "/breaks",
        "/file",
        "/sign-out",
        "/api/health",
        "/about",
        "/sign-in",
    ] {
        for visitor in [&mut nobody, &mut somebody] {
            let answer = visitor.send(made_up(Method::GET, address, &[])).await;
            let rules = rules_of(&answer);
            assert_eq!(rules.len(), 7, "{address}: {rules:?}");
            let policy = answer.headers()["content-security-policy"]
                .to_str()
                .unwrap();
            assert!([page, nothing].contains(&policy), "{address}: {policy}");
            assert_eq!(answer.headers()["cache-control"], "no-store", "{address}");
        }
    }
}

#[tokio::test]
async fn an_address_over_plain_http_is_not_told_to_be_https_from_now_on() {
    let (server, _) = server().await;
    let mut visitor = server.visitor();
    visitor.arrives_at("http://localhost:3000");
    let answer = visitor.send(made_up(Method::GET, "/about", &[])).await;
    assert!(!answer.headers().contains_key("strict-transport-security"));
}

#[tokio::test]
async fn the_files_of_the_app_are_there_for_everybody_and_can_be_kept_for_good() {
    let (server, _) = server().await;
    let mut visitor = server.visitor();
    visitor.open("/about").await;
    for (address, kind) in files(&mut visitor).await {
        let answer = visitor.send(made_up(Method::GET, &address, &[])).await;
        assert_eq!(answer.status(), 200, "{address}");
        assert_eq!(answer.headers()["content-type"], kind, "{address}");
        assert_eq!(
            answer.headers()["cache-control"],
            "public, max-age=31536000, immutable"
        );
        assert_eq!(answer.headers()["x-content-type-options"], "nosniff");
        assert!(!answer.body().is_empty(), "{address}");
    }
}

#[tokio::test]
async fn what_gets_smaller_travels_compressed_to_a_browser_that_can_unpack_it() {
    let (server, _) = server().await;
    let mut visitor = server.visitor();
    let mut addresses = vec!["/about".to_owned()];
    addresses.extend(
        files(&mut visitor)
            .await
            .into_iter()
            .map(|(address, _)| address),
    );
    for address in addresses {
        let plain = visitor.send(made_up(Method::GET, &address, &[])).await;
        assert!(
            !plain.headers().contains_key("content-encoding"),
            "{address}"
        );
        let request = made_up(Method::GET, &address, &[("accept-encoding", "br, gzip")]);
        let packed = visitor.send(request).await;
        assert_eq!(packed.headers()["content-encoding"], "gzip", "{address}");
        // Or a cache on the way hands it to somebody who cannot read it.
        assert_eq!(packed.headers()["vary"], "accept-encoding", "{address}");
        assert!(packed.body().len() * 2 < plain.body().len(), "{address}");
        let mut unpacked = Vec::new();
        GzDecoder::new(packed.body().as_slice())
            .read_to_end(&mut unpacked)
            .unwrap();
        assert_eq!(&unpacked, plain.body(), "{address}");
    }

    // Whoever cannot unpack it gets it as it is, and whoever takes neither is told so.
    for (takes, status, is_packed) in [
        ("gzip;q=0", 200, false),
        ("identity;q=0, gzip", 200, true),
        ("identity;q=0", 406, false),
    ] {
        let request = made_up(Method::GET, "/about", &[("accept-encoding", takes)]);
        let answer = visitor.send(request).await;
        assert_eq!(answer.status(), status, "{takes}");
        let packed = answer.headers().contains_key("content-encoding");
        assert_eq!(packed, is_packed, "{takes}");
    }

    // A font is compressed already.
    let font = openrunic_ui::files()
        .find(|file| file.content_type == "font/woff2")
        .unwrap();
    let address = format!("{}{}", openrunic_ui::FOLDER, font.name);
    let answer = visitor
        .send(made_up(
            Method::GET,
            &address,
            &[("accept-encoding", "gzip")],
        ))
        .await;
    assert_eq!(answer.body().as_slice(), &*font.bytes);
    assert!(!answer.headers().contains_key("content-encoding"));
}

/// The addresses in the head of the page, with what each has to be.
async fn files(visitor: &mut Visitor) -> Vec<(String, &'static str)> {
    let answer = visitor.send(made_up(Method::GET, "/about", &[])).await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    let address = |after: &str| {
        let rest = page
            .split_once(after)
            .unwrap_or_else(|| panic!("{after} is not in {page}"))
            .1;
        rest.split('"').next().unwrap().to_owned()
    };
    vec![
        (
            address("rel=\"stylesheet\" href=\""),
            "text/css; charset=utf-8",
        ),
        (
            address("type=\"module\" src=\""),
            "text/javascript; charset=utf-8",
        ),
    ]
}

#[tokio::test]
async fn an_address_to_go_to_cannot_add_a_header() {
    let next = "/people?q=Zoë Ü\r\nSet-Cookie: a=b%20c";
    let pages = Router::new().route(
        "/next",
        get(move |guest: Guest| async move { guest.go(next) }),
    );
    let app = App {
        open: &["/next"],
        ..testing::app(pages)
    };
    let mut visitor = Server::new(app, &StandIn::start().await).visitor();
    let answer = visitor.send(Request::get("/next").body("").unwrap()).await;
    assert_eq!(answer.status(), 307);
    assert_eq!(
        answer.headers()["location"],
        "/people?q=Zo%C3%AB%20%C3%9C%0D%0ASet-Cookie:%20a=b%20c"
    );
    assert!(!answer.headers().contains_key("set-cookie"));
}

#[tokio::test]
async fn a_file_comes_with_a_name_that_cannot_add_a_header() {
    let (server, _) = server().await;
    let mut visitor = server.signed_in("clinician");
    let answer = visitor.send(made_up(Method::GET, "/file", &[])).await;
    assert_eq!(
        answer.headers()["content-disposition"],
        "attachment; filename=\"list-of--all---Set-Cookie:-a=b.csv\""
    );
    assert_eq!(answer.headers()["content-type"], "text/csv");
    assert_eq!(answer.body(), b"name\n");
}
