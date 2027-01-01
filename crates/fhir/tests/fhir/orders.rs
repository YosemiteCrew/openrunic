use openrunic_database::tables::orders as tables;
use openrunic_fhir::system::ORDER_CATALOGUE;
use openrunic_fhir::{diagnostic_report, imaging_study, service_request, specimen};
use serde_json::{Value, json};

use crate::support::{
    ANOTHER_ROW, CHANGED, CLINICIAN, ORDER, PATIENT, ROW, SOMETHING, VISIT, lost, read, row, sent,
    sparse, to, with,
};

fn an_order() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "orderedById": CLINICIAN,
        "category": "LAB",
        "status": "TRANSMITTED",
        "intent": "ORDER",
        "priority": "ROUTINE",
        "code": "58410-2",
        "codeSystem": "http://loinc.org",
        "display": "CBC panel",
        "specimenTypeCode": "119297000",
        "reasonCodes": ["I10", "E78.5"],
        "aoeAnswers": { "fasting": true },
        "note": "Call with the result.",
        "requisitionNumber": "REQ-0001",
        "performingLabName": "Riverside Laboratory",
        "labRef": "lab-1",
        "requestedAt": "2026-08-17T09:44:00.000Z",
        "scheduledFor": "2026-08-18T08:00:00.000Z",
        "transmittedAt": "2026-08-17T09:45:00.000Z",
    }))
}

fn a_sample() -> Value {
    row(json!({
        "patientId": PATIENT,
        "serviceRequestId": ORDER,
        "status": "UNSATISFACTORY",
        "accessionNumber": "ACC-0001",
        "typeCode": "119297000",
        "typeDisplay": "Blood specimen",
        "collectionMethodCode": "28520004",
        "bodySiteCode": "368208006",
        "collectedAt": "2026-08-18T08:05:00.000Z",
        "collectedById": CLINICIAN,
        "receivedAt": "2026-08-18T11:00:00.000Z",
        "containerType": "EDTA tube",
        "volumeValue": 4,
        "volumeUnit": "mL",
        "rejectionReason": "Clotted",
        "note": "Second attempt.",
    }))
}

fn a_report() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "serviceRequestId": ORDER,
        "specimenId": SOMETHING,
        "status": "FINAL",
        "category": "LAB",
        "code": "58410-2",
        "codeSystem": "http://loinc.org",
        "display": "CBC panel",
        "performingLabName": "Riverside Laboratory",
        "abnormalFlag": "ABNORMAL",
        "narrative": "Slightly raised.",
        "rawStorageKey": "reports/1",
        "effectiveAt": "2026-08-18T08:05:00.000Z",
        "issuedAt": "2026-08-18T15:00:00.000Z",
        "reviewedById": CLINICIAN,
        "reviewedAt": "2026-08-18T16:00:00.000Z",
        "reviewNote": "Repeat in a month.",
    }))
}

fn a_result() -> Value {
    row(json!({
        "diagnosticReportId": ORDER,
        "patientId": PATIENT,
        "status": "FINAL",
        "sequence": 1,
        "loincCode": "718-7",
        "code": "718-7",
        "codeSystem": "http://loinc.org",
        "display": "Hemoglobin",
        "valueNumber": 17.9,
        "valueText": null,
        "valueCode": null,
        "unit": "g/dL",
        "referenceLow": 12,
        "referenceHigh": 16,
        "referenceRangeText": "12 to 16",
        "interpretationCode": "H",
        "abnormalFlag": "ABNORMAL",
        "effectiveAt": "2026-08-18T08:05:00.000Z",
    }))
}

fn a_study() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "serviceRequestId": ORDER,
        "diagnosticReportId": SOMETHING,
        "studyInstanceUid": "2.25.1",
        "accessionNumber": "ACC-0002",
        "modalities": ["CT", "SR"],
        "description": "CT of the chest",
        "status": "AVAILABLE",
        "startedAt": "2026-08-18T10:00:00.000Z",
        "numberOfSeries": 2,
        "numberOfInstances": 340,
        "retrieveUrl": "https://pictures.example.org/2.25.1",
    }))
}

