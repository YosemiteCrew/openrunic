//! Checking somebody in.

use jiff::SignedDuration;
use openrunic_api_patients::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use serde_json::{Value, json};

use crate::clinic::{Clinic, OKAFOR, SITE, clinic, problem};
use crate::support::desk;

const QUESTION: &str = "Check in this patient";

/// The address of the visit in the API.
fn of(visit: &str) -> String {
    path::appointment(visit)
}

/// What was sent to the API to be changed.
fn changed(clinic: &Clinic) -> Vec<Value> {
    let asked = clinic.api.asked();
    let sent = asked.iter().filter(|asked| asked.method == "PATCH");
    sent.map(|asked| asked.json()).collect()
}

/// Asks whether to check in the first one who is still expected, and gives what the visit and the button are called.
async fn asks(visitor: &mut Visitor) -> [String; 2] {
    let named = |visitor: &Visitor, is_it: fn(&str) -> bool| {
        let buttons = visitor.all(Role::Button);
        let mut names = buttons.iter().map(|button| button.name());
        names.find(|name| is_it(name)).unwrap()
    };
    let visit = named(visitor, |name| name.ends_with(", Booked"));
    visitor.press(&visit).await;
    let check_in = named(visitor, |name| name.starts_with("Check in "));
    visitor.press(Role::Button.named(&check_in)).await;
    [visit, check_in]
}

#[tokio::test]
async fn somebody_is_checked_in_after_a_question() {
    let desk = desk().await;
    let mut visitor = desk.at("/schedule").await;
    let [visit, check_in] = asks(&mut visitor).await;

    // Nothing has happened yet.
    let question = visitor.find(Role::AlertDialog.named(QUESTION));
    question.says("This moves them onto the Flow Board.");
    let id = visitor
        .address()
        .rsplit_once("visit=")
        .unwrap()
        .1
        .to_owned();
    let id: uuid::Uuid = id.parse().unwrap();
    let row = async || {
        let rows = desk
            .demo
            .rows::<Appointment>(&Filter::default())
            .await
            .unwrap();
        rows.into_iter().find(|row| row.id == id).unwrap()
    };
    assert_eq!(row().await.status, AppointmentStatus::Booked);

    visitor.press(Role::Button.named(&check_in)).await;
    let row = row().await;
    assert_eq!(row.status, AppointmentStatus::CheckedIn);
    assert!(row.checked_in_at.is_some());
    visitor.finds_no(Role::AlertDialog.named(QUESTION));
    visitor.sees("is on the Flow Board.");
    let board = visitor.find(Role::Link.named("Open the Flow Board"));
    assert_eq!(board.attribute("href"), Some("/schedule/flow-board"));
    assert!(visitor.find("Already checked in").is_disabled());
    visitor.find(Role::Button.named(&visit.replace(", Booked", ", Checked in")));
    // The other person at the desk sees the same.
    let other = desk.at(&format!("/schedule?visit={id}")).await;
    assert!(other.find("Already checked in").is_disabled());
}

#[tokio::test]
async fn the_question_says_who_and_when() {
    let mut clinic = clinic().await;
    let kind = json!({ "type": { "code": "PHYSICAL", "display": "Annual physical" } });
    let visit = clinic.comes("10:40", 20, kind);
    let address = format!("/schedule/check-in?visit={visit}&day=2026-08-12");
    clinic.open(&address).await;
    let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
    question.says(
        "Check in Testina Patientsson for the 10:40 annual physical. This moves them onto the Flow Board.",
    );
    let back = format!("/schedule?day=2026-08-12&visit={visit}");
    for close in ["Cancel", "Close"] {
        let way_back = clinic.visitor.find(close);
        assert_eq!(way_back.attribute("href"), Some(&*back), "{close}");
    }
    clinic.visitor.press("Cancel").await;
    clinic.visitor.finds_no(Role::AlertDialog.named(QUESTION));
    clinic.visitor.find(Role::Button.named("Check in Testina"));
    assert!(changed(&clinic).is_empty());
}

