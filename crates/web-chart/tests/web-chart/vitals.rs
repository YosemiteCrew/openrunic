//! What was measured: the section, and what can be written into it.

use openrunic_api_clinical::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::Observation;
use openrunic_database::tables::clinical::ObservationStatus;
use serde_json::json;
use uuid::Uuid;

use crate::support::{Practice, at, practice, with};

const WEIGHT: &str = "29463-7";

async fn kept(practice: &Practice, patient: Uuid) -> Vec<Observation> {
    practice
        .demo
        .rows::<Observation>(&Filter::default().is("patientId", patient))
        .await
        .unwrap()
}

fn rows(visitor: &Visitor) -> Vec<String> {
    let rows = visitor
        .find(Role::Table.named("Vital signs, most recent first"))
        .rows();
    rows.iter().map(|row| row[..3].join(" | ")).collect()
}

fn mistake(visitor: &Visitor, name: &str) -> String {
    visitor.find(name).mistake().unwrap_or_default()
}

#[tokio::test]
async fn a_value_never_stands_without_its_unit_or_without_its_day() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    practice.reading(patient, WEIGHT, 62.5, json!({})).await;
    practice
        .reading(
            patient,
            WEIGHT,
            137.0,
            json!({ "unit": null, "effectiveAt": "2026-08-02T09:00:00.000Z" }),
        )
        .await;
    let wrong = json!({ "status": "ENTERED_IN_ERROR", "effectiveAt": "2026-08-03T09:00:00.000Z" });
    practice.reading(patient, WEIGHT, 625.0, wrong).await;
    let visitor = practice.clinician(&at(patient, "?tab=vitals")).await;
    assert_eq!(
        rows(&visitor),
        [
            "3 Aug 2026, 09:00 | Body weight Entered in error | 625 kg",
            "2 Aug 2026, 09:00 | Body weight | 137 (unit not recorded)",
            "1 Aug 2026, 09:00 | Body weight | 62.5 kg",
        ]
    );
    // The latest value is the last that holds.
    let latest = visitor.find(Role::Heading.named("Latest values"));
    assert_eq!(latest.name(), "Latest values");
    let panel = visitor.find(Role::TabPanel).text();
    let before_the_table = panel
        .split("Vital signs, most recent first")
        .next()
        .unwrap();
    assert!(before_the_table.contains("137"), "{panel}");
    assert!(!before_the_table.contains("625"), "{panel}");
}

/// A device that sends its values says of some of them that they cannot wait. The portal of the patient says it too.
#[tokio::test]
async fn what_a_program_has_marked_is_said() {
    let practice = practice().await;
    for (number, (value, different, said)) in [
        (
            84.0,
            json!({ "interpretationCode": "LL" }),
            "Critical value",
        ),
        (
            84.0,
            json!({ "interpretationCode": "L" }),
            "Flagged as abnormal",
        ),
        (84.0, json!({}), "No range recorded"),
        (
            96.0,
            json!({ "referenceLow": 92, "interpretationCode": "L" }),
            "In range, Flagged as abnormal",
        ),
        (
            96.0,
            json!({ "referenceLow": 92, "interpretationCode": "N" }),
            "In range",
        ),
        (
            84.0,
            json!({ "referenceLow": 92, "interpretationCode": "L" }),
            "Below range",
        ),
        // The device says that it was less than this, and nobody knows how much less.
        (
            96.0,
            json!({ "referenceLow": 92, "valueText": "<96" }),
            "Not known to be in range",
        ),
        (
            92.0,
            json!({ "referenceLow": 92, "valueText": "<92%" }),
            "Below range",
        ),
        (
            96.0,
            json!({ "referenceLow": 92, "valueText": "<96", "interpretationCode": "N" }),
            "In range",
        ),
        (
            96.0,
            json!({ "referenceLow": 92, "interpretationCode": "<" }),
            "Not known to be in range",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let patient = practice
            .newcomer(json!({ "mrn": format!("OR-90001{number}") }))
            .await;
        let saturation = with(
            json!({ "display": "Oxygen saturation", "unit": "%" }),
            different,
        );
        practice
            .reading(patient, "59408-5", value, saturation)
            .await;
        let visitor = practice.clinician(&at(patient, "?tab=vitals")).await;
        let panel = visitor.find(Role::TabPanel).text();
        let latest = panel
            .split("Vital signs, most recent first")
            .next()
            .unwrap();
        assert!(
            latest.contains(&format!("%{said}1 Aug 2026")),
            "{said}: {latest}"
        );
    }
}

#[tokio::test]
async fn an_answer_is_a_word_unless_something_was_measured() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    for (day, different) in [
        ("01", json!({ "valueNumber": null, "valueBoolean": true })),
        ("02", json!({ "valueNumber": null, "valueBoolean": false })),
        ("03", json!({ "valueBoolean": true })),
        (
            "04",
            json!({ "valueNumber": null, "valueText": "Refused", "valueBoolean": false }),
        ),
    ] {
        let at = json!({ "unit": null, "effectiveAt": format!("2026-08-{day}T09:00:00.000Z") });
        practice
            .reading(patient, WEIGHT, 62.5, with(different, at))
            .await;
    }
    let visitor = practice.clinician(&at(patient, "?tab=vitals")).await;
    let rows = rows(&visitor);
    let said: Vec<_> = rows
        .iter()
        .map(|row| row.rsplit(" | ").next().unwrap())
        .collect();
    assert_eq!(said, ["Refused", "62.5 (unit not recorded)", "No", "Yes"]);
}

