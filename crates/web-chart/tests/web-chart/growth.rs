//! Where a child stands among others of the same age.

use openrunic_app_core::testing::Role;
use serde_json::json;

use crate::support::{at, practice, region};

const WEIGHT: &str = "29463-7";

#[tokio::test]
async fn a_baby_is_on_the_growth_charts_and_is_measured_lying_down() {
    let practice = practice().await;
    let born = json!({ "birthDate": "2025-08-12", "sexAtBirth": "FEMALE" });
    let baby = practice.newcomer(born).await;
    practice
        .reading(
            baby,
            WEIGHT,
            7.3,
            json!({ "effectiveAt": "2026-02-12T09:00:00.000Z" }),
        )
        .await;
    practice
        .reading(
            baby,
            WEIGHT,
            8.9,
            json!({ "effectiveAt": "2026-08-12T09:00:00.000Z" }),
        )
        .await;
    let mut visitor = practice.clinician(&at(baby, "?tab=vitals")).await;
    visitor.sees("12 mo, born 12 Aug 2025, female");
    visitor.find(
        Role::Image.named(
            "Weight for age, drawn on percentile lines. The table below has the same values.",
        ),
    );
    visitor.sees("In kg, by age in months.");
    let rows = visitor
        .find(Role::Table.named("Weight for age, most recent first"))
        .rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0][0].as_str(), rows[0][2].as_str()),
        ("12 Aug 2026", "8.9 kg")
    );
    assert_eq!(
        (rows[1][0].as_str(), rows[1][2].as_str()),
        ("12 Feb 2026", "7.3 kg")
    );
    let percentile: f64 = rows[0][3].parse().unwrap();
    // Half of the girls of one year weigh less than 9 kg, give or take.
    assert!((25.0..75.0).contains(&percentile), "{rows:?}");
    visitor.open(&at(baby, "/vitals/new")).await;
    visitor.find(Role::TextBox.named("Length, lying down"));
    visitor.find(Role::TextBox.named("Head circumference"));
    visitor.finds_no(Role::TextBox.named("Height, standing"));
}

#[tokio::test]
async fn a_child_of_two_is_measured_either_way_and_older_ones_are_drawn_by_years() {
    let practice = practice().await;
    let two = practice
        .newcomer(json!({ "birthDate": "2024-05-12", "sexAtBirth": "MALE" }))
        .await;
    let visitor = practice.clinician(&at(two, "/vitals/new")).await;
    visitor.find(Role::TextBox.named("Length, lying down"));
    visitor.find(Role::TextBox.named("Height, standing"));
    let eight = json!({ "mrn": "OR-900002", "birthDate": "2018-05-12", "sexAtBirth": "MALE" });
    let eight = practice.newcomer(eight).await;
    practice.reading(eight, WEIGHT, 26.0, json!({})).await;
    let visitor = practice.clinician(&at(eight, "?tab=vitals")).await;
    visitor.sees("In kg, by age in years.");
}

#[tokio::test]
async fn a_weight_that_is_on_no_chart_says_why() {
    let practice = practice().await;
    let child = practice
        .newcomer(json!({ "birthDate": "2020-05-12", "sexAtBirth": "MALE" }))
        .await;
    practice
        .reading(child, WEIGHT, 3.0, json!({ "unit": "[stone_av]" }))
        .await;
    practice
        .reading(
            child,
            "8867-4",
            90.0,
            json!({ "unit": "/min", "display": "Heart rate" }),
        )
        .await;
    let visitor = practice.clinician(&at(child, "?tab=vitals")).await;
    visitor.finds_no(Role::Image);
    let left_out = region(&visitor, "Measured, and on no growth chart");
    assert!(
        left_out.contains("Body weight The reading is in [stone_av], and the chart is in kg."),
        "{left_out}"
    );
    // Nobody looks for a pulse on a growth chart.
    assert!(!left_out.contains("Heart rate"), "{left_out}");
}

#[tokio::test]
async fn a_child_whose_sex_nobody_has_noted_is_on_no_chart_and_that_is_said() {
    let practice = practice().await;
    let child = practice
        .newcomer(json!({ "birthDate": "2020-05-12", "sexAtBirth": "UNKNOWN" }))
        .await;
    practice.reading(child, WEIGHT, 21.0, json!({})).await;
    let visitor = practice.clinician(&at(child, "?tab=vitals")).await;
    visitor.finds_no(Role::Image);
    // The weight itself is there all the same.
    visitor.sees("21 kg");
    visitor.sees("That request was refused");
}

/// Their age stopped, however long ago that was.
#[tokio::test]
async fn somebody_who_died_as_a_child_stays_on_the_growth_charts() {
    let practice = practice().await;
    let died = json!({ "birthDate": "2001-05-12", "deceasedAt": "2008-03-02T00:00:00.000Z" });
    let child = practice.newcomer(died).await;
    let weighed = json!({ "effectiveAt": "2007-05-12T09:00:00.000Z" });
    practice.reading(child, WEIGHT, 21.0, weighed).await;
    let visitor = practice.clinician(&at(child, "?tab=vitals")).await;
    visitor.find(Role::Table.named("Weight for age, most recent first"));
}

#[tokio::test]
async fn a_grown_up_is_on_no_growth_chart() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice.reading(patient, WEIGHT, 62.5, json!({})).await;
    let visitor = practice.clinician(&at(patient, "?tab=vitals")).await;
    visitor.does_not_see("for age");
    let asked = practice.api.asked();
    let growth = openrunic_api_clinical::path::growth(patient);
    assert!(
        !asked.iter().any(|asked| asked.address == growth),
        "{asked:?}"
    );
}
