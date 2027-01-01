//! What holds for every route, whatever it does, and what an app has to be able to rely on.

use std::collections::HashSet;

use openrunic_api_core::{
    Page, openapi,
    testing::{query_there_and_back, there_and_back},
};
use openrunic_api_orders::{
    imaging::{NewStudy, StudyChange, StudyQuery},
    orders::{NewOrder, OrderChange, OrderQuery},
    path,
    registry::{NewRegistryMessage, PendingQuery, RegistryAcknowledgement},
    results::{
        AnalyteAnswer, AnalyteQuery, NewReport, ReportAnswer, ReportChange, ReportQuery, Review,
        Seen,
    },
    routes,
    specimens::{NewSpecimen, Rejection, SpecimenAnswer, SpecimenChange, SpecimenQuery},
};
use openrunic_database::tables::clinical::Immunization;
use openrunic_hl7v2::AcknowledgementCode;
use serde_json::{Value, json};

use crate::support::{Clinic, NOBODY, answer_about, message_about, refused, says, told, with};

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    Clinic::open().await.demo.check_gates().await.unwrap();
}

#[test]
fn every_route_is_published_under_a_name_of_its_own() {
    let document: Value = openapi::document(&routes()).unwrap();
    let paths = document["paths"].as_object().unwrap().values();
    let operations: Vec<_> = paths
        .flat_map(|path| path.as_object().unwrap().values())
        .collect();
    let names: HashSet<_> = operations
        .iter()
        .map(|operation| operation["operationId"].as_str().unwrap())
        .collect();
    assert_eq!((operations.len(), names.len()), (26, 26), "{names:?}");
    for operation in operations {
        assert!(
            operation["x-openrunic-permission"].is_string(),
            "{operation}"
        );
    }

    let answers = |path: String, method: &str| {
        let answers = document["paths"][path][method]["responses"].as_object();
        answers.unwrap().keys().cloned().collect::<Vec<_>>()
    };
    assert!(answers(path::sign_order("{id}"), "post").contains(&"200".to_owned()));
    assert!(answers(path::ORDERS.to_owned(), "post").contains(&"201".to_owned()));
}