#[tokio::test]
async fn everything_that_was_measured_at_one_moment_is_recorded_together() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/vitals/new")).await;
    assert_eq!(visitor.find("Day").value(), "2026-08-12");
    assert_eq!(visitor.find("Time").value(), "10:20");
    // Nobody lays a grown-up on a table to see how long they are.
    visitor.finds_no(Role::TextBox.named("Length, lying down"));
    visitor.finds_no(Role::TextBox.named("Head circumference"));
    visitor.fill("Time", "09:45");
    visitor.fill("Systolic blood pressure", "128");
    visitor.fill("Diastolic blood pressure", " 82 ");
    visitor.fill("Weight", "62.5");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.address(), at(patient, "?tab=vitals"));
    visitor.sees("Vital signs recorded");
    let mut kept = kept(&practice, patient).await;
    kept.sort_by(|one, other| one.code.cmp(&other.code));
    let kept: Vec<_> = kept
        .iter()
        .map(|one| (one.code.as_str(), one.value_number, one.unit.as_deref()))
        .collect();
    assert_eq!(
        kept,
        [
            ("29463-7", Some(62.5), Some("kg")),
            ("8462-4", Some(82.0), Some("mm[Hg]")),
            ("8480-6", Some(128.0), Some("mm[Hg]")),
        ]
    );
    let rows = rows(&visitor);
    assert!(
        rows.iter()
            .any(|row| row == "12 Aug 2026, 09:45 | Body weight | 62.5 kg"),
        "{rows:?}"
    );
}

#[tokio::test]
async fn a_slip_of_the_pen_is_caught() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/vitals/new")).await;
    visitor.press(Role::Button.named("Record")).await;
    visitor.find(Role::Alert).says("Write at least one value.");
    visitor.fill("Day", "");
    visitor.fill("Time", "");
    visitor.fill("Temperature", "98.6");
    visitor.fill("Height, standing", "1.72");
    visitor.fill("Weight", "6e1");
    visitor.fill("Systolic blood pressure", "80");
    visitor.fill("Diastolic blood pressure", "120");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(visitor.status(), 422);
    assert_eq!(
        mistake(&visitor, "Day"),
        "Write the day on which this was measured."
    );
    assert!(mistake(&visitor, "Temperature").starts_with("This has to be between"));
    assert!(mistake(&visitor, "Height, standing").starts_with("This has to be between"));
    assert!(mistake(&visitor, "Weight").starts_with("Write a number"));
    assert_eq!(
        mistake(&visitor, "Diastolic blood pressure"),
        "The diastolic pressure has to be below the systolic one."
    );
    visitor.fill("Day", "2026-08-12");
    visitor.fill("Time", "10:21");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(mistake(&visitor, "Time"), "This has not come yet.");
    assert!(kept(&practice, patient).await.is_empty());
}

