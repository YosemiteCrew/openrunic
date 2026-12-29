//! The page: whose chart it is, its ten sections, and what can be done from it.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::registration::Patient;
use serde_json::json;

use crate::support::{at, practice, tabs};

#[tokio::test]
async fn the_page_and_the_tab_of_the_browser_say_whose_chart_it_is() {
    let practice = practice().await;
    let visitor = practice.clinician(&at(practice.tess, "")).await;
    assert_eq!(visitor.status(), 200);
    assert_eq!(visitor.all(Role::Heading)[0].name(), "Tess Patientsson");
    // The family name first: with nine charts open that is all that is left of it.
    assert!(
        visitor.tab().starts_with("PATIENTSSON, Tess - Chart"),
        "{}",
        visitor.tab()
    );
    visitor.find(Role::Complementary.named("Beside the page"));
}

#[tokio::test]
async fn every_section_has_its_place_and_says_how_much_is_in_it() {
    let practice = practice().await;
    let visitor = practice.clinician(&at(practice.tess, "")).await;
    let tabs = tabs(&visitor);
    let names: Vec<_> = tabs
        .iter()
        .map(|tab| tab.trim_end_matches(|sign: char| sign.is_ascii_digit()))
        .collect();
    assert_eq!(
        names,
        [
            "Summary",
            "Visits",
            "Results",
            "Medications",
            "Documents",
            "Care team",
            "Problems",
            "Allergies",
            "Immunisations",
            "Vital signs"
        ]
    );
    let count = |table: usize| tabs[table].trim_start_matches(|sign: char| !sign.is_ascii_digit());
    assert_eq!(count(7), "3", "{tabs:?}");
    // Nobody can count a summary, and nothing is known about the care team.
    assert_eq!((count(0), count(5)), ("", ""));
}

/// Their name stands in the list of patients, and it leads here.
#[tokio::test]
async fn somebody_who_has_come_to_a_closed_chart_reads_who_can_open_it() {
    let practice = practice().await;
    let stranger = json!({
        "mrn": "OR-900002",
        "givenName": "Nova",
        "familyName": "Blankley",
        "birthDate": "1980-02-03",
    });
    let stranger = practice.demo.insert::<Patient>(&stranger).await.unwrap();
    let visitor = practice.clinician(&at(stranger.id, "")).await;
    assert_eq!(visitor.status(), 404);
    visitor.sees("openrunic could not find this patient, or the chart is closed to you.");
    visitor.sees(
        "everybody who works at a site where the patient is booked or was within the last year",
    );
    visitor.does_not_see("Blankley");
}

/// How many rows the section that is shown has.
fn rows(visitor: &Visitor) -> usize {
    let tables = visitor.all(Role::Table);
    tables.iter().map(|table| table.rows().len()).sum()
}

#[tokio::test]
async fn a_tab_counts_what_its_section_lists() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .medicine(
            patient,
            "Metformin 500 mg oral tablet",
            json!({ "status": "ACTIVE" }),
        )
        .await;
    practice
        .medicine(
            patient,
            "Lisinopril 10 mg oral tablet",
            json!({ "status": "STOPPED" }),
        )
        .await;
    practice
        .medicine(
            patient,
            "Sertraline 50 mg oral tablet",
            json!({ "status": "ON_HOLD" }),
        )
        .await;
    let mut visitor = practice.clinician(&at(patient, "?tab=medications")).await;
    // Two of them are not active. A tab that counted only what is active would hide that there is more to see.
    visitor.find(Role::Tab.named("Medications3"));
    assert_eq!(rows(&visitor), 3);
    // What was prescribed has a table of its own in the same section.
    practice
        .prescription(patient, "Warfarin 5 mg oral tablet", json!({}))
        .await;
    visitor.reload().await;
    visitor.find(Role::Tab.named("Medications4"));
    assert_eq!(rows(&visitor), 4);
}

