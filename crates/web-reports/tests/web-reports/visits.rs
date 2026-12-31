//! The report of the visits, on the page and as a file.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_api_claims::path::{CHARGES, CLAIMS};
use openrunic_api_clinical::path::ENCOUNTERS;
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_platform::path::USERS;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::tables::clinical::Encounter;
use openrunic_database::tables::financial::{ChargeItem, ChargeItemStatus};
use openrunic_database::tables::registration::Patient;
use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use serde_json::{Value, json};

use crate::support::{Practice, dollars, nothing_yet, practice, problem, rows_of, spoken};

const SHOW: &str = "Show these visits";

/// The visits of the practice between two days, with whoever is only expected or has called it off left out.
async fn visits(practice: &Practice, first: &str, last: &str) -> Vec<Appointment> {
    let (first, last) = (first.parse().unwrap(), last.parse().unwrap());
    let mut visits = practice.rows::<Appointment>().await;
    let came = [
        AppointmentStatus::Arrived,
        AppointmentStatus::CheckedIn,
        AppointmentStatus::Roomed,
        AppointmentStatus::InProgress,
        AppointmentStatus::CheckedOut,
        AppointmentStatus::Fulfilled,
        AppointmentStatus::Noshow,
    ];
    visits.retain(|visit| {
        (first..=last).contains(&visit.start.day()) && came.contains(&visit.status)
    });
    visits
}

/// What each visit was charged for, by its appointment.
async fn charged(practice: &Practice) -> BTreeMap<uuid::Uuid, i64> {
    let mut charged = BTreeMap::new();
    let encounters = practice.rows::<Encounter>().await;
    for charge in practice.rows::<ChargeItem>().await {
        let encounter = encounters.iter().find(|one| one.id == charge.encounter_id);
        let appointment = encounter.and_then(|one| one.appointment_id);
        if let Some(appointment) = appointment
            && charge.status != ChargeItemStatus::Voided
        {
            *charged.entry(appointment).or_default() += i64::from(charge.total_price_cents);
        }
    }
    charged
}

fn table(visitor: &Visitor) -> Vec<Vec<String>> {
    visitor
        .find(Role::Table.named("Visits from 10 Aug 2026 to 12 Aug 2026"))
        .rows()
}

#[tokio::test]
async fn the_report_has_every_visit_of_this_week_and_what_it_brought_in() {
    let practice = practice().await;
    let visitor = practice.at("admin", "/reports").await;
    let expected = visits(&practice, "2026-08-10", "2026-08-12").await;
    let charged = charged(&practice).await;
    let rows = table(&visitor);
    assert_eq!(rows.len(), expected.len());

    let minutes: i32 = expected.iter().map(|visit| visit.duration_minutes).sum();
    let cents = expected.iter().filter_map(|visit| charged.get(&visit.id));
    let cents: i64 = cents.sum();
    assert!(cents > 0, "something was charged for in the demo practice");
    visitor.sees(&format!(
        "{} visits, {minutes} minutes, {}",
        expected.len(),
        dollars(cents),
    ));
    visitor.sees(&format!(
        "Visits {} Minutes {minutes} Charges {}",
        expected.len(),
        spoken(cents),
    ));

    // The latest day is first, and every day begins with its morning.
    let patients = practice.rows::<Patient>().await;
    let mut in_order: Vec<_> = expected.iter().collect();
    in_order.sort_by_key(|visit| (std::cmp::Reverse(visit.start.day()), visit.start, visit.id));
    for (row, visit) in rows.iter().zip(in_order) {
        let patient = patients
            .iter()
            .find(|patient| Some(patient.id) == visit.patient_id);
        let patient = patient.unwrap();
        assert!(row[1].contains(&patient.family_name), "{row:?}");
        assert!(row[1].contains(&patient.mrn), "{row:?}");
        assert_eq!(row[3], visit.type_display);
        assert_eq!(row[5], visit.duration_minutes.to_string());
        let cents = charged.get(&visit.id).copied().unwrap_or_default();
        assert!(row[6].starts_with(&spoken(cents)), "{row:?}");
    }
}

