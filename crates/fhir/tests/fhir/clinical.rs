use openrunic_database::tables::clinical as tables;
use openrunic_fhir::{
    allergy_intolerance, condition, encounter, immunization, medication_request,
    medication_statement, observation, procedure,
};
use serde_json::{Value, json};

use crate::support::{
    CHANGED, CLINICIAN, PATIENT, ROW, SITE, SOMETHING, VISIT, lost, read, row, sent, sparse, to,
    with,
};

fn a_visit() -> Value {
    row(json!({
        "facilityId": SITE,
        "patientId": PATIENT,
        "providerId": CLINICIAN,
        "appointmentId": SOMETHING,
        "class": "AMBULATORY",
        "status": "COMPLETED",
        "reasonCode": "390906007",
        "reasonText": "Blood pressure check",
        "startedAt": "2026-08-17T09:30:00.000Z",
        "endedAt": "2026-08-17T09:50:00.000Z",
        "signedAt": "2026-08-17T09:55:00.000Z",
        "signedById": CLINICIAN,
    }))
}

fn a_problem() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "category": "PROBLEM_LIST_ITEM",
        "code": "I10",
        "codeSystem": "http://hl7.org/fhir/sid/icd-10-cm",
        "display": "Essential hypertension",
        "snomedCode": "59621000",
        "clinicalStatus": "RESOLVED",
        "verificationStatus": "CONFIRMED",
        "onsetDate": "2019-04-02",
        "abatementDate": "2026-08-01",
        "severityCode": "6736007",
        "bodySiteCode": "113257007",
        "note": "Normal without medicine since spring.",
        "recordedAt": "2026-08-17T09:40:00.000Z",
        "recordedById": CLINICIAN,
    }))
}

fn an_operation() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "code": "11402",
        "codeSystem": "http://www.ama-assn.org/go/cpt",
        "display": "Removal of a mole",
        "snomedCode": "177165006",
        "status": "COMPLETED",
        "performedStart": "2026-08-17T09:35:00.000Z",
        "performedEnd": "2026-08-17T09:45:00.000Z",
        "bodySiteCode": "368208006",
        "outcomeCode": "385669000",
        "notDoneReason": "Not enough time, done in the afternoon",
        "note": "Two stitches.",
        "performedById": CLINICIAN,
        "recordedAt": "2026-08-17T09:50:00.000Z",
        "recordedById": SOMETHING,
    }))
}

fn a_medicine() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "rxnormCode": "314076",
        "display": "Lisinopril 10 mg tablet",
        "sigText": "One tablet every morning",
        "status": "ACTIVE",
        "source": "REPORTED",
        "effectiveStart": "2026-01-05",
        "effectiveEnd": "2026-12-31",
        "reportedAt": "2026-08-17T09:35:00.000Z",
        "note": "Forgets it at weekends.",
    }))
}

fn a_prescription() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "prescriberId": CLINICIAN,
        "rxnormCode": "314076",
        "ndcCode": "00071-0222-23",
        "display": "Lisinopril 10 mg tablet",
        "sig": { "dose": 1 },
        "sigText": "One tablet every morning",
        "quantity": 30,
        "quantityUnit": "tablet",
        "refills": 3,
        "daysSupply": 30,
        "dispenseAsWritten": true,
        "controlledSchedule": "IV",
        "pharmacyName": "Riverside Pharmacy",
        "pharmacyNcpdpId": "1234567",
        "status": "TRANSMITTED",
        "intent": "ORDER",
        "erxRef": "rx-1",
        "writtenAt": "2026-08-17T09:45:00.000Z",
        "transmittedAt": "2026-08-17T09:46:00.000Z",
    }))
}

fn an_allergy() -> Value {
    row(json!({
        "patientId": PATIENT,
        "type": "ALLERGY",
        "category": "MEDICATION",
        "criticality": "HIGH",
        "clinicalStatus": "ACTIVE",
        "substanceCode": "7980",
        "substanceCodeSystem": "http://www.nlm.nih.gov/research/umls/rxnorm",
        "substanceDisplay": "Penicillin",
        "reactionCodes": ["247472004", "39579001"],
        "reactionText": "Hives, then short of breath",
        "severity": "SEVERE",
        "onsetDate": "2003-06-01",
        "note": "Carries an injector.",
        "recordedAt": "2026-08-17T09:38:00.000Z",
        "recordedById": CLINICIAN,
    }))
}

