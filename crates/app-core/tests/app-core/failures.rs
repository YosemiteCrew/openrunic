//! What somebody reads when the API refuses, does not know something, or is gone.

use axum::Router;
use axum::http::Request;
use axum::routing::{get, post};
use maud::{Html, html};
use openrunic_app_core::testing::{self, Role, Server, StandIn};
use openrunic_app_core::{Answer, App, Change, Failure, FailureKind, Mistakes, Page, Reply, Visit};
use openrunic_i18n::Language;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::time::{Duration, Instant};

use crate::support::{PEOPLE, api, app};

/// Who is on the page.
const PATIENT: &str = "/bff/v0/patients/7";

/// What stands beside them.
const VISITS: &str = "/bff/v0/visits";

async fn chart(visit: Visit) -> Answer {
    let patient: Answer<Value> = visit.get(PATIENT).await;
    let patient = patient.map_err(|failure| failure.about("this patient"))?;
    let visits: Answer<Vec<String>> = visit.get(VISITS).await;
    let visits = visit.part("the visits", visits, |visits| {
        html! { ul { @for visit in visits { li { (visit) } } } }
    })?;
    let name = patient["name"].as_str().unwrap_or_default();
    Ok(Page::new(name, visits))
}

/// Somebody in front of a chart.
async fn desk() -> (StandIn, testing::Visitor) {
    let api = StandIn::start().await;
    api.answers("GET", PATIENT, &json!({ "name": "Testina Patientsson" }));
    api.answers("GET", VISITS, &["12 August"]);
    let app = testing::app(Router::new().route("/chart", get(chart)));
    let visitor = Server::new(app, &api).signed_in("clinician");
    (api, visitor)
}

#[tokio::test]
async fn every_way_to_fail_has_a_page_of_its_own() {
    let api = api().await;
    let mut visitor = Server::new(app(), &api).signed_in("clinician");
    let problem =
        |detail: &str| json!({ "title": "Problem", "detail": detail, "requestId": "req-7" });
    for (answered, shown, title, sentence, may_pass) in [
        (
            403,
            403,
            "Your role cannot open this",
            "Your role does not include access to this screen. Roles are given where your practice manages its \
             sign-ins.",
            false,
        ),
        (
            404,
            404,
            "Not found",
            "openrunic could not find this screen. It may have been merged or removed.",
            false,
        ),
        (
            501,
            501,
            "Not built yet",
            "This part of openrunic is not implemented yet, so this screen has nothing to show.",
            false,
        ),
        (
            409,
            400,
            "That request was refused",
            "The record was changed by somebody else.",
            false,
        ),
        (
            422,
            400,
            "That request was refused",
            "The record was changed by somebody else.",
            false,
        ),
        (
            500,
            500,
            "The server could not answer",
            "The server failed while loading this screen. Try again;",
            true,
        ),
        (
            503,
            500,
            "The server could not answer",
            "The server failed while loading this screen.",
            true,
        ),
    ] {
        api.says(
            "GET",
            PEOPLE,
            answered,
            &problem("The record was changed by somebody else."),
        );
        visitor.open("/people?view=all").await;
        assert_eq!(
            (visitor.status(), visitor.address()),
            (shown, "/people?view=all"),
            "{answered}"
        );
        visitor.find(Role::Heading.named(title));
        let alert = visitor.find(Role::Alert);
        alert.says(sentence);
        // Whoever looks into it needs the number, and nobody else can find it out.
        alert.says("Request id req-7");
        // A button that cannot help only makes people press it.
        assert_eq!(
            alert.all(Role::Link).len(),
            usize::from(may_pass),
            "{answered}"
        );
        if may_pass {
            assert_eq!(
                alert.all(Role::Link)[0].attribute("href"),
                Some("/people?view=all")
            );
        }
    }
    // Nothing looks like a list with nobody in it.
    visitor.finds_no(Role::List);
    // Nobody is asked to report a number that is not there.
    api.says("GET", PEOPLE, 500, &json!({}));
    visitor.open("/people").await;
    visitor
        .find(Role::Alert)
        .says("openrunic could not load this screen. Try again.");
    visitor.does_not_see("equest id");
    api.answers("GET", PEOPLE, &["Tess"]);
    visitor.press("Try again").await;
    visitor.sees("Tess");
}