#[tokio::test]
async fn a_visit_without_a_name_is_checked_in_without_one() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({ "patientId": null }));
    clinic.open(&format!("/schedule?visit={visit}")).await;
    clinic.visitor.press(Role::Button.named("Check in")).await;
    let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
    question.says("Check in this visit. This moves it onto the Flow Board.");
    let mut arrived = clinic.visits[0].clone();
    arrived["status"] = json!("CHECKED_IN");
    clinic.api.answers("PATCH", &of(&visit), &arrived);
    clinic.visitor.press("Check in visit").await;
    clinic.visitor.sees("The visit is on the Flow Board.");
    assert_eq!(changed(&clinic), [json!({ "status": "CHECKED_IN" })]);
}

#[tokio::test]
async fn a_visit_that_somebody_else_has_moved_is_not_checked_in() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    for (status, word) in [
        ("ROOMED", "Roomed"),
        ("CANCELLED", "Cancelled"),
        ("NOSHOW", "No show"),
    ] {
        clinic.visits[0]["status"] = json!("BOOKED");
        clinic
            .open(&format!("/schedule/check-in?visit={visit}"))
            .await;
        // Somebody else is quicker.
        clinic.visits[0]["status"] = json!(status);
        clinic.tells();
        clinic
            .visitor
            .press(Role::Button.named("Check in Testina"))
            .await;
        assert_eq!(clinic.visitor.status(), 422, "{status}");
        clinic
            .visitor
            .sees("Somebody else has changed this visit in the meantime.");
        clinic.visitor.does_not_see("is on the Flow Board.");
        assert!(changed(&clinic).is_empty());
        clinic
            .visitor
            .finds_no(Role::Button.named("Check in Testina"));
        clinic.visitor.press("Cancel").await;
        clinic.rail().says(word);
        // An address that was kept asks nothing that nobody can do any more.
        clinic
            .open(&format!("/schedule/check-in?visit={visit}"))
            .await;
        clinic
            .visitor
            .finds_no(Role::Button.named("Check in Testina"));
    }
}

#[tokio::test]
async fn nobody_is_checked_in_for_a_visit_that_is_half_a_day_away() {
    let mut clinic = clinic().await;
    for (day, now) in [
        ("2026-08-12", "2026-08-12T22:40:00Z"),
        ("2026-08-13", "2026-08-12T22:40:00Z"),
        ("2026-08-14", "2026-08-12T10:40:00Z"),
    ] {
        clinic.is_at(now);
        clinic.visits.clear();
        let visit = clinic.comes(&format!("{day}T10:40:00Z"), 20, json!({}));
        let shown = format!("day={day}&visit={visit}");
        clinic.open(&format!("/schedule?{shown}")).await;
        clinic.rail().says("Selected visit 10:40");
        for role in [Role::Button, Role::Option] {
            clinic.visitor.finds_no(role.named("Check in Testina"));
        }
        let address = format!("/schedule/check-in?{shown}");
        clinic.open(&address).await;
        clinic.visitor.finds_no(Role::AlertDialog.named(QUESTION));

        // The question can have been open since the day of the visit, or somebody was checked in on that day.
        for state in ["BOOKED", "CHECKED_IN"] {
            clinic.visits[0]["status"] = json!(state);
            clinic.tells();
            let (status, page) = clinic.sends(&address, "").await;
            assert_eq!(status, 422, "{day} {state}");
            assert!(
                page.contains("This visit is twelve hours away or more"),
                "{page}"
            );
            assert!(!page.contains("is on the Flow Board."), "{page}");
        }
        assert!(changed(&clinic).is_empty(), "{day}");
    }
}