#[test]
fn an_app_and_the_server_mean_the_same_by_everything_they_send() {
    let page = "page=2&pageSize=10&order=desc";
    let id = NOBODY;
    let days = "from=2026-08-01T00:00:00.000Z&to=2026-08-31T00:00:00.000Z";
    let query = format!("{page}&{days}&patientId={id}&encounterId={id}&orderedById={id}");
    let query = format!("{query}&status=PENDED&category=IMAGING&priority=STAT&sort=scheduledFor");
    query_there_and_back::<OrderQuery>(&format!("{query}&leaveOutClosed=true")).unwrap();
    let query = format!("{page}&patientId={id}&serviceRequestId={id}&status=UNSATISFACTORY");
    let query = format!("{query}&accessionNumber=ACC-1&sort=createdAt");
    query_there_and_back::<SpecimenQuery>(&query).unwrap();
    let query = format!("{page}&{days}&ids={id},{id}&patientId={id}&encounterId={id}");
    let query = format!("{query}&serviceRequestId={id}&status=CORRECTED&category=IMAGING");
    let query =
        format!("{query}&abnormalFlag=CRITICAL&flagged=true&reviewed=false&sort=effectiveAt");
    query_there_and_back::<ReportQuery>(&format!("{query}&leaveOutClosed=true")).unwrap();
    query_there_and_back::<Seen>("unchangedSince=2026-08-14T09:00:00.000Z").unwrap();
    query_there_and_back::<AnalyteQuery>(&format!("{page}&sort=effectiveAt")).unwrap();
    let query = format!("{page}&{days}&patientId={id}&encounterId={id}&serviceRequestId={id}");
    let query = format!("{query}&accessionNumber=ACC-1&studyInstanceUid=1.2.3&status=REGISTERED");
    query_there_and_back::<StudyQuery>(&format!("{query}&sort=createdAt")).unwrap();
    query_there_and_back::<PendingQuery>(&format!("{days}&limit=500")).unwrap();

    let at = "2026-08-14T09:00:00.000Z";
    let correction = json!({
        "priority": "ASAP",
        "specimenTypeCode": "119297000",
        "reasonCodes": ["R50.9", "D64.9"],
        "aoeAnswers": { "fasting": true, "medicines": ["none"] },
        "note": "N",
        "requisitionNumber": "REQ-1",
        "performingLabName": "L",
        "scheduledFor": at,
    });
    let new = json!({
        "patientId": id,
        "encounterId": id,
        "orderedById": id,
        "category": "PROCEDURE",
        "status": "PENDED",
        "intent": "PLAN",
        "code": "C",
        "codeSystem": "S",
        "display": "D",
    });
    there_and_back::<OrderChange>(&correction).unwrap();
    there_and_back::<NewOrder>(&with(new, correction)).unwrap();

    let correction = json!({
        "accessionNumber": "ACC-1",
        "collectionMethodCode": "M",
        "bodySiteCode": "B",
        "collectedAt": at,
        "collectedById": id,
        "containerType": "T",
        "volumeValue": 4.5,
        "volumeUnit": "mL",
        "note": "N",
    });
    let new = json!({
        "patientId": id,
        "serviceRequestId": id,
        "status": "UNSATISFACTORY",
        "typeCode": "C",
        "typeDisplay": "D",
        "receivedAt": at,
        "rejectionReason": "R",
    });
    there_and_back::<SpecimenChange>(&correction).unwrap();
    there_and_back::<NewSpecimen>(&with(new, correction)).unwrap();
    there_and_back::<Rejection>(&json!({ "rejectionReason": "R" })).unwrap();

    let correction = json!({
        "status": "CORRECTED",
        "category": "IMAGING",
        "display": "D",
        "performingLabName": "L",
        "abnormalFlag": "CRITICAL",
        "narrative": "N",
        "rawStorageKey": "K",
        "effectiveAt": at,
    });
    let analyte = json!({
        "sequence": 0,
        "status": "AMENDED",
        "loincCode": "718-7",
        "code": "C",
        "codeSystem": "S",
        "display": "D",
        "valueNumber": 11.2,
        "valueText": "T",
        "valueCode": "V",
        "unit": "g/dL",
        "referenceLow": 12.5,
        "referenceHigh": 16.5,
        "referenceRangeText": "R",
        "interpretationCode": "L",
        "abnormalFlag": "ABNORMAL",
        "effectiveAt": at,
    });
    let new = json!({
        "patientId": id,
        "encounterId": id,
        "serviceRequestId": id,
        "specimenId": id,
        "code": "C",
        "codeSystem": "S",
        "issuedAt": at,
        "results": [analyte],
    });
    there_and_back::<ReportChange>(&correction).unwrap();
    there_and_back::<NewReport>(&with(new, correction)).unwrap();
    for note in [json!("N"), Value::Null] {
        there_and_back::<Review>(&json!({ "reviewNote": note })).unwrap();
    }

    let correction = json!({
        "encounterId": id,
        "serviceRequestId": id,
        "accessionNumber": "ACC-1",
        "description": "D",
        "status": "REGISTERED",
        "numberOfSeries": 5,
        "numberOfInstances": 600,
        "retrieveUrl": "https://pictures.example.invalid/studies/1.2.3",
        "modalities": ["CT", "SR"],
    });
    let new = json!({ "patientId": id, "studyInstanceUid": "1.2.3", "startedAt": at });
    let report = json!({ "diagnosticReportId": id });
    there_and_back::<StudyChange>(&with(correction.clone(), report)).unwrap();
    there_and_back::<NewStudy>(&with(new, correction)).unwrap();

    for processing in ["P", "T", "D"] {
        let sender = json!({
            "sendingApplication": "A",
            "sendingFacility": "B",
            "receivingApplication": "C",
            "receivingFacility": "D",
            "processingId": processing,
            "version": "2.5.1",
        });
        let message = json!({ "immunisationIds": [id], "sender": sender, "controlId": "MSG-1" });
        there_and_back::<NewRegistryMessage>(&message).unwrap();
    }
    let told = json!({ "immunisationIds": [id], "acknowledgement": "MSH|", "reportedAt": at });
    there_and_back::<RegistryAcknowledgement>(&told).unwrap();
}

