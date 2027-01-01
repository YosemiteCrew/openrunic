//! What a prescriber is warned of, what they are not, and what an empty answer means.

use openrunic_api_core::testing::{Demo, Person};
use openrunic_api_medications::{
    path, routes,
    screening::{FindingAction, FindingKind, ScreeningAnswer},
};
use openrunic_database::tables::clinical::{
    AllergyCriticality, AllergyIntolerance, MedicationStatement,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{detail, entries, patient_of, prescribed, stranger_to_all, with};

/// Somebody who must not have penicillin.
async fn allergic(demo: &Demo, person: &Person<'_>) -> (Uuid, AllergyIntolerance) {
    let patient = patient_of(demo, person).await;
    let penicillin = allergy(patient, "Penicillin", json!({ "substanceCode": "7980" }));
    let penicillin = demo.insert(&penicillin).await.unwrap();
    for (substance, changes) in [
        // Somebody found out that it is none after all.
        ("Metformin", json!({ "clinicalStatus": "RESOLVED" })),
        ("Atorvastatin", json!({ "clinicalStatus": "INACTIVE" })),
        // It is one, and not to a medicine.
        ("Peanut", json!({ "category": "FOOD" })),
        ("Latex", json!({ "category": "ENVIRONMENT" })),
    ] {
        demo.insert::<AllergyIntolerance>(&allergy(patient, substance, changes))
            .await
            .unwrap();
    }
    (patient, penicillin)
}

fn allergy(patient: Uuid, substance: &str, changes: Value) -> Value {
    let allergy = json!({
        "patientId": patient, "type": "ALLERGY", "category": "MEDICATION", "criticality": "HIGH",
        "clinicalStatus": "ACTIVE", "substanceDisplay": substance, "reactionCodes": ["39579001"],
        "reactionText": "Anaphylaxis", "severity": "SEVERE", "recordedAt": "2026-03-02T08:00:00.000Z",
    });
    with(allergy, changes)
}

async fn takes(demo: &Demo, patient: Uuid, changes: Value) -> MedicationStatement {
    let metformin = json!({
        "patientId": patient, "rxnormCode": "860975", "display": "Metformin 500 mg oral tablet",
        "status": "ACTIVE", "source": "REPORTED", "reportedAt": "2026-03-02T08:00:00.000Z",
    });
    demo.insert(&with(metformin, changes)).await.unwrap()
}

async fn screened(person: &Person<'_>, medicine: Value) -> ScreeningAnswer {
    let answer = person.post(path::SCREEN, &medicine).await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json().unwrap()
}

#[tokio::test]
async fn a_prescriber_is_warned_of_what_the_patient_must_not_have() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let (patient, penicillin) = allergic(&demo, &clinician).await;

    let medicine = json!({
        "patientId": patient, "rxnormCode": "7980", "display": "Penicillin G 500 mg",
    });
    let answer = screened(&clinician, medicine).await;
    assert!(answer.requires_acknowledgement);
    let [finding] = answer.findings.try_into().unwrap();
    assert_eq!(finding.allergy_id, penicillin.id.to_string());
    assert_eq!(finding.kind, FindingKind::Code);
    assert_eq!(finding.criticality, AllergyCriticality::High);
    assert_eq!(finding.action, FindingAction::Acknowledge);
    assert!(
        finding.message.contains("Anaphylaxis"),
        "{}",
        finding.message
    );

    let medicine = json!({ "patientId": patient, "display": "penicillin v" });
    let answer = screened(&clinician, medicine).await;
    assert_eq!(answer.findings[0].kind, FindingKind::Name);

    // The same class of substances, which is the one that nobody remembers.
    let medicine = json!({ "patientId": patient, "display": "Cefalexin 500 mg" });
    let answer = screened(&clinician, medicine).await;
    assert!(answer.requires_acknowledgement);
    let [finding] = answer.findings.try_into().unwrap();
    assert_eq!(finding.kind, FindingKind::CrossSensitivity);
    assert!(
        finding.message.contains("penicillins and cephalosporins"),
        "{}",
        finding.message
    );
}