fn a_vaccine() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "status": "COMPLETED",
        "cvxCode": "150",
        "mvxCode": "PMC",
        "ndcCode": "49281-0422-50",
        "display": "Influenza, injectable, quadrivalent",
        "lotNumber": "U1234AA",
        "expirationDate": "2027-06-30",
        "siteCode": "LA",
        "routeCode": "IM",
        "doseQuantity": 0.5,
        "doseUnit": "mL",
        "administeredAt": "2026-08-17T09:42:00.000Z",
        "administeredById": CLINICIAN,
        "visDate": "2026-07-31",
        "refusalReasonCode": "PATOBJ",
        "reportedToRegistryAt": "2026-08-17T11:00:00.000Z",
    }))
}

fn a_measurement() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "category": "VITAL_SIGNS",
        "status": "FINAL",
        "loincCode": "8480-6",
        "code": "8480-6",
        "codeSystem": "http://loinc.org",
        "display": "Systolic blood pressure",
        "valueNumber": 128,
        "valueText": "sitting",
        "valueCode": "10828004",
        "valueBoolean": true,
        "unit": "mm[Hg]",
        "referenceLow": 90,
        "referenceHigh": 140,
        "interpretationCode": "N",
        "bodySiteCode": "368209003",
        "effectiveAt": "2026-08-17T09:32:00.000Z",
        "issuedAt": "2026-08-17T09:33:00.000Z",
        "performerId": CLINICIAN,
        "formSubmissionId": SOMETHING,
    }))
}

#[test]
fn a_visit_is_an_encounter() {
    let row = a_visit();

    assert_eq!(
        sent(encounter(&read(&row))),
        json!({
            "resourceType": "Encounter",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "finished",
            "class": {
                "system": "http://terminology.hl7.org/CodeSystem/v3-ActCode",
                "code": "AMB",
            },
            "subject": to("Patient", PATIENT),
            "participant": [{ "individual": to("Practitioner", CLINICIAN) }],
            "appointment": [to("Appointment", SOMETHING)],
            "period": { "start": "2026-08-17T09:30:00.000Z", "end": "2026-08-17T09:50:00.000Z" },
            "reasonCode": [{ "coding": [{ "code": "390906007" }], "text": "Blood pressure check" }],
            "location": [{ "location": to("Location", SITE) }],
        })
    );
    let left_out = ["createdAt", "signedAt", "signedById", "tenantId"];
    assert_eq!(lost(&row, encounter), left_out);
    assert_eq!(
        lost(&sparse::<tables::Encounter>(&row), encounter),
        left_out
    );
}

#[test]
fn a_problem_is_a_condition() {
    let row = a_problem();

    assert_eq!(
        sent(condition(&read(&row))),
        json!({
            "resourceType": "Condition",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "clinicalStatus": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/condition-clinical",
                    "code": "resolved",
                }],
            },
            "verificationStatus": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/condition-ver-status",
                    "code": "confirmed",
                }],
            },
            "category": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/condition-category",
                    "code": "problem-list-item",
                }],
            }],
            "severity": { "coding": [{ "system": "http://snomed.info/sct", "code": "6736007" }] },
            "code": {
                "coding": [
                    { "system": "http://hl7.org/fhir/sid/icd-10-cm", "code": "I10" },
                    { "system": "http://snomed.info/sct", "code": "59621000" },
                ],
                "text": "Essential hypertension",
            },
            "bodySite": [{
                "coding": [{ "system": "http://snomed.info/sct", "code": "113257007" }],
            }],
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "onsetDateTime": "2019-04-02",
            "abatementDateTime": "2026-08-01",
            "recordedDate": "2026-08-17T09:40:00.000Z",
            "note": [{ "text": "Normal without medicine since spring." }],
        })
    );
    let left_out = ["createdAt", "recordedById", "tenantId"];
    assert_eq!(lost(&row, condition), left_out);
    assert_eq!(
        lost(&sparse::<tables::Condition>(&row), condition),
        left_out
    );
}

#[test]
fn a_problem_has_an_end_only_when_it_is_over() {
    let end_of = |status: &str| {
        let row = with(&a_problem(), json!({ "clinicalStatus": status }));
        sent(condition(&read(&row)))["abatementDateTime"].clone()
    };

    for over in ["INACTIVE", "REMISSION", "RESOLVED"] {
        assert_eq!(end_of(over), "2026-08-01", "{over}");
    }
    for still_there in ["ACTIVE", "RECURRENCE", "RELAPSE"] {
        assert_eq!(end_of(still_there), Value::Null, "{still_there}");
    }
}

