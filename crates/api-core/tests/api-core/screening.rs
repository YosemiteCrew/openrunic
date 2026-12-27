//! What a medicine is checked against.

use openrunic_api_core::{
    Caller, Id, Json, Method, Permission, Problem, Route, needs,
    screening::{current_medicines, medicine_allergies},
    testing::Demo,
};
use openrunic_database::tables::{
    clinical::{AllergyIntolerance, Encounter, MedicationStatement},
    registration::Patient,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::Somewhere;

/// What both of them find, in words.
async fn found(caller: &mut Caller, Id(patient): Id) -> Result<Json<Value>, Problem> {
    let allergies = medicine_allergies(caller, patient).await?.into_iter();
    let allergies: Vec<_> = allergies.map(|found| format!("{found:?}")).collect();
    let medicines = current_medicines(caller, patient, None).await?.into_iter();
    let medicines: Vec<_> = medicines.map(|found| format!("{found:?}")).collect();
    Ok(Json(
        json!({ "allergies": allergies, "medicines": medicines }),
    ))
}

/// Somebody who is warned of what is long over learns not to read the warnings.
#[tokio::test]
async fn a_medicine_is_checked_against_what_is_so_now() {
    let route = Route::unlisted(
        Method::GET,
        "/patients/{id}/screened",
        needs(Permission::EncounterRead, found),
    );
    let demo = Demo::new(vec![route]).await.unwrap();
    let patient = json!({
        "mrn": Uuid::now_v7().simple(), "givenName": "Exampla", "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    let patient = demo.insert::<Patient>(&patient).await.unwrap().id;
    let mut ids = Vec::new();
    for (name, category, status, criticality, at) in [
        (
            "Older",
            "MEDICATION",
            "ACTIVE",
            "LOW",
            "2026-01-01T00:00:00.000Z",
        ),
        (
            "Newer",
            "MEDICATION",
            "ACTIVE",
            "HIGH",
            "2026-01-03T00:00:00.000Z",
        ),
        (
            "Between",
            "MEDICATION",
            "ACTIVE",
            "UNABLE_TO_ASSESS",
            "2026-01-02T00:00:00.000Z",
        ),
        (
            "Infliximab",
            "BIOLOGIC",
            "ACTIVE",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
        ("Nuts", "FOOD", "ACTIVE", "HIGH", "2026-01-04T00:00:00.000Z"),
        (
            "Latex",
            "ENVIRONMENT",
            "ACTIVE",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
        (
            "Over",
            "MEDICATION",
            "RESOLVED",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
        (
            "Ruled out",
            "MEDICATION",
            "INACTIVE",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
    ] {
        let allergy = json!({
            "patientId": patient, "substanceDisplay": name, "substanceCode": "7980",
            "reactionText": "Hives", "category": category, "clinicalStatus": status,
            "criticality": criticality, "recordedAt": at,
        });
        ids.push(
            demo.insert::<AllergyIntolerance>(&allergy)
                .await
                .unwrap()
                .id,
        );
    }
    for (name, status, at) in [
        ("Older", "ACTIVE", "2026-01-01T00:00:00.000Z"),
        ("Newer", "ACTIVE", "2026-01-02T00:00:00.000Z"),
        ("Stopped", "STOPPED", "2026-01-03T00:00:00.000Z"),
    ] {
        let medicine = json!({
            "patientId": patient, "display": name, "rxnormCode": "860975", "status": status,
            "reportedAt": at,
        });
        demo.insert::<MedicationStatement>(&medicine).await.unwrap();
    }
    // Nobody looks after this patient yet, and what can be prescribed says something about them as well.
    let path = format!("/patients/{patient}/screened");
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&path).await;
    assert_eq!(answer.status, 404, "{answer}");

    let visit = Somewhere::of(&demo).await.visit(patient);
    demo.insert::<Encounter>(&visit).await.unwrap();
    let answer = clinician.get(&path).await;
    let allergy = |id: Uuid, name: &str, criticality: &str| {
        format!(
            "RecordedAllergy {{ id: \"{id}\", substance_code: Some(\"7980\"), substance_display: \
             \"{name}\", criticality: {criticality}, reaction_text: Some(\"Hives\") }}"
        )
    };
    let medicine = |name: &str| {
        format!("ProposedMedication {{ rxnorm_code: Some(\"860975\"), display: \"{name}\" }}")
    };
    let expected = json!({
        "allergies": [
            // An antibody is a medicine that is recorded as a biologic.
            allergy(ids[3], "Infliximab", "High"),
            allergy(ids[1], "Newer", "High"),
            allergy(ids[2], "Between", "UnableToAssess"),
            allergy(ids[0], "Older", "Low"),
        ],
        "medicines": [medicine("Newer"), medicine("Older")],
    });
    assert_eq!(answer.json::<Value>().unwrap(), expected);
}