#[test]
fn an_order_is_a_service_request() {
    let row = an_order();

    assert_eq!(
        sent(service_request(&read(&row))),
        json!({
            "resourceType": "ServiceRequest",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/local-status",
                    "valueCode": "TRANSMITTED",
                },
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/specimen-type",
                    "valueCode": "119297000",
                },
            ],
            "status": "active",
            "intent": "order",
            "category": [{
                "coding": [{
                    "system": "https://openrunic.org/fhir/CodeSystem/service-category",
                    "code": "lab",
                }],
            }],
            "priority": "routine",
            "code": {
                "coding": [{ "system": "http://loinc.org", "code": "58410-2" }],
                "text": "CBC panel",
            },
            "requisition": {
                "system": "https://openrunic.org/fhir/sid/requisition",
                "value": "REQ-0001",
            },
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "occurrenceDateTime": "2026-08-18T08:00:00.000Z",
            "authoredOn": "2026-08-17T09:44:00.000Z",
            "requester": to("Practitioner", CLINICIAN),
            "performer": [{ "display": "Riverside Laboratory" }],
            "reasonCode": [
                { "coding": [{ "system": "http://hl7.org/fhir/sid/icd-10-cm", "code": "I10" }] },
                { "coding": [{ "system": "http://hl7.org/fhir/sid/icd-10-cm", "code": "E78.5" }] },
            ],
            "note": [{ "text": "Call with the result." }],
        })
    );
    let left_out = [
        "aoeAnswers",
        "createdAt",
        "labRef",
        "tenantId",
        "transmittedAt",
    ];
    assert_eq!(lost(&row, service_request), left_out);
    assert_eq!(
        lost(&sparse::<tables::ServiceRequest>(&row), service_request),
        left_out
    );
}

/// Whoever writes an order need not know who carries it out. Then a receiver is told nothing, and no empty name.
#[test]
fn an_order_from_our_own_list_can_be_without_a_performer() {
    for name in [json!(null), json!(""), json!(" \n")] {
        let from_the_list = json!({
            "code": "LAB-FERRITIN", "codeSystem": ORDER_CATALOGUE, "performingLabName": name,
        });
        let order = sent(service_request(&read(&with(&an_order(), from_the_list))));
        let ours = "https://openrunic.org/fhir/CodeSystem/order-catalogue";
        assert_eq!(
            order["code"]["coding"],
            json!([{ "system": ours, "code": "LAB-FERRITIN" }])
        );
        assert_eq!(order.get("performer"), None, "{name}");
    }
}

#[test]
fn a_sample_is_a_specimen() {
    let row = a_sample();

    assert_eq!(
        sent(specimen(&read(&row))),
        json!({
            "resourceType": "Specimen",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "accessionIdentifier": {
                "system": "https://openrunic.org/fhir/sid/accession",
                "value": "ACC-0001",
            },
            "status": "unsatisfactory",
            "type": {
                "coding": [{ "system": "http://snomed.info/sct", "code": "119297000" }],
                "text": "Blood specimen",
            },
            "subject": to("Patient", PATIENT),
            "receivedTime": "2026-08-18T11:00:00.000Z",
            "request": [to("ServiceRequest", ORDER)],
            "collection": {
                "collector": to("Practitioner", CLINICIAN),
                "collectedDateTime": "2026-08-18T08:05:00.000Z",
                "quantity": {
                    "value": 4,
                    "unit": "mL",
                    "system": "http://unitsofmeasure.org",
                    "code": "mL",
                },
                "method": {
                    "coding": [{ "system": "http://snomed.info/sct", "code": "28520004" }],
                },
                "bodySite": {
                    "coding": [{ "system": "http://snomed.info/sct", "code": "368208006" }],
                },
            },
            "container": [{ "type": { "text": "EDTA tube" } }],
            "condition": [{ "text": "Clotted" }],
            "note": [{ "text": "Second attempt." }],
        })
    );
    assert_eq!(lost(&row, specimen), ["createdAt", "tenantId"]);
    // Without an amount there is nothing for its unit to say.
    assert_eq!(
        lost(&sparse::<tables::Specimen>(&row), specimen),
        ["createdAt", "tenantId", "volumeUnit"]
    );
}