#[test]
fn a_problem_that_was_entered_in_error_says_nothing_about_how_it_went() {
    let row = with(
        &a_problem(),
        json!({ "verificationStatus": "ENTERED_IN_ERROR" }),
    );
    let condition = sent(condition(&read(&row)));

    assert_eq!(
        condition["verificationStatus"]["coding"][0]["code"],
        "entered-in-error"
    );
    assert_eq!(condition.get("clinicalStatus"), None);
    assert_eq!(condition.get("abatementDateTime"), None);
}

#[test]
fn a_list_of_our_own_is_not_passed_off_as_hl7s() {
    let category_of = |category: &str| {
        let row = with(&a_problem(), json!({ "category": category }));
        sent(condition(&read(&row)))["category"][0]["coding"][0].clone()
    };
    let hl7 = "http://terminology.hl7.org/CodeSystem/condition-category";
    let ours = "https://openrunic.org/fhir/CodeSystem/condition-category";

    for (category, system, code) in [
        ("PROBLEM_LIST_ITEM", hl7, "problem-list-item"),
        ("ENCOUNTER_DIAGNOSIS", hl7, "encounter-diagnosis"),
        ("SURGERY", ours, "surgery"),
        ("DENTAL", ours, "dental"),
    ] {
        assert_eq!(
            category_of(category),
            json!({ "system": system, "code": code })
        );
    }
}

#[test]
fn an_operation_is_a_procedure() {
    let row = an_operation();

    assert_eq!(
        sent(procedure(&read(&row))),
        json!({
            "resourceType": "Procedure",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "completed",
            "statusReason": { "text": "Not enough time, done in the afternoon" },
            "code": {
                "coding": [
                    { "system": "http://www.ama-assn.org/go/cpt", "code": "11402" },
                    { "system": "http://snomed.info/sct", "code": "177165006" },
                ],
                "text": "Removal of a mole",
            },
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "performedPeriod": {
                "start": "2026-08-17T09:35:00.000Z",
                "end": "2026-08-17T09:45:00.000Z",
            },
            "performer": [{ "actor": to("Practitioner", CLINICIAN) }],
            "bodySite": [{
                "coding": [{ "system": "http://snomed.info/sct", "code": "368208006" }],
            }],
            "outcome": { "coding": [{ "system": "http://snomed.info/sct", "code": "385669000" }] },
            "note": [{ "text": "Two stitches." }],
        })
    );
    let left_out = ["createdAt", "recordedAt", "recordedById", "tenantId"];
    assert_eq!(lost(&row, procedure), left_out);
    assert_eq!(
        lost(&sparse::<tables::Procedure>(&row), procedure),
        left_out
    );
}

#[test]
fn an_operation_without_an_end_happened_at_a_moment() {
    let row = with(&an_operation(), json!({ "performedEnd": null }));
    let procedure = sent(procedure(&read(&row)));

    assert_eq!(procedure["performedDateTime"], "2026-08-17T09:35:00.000Z");
    assert_eq!(procedure.get("performedPeriod"), None);
}

#[test]
fn a_medicine_somebody_takes_is_a_medication_statement() {
    let row = a_medicine();

    assert_eq!(
        sent(medication_statement(&read(&row))),
        json!({
            "resourceType": "MedicationStatement",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "https://openrunic.org/fhir/StructureDefinition/medication-source",
                "valueCode": "REPORTED",
            }],
            "status": "active",
            "medicationCodeableConcept": {
                "coding": [{
                    "system": "http://www.nlm.nih.gov/research/umls/rxnorm",
                    "code": "314076",
                }],
                "text": "Lisinopril 10 mg tablet",
            },
            "subject": to("Patient", PATIENT),
            "context": to("Encounter", VISIT),
            "effectivePeriod": { "start": "2026-01-05", "end": "2026-12-31" },
            "dateAsserted": "2026-08-17T09:35:00.000Z",
            "dosage": [{ "text": "One tablet every morning" }],
            "note": [{ "text": "Forgets it at weekends." }],
        })
    );
    let left_out = ["createdAt", "tenantId"];
    assert_eq!(lost(&row, medication_statement), left_out);
    assert_eq!(
        lost(
            &sparse::<tables::MedicationStatement>(&row),
            medication_statement
        ),
        left_out
    );
}

