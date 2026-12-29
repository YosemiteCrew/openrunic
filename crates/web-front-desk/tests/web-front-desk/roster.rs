//! The list of patients.

use openrunic_api_core::Principal;
use openrunic_api_patients::path::PATIENTS;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::practice::Facility;
use openrunic_database::tables::registration::Patient;
use serde_json::json;

use crate::support::{desk, nobody_yet, patient, practice_has, stand_in};

const SEARCH: &str = "Name, preferred name or MRN";

#[tokio::test]
async fn everybody_is_in_a_table_whose_columns_say_what_they_are() {
    let desk = desk().await;
    let everybody = desk.demo.rows::<Patient>(&Filter::default()).await.unwrap();
    let visitor = desk.at("/patients").await;

    let table = visitor.find(Role::Table.named("All patients"));
    let columns: Vec<_> = table
        .all(Role::ColumnHeader)
        .iter()
        .map(|column| column.name())
        .collect();
    let expected = [
        "Patient",
        "MRN",
        "Date of birth",
        "Age",
        "Sex at birth",
        "Mobile",
        "Record status",
        "Actions",
    ];
    assert_eq!(columns, expected);
    assert_eq!(table.all(Role::Row).len(), everybody.len() + 1);
    visitor.sees(&format!("{} patients in this view", everybody.len()));
}

#[tokio::test]
async fn a_row_says_who_it_is_and_leads_to_the_chart_and_the_coverage() {
    let desk = desk().await;
    let known = desk
        .has(json!({ "preferredName": "Tess", "phoneMobile": "+1 555 0142 118" }))
        .await;
    let mut visitor = desk.at("/patients").await;

    let row = visitor.find(Role::Row.named("OR-900001"));
    let cells: Vec<_> = row.all(Role::Cell).iter().map(|cell| cell.text()).collect();
    let expected = [
        "Exampleson, Tess",
        "OR-900001",
        "3 Feb 1980",
        "46 y",
        "Female",
        "+1 555 0142 118",
        "Active",
        "Insurance",
    ];
    assert_eq!(cells, expected);

    let chart = visitor.find(Role::Link.named("Exampleson, Tess"));
    assert_eq!(
        chart.attribute("href"),
        Some(&*format!("/patients/{}", known.id))
    );
    let coverage = visitor.find(Role::Link.named("Insurance and eligibility for Tess Exampleson"));
    assert_eq!(
        coverage.attribute("href"),
        Some(&*format!("/patients/{}/insurance", known.id))
    );

    visitor.press(Role::Link.named("Exampleson, Tess")).await;
    assert_eq!(visitor.address(), format!("/patients/{}", known.id));
}

#[tokio::test]
async fn the_state_of_a_record_is_written_out_and_not_only_a_colour() {
    let (api, _, mut visitor) = stand_in().await;
    let list = [
        patient("OR-1", "Ada", "Activeson", json!({})),
        patient("OR-2", "Ina", "Closedby", json!({ "active": false })),
        patient(
            "OR-3",
            "Dea",
            "Deadman",
            json!({ "active": false, "deceasedAt": "2026-03-04T05:06:07.000Z" }),
        ),
        patient(
            "OR-4",
            "Rea",
            "Restrictson",
            json!({ "sensitivityClass": "RESTRICTED" }),
        ),
        patient(
            "OR-5",
            "Vera",
            "Veryson",
            json!({ "sensitivityClass": "VERY_RESTRICTED" }),
        ),
        // What somebody at the desk has to know first counts.
        patient(
            "OR-6",
            "Mia",
            "Moreson",
            json!({ "active": false, "sensitivityClass": "RESTRICTED" }),
        ),
    ];
    practice_has(&api, &list, list.len());
    visitor.open("/patients").await;

    let state = |mrn: &str| visitor.find(Role::Row.named(mrn)).all(Role::Cell)[6].text();
    assert_eq!(state("OR-1"), "Active");
    assert_eq!(state("OR-2"), "Inactive");
    assert_eq!(state("OR-3"), "Deceased 4 Mar");
    assert_eq!(state("OR-4"), "Restricted");
    assert_eq!(state("OR-5"), "Very restricted");
    assert_eq!(state("OR-6"), "Inactive");
}