/// Midnight of universal time is in the afternoon in the west of America, and patients come then as well.
#[tokio::test]
async fn whoever_comes_around_midnight_is_checked_in_and_is_not_said_to_be_on_the_board() {
    let mut clinic = clinic().await;
    for (visit, now) in [
        ("2026-08-12T23:40:00Z", "2026-08-13T00:10:00Z"),
        ("2026-08-13T00:10:00Z", "2026-08-12T23:40:00Z"),
        ("2026-08-12T10:40:01Z", "2026-08-12T22:40:00Z"),
        ("2026-08-13T10:39:59Z", "2026-08-12T22:40:00Z"),
    ] {
        clinic.is_at(now);
        clinic.visits.clear();
        let id = clinic.comes(visit, 20, json!({}));
        let is_today = visit[..10] == now[..10];
        let day = &visit[..10];
        clinic
            .open(&format!("/schedule?day={day}&visit={id}"))
            .await;
        let check_in = Role::Button.named("Check in Testina");
        clinic.visitor.press(check_in).await;
        let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
        let elsewhere =
            "The Flow Board only shows the visits of today, and this one is on another day.";
        let here = "This moves them onto the Flow Board.";
        question.says(if is_today { here } else { elsewhere });

        let mut arrived = clinic.visits[0].clone();
        arrived["status"] = json!("CHECKED_IN");
        clinic.api.answers("PATCH", &of(&id), &arrived);
        clinic.visitor.press(check_in).await;
        clinic.visitor.sees("Checked in");
        if is_today {
            clinic.visitor.sees("is on the Flow Board.");
        } else {
            clinic.visitor.sees(elsewhere);
            clinic.visitor.does_not_see("is on the Flow Board.");
            clinic
                .visitor
                .finds_no(Role::Link.named("Open the Flow Board"));
        }
    }
}

#[tokio::test]
async fn a_question_that_stands_open_for_too_long_says_why_nobody_is_checked_in() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("2026-08-12T10:40:00Z", 20, json!({}));
    let check_in = Role::Button.named("Check in Testina");
    for page in ["/schedule", "/schedule/find"] {
        clinic.is_at("2026-08-12T22:35:00Z");
        clinic
            .open(&format!("{page}?day=2026-08-12&visit={visit}"))
            .await;
        clinic.visitor.press(check_in).await;
        clinic.visitor.find(Role::AlertDialog.named(QUESTION));
        clinic.server.passes(SignedDuration::from_mins(10));
        clinic.visitor.press(check_in).await;
        assert_eq!(clinic.visitor.status(), 422, "{page}");
        let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
        question.says("This visit is twelve hours away or more");
        clinic.visitor.press("Cancel").await;
        // The day of the visit is still there behind it, and it has nobody to check in any more.
        clinic.rail().says("Selected visit 10:40");
        clinic.visitor.finds_no(check_in);
    }
    assert!(changed(&clinic).is_empty());
}

#[tokio::test]
async fn why_it_was_refused_stands_in_the_question() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    let address = format!("/schedule/check-in?visit={visit}");
    clinic.open(&address).await;
    let refusal = problem(409, "The visit is at another site.");
    clinic.api.says("PATCH", &of(&visit), 409, &refusal);
    clinic
        .visitor
        .press(Role::Button.named("Check in Testina"))
        .await;
    assert_eq!(clinic.visitor.status(), 422);
    let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
    question.says("The visit is at another site.");
    clinic.visitor.does_not_see("Checked in");

    clinic.open(&address).await;
    clinic.api.is_silent("PATCH", &of(&visit));
    clinic
        .visitor
        .press(Role::Button.named("Check in Testina"))
        .await;
    let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
    question.says("It is not certain whether this was saved");
}

#[tokio::test]
async fn a_visit_that_is_not_there_is_not_found() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    for address in [
        "/schedule/check-in",
        "/schedule/check-in?visit=00000000-0000-4000-8000-000000000777",
    ] {
        clinic.open(address).await;
        assert_eq!(clinic.visitor.status(), 404, "{address}");
        clinic.visitor.does_not_see("Testina");
    }
}

#[tokio::test]
async fn without_the_day_nobody_is_asked_anything() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    clinic.tells();
    clinic.api.is_silent("GET", path::APPOINTMENTS);
    clinic
        .visitor
        .open(&format!("/schedule/check-in?visit={visit}"))
        .await;
    clinic.visitor.finds_no(Role::AlertDialog.named(QUESTION));
    clinic.visitor.find(Role::Alert);
}

#[tokio::test]
async fn whoever_is_checked_in_twice_is_checked_in_once() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    let address = format!("/schedule/check-in?facility={SITE}&visit={visit}");
    clinic.open(&address).await;
    // The first press has done it and its answer got lost, or somebody else was quicker.
    clinic.visits[0]["status"] = json!("CHECKED_IN");
    clinic.tells();
    let check_in = Role::Button.named("Check in Testina");
    clinic.visitor.press(check_in).await;
    clinic
        .visitor
        .sees("Testina Patientsson is on the Flow Board.");
    assert!(changed(&clinic).is_empty());
    // The board that opens is the one of the site where they are.
    let board = clinic.visitor.find(Role::Link.named("Open the Flow Board"));
    let there = format!("/schedule/flow-board?facility={SITE}");
    assert_eq!(board.attribute("href"), Some(&*there));
    // An address that was kept asks nothing that nobody can do any more.
    clinic.open(&address).await;
    clinic.visitor.finds_no(check_in);
}

