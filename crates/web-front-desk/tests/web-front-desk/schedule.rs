//! The page of a day.

use openrunic_api_core::Principal;
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_platform::path::{FACILITIES, ME, USERS};
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::registration::Patient;
use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use serde_json::json;

use crate::clinic::{
    EXAMPLA, LINDQVIST, OKAFOR, SITE, TESTINA, clinic, clinician, problem, rows_of, site,
};
use crate::support::{desk, patient};

/// The names of everything of one kind.
fn names(visitor: &Visitor, role: Role) -> Vec<String> {
    visitor.all(role).iter().map(|one| one.name()).collect()
}

/// The commands of the page.
fn commands(visitor: &Visitor) -> Vec<String> {
    let list = visitor.find(Role::Listbox.named("Commands"));
    let commands = list.all(Role::Option);
    commands.iter().map(|command| command.name()).collect()
}

#[tokio::test]
async fn a_day_has_a_column_for_everybody_who_sees_patients() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.open("/schedule").await;

    let visitor = &clinic.visitor;
    visitor.find(Role::Heading.named("Schedule"));
    visitor.sees(
        "12 Aug 2026 at Cedar Test Clinic. The clinic day, per provider, with status inline.",
    );
    let grid = clinic.grid();
    // Only what the keyboard gets to can be scrolled with it.
    assert_eq!(grid.attribute("tabindex"), Some("0"));
    let columns: Vec<_> = grid
        .all(Role::Heading)
        .iter()
        .map(|column| column.name())
        .collect();
    assert_eq!(columns, ["Pelle Lindqvist", "Ada Okafor"]);
    grid.says("Pelle Lindqvist DO");
    grid.says("Ada Okafor MD");
}

#[tokio::test]
async fn whoever_has_left_keeps_the_column_of_their_visits() {
    let mut clinic = clinic().await;
    let gone = "00000000-0000-4000-8000-00000000b003";
    let gone = clinician(
        gone,
        "Bjorn",
        "Testberg",
        json!({ "status": "DEACTIVATED" }),
    );
    clinic.clinicians.push(gone.clone());
    clinic.comes("10:40", 20, json!({}));
    clinic.open("/schedule").await;
    clinic.visitor.does_not_see("Bjorn Testberg");

    // The practice has never heard of the other one.
    let stranger = "00000000-0000-4000-8000-00000000b009";
    clinic.comes("11:00", 20, json!({ "providerId": gone["id"] }));
    clinic.comes(
        "11:20",
        20,
        json!({ "providerId": stranger, "patientId": EXAMPLA }),
    );
    clinic.open("/schedule").await;
    let visitor = &clinic.visitor;
    visitor.find("11:00 to 11:20, Testina Patientsson, Follow-up, Bjorn Testberg, Booked");
    visitor.find("11:20 to 11:40, Exampla Samplewell, Follow-up, Unassigned, Booked");
    // But nobody can be booked with them, and nobody looks for them.
    let providers = visitor.find(Role::Combobox.named("Provider"));
    let offered = ["All providers", "Pelle Lindqvist", "Ada Okafor"];
    let options = providers.all(Role::Option);
    let options: Vec<_> = options.iter().map(|option| option.name()).collect();
    assert_eq!(options, offered);
}

#[tokio::test]
async fn every_visit_says_its_state_in_words_and_is_a_button() {
    let states = [
        ("PROPOSED", "Proposed", "neutral", false),
        ("PENDING", "Pending", "neutral", false),
        ("BOOKED", "Booked", "neutral", false),
        ("ARRIVED", "Arrived", "neutral", false),
        ("CHECKED_IN", "Checked in", "neutral", false),
        ("ROOMED", "Roomed", "neutral", false),
        ("IN_PROGRESS", "In progress", "neutral", false),
        ("CHECKED_OUT", "Checked out", "success", true),
        ("FULFILLED", "Fulfilled", "success", true),
        ("NOSHOW", "No show", "danger", true),
        ("ENTERED_IN_ERROR", "Entered in error", "danger", true),
    ];
    let mut clinic = clinic().await;
    for (hour, (status, ..)) in (8..).zip(states) {
        clinic.comes(&format!("{hour:02}:00"), 30, json!({ "status": status }));
    }
    let source = clinic.source("/schedule").await;
    clinic.open("/schedule").await;
    for (hour, (_, word, tone, is_over)) in (8..).zip(states) {
        let name = format!(
            "{hour:02}:00 to {hour:02}:30, Testina Patientsson, Follow-up, Ada Okafor, {word}"
        );
        let visit = clinic.visitor.find(Role::Button.named(&name));
        visit.says(word);
        // Whatever is over is quieter than what is still to come.
        assert_eq!(visit.attribute("data-done").is_some(), is_over, "{word}");
        assert_eq!(visit.attribute("aria-pressed"), Some("false"));
        let (_, block) = source
            .split_once(&format!("aria-label=\"{name}\""))
            .unwrap();
        let (block, _) = block.split_once("</button>").unwrap();
        assert!(block.contains(&format!("or-badge--{tone}")), "{word}");
    }
}