/// Whoever reads a nought there does not open the section.
#[tokio::test]
async fn a_prescription_alone_counts_on_the_tab_as_well() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .prescription(patient, "Warfarin 5 mg oral tablet", json!({}))
        .await;
    let visitor = practice.clinician(&at(patient, "?tab=medications")).await;
    visitor.find(Role::Tab.named("Medications1"));
    assert_eq!(rows(&visitor), 1);
}

#[tokio::test]
async fn a_chart_opens_on_the_summary_and_every_section_has_an_address() {
    let practice = practice().await;
    let mut visitor = practice.clinician(&at(practice.tess, "")).await;
    let selected = |visitor: &openrunic_app_core::testing::Visitor| {
        let tabs = visitor.all(Role::Tab);
        let on = tabs
            .iter()
            .filter(|tab| tab.attribute("aria-selected") == Some("true"));
        on.map(|tab| tab.name()).collect::<Vec<_>>()
    };
    assert_eq!(selected(&visitor), ["Summary"]);
    let visits = tabs(&visitor).swap_remove(1);
    visitor.press(Role::Tab.named(&visits)).await;
    assert_eq!(visitor.address(), at(practice.tess, "?tab=visits"));
    assert_eq!(selected(&visitor), [visits]);
    let panel = visitor.find(Role::TabPanel);
    assert_eq!(panel.attribute("aria-labelledby"), Some("chart-tab-visits"));
    // What makes no sense in an address leads to the first section, and not to an error.
    visitor.open(&at(practice.tess, "?tab=nonsense")).await;
    assert_eq!(
        (visitor.status(), selected(&visitor)),
        (200, vec!["Summary".to_owned()])
    );
}

#[tokio::test]
async fn the_note_to_open_is_that_of_today() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .visit(patient, "2026-08-05T09:00:00.000Z", Some("UNSIGNED"))
        .await;
    let (_, note) = practice
        .visit(patient, "2026-08-12T08:00:00.000Z", Some("SIGNED"))
        .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let link = visitor.find(Role::Link.named("Open visit note"));
    assert_eq!(
        link.attribute("href"),
        Some(format!("/encounters/{}", note.unwrap()).as_str())
    );
}

#[tokio::test]
async fn without_a_visit_today_it_is_the_one_that_nobody_has_signed() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let (_, unsigned) = practice
        .visit(patient, "2026-08-05T09:00:00.000Z", Some("UNSIGNED"))
        .await;
    practice
        .visit(patient, "2026-08-10T08:00:00.000Z", Some("SIGNED"))
        .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let link = visitor.find(Role::Link.named("Open visit note"));
    assert_eq!(
        link.attribute("href"),
        Some(format!("/encounters/{}", unsigned.unwrap()).as_str())
    );
}

#[tokio::test]
async fn no_note_is_offered_when_all_are_signed_and_none_is_from_today() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .visit(patient, "2026-08-05T09:00:00.000Z", Some("SIGNED"))
        .await;
    practice
        .visit(patient, "2026-08-06T09:00:00.000Z", None)
        .await;
    // Somebody wrote it into the wrong chart, so there is nothing to sign.
    practice
        .visit(
            patient,
            "2026-08-07T09:00:00.000Z",
            Some("ENTERED_IN_ERROR"),
        )
        .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    visitor.finds_no(Role::Link.named("Open visit note"));
}