#[tokio::test]
async fn nothing_is_recorded_that_cannot_be() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let (order, specimen) = (testina.new_order(), testina.new_specimen());
    let (report, study) = (testina.new_report(), testina.new_study("1.2.3"));
    let analyte = |fields: Value| {
        let analyte = json!({
            "sequence": 0, "code": "C", "display": "D", "effectiveAt": "2026-08-10T09:00:00.000Z",
        });
        json!({ "results": [with(analyte, fields)] })
    };
    let unsatisfactory = json!({ "status": "UNSATISFACTORY" });
    let early = json!({
        "collectedAt": "2026-08-10T09:00:00.001Z", "receivedAt": "2026-08-10T09:00:00.000Z",
    });
    let same = json!([{ "sequence": 3 }, { "sequence": 4 }, { "sequence": 3 }]);
    let same = same.as_array().unwrap().iter();
    let same: Vec<_> = same
        .map(|fields| analyte(fields.clone())["results"][0].clone())
        .collect();
    let before = clinic.records().await;
    for (address, new, fields, place) in [
        (
            path::ORDERS,
            &order,
            json!({ "patientId": "not-one" }),
            "patientId",
        ),
        (path::ORDERS, &order, json!({ "code": "" }), "code"),
        (
            path::ORDERS,
            &order,
            json!({ "display": "x".repeat(513) }),
            "display",
        ),
        (path::ORDERS, &order, json!({ "status": "LOST" }), "status"),
        (
            path::ORDERS,
            &order,
            json!({ "reasonCodes": ["R50.9", ""] }),
            "reasonCodes.1",
        ),
        (
            path::ORDERS,
            &order,
            json!({ "reasonCodes": vec!["R"; 65] }),
            "reasonCodes",
        ),
        (
            path::ORDERS,
            &order,
            json!({ "aoeAnswers": "yes" }),
            "aoeAnswers",
        ),
        (
            path::ORDERS,
            &order,
            json!({ "scheduledFor": "tomorrow" }),
            "scheduledFor",
        ),
        (
            path::SPECIMENS,
            &specimen,
            unsatisfactory,
            "rejectionReason",
        ),
        (path::SPECIMENS, &specimen, early, "receivedAt"),
        (
            path::SPECIMENS,
            &specimen,
            json!({ "volumeValue": 0 }),
            "volumeValue",
        ),
        // The table would make the first of these a specimen of nothing, and has no room for the second.
        (
            path::SPECIMENS,
            &specimen,
            json!({ "volumeValue": 0.000_4 }),
            "volumeValue",
        ),
        (
            path::SPECIMENS,
            &specimen,
            json!({ "volumeValue": 1e7 }),
            "volumeValue",
        ),
        (
            path::SPECIMENS,
            &specimen,
            json!({ "accessionNumber": "" }),
            "accessionNumber",
        ),
        (
            path::RESULTS,
            &report,
            json!({ "results": same }),
            "results.2.sequence",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "sequence": -1 })),
            "results.0.sequence",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "sequence": 2_147_483_648_u32 })),
            "results.0.sequence",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "valueNumber": 0.000_000_4 })),
            "results.0.valueNumber",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "valueNumber": 1e300 })),
            "results.0.valueNumber",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "referenceLow": -1e12 })),
            "results.0.referenceLow",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "referenceHigh": 1e12 })),
            "results.0.referenceHigh",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "code": "" })),
            "results.0.code",
        ),
        (
            path::RESULTS,
            &report,
            analyte(json!({ "effectiveAt": null })),
            "results.0.effectiveAt",
        ),
        (
            path::RESULTS,
            &report,
            json!({ "abnormalFlag": "ODD" }),
            "abnormalFlag",
        ),
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "studyInstanceUid": "one" }),
            "studyInstanceUid",
        ),
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "studyInstanceUid": "1..2" }),
            "studyInstanceUid",
        ),
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "modalities": [] }),
            "modalities",
        ),
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "retrieveUrl": "here" }),
            "retrieveUrl",
        ),
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "numberOfSeries": -1 }),
            "numberOfSeries",
        ),
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "numberOfInstances": 2_147_483_648_u32 }),
            "numberOfInstances",
        ),
        // Digits of another alphabet are none in an identifier.
        (
            path::IMAGING_STUDIES,
            &study,
            json!({ "studyInstanceUid": "1.\u{0662}" }),
            "studyInstanceUid",
        ),
    ] {
        let answer = doctor
            .post(address, &with(new.clone(), fields.clone()))
            .await;
        let issues = refused(&answer, 422).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, [place], "{address} {fields}: {answer}");
    }
    assert_eq!(clinic.records().await, before);
}