#[tokio::test]
async fn a_filter_counts_for_the_table_the_sums_the_file_and_the_address() {
    let practice = practice().await;
    let mut visitor = practice.at("admin", "/reports").await;
    let all = table(&visitor);
    let provider = all[0][2].clone();
    visitor.choose("Provider", &provider);
    visitor.press(SHOW).await;
    let some = table(&visitor);
    assert!(some.len() < all.len());
    assert!(some.iter().all(|row| row[2] == provider), "{some:?}");
    let minutes: i32 = some.iter().map(|row| row[5].parse::<i32>().unwrap()).sum();
    visitor.sees(&format!("{} visits, {minutes} minutes,", some.len()));
    assert_eq!(visitor.find("Provider").chosen(), provider);
    // What the filters have found is said to whoever does not see the table change.
    let filters = visitor.find(Role::Group.named("Filter the visits report"));
    let found = filters.all(Role::Status);
    assert_eq!(found.len(), 1);
    found[0].says(&format!("{} visits", some.len()));
    let address = visitor.address().to_owned();
    assert!(
        address.contains("provider=") && address.contains("from=2026-08-10"),
        "{address}"
    );

    // A filter that is not set is not in the address of the file.
    let file = visitor.find(Role::Link.named("Export CSV"));
    let query = address.split_once('?').unwrap().1;
    let query = query.trim_end_matches("&status=");
    assert_eq!(
        file.attribute("href"),
        Some(&*format!("/reports/visits.csv?{query}"))
    );

    // The same address shows the same.
    let again = practice.at("admin", &address).await;
    assert_eq!(table(&again), some);

    visitor.choose("Provider", "All providers");
    visitor.choose("Status", "No-show");
    visitor.press(SHOW).await;
    let rows = table(&visitor);
    assert!(
        !rows.is_empty() && rows.iter().all(|row| row[4] == "No-show"),
        "{rows:?}"
    );
}

#[tokio::test]
async fn a_report_without_a_visit_leads_back_to_this_week() {
    let practice = practice().await;
    let mut visitor = practice.at("admin", "/reports").await;
    visitor.fill("From", "2027-09-01");
    visitor.fill("To", "2027-09-30");
    visitor.press(SHOW).await;
    visitor.sees("No visits match these filters");
    visitor.sees("0 visits, 0 minutes, $0.00");
    visitor.finds_no(Role::Table.named("Visits from 1 Sep 2027 to 30 Sep 2027"));
    // What somebody has typed is still there.
    assert_eq!(visitor.find("From").value(), "2027-09-01");

    visitor.press("Reset to this week").await;
    assert_eq!(visitor.address(), "/reports");
    assert!(!table(&visitor).is_empty());
    assert_eq!(visitor.find("From").value(), "2026-08-10");
    assert_eq!(visitor.find("To").value(), "2026-08-12");
}

#[tokio::test]
async fn days_the_wrong_way_round_have_no_visits_and_too_many_are_refused() {
    let practice = practice().await;
    let visitor = practice
        .at("admin", "/reports?from=2026-08-12&to=2026-08-10")
        .await;
    visitor.sees("No visits match these filters");

    let asked = practice.api.asked().len();
    let mut visitor = practice
        .at("admin", "/reports?from=2026-01-01&to=2026-08-12")
        .await;
    visitor.sees("That range is too long");
    visitor.sees("One report covers up to 92 days.");
    // Nobody has counted anything, and there is no file that would look as if nobody had come.
    visitor.does_not_see("0 visits");
    for button in ["Export CSV", "Export the visits report"] {
        assert!(
            visitor.find(Role::Link.named(button)).is_disabled(),
            "{button}"
        );
    }
    let encounters = practice.api.asked().split_off(asked);
    let encounters = encounters
        .iter()
        .filter(|asked| asked.address.starts_with(ENCOUNTERS));
    assert_eq!(encounters.count(), 0, "nobody waits for what is not shown");
    visitor.press("Reset to this week").await;
    assert!(!table(&visitor).is_empty());

    visitor
        .open("/reports/visits.csv?from=2026-01-01&to=2026-08-12")
        .await;
    assert_eq!(visitor.status(), 400);
    visitor.sees("One report covers up to 92 days.");
}