#[test]
fn a_prescription_is_a_medication_request() {
    let row = a_prescription();

    assert_eq!(
        sent(medication_request(&read(&row))),
        json!({
            "resourceType": "MedicationRequest",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "https://openrunic.org/fhir/StructureDefinition/local-status",
                "valueCode": "TRANSMITTED",
            }],
            "status": "active",
            "intent": "order",
            "medicationCodeableConcept": {
                "coding": [
                    { "system": "http://www.nlm.nih.gov/research/umls/rxnorm", "code": "314076" },
                    { "system": "http://hl7.org/fhir/sid/ndc", "code": "00071-0222-23" },
                ],
                "text": "Lisinopril 10 mg tablet",
            },
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "authoredOn": "2026-08-17T09:45:00.000Z",
            "requester": to("Practitioner", CLINICIAN),
            "dosageInstruction": [{ "text": "One tablet every morning" }],
            "dispenseRequest": {
                "quantity": { "value": 30, "unit": "tablet" },
                "numberOfRepeatsAllowed": 3,
                "expectedSupplyDuration": {
                    "value": 30,
                    "unit": "d",
                    "system": "http://unitsofmeasure.org",
                    "code": "d",
                },
                "performer": {
                    "identifier": {
                        "system": "http://terminology.hl7.org/NamingSystem/NCPDPProviderIdentificationNumber",
                        "value": "1234567",
                    },
                    "display": "Riverside Pharmacy",
                },
            },
            "substitution": { "allowedBoolean": false },
        })
    );
    let left_out = [
        "controlledSchedule",
        "createdAt",
        "erxRef",
        "sig",
        "tenantId",
        "transmittedAt",
    ];
    assert_eq!(lost(&row, medication_request), left_out);
    assert_eq!(
        lost(
            &sparse::<tables::MedicationRequest>(&row),
            medication_request
        ),
        left_out
    );
}

#[test]
fn what_a_medicine_is_counted_in_is_a_code_only_when_it_is_one() {
    let quantity_in = |unit: &str| {
        let row = with(&a_prescription(), json!({ "quantityUnit": unit }));
        sent(medication_request(&read(&row)))["dispenseRequest"]["quantity"].clone()
    };

    assert_eq!(
        quantity_in("capsule"),
        json!({ "value": 30, "unit": "capsule" })
    );
    for (typed, unit) in [("g", "g"), ("mg", "mg"), ("mL", "mL"), ("mL ", "mL")] {
        assert_eq!(
            quantity_in(typed),
            json!({
                "value": 30,
                "unit": unit,
                "system": "http://unitsofmeasure.org",
                "code": unit,
            })
        );
    }
}

#[test]
fn an_allergy_is_an_allergy_intolerance() {
    let row = an_allergy();

    assert_eq!(
        sent(allergy_intolerance(&read(&row))),
        json!({
            "resourceType": "AllergyIntolerance",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "clinicalStatus": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/allergyintolerance-clinical",
                    "code": "active",
                }],
            },
            "type": "allergy",
            "category": ["medication"],
            "criticality": "high",
            "code": {
                "coding": [{
                    "system": "http://www.nlm.nih.gov/research/umls/rxnorm",
                    "code": "7980",
                }],
                "text": "Penicillin",
            },
            "patient": to("Patient", PATIENT),
            "onsetDateTime": "2003-06-01",
            "recordedDate": "2026-08-17T09:38:00.000Z",
            "note": [{ "text": "Carries an injector." }],
            "reaction": [{
                "manifestation": [
                    { "coding": [{ "system": "http://snomed.info/sct", "code": "247472004" }] },
                    { "coding": [{ "system": "http://snomed.info/sct", "code": "39579001" }] },
                ],
                "description": "Hives, then short of breath",
                "severity": "severe",
            }],
        })
    );
    assert_eq!(
        lost(&row, allergy_intolerance),
        ["createdAt", "recordedById", "tenantId"]
    );
    // Without a code there is nothing for its system to say.
    assert_eq!(
        lost(
            &sparse::<tables::AllergyIntolerance>(&row),
            allergy_intolerance
        ),
        [
            "createdAt",
            "recordedById",
            "substanceCodeSystem",
            "tenantId"
        ]
    );
}

