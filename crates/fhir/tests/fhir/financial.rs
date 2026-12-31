use openrunic_database::tables::{clinical::Encounter, financial as tables};
use openrunic_fhir::claim;
use serde_json::{Value, json};

use crate::support::{
    ANOTHER_ROW, CHANGED, CLINICIAN, PATIENT, PRACTICE, ROW, SITE, SOMETHING, VISIT, lost, read,
    row, sent, sparse, to, with,
};

fn a_claim() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "coverageId": SOMETHING,
        "payerId": ANOTHER_ROW,
        "status": "SUBMITTED",
        "frequency": "ORIGINAL",
        "diagnosisCodes": ["I10", "E78.5"],
        "totalChargedCents": 18_250,
        "totalPaidCents": 10_000,
        "totalAdjustedCents": 5_000,
        "patientResponsibilityCents": 3_250,
        "secondaryOfId": SOMETHING,
        "priorClaimId": SOMETHING,
        "controlNumbers": { "claim": "1" },
        "snapshot": { "sent": true },
        "statusReason": "Accepted",
        "submittedAt": "2026-08-17T18:00:00.000Z",
        "acknowledgedAt": "2026-08-17T18:01:00.000Z",
        "adjudicatedAt": "2026-08-24T18:00:00.000Z",
    }))
}

fn a_line() -> Value {
    row(json!({
        "claimId": SOMETHING,
        "chargeItemId": SOMETHING,
        "sequence": 1,
        "code": "99213",
        "codeSystem": "http://www.ama-assn.org/go/cpt",
        "modifiers": ["25", "95"],
        "units": 1.5,
        "chargedCents": 18_250,
        "allowedCents": 15_000,
        "paidCents": 10_000,
        "adjustedCents": 5_000,
        "diagnosisPointers": [1, 2],
        "serviceDateFrom": "2026-08-17",
        "serviceDateTo": "2026-08-18",
        "statusReason": "Paid in part",
    }))
}

fn the_visit() -> Value {
    row(json!({
        "facilityId": SITE,
        "patientId": PATIENT,
        "providerId": CLINICIAN,
        "appointmentId": null,
        "class": "AMBULATORY",
        "status": "COMPLETED",
        "reasonCode": null,
        "reasonText": null,
        "startedAt": "2026-08-17T09:30:00.000Z",
        "endedAt": null,
        "signedAt": null,
        "signedById": null,
    }))
}

#[test]
fn a_claim_is_a_claim_with_its_lines() {
    let row = a_claim();
    let alone = |row: &tables::Claim| claim(row, &[], None);

    assert_eq!(
        sent(claim(
            &read(&row),
            &[read(&a_line())],
            Some(&read(&the_visit()))
        )),
        json!({
            "resourceType": "Claim",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "https://openrunic.org/fhir/StructureDefinition/claim-frequency",
                "valueCode": "ORIGINAL",
            }],
            "status": "active",
            "type": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/claim-type",
                    "code": "professional",
                }],
            },
            "use": "claim",
            "patient": to("Patient", PATIENT),
            "created": "2026-08-16T09:00:00.000Z",
            "insurer": to("Organization", ANOTHER_ROW),
            "provider": to("Practitioner", CLINICIAN),
            "priority": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/processpriority",
                    "code": "normal",
                }],
            },
            "diagnosis": [
                {
                    "sequence": 1,
                    "diagnosisCodeableConcept": {
                        "coding": [{ "system": "http://hl7.org/fhir/sid/icd-10-cm", "code": "I10" }],
                    },
                },
                {
                    "sequence": 2,
                    "diagnosisCodeableConcept": {
                        "coding": [{
                            "system": "http://hl7.org/fhir/sid/icd-10-cm",
                            "code": "E78.5",
                        }],
                    },
                },
            ],
            "insurance": [{ "sequence": 1, "focal": true, "coverage": to("Coverage", SOMETHING) }],
            "item": [{
                "sequence": 1,
                "diagnosisSequence": [1, 2],
                "productOrService": {
                    "coding": [{ "system": "http://www.ama-assn.org/go/cpt", "code": "99213" }],
                },
                "modifier": [
                    { "coding": [{ "system": "http://www.ama-assn.org/go/cpt", "code": "25" }] },
                    { "coding": [{ "system": "http://www.ama-assn.org/go/cpt", "code": "95" }] },
                ],
                "servicedPeriod": { "start": "2026-08-17", "end": "2026-08-18" },
                "quantity": { "value": 1.5 },
                "net": { "value": 182.5, "currency": "USD" },
            }],
            "total": { "value": 182.5, "currency": "USD" },
        })
    );
    let left_out = [
        "acknowledgedAt",
        "adjudicatedAt",
        "controlNumbers",
        "encounterId",
        "patientResponsibilityCents",
        "priorClaimId",
        "secondaryOfId",
        "snapshot",
        "statusReason",
        "submittedAt",
        "totalAdjustedCents",
        "totalPaidCents",
    ];
    assert_eq!(lost(&row, alone), left_out);
    assert_eq!(lost(&sparse::<tables::Claim>(&row), alone), left_out);
}