#[tokio::test]
async fn an_address_with_a_state_or_a_clinician_that_nobody_can_choose_shows_all_of_them() {
    let practice = practice().await;
    let visitor = practice.at("admin", "/reports").await;
    let all = table(&visitor);
    let nobody = "00000000-0000-4000-8000-000000000999";
    for odd in ["status=BOOKED".to_owned(), format!("provider={nobody}")] {
        let mut visitor = practice.at("admin", &format!("/reports?{odd}")).await;
        assert_eq!(visitor.find("Status").chosen(), "All statuses", "{odd}");
        assert_eq!(visitor.find("Provider").chosen(), "All providers", "{odd}");
        assert_eq!(table(&visitor), all, "{odd}");
        visitor.open(&format!("/reports/visits.csv?{odd}")).await;
        let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
        assert_eq!(file.lines().count(), all.len() + 1, "{odd}");
    }
}

#[tokio::test]
async fn whoever_does_not_see_patients_any_more_still_has_a_name() {
    let practice = practice().await;
    let person = practice.demo.signed_in_as("admin");
    let mut users: Value = person.get(USERS).await.json().unwrap();
    for user in users["data"].as_array_mut().unwrap() {
        user["isProvider"] = json!(false);
    }
    practice.api.answers("GET", USERS, &users);
    let visitor = practice.at("admin", "/reports").await;
    let notes = visitor.find(Role::Table.named("Unsigned notes by provider"));
    let visits = table(&visitor);
    let names = notes.rows().into_iter().map(|row| row[0].clone());
    let names = names.chain(visits.into_iter().map(|row| row[2].clone()));
    let names: BTreeSet<_> = names.collect();
    let expected = ["Adaeze Okafor", "Ingrid Lindqvist"].map(str::to_owned);
    assert_eq!(names, BTreeSet::from(expected));
    // Nobody can be chosen, because the list has only those who see patients.
    assert_eq!(visitor.find("Provider").all(Role::Option).len(), 1);
}

#[tokio::test]
async fn the_file_has_the_visits_of_the_page() {
    let practice = practice().await;
    let mut visitor = practice.at("admin", "/reports").await;
    let rows = table(&visitor);
    visitor.press(Role::Link.named("Export CSV")).await;
    assert_eq!(
        visitor.header("content-type"),
        Some("text/csv; charset=utf-8")
    );
    let name = visitor.header("content-disposition").unwrap();
    assert!(
        name.contains("visits-2026-08-10-to-2026-08-12.csv"),
        "{name}"
    );
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    let mut lines = file.trim_start_matches('\u{feff}').lines();
    let head = lines.next().unwrap().replace('"', "");
    assert_eq!(
        head,
        "Date,Time,Patient,MRN,Provider,Facility,Visit type,Status,Minutes,Charges,Claim state"
    );
    let lines: Vec<_> = lines.collect();
    assert_eq!(lines.len(), rows.len());
    let charged = charged(&practice).await;
    let visits = visits(&practice, "2026-08-10", "2026-08-12").await;
    for visit in visits {
        let cents = charged.get(&visit.id).copied().unwrap_or_default();
        let amount = format!("{}.{:02}", cents / 100, cents % 100);
        let is_it = |line: &&&str| {
            let line = line.replace('"', "");
            line.contains(&visit.start.to_string()[11..16]) && line.contains(&format!(",{amount},"))
        };
        assert!(
            lines.iter().any(|line| is_it(&line)),
            "{amount} at {}",
            visit.start
        );
    }

    // The button at the top gives the same file.
    let top = visitor.find(Role::Link.named("Export the visits report"));
    assert!(
        top.attribute("href")
            .unwrap()
            .starts_with("/reports/visits.csv")
    );
}