#[tokio::test]
async fn an_allergy_that_is_not_known_to_be_dangerous_is_shown_and_asks_for_nothing() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    for (criticality, expected) in [
        ("LOW", AllergyCriticality::Low),
        ("UNABLE_TO_ASSESS", AllergyCriticality::UnableToAssess),
    ] {
        let patient = patient_of(&demo, &clinician).await;
        let allergy = allergy(patient, "Penicillin", json!({ "criticality": criticality }));
        demo.insert::<AllergyIntolerance>(&allergy).await.unwrap();
        let medicine = json!({ "patientId": patient, "display": "Penicillin G" });
        let answer = screened(&clinician, medicine).await;
        let [finding] = answer.findings.try_into().unwrap();
        assert_eq!(
            (finding.criticality, finding.action),
            (expected, FindingAction::Inform)
        );
        assert!(!answer.requires_acknowledgement, "{criticality}");
    }
}

#[tokio::test]
async fn nobody_is_warned_of_what_is_no_danger_and_told_what_was_not_looked_at() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let (patient, _) = allergic(&demo, &clinician).await;
    takes(
        &demo,
        patient,
        json!({ "status": "STOPPED", "display": "Warfarin", "rxnormCode": "11289" }),
    )
    .await;
    for medicine in [
        "Lisinopril 10 mg",
        "Metformin 500 mg",
        "Atorvastatin 20 mg",
        "Peanut oil ointment",
        "Latex ointment",
        "Warfarin",
    ] {
        let answer = screened(
            &clinician,
            json!({ "patientId": patient, "display": medicine }),
        )
        .await;
        let expected = ScreeningAnswer {
            findings: vec![],
            requires_acknowledgement: false,
            checked: ["allergy", "duplicate-therapy"].map(str::to_owned).into(),
            not_checked: ["drug-drug", "dose-range", "pregnancy"]
                .map(str::to_owned)
                .into(),
        };
        assert_eq!(answer, expected, "{medicine}");
    }
}

#[tokio::test]
async fn a_medicine_that_is_on_the_list_already_is_found() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    takes(&demo, patient, json!({})).await;
    let metformin = json!({
        "patientId": patient, "rxnormCode": "860975", "display": "Metformin 500 mg oral tablet",
    });
    let answer = screened(&clinician, metformin).await;
    assert!(answer.requires_acknowledgement);
    let [finding] = answer.findings.try_into().unwrap();
    // It is about no allergy, and nobody can say how bad it would be.
    assert_eq!(finding.allergy_id, "");
    assert_eq!(finding.criticality, AllergyCriticality::UnableToAssess);
    assert!(finding.message.contains("Metformin"), "{}", finding.message);

    let answer = screened(
        &clinician,
        json!({ "patientId": patient, "display": "Lisinopril 10 mg" }),
    )
    .await;
    assert_eq!(answer.findings, []);
}

/// An antibody, an insulin or a vaccine is a medicine, and the form of the chart records it as a biologic.
#[tokio::test]
async fn an_allergy_to_a_biologic_counts_like_one_to_any_other_medicine() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let infliximab = allergy(patient, "Infliximab", json!({ "category": "BIOLOGIC" }));
    demo.insert::<AllergyIntolerance>(&infliximab)
        .await
        .unwrap();
    let medicine = json!({ "patientId": patient, "display": "Infliximab 100 mg" });
    let answer = screened(&clinician, medicine).await;
    assert!(answer.requires_acknowledgement);
    assert_eq!(answer.findings.len(), 1);
    assert_eq!(answer.findings[0].kind, FindingKind::Name);
}

/// Whoever puts a name right is not to learn that the warning can be pressed away unread.
#[tokio::test]
async fn an_entry_of_the_list_is_no_duplicate_of_itself() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let known = json!({ "rxnormCode": null, "display": "Lisinopril" });
    let entry = takes(&demo, patient, known.clone()).await;
    let renamed = json!({
        "patientId": patient, "display": "Lisinopril 10 mg", "statementId": entry.id,
    });
    assert_eq!(screened(&clinician, renamed.clone()).await.findings, []);
    let unnamed = json!({ "patientId": patient, "display": "Lisinopril 10 mg" });
    assert_eq!(screened(&clinician, unnamed).await.findings.len(), 1);
    // An entry of somebody else would hide nothing of this patient, so whoever sends one has mixed something up.
    let somebody_else = patient_of(&demo, &clinician).await;
    let theirs = takes(&demo, somebody_else, known.clone()).await;
    for (entry, status) in [(theirs.id, 422), (Uuid::now_v7(), 404)] {
        let mixed_up = with(renamed.clone(), json!({ "statementId": entry }));
        let answer = clinician.post(path::SCREEN, &mixed_up).await;
        assert_eq!(answer.status, status, "{answer}");
    }
    // There is another one now, and that is worth a warning.
    takes(&demo, patient, known).await;
    assert_eq!(screened(&clinician, renamed).await.findings.len(), 1);
}