#[tokio::test]
async fn a_cancelled_visit_is_only_counted() {
    let mut clinic = clinic().await;
    let states = [
        "PROPOSED",
        "PENDING",
        "BOOKED",
        "ARRIVED",
        "CHECKED_IN",
        "ROOMED",
        "IN_PROGRESS",
        "CHECKED_OUT",
        "FULFILLED",
        "NOSHOW",
        "CANCELLED",
    ];
    for (hour, status) in (6..).zip(states) {
        clinic.comes(&format!("{hour:02}:00"), 30, json!({ "status": status }));
    }
    clinic.open("/schedule").await;
    assert_eq!(clinic.grid().all(Role::Button).len(), states.len() - 1);
    clinic
        .rail()
        .says("Booked 3 In the building 4 Checked out 2 No show 1 Cancelled 1");
}

#[tokio::test]
async fn the_chosen_visit_stands_beside_the_day_with_what_can_be_done() {
    let mut clinic = clinic().await;
    let reason = json!({ "reasonText": "Synthetic cough", "room": "Room 2" });
    let visit = clinic.comes("10:40", 20, reason);
    clinic.open("/schedule").await;
    clinic.rail().says("No visit selected");
    clinic.rail().says("Select a visit in the grid");
    clinic.visitor.finds_no("Open chart");

    let name = "10:40 to 11:00, Testina Patientsson, Follow-up, Ada Okafor, Booked";
    clinic.visitor.press(name).await;
    let visitor = &clinic.visitor;
    assert_eq!(visitor.address(), format!("/schedule?visit={visit}"));
    assert_eq!(visitor.find(name).attribute("aria-pressed"), Some("true"));
    for said in [
        "Selected visit 10:40",
        "Testina Patientsson",
        "OR-000001 · 46 y",
        "Follow-up",
        "Synthetic cough",
        "Booked",
        "Room 2",
    ] {
        clinic.rail().says(said);
    }
    let leads = |name| visitor.find(Role::Link.named(name));
    let chart = format!("/patients/{TESTINA}");
    assert_eq!(leads("Open chart").attribute("href"), Some(&*chart));
    let insurance = format!("{chart}/insurance");
    let link = leads("Insurance and eligibility");
    assert_eq!(link.attribute("href"), Some(&*insurance));

    clinic
        .visitor
        .press(Role::Button.named("Check in Testina"))
        .await;
    let question = format!("/schedule/check-in?visit={visit}");
    assert_eq!(clinic.visitor.address(), question);
}

/// Their visits stay on the days on which they were.
#[tokio::test]
async fn beside_a_visit_somebody_who_has_died_has_the_age_that_they_reached() {
    let mut clinic = clinic().await;
    clinic.patients[0] = patient(
        "OR-000001",
        "Testina",
        "Patientsson",
        json!({ "birthDate": "1940-03-01", "deceasedAt": "2023-05-10T00:00:00.000Z" }),
    );
    // Somebody has booked for them by mistake, and once they came themselves.
    for (day, age) in [("2026-08-12", "83 y"), ("2019-02-28", "78 y")] {
        clinic.visits.clear();
        let visit = clinic.comes(&format!("{day}T10:40:00Z"), 20, json!({}));
        clinic
            .open(&format!("/schedule?day={day}&visit={visit}"))
            .await;
        clinic.rail().says(&format!("OR-000001 · {age}"));
    }
}

