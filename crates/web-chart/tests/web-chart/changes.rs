//! What becomes of a change when somebody else was faster, or when there is nothing to change.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::clinical::{AllergyIntolerance, Immunization};
use serde_json::json;
use uuid::Uuid;

use crate::support::{Practice, at, practice};

const CHANGED: &str = "Somebody has changed this entry since you opened it.";

/// A chart with one entry of each kind, and the address of each.
async fn one_of_each(practice: &Practice) -> [String; 5] {
    let patient = practice.newcomer(json!({})).await;
    let allergy = practice
        .allergy(patient, "Latex", json!({ "note": "Told by himself" }))
        .await;
    let problem = practice
        .problem(patient, "Asthma", json!({ "note": "Told by himself" }))
        .await;
    let medicine = practice
        .medicine(patient, "Metformin", json!({ "note": "Told by himself" }))
        .await;
    let vaccine = json!({
        "patientId": patient, "status": "COMPLETED", "cvxCode": "150", "display": "Influenza",
        "administeredAt": "2025-10-14T00:00:00.000Z", "lotNumber": "LOT-7",
    });
    let vaccine = practice
        .demo
        .insert::<Immunization>(&vaccine)
        .await
        .unwrap()
        .id;
    let weight = practice.reading(patient, "29463-7", 62.0, json!({})).await;
    [
        at(patient, &format!("/allergies/{allergy}")),
        at(patient, &format!("/problems/{problem}")),
        at(patient, &format!("/medications/{medicine}")),
        at(patient, &format!("/immunisations/{vaccine}")),
        at(patient, &format!("/vitals/{weight}")),
    ]
}

/// The field of each of these forms that has something in it.
const FIELDS: [(&str, &str, &str); 5] = [
    ("Note", "One", "Two"),
    ("Note", "One", "Two"),
    ("Note", "One", "Two"),
    ("Lot", "LOT-8", "LOT-9"),
    ("Value", "63", "64"),
];

async fn save(visitor: &mut Visitor) {
    visitor.press(Role::Button.named("Save")).await;
}

#[tokio::test]
async fn what_somebody_else_has_changed_since_is_never_written_over() {
    let practice = practice().await;
    for (address, (field, first, second)) in one_of_each(&practice).await.iter().zip(FIELDS) {
        let mut one = practice.clinician(address).await;
        let mut other = practice.clinician(address).await;
        one.fill(Role::TextBox.named(field), first);
        save(&mut one).await;
        assert_eq!(one.status(), 200, "{address}");
        other.fill(Role::TextBox.named(field), second);
        save(&mut other).await;
        assert_eq!(other.status(), 422, "{address}");
        other.find(Role::Alert).says(CHANGED);
        // Both are in front of them: what is on the chart by now, and what they were about to write.
        other
            .find(Role::Table.named("On the chart now"))
            .says(first);
        assert_eq!(
            other.find(Role::TextBox.named(field)).value(),
            second,
            "{address}"
        );
        save(&mut other).await;
        assert_eq!(other.status(), 200, "{address}: {}", other.text());
        other.open(address).await;
        assert_eq!(
            other.find(Role::TextBox.named(field)).value(),
            second,
            "{address}"
        );
    }
}

#[tokio::test]
async fn a_form_without_a_change_says_so() {
    let practice = practice().await;
    for address in one_of_each(&practice).await {
        let mut visitor = practice.clinician(&address).await;
        save(&mut visitor).await;
        assert_eq!(visitor.status(), 422, "{address}");
        visitor
            .find(Role::Alert)
            .says("Nothing has been changed yet.");
    }
    let asked = practice.api.asked();
    assert!(
        !asked.iter().any(|asked| asked.method == "PATCH"),
        "{asked:?}"
    );
}

#[tokio::test]
async fn what_is_recorded_can_be_replaced_and_not_emptied() {
    let practice = practice().await;
    for (address, (field, _, _)) in one_of_each(&practice).await.iter().zip(FIELDS) {
        let mut visitor = practice.clinician(address).await;
        visitor.fill(Role::TextBox.named(field), "  ");
        save(&mut visitor).await;
        let mistake = visitor.find(Role::TextBox.named(field)).mistake();
        assert_eq!(
            mistake.as_deref(),
            Some("What is recorded here can be replaced, and not left empty."),
            "{address}"
        );
    }
}

#[tokio::test]
async fn an_entry_of_another_chart_is_not_found_in_this_one() {
    let practice = practice().await;
    let penicillin = practice
        .hers::<AllergyIntolerance>("substanceDisplay", "Penicillin")
        .await;
    let nova = practice.newcomer(json!({})).await;
    let mut visitor = practice
        .clinician(&at(nova, &format!("/allergies/{penicillin}")))
        .await;
    assert_eq!(visitor.status(), 404);
    visitor.does_not_see("Penicillin");
    for address in one_of_each_for(&practice, nova).await {
        visitor
            .open(&address.replace(&nova.to_string(), &practice.tess.to_string()))
            .await;
        assert_eq!(visitor.status(), 404, "{address}");
    }
}

/// The addresses of a chart whose patient is known.
async fn one_of_each_for(practice: &Practice, patient: Uuid) -> [String; 3] {
    let allergy = practice.allergy(patient, "Latex", json!({})).await;
    let problem = practice.problem(patient, "Asthma", json!({})).await;
    let medicine = practice.medicine(patient, "Metformin", json!({})).await;
    [
        at(patient, &format!("/allergies/{allergy}")),
        at(patient, &format!("/problems/{problem}")),
        at(patient, &format!("/medications/{medicine}")),
    ]
}

#[tokio::test]
async fn only_what_is_there_can_have_been_a_mistake() {
    let practice = practice().await;
    for (address, list) in
        one_of_each(&practice).await[1..4]
            .iter()
            .zip(["Certainty", "Status", "Status"])
    {
        let states = |visitor: &Visitor| {
            let states = visitor.find(Role::Combobox.named(list)).all(Role::Option);
            states.iter().map(|state| state.name()).collect::<Vec<_>>()
        };
        let mistake = "Entered in error".to_owned();
        let mut visitor = practice.clinician(address).await;
        assert!(states(&visitor).contains(&mistake), "{address}");
        let (section, _) = address.rsplit_once('/').unwrap();
        visitor.open(&format!("{section}/new")).await;
        assert!(!states(&visitor).contains(&mistake), "{address}");
    }
}