#[test]
fn a_reaction_nobody_coded_is_still_a_reaction() {
    let reaction_of = |columns: Value| {
        let row = with(
            &sparse::<tables::AllergyIntolerance>(&an_allergy()),
            columns,
        );
        sent(allergy_intolerance(&read(&row)))["reaction"].clone()
    };

    assert_eq!(
        reaction_of(json!({ "reactionText": "Hives" })),
        json!([{ "description": "Hives", "manifestation": [{ "text": "Unspecified reaction" }] }])
    );
    assert_eq!(
        reaction_of(json!({ "severity": "MILD" })),
        json!([{ "severity": "mild", "manifestation": [{ "text": "Unspecified reaction" }] }])
    );
    assert_eq!(reaction_of(json!({})), Value::Null);
}

#[test]
fn a_vaccine_is_an_immunization() {
    let row = a_vaccine();

    assert_eq!(
        sent(immunization(&read(&row))),
        json!({
            "resourceType": "Immunization",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "completed",
            "statusReason": { "coding": [{ "code": "PATOBJ" }] },
            "vaccineCode": {
                "coding": [
                    { "system": "http://hl7.org/fhir/sid/cvx", "code": "150" },
                    { "system": "http://hl7.org/fhir/sid/ndc", "code": "49281-0422-50" },
                ],
                "text": "Influenza, injectable, quadrivalent",
            },
            "patient": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "occurrenceDateTime": "2026-08-17T09:42:00.000Z",
            "manufacturer": {
                "identifier": {
                    "system": "http://terminology.hl7.org/CodeSystem/v2-0227",
                    "value": "PMC",
                },
            },
            "lotNumber": "U1234AA",
            "expirationDate": "2027-06-30",
            "site": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v3-ActSite",
                    "code": "LA",
                }],
            },
            "route": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v3-RouteOfAdministration",
                    "code": "IM",
                }],
            },
            "doseQuantity": {
                "value": 0.5,
                "unit": "mL",
                "system": "http://unitsofmeasure.org",
                "code": "mL",
            },
            "performer": [{ "actor": to("Practitioner", CLINICIAN) }],
            "education": [{
                "documentType": "Vaccine Information Statement",
                "publicationDate": "2026-07-31",
            }],
        })
    );
    assert_eq!(
        lost(&row, immunization),
        ["createdAt", "reportedToRegistryAt", "tenantId"]
    );
    // Without an amount there is nothing for its unit to say.
    assert_eq!(
        lost(&sparse::<tables::Immunization>(&row), immunization),
        ["createdAt", "doseUnit", "reportedToRegistryAt", "tenantId"]
    );
}

/// It is kept as the beginning of that day in UTC, which is the evening before to anybody in America.
#[test]
fn a_vaccine_of_which_only_the_day_is_known_has_that_day_and_no_time() {
    let row = with(
        &a_vaccine(),
        json!({ "administeredAt": "2025-03-10T00:00:00.000Z" }),
    );

    assert_eq!(
        sent(immunization(&read(&row)))["occurrenceDateTime"],
        "2025-03-10"
    );
}

#[test]
fn a_measurement_is_an_observation() {
    let row = a_measurement();

    assert_eq!(
        sent(observation(&read(&row))),
        json!({
            "resourceType": "Observation",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "final",
            "category": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/observation-category",
                    "code": "vital-signs",
                }],
            }],
            "code": {
                "coding": [{ "system": "http://loinc.org", "code": "8480-6" }],
                "text": "Systolic blood pressure",
            },
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "effectiveDateTime": "2026-08-17T09:32:00.000Z",
            "issued": "2026-08-17T09:33:00.000Z",
            "performer": [to("Practitioner", CLINICIAN)],
            "valueQuantity": {
                "value": 128,
                "unit": "mm[Hg]",
                "system": "http://unitsofmeasure.org",
                "code": "mm[Hg]",
            },
            "interpretation": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v3-ObservationInterpretation",
                    "code": "N",
                }],
            }],
            "note": [{ "text": "sitting" }],
            "bodySite": { "coding": [{ "system": "http://snomed.info/sct", "code": "368209003" }] },
            "referenceRange": [{
                "low": {
                    "value": 90,
                    "unit": "mm[Hg]",
                    "system": "http://unitsofmeasure.org",
                    "code": "mm[Hg]",
                },
                "high": {
                    "value": 140,
                    "unit": "mm[Hg]",
                    "system": "http://unitsofmeasure.org",
                    "code": "mm[Hg]",
                },
            }],
        })
    );
    // The number was taken, so the code and the yes or no were not.
    assert_eq!(
        lost(&row, observation),
        [
            "createdAt",
            "formSubmissionId",
            "loincCode",
            "tenantId",
            "valueBoolean",
            "valueCode",
        ]
    );
    // Without a number there is nothing for its unit to say.
    assert_eq!(
        lost(&sparse::<tables::Observation>(&row), observation),
        [
            "createdAt",
            "formSubmissionId",
            "loincCode",
            "tenantId",
            "unit"
        ]
    );
}