#[tokio::test]
async fn check_in_is_offered_to_whoever_is_still_expected() {
    let mut clinic = clinic().await;
    for (state, word, tone, offer) in [
        ("PROPOSED", "Proposed", "neutral", Some("Check in Testina")),
        ("PENDING", "Pending", "neutral", Some("Check in Testina")),
        ("ARRIVED", "Arrived", "neutral", Some("Check in Testina")),
        (
            "CHECKED_IN",
            "Checked in",
            "success",
            Some("Already checked in"),
        ),
        ("ROOMED", "Roomed", "success", Some("Already checked in")),
        (
            "IN_PROGRESS",
            "In progress",
            "success",
            Some("Already checked in"),
        ),
        (
            "CHECKED_OUT",
            "Checked out",
            "success",
            Some("Already checked in"),
        ),
        (
            "FULFILLED",
            "Fulfilled",
            "success",
            Some("Already checked in"),
        ),
        ("NOSHOW", "No show", "danger", None),
        ("CANCELLED", "Cancelled", "neutral", None),
        ("ENTERED_IN_ERROR", "Entered in error", "danger", None),
    ] {
        clinic.visits.clear();
        let visit = clinic.comes("10:40", 20, json!({ "status": state }));
        let address = format!("/schedule?visit={visit}");
        clinic.open(&address).await;
        clinic.rail().says(word);
        let visitor = &clinic.visitor;
        for button in ["Check in Testina", "Already checked in"] {
            if offer == Some(button) {
                let is_disabled = visitor.find(Role::Button.named(button)).is_disabled();
                assert_eq!(is_disabled, button == "Already checked in", "{state}");
            } else {
                visitor.finds_no(Role::Button.named(button));
            }
        }
        let can_be = offer == Some("Check in Testina");
        let commands = commands(visitor);
        assert_eq!(
            commands.contains(&"Check in Testina".to_owned()),
            can_be,
            "{state}"
        );
        let source = clinic.source(&address).await;
        let (_, rail) = source.split_once("or-day-rail__chips").unwrap();
        assert!(
            rail.split_once("or-badge--").unwrap().1.starts_with(tone),
            "{state}"
        );
    }
}

#[tokio::test]
async fn a_time_that_is_held_for_nobody_has_no_name() {
    let mut clinic = clinic().await;
    let nobody = clinic.comes("10:40", 20, json!({ "patientId": null }));
    let unknown = "00000000-0000-4000-8000-000000000099";
    let unknown = clinic.comes("11:00", 20, json!({ "patientId": unknown }));
    clinic.open(&format!("/schedule?visit={nobody}")).await;
    let visitor = &clinic.visitor;
    visitor.find("10:40 to 11:00, Unassigned slot, Follow-up, Ada Okafor, Booked");
    // This one is held for somebody, and only their name did not come.
    visitor.find("11:00 to 11:20, Name not available, Follow-up, Ada Okafor, Booked");
    clinic.rail().says("Unassigned slot");
    visitor.find(Role::Button.named("Check in"));
    visitor.finds_no("Open chart");
    assert!(commands(visitor).contains(&"Check in the selected visit".to_owned()));

    clinic.open(&format!("/schedule?visit={unknown}")).await;
    clinic.rail().says("Name not available");
    clinic.visitor.find(Role::Link.named("Open chart"));
}