/// A laboratory can mark a value and say nothing about the report.
#[test]
fn a_report_is_as_far_from_normal_as_the_furthest_of_its_values() {
    for (whole, flag, status, expected) in [
        ("NORMAL", "NORMAL", "FINAL", "NORMAL"),
        ("NORMAL", "CRITICAL", "FINAL", "CRITICAL"),
        ("CRITICAL", "ABNORMAL", "FINAL", "CRITICAL"),
        ("NORMAL", "CRITICAL", "CANCELLED", "NORMAL"),
    ] {
        let report = with(&a_report(), json!({ "abnormalFlag": whole }));
        let value = json!({
            "valueNumber": 14,
            "interpretationCode": null,
            "abnormalFlag": flag,
            "status": status,
        });
        let value = with(&a_result(), value);
        let report = sent(diagnostic_report(&read(&report), &[read(&value)], &[]));
        let said = &report["extension"][0]["valueCode"];
        assert_eq!(said, expected, "{whole} {flag} {status}");
    }
}

#[test]
fn a_report_is_a_diagnostic_report_with_its_results_and_studies() {
    let row = a_report();
    let alone = |row: &tables::DiagnosticReport| diagnostic_report(row, &[], &[]);

    assert_eq!(
        sent(diagnostic_report(
            &read(&row),
            &[read(&a_result())],
            &[read(&a_study())]
        )),
        json!({
            "resourceType": "DiagnosticReport",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/abnormal-flag",
                    "valueCode": "ABNORMAL",
                },
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/review-note",
                    "valueString": "Repeat in a month.",
                },
            ],
            "status": "final",
            "category": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v2-0074",
                    "code": "LAB",
                }],
            }],
            "code": {
                "coding": [{ "system": "http://loinc.org", "code": "58410-2" }],
                "text": "CBC panel",
            },
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "basedOn": [to("ServiceRequest", ORDER)],
            "effectiveDateTime": "2026-08-18T08:05:00.000Z",
            "issued": "2026-08-18T15:00:00.000Z",
            "performer": [{ "display": "Riverside Laboratory" }],
            "specimen": [to("Specimen", SOMETHING)],
            "result": [to("Observation", ROW)],
            "imagingStudy": [to("ImagingStudy", ROW)],
            "conclusion": "Slightly raised.",
        })
    );
    let left_out = [
        "createdAt",
        "rawStorageKey",
        "reviewedAt",
        "reviewedById",
        "tenantId",
    ];
    assert_eq!(lost(&row, alone), left_out);
    assert_eq!(
        lost(&sparse::<tables::DiagnosticReport>(&row), alone),
        left_out
    );
}

#[test]
fn the_results_of_a_report_keep_their_order() {
    let results =
        [ANOTHER_ROW, SOMETHING, ORDER].map(|id| read(&with(&a_result(), json!({ "id": id }))));

    assert_eq!(
        sent(diagnostic_report(&read(&a_report()), &results, &[]))["result"],
        json!([
            to("Observation", ANOTHER_ROW),
            to("Observation", SOMETHING),
            to("Observation", ORDER),
        ])
    );
}

#[test]
fn a_report_changed_when_the_last_part_of_it_did() {
    let later = json!({ "updatedAt": "2026-08-19T00:00:00.000Z" });
    let changed = |resource: Value| sent(resource)["meta"]["lastUpdated"].clone();

    let result = read(&with(&a_result(), later.clone()));
    let study = read(&with(&a_study(), later));
    let report = read(&a_report());

    assert_eq!(
        changed(diagnostic_report(
            &report,
            &[read(&a_result()), result],
            &[]
        )),
        "2026-08-19T00:00:00.000Z"
    );
    assert_eq!(
        changed(diagnostic_report(&report, &[], &[study])),
        "2026-08-19T00:00:00.000Z"
    );
}

