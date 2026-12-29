//! The flow board.

use openrunic_api_patients::path;
use openrunic_api_platform::path::ME;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use serde_json::{Value, json};

use crate::clinic::{Clinic, EXAMPLA, LINDQVIST, OKAFOR, SITE, clinic, problem, site};
use crate::support::desk;

const BOARD: &str = "/schedule/flow-board";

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

/// The columns by their names, which have the number of patients in them.
fn columns(visitor: &Visitor) -> Vec<String> {
    let regions = visitor.all(Role::Region);
    let names = regions.iter().map(|region| region.name());
    names.filter(|name| name.contains(" patient")).collect()
}

/// The only card on the board.
fn card(clinic: &Clinic) -> Element<'_> {
    clinic.visitor.find(Role::Article)
}

/// Somebody who arrived so many minutes ago.
fn since(status: &str, minutes: i64) -> Value {
    let now: jiff::Timestamp = "2026-08-12T10:20:00Z".parse().unwrap();
    let since = now - jiff::SignedDuration::from_mins(minutes);
    json!({ "status": status, "statusSince": since, "checkedInAt": "2026-08-12T09:08:00.000Z" })
}

#[tokio::test]
async fn everybody_in_the_building_is_in_the_column_of_their_state() {
    let mut clinic = clinic().await;
    for (status, minute) in [
        ("BOOKED", 0),
        ("ARRIVED", 5),
        ("ARRIVED", 10),
        ("CHECKED_IN", 15),
        ("ROOMED", 20),
        ("IN_PROGRESS", 25),
        ("CHECKED_OUT", 30),
        ("FULFILLED", 35),
        ("NOSHOW", 40),
        ("CANCELLED", 45),
        ("ENTERED_IN_ERROR", 50),
    ] {
        clinic.comes(&format!("09:{minute:02}"), 5, json!({ "status": status }));
    }
    clinic.open(BOARD).await;
    let visitor = &clinic.visitor;
    visitor.find(Role::Heading.named("Flow Board"));
    let expected = [
        "Arrived, 2 patients",
        "Checked in, 1 patient",
        "Roomed, 1 patient",
        "In progress, 1 patient",
        "Checked out, 2 patients",
    ];
    assert_eq!(columns(visitor), expected);
    let done = visitor.find(Role::Region.named("Checked out, 2 patients"));
    done.says("Checked out 2");
    // The badge says which of the two it is.
    done.says("Fulfilled");
    assert!(done.attribute("data-done").is_some());
    let arrived = visitor.find(Role::Region.named("Arrived, 2 patients"));
    assert!(arrived.attribute("data-done").is_none());
    assert_eq!(arrived.all(Role::ListItem).len(), 2);
    assert_eq!(visitor.all(Role::Article).len(), 7);
}

#[tokio::test]
async fn a_card_says_who_it_is_and_how_long_they_have_been_there() {
    let mut clinic = clinic().await;
    let mut visit = since("ROOMED", 9);
    visit["room"] = json!("Room 3");
    clinic.comes("09:20", 20, visit);
    clinic.open(BOARD).await;
    let card = card(&clinic);
    assert_eq!(card.all(Role::Heading)[0].name(), "Testina Patientsson");
    for said in [
        "Testina Patientsson 09:20",
        "OR-000001 · Follow-up",
        "Roomed",
        "Room 3",
        "In this status 9 min",
        "In the building 1 h 12 min",
    ] {
        card.says(said);
    }
    // Nobody has waited for long, and the card does not look as if they had.
    assert_eq!(card.attribute("data-tier"), None);
    clinic.visitor.sees("Last read at 10:20");
    // How long somebody has been here is not made up where nobody has written it down.
    clinic.visits.clear();
    clinic.comes(
        "09:20",
        20,
        json!({ "status": "ARRIVED", "patientId": null }),
    );
    clinic.open(BOARD).await;
    let card = self::card(&clinic);
    card.says("Unassigned visit");
    card.says("No room");
    card.says("In this status Not recorded");
    // A clock that is a little ahead does not make a new state one of which nothing is known.
    clinic.visits.clear();
    let ahead = "2026-08-12T10:20:03.000Z";
    let recorded = json!({ "status": "ROOMED", "statusSince": ahead, "checkedInAt": ahead });
    clinic.comes("09:20", 20, recorded);
    clinic.open(BOARD).await;
    self::card(&clinic).says("In this status just now In the building just now");
}

