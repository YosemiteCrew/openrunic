//! Imaging studies: that there are pictures, of whom, and where a viewer finds them.

use openrunic_api_core::Kind;
use openrunic_api_orders::{imaging::StudyAnswer, path};
use openrunic_database::tables::orders::{DiagnosticReport, ImagingStudy, ServiceRequest};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Clinic, changes_only, finds, refused, says, told, with, wrong};

/// The study with this identifier, of Testina and with this to say about it.
async fn study(clinic: &Clinic, uid: &str, more: Value) -> ImagingStudy {
    clinic.add(clinic.testina.new_study(uid), more).await
}

#[tokio::test]
async fn a_study_gets_the_usual_where_nothing_is_said_and_nobody_has_read_it() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let new = clinic.testina.new_study("1.2.840.99999.1");
    let answer = doctor.post(path::IMAGING_STUDIES, &new).await;
    let study: StudyAnswer = told(&answer, 201);
    let address = path::imaging_study(study.id);
    assert_eq!(answer.header("location"), address);

    let usual = json!({
        "id": study.id,
        "encounterId": null,
        "serviceRequestId": null,
        "diagnosticReportId": null,
        "accessionNumber": null,
        "description": null,
        "status": "AVAILABLE",
        "numberOfSeries": 0,
        "numberOfInstances": 0,
        "retrieveUrl": null,
        "createdAt": study.created_at,
        "updatedAt": study.updated_at,
    });
    assert_eq!(told::<Value>(&answer, 201), with(new, usual));
    assert_eq!(told::<StudyAnswer>(&doctor.get(&address).await, 200), study);
}

#[tokio::test]
async fn everything_that_is_said_about_a_study_is_kept() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), json!({})).await;
    let all = json!({
        "encounterId": clinic.testina.visit,
        "serviceRequestId": order.id,
        "accessionNumber": "ACC-2",
        "modalities": ["CT", "SR"],
        "description": "CT chest",
        "status": "REGISTERED",
        "numberOfSeries": 4,
        "numberOfInstances": 512,
        "retrieveUrl": "https://pictures.example.invalid/dicomweb/studies/1.2.840.99999.2",
    });
    let all = with(clinic.testina.new_study("1.2.840.99999.2"), all);
    let answer = doctor.post(path::IMAGING_STUDIES, &all).await;
    says(&answer, 201, &all);
    says(&doctor.get(answer.header("location")).await, 200, &all);
}

#[tokio::test]
async fn a_new_study_has_no_room_for_pictures_and_none_for_a_report() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let report: DiagnosticReport = clinic.add(clinic.testina.new_report(), json!({})).await;
    let before = clinic.records().await;
    for more in [
        json!({ "pixelData": "AAAA" }),
        json!({ "diagnosticReportId": report.id }),
    ] {
        let new = with(clinic.testina.new_study("1.2.840.99999.3"), more);
        let answer = doctor.post(path::IMAGING_STUDIES, &new).await;
        assert_eq!(wrong(&answer).len(), 1, "{answer}");
    }
    assert_eq!(clinic.records().await, before);
}

#[tokio::test]
async fn the_same_study_is_recorded_once() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let before = study(&clinic, "1.2.840.99999.4", json!({})).await;
    // It is the same study whoever is said to be on it.
    for chart in [clinic.testina, clinic.dummonde] {
        let again = chart.new_study("1.2.840.99999.4");
        let problem = refused(&doctor.post(path::IMAGING_STUDIES, &again).await, 409);
        assert_eq!(problem.kind, Kind::Conflict);
        assert_eq!(
            problem.detail,
            "That study instance UID is already recorded."
        );
    }
    assert_eq!(clinic.row::<ImagingStudy>(before.id).await, before);
}

#[tokio::test]
async fn a_correction_of_a_study_changes_what_it_names_and_nothing_else() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), json!({})).await;
    let report: DiagnosticReport = clinic.add(clinic.testina.new_report(), json!({})).await;
    let address = path::imaging_study(study(&clinic, "1.2.840.99999.5", json!({})).await.id);
    for change in [
        // Somebody has read the pictures.
        json!({
            "encounterId": clinic.testina.visit,
            "serviceRequestId": order.id,
            "diagnosticReportId": report.id,
            "accessionNumber": "ACC-REVISED",
            "modalities": ["CT", "SR"],
            "description": "CT chest, revised",
            "status": "REGISTERED",
            "numberOfSeries": 5,
            "numberOfInstances": 600,
            "retrieveUrl": "https://pictures.example.invalid/dicomweb/studies/1.2.840.99999.5",
        }),
        json!({ "status": "ENTERED_IN_ERROR" }),
        json!({ "numberOfInstances": 0 }),
    ] {
        changes_only(&doctor, &address, &change).await;
    }
}

#[tokio::test]
async fn a_study_stays_the_study_it_is() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let study = study(&clinic, "1.2.840.99999.6", json!({})).await;
    let address = path::imaging_study(study.id);
    for change in [
        json!({ "studyInstanceUid": "1.2.840.99999.7" }),
        json!({ "patientId": clinic.dummonde.patient }),
        json!({ "startedAt": "2026-08-13T10:00:00.000Z" }),
    ] {
        let named = with(
            json!({ "description": "And something else." }),
            change.clone(),
        );
        let answer = doctor.patch(&address, &named).await;
        assert_eq!(refused(&answer, 422).errors.len(), 1, "{change}: {answer}");
    }
    let nothing = doctor.patch(&address, &json!({})).await;
    assert_eq!(
        wrong(&nothing),
        [": the patch must change at least one field"]
    );
    assert_eq!(clinic.row::<ImagingStudy>(study.id).await, study);
}

#[tokio::test]
async fn studies_are_found_by_the_numbers_the_archive_has_for_them() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.dummonde.new_order(), json!({})).await;
    let first = json!({
        "encounterId": clinic.testina.visit,
        "accessionNumber": "ACC-100482",
        "startedAt": "2026-08-12T09:00:00.000Z",
        "createdAt": "2026-08-20T09:00:00.000Z",
    });
    let one = study(&clinic, "1.2.840.99999.8", first).await.id;
    let second = json!({
        "serviceRequestId": order.id,
        "accessionNumber": "ACC-1004821",
        "status": "REGISTERED",
        "startedAt": "2026-08-18T09:00:00.000Z",
        "createdAt": "2026-08-19T09:00:00.000Z",
    });
    let second = with(clinic.dummonde.new_study("1.2.840.99999.8.1"), second);
    let two = clinic
        .demo
        .insert::<ImagingStudy>(&second)
        .await
        .unwrap()
        .id;
    let of_testina = format!("patientId={}", clinic.testina.patient);
    let of_the_visit = format!("encounterId={}", clinic.testina.visit);
    let of_the_order = format!("serviceRequestId={}", order.id);
    let questions: [(&str, &[Uuid]); 13] = [
        ("", &[one, two]),
        (&of_testina, &[one]),
        (&of_the_visit, &[one]),
        (&of_the_order, &[two]),
        ("accessionNumber=ACC-100482", &[one]),
        ("studyInstanceUid=1.2.840.99999.8", &[one]),
        ("status=REGISTERED", &[two]),
        ("from=2026-08-18T09:00:00.000Z", &[two]),
        ("to=2026-08-18T09:00:00.000Z", &[one]),
        ("sort=startedAt", &[one, two]),
        ("sort=startedAt&order=desc", &[two, one]),
        ("sort=createdAt", &[two, one]),
        ("sort=createdAt&order=desc", &[one, two]),
    ];
    finds(&doctor, path::IMAGING_STUDIES, &[one, two], &questions).await;
}