#[test]
fn orders_and_reports_come_in_the_same_five_kinds() {
    let kinds_of = |category: &str| {
        let order = with(&an_order(), json!({ "category": category }));
        let report = with(&a_report(), json!({ "category": category }));
        (
            sent(service_request(&read(&order)))["category"].clone(),
            sent(diagnostic_report(&read(&report), &[], &[]))["category"].clone(),
        )
    };
    let hl7 = "http://terminology.hl7.org/CodeSystem/v2-0074";
    let ours = "https://openrunic.org/fhir/CodeSystem/report-category";

    for (category, order, system, report) in [
        ("LAB", "lab", hl7, "LAB"),
        ("IMAGING", "imaging", hl7, "RAD"),
        ("PROCEDURE", "procedure", ours, "procedure"),
        ("REFERRAL", "referral", ours, "referral"),
        ("THERAPY", "therapy", ours, "therapy"),
    ] {
        let services = "https://openrunic.org/fhir/CodeSystem/service-category";
        assert_eq!(
            kinds_of(category),
            (
                json!([{ "coding": [{ "system": services, "code": order }] }]),
                json!([{ "coding": [{ "system": system, "code": report }] }]),
            )
        );
    }
}

#[test]
fn a_study_is_an_imaging_study() {
    let row = a_study();

    assert_eq!(
        sent(imaging_study(&read(&row))),
        json!({
            "resourceType": "ImagingStudy",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "identifier": [
                { "system": "urn:dicom:uid", "value": "urn:oid:2.25.1" },
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/v2-0203",
                            "code": "ACSN",
                        }],
                    },
                    "value": "ACC-0002",
                },
            ],
            "status": "available",
            "modality": [
                { "system": "http://dicom.nema.org/resources/ontology/DCM", "code": "CT" },
                { "system": "http://dicom.nema.org/resources/ontology/DCM", "code": "SR" },
            ],
            "subject": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "started": "2026-08-18T10:00:00.000Z",
            "basedOn": [to("ServiceRequest", ORDER)],
            "numberOfSeries": 2,
            "numberOfInstances": 340,
            "endpoint": [{ "display": "https://pictures.example.org/2.25.1" }],
            "description": "CT of the chest",
        })
    );
    let left_out = ["createdAt", "diagnosticReportId", "tenantId"];
    assert_eq!(lost(&row, imaging_study), left_out);
    assert_eq!(
        lost(&sparse::<tables::ImagingStudy>(&row), imaging_study),
        left_out
    );
}

#[test]
fn a_study_that_nobody_numbered_has_no_number() {
    let row = with(
        &a_study(),
        json!({ "studyInstanceUid": "", "accessionNumber": "" }),
    );

    assert_eq!(sent(imaging_study(&read(&row))).get("identifier"), None);
}

/// A code in FHIR has no blanks around it, and whoever checks turns away the whole answer over one that has.
/// Somebody who copies a code out of a list easily takes a blank along. A unit is a code too, and so are the reason of a
/// visit, the type of an appointment and the kind of a specimen.
#[test]
fn a_code_has_no_blanks_around_it() {
    let loinc = |code: &str| json!([{ "system": "http://loinc.org", "code": code }]);
    for (typed, code) in [
        (" 58410-2\n", loinc("58410-2")),
        ("CBC  with diff", loinc("CBC with diff")),
        ("  ", Value::Null),
    ] {
        let order = sent(service_request(&read(&with(
            &an_order(),
            json!({ "code": typed, "codeSystem": "http://loinc.org " }),
        ))));
        assert_eq!(order["code"]["coding"], code, "{typed:?}");
        assert_eq!(order["code"]["text"], "CBC panel");
    }
    for (typed, code) in [(" 119297000", Some("119297000")), ("  ", None)] {
        let order = with(&an_order(), json!({ "specimenTypeCode": typed }));
        let order = sent(service_request(&read(&order)));
        let mut extensions = order["extension"].as_array().unwrap().iter();
        let url = "https://openrunic.org/fhir/StructureDefinition/specimen-type";
        let kind = extensions.find(|extension| extension["url"] == url);
        assert_eq!(
            kind.map(|kind| &kind["valueCode"]),
            code.map(|code| json!(code)).as_ref()
        );
    }
}