/// The age is one of the things by which somebody checks that they have the right record. The chart has this one as well.
#[tokio::test]
async fn somebody_who_has_died_has_the_age_that_they_reached() {
    let (api, _, mut visitor) = stand_in().await;
    let died = json!({ "birthDate": "1940-03-01", "deceasedAt": "2023-05-10T00:00:00.000Z" });
    practice_has(&api, &[patient("OR-1", "Dea", "Deadman", died)], 1);
    visitor.open("/patients").await;
    let row = visitor.find(Role::Row.named("OR-1"));
    assert_eq!(row.all(Role::Cell)[3].text(), "83 y");
}

#[tokio::test]
async fn what_is_not_known_about_somebody_is_said_and_not_left_empty() {
    let (api, _, mut visitor) = stand_in().await;
    practice_has(
        &api,
        &[patient(
            "OR-1",
            "Ada",
            "Activeson",
            json!({ "sexAtBirth": "UNKNOWN" }),
        )],
        1,
    );
    visitor.open("/patients").await;
    let row = visitor.find(Role::Row.named("OR-1"));
    let cells: Vec<_> = row.all(Role::Cell).iter().map(|cell| cell.text()).collect();
    assert_eq!(cells[4..6], ["Unknown", "Not recorded"]);
}

#[tokio::test]
async fn somebody_is_found_by_their_name_and_by_their_number() {
    let desk = desk().await;
    desk.has(json!({})).await;
    let mut visitor = desk.at("/patients").await;
    for words in [
        "Exampleson",
        "  Xanthippa ",
        "OR-900001",
        // As the list writes it, and as somebody says it.
        "Exampleson, Xanthippa",
        "xanthippa exampleson",
    ] {
        visitor.fill(SEARCH, words);
        visitor.press_enter(SEARCH).await;
        assert_eq!(visitor.find(Role::Table).all(Role::Row).len(), 2, "{words}");
        visitor.find(Role::Link.named("Exampleson, Xanthippa"));
        visitor.sees("1 patient in this view");
        visitor.find(Role::Table.named(&format!("All patients matching \"{}\"", words.trim())));
        assert_eq!(visitor.find(SEARCH).value(), words);
    }
}

#[tokio::test]
async fn whom_somebody_looks_for_stands_in_no_address_and_in_no_log() {
    let desk = desk().await;
    desk.has(json!({})).await;
    let mut visitor = desk.at("/patients").await;
    visitor.fill(SEARCH, "Exampleson");
    visitor.press_enter(SEARCH).await;
    assert_eq!(visitor.address(), "/patients");
    visitor.press("Active patients").await;
    assert_eq!(visitor.address(), "/patients");
    visitor.press("Register new patient").await;
    let log = desk.server.log().join("\n");
    assert!(!log.contains("Exampleson"), "{log}");

    // An address with a name in it, from another program or a bookmark, is not a search.
    visitor.open("/patients?q=Exampleson").await;
    assert_eq!(visitor.find(SEARCH).value(), "");
    assert!(visitor.find(Role::Table).all(Role::Row).len() > 2);
}

#[tokio::test]
async fn a_view_changes_who_is_listed_and_says_what_it_shows() {
    let desk = desk().await;
    desk.has(json!({ "active": false })).await;
    let mut visitor = desk.at("/patients").await;
    assert!(visitor.find("All patients").is_on());
    assert!(!visitor.find(Role::Button.named("Inactive records")).is_on());

    visitor.press("Inactive records").await;
    assert_eq!(visitor.address(), "/patients?view=inactive");
    assert!(visitor.find(Role::Button.named("Inactive records")).is_on());
    assert!(!visitor.find(Role::Button.named("All patients")).is_on());
    visitor.sees("Records closed, merged or marked deceased.");
    visitor.find(Role::Table.named("Inactive records"));
    visitor.find(Role::Link.named("Exampleson, Xanthippa"));

    visitor.press("Active patients").await;
    visitor.finds_no(Role::Link.named("Exampleson, Xanthippa"));

    let views = visitor.find(Role::Group.named("Saved views"));
    let views: Vec<_> = views
        .all(Role::Button)
        .iter()
        .map(|view| view.name())
        .collect();
    assert_eq!(
        views,
        [
            "All patients",
            "Active patients",
            "Inactive records",
            "Recently registered"
        ]
    );
}

