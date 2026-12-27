//! The summary: today, what happened last, and what is true now.

use openrunic_app_core::testing::Role;
use openrunic_database::tables::orders::{DiagnosticReport, ResultObservation};
use serde_json::json;
use uuid::Uuid;

use crate::support::{Practice, at, practice, with};

async fn result(
    practice: &Practice,
    patient: Uuid,
    name: &str,
    at: &str,
    different: serde_json::Value,
) {
    let report = json!({
        "patientId": patient,
        "status": "FINAL",
        "category": "LAB",
        "code": "718-7",
        "codeSystem": "http://loinc.org",
        "display": name,
        "effectiveAt": at,
        "issuedAt": at,
    });
    let report = practice
        .demo
        .insert::<DiagnosticReport>(&report)
        .await
        .unwrap();
    let row = json!({
        "patientId": patient,
        "diagnosticReportId": report.id,
        "status": "FINAL",
        "sequence": 1,
        "code": "718-7",
        "codeSystem": "http://loinc.org",
        "display": name,
        "valueNumber": 11.2,
        "unit": "g/dL",
        "effectiveAt": at,
    });
    practice
        .demo
        .insert::<ResultObservation>(&with(row, different))
        .await
        .unwrap();
}

#[tokio::test]
async fn today_is_told_in_words() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let reason = json!({ "status": "ARRIVED", "reasonText": "Blood pressure review" });
    practice
        .appointment(patient, "2026-08-12T11:20:00.000Z", reason)
        .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let panel = visitor.find(Role::TabPanel);
    panel.says("Arrived");
    panel.says("11:20, follow-up, 15 minutes, blood pressure review");
    // Nobody has come yet, so there is no note about it.
    visitor.finds_no(Role::Link.named("Open the visit note"));
}

#[tokio::test]
async fn every_state_of_an_appointment_is_a_word() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let states = [
        ("PROPOSED", "Proposed"),
        ("PENDING", "Pending"),
        ("BOOKED", "Booked"),
        ("ARRIVED", "Arrived"),
        ("CHECKED_IN", "Checked in"),
        ("ROOMED", "Roomed"),
        ("IN_PROGRESS", "In progress"),
        ("CHECKED_OUT", "Checked out"),
        ("FULFILLED", "Fulfilled"),
        ("CANCELLED", "Cancelled"),
        ("NOSHOW", "No show"),
        ("ENTERED_IN_ERROR", "Entered in error"),
    ];
    for (hour, (status, _)) in states.iter().enumerate() {
        let start = format!("2026-08-12T{:02}:00:00.000Z", hour + 7);
        practice
            .appointment(patient, &start, json!({ "status": status }))
            .await;
    }
    let visitor = practice.clinician(&at(patient, "")).await;
    let panel = visitor.find(Role::TabPanel);
    for (status, words) in states {
        panel.says(words);
        assert!(
            status.len() < 4 || !panel.text().contains(status),
            "{}",
            panel.text()
        );
    }
}

#[tokio::test]
async fn whoever_came_without_an_appointment_was_here_today_as_well() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let called_off = json!({ "status": "CANCELLED", "reasonText": "Headache" });
    practice
        .appointment(patient, "2026-08-12T08:00:00.000Z", called_off)
        .await;
    let (_, note) = practice
        .visit(patient, "2026-08-12T09:15:00.000Z", Some("DRAFT"))
        .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let panel = visitor.find(Role::TabPanel);
    panel.says("08:00, follow-up, 15 minutes, headache");
    panel.says("09:15, office visit, cough for a week");
    let link = visitor.find(Role::Link.named("Open the visit note"));
    assert_eq!(
        link.attribute("href"),
        Some(format!("/encounters/{}", note.unwrap()).as_str())
    );
}

