//! What holds for every route and every type of this group.

use openrunic_api_core::{
    Method, Permission, openapi,
    testing::{Demo, query_there_and_back, there_and_back},
};
use openrunic_api_medications::{
    fills::PrescriptionFillQuery,
    path,
    prescriptions::{NewPrescription, PrescriptionChange, PrescriptionQuery},
    routes,
    screening::MedicationToScreen,
    statements::{MedicationStatementChange, MedicationStatementQuery, NewMedicationStatement},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{testina, with};

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    let demo = Demo::new(routes()).await.unwrap();
    demo.check_gates().await.unwrap();
}

/// The check above believes what a route says about itself, so what it has to say stands here.
#[test]
fn whoever_may_only_read_a_chart_changes_nothing_in_it() {
    for route in routes() {
        let needed = match *route.method() {
            Method::GET => Permission::EncounterRead,
            _ => Permission::EncounterWrite,
        };
        let path = route.path();
        assert_eq!(route.permissions(), Some(&[needed][..]), "{path}");
    }
}

/// What is answered goes through its type in the tests of the routes, each time that one reads it.
#[test]
fn what_an_app_writes_is_what_the_server_reads() {
    let id = Uuid::now_v7();
    there_and_back::<NewMedicationStatement>(&json!({ "patientId": id, "display": "Vitamin D" }))
        .unwrap();
    there_and_back::<NewMedicationStatement>(&json!({
        "patientId": id, "encounterId": id, "rxnormCode": "860975", "display": "Metformin 500 mg",
        "sigText": "With food", "status": "NOT_TAKEN", "source": "IMPORTED",
        "effectiveStart": "2026-01-02", "effectiveEnd": "2026-02-03", "note": "Made them unwell.",
    }))
    .unwrap();
    there_and_back::<MedicationStatementChange>(&json!({
        "status": "COMPLETED", "source": "REPORTED", "display": "Metformin", "sigText": "Without food",
        "effectiveEnd": "2026-02-03", "note": "No more.",
    }))
    .unwrap();
    there_and_back::<NewPrescription>(&json!({
        "patientId": id, "prescriberId": id, "display": "Amoxicillin 500 mg", "sigText": "Twice daily",
        "quantity": 10.5, "quantityUnit": "ml", "refills": 0,
    }))
    .unwrap();
    there_and_back::<NewPrescription>(&json!({
        "patientId": id, "encounterId": id, "prescriberId": id, "rxnormCode": "308189",
        "ndcCode": "0093-4155-73", "display": "Amoxicillin 500 mg",
        "sig": { "dose": { "value": 1.5, "unit": "tablet" }, "route": "oral" }, "sigText": "Twice daily",
        "quantity": 10.5, "quantityUnit": "ml", "refills": 99, "daysSupply": 365,
        "dispenseAsWritten": true, "controlledSchedule": "2", "pharmacyName": "Testville Pharmacy",
        "pharmacyNcpdpId": "1234567", "status": "PENDED", "intent": "PLAN",
    }))
    .unwrap();
    there_and_back::<PrescriptionChange>(&json!({
        "display": "Amoxicillin", "sigText": "Three times daily", "quantity": 0.5, "quantityUnit": "ml",
        "refills": 1, "daysSupply": 1, "dispenseAsWritten": false, "pharmacyName": "Riverbend Pharmacy",
        "pharmacyNcpdpId": "7654321",
    }))
    .unwrap();
    there_and_back::<MedicationToScreen>(&json!({ "patientId": id, "display": "Cefalexin" }))
        .unwrap();
    let screened = json!({
        "patientId": id, "rxnormCode": "2231", "display": "Cefalexin", "statementId": id,
        "prescriptionId": id,
    });
    there_and_back::<MedicationToScreen>(&screened).unwrap();

    let chart = format!("page=2&pageSize=5&patientId={id}");
    let statements = format!("{chart}&encounterId={id}&status=ON_HOLD&sort=createdAt&order=desc");
    query_there_and_back::<MedicationStatementQuery>(&statements).unwrap();
    let prescriptions = format!("{chart}&encounterId={id}&prescriberId={id}&status=ON_HOLD");
    let prescriptions = format!("{prescriptions}&sort=createdAt&order=desc");
    query_there_and_back::<PrescriptionQuery>(&prescriptions).unwrap();
    let fills = format!("{chart}&prescriptionId={id}&sort=createdAt&order=desc");
    query_there_and_back::<PrescriptionFillQuery>(&fills).unwrap();
}