#[tokio::test]
async fn the_view_for_new_people_has_the_newest_first() {
    let desk = desk().await;
    desk.has(json!({ "familyName": "Zimt", "createdAt": "2027-01-01T00:00:00.000Z" }))
        .await;
    let mut visitor = desk.at("/patients?view=recent").await;
    let first = |visitor: &Visitor| visitor.find(Role::Table).rows()[0][0].clone();
    assert_eq!(first(&visitor), "Zimt, Xanthippa");
    visitor.press("All patients").await;
    assert_ne!(first(&visitor), "Zimt, Xanthippa");
}

#[tokio::test]
async fn a_view_that_does_not_exist_shows_everybody() {
    let (_, _, visitor) = nobody_yet("/patients?view=friends").await;
    assert_eq!(visitor.status(), 200);
    assert!(visitor.find(Role::Button.named("All patients")).is_on());
}

#[tokio::test]
async fn a_view_keeps_the_words_and_a_search_keeps_the_view() {
    let desk = desk().await;
    desk.has(json!({ "active": false })).await;
    let mut visitor = desk.at("/patients?view=inactive").await;
    visitor.fill(SEARCH, "exampleson");
    visitor.press_enter(SEARCH).await;
    assert!(visitor.find(Role::Button.named("Inactive records")).is_on());
    visitor.find(Role::Table.named("Inactive records matching \"exampleson\""));

    visitor.press("Active patients").await;
    assert_eq!(visitor.find(SEARCH).value(), "exampleson");
    visitor.sees("No patient matches that search");

    visitor.press("Inactive records").await;
    visitor.find(Role::Link.named("Exampleson, Xanthippa"));
}

#[tokio::test]
async fn a_search_that_finds_nobody_leads_to_registering_them() {
    let (_, _, mut visitor) = nobody_yet("/patients").await;
    visitor.fill(SEARCH, "Nobodyhere");
    visitor.press_enter(SEARCH).await;
    visitor.sees("No patient matches that search");
    visitor.finds_no(Role::Table);
    visitor.press("Register new patient").await;
    assert_eq!(visitor.address(), "/patients/new");
}

#[tokio::test]
async fn a_view_with_nobody_in_it_does_not_speak_of_a_search() {
    let (_, _, visitor) = nobody_yet("/patients?view=inactive").await;
    visitor.sees("No patients in this view");
    visitor.does_not_see("No patient matches that search");
}

#[tokio::test]
async fn the_count_says_how_much_of_the_practice_is_on_the_page() {
    let (api, _, mut visitor) = stand_in().await;
    let list = [
        patient("OR-1", "Ada", "Activeson", json!({})),
        patient("OR-2", "Ina", "Closedby", json!({})),
    ];
    practice_has(&api, &list, 1240);
    visitor.open("/patients").await;
    visitor
        .sees("2 of 1,240 patients in this view. The rest are on pages this screen cannot reach.");
    assert_eq!(
        visitor.text().matches("1,240").count(),
        1,
        "the total by itself looks like the number of rows"
    );

    practice_has(&api, &list, 2);
    visitor.reload().await;
    visitor.sees("2 patients in this view");
    visitor.does_not_see("cannot reach");
}

#[tokio::test]
async fn as_many_are_asked_for_as_the_api_gives_at_once() {
    let (api, _, _) = nobody_yet("/patients").await;
    assert!(api.took("GET", PATIENTS).address.contains("pageSize=100"));
}