#[tokio::test]
async fn whoever_waits_for_long_is_said_to_in_words() {
    let mut clinic = clinic().await;
    for (status, minutes, tier, words) in [
        ("ARRIVED", 14, None, None),
        ("ARRIVED", 15, Some("caution"), Some("Waiting 15 min")),
        ("CHECKED_IN", 29, Some("caution"), Some("Waiting 29 min")),
        ("CHECKED_IN", 30, Some("delayed"), Some("Delayed 30 min")),
        ("ROOMED", 75, Some("delayed"), Some("Delayed 1 h 15 min")),
        // Nobody waits who is being seen, or who has gone.
        ("IN_PROGRESS", 75, None, None),
        ("CHECKED_OUT", 75, None, None),
        // Somebody whose clock goes ahead has written this down.
        ("ARRIVED", -40, None, None),
    ] {
        clinic.visits.clear();
        clinic.comes("09:20", 20, since(status, minutes));
        clinic.open(BOARD).await;
        let card = card(&clinic);
        assert_eq!(card.attribute("data-tier"), tier, "{status} {minutes}");
        match words {
            Some(words) => card.says(words),
            None => {
                let said = card.text();
                assert!(
                    !said.contains("Waiting") && !said.contains("Delayed"),
                    "{said}"
                );
            }
        }
    }
}

#[tokio::test]
async fn one_press_takes_a_visit_on_and_another_one_back() {
    let desk = desk().await;
    let mut visitor = desk.at(BOARD).await;
    let buttons = visitor.all(Role::Button);
    let mut names = buttons.iter().map(|button| button.name());
    let onwards = names.find(|name| name.ends_with(" to roomed")).unwrap();
    let given = onwards.strip_prefix("Move ").unwrap();
    let given = given.strip_suffix(" to roomed").unwrap().to_owned();
    let rows = async || {
        desk.demo
            .rows::<Appointment>(&Filter::default())
            .await
            .unwrap()
    };
    let before = rows().await;
    let moved = async || {
        let after = rows().await;
        let is_new = |row: &&Appointment| {
            before
                .iter()
                .any(|old| old.id == row.id && old.status != row.status)
        };
        after
            .iter()
            .filter(is_new)
            .map(|row| row.status)
            .collect::<Vec<_>>()
    };

    visitor.press(&onwards).await;
    assert_eq!(visitor.address(), BOARD);
    visitor.sees("moved from checked in to roomed.");
    assert_eq!(moved().await, [AppointmentStatus::Roomed]);
    let next = format!("Move {given} to in progress");
    visitor.find(Role::Button.named(&next));

    visitor.press("Undo").await;
    visitor.sees("Moved back to checked in.");
    assert_eq!(moved().await, []);
    visitor.find(Role::Button.named(&onwards));
    // What has been taken back is not taken back once more.
    visitor.finds_no("Undo");
}