#[tokio::test]
async fn an_empty_chart_says_in_every_section_what_will_be_there() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    visitor.finds_no(Role::Table);
    for (tab, title, action, leads_to) in [
        (
            "summary",
            "No history yet",
            "Go to today's schedule",
            "/schedule",
        ),
        (
            "visits",
            "No visits recorded",
            "Book an appointment",
            "/schedule",
        ),
        (
            "results",
            "No results for this patient",
            "Go to results",
            "/results",
        ),
        (
            "medications",
            "No medications recorded",
            "Go to orders",
            "/orders",
        ),
        (
            "problems",
            "No problems recorded",
            "Record a problem",
            "/problems/new",
        ),
        (
            "allergies",
            "Allergies not recorded",
            "Record an allergy",
            "/allergies/new",
        ),
        (
            "immunisations",
            "No immunisations recorded",
            "Record an immunisation",
            "/immunisations/new",
        ),
        (
            "vitals",
            "No vital signs recorded",
            "Record vital signs",
            "/vitals/new",
        ),
    ] {
        visitor.open(&at(patient, &format!("?tab={tab}"))).await;
        let panel = visitor.find(Role::TabPanel);
        panel.says(title);
        let links = panel.all(Role::Link);
        let link = links.iter().find(|link| link.name() == action);
        let link = link.unwrap_or_else(|| panic!("{tab} has no {action}: {}", panel.text()));
        assert!(link.attribute("href").unwrap().ends_with(leads_to), "{tab}");
    }
    // A button to a page without any documents would send somebody to look for what is not there.
    visitor.open(&at(patient, "?tab=documents")).await;
    let panel = visitor.find(Role::TabPanel);
    panel.says("No documents filed");
    panel.says("For now they are added through the API.");
    assert!(panel.all(Role::Link).is_empty());
}

#[tokio::test]
async fn the_care_team_says_that_it_is_not_known_here_and_not_that_there_is_nobody() {
    let practice = practice().await;
    let visitor = practice
        .clinician(&at(practice.tess, "?tab=care-team"))
        .await;
    let panel = visitor.find(Role::TabPanel);
    panel.says("Not built yet");
    panel.says("the care team");
}

#[tokio::test]
async fn every_section_and_the_note_can_be_reached_by_a_command() {
    let practice = practice().await;
    let mut visitor = practice.clinician(&at(practice.tess, "")).await;
    let list = visitor.find(Role::Listbox.named("Commands"));
    let commands: Vec<_> = list
        .all(Role::Option)
        .iter()
        .map(|command| command.name())
        .collect();
    assert_eq!(
        commands,
        [
            "Open the visit note",
            "Record an allergy",
            "Record a problem",
            "Record a medication",
            "Record an immunisation",
            "Record vital signs",
            "Show summary",
            "Show visits",
            "Show results",
            "Show medications",
            "Show documents",
            "Show care team",
            "Show problems",
            "Show allergies",
            "Show immunisations",
            "Show vital signs",
        ]
    );
    // Only the program in the browser can print, so it is that program that brings this one to light.
    let page = axum::http::Request::get(at(practice.tess, ""))
        .body(String::new())
        .unwrap();
    let page = String::from_utf8(visitor.send(page).await.into_body()).unwrap();
    let print = page
        .split("<button")
        .find(|button| button.contains("command-chart-print"))
        .unwrap();
    assert!(
        print.contains("data-print") && print.contains("hidden"),
        "{print}"
    );
    visitor.press(Role::Option.named("Show results")).await;
    assert_eq!(visitor.address(), at(practice.tess, "?tab=results"));
}

#[tokio::test]
async fn a_list_longer_than_one_answer_of_the_api_is_there_to_its_end() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    for number in 0..130 {
        let resolved = if number % 2 == 0 {
            "ACTIVE"
        } else {
            "RESOLVED"
        };
        let different = json!({ "clinicalStatus": resolved, "code": format!("Z{number}") });
        practice
            .problem(patient, &format!("Placeholder problem {number}"), different)
            .await;
    }
    let visitor = practice.clinician(&at(patient, "?tab=problems")).await;
    visitor.find(Role::Tab.named("Problems130"));
    let tables = visitor.all(Role::Table);
    let rows: Vec<_> = tables.iter().map(|table| table.rows().len()).collect();
    assert_eq!(rows, [65, 65]);
    // The rail names three and says how many more there are.
    visitor.sees("62 more on the summary");
}