#[test]
fn a_diagnosis_without_a_code_is_no_diagnosis() {
    let row = with(
        &a_claim(),
        json!({ "diagnosisCodes": ["I10", "", "E78.5"] }),
    );
    let diagnoses = sent(claim(&read(&row), &[], None))["diagnosis"].clone();

    // The lines go by these numbers, so the third stays the third.
    assert_eq!(diagnoses.as_array().unwrap().len(), 2);
    assert_eq!(diagnoses[0]["sequence"], 1);
    assert_eq!(diagnoses[1]["sequence"], 3);
}

#[test]
fn a_line_of_a_claim_says_what_was_asked_for() {
    let write = |row: &tables::ClaimLine| claim(&read(&a_claim()), std::slice::from_ref(row), None);
    // What came of it is in the insurer's answer.
    let left_out = [
        "adjustedCents",
        "allowedCents",
        "chargeItemId",
        "claimId",
        "createdAt",
        "id",
        "paidCents",
        "statusReason",
        "tenantId",
    ];

    assert_eq!(lost(&a_line(), write), left_out);
    assert_eq!(
        lost(&sparse::<tables::ClaimLine>(&a_line()), write),
        left_out
    );
}

#[test]
fn a_service_is_on_a_day_or_from_one_day_to_another() {
    let line_of = |end: Value| {
        let line = read(&with(&a_line(), json!({ "serviceDateTo": end })));
        sent(claim(&read(&a_claim()), &[line], None))["item"][0].clone()
    };

    let one_day = line_of(json!(null));
    assert_eq!(one_day["servicedDate"], "2026-08-17");
    assert_eq!(one_day.get("servicedPeriod"), None);

    let two_days = line_of(json!("2026-08-18"));
    assert_eq!(two_days.get("servicedDate"), None);
    assert_eq!(
        two_days["servicedPeriod"],
        json!({ "start": "2026-08-17", "end": "2026-08-18" })
    );
}

#[test]
fn a_claim_without_a_visit_is_the_practices_own() {
    assert_eq!(
        sent(claim(&read(&a_claim()), &[], None))["provider"],
        to("Organization", PRACTICE)
    );
}

#[test]
fn a_claim_changed_when_the_last_part_of_it_did() {
    let later = |row: &Value| with(row, json!({ "updatedAt": "2026-08-19T00:00:00.000Z" }));
    let changed = |line: &Value, visit: &Value| {
        sent(claim(
            &read(&a_claim()),
            &[read(line)],
            Some(&read::<Encounter>(visit)),
        ))["meta"]["lastUpdated"]
            .clone()
    };

    assert_eq!(changed(&a_line(), &the_visit()), "2026-08-17T10:00:00.000Z");
    assert_eq!(
        changed(&later(&a_line()), &the_visit()),
        "2026-08-19T00:00:00.000Z"
    );
    assert_eq!(
        changed(&a_line(), &later(&the_visit())),
        "2026-08-19T00:00:00.000Z"
    );
}

#[test]
fn cents_become_dollars_to_the_cent() {
    for (cents, dollars) in [
        (0, "0"),
        (1, "0.01"),
        (29, "0.29"),
        (1_005, "10.05"),
        (i32::MAX, "21474836.47"),
    ] {
        let row = with(&a_claim(), json!({ "totalChargedCents": cents }));
        let total = sent(claim(&read(&row), &[], None))["total"]["value"].to_string();

        assert_eq!(total, dollars);
    }
}