#[tokio::test]
async fn visits_at_the_same_time_stand_beside_each_other_and_say_so() {
    let mut clinic = clinic().await;
    clinic.comes("09:00", 40, json!({}));
    clinic.comes("09:20", 40, json!({}));
    // The first one is over by now, and its place is free.
    clinic.comes("09:40", 20, json!({}));
    clinic.comes("10:00", 20, json!({}));
    clinic.comes("09:00", 20, json!({ "providerId": LINDQVIST }));
    // A cancelled one takes no place from anybody.
    clinic.comes("10:00", 20, json!({ "status": "CANCELLED" }));
    // These two share ten minutes and no time.
    clinic.comes("11:00", 5, json!({}));
    clinic.comes("11:05", 5, json!({}));
    // These two share five minutes and no row.
    clinic.comes("13:00", 25, json!({}));
    clinic.comes("13:20", 20, json!({}));
    // Nobody can see something that has no height.
    clinic.comes("12:00", 0, json!({}));
    clinic.open("/schedule").await;
    let place = |name: &str| {
        let visit = clinic.visitor.find(Role::Button.named(name));
        let class = visit.attribute("class").unwrap().to_owned();
        let place = class.strip_prefix("or-sched__block ").unwrap().to_owned();
        place.strip_suffix(" or-sched-hue-1").unwrap().to_owned()
    };
    let with = "Testina Patientsson, Follow-up, Ada Okafor, Booked";
    for (time, says, expected) in [
        (
            "09:00 to 09:40",
            ", Double-booked",
            "or-sched-from-7 or-sched-for-4 or-sched-lane-0 or-sched-lanes-2",
        ),
        (
            "09:20 to 10:00",
            ", Double-booked",
            "or-sched-from-9 or-sched-for-4 or-sched-lane-1 or-sched-lanes-2",
        ),
        (
            "09:40 to 10:00",
            ", Double-booked",
            "or-sched-from-11 or-sched-for-2 or-sched-lane-0 or-sched-lanes-2",
        ),
        (
            "10:00 to 10:20",
            "",
            "or-sched-from-13 or-sched-for-2 or-sched-lane-0 or-sched-lanes-1",
        ),
        (
            "11:00 to 11:05",
            "",
            "or-sched-from-19 or-sched-for-1 or-sched-lane-0 or-sched-lanes-2",
        ),
        (
            "11:05 to 11:10",
            "",
            "or-sched-from-19 or-sched-for-1 or-sched-lane-1 or-sched-lanes-2",
        ),
        (
            "13:00 to 13:25",
            ", Double-booked",
            "or-sched-from-31 or-sched-for-2 or-sched-lane-0 or-sched-lanes-2",
        ),
        (
            "13:20 to 13:40",
            ", Double-booked",
            "or-sched-from-33 or-sched-for-2 or-sched-lane-1 or-sched-lanes-2",
        ),
        (
            "12:00 to 12:00",
            "",
            "or-sched-from-25 or-sched-for-1 or-sched-lane-0 or-sched-lanes-1",
        ),
    ] {
        assert_eq!(place(&format!("{time}, {with}{says}")), expected, "{time}");
    }
    let other = "09:00 to 09:20, Testina Patientsson, Follow-up, Pelle Lindqvist, Booked";
    assert_eq!(
        place(other),
        "or-sched-from-7 or-sched-for-2 or-sched-lane-0 or-sched-lanes-1"
    );
}

#[test]
fn the_shortest_visit_is_high_enough_for_a_finger() {
    let styles = openrunic_web_front_desk::STYLES;
    let (_, height) = styles.split_once("--or-slot-h: ").unwrap();
    let (height, _) = height.split_once("px;").unwrap();
    assert!(height.parse::<u32>().unwrap() >= 24, "{height}");
}

#[tokio::test]
async fn every_place_in_the_grid_has_its_rule() {
    let styles = openrunic_web_front_desk::STYLES;
    let has = |rule: String| assert!(styles.contains(&rule), "{rule}");
    // A day has 25 hours at most, and an hour six rows.
    for row in 1..=144 {
        has(format!(".or-sched-from-{row}{{grid-row-start:{row}}}"));
        has(format!(".or-sched-for-{row}{{grid-row-end:span {row}}}"));
    }
    for lane in 0..=30 {
        has(format!(".or-sched-lane-{lane}{{--or-lane:{lane}}}"));
        has(format!(".or-sched-lanes-{lane}{{--or-lanes:{lane}}}"));
    }
    for minute in 0..=9 {
        has(format!(
            ".or-sched-past-{minute}{{--or-now-offset:0.{minute}}}"
        ));
    }

    // More than thirty at once is a mistake, and the last of them still has a place.
    let mut clinic = clinic().await;
    for _ in 0..32 {
        clinic.comes("09:00", 20, json!({}));
    }
    let source = clinic.source("/schedule").await;
    assert_eq!(
        source.matches("or-sched-lane-29 or-sched-lanes-30").count(),
        3
    );
    assert_eq!(source.matches("or-sched-lanes-30").count(), 32);
}