#[tokio::test]
async fn a_day_without_a_visit_names_the_last_one() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice.problem(patient, "Migraine", json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "")).await;
    visitor.find(Role::TabPanel).says("never");
    practice
        .visit(patient, "2026-07-30T09:00:00.000Z", None)
        .await;
    visitor.reload().await;
    let panel = visitor.find(Role::TabPanel);
    panel.says("30 Jul 2026");
    assert!(!panel.text().contains("never"), "{}", panel.text());
}

#[tokio::test]
async fn an_empty_card_names_what_is_missing() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice.allergy(patient, "Latex", json!({})).await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let panel = visitor.find(Role::TabPanel);
    for card in [
        "Recent visits",
        "Recent results",
        "Active problems",
        "Current medications",
    ] {
        visitor.find(Role::Heading.named(card));
    }
    let empty = panel.text();
    for words in ["visits", "results", "problems", "medications"] {
        assert!(
            empty.to_lowercase().matches(words).count() >= 2,
            "{words} in {empty}"
        );
    }
}

#[tokio::test]
async fn a_result_says_its_unit_and_whether_it_is_normal() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let below = json!({ "referenceLow": 12, "referenceHigh": 15.5, "abnormalFlag": "ABNORMAL" });
    result(
        &practice,
        patient,
        "Haemoglobin",
        "2026-08-01T09:00:00.000Z",
        below,
    )
    .await;
    result(
        &practice,
        patient,
        "Potassium",
        "2026-08-02T09:00:00.000Z",
        json!({ "valueNumber": 4.1, "unit": "mmol/L" }),
    )
    .await;
    let critical = json!({ "abnormalFlag": "CRITICAL", "valueNumber": 1.9, "unit": null });
    result(
        &practice,
        patient,
        "Troponin",
        "2026-08-03T09:00:00.000Z",
        critical,
    )
    .await;
    result(
        &practice,
        patient,
        "Oldest",
        "2026-07-03T09:00:00.000Z",
        json!({}),
    )
    .await;
    let visitor = practice.clinician(&at(patient, "")).await;
    let panel = visitor.find(Role::TabPanel);
    panel.says("11.2");
    panel.says("Below range");
    // Nobody knows what is normal here, so nothing is claimed.
    panel.says("No range");
    // What the lab has marked is said without any limits, and a number without its unit says that.
    panel.says("Critical value");
    panel.says("(unit not recorded)");
    // Three stand there, the newest.
    assert!(!panel.text().contains("Oldest"), "{}", panel.text());
}

#[tokio::test]
async fn a_result_that_was_taken_back_is_not_among_the_latest() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    result(
        &practice,
        patient,
        "Haemoglobin",
        "2026-08-01T09:00:00.000Z",
        json!({}),
    )
    .await;
    let wrong = json!({
        "patientId": patient,
        "status": "ENTERED_IN_ERROR",
        "category": "LAB",
        "code": "2823-3",
        "codeSystem": "http://loinc.org",
        "display": "Potassium",
        "effectiveAt": "2026-08-10T09:00:00.000Z",
    });
    practice
        .demo
        .insert::<DiagnosticReport>(&wrong)
        .await
        .unwrap();
    let mut visitor = practice.clinician(&at(patient, "")).await;
    assert!(!visitor.find(Role::TabPanel).text().contains("Potassium"));
    visitor.open(&at(patient, "?tab=results")).await;
    let table = visitor.find(Role::Table.named("Results, most recent first"));
    let taken_back = &table.rows()[0];
    assert_eq!(taken_back[0], "PotassiumEntered in error");
}

#[tokio::test]
async fn whoever_is_expected_today_is_there_without_the_visits() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice
        .appointment(patient, "2026-08-12T14:00:00.000Z", json!({}))
        .await;
    practice
        .api
        .is_silent("GET", openrunic_api_clinical::path::ENCOUNTERS);
    let visitor = practice.clinician(&at(patient, "")).await;
    visitor.sees("14:00, follow-up, 15 minutes, no reason recorded");
    visitor.does_not_see("No visit today");
    // Whether they have been here nobody knows, and that is said beside it.
    visitor
        .find(Role::TabPanel)
        .says("the visits of this patient did not load");
}