#[tokio::test]
async fn a_visit_goes_from_the_door_to_the_door() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("09:20", 20, since("ARRIVED", 5));
    for (from, to, word, status) in [
        ("ARRIVED", "CHECKED_IN", "Checked in", "checked in"),
        ("CHECKED_IN", "ROOMED", "Roomed", "roomed"),
        ("ROOMED", "IN_PROGRESS", "In progress", "in progress"),
        ("IN_PROGRESS", "CHECKED_OUT", "Checked out", "checked out"),
    ] {
        clinic.visits[0]["status"] = json!(from);
        clinic.open(BOARD).await;
        let button = format!("Move Testina to {status}");
        let shown = clinic.visitor.find(Role::Button.named(&button));
        assert_eq!(shown.text(), word);
        clinic.visits[0]["status"] = json!(to);
        clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
        clinic.visitor.press(&button).await;
        assert_eq!(changed(&clinic).last(), Some(&json!({ "status": to })));
        clinic.visitor.sees(&format!("to {status}."));
        clinic.visitor.find("Undo");
    }
    clinic.open(BOARD).await;
    card(&clinic).says("Visit complete");
    let buttons = card(&clinic).all(Role::Button);
    let buttons: Vec<_> = buttons.iter().map(|button| button.name()).collect();
    assert_eq!(buttons, ["Assign the room for Testina Patientsson"]);
}

#[tokio::test]
async fn a_visit_that_somebody_else_has_moved_stays_where_it_is() {
    let mut clinic = clinic().await;
    clinic.comes("09:20", 20, since("CHECKED_IN", 5));
    clinic.open(BOARD).await;
    clinic.visits[0]["status"] = json!("IN_PROGRESS");
    clinic.tells();
    clinic.visitor.press("Move Testina to roomed").await;
    assert_eq!(clinic.visitor.status(), 422);
    clinic
        .visitor
        .find(Role::Alert)
        .says("Somebody else has changed this visit in the meantime.");
    assert!(changed(&clinic).is_empty());
    // The board is the one of now.
    clinic.visitor.find("Move Testina to checked out");

    // The same when it is the room that has changed, and when the visit does not take place any more.
    clinic.visits[0]["room"] = json!("Room 4");
    clinic.tells();
    clinic.visitor.press("Move Testina to checked out").await;
    clinic.visitor.find(Role::Alert);
    assert!(changed(&clinic).is_empty());
    clinic.open(BOARD).await;
    clinic.visits[0]["status"] = json!("CANCELLED");
    clinic.tells();
    clinic.visitor.press("Move Testina to checked out").await;
    clinic.visitor.find(Role::Alert);
    assert!(changed(&clinic).is_empty());
    clinic.visitor.sees("No patients on the board yet");
}

#[tokio::test]
async fn a_visit_goes_one_step_at_a_time() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("09:20", 20, since("ARRIVED", 5));
    clinic.tells();
    clinic
        .api
        .answers("PATCH", &of(&visit), &clinic.visits[0].clone());
    // No button of ours says this, and it changes nothing.
    let skips = format!("visit={visit}&was=ARRIVED&had=&room=&to=");
    let (status, page) = clinic.sends(BOARD, &format!("{skips}CHECKED_OUT")).await;
    assert_eq!(status, 200);
    assert!(page.contains("Move Testina to checked in"), "{page}");
    assert!(changed(&clinic).is_empty());
    // The same form with the next step in it does.
    let (status, _) = clinic.sends(BOARD, &format!("{skips}CHECKED_IN")).await;
    assert_eq!(status, 303);
    assert_eq!(changed(&clinic), [json!({ "status": "CHECKED_IN" })]);
}