#[tokio::test]
async fn a_kind_of_visit_has_the_same_colour_each_time() {
    let mut clinic = clinic().await;
    let kinds = [
        ("FOLLOWUP", 1),
        ("CHRONIC", 2),
        ("PROCEDURE", 2),
        ("WELLCHILD", 3),
        ("TELEHEALTH", 3),
        ("ACUTE", 4),
        ("PHYSICAL", 5),
        ("IMMUNISATION", 6),
        // How it is written does not matter, and one that a practice has made up itself has a colour as well.
        ("physical", 5),
        ("GAIT-LAB", 6),
        ("gait-lab", 6),
    ];
    for (hour, (code, _)) in (8..).zip(kinds) {
        let kind = json!({ "type": { "code": code, "display": code } });
        clinic.comes(&format!("{hour:02}:00"), 30, kind);
    }
    clinic.open("/schedule").await;
    for (hour, (code, colour)) in (8..).zip(kinds) {
        let name = format!(
            "{hour:02}:00 to {hour:02}:30, Testina Patientsson, {code}, Ada Okafor, Booked"
        );
        let visit = clinic.visitor.find(Role::Button.named(&name));
        let class = visit.attribute("class").unwrap();
        assert!(
            class.ends_with(&format!(" or-sched-hue-{colour}")),
            "{code}: {class}"
        );
        let rule = format!(".or-sched-hue-{colour}{{--or-block-edge:var(--viz-{colour})}}");
        assert!(openrunic_web_front_desk::STYLES.contains(&rule));
    }
}

#[tokio::test]
async fn one_press_turns_to_another_day_and_back_to_today() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    let there = format!("provider={OKAFOR}");
    clinic
        .open(&format!("/schedule?{there}&visit={visit}"))
        .await;
    let visitor = &mut clinic.visitor;
    visitor.press("Previous day").await;
    // Whose day it is stays. The visit that was chosen is not on it.
    let on = |day: &str| format!("/schedule?day={day}&{there}");
    assert_eq!(visitor.address(), on("2026-08-11"));
    visitor.sees("11 Aug 2026 at Cedar Test Clinic.");
    visitor.press("Previous day").await;
    assert_eq!(visitor.address(), on("2026-08-10"));
    visitor.press("Today").await;
    // Whoever keeps this address opens the day that it is then.
    assert_eq!(visitor.address(), format!("/schedule?{there}"));
    visitor.sees("12 Aug 2026 at Cedar Test Clinic.");
    visitor.press("Next day").await;
    assert_eq!(visitor.address(), on("2026-08-13"));

    for (day, next) in [
        ("2028-02-28", "2028-02-29"),
        ("2028-02-29", "2028-03-01"),
        ("2027-02-28", "2027-03-01"),
        ("2026-12-31", "2027-01-01"),
    ] {
        visitor.open(&format!("/schedule?day={day}")).await;
        visitor.press("Next day").await;
        assert_eq!(visitor.address(), format!("/schedule?day={next}"));
        visitor.press("Previous day").await;
        assert_eq!(visitor.address(), format!("/schedule?day={day}"));
    }
    // An address that somebody has mistyped shows today, and no calendar goes on for ever.
    for day in ["2026-13-01", "tomorrow", "1626-08-12", "9999-12-31"] {
        visitor.open(&format!("/schedule?day={day}")).await;
        visitor.sees("12 Aug 2026 at Cedar Test Clinic.");
    }
}

#[tokio::test]
async fn the_numbers_beside_the_day_say_which_day_they_are_of() {
    let mut clinic = clinic().await;
    for (address, day) in [
        ("/schedule", "Today"),
        ("/schedule?day=2026-08-12", "Today"),
        ("/schedule?day=2026-08-13", "13 Aug 2026"),
    ] {
        clinic.open(address).await;
        clinic.rail().says(&format!("{day} Day at a glance"));
    }
}

#[tokio::test]
async fn an_empty_day_says_so_and_offers_what_follows_from_it() {
    let mut clinic = clinic().await;
    clinic.open("/schedule?day=2026-08-15").await;
    let visitor = &mut clinic.visitor;
    visitor.sees("No appointments on this day");
    visitor.finds_no(Role::Region.named("Day view grid"));
    // One is where it always is, and the other one stands where the grid would be.
    let buttons = names(visitor, Role::Button);
    let find = buttons.iter().filter(|name| *name == "Find available");
    assert_eq!(find.count(), 2);
    visitor
        .press(Role::Option.named("Find available slots"))
        .await;
    assert_eq!(visitor.address(), "/schedule/find?day=2026-08-15");
}