/// A medicine that was prescribed here is on its way to the patient, whether or not anybody has put it on the list.
#[tokio::test]
async fn what_the_practice_has_prescribed_is_found_as_well_and_is_no_duplicate_of_itself() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let sent = json!({ "status": "TRANSMITTED" });
    let amoxicillin = prescribed(&demo, patient, sent.clone()).await;
    let again =
        json!({ "patientId": patient, "rxnormCode": "308189", "display": "Amoxicillin 500 mg" });
    let answer = screened(&clinician, again.clone()).await;
    assert!(answer.requires_acknowledgement);
    let [finding] = answer.findings.try_into().unwrap();
    assert_eq!(finding.kind, FindingKind::Code);
    let message = "Amoxicillin 500 mg duplicates Amoxicillin 500 mg oral capsule, which this patient is already \
        taking or has been prescribed.";
    assert_eq!(finding.message, message);

    let itself = with(again, json!({ "prescriptionId": amoxicillin.id }));
    assert_eq!(screened(&clinician, itself.clone()).await.findings, []);
    let somebody_else = patient_of(&demo, &clinician).await;
    let theirs = prescribed(&demo, somebody_else, sent).await;
    for (prescription, status) in [(theirs.id, 422), (Uuid::now_v7(), 404)] {
        let mixed_up = with(itself.clone(), json!({ "prescriptionId": prescription }));
        let answer = clinician.post(path::SCREEN, &mixed_up).await;
        assert_eq!(answer.status, status, "{answer}");
    }
}

#[tokio::test]
async fn every_allergy_counts_however_many_there_are() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let (patient, _) = allergic(&demo, &clinician).await;
    // More than one page of them, and all of them later than the one that matters.
    let practice = demo.open().await.unwrap();
    for number in 0..210 {
        let later = json!({ "recordedAt": "2026-03-05T08:00:00.000Z" });
        let allergy = allergy(patient, &format!("Placebium {number}"), later);
        practice
            .insert::<AllergyIntolerance>(&allergy)
            .await
            .unwrap();
    }
    practice.commit().await.unwrap();
    let medicine = json!({ "patientId": patient, "display": "Penicillin G" });
    assert_eq!(screened(&clinician, medicine).await.findings.len(), 1);
}

#[tokio::test]
async fn whoever_screens_a_medicine_opens_the_chart() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let (patient, penicillin) = allergic(&demo, &clinician).await;
    let metformin = takes(&demo, patient, json!({})).await;
    screened(
        &clinician,
        json!({ "patientId": patient, "display": "Lisinopril" }),
    )
    .await;
    let opened = entries(&demo, "chart.access").await.pop().unwrap();
    assert_eq!(opened.patient_id, Some(patient));
    let read = entries(&demo, "phi.read").await.pop().unwrap();
    let read = read.metadata.unwrap().to_string();
    for row in [penicillin.id, metformin.id] {
        assert!(read.contains(&row.to_string()), "{read}");
    }

    // That there is nothing on a chart says something as well. So whoever does not look after a patient is
    // told the same as if there were none, and not that nothing was found.
    for nobody in [Uuid::now_v7(), stranger_to_all(&demo).await] {
        let medicine = json!({ "patientId": nobody, "display": "Penicillin G" });
        let answer = clinician.post(path::SCREEN, &medicine).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (404, "No such patient.")
        );
    }
}

#[tokio::test]
async fn what_cannot_be_screened_is_refused() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of(&demo, &clinician).await;
    let medicine = json!({ "patientId": patient, "display": "Penicillin G" });
    for change in [
        json!({ "patientId": "Testina" }),
        json!({ "display": "" }),
        json!({ "display": "m".repeat(301) }),
        json!({ "rxnormCode": "" }),
        json!({ "rxnormCode": "1".repeat(33) }),
        json!({ "currentMedications": [] }),
    ] {
        let answer = clinician
            .post(path::SCREEN, &with(medicine.clone(), change.clone()))
            .await;
        assert_eq!(answer.status, 422, "{change}: {answer}");
    }
}