/// Everything here is JSON, and some of it is more than the database can keep.
#[tokio::test]
async fn what_is_at_the_edge_is_kept_as_it_is_or_refused() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let statement = json!({ "patientId": patient, "display": "Vitamin D" });
    let prescription = json!({
        "patientId": patient, "prescriberId": clinician.user, "display": "Amoxicillin",
        "sigText": "Twice daily", "quantity": 14, "quantityUnit": "capsule", "refills": 0,
    });
    for (path, new, changes) in [
        (
            path::STATEMENTS,
            &statement,
            vec![
                json!({ "display": "Vitamin\u{0} D" }),
                json!({ "note": "\u{0}" }),
                json!({ "effectiveStart": "0000-01-01" }),
            ],
        ),
        (
            path::PRESCRIPTIONS,
            &prescription,
            vec![
                json!({ "sigText": "Twice\u{0}" }),
                json!({ "sig": { "dose": "\u{0}" } }),
                json!({ "sig": { "\u{0}": 1 } }),
                json!({ "quantity": 0.000_499 }),
                json!({ "quantity": 999_999_999.999_6 }),
                json!({ "quantity": 1e300 }),
            ],
        ),
    ] {
        for change in changes {
            let sent = with(new.clone(), change);
            let answer = clinician.post(path, &sent).await;
            assert_eq!(answer.status, 422, "{sent}: {answer}");
        }
    }

    let days = json!({ "effectiveStart": "0001-01-01", "effectiveEnd": "9999-12-31" });
    for (path, new, change, kept) in [
        (path::STATEMENTS, &statement, days.clone(), days),
        // The database keeps three decimals.
        (
            path::PRESCRIPTIONS,
            &prescription,
            json!({ "quantity": 0.000_5 }),
            json!({ "quantity": 0.001 }),
        ),
        (
            path::PRESCRIPTIONS,
            &prescription,
            json!({ "quantity": 999_999_999.999_4 }),
            json!({ "quantity": 999_999_999.999 }),
        ),
        // Whoever writes JSON may mean a whole number by this.
        (
            path::PRESCRIPTIONS,
            &prescription,
            json!({ "refills": 1.0, "daysSupply": 7.0 }),
            json!({ "refills": 1, "daysSupply": 7 }),
        ),
    ] {
        let sent = with(new.clone(), change);
        let answer = clinician.post(path, &sent).await;
        assert_eq!(answer.status, 201, "{sent}: {answer}");
        let read = clinician.get(answer.header("location")).await;
        let read: Value = read.json().unwrap();
        assert_eq!(with(read.clone(), kept), read, "{sent}");
    }
}

/// Whoever writes a program goes by the document. One that sends again when nobody knows whether the network has the
/// prescription sends a second one, and one that cancels then leaves the first at the pharmacy. One that takes every
/// cancellation for a recall tells nobody to telephone.
#[test]
fn the_document_says_when_somebody_has_to_talk_to_the_pharmacy() {
    let document = openapi::document(&routes()).unwrap();
    let step = |path: String| &document["paths"][path]["post"];
    let (transmit, cancel) = (step(path::transmit("{id}")), step(path::cancel("{id}")));
    for (text, says) in [
        (
            &transmit["description"],
            "ask the pharmacy before you call this again",
        ),
        (
            &transmit["responses"]["409"]["description"],
            "a controlled substance",
        ),
        (
            &cancel["description"],
            "ask the pharmacy before you cancel it",
        ),
        (
            &cancel["description"],
            "that this deployment no longer has, is cancelled here alone",
        ),
    ] {
        let text = text.as_str().unwrap();
        assert!(text.contains(says), "{says}: {text}");
    }
}

#[test]
fn every_route_is_published_under_its_name() {
    let document = openapi::document(&routes()).unwrap();
    let document = serde_json::to_value(document).unwrap();
    let paths = document["paths"].as_object().unwrap().values();
    let operations = paths.flat_map(|path| path.as_object().unwrap().values());
    let mut names: Vec<_> = operations
        .map(|operation| operation["operationId"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    let expected = [
        "cancelPrescription",
        "createMedicationStatement",
        "createPrescription",
        "listMedicationStatements",
        "listPrescriptionFills",
        "listPrescriptions",
        "readMedicationStatement",
        "readPrescription",
        "readPrescriptionFill",
        "readPrescriptionRefillsRemaining",
        "screenMedication",
        "signPrescription",
        "transmitPrescription",
        "updateMedicationStatement",
        "updatePrescription",
    ];
    assert_eq!(names, expected);
}