#[tokio::test]
async fn a_day_that_did_not_come_is_no_empty_day() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    for path in [FACILITIES, USERS, APPOINTMENTS] {
        clinic.tells();
        clinic.api.says("GET", path, 500, &json!({}));
        clinic.visitor.open("/schedule").await;
        assert!(clinic.visitor.find("Add walk-in").is_disabled());
        clinic.visitor.open("/schedule?day=2026-08-13").await;
        let visitor = &clinic.visitor;
        let alert = visitor.find(Role::Alert);
        alert.says("The server could not answer");
        alert.says("the schedule of this day");
        visitor.does_not_see("No appointments on this day");
        // Nothing is counted that nobody knows.
        visitor.does_not_see("Day at a glance");
        visitor.sees("13 Aug 2026. The clinic day, per provider, with status inline.");
        assert!(visitor.find("Find available").is_disabled());
        assert!(!commands(visitor).contains(&"Find available slots".to_owned()));
    }
    clinic.tells();
    clinic.visitor.press("Try again").await;
    clinic.visitor.finds_no(Role::Alert);
    clinic.grid();

    // The other days can still be opened.
    clinic.api.is_silent("GET", APPOINTMENTS);
    clinic.visitor.press("Next day").await;
    assert_eq!(clinic.visitor.address(), "/schedule?day=2026-08-14");
    clinic.visitor.find(Role::Alert);
    clinic.visitor.press("Previous day").await;
    assert_eq!(clinic.visitor.address(), "/schedule?day=2026-08-13");
}

#[tokio::test]
async fn whoever_may_not_see_the_day_is_told_and_not_asked_to_try_again() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.tells();
    let refused = problem(403, "This role does not hold the permission.");
    clinic.api.says("GET", APPOINTMENTS, 403, &refused);
    clinic.visitor.open("/schedule").await;
    let visitor = &clinic.visitor;
    visitor.finds_no("Try again");
    visitor.does_not_see("Testina");
    visitor.does_not_see("No appointments on this day");
}

#[tokio::test]
async fn names_that_did_not_come_do_not_hide_the_day() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.tells();
    clinic.api.says("GET", PATIENTS, 500, &json!({}));
    clinic.visitor.open("/schedule").await;
    clinic
        .visitor
        .find("10:40 to 11:00, Name not available, Follow-up, Ada Okafor, Booked");
}

#[tokio::test]
async fn a_day_can_be_about_one_clinician() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.open("/schedule?day=2026-08-12").await;
    clinic.visitor.choose("Provider", "Pelle Lindqvist");
    clinic.visitor.press("Show").await;
    let day = format!("/schedule?provider={LINDQVIST}&day=2026-08-12");
    assert_eq!(clinic.visitor.address(), day);
    assert!(clinic.asked().contains(&format!("providerId={LINDQVIST}")));
    let headings = |clinic: &crate::clinic::Clinic| {
        let columns = clinic.grid().all(Role::Heading);
        columns
            .iter()
            .map(|column| column.name())
            .collect::<Vec<_>>()
    };
    // Whatever the API sends, nobody else has a column who is not asked about.
    clinic.visits.clear();
    clinic.comes("10:40", 20, json!({ "providerId": LINDQVIST }));
    clinic.open(&day).await;
    assert_eq!(headings(&clinic), ["Pelle Lindqvist"]);

    clinic.visitor.choose("Provider", "All providers");
    clinic.visitor.press("Show").await;
    assert_eq!(headings(&clinic), ["Pelle Lindqvist", "Ada Okafor"]);
    assert!(!clinic.asked().contains("providerId"));

    // Somebody whom the practice does not have leaves everybody there, and the field says so.
    clinic.open(&format!("/schedule?provider={EXAMPLA}")).await;
    let provider = clinic.visitor.find(Role::Combobox.named("Provider"));
    assert_eq!(provider.chosen(), "All providers");
    assert_eq!(headings(&clinic).len(), 2);
}

#[tokio::test]
async fn somebody_sees_the_site_where_they_work_and_can_choose_another() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.open("/schedule").await;
    // With one site there is nothing to choose and nothing to ask.
    clinic.visitor.finds_no(Role::Combobox.named("Facility"));
    let asked = |clinic: &crate::clinic::Clinic, path: &str| {
        let asked = clinic.api.asked();
        asked.iter().any(|asked| asked.address.starts_with(path))
    };
    assert!(!asked(&clinic, ME));

    let birch = "00000000-0000-4000-8000-00000000a000";
    let annex = json!({ "id": birch, "name": "Birch Test Annex" });
    clinic.sites.insert(0, site(annex));
    clinic.works_at(Some(SITE));
    clinic.open("/schedule").await;
    let facility = clinic.visitor.find(Role::Combobox.named("Facility"));
    assert_eq!(facility.chosen(), "Cedar Test Clinic");
    assert!(clinic.asked().contains(&format!("facilityId={SITE}")));

    clinic.visitor.choose("Facility", "Birch Test Annex");
    clinic.visitor.press("Show").await;
    let there = format!("/schedule?facility={birch}");
    assert!(
        clinic.visitor.address().starts_with(&there),
        "{}",
        clinic.visitor.address()
    );
    clinic.visitor.sees("12 Aug 2026 at Birch Test Annex.");
    assert!(clinic.asked().contains(&format!("facilityId={birch}")));
    assert!(clinic.asks_for_one_site());

    // Whoever has none sees the first one.
    clinic.works_at(None);
    clinic.open("/schedule").await;
    clinic.visitor.sees("12 Aug 2026 at Birch Test Annex.");
}