#[tokio::test]
async fn whoever_may_not_see_what_was_billed_gets_neither_the_sums_nor_the_columns() {
    let practice = practice().await;
    let mut visitor = practice.at("front-desk", "/reports").await;
    let list = visitor.find(Role::Table.named("Visits from 10 Aug 2026 to 12 Aug 2026"));
    let columns = list.all(Role::ColumnHeader);
    let columns: Vec<_> = columns.iter().map(Element::name).collect();
    let expected = [
        "Date",
        "Patient",
        "Provider",
        "Visit type",
        "Status",
        "Minutes",
    ];
    assert_eq!(columns, expected);
    visitor.does_not_see("Charges");
    visitor.does_not_see("$");

    visitor.press(Role::Link.named("Export CSV")).await;
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    assert!(
        !file.contains("Charges") && !file.contains("Claim"),
        "{file}"
    );
    let columns = file.lines().next().unwrap().split(',').count();
    assert_eq!(columns, 9);
}

/// A visit in the words of the API, the `number`th of its day.
fn visit(number: usize) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-{number:012}"),
        "facilityId": "00000000-0000-4000-8000-00000000a001",
        "patientId": null,
        "providerId": "00000000-0000-4000-8000-00000000b001",
        "type": { "code": "FOLLOWUP", "display": "Follow-up" },
        "status": "FULFILLED",
        "statusSince": null,
        "start": format!("2026-08-11T{:02}:{:02}:00.000Z", number / 60, number % 60),
        "end": "2026-08-11T23:00:00.000Z",
        "durationMinutes": 15,
        "room": null,
        "reasonText": null,
        "recurrenceGroupId": null,
        "createdVia": "STAFF",
        "cancelReason": null,
        "checkedInAt": null,
        "createdAt": "2026-08-01T08:00:00.000Z",
        "updatedAt": "2026-08-01T08:00:00.000Z",
    })
}

#[tokio::test]
async fn a_long_report_shows_its_beginning_and_sums_up_all_of_it() {
    let (api, _, mut visitor) = nothing_yet("biller").await;
    let visits: Vec<_> = (0..101).map(visit).collect();
    api.answers("GET", APPOINTMENTS, &rows_of(&visits));
    visitor.open("/reports").await;
    assert_eq!(table(&visitor).len(), 100);
    visitor.sees(
        "The table shows the first 100 of 101 visits. The totals and the export have all of them.",
    );
    visitor.sees("101 visits, 1,515 minutes, $0.00");
    visitor.press(Role::Link.named("Export CSV")).await;
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    assert_eq!(file.lines().count(), 102);
}

/// Whoever has come is a visit, also when they have left again before anybody has checked them in.
#[tokio::test]
async fn whoever_has_arrived_is_in_the_report_and_in_the_file() {
    let (api, _, mut visitor) = nothing_yet("biller").await;
    let with = |number, status: &str| {
        let mut visit = visit(number);
        visit["status"] = json!(status);
        visit
    };
    let visits = [with(0, "ARRIVED"), with(1, "BOOKED"), with(2, "CANCELLED")];
    api.answers("GET", APPOINTMENTS, &rows_of(&visits));
    visitor.open("/reports").await;
    let rows = table(&visitor);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0][4], "Arrived");
    visitor.sees("Visits 1 Minutes 15");
    visitor.choose("Status", "Arrived");
    visitor.press(SHOW).await;
    let address = visitor.address();
    assert!(address.contains("status=ARRIVED"), "{address}");
    assert_eq!(visitor.find("Status").chosen(), "Arrived");
    visitor.press(Role::Link.named("Export CSV")).await;
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    assert_eq!(file.lines().count(), 2, "{file}");
    assert!(file.contains("Arrived"), "{file}");
}

