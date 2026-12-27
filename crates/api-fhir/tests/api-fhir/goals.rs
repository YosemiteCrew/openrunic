//! What a patient wants to get to.

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{care::Goal, registration::Patient},
};
use serde_json::{Value, json};

use crate::support::{complaints, demo, found, get, ids};

/// A goal of the first patient.
async fn goal(demo: &Demo, changes: Value) -> String {
    let patient: Patient = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let mut row = json!({
        "patientId": patient.id,
        "lifecycleStatus": "ACTIVE",
        "description": "Walk to the shop",
    });
    let columns = row.as_object_mut().unwrap();
    columns.extend(changes.as_object().unwrap().clone());
    demo.insert::<Goal>(&row).await.unwrap().id.to_string()
}

const STATES: [(&str, &str); 9] = [
    ("PROPOSED", "proposed"),
    ("PLANNED", "planned"),
    ("ACCEPTED", "accepted"),
    ("ACTIVE", "active"),
    ("ON_HOLD", "on-hold"),
    ("COMPLETED", "completed"),
    ("CANCELLED", "cancelled"),
    ("ENTERED_IN_ERROR", "entered-in-error"),
    ("REJECTED", "rejected"),
];

#[tokio::test]
async fn a_code_finds_the_goals_that_are_at_that_point_of_their_life() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let mut goals = Vec::new();
    for (state, code) in STATES {
        goals.push((code, goal(&demo, json!({ "lifecycleStatus": state })).await));
    }
    for (code, id) in &goals {
        let page = get(&clinician, &format!("/fhir/Goal?lifecycle-status={code}")).await;
        assert_eq!(ids(&page), [id.as_str()], "{code}");
        assert_eq!(found(&page)[0]["lifecycleStatus"], *code);
    }
    let unknown = "invalid at lifecycle-status: not a value from the resource status value set";
    for (query, expected) in [
        ("lifecycle-status=ACTIVE", unknown),
        ("lifecycle-status=improving", unknown),
        // FHIR has it for other resources, and a program that is used to those would try it.
        (
            "status=active",
            "not-supported at status: not a supported search parameter",
        ),
    ] {
        let answer = clinician.get(&format!("/fhir/Goal?{query}")).await;
        assert_eq!(answer.status, 400, "{query}");
        assert_eq!(complaints(&answer), [expected]);
    }
}

/// What has no day is in none of these searches, and first where all of them are.
#[tokio::test]
async fn a_goal_is_found_by_the_day_it_is_meant_to_be_reached() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let after = goal(&demo, json!({ "dueDate": "2026-09-02" })).await;
    let before = goal(&demo, json!({ "dueDate": "2026-08-31" })).await;
    let on_time = goal(&demo, json!({ "dueDate": "2026-09-01" })).await;
    let some_time = goal(&demo, json!({ "dueDate": null })).await;
    for (query, expected) in [
        ("", vec![&some_time, &before, &on_time, &after]),
        ("?target-date=2026-09-01", vec![&on_time]),
        ("?target-date=eq2026-09-01", vec![&on_time]),
        ("?target-date=lt2026-09-01", vec![&before]),
        ("?target-date=le2026-09-01", vec![&before, &on_time]),
        ("?target-date=ge2026-09-01", vec![&on_time, &after]),
        ("?target-date=gt2026-09-01", vec![&after]),
    ] {
        let page = get(&clinician, &format!("/fhir/Goal{query}")).await;
        assert_eq!(ids(&page).iter().collect::<Vec<_>>(), expected, "{query}");
    }
}

/// A program that expects a number and gets a text counts it as none.
#[tokio::test]
async fn a_goal_says_what_counts_as_reached_in_numbers() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let measure = json!({ "targetMeasureCode": "4548-4", "targetUnit": "%" });
    let with = |numbers: Value| {
        let mut row = measure.clone();
        let columns = row.as_object_mut().unwrap();
        columns.extend(numbers.as_object().unwrap().clone());
        row
    };
    let number = goal(&demo, with(json!({ "targetValue": 6.5 }))).await;
    let between = goal(&demo, with(json!({ "targetLow": 6, "targetHigh": 7.25 }))).await;
    let target =
        async |id: &str| get(&clinician, &format!("/fhir/Goal/{id}")).await["target"][0].clone();
    let number = target(&number).await;
    assert_eq!(number["detailQuantity"]["value"], 6.5);
    assert_eq!(number["detailRange"], Value::Null);
    let between = target(&between).await;
    assert_eq!(between["detailRange"]["low"]["value"], 6);
    assert_eq!(between["detailRange"]["high"]["value"], 7.25);
    assert_eq!(between["detailQuantity"], Value::Null);
}