#[tokio::test]
async fn a_room_is_typed_or_picked_and_said() {
    let desk = desk().await;
    let mut visitor = desk.at(BOARD).await;
    let rows = async || {
        desk.demo
            .rows::<Appointment>(&Filter::default())
            .await
            .unwrap()
    };
    // The rooms that are in use are suggested.
    let request = axum::http::Request::get(BOARD).body("").unwrap();
    let source = visitor.send(request).await.into_body();
    let source = String::from_utf8(source).unwrap();
    let (_, list) = source.split_once(r#"<datalist id="rooms">"#).unwrap();
    let (list, _) = list.split_once("</datalist>").unwrap();
    for room in 1..=4 {
        let room = format!(r#"<option value="Room {room}">"#);
        assert_eq!(list.matches(&room).count(), 1, "{list}");
    }
    assert!(source.contains(r#"list="rooms""#));

    let fields = visitor.all(Role::Combobox);
    let mut names = fields
        .iter()
        .filter(|field| field.name().starts_with("Room for "));
    let empty = names.find(|field| field.value().is_empty()).unwrap().name();
    let who = empty.strip_prefix("Room for ").unwrap().to_owned();
    visitor.fill(&empty, "Room 12b");
    visitor.press(&format!("Assign the room for {who}")).await;
    visitor.sees("Room assigned");
    visitor.sees(" is in Room 12b.");
    let after = rows().await;
    let assigned = after
        .iter()
        .filter(|row| row.room.as_deref() == Some("Room 12b"));
    assert_eq!(assigned.count(), 1);
    assert_eq!(visitor.find(&empty).value(), "Room 12b");
    // There was none before, and nobody can be put into none.
    visitor.finds_no("Undo");
}

#[tokio::test]
async fn somebody_goes_back_into_the_room_where_they_were() {
    let mut clinic = clinic().await;
    let mut visit = since("ROOMED", 5);
    visit["room"] = json!("Room 1");
    let visit = clinic.comes("09:20", 20, visit);
    clinic.open(BOARD).await;
    let field = "Room for Testina Patientsson";
    let assign = "Assign the room for Testina Patientsson";
    // The same room, or none, is no change.
    for same in ["Room 1", " Room 1 ", "", "  "] {
        clinic.visitor.fill(field, same);
        clinic.visitor.press(assign).await;
        clinic.visitor.does_not_see("Room assigned");
        assert!(changed(&clinic).is_empty());
    }
    clinic.visitor.fill(field, "Room 2");
    clinic.visits[0]["room"] = json!("Room 2");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic.visitor.press(assign).await;
    assert_eq!(changed(&clinic), [json!({ "room": "Room 2" })]);
    clinic.visitor.sees("Testina is in Room 2.");
    clinic.tells();

    clinic.visits[0]["room"] = json!("Room 1");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic.visitor.press("Undo").await;
    assert_eq!(changed(&clinic).last(), Some(&json!({ "room": "Room 1" })));
    clinic.visitor.sees("Testina is back in Room 1.");
    clinic.visitor.finds_no("Undo");
}

#[tokio::test]
async fn a_visit_without_a_name_is_moved_and_roomed_without_one() {
    let mut clinic = clinic().await;
    let mut visit = since("CHECKED_IN", 5);
    visit["patientId"] = Value::Null;
    visit["room"] = json!("Room 1");
    let visit = clinic.comes("09:20", 20, visit);
    clinic.open(BOARD).await;
    clinic.visits[0]["status"] = json!("ROOMED");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic.visitor.press("Move this visit to roomed").await;
    clinic
        .visitor
        .sees("This visit moved from checked in to roomed.");

    clinic.open(BOARD).await;
    clinic.visitor.fill("Room for Unassigned visit", "Room 2");
    clinic.visits[0]["room"] = json!("Room 2");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic
        .visitor
        .press("Assign the room for Unassigned visit")
        .await;
    clinic.visitor.sees("This visit is in Room 2.");
    clinic.tells();
    clinic.visits[0]["room"] = json!("Room 1");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic.visitor.press("Undo").await;
    clinic.visitor.sees("This visit is back in Room 1.");
}

#[tokio::test]
async fn why_a_step_was_refused_is_said_and_nothing_moves() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("09:20", 20, since("CHECKED_IN", 5));
    clinic.open(BOARD).await;
    let refusal = problem(409, "The visit is at another site.");
    clinic.api.says("PATCH", &of(&visit), 409, &refusal);
    clinic.visitor.press("Move Testina to roomed").await;
    assert_eq!(clinic.visitor.status(), 422);
    let alert = clinic.visitor.find(Role::Alert);
    alert.says("The visit is at another site.");
    assert_eq!(clinic.visitor.focus().unwrap().text(), alert.text());
    assert_eq!(columns(&clinic.visitor)[1], "Checked in, 1 patient");
    clinic.visitor.does_not_see("moved from");

    // A room that is refused stays in its field, and why stands beside it.
    let mut refusal = problem(422, "The request is not valid.");
    refusal["errors"] = json!([{ "path": "room", "message": "There is no such room." }]);
    clinic.api.says("PATCH", &of(&visit), 422, &refusal);
    let field = "Room for Testina Patientsson";
    clinic.visitor.fill(field, "The cellar");
    clinic
        .visitor
        .press("Assign the room for Testina Patientsson")
        .await;
    let room = clinic.visitor.find(field);
    assert_eq!(room.value(), "The cellar");
    assert_eq!(room.mistake().as_deref(), Some("There is no such room."));
    // It is about this one room, so it does not stand above the whole board as well.
    let page = clinic.visitor.text();
    assert_eq!(page.matches("There is no such room.").count(), 1, "{page}");
    clinic.visitor.does_not_see("Room assigned");

    clinic.open(BOARD).await;
    clinic.api.is_silent("PATCH", &of(&visit));
    clinic.visitor.press("Move Testina to roomed").await;
    clinic
        .visitor
        .sees("It is not certain whether this was saved.");
}

#[tokio::test]
async fn the_board_can_be_about_some_of_them() {
    let mut clinic = clinic().await;
    let mut late = since("CHECKED_IN", 40);
    late["room"] = json!("Room 1");
    clinic.comes("09:20", 20, late);
    let mut other = since("ARRIVED", 5);
    other["patientId"] = json!(EXAMPLA);
    other["room"] = json!("Room 2");
    clinic.comes("09:40", 20, other);
    clinic.open(BOARD).await;
    let visitor = &mut clinic.visitor;
    let who = |visitor: &Visitor| -> Vec<String> {
        let cards = visitor.all(Role::Article);
        cards
            .iter()
            .map(|card| card.all(Role::Heading)[0].name())
            .collect()
    };
    assert_eq!(who(visitor), ["Exampla Samplewell", "Testina Patientsson"]);

    visitor.choose("Room", "Room 2");
    visitor.press("Show").await;
    assert_eq!(who(visitor), ["Exampla Samplewell"]);
    // The columns stay, so that everybody finds them where they always are.
    assert_eq!(columns(visitor).len(), 5);
    assert!(
        visitor.address().contains("room=Room+2") || visitor.address().contains("room=Room%202")
    );
    visitor.choose("Room", "All rooms");
    let delayed = "Delayed patients only";
    let hint = visitor.find(delayed).description();
    assert_eq!(hint, "Waiting 15 minutes or more in a pre-visit status.");
    visitor.tick(delayed);
    visitor.press("Show").await;
    assert_eq!(who(visitor), ["Testina Patientsson"]);
    assert!(visitor.find(delayed).is_on());

    // Nobody is in that room any more, and an old address shows everybody.
    visitor.open(&format!("{BOARD}?room=Room+9")).await;
    assert_eq!(who(visitor).len(), 2);
    assert_eq!(
        visitor.find(Role::Combobox.named("Room")).chosen(),
        "All rooms"
    );
    // The filter does not come back by itself with the next one who is put there.
    let again = Role::Option.named("Read the board again");
    visitor.press(again).await;
    assert_eq!(visitor.address(), BOARD);

    visitor.choose("Provider", "Pelle Lindqvist");
    visitor.press("Show").await;
    assert!(clinic.asked().contains(&format!("providerId={LINDQVIST}")));
    assert!(!clinic.asked().contains(OKAFOR));
}

#[tokio::test]
async fn a_step_leaves_the_filters_as_they_are() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("09:20", 20, since("CHECKED_IN", 40));
    let there = format!("{BOARD}?provider={OKAFOR}&delayed=true");
    clinic.open(&there).await;
    clinic.visits[0]["status"] = json!("ROOMED");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic.visitor.press("Move Testina to roomed").await;
    assert_eq!(clinic.visitor.address(), there);
    clinic.tells();
    clinic.visits[0]["status"] = json!("CHECKED_IN");
    clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    clinic.visitor.press("Undo").await;
    assert_eq!(clinic.visitor.address(), there);
}

#[tokio::test]
async fn the_filters_are_commands_as_well() {
    let mut clinic = clinic().await;
    clinic.comes("09:20", 20, since("CHECKED_IN", 40));
    clinic.open(BOARD).await;
    let visitor = &mut clinic.visitor;
    let commands = |visitor: &Visitor| -> Vec<String> {
        let list = visitor.find(Role::Listbox.named("Commands"));
        let options = list.all(Role::Option);
        options.iter().map(|option| option.name()).collect()
    };
    let delayed = "Show delayed patients only";
    let (clear, again) = ("Clear board filters", "Read the board again");
    assert_eq!(commands(visitor), [delayed, clear, again]);
    visitor.press(Role::Option.named(delayed)).await;
    assert_eq!(visitor.address(), format!("{BOARD}?delayed=true"));
    // It says what it does now.
    let everybody = "Show every patient on the board";
    assert_eq!(commands(visitor), [everybody, clear, again]);
    visitor.press(Role::Option.named(everybody)).await;
    assert_eq!(visitor.address(), BOARD);

    let narrowed = format!("{BOARD}?provider={OKAFOR}&room=Room+1&delayed=true");
    visitor.open(&narrowed).await;
    visitor.press(Role::Option.named(again)).await;
    visitor.sees("Last read at 10:20");
    assert!(visitor.find("Delayed patients only").is_on());
    visitor.press(Role::Option.named(clear)).await;
    assert_eq!(visitor.address(), BOARD);
}

#[tokio::test]
async fn the_board_is_read_again_when_somebody_asks_for_it() {
    let mut clinic = clinic().await;
    clinic.comes("09:20", 20, since("ARRIVED", 5));
    clinic.open(BOARD).await;
    clinic.comes("09:40", 20, since("ARRIVED", 1));
    clinic.tells();
    clinic.server.is_at("2026-08-12T10:31:00Z".parse().unwrap());
    clinic
        .visitor
        .press(Role::Option.named("Read the board again"))
        .await;
    clinic.visitor.sees("Last read at 10:31");
    assert_eq!(columns(&clinic.visitor)[0], "Arrived, 2 patients");
}

#[tokio::test]
async fn an_empty_board_says_so_and_leads_to_the_schedule() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.open(BOARD).await;
    clinic.visitor.sees("No patients on the board yet");
    assert!(columns(&clinic.visitor).is_empty());
    let leads = |clinic: &Clinic, there: &str| {
        for link in ["Go to the schedule", "Back to the schedule"] {
            let link = clinic.visitor.find(Role::Link.named(link));
            assert_eq!(link.attribute("href"), Some(there));
        }
    };
    leads(&clinic, "/schedule");
    // Whoever looks at another site than their own goes on there.
    clinic.open(&format!("{BOARD}?facility={SITE}")).await;
    leads(&clinic, &format!("/schedule?facility={SITE}"));
}

#[tokio::test]
async fn a_board_that_did_not_come_is_no_empty_board() {
    let mut clinic = clinic().await;
    clinic.comes("09:20", 20, since("ARRIVED", 5));
    clinic.tells();
    clinic.api.says("GET", path::APPOINTMENTS, 500, &json!({}));
    clinic.visitor.open(BOARD).await;
    let alert = clinic.visitor.find(Role::Alert);
    alert.says("The server could not answer");
    alert.says("the flow board");
    clinic.visitor.does_not_see("No patients on the board yet");
    clinic.visitor.does_not_see("Last read at");
    clinic.tells();
    clinic.visitor.press("Try again").await;
    card(&clinic).says("Testina Patientsson");

    let refused = problem(403, "This role does not hold the permission.");
    clinic.api.says("GET", path::APPOINTMENTS, 403, &refused);
    clinic.visitor.open(BOARD).await;
    clinic.visitor.finds_no("Try again");
    clinic.visitor.does_not_see("Testina");
}

#[tokio::test]
async fn the_board_is_about_the_site_where_somebody_works() {
    let mut clinic = clinic().await;
    clinic.comes("09:20", 20, since("ARRIVED", 5));
    let birch = "00000000-0000-4000-8000-00000000a000";
    let annex = json!({ "id": birch, "name": "Birch Test Annex" });
    clinic.sites.insert(0, site(annex));
    clinic.works_at(Some(SITE));
    clinic.open(BOARD).await;
    let facility = clinic.visitor.find(Role::Combobox.named("Facility"));
    assert_eq!(facility.chosen(), "Cedar Test Clinic");
    assert!(clinic.asked().contains(&format!("facilityId={SITE}")));
    clinic.visitor.choose("Facility", "Birch Test Annex");
    clinic.visitor.press("Show").await;
    assert!(clinic.asked().contains(&format!("facilityId={birch}")));
    assert!(clinic.asks_for_one_site());
    let asked = clinic.api.asked();
    assert!(asked.iter().any(|asked| asked.address == ME));
}

#[tokio::test]
async fn a_board_that_a_filter_empties_does_not_say_that_nobody_is_here() {
    let mut clinic = clinic().await;
    clinic.comes("09:20", 20, since("ARRIVED", 5));
    let here = format!("{BOARD}?facility={SITE}");
    clinic.open(&format!("{here}&delayed=true")).await;
    clinic
        .visitor
        .sees("Nobody on the board matches these filters");
    clinic.visitor.does_not_see("No patients on the board yet");
    let clear = Role::Link.named("Clear board filters");
    clinic.visitor.press(clear).await;
    assert_eq!(clinic.visitor.address(), here);
    card(&clinic).says("Testina Patientsson");

    clinic.visits.clear();
    clinic.open(&format!("{BOARD}?provider={OKAFOR}")).await;
    clinic
        .visitor
        .sees("Nobody on the board matches these filters");
    // The practice has never heard of this one, so everybody is shown, and nobody is here.
    clinic.open(&format!("{BOARD}?provider={EXAMPLA}")).await;
    clinic.visitor.sees("No patients on the board yet");
}

#[tokio::test]
async fn a_room_that_was_typed_goes_along_with_the_next_step() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("09:20", 20, since("CHECKED_IN", 5));
    let field = "Room for Testina Patientsson";
    let becomes = |clinic: &mut Clinic, status: &str, room: &str| {
        clinic.tells();
        clinic.visits[0]["status"] = json!(status);
        clinic.visits[0]["room"] = json!(room);
        clinic.api.answers("PATCH", &of(&visit), &clinic.visits[0]);
    };
    clinic.open(BOARD).await;
    clinic.visitor.fill(field, " Room 3 ");
    becomes(&mut clinic, "ROOMED", "Room 3");
    clinic.visitor.press("Move Testina to roomed").await;
    let sent = |clinic: &Clinic| changed(clinic).pop().unwrap();
    assert_eq!(
        sent(&clinic),
        json!({ "status": "ROOMED", "room": "Room 3" })
    );
    clinic
        .visitor
        .sees("Testina Patientsson moved from checked in to roomed. Testina is in Room 3.");
    // There was no room before, so only the step is taken back.
    becomes(&mut clinic, "CHECKED_IN", "Room 3");
    clinic.visitor.press("Undo").await;
    assert_eq!(sent(&clinic), json!({ "status": "CHECKED_IN" }));
    clinic.visitor.sees("Moved back to checked in.");
    clinic.visitor.does_not_see("Testina is back in");

    clinic.open(BOARD).await;
    clinic.visitor.fill(field, "Room 4");
    becomes(&mut clinic, "ROOMED", "Room 4");
    clinic.visitor.press("Move Testina to roomed").await;
    becomes(&mut clinic, "CHECKED_IN", "Room 3");
    clinic.visitor.press("Undo").await;
    assert_eq!(
        sent(&clinic),
        json!({ "status": "CHECKED_IN", "room": "Room 3" })
    );
    clinic
        .visitor
        .sees("Moved back to checked in. Testina is back in Room 3.");
    clinic.visitor.finds_no("Undo");
}