#[tokio::test]
async fn what_somebody_may_not_see_or_nobody_knows_is_said_in_its_place() {
    let (api, _, mut visitor) = nothing_yet("biller").await;
    let mut hidden = visit(1);
    hidden["patientId"] = json!("00000000-0000-4000-8000-000000000999");
    api.answers("GET", APPOINTMENTS, &rows_of(&[visit(0), hidden]));
    visitor.open("/reports").await;
    let rows = table(&visitor);
    assert_eq!(rows[0][1], "Not recorded");
    let not_shown = rows[1][1].clone();
    assert_eq!(
        rows[1][2], not_shown,
        "neither is the clinician among the answers"
    );
    assert!(
        !not_shown.is_empty() && !not_shown.contains("0000"),
        "{not_shown}"
    );
    assert_eq!(rows[1][7], "Not captured");

    visitor.press(Role::Link.named("Export CSV")).await;
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    let names = file
        .lines()
        .skip(1)
        .map(|line| line.split(',').nth(2).unwrap());
    let names: Vec<_> = names.collect();
    assert_eq!(
        names,
        ["Not recorded", &not_shown],
        "the file says the same"
    );
}

/// The API leaves out what is in closed charts and does not say which visits those are. "Not captured" would send somebody
/// after a charge that is there.
#[tokio::test]
async fn a_visit_that_may_be_in_a_closed_chart_is_not_said_to_have_no_charge() {
    let (api, _, mut visitor) = nothing_yet("biller").await;
    let mut nobody_came = visit(1);
    nobody_came["status"] = json!("NOSHOW");
    api.answers("GET", APPOINTMENTS, &rows_of(&[visit(0), nobody_came]));
    let mut encounters = rows_of(&[]);
    encounters["leftOut"] = json!(1);
    api.answers("GET", ENCOUNTERS, &encounters);
    visitor.open("/reports").await;
    let asked = api.took("GET", ENCOUNTERS).address;
    assert!(asked.contains("leaveOutClosed=true"), "{asked}");
    let rows = table(&visitor);
    assert_eq!(rows[0][6..], ["Not shown", "Not shown"]);
    assert_eq!(rows[1][7], "Not captured");
    visitor.sees("What 1 of these visits has brought in is not shown and not in the total");
    visitor.sees("so can everybody who works at a site where the patient is booked or was within the last year");

    visitor.press(Role::Link.named("Export CSV")).await;
    let file = String::from_utf8(visitor.file().unwrap().to_vec()).unwrap();
    let ends: Vec<_> = file.lines().skip(1).map(str::to_owned).collect();
    assert!(ends[0].ends_with(",15,,Not shown"), "{file}");
    assert!(ends[1].ends_with(",15,0.00,Not captured"), "{file}");

    // When none is closed, a visit that nobody charged for is one.
    encounters["leftOut"] = json!(0);
    api.answers("GET", ENCOUNTERS, &encounters);
    visitor.open("/reports").await;
    assert_eq!(table(&visitor)[0][7], "Not captured");
    visitor.does_not_see("not in the total");
}

