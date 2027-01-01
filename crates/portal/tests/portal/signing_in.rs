//! The way in, and what ends a visit.

use axum::http::Request;
use jiff::SignedDuration;
use openrunic_api_core::{DEMO_PATIENT, DEMO_STAFF};
use openrunic_api_portal::path;
use openrunic_app_core::testing::{Role, Visitor};

use crate::support::{portal, problem, signed_in};

const DEVELOPMENT: (&str, &str) = ("OPENRUNIC_ENV", "development");
const DEMONSTRATION: (&str, &str) = ("OPENRUNIC_DEMO_MODE", "true");
const TOKEN: &str = "Access token";

fn has_a_session(visitor: &Visitor) -> bool {
    let cookies = visitor.cookies();
    cookies
        .iter()
        .any(|(name, value)| name.contains("session") && !value.is_empty())
}

#[tokio::test]
async fn a_token_that_the_api_knows_opens_the_record() {
    let (server, api) = portal(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    assert_eq!(visitor.tab(), "Sign in - patient portal");
    visitor.fill(TOKEN, "a-token-of-hers");
    visitor.press("Sign in").await;
    assert_eq!(visitor.address(), "/");
    visitor.find(Role::Banner).says("Testina Patientsson");
    assert!(has_a_session(&visitor));
    let first = &api.asked()[0];
    assert_eq!(
        (first.address.as_str(), first.token.as_deref()),
        (path::PATIENT, Some("a-token-of-hers"))
    );
    assert_eq!(
        api.took("GET", path::HOME).token.as_deref(),
        Some("a-token-of-hers")
    );
}

/// Somebody copies it from a letter or a message, and a blank often comes along.
#[tokio::test]
async fn a_blank_before_or_behind_a_token_is_no_part_of_it() {
    for (case, typed) in [
        ("on both sides", " a-token-of-hers "),
        ("before it", " a-token-of-hers"),
        ("behind it", "a-token-of-hers\t "),
    ] {
        let (server, api) = portal(&[]).await;
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        visitor.fill(TOKEN, typed);
        visitor.press("Sign in").await;
        assert_eq!(visitor.address(), "/", "{case}");
        assert!(has_a_session(&visitor), "{case}");
        // The one that is asked about is the one that the session keeps.
        for address in [path::PATIENT, path::HOME] {
            let sent = api.took("GET", address).token;
            assert!(sent.as_deref() == Some("a-token-of-hers"), "{case}");
        }
    }
}

#[tokio::test]
async fn whoever_was_on_the_way_somewhere_gets_there_and_never_to_another_site() {
    let (server, _api) = portal(&[]).await;
    for (next, address) in [
        ("%2Fbills", "/bills"),
        ("%2Fappointments%3Fday%3D2", "/appointments?day=2"),
        ("https%3A%2F%2Felsewhere.example.com%2F", "/"),
        ("%2F%2Felsewhere.example.com", "/"),
        ("%2F%5Celsewhere.example.com", "/"),
        ("%2Fsign-in", "/"),
        ("bills", "/"),
    ] {
        let mut visitor = server.visitor();
        visitor.open(&format!("/sign-in?next={next}")).await;
        visitor.fill(TOKEN, "a-token-of-hers");
        visitor.press("Sign in").await;
        assert_eq!(visitor.address(), address, "{next}");
        assert_eq!(visitor.elsewhere(), None);
    }
}

#[tokio::test]
async fn a_token_that_opens_no_record_is_refused_without_saying_why() {
    // The API does not know the first, and the second belongs to somebody who works at the practice.
    for status in [401, 403] {
        let (server, api) = portal(&[]).await;
        api.says(
            "GET",
            path::PATIENT,
            status,
            &problem(status, "Something about principals."),
        );
        let mut visitor = server.visitor();
        visitor.open("/sign-in?next=%2Fbills").await;
        visitor.fill(TOKEN, "made-up");
        visitor.press("Sign in").await;
        assert_eq!(visitor.status(), 422);
        let token = visitor.find(TOKEN);
        assert_eq!(
            token.mistake().as_deref(),
            Some("That access token was not accepted.")
        );
        // It is not sent back, because somebody else may be next to use this phone.
        assert_eq!(token.value(), "");
        assert_eq!(visitor.focus().unwrap().name(), TOKEN);
        visitor.does_not_see("principals");
        visitor.does_not_see("The portal could not sign you in.");
        assert!(!has_a_session(&visitor));
        assert!(!server.log().join("\n").contains("made-up"));

        // Where they wanted to go is not forgotten.
        api.answers("GET", path::PATIENT, &crate::support::patient());
        visitor.fill(TOKEN, "a-token-of-hers");
        visitor.press("Sign in").await;
        assert_eq!(visitor.address(), "/bills");
    }
}

#[tokio::test]
async fn an_api_that_is_gone_is_not_the_fault_of_the_token() {
    let (server, api) = portal(&[]).await;
    let mut visitor = server.visitor();
    for step in 0..3 {
        match step {
            0 => api.is_silent("GET", path::PATIENT),
            1 => api.says("GET", path::PATIENT, 500, &problem(500, "It is broken.")),
            _ => api.says_text("GET", path::PATIENT, 200, "<html>"),
        }
        visitor.open("/sign-in").await;
        visitor.fill(TOKEN, "a-token-of-hers");
        visitor.press("Sign in").await;
        assert_eq!(visitor.status(), 422);
        visitor
            .find(Role::Alert)
            .says("The portal could not sign you in. Try again in a moment.");
        // A page that is new is read out from where it starts, and nobody would hear of it otherwise.
        visitor
            .focus()
            .unwrap()
            .says("The portal could not sign you in.");
        assert_eq!(visitor.find(TOKEN).mistake(), None);
        assert!(!has_a_session(&visitor));
    }
}

#[tokio::test]
async fn what_cannot_be_a_token_is_refused_without_asking() {
    let (server, api) = portal(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    for (case, token) in [
        ("nothing", ""),
        ("only blanks", "   "),
        ("a space", "two words"),
        ("a letter that no request has in its head", "señal"),
    ] {
        visitor.fill(TOKEN, token);
        visitor.press("Sign in").await;
        assert_eq!(visitor.status(), 422, "{case}");
        visitor.sees("That access token was not accepted.");
        assert!(!has_a_session(&visitor), "{case}");
    }
    // A browser takes these out of a field of one line, and not everything that sends a form is a browser.
    for (case, body) in [
        ("a second line", "token=a-token%0D%0Ax-role%3A+admin"),
        ("a sign that nobody sees", "token=a-token%00"),
    ] {
        let request = Request::post("/sign-in")
            .header("sec-fetch-site", "same-origin")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.to_owned())
            .unwrap();
        assert_eq!(visitor.send(request).await.status(), 422, "{case}");
        assert!(!has_a_session(&visitor), "{case}");
    }
    assert!(api.asked().is_empty());
}

#[tokio::test]
async fn the_button_waits_for_a_token_and_the_browser_does_not_remember_it() {
    let (server, _api) = portal(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    let token = visitor.find(TOKEN);
    assert_eq!(token.attribute("type"), Some("password"));
    assert_eq!(token.attribute("autocomplete"), Some("off"));
    assert!(token.description().contains("kept in a protected session"));
    let button = visitor.find(Role::Button.named("Sign in"));
    assert_eq!(
        button
            .attribute("data-needs")
            .map(|id| id.trim_start_matches('#')),
        token.attribute("id")
    );
    assert!(
        !button.is_disabled(),
        "without the program in the browser it has to work as well"
    );
}

#[tokio::test]
async fn nobody_is_offered_a_way_in_that_is_only_for_trying_it_out() {
    for settings in [
        &[][..],
        &[("OPENRUNIC_ENV", "production")],
        &[("OPENRUNIC_DEMO_MODE", "TRUE")],
    ] {
        let (server, _api) = portal(settings).await;
        let mut visitor = server.visitor();
        visitor.open("/sign-in").await;
        assert_eq!(visitor.all(Role::Button).len(), 1);
        visitor.does_not_see("Development");
        visitor.does_not_see("demonstration");
        visitor.does_not_see(DEMO_PATIENT.name);
    }
}

#[tokio::test]
async fn the_patient_of_the_demo_practice_is_one_press_away() {
    for (setting, button, words) in [
        (
            DEVELOPMENT,
            "Open development record",
            "Development only: open the seeded patient record.",
        ),
        (
            DEMONSTRATION,
            "Open the record of Testina Patientsson",
            "This is a demonstration, and the patient is invented.",
        ),
    ] {
        let (server, api) = portal(&[setting]).await;
        let mut visitor = server.visitor();
        visitor.open("/sign-in?next=%2Fbills").await;
        visitor.sees(words);
        // It is a patient who comes in here, and nobody of the staff.
        for person in &DEMO_STAFF {
            visitor.does_not_see(person.name);
        }
        visitor.press(button).await;
        assert_eq!(visitor.address(), "/bills");
        // The API is asked whose token it is, as for any other.
        assert_eq!(api.asked()[0].address, path::PATIENT);
        assert_eq!(api.asked()[0].token.as_deref(), Some(DEMO_PATIENT.token));
    }
}

#[tokio::test]
async fn somebody_who_was_reading_a_moment_ago_learns_why_they_are_here() {
    let (server, _api) = portal(&[]).await;
    let mut visitor = server.visitor();
    const IDLE: &str = "You were signed out after being inactive. Sign in again to continue.";
    const EXPIRED: &str = "Your session ended. Sign in again to continue.";
    visitor.open("/sign-in?reason=idle").await;
    visitor.sees(IDLE);
    visitor.does_not_see(EXPIRED);
    visitor.open("/sign-in?reason=expired&next=%2Fbills").await;
    visitor.sees(EXPIRED);
    visitor.does_not_see(IDLE);
    // An address that says it twice means the first.
    visitor.open("/sign-in?reason=idle&reason=expired").await;
    visitor.sees(IDLE);
    // The staff app has these two. Here they say no more than that it did not work.
    for reason in ["failed", "unreachable"] {
        visitor.open(&format!("/sign-in?reason={reason}")).await;
        visitor.sees("The portal could not sign you in. Try again in a moment.");
    }
    for address in ["/sign-in", "/sign-in?reason=made-up"] {
        visitor.open(address).await;
        visitor.does_not_see("Sign in again");
        visitor.find(TOKEN);
    }
}

#[tokio::test]
async fn a_visit_ends_after_fifteen_minutes_without_a_step() {
    let (server, _api) = portal(&[]).await;
    let mut visitor = server.signed_in("patient-portal");
    visitor.open("/bills").await;
    server.passes(SignedDuration::from_mins(14));
    visitor.open("/bills").await;
    assert_eq!(visitor.address(), "/bills");
    server.passes(SignedDuration::from_mins(16));
    visitor.open("/bills").await;
    assert_eq!(visitor.address(), "/sign-in?next=%2Fbills&reason=expired");
    visitor.does_not_see("Testina");
}

#[tokio::test]
async fn a_token_that_the_api_no_longer_knows_ends_the_visit() {
    let (mut visitor, api) = signed_in().await;
    visitor.open("/").await;
    api.says("GET", path::STATEMENTS, 401, &problem(401, "It is over."));
    visitor.open("/bills").await;
    assert_eq!(visitor.address(), "/sign-in?next=%2Fbills&reason=expired");
    visitor.sees("Your session ended. Sign in again to continue.");
    assert!(!has_a_session(&visitor));
}

#[tokio::test]
async fn the_page_for_signing_in_has_nothing_of_the_portal_around_it() {
    let (server, _api) = portal(&[]).await;
    let mut visitor = server.visitor();
    visitor.open("/sign-in").await;
    visitor.finds_no(Role::Navigation);
    visitor.finds_no(Role::Banner);
    assert_eq!(
        visitor.find(Role::Main).attribute("id"),
        Some("portal-main")
    );
    let panel = visitor.find(Role::Region.named("Sign in to your record"));
    panel.says("Use the secure access token your care team gave you.");
    // Somebody who is in already has nothing to do there.
    let mut patient = server.signed_in("patient-portal");
    patient.open("/sign-in").await;
    assert_eq!(patient.address(), "/");
}
