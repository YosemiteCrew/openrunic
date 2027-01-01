//! The page for signing in.

use axum::http::Request;
use openrunic_api_core::{DEMO_PATIENT, DEMO_STAFF};
use openrunic_app_core::testing::{Element, Role};
use serde_json::json;

use crate::support::{ME, USER, app};

const DEVELOPMENT: (&str, &str) = ("OPENRUNIC_ENV", "development");
const DEMONSTRATION: (&str, &str) = ("OPENRUNIC_DEMO_MODE", "true");
const TOKEN: &str = "Access token";

/// The settings of a practice that has a sign-in server.
const WITH_SERVER: [(&str, &str); 3] = [
    ("OIDC_ISSUER", "https://id.example.org"),
    ("OIDC_CLIENT_ID", "openrunic"),
    (
        "OIDC_REDIRECT_URI",
        "https://openrunic.example.org/auth/callback",
    ),
];

#[tokio::test]
async fn somebody_signs_in_as_one_of_the_people_with_one_press() {
    let (server, api) = app(&[DEVELOPMENT]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    visitor.press("Reva Claimsworth (biller)").await;
    assert_eq!(visitor.address(), "/schedule");
    visitor
        .find(Role::Banner)
        .says("Signed in as Reva Claimsworth");
    let biller = DEMO_STAFF
        .iter()
        .find(|person| person.role == "biller")
        .unwrap();
    assert_eq!(api.took("GET", ME).token.as_deref(), Some(biller.token));

    // Whatever is sent from a page says who it belongs to, and that is whom the API knows by this token.
    let page = Request::get("/schedule").body(String::new()).unwrap();
    let page = String::from_utf8(visitor.send(page).await.into_body()).unwrap();
    let belongs = format!(r#"name="signed-in-as" value="{USER}""#);
    assert!(page.contains(&belongs), "{page}");
}

#[tokio::test]
async fn everybody_of_the_demo_practice_is_offered_and_can_get_in() {
    let (server, _) = app(&[DEVELOPMENT]).await;
    for person in &DEMO_STAFF {
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        visitor
            .press(&format!("{} ({})", person.name, person.role))
            .await;
        visitor.find(Role::Banner).says(person.name);

        // The same with the token typed, as somebody does who has it written down.
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        visitor.fill(TOKEN, person.token);
        visitor.press("Sign in").await;
        visitor.find(Role::Banner).says(person.name);
    }
}

#[tokio::test]
async fn a_practice_offers_nobody_and_takes_none_of_the_public_tokens() {
    for settings in [
        &[][..],
        &[("OPENRUNIC_DEMO_MODE", "TRUE")],
        &[("OPENRUNIC_ENV", "production")],
    ] {
        let (server, api) = app(settings).await;
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        visitor.does_not_see("Development sign-in");
        visitor.does_not_see("Demonstration");
        visitor.does_not_see("Reva Claimsworth");
        for person in &DEMO_STAFF {
            visitor.fill(TOKEN, person.token);
            visitor.press("Sign in").await;
            assert_eq!(visitor.status(), 422);
            assert!(visitor.find(TOKEN).mistake().is_some());
        }
        assert!(
            api.asked().is_empty(),
            "a public token was sent to the API of a practice"
        );
        visitor.open("/patients").await;
        assert!(visitor.address().starts_with("/sign-in?"));
    }
}

#[tokio::test]
async fn a_token_that_is_not_right_is_refused_without_saying_what_is_wrong_with_it() {
    let (server, api) = app(&[DEVELOPMENT]).await;
    let right = DEMO_STAFF[0].token;
    let wrong = [
        "made-up".to_owned(),
        DEMO_PATIENT.token.to_owned(),
        format!("{right} "),
        format!(" {right}"),
        right.to_uppercase(),
        right[..right.len() - 1].to_owned(),
        format!("{right}a"),
        format!("{right}\u{0}"),
        String::new(),
        "x".repeat(5000),
    ];
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    for (place, token) in wrong.into_iter().enumerate() {
        visitor.fill(TOKEN, &token);
        visitor.press("Sign in").await;
        assert_eq!(visitor.status(), 422, "token {place}");
        assert_eq!(
            visitor.find(TOKEN).mistake().as_deref(),
            Some("That access token was not recognised.")
        );
        assert_eq!(visitor.focus().unwrap().name(), TOKEN);
        // It is not sent back, because somebody else may be next to use this computer.
        assert_eq!(visitor.find(TOKEN).value(), "");
        assert!(
            visitor
                .cookies()
                .iter()
                .all(|(name, _)| !name.contains("session"))
        );
    }
    assert!(api.asked().is_empty());
    let log = server.log().join("\n");
    let is_there = log.contains("made-up") || log.contains(right);
    assert!(!is_there, "a token is in the log");
}

#[tokio::test]
async fn a_token_is_out_of_sight_and_not_remembered_by_the_browser() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    let field = visitor.find(TOKEN);
    assert_eq!(
        (field.attribute("type"), field.attribute("autocomplete")),
        (Some("password"), Some("off"))
    );
    assert_eq!(
        field.description(),
        "The bearer token your deployment issued you."
    );
}

#[tokio::test]
async fn an_api_that_does_not_answer_is_not_blamed_on_the_token() {
    let (server, api) = app(&[DEVELOPMENT]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in?next=/patients").await;
    for status in [500, 503, 403, 404] {
        api.says("GET", ME, status, &json!({}));
        visitor.press("Adaeze Okafor, MD (clinician)").await;
        visitor
            .find(Role::Alert)
            .says("The sign-in service could not be reached.");
        assert_eq!(visitor.find(TOKEN).mistake(), None);
        assert_eq!(visitor.address(), "/sign-in");
    }
    // Neither is one that does not say who somebody is.
    let nobody = json!({ "userId": null, "roles": [], "permissions": [] });
    for answer in [json!({ "something": "else" }), nobody] {
        api.answers("GET", ME, &answer);
        visitor.press("Adaeze Okafor, MD (clinician)").await;
        visitor
            .find(Role::Alert)
            .says("The sign-in service could not be reached.");
    }

    let somebody = json!({ "userId": "u-7", "roles": [], "permissions": [] });
    api.answers("GET", ME, &somebody);
    visitor.press("Adaeze Okafor, MD (clinician)").await;
    assert_eq!(
        visitor.address(),
        "/patients",
        "where somebody wanted to go is not lost on the way"
    );
}

#[tokio::test]
async fn an_api_that_does_not_know_the_token_refuses_it() {
    let (server, api) = app(&[DEVELOPMENT]).await;
    api.says("GET", ME, 401, &json!({}));
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    visitor.press("Adaeze Okafor, MD (clinician)").await;
    assert_eq!(
        visitor.find(TOKEN).mistake().as_deref(),
        Some("That access token was not recognised.")
    );
}

#[tokio::test]
async fn somebody_comes_back_to_the_page_they_wanted_and_to_no_other_server() {
    let (server, _) = app(&[DEVELOPMENT]).await;
    for (next, to) in [
        ("%2Fpatients%3Fview%3Dactive", "/patients?view=active"),
        ("https%3A%2F%2Fevil.example%2F", "/schedule"),
        ("%2F%2Fevil.example", "/schedule"),
        ("%2F%5Cevil.example", "/schedule"),
        ("javascript%3Aalert(1)", "/schedule"),
        ("%2Fsign-in", "/schedule"),
        ("%2Fpatients%0D%0ASet-Cookie%3A%20a%3Db", "/schedule"),
        ("", "/schedule"),
    ] {
        let mut visitor = server.visitor();
        visitor.open(&format!("/sign-in?next={next}")).await;
        visitor.press("Adaeze Okafor, MD (clinician)").await;
        assert_eq!(
            (visitor.address(), visitor.elsewhere()),
            (to, None),
            "{next}"
        );

        let mut visitor = server.visitor();
        visitor.open(&format!("/sign-in?next={next}")).await;
        visitor.fill(TOKEN, "made-up");
        visitor.press("Sign in").await;
        visitor.fill(TOKEN, DEMO_STAFF[0].token);
        visitor.press("Sign in").await;
        assert_eq!(
            (visitor.address(), visitor.elsewhere()),
            (to, None),
            "{next}"
        );
    }
}

#[tokio::test]
async fn a_form_says_why_somebody_is_here_again() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in?reason=idle").await;
    visitor.sees("You were signed out after 15 minutes without activity.");
    visitor.sees("What was typed there and not saved is gone.");
    visitor
        .open("/sign-in?next=%2Fpatients&reason=expired")
        .await;
    visitor.sees("Your session has ended.");
    visitor
        .open("/sign-in?next=%2Fpatients&reason=failed")
        .await;
    let notice = visitor.find(Role::Status);
    notice.says("Caution");
    notice.says("Signing in with your organisation did not work.");
    notice.says("Try again.");
    visitor.open("/sign-in?reason=unreachable").await;
    let notice = visitor.find(Role::Alert);
    notice.says("Error");
    notice.says("The sign-in service of your organisation did not answer.");
    notice.says("Wait a moment, then try again.");
    // Of several the first counts, and what is no reason is none.
    visitor.open("/sign-in?reason=idle&reason=expired").await;
    visitor.sees("You were signed out after 15 minutes without activity.");
    for address in ["/sign-in", "/sign-in?reason=curiosity", "/sign-in?reason="] {
        visitor.open(address).await;
        visitor.does_not_see("You were signed out");
        visitor.does_not_see("Your session has ended.");
        visitor.does_not_see("your organisation did not");
    }
}

#[tokio::test]
async fn a_demonstration_says_what_it_is_before_somebody_picks_a_name() {
    let (server, _) = app(&[DEMONSTRATION]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    let people = visitor.find(Role::Group.named("Demonstration"));
    people.says("This is a demonstration of openrunic. Every record in it is invented");
    assert_eq!(people.all(Role::Button).len(), DEMO_STAFF.len());
    visitor.does_not_see("Development sign-in");
    visitor.press("Fronta Deskly (front-desk)").await;
    assert_eq!(visitor.address(), "/schedule");

    let (server, _) = app(&[DEVELOPMENT]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    visitor
        .find(Role::Group.named("Development sign-in"))
        .says("fixtures rather than credentials");
    visitor.does_not_see("This is a demonstration");
}

#[tokio::test]
async fn the_sign_in_server_of_the_practice_is_offered_where_there_is_one() {
    let (server, _) = app(&WITH_SERVER).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in?next=%2Fpatients").await;
    let link = visitor.find(Role::Link.named("Sign in with your organisation"));
    assert_eq!(link.attribute("href"), Some("/auth/start?next=%2Fpatients"));
    // A field that takes nobody's token has no place beside it. Only the demo people have one that counts.
    visitor.finds_no(TOKEN);
    let is_the_button = |link: &Element| {
        let class = link.attribute("class").unwrap_or_default();
        class.contains("or-btn--primary")
    };
    assert!(is_the_button(&link));
    for (setting, value) in [DEVELOPMENT, ("OPENRUNIC_DEMO_MODE", "true")] {
        let (server, _) = app(&[&WITH_SERVER[..], &[(setting, value)]].concat()).await;
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        let link = visitor.find("Sign in with your organisation");
        assert!(!is_the_button(&link));
        visitor.find(TOKEN);
    }

    // One setting that is missing is as good as all of them.
    for missing in 0..WITH_SERVER.len() {
        let mut settings = WITH_SERVER.to_vec();
        settings.remove(missing);
        let (server, _) = app(&settings).await;
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        visitor.finds_no("Sign in with your organisation");
        visitor.find(TOKEN);
    }
}

#[tokio::test]
async fn the_page_stands_alone_and_in_no_search_engine() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    assert_eq!(visitor.tab(), "Sign in - openrunic");
    assert_eq!(visitor.all(Role::Heading)[0].name(), "Sign in");
    visitor.finds_no(Role::Navigation);
    visitor.finds_no(Role::Banner);
    let request = axum::http::Request::get("/sign-in")
        .body(String::new())
        .unwrap();
    let answer = visitor.send(request).await;
    let html = String::from_utf8(answer.into_body()).unwrap();
    assert!(
        html.contains(r#"<meta name="robots" content="noindex, nofollow">"#),
        "{html}"
    );
}

#[tokio::test]
async fn somebody_who_is_signed_in_is_not_asked_again() {
    let (server, _) = app(&[]).await;
    let mut visitor = server.signed_in("clinician");
    visitor.open("/sign-in?next=%2Fpatients").await;
    assert_eq!(visitor.address(), "/schedule");
}