#[tokio::test]
async fn the_latest_claim_counts_and_a_void_one_does_not() {
    let (api, _, mut visitor) = nothing_yet("biller").await;
    api.answers("GET", APPOINTMENTS, &rows_of(&[visit(0), visit(1)]));
    let encounter = |number: usize| {
        json!({
            "id": format!("00000000-0000-4000-8000-{:012}", 700 + number),
            "patientId": "00000000-0000-4000-8000-000000000001",
            "facilityId": "00000000-0000-4000-8000-00000000a001",
            "appointmentId": format!("00000000-0000-4000-8000-{number:012}"),
        })
    };
    let practice = practice().await;
    // What the API really says of a visit and of a claim, about other ones.
    let real = async |list: &str| {
        let person = practice.demo.signed_in_as("admin");
        let rows: Value = person.get(list).await.json().unwrap();
        rows["data"][0].clone()
    };
    let changed = |mut row: Value, different: Value| {
        for (name, value) in different.as_object().unwrap() {
            row[name] = value.clone();
        }
        row
    };
    let visits = [
        changed(real(ENCOUNTERS).await, encounter(0)),
        changed(real(ENCOUNTERS).await, encounter(1)),
    ];
    api.answers("GET", ENCOUNTERS, &rows_of(&visits));
    let claim = real(CLAIMS).await;
    let claim = |status: &str, created: &str| {
        let different = json!({
            "encounterId": visits[0]["id"],
            "status": status,
            "createdAt": format!("2026-08-{created}T09:00:00.000Z"),
        });
        changed(claim.clone(), different)
    };
    let claims = [
        claim("DENIED", "11"),
        claim("SUBMITTED", "12"),
        claim("VOID", "13"),
    ];
    api.answers("GET", CLAIMS, &rows_of(&claims));
    let charge = real(CHARGES).await;
    let charge = |cents: i32, status: &str| {
        let different = json!({
            "encounterId": visits[1]["id"],
            "status": status,
            "totalPriceCents": cents,
        });
        changed(charge.clone(), different)
    };
    let charges = [
        charge(12_050, "OPEN"),
        charge(1_005, "OPEN"),
        charge(99_900, "VOIDED"),
    ];
    api.answers("GET", CHARGES, &rows_of(&charges));

    visitor.open("/reports").await;
    let rows = table(&visitor);
    assert_eq!(rows[0][7], "Submitted");
    assert_eq!(
        rows[1][7], "Captured",
        "it was charged for, and no claim is made yet"
    );
    assert!(rows[1][6].starts_with(&spoken(13_055)), "{:?}", rows[1]);
    visitor.sees("2 visits, 30 minutes, $130.55");
}

/// With every claim since then, a report about a week of last year would take as long as one about the year.
#[tokio::test]
async fn the_claims_of_these_visits_are_asked_for_and_no_others() {
    let (api, _, mut visitor) = nothing_yet("biller").await;
    let claims = || {
        let asked = api.asked().into_iter().map(|asked| asked.address);
        let claims = asked.filter(|address| address.starts_with(CLAIMS));
        claims.collect::<Vec<_>>()
    };
    // The dashboard on the same page asks for claims as well, whatever visits there are.
    visitor.open("/reports").await;
    let for_the_dashboard = claims();
    let practice = practice().await;
    let person = practice.demo.signed_in_as("admin");
    let rows: Value = person.get(ENCOUNTERS).await.json().unwrap();
    let ids: Vec<_> = (0..101)
        .map(|number| format!("00000000-0000-4000-8000-{number:012}"))
        .collect();
    let visits = ids.iter().map(|id| {
        let mut visit = rows["data"][0].clone();
        visit["id"] = json!(id);
        visit
    });
    api.answers("GET", ENCOUNTERS, &rows_of(&visits.collect::<Vec<_>>()));
    visitor.open("/reports").await;
    let mut asked = claims();
    asked.retain(|address| !for_the_dashboard.contains(address));
    assert_eq!(asked.len(), 2, "{asked:?}");
    for id in ids {
        let times = asked.iter().filter(|address| address.contains(&id)).count();
        assert_eq!(times, 1, "{id}");
    }
}

#[tokio::test]
async fn a_report_without_an_answer_keeps_the_filters_and_can_be_asked_for_again() {
    let practice = practice().await;
    practice.api.is_silent("GET", PATIENTS);
    let mut visitor = practice
        .at("admin", "/reports?from=2026-08-11&to=2026-08-12")
        .await;
    visitor
        .find(Role::Alert)
        .says("so the visits report did not load");
    assert_eq!(visitor.find("From").value(), "2026-08-11");
    visitor.does_not_see("No visits match");
    visitor.find(Role::Link.named("Try again"));

    // A file with half of it would look whole, so there is none.
    visitor.open("/reports/visits.csv").await;
    assert_ne!(visitor.status(), 200);
    assert!(visitor.file().is_none());
}

#[tokio::test]
async fn without_the_names_of_the_staff_there_is_no_report() {
    let practice = practice().await;
    practice
        .api
        .says("GET", USERS, 500, &problem(500, "Broken."));
    let visitor = practice.at("admin", "/reports").await;
    assert_ne!(visitor.status(), 200);
    visitor.sees("The server could not answer");
}