#[tokio::test]
async fn a_day_that_nobody_can_be_booked_into_says_why_and_can_be_read() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    let nobody = json!({ "status": "DEACTIVATED" });
    clinic.clinicians = vec![clinician(OKAFOR, "Ada", "Okafor", nobody)];
    clinic.open("/schedule").await;
    let visitor = &clinic.visitor;
    visitor.sees("This day cannot be booked into");
    visitor.sees("No active clinician came back for Cedar Test Clinic");
    visitor.find("10:40 to 11:00, Testina Patientsson, Follow-up, Ada Okafor, Booked");
    let can_book = |visitor: &Visitor| {
        let buttons = visitor.all(Role::Button);
        let mut buttons = buttons
            .iter()
            .filter(|button| ["Find available", "Add walk-in"].contains(&&*button.name()));
        buttons.any(|button| !button.is_disabled())
    };
    assert!(!can_book(visitor));
    let expected = [
        "Go to today",
        "Go to the previous day",
        "Go to the next day",
    ];
    assert_eq!(commands(visitor), expected);

    clinic.sites.clear();
    clinic.visits.clear();
    clinic.open("/schedule").await;
    let visitor = &clinic.visitor;
    visitor.sees("No active facility came back for this organisation");
    visitor.sees("12 Aug 2026. The clinic day, per provider, with status inline.");
    // The empty day has no button that could only be refused.
    assert!(!can_book(visitor));
}

#[tokio::test]
async fn everything_on_the_page_is_a_command_as_well() {
    let mut clinic = clinic().await;
    let visit = clinic.comes("10:40", 20, json!({}));
    clinic.open(&format!("/schedule?visit={visit}")).await;
    let expected = [
        "Find available slots",
        "Add walk-in",
        "Go to today",
        "Go to the previous day",
        "Go to the next day",
        "Check in Testina",
    ];
    assert_eq!(commands(&clinic.visitor), expected);
    for (command, address) in [
        ("Go to the next day", "/schedule?day=2026-08-13"),
        // A form without a field leaves its question mark behind, as every browser writes it.
        ("Go to today", "/schedule?"),
        ("Go to the previous day", "/schedule?day=2026-08-11"),
        ("Find available slots", "/schedule/find?"),
    ] {
        clinic.open("/schedule").await;
        clinic.visitor.press(Role::Option.named(command)).await;
        assert_eq!(clinic.visitor.address(), address, "{command}");
    }
}

#[tokio::test]
async fn a_day_with_more_visits_than_one_answer_holds_has_all_of_them() {
    let mut clinic = clinic().await;
    for number in 0..101 {
        let hour = 8 + number / 12;
        let start = format!("{hour:02}:{:02}", number % 12 * 5);
        clinic.comes(&start, 5, json!({}));
    }
    clinic.tells();
    let page = |page: usize, rows: &[serde_json::Value]| {
        let mut answer = rows_of(rows, 101);
        answer["page"]["page"] = json!(page);
        answer["page"]["totalPages"] = json!(2);
        answer
    };
    clinic.visitor.open("/schedule").await;
    let first = clinic.api.took("GET", APPOINTMENTS).address;
    assert!(first.contains("pageSize=100"), "{first}");
    clinic
        .api
        .answers("GET", &first, &page(1, &clinic.visits[..100]));
    let second = first.replace("page=1&", "page=2&");
    assert_ne!(first, second);
    clinic
        .api
        .answers("GET", &second, &page(2, &clinic.visits[100..]));
    clinic.visitor.open("/schedule").await;
    assert_eq!(clinic.grid().all(Role::Button).len(), 101);
    clinic.rail().says("Booked 101");
}