#[tokio::test]
async fn the_search_is_still_there_behind_the_question_and_after_it() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    clinic.open(&format!("/schedule/find?visit={visit}")).await;
    let ask = "Ask for a slot";
    clinic.visitor.fill(ask, "with Okafor, 45 minutes");
    clinic.visitor.press_enter(ask).await;
    // Somebody goes on typing, and then a patient stands at the desk.
    let typed = "with Okafor, 45 minutes, for a caller";
    let check_in = Role::Button.named("Check in Testina");
    for back in ["Cancel", "Close"] {
        clinic.visitor.fill(ask, typed);
        clinic.visitor.press(check_in).await;
        let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
        question.says("This moves them onto the Flow Board.");
        clinic.visitor.press(back).await;
        let visitor = &clinic.visitor;
        visitor.finds_no(Role::AlertDialog.named(QUESTION));
        assert_eq!(visitor.find(ask).value(), typed, "{back}");
        assert_eq!(visitor.find("Length").chosen(), "45 minutes", "{back}");
        visitor.find(Role::Button.named("Book 11:00 with Ada Okafor"));
    }
    assert!(changed(&clinic).is_empty());

    let refusal = problem(409, "The visit is at another site.");
    clinic.api.says("PATCH", &of(&visit), 409, &refusal);
    let command = Role::Option.named("Check in Testina");
    clinic.visitor.press(command).await;
    clinic.visitor.press(check_in).await;
    assert_eq!(clinic.visitor.status(), 422);
    let question = clinic.visitor.find(Role::AlertDialog.named(QUESTION));
    question.says("The visit is at another site.");

    let mut arrived = clinic.visits[0].clone();
    arrived["status"] = json!("CHECKED_IN");
    clinic.api.answers("PATCH", &of(&visit), &arrived);
    clinic.visitor.press(check_in).await;
    clinic.visitor.sees("is on the Flow Board.");
    // The sentence stands in no address, and what it was read into does.
    let there = format!("/schedule/find?facility={SITE}&visit={visit}&with={OKAFOR}&length=45");
    assert_eq!(clinic.visitor.address(), there);
    clinic.visitor.sees("Next open 45-minute slots");
}

#[tokio::test]
async fn a_search_that_is_hidden_is_not_lost_with_a_check_in() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    let limits = format!("with={OKAFOR}&length=45&notBefore=14%3A00&notAfter=16%3A00");
    let day = format!("/schedule?visit={visit}&{limits}");
    clinic.open(&day).await;
    let check_in = Role::Button.named("Check in Testina");
    clinic.visitor.press(check_in).await;
    let question = clinic.visitor.address().to_owned();
    clinic.visitor.press("Cancel").await;
    assert_eq!(clinic.visitor.address(), day);

    clinic.visitor.press(check_in).await;
    let refusal = problem(409, "The visit is at another site.");
    clinic.api.says("PATCH", &of(&visit), 409, &refusal);
    clinic.visitor.press(check_in).await;
    assert_eq!(clinic.visitor.status(), 422);
    let mut arrived = clinic.visits[0].clone();
    arrived["status"] = json!("CHECKED_IN");
    clinic.api.answers("PATCH", &of(&visit), &arrived);
    clinic.visitor.press(check_in).await;
    clinic.visitor.sees("is on the Flow Board.");
    assert_eq!(clinic.visitor.address(), day);

    // The address of the question was kept, and asks for nothing any more.
    clinic.visits[0] = arrived;
    clinic.open(&question).await;
    clinic.visitor.finds_no(Role::AlertDialog);
    let find = Role::Option.named("Find available slots");
    clinic.visitor.press(find).await;
    let there = format!("/schedule/find?visit={visit}&{limits}");
    assert_eq!(clinic.visitor.address(), there);
}