#[tokio::test]
async fn when_only_some_of_it_was_recorded_the_rest_stays_in_the_form() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/vitals/new")).await;
    visitor.fill("Pulse", "68");
    visitor.press(Role::Button.named("Record")).await;
    visitor.open(&at(patient, "/vitals/new")).await;
    visitor.fill("Pulse", "68");
    visitor.fill("Weight", "62.5");
    practice.api.says(
        "POST",
        path::OBSERVATIONS,
        503,
        &json!({ "title": "Unavailable" }),
    );
    visitor.press(Role::Button.named("Record")).await;
    // The pulse was on the chart for this moment, and nobody can say that of the weight.
    visitor.sees("Some of it is on the chart");
    visitor.sees("Recorded: Heart rate 68 /min.");
    assert_eq!(visitor.find("Pulse").value(), "");
    assert_eq!(visitor.find("Weight").value(), "62.5");
    assert_eq!(kept(&practice, patient).await.len(), 1);
}

#[tokio::test]
async fn a_form_that_is_sent_twice_records_everything_once() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut visitor = practice.clinician(&at(patient, "/vitals/new")).await;
    let mut again = practice.clinician(&at(patient, "/vitals/new")).await;
    for visitor in [&mut visitor, &mut again] {
        visitor.fill("Weight", "62.5");
        visitor.press(Role::Button.named("Record")).await;
        visitor.sees("Vital signs recorded");
    }
    assert_eq!(kept(&practice, patient).await.len(), 1);
    // Another value for the same moment is not the same form.
    again.open(&at(patient, "/vitals/new")).await;
    again.fill("Weight", "65.2");
    again.press(Role::Button.named("Record")).await;
    assert_eq!(
        mistake(&again, "Weight"),
        "The chart has 62.5 kg for this moment already. Change that entry instead."
    );
    assert_eq!(kept(&practice, patient).await.len(), 1);
}

#[tokio::test]
async fn a_value_is_corrected_in_the_unit_that_it_has() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let weight = practice
        .reading(patient, WEIGHT, 137.0, json!({ "unit": "[lb_av]" }))
        .await;
    let mut visitor = practice.clinician(&at(patient, "?tab=vitals")).await;
    visitor
        .press(Role::Link.named("Change Body weight, 1 Aug 2026, 09:00"))
        .await;
    assert_eq!(visitor.address(), at(patient, &format!("/vitals/{weight}")));
    let value = visitor.find(Role::TextBox.named("Value"));
    assert_eq!(value.value(), "137");
    visitor.fill(Role::TextBox.named("Value"), "173");
    visitor.press(Role::Button.named("Save")).await;
    visitor.sees("Body weight 173 lb: Corrected.");
    let kept = &kept(&practice, patient).await[0];
    assert_eq!(
        (kept.value_number, kept.unit.as_deref()),
        (Some(173.0), Some("[lb_av]"))
    );
    assert_eq!(kept.status, ObservationStatus::Corrected);
}

#[tokio::test]
async fn a_value_that_was_written_down_by_mistake_is_taken_back() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let weight = practice.reading(patient, WEIGHT, 625.0, json!({})).await;
    let mut visitor = practice
        .clinician(&at(patient, &format!("/vitals/{weight}")))
        .await;
    visitor.tick("Entered in error");
    visitor.press(Role::Button.named("Save")).await;
    assert_eq!(visitor.address(), at(patient, "?tab=vitals"));
    assert_eq!(
        kept(&practice, patient).await[0].status,
        ObservationStatus::EnteredInError
    );
    visitor.finds_no(Role::Heading.named("Latest values"));
}

#[tokio::test]
async fn what_a_lab_has_measured_is_no_vital_sign_and_is_not_changed_here() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let glucose = practice
        .reading(
            patient,
            "2345-7",
            5.1,
            json!({ "category": "LABORATORY", "unit": "mmol/L" }),
        )
        .await;
    let visitor = practice
        .clinician(&at(patient, &format!("/vitals/{glucose}")))
        .await;
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn a_value_in_another_unit_is_another_value() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let pounds = json!({ "unit": "[lb_av]", "effectiveAt": "2026-08-12T10:20:00.000Z" });
    practice.reading(patient, WEIGHT, 137.0, pounds).await;
    let mut visitor = practice.clinician(&at(patient, "/vitals/new")).await;
    visitor.fill("Weight", "137");
    visitor.press(Role::Button.named("Record")).await;
    assert_eq!(
        mistake(&visitor, "Weight"),
        "The chart has 137 lb for this moment already. Change that entry instead."
    );
}