#[tokio::test]
async fn numbers_and_times_are_kept_as_they_are_up_to_the_last_one_there_is_room_for() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let last = "9999-12-30T22:00:00.000Z";
    for volume in [0.001, 9_999_999.999] {
        let new = with(
            testina.new_specimen(),
            json!({ "volumeValue": volume, "collectedAt": last }),
        );
        let answer = doctor.post(path::SPECIMENS, &new).await;
        says(
            &answer,
            201,
            &json!({ "volumeValue": volume, "collectedAt": last }),
        );
        let specimen: SpecimenAnswer = told(&answer, 201);
        for none in [0.000_4, 1e7] {
            let change = json!({ "volumeValue": none });
            let answer = doctor.patch(&path::specimen(specimen.id), &change).await;
            assert_eq!(refused(&answer, 422).errors[0].path, "volumeValue");
        }
    }
    let values = [
        0.0,
        0.000_001,
        -0.000_001,
        999_999_999_999.0,
        -999_999_999_999.0,
    ];
    let results = values.iter().zip(0..).map(|(value, sequence)| {
        json!({
            "sequence": sequence,
            "code": "C",
            "display": "D",
            "valueNumber": value,
            "effectiveAt": last,
        })
    });
    let new = json!({ "results": results.collect::<Vec<_>>() });
    let answer = doctor
        .post(path::RESULTS, &with(testina.new_report(), new))
        .await;
    let report: ReportAnswer = told(&answer, 201);
    let page = doctor.get(&path::analytes(report.id)).await;
    let page: Page<AnalyteAnswer> = told(&page, 200);
    let kept: Vec<_> = page
        .data
        .iter()
        .filter_map(|analyte| analyte.value_number)
        .collect();
    assert_eq!(kept, values);
}

#[tokio::test]
async fn nothing_that_is_sent_is_a_fault_of_the_server() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let testina = clinic.testina;
    let dose: Immunization = clinic.add(testina.new_dose(), json!({})).await;
    let nothing = "a\u{0}b";
    let before = clinic.records().await;
    for (address, new, fields) in [
        (
            path::ORDERS,
            testina.new_order(),
            json!({ "note": nothing }),
        ),
        (
            path::ORDERS,
            testina.new_order(),
            json!({ "aoeAnswers": { "why": [nothing] } }),
        ),
        (
            path::ORDERS,
            testina.new_order(),
            json!({ "scheduledFor": "0000-01-01T00:00:00.000Z" }),
        ),
        (
            path::ORDERS,
            testina.new_order(),
            json!({ "scheduledFor": "9999-12-31T23:59:59.000-12:00" }),
        ),
        (
            path::RESULTS,
            testina.new_report(),
            json!({ "effectiveAt": "0000-01-01T00:00:00.000Z" }),
        ),
        (
            path::REGISTRY_MESSAGE,
            message_about(&[dose.id]),
            json!({ "controlId": nothing }),
        ),
        // The standard has a way to write any character, so it is in the answer although nobody sees it there.
        (
            path::REGISTRY_ACKNOWLEDGEMENT,
            answer_about(&[dose.id], AcknowledgementCode::Error, None),
            json!({ "acknowledgement": "MSH|^~\\&|A|B|C|D|||ACK|1|P|2.5.1\rMSA|AE|1|a\\X00\\b" }),
        ),
        (
            path::REGISTRY_ACKNOWLEDGEMENT,
            answer_about(&[dose.id], AcknowledgementCode::Accepted, None),
            json!({ "acknowledgement": "MSH|^~\\&|A|B|C|D|||ACK|1|P|2.5.1\rMSA|AA|a\\X00\\b" }),
        ),
    ] {
        let answer = doctor.post(address, &with(new, fields.clone())).await;
        assert_eq!(answer.status, 422, "{address} {fields}: {answer}");
    }
    assert_eq!(clinic.records().await, before);

    for question in [
        format!("{}?accessionNumber=%00", path::SPECIMENS),
        format!("{}?studyInstanceUid=%00", path::IMAGING_STUDIES),
        format!("{}?from=0000-01-01T00:00:00.000Z", path::ORDERS),
        format!("{}?to=9999-12-30T22:00:00.000Z", path::PENDING_DOSES),
        format!("{}?page=4294967295&pageSize=100", path::RESULTS),
        path::order("not-one"),
    ] {
        let answer = doctor.get(&question).await;
        assert!(answer.status < 500, "{question}: {answer}");
    }
}