/// Whoever checks turns away the whole answer over one that has.
#[test]
fn neither_the_reason_of_a_visit_nor_a_unit_has_blanks_around_it() {
    let visit = with(&a_visit(), json!({ "reasonCode": " 390906007 " }));
    let visit = sent(encounter(&read(&visit)));
    let coding = &visit["reasonCode"][0]["coding"];
    assert_eq!(*coding, json!([{ "code": "390906007" }]));
    let measured = with(&a_measurement(), json!({ "unit": "mm[Hg] " }));
    let value = sent(observation(&read(&measured)))["valueQuantity"].clone();
    assert_eq!(
        (&value["unit"], &value["code"]),
        (&json!("mm[Hg]"), &json!("mm[Hg]"))
    );
}

#[test]
fn an_observation_has_one_value_and_words_beside_it_are_a_note() {
    let nothing = json!({ "valueNumber": null, "valueCode": null, "valueBoolean": null });
    let observation_of = |columns: Value| {
        let row = with(&with(&a_measurement(), nothing.clone()), columns);
        sent(observation(&read(&row)))
    };

    let coded = observation_of(json!({ "valueCode": "10828004", "valueBoolean": true }));
    assert_eq!(
        coded["valueCodeableConcept"],
        json!({ "coding": [{ "code": "10828004" }] })
    );
    assert_eq!(coded.get("valueBoolean"), None);
    assert_eq!(coded["note"], json!([{ "text": "sitting" }]));

    let answered = observation_of(json!({ "valueBoolean": false }));
    assert_eq!(answered["valueBoolean"], false);
    assert_eq!(answered["note"], json!([{ "text": "sitting" }]));

    let written = observation_of(json!({}));
    assert_eq!(written["valueString"], "sitting");
    assert_eq!(written.get("note"), None);

    // An empty code is no value, and does not stand in the way of one.
    let answered = observation_of(json!({ "valueCode": "", "valueBoolean": false }));
    assert_eq!(answered["valueBoolean"], false);
    let written = observation_of(json!({ "valueCode": "" }));
    assert_eq!(written["valueString"], "sitting");
}

/// A laboratory that can count no further writes "<20", and 20 beside it so that the value can be sorted. Nobody has
/// measured 20.
#[test]
fn a_value_beyond_what_could_be_measured_says_on_which_side_it_is() {
    for (words, comparator) in [
        ("<20", Some("<")),
        (" < 20.0 ", Some("<")),
        ("<=20", Some("<=")),
        ("\u{2264}20", Some("<=")),
        (">20", Some(">")),
        (">=20", Some(">=")),
        ("\u{2265} 20", Some(">=")),
        ("<20 mm[Hg]", Some("<")),
        ("> 20mm[Hg]", Some(">")),
        ("<20 mmHg", Some("<")),
        // None of these says that it was another number.
        ("20", None),
        ("20 mm[Hg]", None),
        ("sitting", None),
    ] {
        let row = with(
            &a_measurement(),
            json!({ "valueNumber": 20, "valueText": words }),
        );
        let sent = sent(observation(&read(&row)));
        let quantity = &sent["valueQuantity"];
        assert_eq!(quantity["value"], 20, "{words}");
        assert_eq!(
            quantity.get("comparator"),
            comparator.map(|sign| json!(sign)).as_ref(),
            "{words}"
        );
        assert_eq!(sent["note"], json!([{ "text": words }]));
    }

    // It can have nothing but a code for that. Every other code says something about the patient.
    for (code, comparator) in [(">", Some(">")), ("<", Some("<")), ("H", None)] {
        let said = json!({
            "valueNumber": 20, "valueText": null, "valueCode": null, "interpretationCode": code,
        });
        let sent = sent(observation(&read(&with(&a_measurement(), said))));
        let quantity = &sent["valueQuantity"];
        assert_eq!(
            quantity.get("comparator"),
            comparator.map(|sign| json!(sign)).as_ref(),
            "{code}"
        );
        let interpretation = &sent["interpretation"][0]["coding"][0];
        assert_eq!(interpretation["code"], code);
        assert_eq!(sent.get("note"), None);
    }

    // Somebody can have recorded the remark as a code.
    for (code, comparator) in [("HEM", None), ("<20", Some("<"))] {
        let said = json!({ "valueNumber": 20, "valueText": null, "valueCode": code });
        let sent = sent(observation(&read(&with(&a_measurement(), said))));
        assert_eq!(
            sent["valueQuantity"].get("comparator"),
            comparator.map(|sign| json!(sign)).as_ref(),
            "{code}"
        );
        assert_eq!(sent["note"], json!([{ "text": code }]));
    }

    // With other words both are said: the code by the number, and the words in the note.
    let said = json!({ "valueNumber": 20, "valueText": "sitting", "interpretationCode": ">" });
    let sent = sent(observation(&read(&with(&a_measurement(), said))));
    assert_eq!(sent["valueQuantity"]["comparator"], ">");
    assert_eq!(sent["note"], json!([{ "text": "sitting" }]));
}