#[tokio::test]
async fn a_button_that_was_pressed_twice_has_done_it_once() {
    let mut clinic = clinic().await;
    let mut visit = since("ROOMED", 5);
    visit["room"] = json!("Room 2");
    let visit = clinic.comes("09:20", 20, visit);
    clinic.tells();
    // The first press has done all of this, and its answer got lost.
    for (sent, says) in [
        (
            "was=CHECKED_IN&had=Room+2&room=Room+2&to=ROOMED",
            "Testina Patientsson moved from checked in to roomed.",
        ),
        (
            "was=CHECKED_IN&had=&room=Room+2&to=ROOMED",
            "moved from checked in to roomed. Testina is in Room 2.",
        ),
        ("was=ROOMED&had=Room+1&room=Room+2", "Testina is in Room 2."),
        (
            "was=IN_PROGRESS&had=Room+2&to=ROOMED",
            "Moved back to roomed.",
        ),
    ] {
        let sent = format!("visit={visit}&{sent}");
        let (status, _) = clinic.sends(BOARD, &sent).await;
        assert_eq!(status, 303, "{sent}");
        clinic.visitor.open(BOARD).await;
        clinic.visitor.sees(says);
    }
    // And this is not what somebody asked for, although it is part of it.
    for sent in [
        "was=CHECKED_IN&had=&room=Room+3&to=ROOMED",
        "was=ARRIVED&had=&room=Room+2&to=CHECKED_IN",
    ] {
        let sent = format!("visit={visit}&{sent}");
        let (status, _) = clinic.sends(BOARD, &sent).await;
        assert_eq!(status, 422, "{sent}");
    }
    assert!(changed(&clinic).is_empty());
}