#[tokio::test]
async fn the_page_is_in_the_language_of_whoever_reads_it() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    clinic.visitor.reads("es");
    clinic.open("/schedule").await;
    assert_eq!(names(&clinic.visitor, Role::Main).len(), 1);
    clinic
        .visitor
        .find("De 10:40 a 11:00, Testina Patientsson, Follow-up, Ada Okafor, Reservado");
}

#[tokio::test]
async fn a_clinician_to_whom_nobody_comes_has_an_empty_column() {
    let mut clinic = clinic().await;
    let gone = "00000000-0000-4000-8000-00000000b003";
    let left = json!({ "status": "DEACTIVATED" });
    clinic
        .clinicians
        .push(clinician(gone, "Bjorn", "Testberg", left));
    for (id, name) in [(LINDQVIST, "Pelle Lindqvist"), (gone, "Bjorn Testberg")] {
        clinic.open(&format!("/schedule?provider={id}")).await;
        // The others may well have visits on this day. The API was not asked about them.
        clinic.visitor.does_not_see("No appointments on this day");
        let columns = clinic.grid().all(Role::Heading);
        let columns: Vec<_> = columns.iter().map(|column| column.name()).collect();
        assert_eq!(columns, [name]);
    }
}

/// The API says nothing about the visits at a site that somebody has not been given, so a page that opened there would show
/// a failure to whoever has just signed in.
#[tokio::test]
async fn only_the_sites_that_somebody_may_see_are_offered() {
    let mut clinic = clinic().await;
    clinic.comes("10:40", 20, json!({}));
    let (birch, alder) = (
        "00000000-0000-4000-8000-00000000a000",
        "00000000-0000-4000-8000-00000000a002",
    );
    let annex = json!({ "id": birch, "name": "Birch Test Annex" });
    clinic.sites.insert(0, site(annex));
    let rooms = json!({ "id": alder, "name": "Alder Test Rooms" });
    clinic.sites.insert(0, site(rooms));

    // Neither the first one by name, nor the one the record calls their main one.
    clinic.may_see(Some(alder), Some(&[SITE, birch]));
    clinic.open("/schedule").await;
    clinic.visitor.sees("12 Aug 2026 at Birch Test Annex.");
    let facility = clinic.visitor.find(Role::Combobox.named("Facility"));
    let offered: Vec<_> = facility.all(Role::Option);
    assert_eq!(offered.len(), 2);
    clinic.visitor.does_not_see("Alder Test Rooms");
    // An address from somebody else leads to a site of their own.
    clinic.open(&format!("/schedule?facility={alder}")).await;
    clinic.visitor.sees("12 Aug 2026 at Birch Test Annex.");

    clinic.may_see(None, Some(&[SITE]));
    clinic.open("/schedule").await;
    clinic.visitor.sees("12 Aug 2026 at Cedar Test Clinic.");
    clinic.visitor.finds_no(Role::Combobox.named("Facility"));

    // Whoever has been given none is refused by the API, and the page does not say that there is no site.
    clinic.may_see(None, Some(&[]));
    clinic.open("/schedule").await;
    clinic.visitor.sees("12 Aug 2026 at Alder Test Rooms.");
}

/// Somebody can be booked at another site of the practice than the one that registered them. Whoever works only there has
/// to know who is in front of them.
#[tokio::test]
async fn whoever_is_expected_has_a_name_wherever_they_were_registered() {
    let desk = desk().await;
    let everybody = desk.demo.rows::<Patient>(&Filter::default()).await.unwrap();
    let booked = Filter::default().is("status", AppointmentStatus::Booked);
    let booked = desk.demo.rows::<Appointment>(&booked).await.unwrap();
    let is_from_elsewhere = |visit: &&Appointment| {
        let patient = everybody
            .iter()
            .find(|patient| Some(patient.id) == visit.patient_id);
        let registered = patient.and_then(|patient| patient.primary_facility_id);
        registered.is_some_and(|site| site != visit.facility_id)
    };
    let visit = booked.iter().find(is_from_elsewhere).unwrap();
    let patient = everybody
        .iter()
        .find(|patient| Some(patient.id) == visit.patient_id)
        .unwrap();

    let who = Principal {
        facilities: vec![visit.facility_id],
        ..desk.demo.principal("front-desk")
    };
    let mut visitor = desk.server.signed_in_with(&desk.demo, who);
    let day = visit.start.day();
    visitor.open(&format!("/schedule?day={day}")).await;
    visitor.sees(&patient.family_name);
    visitor.does_not_see("Name not available");
}