/// Whoever reads the number alone would take it for what was measured. What was recorded says that it was not, and not what
/// was.
#[test]
fn a_value_whose_sign_contradicts_the_rest_is_not_known() {
    for (words, code, note) in [
        // The laboratory says the opposite with its code.
        ("<20", ">", "20 (>20, <20) mmHg"),
        ("\u{2265}20", "<", "20 (<20, \u{2265}20) mmHg"),
        // The sign is in front of another number, of one in another unit, or of none.
        ("<200", "H", "20 (<200) mmHg"),
        ("<20 mg/dL", "N", "20 (<20 mg/dL) mmHg"),
        ("<LOD", "L", "20 (<LOD) mmHg"),
        ("<20 the week before", "N", "20 (<20 the week before) mmHg"),
    ] {
        let said = json!({ "valueNumber": 20, "valueText": words, "interpretationCode": code });
        let sent = sent(observation(&read(&with(&a_measurement(), said))));
        let values = sent.as_object().unwrap().keys();
        let values: Vec<&String> = values.filter(|key| key.starts_with("value")).collect();
        assert!(values.is_empty(), "{words}: {values:?}");
        let reason = json!({ "coding": [{
            "system": "http://terminology.hl7.org/CodeSystem/data-absent-reason",
            "code": "unknown",
        }] });
        assert_eq!(sent["dataAbsentReason"], reason, "{words}");
        assert_eq!(sent["note"], json!([{ "text": note }]));
        assert_eq!(sent["interpretation"][0]["coding"][0]["code"], code);
    }

    // Not everything that is counted has a unit.
    let said = json!({ "valueNumber": 20, "valueText": "<2", "unit": null });
    let sent = sent(observation(&read(&with(&a_measurement(), said))));
    assert_eq!(sent["note"], json!([{ "text": "20 (<2)" }]));
}

#[test]
fn every_kind_of_observation_says_which_list_it_is_from() {
    let category_of = |category: &str| {
        let row = with(&a_measurement(), json!({ "category": category }));
        sent(observation(&read(&row)))["category"][0]["coding"][0].clone()
    };

    for (category, code) in [
        ("VITAL_SIGNS", "vital-signs"),
        ("LABORATORY", "laboratory"),
        ("IMAGING", "imaging"),
        ("SOCIAL_HISTORY", "social-history"),
        ("SURVEY", "survey"),
        ("EXAM", "exam"),
        ("PROCEDURE", "procedure"),
        ("THERAPY", "therapy"),
        ("ACTIVITY", "activity"),
    ] {
        let system = "http://terminology.hl7.org/CodeSystem/observation-category";
        assert_eq!(
            category_of(category),
            json!({ "system": system, "code": code })
        );
    }
    // HL7's own list has no such kind. US Core has one.
    assert_eq!(
        category_of("SDOH"),
        json!({
            "system": "http://hl7.org/fhir/us/core/CodeSystem/us-core-category",
            "code": "sdoh",
        })
    );
}