#[tokio::test]
async fn a_list_that_did_not_come_says_so_and_is_asked_for_once_more() {
    let (api, _, mut visitor) = stand_in().await;
    api.says("GET", PATIENTS, 500, &json!({}));
    visitor.open("/patients").await;
    assert_eq!(visitor.status(), 200);
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    visitor.find(Role::Alert).says("the patient list");
    visitor.does_not_see("No patients in this view");
    visitor.finds_no(Role::Table);

    // The way out of it keeps what somebody was looking for.
    visitor.fill(SEARCH, "Exampleson");
    visitor.press_enter(SEARCH).await;
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    practice_has(
        &api,
        &[patient("OR-900001", "Xanthippa", "Exampleson", json!({}))],
        1,
    );
    visitor.press("Try again").await;
    assert!(api.took("GET", PATIENTS).address.contains("q=Exampleson"));
    visitor.finds_no(Role::Alert);
    visitor.find(Role::Link.named("Exampleson, Xanthippa"));
    assert_eq!(visitor.address(), "/patients");
}

#[tokio::test]
async fn a_session_that_has_ended_leads_to_signing_in_and_offers_nothing_else() {
    let (api, _, mut visitor) = stand_in().await;
    api.says("GET", PATIENTS, 401, &json!({}));
    visitor.open("/patients?view=active").await;
    assert!(
        visitor
            .address()
            .starts_with("/sign-in?next=%2Fpatients%3Fview%3Dactive"),
        "{}",
        visitor.address()
    );
    visitor.finds_no("Try again");
}

#[tokio::test]
async fn everything_on_the_page_is_a_command_as_well() {
    let (_, _, mut visitor) = nobody_yet("/patients").await;
    let commands = |visitor: &openrunic_app_core::testing::Visitor| -> Vec<_> {
        let list = visitor.find(Role::Listbox.named("Commands"));
        list.all(Role::Option)
            .iter()
            .map(|command| command.name())
            .collect()
    };
    let expected = [
        "Show all patients",
        "Show active patients",
        "Show inactive records",
        "Show recently registered",
        "Clear the patient search",
    ];
    assert_eq!(commands(&visitor), expected);

    visitor.fill(SEARCH, "Exampleson");
    visitor.press_enter(SEARCH).await;
    visitor
        .press(Role::Option.named("Show inactive records"))
        .await;
    assert!(visitor.find(Role::Button.named("Inactive records")).is_on());
    assert_eq!(visitor.find(SEARCH).value(), "Exampleson");

    visitor
        .press(Role::Option.named("Clear the patient search"))
        .await;
    assert_eq!(visitor.address(), "/patients?view=inactive");
    assert_eq!(visitor.find(SEARCH).value(), "");
}

/// The API leaves out a record that belongs to another site. An empty list that does not say so leads to a second one.
#[tokio::test]
async fn whoever_works_at_some_of_the_sites_is_told_whom_they_do_not_find() {
    let desk = desk().await;
    let here = desk.demo.id_of::<Facility>("code", "SPR").await.unwrap();
    let who = Principal {
        facilities: vec![here],
        ..desk.demo.principal("front-desk")
    };
    let mut visitor = desk.server.signed_in_with(&desk.demo, who);
    let others = "Patients whose record belongs to another site are not in this list.";
    visitor.open("/patients").await;
    visitor.sees(&format!(
        "Everyone whose record belongs to no other site, by family name. {others}"
    ));
    visitor.does_not_see("Everyone in the practice");
    visitor.press("Active patients").await;
    visitor.sees(&format!("Patients the practice still sees. {others}"));

    let everybody = desk.demo.rows::<Patient>(&Filter::default()).await.unwrap();
    let is_from_elsewhere = |patient: &&Patient| {
        let registered = patient.primary_facility_id;
        registered.is_some_and(|site| site != here) && patient.active
    };
    let missed = everybody.iter().find(is_from_elsewhere).unwrap();
    visitor.fill(SEARCH, &missed.mrn);
    visitor.press_enter(SEARCH).await;
    visitor.sees("No patient matches that search");
    visitor.sees("ask there for their record before you register them a second time");
    visitor.does_not_see("If this person is new to the practice");

    let compared = "This is not compared with records that belong to another site.";
    visitor.open("/patients/new").await;
    visitor.sees(compared);

    // Whoever has every site misses nobody.
    for role in ["front-desk", "admin"] {
        let mut visitor = desk.server.signed_in(role);
        visitor.open("/patients").await;
        visitor.sees("Everyone in the practice, by family name.");
        visitor.does_not_see(others);
        visitor.open("/patients/new").await;
        visitor.does_not_see(compared);
    }
}