/// Answers a form with the visits.
async fn asked_for(change: Change<()>) -> Answer<Reply> {
    let visits: Answer<Value> = change.get(VISITS).await;
    let visits = change.part("the visits", visits, |_| Html::default())?;
    change.ask(Page::new("Visits", visits))
}

#[tokio::test]
async fn nobody_is_led_to_an_address_that_only_takes_a_form() {
    let api = StandIn::start().await;
    api.says("GET", VISITS, 500, &json!({}));
    let app = testing::app(Router::new().route("/visits", post(asked_for)));
    let mut visitor = Server::new(app, &api).signed_in("clinician");
    let form = Request::post("/visits").header("sec-fetch-site", "same-origin");
    let answer = visitor.send(form.body(String::new()).unwrap()).await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    assert!(page.contains("The server could not answer"), "{page}");
    assert!(!page.contains(r#"href="/visits""#), "{page}");
}

/// Somebody who lacks a site asks for that site. If the page spoke of their role, an admin would give them one for nothing.
#[tokio::test]
async fn a_refusal_says_what_is_missing() {
    let api = api().await;
    let server = Server::new(app(), &api);
    let mut visitor = server.signed_in("clinician");
    let closed = "This remittance has lines about accounts that you cannot open (2).";
    for (reason, title, sentence) in [
        (
            None,
            "Your role cannot open this",
            "Your role does not include access to this screen. Roles are given where your practice manages its \
             sign-ins.",
        ),
        (
            Some("facility"),
            "That is at another site",
            "openrunic cannot show this screen, because it belongs to a site that you do not have access to. Sites \
             are added where your practice manages its sign-ins.",
        ),
        (Some("closed-accounts"), "That request was refused", closed),
    ] {
        let mut problem = json!({ "title": "Problem", "detail": closed, "requestId": "req-7" });
        if let Some(reason) = reason {
            problem["reason"] = json!(reason);
        }
        api.says("GET", PEOPLE, 403, &problem);
        visitor.open("/people").await;
        assert_eq!(visitor.status(), 403);
        visitor.find(Role::Heading.named(title));
        let alert = visitor.find(Role::Alert);
        alert.says(sentence);
        alert.says("Request id req-7");
    }
    visitor.reads("es");
    api.says(
        "GET",
        PEOPLE,
        403,
        &json!({ "title": "Problem", "reason": "facility" }),
    );
    visitor.open("/people").await;
    visitor.find(Role::Heading.named("Pertenece a otra sede"));
}

#[tokio::test]
async fn an_api_that_is_gone_and_one_that_says_something_else_are_two_things() {
    let api = api().await;
    let server = Server::new(app(), &api);
    let mut visitor = server.signed_in("clinician");
    api.is_silent("GET", PEOPLE);
    visitor.open("/people").await;
    assert_eq!(visitor.status(), 503);
    visitor.find(Role::Heading.named("No connection to the server"));
    visitor
        .find(Role::Alert)
        .says("openrunic could not reach the server, so this screen did not load.");
    api.answers("GET", PEOPLE, &json!({ "secret-of-a-patient": 1 }));
    visitor.open("/people").await;
    assert_eq!(visitor.status(), 502);
    visitor.find(Role::Heading.named("This did not load"));
    visitor.find(Role::Link.named("Try again"));
    let log = server.log();
    assert!(
        log[0].starts_with("the API did not answer /bff/v0/people: "),
        "{log:?}"
    );
    assert_eq!(
        log[1..],
        ["the answer of the API to /bff/v0/people could not be read, line 1 column 0"]
    );
}

/// Nobody but the log can say why: a wrong address, a server that is down and a certificate that is over all look the same
/// on the page.
#[tokio::test]
async fn the_log_says_why_the_api_could_not_be_reached() {
    let nobody = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", nobody.local_addr().unwrap());
    drop(nobody);
    let server = Server::with(app(), &[("OPENRUNIC_API_INTERNAL_URL", &address)]);
    server.signed_in("clinician").open("/people").await;
    let log = server.log();
    let refused = "the API did not answer /bff/v0/people: Connection refused";
    assert!(log[0].starts_with(refused), "{log:?}");
}

#[tokio::test]
async fn what_a_server_in_between_says_is_not_shown_to_anybody() {
    let api = api().await;
    let mut visitor = Server::new(app(), &api).signed_in("clinician");
    for (status, title) in [
        (502, "The server could not answer"),
        (403, "Your role cannot open this"),
    ] {
        api.says_text(
            "GET",
            PEOPLE,
            status,
            "<h1>proxy at 10.0.0.7 has no answer from db.internal</h1>",
        );
        visitor.open("/people").await;
        visitor.find(Role::Heading.named(title));
        visitor.does_not_see("10.0.0.7");
        visitor.does_not_see("Request id");
    }
}

#[tokio::test]
async fn a_page_can_say_what_there_was_to_see() {
    let (api, mut visitor) = desk().await;
    api.says("GET", PATIENT, 404, &json!({ "title": "Not found" }));
    visitor.open("/chart").await;
    visitor.sees("openrunic could not find this patient. It may have been merged or removed.");
}

/// The API does not tell a chart that is closed to somebody from one that is not there.
#[test]
fn a_chart_that_is_not_there_may_be_closed() {
    let of = |kind| Failure::new(kind).in_a_chart("this patient");
    let explained = |kind, t| of(kind).explained(t, "this patient");
    let (title, message) = explained(FailureKind::NotFound, Language::En);
    assert_eq!(title, "Not found");
    assert_eq!(
        message,
        "openrunic could not find this patient, or the chart is closed to you. Whoever has seen the patient or is \
         in their care team can open such a chart, and so can everybody who works at a site where the patient is \
         booked or was within the last year."
    );
    let (_, message) = explained(FailureKind::NotFound, Language::Es);
    assert!(message.contains("o la historia clínica está cerrada para usted. Quien haya atendido"));
    // Nothing else that can go wrong has to do with that.
    for kind in [FailureKind::Forbidden, FailureKind::Unreachable] {
        let plain = Failure::new(kind).explained(Language::En, "this patient");
        assert_eq!(explained(kind, Language::En), plain);
    }
}

/// Whoever gave up earlier would say that nobody knows whether it was saved, and it would be there a moment later. The
/// clock of this test goes on by itself as soon as the API has the question.
#[tokio::test]
async fn a_page_waits_for_the_api_as_long_as_the_api_may_work_on_something() {
    let there = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", there.local_addr().unwrap());
    let server = Server::with(app(), &[("OPENRUNIC_API_INTERNAL_URL", &address)]);
    let mut visitor = server.signed_in("clinician");
    let api = async {
        let (connection, _) = there.accept().await.unwrap();
        connection.readable().await.unwrap();
        tokio::time::pause();
        (connection, Instant::now())
    };
    let ((_connection, asked), ()) = tokio::join!(api, visitor.open("/people"));
    let took = asked.elapsed();
    let minutes = |minutes: u64| Duration::from_secs(60 * minutes);
    // A prescription may take twelve minutes, and that is the longest.
    assert!((minutes(12)..minutes(14)).contains(&took), "{took:?}");
    visitor.find(Role::Heading.named("No connection to the server"));
}

#[tokio::test]
async fn the_frame_of_an_app_for_others_says_it_in_its_own_words() {
    let api = StandIn::start().await;
    let app = App {
        frame: |_, page| {
            Box::pin(async move {
                let words = match page.failure.as_ref().map(|failure| failure.kind) {
                    Some(FailureKind::NotFound) => html! { p { "Ask your care team." } },
                    Some(_) => html! { p { "Try again later." } },
                    None => page.body,
                };
                let body = html! {
                    main id="main" tabindex="-1" {
                        h1 { "Your record" }
                        (words)
                        @if let Some(address) = &page.again { a href=(address) { "Once more" } }
                    }
                };
                Page { body, ..page }
            })
        },
        ..testing::app(Router::new().route("/chart", get(chart)))
    };
    let mut visitor = Server::new(app, &api).signed_in("patient-portal");
    for (status, words) in [(404, "Ask your care team."), (500, "Try again later.")] {
        api.says(
            "GET",
            PATIENT,
            status,
            &json!({ "detail": "No such thing." }),
        );
        visitor.open("/chart?day=2").await;
        assert_eq!(visitor.status(), status);
        visitor.sees(words);
        visitor.does_not_see("this patient");
        // Only what may pass is worth another try, and that leads to where somebody was.
        if status == 500 {
            let again = visitor.find(Role::Link.named("Once more"));
            assert_eq!(again.attribute("href"), Some("/chart?day=2"));
        } else {
            visitor.finds_no("Once more");
        }
    }
    // What fails beside something else is no reason to take the page away.
    api.answers("GET", PATIENT, &json!({ "name": "Testina Patientsson" }));
    api.says("GET", VISITS, 500, &json!({ "detail": "No such thing." }));
    visitor.open("/chart").await;
    visitor.sees("the visits");
    visitor.does_not_see("Try again later.");
}

#[test]
fn a_form_knows_what_the_api_said_about_all_of_it() {
    let refused = Mistakes::from(Failure::new(FailureKind::Forbidden));
    assert_eq!(
        refused.failure().map(|failure| failure.kind),
        Some(FailureKind::Forbidden)
    );
    let mut own = Mistakes::default();
    own.at("name", "Enter a name.");
    assert!(own.failure().is_none());
}

#[test]
fn a_no_is_not_the_same_as_an_answer_that_never_came() {
    use FailureKind::{
        Broken, Forbidden, NotBuilt, NotFound, Refused, SignedOut, Unreachable, Unreadable,
    };
    let is_a_no = |kinds: [FailureKind; 4]| kinds.map(FailureKind::is_a_no);
    assert_eq!(is_a_no([Forbidden, NotFound, NotBuilt, Refused]), [true; 4]);
    assert_eq!(
        is_a_no([SignedOut, Broken, Unreachable, Unreadable]),
        [false; 4]
    );
}

#[tokio::test]
async fn what_stands_beside_the_page_fails_by_itself() {
    let (api, mut visitor) = desk().await;
    visitor.open("/chart").await;
    visitor.sees("12 August");
    api.is_silent("GET", VISITS);
    visitor.open("/chart?tab=visits").await;
    assert_eq!(visitor.status(), 200);
    visitor.find(Role::Heading.named("Testina Patientsson"));
    visitor
        .find(Role::Alert)
        .says("so the visits did not load.");
    // It stands on a page that has a heading, and no level is left out.
    visitor.find(Role::Heading.named("No connection to the server"));
    api.answers("GET", VISITS, &["12 August"]);
    visitor.press("Try again").await;
    assert_eq!(visitor.address(), "/chart?tab=visits");
    visitor.sees("12 August");
}

#[tokio::test]
async fn a_session_that_has_ended_takes_the_whole_page_with_it() {
    let (api, mut visitor) = desk().await;
    api.says("GET", VISITS, 401, &json!({ "title": "Unauthorized" }));
    visitor.open("/chart").await;
    assert_eq!(visitor.address(), "/sign-in?next=%2Fchart&reason=expired");
    visitor.does_not_see("Testina");
}