#[tokio::test]
async fn a_room_that_was_typed_is_still_there_when_it_is_refused() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("09:20", 20, since("CHECKED_IN", 5));
    let field = "Room for Testina Patientsson";
    clinic.open(BOARD).await;
    clinic.api.is_silent("PATCH", &of(&visit));
    clinic.visitor.fill(field, "Room 12b");
    clinic
        .visitor
        .press("Assign the room for Testina Patientsson")
        .await;
    clinic
        .visitor
        .sees("It is not certain whether this was saved.");
    assert_eq!(clinic.visitor.find(field).value(), "Room 12b");

    clinic.open(BOARD).await;
    clinic.visitor.fill(field, "Room 12b");
    clinic.visits[0]["status"] = json!("ROOMED");
    clinic.visits[0]["room"] = json!("Room 4");
    clinic.tells();
    clinic.visitor.press("Move Testina to roomed").await;
    assert_eq!(clinic.visitor.status(), 422);
    assert_eq!(clinic.visitor.find(field).value(), "Room 12b");

    // Whoever has typed nothing sees where they are now, and does not send them back with the next press.
    clinic.open(BOARD).await;
    clinic.visits[0]["room"] = json!("Room 5");
    clinic.tells();
    clinic.visitor.press("Move Testina to in progress").await;
    assert_eq!(clinic.visitor.status(), 422);
    assert_eq!(clinic.visitor.find(field).value(), "Room 5");
}
