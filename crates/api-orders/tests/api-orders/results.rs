//! Results: what comes back from the laboratory, who looks at it, and what is off their list then.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

use openrunic_api_core::testing::{Demo, Person};
use openrunic_api_core::{Actor, Kind, Page, Principal};
use openrunic_api_orders::{
    path,
    results::{AnalyteAnswer, ReportAnswer},
    routes,
};
use openrunic_database::tables::{
    inbox::{Task, TaskStatus},
    orders::{
        AbnormalFlag, DiagnosticReport, DiagnosticReportStatus, ResultObservation, ServiceRequest,
        ServiceRequestStatus, Specimen,
    },
};
use openrunic_database::testing::{APPLICATION, address, administer};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::{
    io::{self, AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    spawn,
};
use url::Url;
use uuid::Uuid;

use crate::support::{Clinic, NOBODY, changes_only, finds, just, refused, says, told, with, wrong};

/// A report about Testina with this to say about it.
async fn report(clinic: &Clinic, more: Value) -> DiagnosticReport {
    clinic.add(clinic.testina.new_report(), more).await
}

#[tokio::test]
async fn a_report_gets_the_usual_where_nothing_is_said() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let new = clinic.testina.new_report();
    let answer = doctor.post(path::RESULTS, &new).await;
    let report: ReportAnswer = told(&answer, 201);
    // The laboratory has not said when it was, so it was now. That is by the clock of the database.
    assert_eq!((*report.created_at - *report.issued_at).as_mins(), 0);
    let address = path::result(report.id);
    assert_eq!(answer.header("location"), address);

    let usual = json!({
        "id": report.id,
        "encounterId": null,
        "serviceRequestId": null,
        "specimenId": null,
        "status": "FINAL",
        "category": "LAB",
        "codeSystem": "http://loinc.org",
        "performingLabName": null,
        "abnormalFlag": "NORMAL",
        "narrative": null,
        "rawStorageKey": null,
        "effectiveAt": null,
        "issuedAt": report.issued_at,
        "reviewedById": null,
        "reviewedAt": null,
        "reviewNote": null,
        "analyteCount": 0,
        "unsettledCount": 0,
        "unjudgedCount": 0,
        "mostAbnormal": null,
        "createdAt": report.created_at,
        "updatedAt": report.updated_at,
    });
    assert_eq!(told::<Value>(&answer, 201), with(new, usual));
    assert_eq!(
        told::<ReportAnswer>(&doctor.get(&address).await, 200),
        report
    );
    // Nothing was measured one by one, and nothing is made up.
    let analytes = doctor.get(&path::analytes(report.id)).await;
    assert_eq!(told::<Page<AnalyteAnswer>>(&analytes, 200).data, []);
}

#[tokio::test]
async fn a_report_is_recorded_together_with_everything_that_was_measured() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), json!({})).await;
    let specimen: Specimen = clinic.add(clinic.testina.new_specimen(), json!({})).await;
    let all = json!({
        "encounterId": clinic.testina.visit,
        "serviceRequestId": order.id,
        "specimenId": specimen.id,
        "status": "PRELIMINARY",
        "category": "PROCEDURE",
        "codeSystem": "http://example.invalid/codes",
        "performingLabName": "Testville Reference Lab",
        "abnormalFlag": "CRITICAL",
        "narrative": "Haemoglobin is low.",
        "rawStorageKey": "results/raw/000114.hl7",
        "effectiveAt": "2026-08-12T08:00:00.000Z",
        "issuedAt": "2026-08-12T10:00:00.000Z",
    });
    let all = with(clinic.testina.new_report(), all);
    let least = json!({
        "sequence": 0,
        "code": "789-8",
        "display": "Erythrocytes",
        "effectiveAt": "2026-08-12T08:30:00.000Z",
    });
    let most = json!({
        "sequence": 1,
        "status": "PRELIMINARY",
        "loincCode": "718-7",
        "code": "HGB",
        "codeSystem": "http://example.invalid/codes",
        "display": "Haemoglobin",
        "valueNumber": 11.2,
        "valueText": "11.2",
        "valueCode": "LOW",
        "unit": "g/dL",
        "referenceLow": 12.5,
        "referenceHigh": 16.5,
        "referenceRangeText": "12.5 to 16.5",
        "interpretationCode": "L",
        "abnormalFlag": "ABNORMAL",
        "effectiveAt": "2026-08-12T08:00:00.000Z",
    });
    // The laboratory sends them in any order it likes.
    let results = json!({ "results": [most, least] });
    let answer = doctor
        .post(path::RESULTS, &with(all.clone(), results))
        .await;
    says(&answer, 201, &all);
    says(&doctor.get(answer.header("location")).await, 200, &all);

    let report = told::<ReportAnswer>(&answer, 201).id;
    let page = doctor.get(&path::analytes(report)).await;
    let page: Page<Value> = told(&page, 200);
    let [first, second] = &page.data[..] else {
        panic!("{:?}", page.data);
    };
    let of_the_report = |analyte: &Value| {
        json!({
            "id": analyte["id"],
            "diagnosticReportId": report,
            "patientId": clinic.testina.patient,
            "createdAt": analyte["createdAt"],
            "updatedAt": analyte["updatedAt"],
        })
    };
    let usual = json!({
        "status": "FINAL",
        "loincCode": null,
        "codeSystem": "http://loinc.org",
        "valueNumber": null,
        "valueText": null,
        "valueCode": null,
        "unit": null,
        "referenceLow": null,
        "referenceHigh": null,
        "referenceRangeText": null,
        "interpretationCode": null,
        "abnormalFlag": "NORMAL",
    });
    // Neither was measured before.
    let least = with(least, json!({ "previous": [] }));
    let most = with(most, json!({ "previous": [] }));
    assert_eq!(first, &with(with(least, usual), of_the_report(first)));
    assert_eq!(second, &with(most, of_the_report(second)));
}

#[tokio::test]
async fn an_analyte_that_cannot_be_recorded_keeps_the_whole_report_out() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let analyte = |sequence, day: &str| {
        json!({
            "sequence": sequence,
            "code": "718-7",
            "display": "Haemoglobin",
            "valueNumber": 11.2,
            "effectiveAt": format!("{day}T08:00:00.000Z"),
        })
    };
    let before = clinic.records().await;
    // It is only the table that has no room for the year 0.
    let results = json!({ "results": [analyte(0, "2026-08-12"), analyte(1, "0000-01-01")] });
    let answer = doctor
        .post(path::RESULTS, &with(clinic.testina.new_report(), results))
        .await;
    assert_eq!(answer.status, 422, "{answer}");
    assert_eq!(clinic.records().await, before);
}

#[tokio::test]
async fn a_correction_of_a_report_changes_what_it_names_and_nothing_else() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let address = path::result(report(&clinic, json!({})).await.id);
    for change in [
        json!({
            "status": "CORRECTED",
            "category": "IMAGING",
            "display": "CBC panel, corrected",
            "performingLabName": "Testville Reference Lab",
            "abnormalFlag": "CRITICAL",
            "narrative": "Corrected haemoglobin.",
            "rawStorageKey": "results/raw/000115.hl7",
            "effectiveAt": "2026-08-13T10:00:00.000Z",
        }),
        json!({ "status": "AMENDED" }),
        json!({ "effectiveAt": "2026-08-14T10:00:00.000Z" }),
    ] {
        changes_only(&doctor, &address, &change).await;
    }
}

/// Every state a report can be in, and where it leaves an order that was sent.
const NEWS: [(DiagnosticReportStatus, Option<ServiceRequestStatus>); 9] = [
    (
        DiagnosticReportStatus::Registered,
        Some(ServiceRequestStatus::InProgress),
    ),
    (
        DiagnosticReportStatus::Partial,
        Some(ServiceRequestStatus::InProgress),
    ),
    (
        DiagnosticReportStatus::Preliminary,
        Some(ServiceRequestStatus::InProgress),
    ),
    (
        DiagnosticReportStatus::Final,
        Some(ServiceRequestStatus::Resulted),
    ),
    (
        DiagnosticReportStatus::Amended,
        Some(ServiceRequestStatus::Resulted),
    ),
    (
        DiagnosticReportStatus::Corrected,
        Some(ServiceRequestStatus::Resulted),
    ),
    (
        DiagnosticReportStatus::Appended,
        Some(ServiceRequestStatus::Resulted),
    ),
    (DiagnosticReportStatus::Cancelled, None),
    (DiagnosticReportStatus::EnteredInError, None),
];

/// An order for Testina in this state, which was sent.
async fn sent(clinic: &Clinic, status: ServiceRequestStatus) -> Uuid {
    let sent = json!({ "status": status, "transmittedAt": "2026-08-10T09:00:00.000Z" });
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), sent).await;
    order.id
}

#[tokio::test]
async fn a_report_says_at_its_order_how_far_that_has_got() {
    use ServiceRequestStatus::{InProgress, Resulted, Signed, Transmitted};
    let clinic = Clinic::open().await;
    // A laboratory has never seen anybody it reports on.
    let laboratory = clinic.colleague_at("RIV").await;
    let doctor = clinic.doctor();
    let state = async |order| clinic.row::<ServiceRequest>(order).await.status;
    for (status, expected) in NEWS {
        for before in [Signed, Transmitted, InProgress, Resulted] {
            let order = sent(&clinic, before).await;
            let there: ServiceRequest = clinic.row(order).await;
            let named = json!({ "serviceRequestId": order, "status": status });
            let new = with(clinic.testina.new_report(), named);
            let answer = laboratory.post(path::RESULTS, &new).await;
            told::<ReportAnswer>(&answer, 201);
            let what = format!("{status:?} for one that was {before:?}");
            let now: ServiceRequest = clinic.row(order).await;
            // What comes after the result does not take it back.
            let expected = expected.filter(|_| before != Resulted);
            assert_eq!(now.status, expected.unwrap_or(before), "{what}");
            if now.status == before {
                assert_eq!(now, there, "{what}: there is nothing to write down");
            }
        }
        // The same when it was there and has changed.
        let (order, other) = match expected {
            Some(InProgress) => (Resulted, DiagnosticReportStatus::Final),
            _ => (InProgress, DiagnosticReportStatus::Partial),
        };
        let order = sent(&clinic, order).await;
        let there = json!({ "serviceRequestId": order, "status": other });
        let address = path::result(report(&clinic, there).await.id);
        let change = json!({ "status": status });
        told::<ReportAnswer>(&doctor.patch(&address, &change).await, 200);
        let expected = expected.unwrap_or(Transmitted);
        assert_eq!(state(order).await, expected, "changed to {status:?}");
    }
}

#[tokio::test]
async fn an_order_whose_report_was_taken_back_waits_for_its_result_again() {
    use ServiceRequestStatus::{InProgress, Resulted, Signed, Transmitted};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    for how in ["CANCELLED", "ENTERED_IN_ERROR", "PRELIMINARY"] {
        // What else there is about the order, and where that leaves it.
        for (others, expected) in [
            (&[][..], Transmitted),
            (&["CANCELLED"], Transmitted),
            (&["PRELIMINARY"], InProgress),
            (&["PRELIMINARY", "AMENDED"], Resulted),
            (&["CORRECTED", "REGISTERED"], Resulted),
        ] {
            let order = sent(&clinic, Resulted).await;
            for status in others {
                let other = json!({ "serviceRequestId": order, "status": status });
                report(&clinic, other).await;
            }
            // One in the chart of somebody else is a mistake and says nothing about this order.
            let elsewhere = json!({ "serviceRequestId": order });
            let elsewhere = with(clinic.dummonde.new_report(), elsewhere);
            clinic.add::<DiagnosticReport>(elsewhere, json!({})).await;

            let wrong = report(&clinic, json!({ "serviceRequestId": order })).await;
            let change = json!({ "status": how });
            let answer = doctor.patch(&path::result(wrong.id), &change).await;
            told::<ReportAnswer>(&answer, 200);
            let now: ServiceRequest = clinic.row(order).await;
            let expected = match expected {
                // It is still there, and says that somebody is working on it.
                Transmitted if how == "PRELIMINARY" => InProgress,
                expected => expected,
            };
            assert_eq!(now.status, expected, "{how}, and there is {others:?}");
        }
    }
    // It was signed, and handed to the patient on paper.
    let order = json!({ "status": Resulted });
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), order).await;
    let wrong = report(&clinic, json!({ "serviceRequestId": order.id })).await;
    let change = json!({ "status": "ENTERED_IN_ERROR" });
    let answer = doctor.patch(&path::result(wrong.id), &change).await;
    told::<ReportAnswer>(&answer, 200);
    let now: ServiceRequest = clinic.row(order.id).await;
    assert_eq!(now.status, Signed);
}

#[tokio::test]
async fn a_report_leaves_an_order_alone_that_does_not_wait_for_it() {
    use ServiceRequestStatus::{Cancelled, Completed, Draft, EnteredInError, Pended, Resulted};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let record = async |chart: Value, order: Uuid| {
        let new = with(chart, json!({ "serviceRequestId": order }));
        told::<ReportAnswer>(&doctor.post(path::RESULTS, &new).await, 201).id
    };
    let unchanged = async |order: &ServiceRequest| {
        let now: ServiceRequest = clinic.row(order.id).await;
        assert_eq!(&now, order);
    };
    // Nobody has signed it, or it is over.
    for status in [Draft, Pended, Completed, Cancelled, EnteredInError] {
        let status = json!({ "status": status });
        let order: ServiceRequest = clinic.add(clinic.testina.new_order(), status).await;
        record(clinic.testina.new_report(), order.id).await;
        unchanged(&order).await;
    }
    // It is for somebody else.
    let order: ServiceRequest = clinic.row(sent(&clinic, Resulted).await).await;
    record(clinic.dummonde.new_report(), order.id).await;
    unchanged(&order).await;
    // The report says what it said before about how certain it is. A preliminary one has come since.
    let there = json!({ "serviceRequestId": order.id, "status": "PRELIMINARY" });
    let there = path::result(report(&clinic, there).await.id);
    let change = json!({ "status": "PRELIMINARY", "performingLabName": "Testville Reference Lab" });
    told::<ReportAnswer>(&doctor.patch(&there, &change).await, 200);
    unchanged(&order).await;
}

#[tokio::test]
async fn who_has_looked_at_a_report_cannot_be_corrected() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let report = report(&clinic, json!({})).await;
    let address = path::result(report.id);
    for change in [
        json!({ "reviewedAt": "2026-08-13T10:00:00.000Z" }),
        json!({ "reviewedById": clinic.testina.doctor }),
        json!({ "reviewNote": "Mine." }),
        json!({ "patientId": clinic.dummonde.patient }),
        json!({ "results": [] }),
    ] {
        let named = with(
            json!({ "narrative": "And something else." }),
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
    assert_eq!(clinic.row::<DiagnosticReport>(report.id).await, report);
}

#[tokio::test]
async fn reports_are_found_by_what_they_say_and_by_whether_anybody_has_looked() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), json!({})).await;
    let first = json!({
        "serviceRequestId": order.id,
        "issuedAt": "2026-08-12T09:00:00.000Z",
        "createdAt": "2026-08-20T09:00:00.000Z",
    });
    let one = report(&clinic, first).await.id;
    let second = json!({
        "encounterId": clinic.dummonde.visit,
        "status": "PRELIMINARY",
        "category": "IMAGING",
        "abnormalFlag": "CRITICAL",
        "issuedAt": "2026-08-18T09:00:00.000Z",
        "effectiveAt": "2026-08-18T08:00:00.000Z",
        "reviewedAt": "2026-08-18T12:00:00.000Z",
        "reviewedById": clinic.dummonde.doctor,
        "createdAt": "2026-08-19T09:00:00.000Z",
    });
    let second: DiagnosticReport = clinic.add(clinic.dummonde.new_report(), second).await;
    let two = second.id;
    let of_testina = format!("patientId={}", clinic.testina.patient);
    let of_the_visit = format!("encounterId={}", clinic.dummonde.visit);
    let of_the_order = format!("serviceRequestId={}", order.id);
    let questions: [(&str, &[Uuid]); 22] = [
        ("", &[one, two]),
        (&of_testina, &[one]),
        (&of_the_visit, &[two]),
        (&of_the_order, &[one]),
        ("status=PRELIMINARY", &[two]),
        ("status=CANCELLED", &[]),
        ("category=IMAGING", &[two]),
        ("abnormalFlag=CRITICAL", &[two]),
        ("flagged=true", &[two]),
        ("flagged=false", &[one]),
        ("reviewed=false", &[one]),
        ("reviewed=true", &[two]),
        ("from=2026-08-18T09:00:00.000Z", &[two]),
        ("to=2026-08-18T09:00:00.000Z", &[one]),
        ("sort=issuedAt", &[one, two]),
        ("sort=issuedAt&order=desc", &[two, one]),
        // Without a time it is not the first of all, it is unknown.
        ("sort=effectiveAt", &[two, one]),
        ("sort=effectiveAt&order=desc", &[one, two]),
        ("sort=createdAt", &[two, one]),
        ("sort=createdAt&order=desc", &[one, two]),
        ("reviewed=false&abnormalFlag=CRITICAL", &[]),
        ("reviewed=false&flagged=true", &[]),
    ];
    finds(&doctor, path::RESULTS, &[one, two], &questions).await;
}

#[tokio::test]
async fn a_set_of_reports_is_answered_with_those_that_are_there() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let one = report(&clinic, json!({ "issuedAt": "2026-08-18T09:00:00.000Z" }))
        .await
        .id;
    let two = report(&clinic, json!({ "issuedAt": "2026-08-12T09:00:00.000Z" }))
        .await
        .id;
    // An app writes the comma as `%2C`, a person as a comma.
    for comma in [",", "%2C"] {
        let ids = [one, NOBODY, two].map(|id| id.to_string()).join(comma);
        let answer = doctor.get(&format!("{}?ids={ids}", path::RESULTS)).await;
        let page: Page<ReportAnswer> = told(&answer, 200);
        let found: Vec<_> = page.data.iter().map(|report| report.id).collect();
        assert_eq!(found, [two, one]);
        assert_eq!(page.page.total, 2);
    }

    let more_than_a_page = vec![one.to_string(); 101].join(",");
    for ids in [
        String::new(),
        format!("{one},"),
        "not-one".to_owned(),
        more_than_a_page,
    ] {
        let answer = doctor.get(&format!("{}?ids={ids}", path::RESULTS)).await;
        let issues = refused(&answer, 400).errors;
        assert!(!issues.is_empty(), "{answer}");
        assert!(
            issues.iter().all(|issue| issue.path.starts_with("ids")),
            "{answer}"
        );
    }
}

#[tokio::test]
async fn the_analytes_of_a_report_come_in_its_own_order_and_in_pages() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let wanted = report(&clinic, json!({})).await.id;
    let other = report(&clinic, json!({})).await.id;
    let analyte = async |report: Uuid, sequence: i32, effective: &str, created: &str| {
        let analyte = json!({
            "diagnosticReportId": report,
            "patientId": clinic.testina.patient,
            "sequence": sequence,
            "code": "718-7",
            "display": "Haemoglobin",
            "effectiveAt": effective,
            "createdAt": created,
        });
        clinic
            .demo
            .insert::<ResultObservation>(&analyte)
            .await
            .unwrap()
            .id
    };
    let (early, middle, late) = (
        "2026-08-12T08:00:00.000Z",
        "2026-08-13T08:00:00.000Z",
        "2026-08-14T08:00:00.000Z",
    );
    let one = analyte(wanted, 1, late, middle).await;
    let two = analyte(wanted, 2, early, late).await;
    let ten = analyte(wanted, 10, middle, early).await;
    analyte(other, 0, early, early).await;

    for (query, expected, total) in [
        ("", vec![one, two, ten], 3),
        ("?sort=sequence&order=desc", vec![ten, two, one], 3),
        ("?sort=effectiveAt", vec![two, ten, one], 3),
        ("?sort=effectiveAt&order=desc", vec![one, ten, two], 3),
        ("?sort=createdAt", vec![ten, one, two], 3),
        ("?sort=createdAt&order=desc", vec![two, one, ten], 3),
        ("?pageSize=2", vec![one, two], 3),
        ("?pageSize=2&page=2", vec![ten], 3),
        ("?pageSize=2&page=3", vec![], 3),
    ] {
        let answer = doctor
            .get(&format!("{}{query}", path::analytes(wanted)))
            .await;
        let page: Page<AnalyteAnswer> = told(&answer, 200);
        let found: Vec<_> = page.data.iter().map(|analyte| analyte.id).collect();
        assert_eq!((found, page.page.total), (expected, total), "{query}");
    }
}

/// A potassium, and what else there is to say about it.
fn potassium(sequence: i32, value: f64, more: Value) -> Value {
    let analyte = json!({
        "sequence": sequence,
        "code": "2823-3",
        "display": "Potassium",
        "valueNumber": value,
        "unit": "mmol/L",
        "referenceLow": 3.5,
        "referenceHigh": 5.1,
        "effectiveAt": "2026-08-12T08:00:00.000Z",
    });
    with(analyte, more)
}

/// An analyte of which these fields are not sent.
fn without(mut analyte: Value, fields: &[&str]) -> Value {
    let all = analyte.as_object_mut().unwrap();
    all.retain(|name, _| !fields.contains(&name.as_str()));
    analyte
}

#[tokio::test]
async fn a_report_says_which_of_its_values_is_furthest_from_normal() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let sodium = |sequence, flag| {
        json!({
            "sequence": sequence,
            "code": "2951-2",
            "display": "Sodium",
            "valueText": "see comment",
            "valueCode": "SEE",
            "abnormalFlag": flag,
            "effectiveAt": "2026-08-12T08:00:00.000Z",
        })
    };
    let found = |value: f64, flag| {
        json!({
            "display": "Potassium",
            "valueNumber": value,
            "valueText": null,
            "valueCode": null,
            "unit": "mmol/L",
            "referenceLow": 3.5,
            "referenceHigh": 5.1,
            "interpretationCode": null,
            "abnormalFlag": flag,
        })
    };
    let said = json!({ "abnormalFlag": "CRITICAL" });
    let mut reports = Vec::new();
    for (results, worst) in [
        (json!([]), Value::Null),
        // The limits themselves are normal.
        (
            json!([potassium(0, 3.5, json!({})), potassium(1, 5.1, json!({}))]),
            Value::Null,
        ),
        // Not the first that is out of its range, and the first of two that are critical, whichever was sent first.
        (
            json!([
                potassium(2, 6.4, said.clone()),
                sodium(0, "ABNORMAL"),
                potassium(1, 6.2, said.clone()),
            ]),
            found(6.2, "CRITICAL"),
        ),
        // The laboratory has sent no flag.
        (
            json!([sodium(0, "NORMAL"), potassium(1, 3.4, json!({}))]),
            found(3.4, "ABNORMAL"),
        ),
        (
            json!([potassium(0, 5.2, json!({}))]),
            found(5.2, "ABNORMAL"),
        ),
        // A flag stands also where the number says nothing.
        (
            json!([potassium(0, 4.2, said.clone())]),
            found(4.2, "CRITICAL"),
        ),
        // One that is out of its limits says more than one that the laboratory has only marked, whichever was sent first.
        (
            json!([
                sodium(0, "ABNORMAL"),
                potassium(1, 4.2, json!({ "abnormalFlag": "ABNORMAL" })),
                potassium(2, 5.6, json!({})),
                potassium(3, 5.7, json!({})),
            ]),
            found(5.6, "ABNORMAL"),
        ),
        (
            json!([
                potassium(0, 4.2, said.clone()),
                potassium(1, 3.4, said.clone())
            ]),
            found(3.4, "CRITICAL"),
        ),
        // It does not take the place of one that is further from normal.
        (
            json!([
                potassium(0, 5.6, json!({})),
                potassium(1, 4.2, said.clone())
            ]),
            found(4.2, "CRITICAL"),
        ),
        // Whatever was not measured, or was somebody else's, is not a finding, however far it is from normal.
        (
            json!([
                potassium(0, 9.1, with(said.clone(), json!({ "status": "CANCELLED" }))),
                potassium(1, 9.2, with(said, json!({ "status": "ENTERED_IN_ERROR" }))),
                potassium(2, 5.3, json!({ "status": "CORRECTED" })),
            ]),
            found(5.3, "ABNORMAL"),
        ),
        (
            json!([potassium(0, 9.3, json!({ "status": "ENTERED_IN_ERROR" }))]),
            Value::Null,
        ),
        (
            json!([sodium(0, "ABNORMAL")]),
            json!({
                "display": "Sodium",
                "valueNumber": null,
                "valueText": "see comment",
                "valueCode": "SEE",
                "unit": null,
                "referenceLow": null,
                "referenceHigh": null,
                "interpretationCode": null,
                "abnormalFlag": "ABNORMAL",
            }),
        ),
    ] {
        let expected = json!({
            "analyteCount": results.as_array().map(Vec::len),
            "mostAbnormal": worst,
        });
        let new = with(clinic.testina.new_report(), json!({ "results": results }));
        let answer = doctor.post(path::RESULTS, &new).await;
        says(&answer, 201, &expected);
        let address = answer.header("location");
        says(&doctor.get(address).await, 200, &expected);
        let change = json!({ "display": "Corrected" });
        says(&doctor.patch(address, &change).await, 200, &expected);
        reports.push((told::<ReportAnswer>(&answer, 201).id, expected));
    }

    // In a list each has its own, and signing one off does not change what was measured.
    let ids: Vec<_> = reports.iter().map(|(id, _)| id.to_string()).collect();
    let list = format!("{}?ids={}", path::RESULTS, ids.join(","));
    let page: Page<Value> = told(&doctor.get(&list).await, 200);
    assert_eq!(page.data.len(), reports.len());
    for (id, expected) in reports {
        let mut listed = page.data.iter();
        let listed = listed.find(|report| report["id"] == json!(id)).unwrap();
        assert_eq!(listed["analyteCount"], expected["analyteCount"]);
        assert_eq!(listed["mostAbnormal"], expected["mostAbnormal"]);
        says(
            &just(&doctor, &path::review_result(id)).await,
            200,
            &expected,
        );
    }
}

/// A laboratory can mark a value and say nothing about the report, and the other way round.
#[tokio::test]
async fn a_report_is_as_far_from_normal_as_the_worst_that_is_said_of_it() {
    use AbnormalFlag::{Abnormal, Critical, Normal};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let marked = |flag| json!({ "abnormalFlag": flag });
    for (values, worst) in [
        (vec![], Normal),
        (vec![json!({})], Normal),
        (vec![marked(Normal), marked(Abnormal)], Abnormal),
        (
            vec![marked(Abnormal), marked(Critical), marked(Normal)],
            Critical,
        ),
        (vec![json!({ "valueNumber": 5.2 })], Abnormal),
        (vec![json!({ "interpretationCode": "HH" })], Critical),
        (
            vec![with(marked(Critical), json!({ "status": "CANCELLED" }))],
            Normal,
        ),
    ] {
        let places = (0..).zip(values);
        let results: Vec<_> = places.map(|(at, more)| potassium(at, 4.2, more)).collect();
        let new = with(clinic.testina.new_report(), json!({ "results": results }));
        let silent: ReportAnswer = told(&doctor.post(path::RESULTS, &new).await, 201);
        assert_eq!(silent.abnormal_flag, worst, "{new}");
        for whole in [Normal, Abnormal, Critical] {
            let said = json!({ "abnormalFlag": whole });
            let flag = whole.max(worst);
            let new = with(new.clone(), said.clone());
            let report: ReportAnswer = told(&doctor.post(path::RESULTS, &new).await, 201);
            assert_eq!(report.abnormal_flag, flag, "{new}");
            // It is the same when the laboratory says it later.
            let correction = doctor.patch(&path::result(silent.id), &said).await;
            let corrected: ReportAnswer = told(&correction, 200);
            assert_eq!(corrected.abnormal_flag, flag, "{new}");
        }
    }
}

/// Every report of the practice of which this is so, page by page.
async fn every(doctor: &Person<'_>, question: &str) -> Vec<ReportAnswer> {
    let mut all = Vec::new();
    loop {
        let page = all.len() / 100 + 1;
        let address = format!("{}?pageSize=100&page={page}{question}", path::RESULTS);
        let found: Page<ReportAnswer> = told(&doctor.get(&address).await, 200);
        all.extend(found.data);
        if page as u64 >= found.page.total_pages {
            assert_eq!(all.len() as u64, found.page.total, "{question}");
            return all;
        }
    }
}

/// The dashboard counts them and the queue puts them first. So the list and the answer say the same of every report, whatever
/// stands beside a number.
#[tokio::test]
async fn the_reports_that_are_not_normal_can_be_listed_by_themselves() {
    use AbnormalFlag::{Abnormal, Critical, Normal};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let critical = json!({ "abnormalFlag": "CRITICAL" });
    let taken_back = with(critical.clone(), json!({ "status": "CANCELLED" }));
    let (usual, high) = (potassium(0, 4.2, json!({})), potassium(1, 5.2, json!({})));
    let mut results = vec![
        json!([]),
        json!([usual, high]),
        json!([potassium(0, 4.2, critical)]),
        json!([potassium(0, 9.1, taken_back)]),
    ];
    let words = [
        "",
        "<3.5",
        "<= 3.5",
        ">5.1",
        "≥5.1",
        " >5.2 mmol/L",
        "< 4.2",
        "haemolysed",
        "3.5 > x",
        "5.1 < x",
    ];
    let codes = ["", "N", " N ", "H", "\u{a0}LL\t", "h", "<", " > ", "TOX"];
    for value in [3.4, 3.5, 4.2, 5.1, 5.2] {
        for beside in words.map(|words| codes.map(|code| (words, code))).concat() {
            let (words, code) = beside;
            // What is written for it can also stand where a code would.
            let written = ["valueText", "valueCode"][results.len() / 4 % 2];
            let analyte = json!({ written: words, "interpretationCode": code });
            let mut left_out = Vec::new();
            left_out.extend(words.is_empty().then_some(written));
            left_out.extend(code.is_empty().then_some("interpretationCode"));
            // Not every value has both of its limits.
            left_out.extend(["referenceLow", "referenceHigh"].get(results.len() % 4));
            results.push(json!([without(potassium(0, value, analyte), &left_out)]));
        }
    }
    for (number, results) in results.into_iter().enumerate() {
        // Now and then the laboratory says something about the whole report as well.
        let whole = match number % 50 {
            0 => Abnormal,
            1 => Critical,
            _ => Normal,
        };
        let said = json!({ "abnormalFlag": whole, "results": results });
        let new = with(clinic.testina.new_report(), said);
        told::<ReportAnswer>(&doctor.post(path::RESULTS, &new).await, 201);
    }

    let all = every(&doctor, "").await;
    for (question, flags) in [
        ("&flagged=true", &[Abnormal, Critical][..]),
        ("&flagged=false", &[Normal]),
        ("&abnormalFlag=NORMAL", &[Normal]),
        ("&abnormalFlag=ABNORMAL", &[Abnormal]),
        ("&abnormalFlag=CRITICAL", &[Critical]),
        ("&abnormalFlag=CRITICAL&flagged=true", &[Critical]),
        ("&abnormalFlag=CRITICAL&flagged=false", &[]),
    ] {
        let is_it = |report: &&ReportAnswer| flags.contains(&report.abnormal_flag);
        let expected: Vec<_> = all.iter().filter(is_it).collect();
        let enough = if flags.is_empty() { 0 } else { 50 };
        assert!(expected.len() >= enough, "{question}: {}", expected.len());
        let listed = every(&doctor, question).await;
        assert_eq!(listed.iter().collect::<Vec<_>>(), expected, "{question}");
    }
}

/// The same practice behind a wire that counts what comes back from the database.
async fn over_a_wire(clinic: &Clinic) -> (Demo, Arc<AtomicUsize>) {
    let mut address = Url::parse(&address(APPLICATION).await.unwrap()).unwrap();
    let host = address.host_str().unwrap().to_owned();
    let database = (host, address.port().unwrap_or(5432));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    address.set_host(Some("127.0.0.1")).unwrap();
    address.set_port(Some(port)).unwrap();
    let all: Arc<AtomicUsize> = Arc::default();
    let came = Arc::clone(&all);
    spawn(async move {
        while let Ok((server, _)) = listener.accept().await {
            let database = TcpStream::connect(&database).await.unwrap();
            let (mut asks, mut hears) = server.into_split();
            let (mut answers, mut takes) = database.into_split();
            spawn(async move { io::copy(&mut asks, &mut takes).await });
            let came = Arc::clone(&came);
            spawn(async move {
                let mut some = vec![0; 1 << 16];
                while let Ok(length @ 1..) = answers.read(&mut some).await {
                    came.fetch_add(length, Relaxed);
                    hears.write_all(&some[..length]).await.unwrap();
                }
            });
        }
    });
    let far = clinic.demo.reaching(address.as_str(), routes()).await;
    (far.unwrap(), all)
}

/// Writes these reports so many times more, each with its values.
async fn again(reports: &[ReportAnswer], times: usize) {
    let ids = reports.iter().map(|report| format!("'{}'", report.id));
    let ids = ids.collect::<Vec<_>>().join(", ");
    let script = format!(
        r#"WITH made AS (
            SELECT gen_random_uuid() AS new, "id" AS old
            FROM "DiagnosticReport", generate_series(1, {times}) WHERE "id" IN ({ids})
        ), reports AS (
            INSERT INTO "DiagnosticReport"
            SELECT (jsonb_populate_record(report, jsonb_build_object('id', new))).*
            FROM made JOIN "DiagnosticReport" AS report ON report."id" = old
        )
        INSERT INTO "ResultObservation"
        SELECT (jsonb_populate_record(value,
            jsonb_build_object('id', gen_random_uuid(), 'diagnosticReportId', new))).*
        FROM made JOIN "ResultObservation" AS value ON value."diagnosticReportId" = old"#
    );
    let database = address(APPLICATION).await.unwrap();
    administer(&database, &script).await.unwrap();
}

/// A practice has years of results. What a server reads to say how many of them are not normal must not grow with them.
#[tokio::test]
async fn however_many_reports_there_are_their_values_are_judged_in_the_database() {
    use AbnormalFlag::{Abnormal, Critical};
    let clinic = Clinic::open().await;
    let before = every(&clinic.doctor(), "").await;
    let coded = |code: &str| json!({ "interpretationCode": code });
    let mut reports: Vec<ReportAnswer> = Vec::new();
    for (value, more) in [
        (4.2, json!({})),
        // Neither is out of its limits, and many results are like the second.
        (5.1, json!({})),
        (5.1, json!({ "valueText": "<5.1" })),
        (4.2, json!({ "abnormalFlag": "CRITICAL" })),
        (4.2, coded("HH")),
        (5.2, json!({})),
        (3.4, json!({ "valueText": "3.4 mmol/L" })),
        (5.1, coded(">")),
        // The laboratory has marked it, so nobody has to read what is written there.
        (5.1, with(coded("H"), json!({ "valueText": ">5.1" }))),
    ] {
        let results = json!({ "results": [potassium(0, value, more)] });
        let new = with(clinic.testina.new_report(), results);
        reports.push(told(&clinic.doctor().post(path::RESULTS, &new).await, 201));
    }
    let questions = [
        ("flagged=true", &[Abnormal, Critical][..], 6),
        ("abnormalFlag=ABNORMAL", &[Abnormal], 4),
        ("abnormalFlag=CRITICAL", &[Critical], 2),
    ];
    let of_before = |flags: &[AbnormalFlag]| {
        let theirs = before.iter().filter(|it| flags.contains(&it.abnormal_flag));
        theirs.count() as u64
    };

    let (far, came) = over_a_wire(&clinic).await;
    let doctor = far.signed_in_as("clinician");
    let counted = async |question: &str| {
        let before = came.load(Relaxed);
        let address = format!("{}?pageSize=1&{question}", path::RESULTS);
        let found: Page<ReportAnswer> = told(&doctor.get(&address).await, 200);
        (found.page.total, came.load(Relaxed) - before)
    };
    // The first question also opens the connections.
    counted("flagged=true").await;
    let mut few = Vec::new();
    for (question, flags, new) in questions {
        let (total, came) = counted(question).await;
        assert_eq!(total, of_before(flags) + new, "{question}");
        few.push(came);
    }
    again(&reports, 500).await;
    for ((question, flags, new), few) in questions.into_iter().zip(few) {
        let (total, many) = counted(question).await;
        assert_eq!(total, of_before(flags) + 501 * new, "{question}");
        assert!(
            many < few + 1_000,
            "{question}: {few} bytes, and then {many}"
        );
    }
}

#[tokio::test]
async fn a_report_says_how_many_of_its_values_are_not_final() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let in_state = |sequence, status| potassium(sequence, 4.2, json!({ "status": status }));
    let without_a_number =
        |sequence, more| without(potassium(sequence, 4.2, more), &["valueNumber"]);
    let results = json!([
        in_state(0, "FINAL"),
        in_state(1, "AMENDED"),
        in_state(2, "CORRECTED"),
        without_a_number(3, json!({ "valueText": "none seen" })),
        // Five without a value that stays, and the last of them is final all the same.
        in_state(4, "REGISTERED"),
        in_state(5, "PRELIMINARY"),
        in_state(6, "CANCELLED"),
        in_state(7, "ENTERED_IN_ERROR"),
        without_a_number(8, json!({})),
    ]);
    let new = with(clinic.testina.new_report(), json!({ "results": results }));
    let expected = json!({ "analyteCount": 9, "unsettledCount": 5, "mostAbnormal": null });
    let answer = doctor.post(path::RESULTS, &new).await;
    says(&answer, 201, &expected);
    says(&doctor.get(answer.header("location")).await, 200, &expected);
}

/// A blood culture, which comes out in words, and what else there is to say about it.
fn culture(sequence: i32, more: Value) -> Value {
    let analyte = json!({
        "sequence": sequence,
        "code": "600-7",
        "display": "Blood culture",
        "valueText": "Staphylococcus aureus",
        "referenceRangeText": "No growth",
        "effectiveAt": "2026-08-12T08:00:00.000Z",
    });
    with(analyte, more)
}

/// Whoever only reads how far from normal a report is takes a value that nobody has judged for a normal one.
#[tokio::test]
async fn a_report_says_how_many_of_its_values_nobody_has_judged() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let limits = ["referenceLow", "referenceHigh"];
    let normal = json!({ "interpretationCode": "N" });
    let judged = json!([
        potassium(0, 4.2, json!({})),
        without(potassium(1, 4.2, json!({})), &["referenceLow"]),
        without(potassium(2, 4.2, json!({})), &["referenceHigh"]),
        without(potassium(3, 4.2, normal.clone()), &limits),
        culture(4, normal),
    ]);
    let nobodys = json!([
        culture(5, json!({})),
        // The flag that stands there when nobody has sent one.
        culture(6, json!({ "abnormalFlag": "NORMAL" })),
        // It says what came out, and not whether that is normal.
        culture(7, json!({ "interpretationCode": "POS" })),
        without(potassium(8, 4.2, json!({})), &limits),
    ]);
    // It has no final value, and is counted there.
    let unsettled = json!([culture(9, json!({ "status": "PRELIMINARY" }))]);
    let all = [&judged, &nobodys, &unsettled];
    let all: Vec<&Value> = all
        .iter()
        .flat_map(|some| some.as_array().unwrap())
        .collect();
    for (results, unsettled, unjudged) in [
        (json!([]), 0, 0),
        (judged.clone(), 0, 0),
        (nobodys.clone(), 0, 4),
        (unsettled.clone(), 1, 0),
        (json!(all), 1, 4),
    ] {
        let expected = json!({
            "analyteCount": results.as_array().map(Vec::len),
            "unsettledCount": unsettled,
            "unjudgedCount": unjudged,
            "mostAbnormal": null,
        });
        let new = with(clinic.testina.new_report(), json!({ "results": results }));
        let answer = doctor.post(path::RESULTS, &new).await;
        says(&answer, 201, &expected);
        says(&doctor.get(answer.header("location")).await, 200, &expected);
    }
}

#[tokio::test]
async fn the_code_of_the_laboratory_says_how_far_from_normal_a_value_is() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let said = |code: &str| json!({ "interpretationCode": code });
    let flagged = |code: &str, flag: &str| with(said(code), json!({ "abnormalFlag": flag }));
    for (analyte, flag) in [
        (culture(0, said("H")), Some("ABNORMAL")),
        (culture(0, said("L")), Some("ABNORMAL")),
        (culture(0, said("A")), Some("ABNORMAL")),
        // Far from normal, and not critical yet. The last two are what these were called before.
        (culture(0, said("HU")), Some("ABNORMAL")),
        (culture(0, said("LU")), Some("ABNORMAL")),
        (culture(0, said("H>")), Some("ABNORMAL")),
        (culture(0, said("L<")), Some("ABNORMAL")),
        (culture(0, said("HH")), Some("CRITICAL")),
        (culture(0, said("LL")), Some("CRITICAL")),
        (culture(0, said("AA")), Some("CRITICAL")),
        (culture(0, said("N")), None),
        // What says the most is what counts, whichever of them it is.
        (culture(0, flagged("N", "ABNORMAL")), Some("ABNORMAL")),
        (culture(0, flagged("A", "CRITICAL")), Some("CRITICAL")),
        (culture(0, flagged("AA", "ABNORMAL")), Some("CRITICAL")),
        (potassium(0, 5.2, said("N")), Some("ABNORMAL")),
        (potassium(0, 5.2, said("HH")), Some("CRITICAL")),
        (potassium(0, 4.2, said("A")), Some("ABNORMAL")),
        // A code that says something else.
        (culture(0, said("POS")), None),
        (culture(0, said(">")), None),
        (potassium(0, 4.2, said("POS")), None),
    ] {
        let results = json!({ "results": [analyte] });
        let new = with(clinic.testina.new_report(), results.clone());
        let answer = doctor.post(path::RESULTS, &new).await;
        let report: Value = told(&answer, 201);
        let found = &report["mostAbnormal"]["abnormalFlag"];
        assert_eq!(found.as_str(), flag, "{results}");
        // Whoever reads the values one by one is told the same.
        let id: ReportAnswer = told(&answer, 201);
        let values = doctor.get(&path::analytes(id.id)).await;
        let values: Page<AnalyteAnswer> = told(&values, 200);
        let judged = values.data[0].judged();
        let judged = judged.filter(|judged| *judged != AbnormalFlag::Normal);
        assert_eq!(json!(judged).as_str(), flag, "{results}");
    }
}

/// ">5.1" beside 5.1 is no potassium of 5.1. Whoever compares only the number signs it together with the normal ones.
#[tokio::test]
async fn what_stands_beside_a_number_decides_how_far_from_normal_it_is() {
    use AbnormalFlag::{Abnormal, Critical, Normal};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let recorded = async |results: Value| -> ReportAnswer {
        let new = with(clinic.testina.new_report(), json!({ "results": results }));
        told(&doctor.post(path::RESULTS, &new).await, 201)
    };
    // It is normal from 3.5 to 5.1.
    for (value, said, expected) in [
        (5.1, json!({ "valueText": "5.1 mmol/L" }), Some(Normal)),
        (5.1, json!({ "valueText": ">5.1 mmol/L" }), Some(Abnormal)),
        (3.5, json!({ "valueText": "<3.5" }), Some(Abnormal)),
        (5.0, json!({ "valueText": ">5.0" }), None),
        (5.0, json!({ "valueText": "haemolysed" }), None),
        (5.0, json!({ "valueCode": "HEM" }), None),
        (5.2, json!({ "valueText": "haemolysed" }), Some(Abnormal)),
        // The sign can be in the code alone, and that can say as well that the test has failed.
        (5.1, json!({ "interpretationCode": ">" }), Some(Abnormal)),
        (3.5, json!({ "interpretationCode": "<" }), Some(Abnormal)),
        (5.0, json!({ "interpretationCode": ">" }), None),
        (5.0, json!({ "interpretationCode": "QCF" }), None),
        // That it is normal from zero on does not say that nothing can be below that.
        (5.0, json!({ "valueText": "<5.0", "referenceLow": 0 }), None),
        (
            5.0,
            json!({ "valueText": "<5.0", "referenceLow": 0, "interpretationCode": "N" }),
            Some(Normal),
        ),
        // What the laboratory says itself counts all the same.
        (
            5.0,
            json!({ "valueText": ">5.0", "interpretationCode": "N" }),
            Some(Normal),
        ),
        (
            5.0,
            json!({ "valueText": ">5.0", "interpretationCode": "H" }),
            Some(Abnormal),
        ),
        (
            5.0,
            json!({ "valueText": ">5.0", "abnormalFlag": "CRITICAL" }),
            Some(Critical),
        ),
    ] {
        let report = recorded(json!([potassium(0, value, said.clone())])).await;
        let worst = report.most_abnormal.map(|worst| worst.abnormal_flag);
        assert_eq!(worst, expected.filter(|flag| *flag != Normal), "{said}");
        assert_eq!(
            report.unjudged_count,
            usize::from(expected.is_none()),
            "{said}"
        );
        // Whoever reads the values one by one is told the same.
        let values = doctor.get(&path::analytes(report.id)).await;
        let values: Page<AnalyteAnswer> = told(&values, 200);
        assert_eq!(values.data[0].judged(), expected, "{said}");
    }

    // Below a highest limit alone everything is normal, also what is below zero.
    let below = potassium(0, 5.0, json!({ "valueText": "<5.0" }));
    let report = recorded(json!([without(below, &["referenceLow"])])).await;
    assert_eq!((report.unjudged_count, report.most_abnormal), (0, None));

    // Of two that are equally far, the one that is out of its limits says more, whichever way it says that.
    let marked = potassium(0, 5.0, json!({ "abnormalFlag": "ABNORMAL" }));
    for beyond in [
        json!({ "valueText": ">5.1" }),
        json!({ "interpretationCode": ">" }),
    ] {
        let beyond = potassium(1, 5.1, beyond);
        let worst = recorded(json!([marked, beyond])).await.most_abnormal;
        let worst = serde_json::to_value(worst.unwrap()).unwrap();
        for said in ["valueNumber", "valueText", "interpretationCode"] {
            assert_eq!(worst[said], beyond[said], "{beyond}");
        }
    }
}

#[tokio::test]
async fn an_analyte_comes_with_what_it_was_the_last_times() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let measured = async |about: Value, results: Value| {
        let new = with(about, json!({ "results": results }));
        let answer = doctor.post(path::RESULTS, &new).await;
        told::<ReportAnswer>(&answer, 201).id
    };
    let on = |day: &str| json!({ "effectiveAt": format!("2026-{day}T08:00:00.000Z") });
    let of_testina = || clinic.testina.new_report();

    // The oldest of four is one too many, and the unit is the one of that day.
    measured(of_testina(), json!([potassium(0, 4.1, on("01-10"))])).await;
    let march = json!({ "unit": "mg/dL", "interpretationCode": ">" });
    let march = with(on("03-11"), march);
    measured(of_testina(), json!([potassium(0, 19.5, march)])).await;
    let words = json!({
        "sequence": 0,
        "code": "2823-3",
        "display": "Potassium",
        "valueText": "haemolysed",
        "valueCode": "HEM",
        "unit": "mmol/L",
    });
    measured(of_testina(), json!([with(words, on("06-14"))])).await;
    // None of these is an earlier potassium of hers that still stands.
    for no_value in ["CANCELLED", "ENTERED_IN_ERROR"] {
        let taken_back = with(on("07-01"), json!({ "status": no_value }));
        measured(of_testina(), json!([potassium(0, 9.1, taken_back)])).await;
        let no_report = with(of_testina(), json!({ "status": no_value }));
        measured(no_report, json!([potassium(0, 9.2, on("07-02"))])).await;
    }
    for other in [
        json!({ "code": "2951-2" }),
        json!({ "codeSystem": "http://example.invalid/codes" }),
    ] {
        let other = with(on("07-03"), other);
        measured(of_testina(), json!([potassium(0, 9.3, other)])).await;
    }
    let of_dummonde = clinic.dummonde.new_report();
    measured(of_dummonde, json!([potassium(0, 9.4, on("07-04"))])).await;
    measured(of_testina(), json!([potassium(0, 9.5, on("08-13"))])).await;

    // In the report itself there was an earlier one the same morning.
    let morning = json!({ "effectiveAt": "2026-08-12T06:00:00.000Z" });
    let today = json!([potassium(0, 5.9, morning), potassium(1, 6.2, json!({})),]);
    let today = measured(of_testina(), today).await;
    let page = doctor.get(&path::analytes(today)).await;
    let page: Page<Value> = told(&page, 200);
    let value = |said: Value, unit: &str, at: &str| {
        let nothing = json!({
            "valueNumber": null,
            "valueText": null,
            "valueCode": null,
            "unit": unit,
            "interpretationCode": null,
            "effectiveAt": format!("2026-{at}:00:00.000Z"),
        });
        with(nothing, said)
    };
    let june = json!({ "valueText": "haemolysed", "valueCode": "HEM" });
    let june = value(june, "mmol/L", "06-14T08");
    let march = json!({ "valueNumber": 19.5, "interpretationCode": ">" });
    let march = value(march, "mg/dL", "03-11T08");
    let january = value(json!({ "valueNumber": 4.1 }), "mmol/L", "01-10T08");
    let early = value(json!({ "valueNumber": 5.9 }), "mmol/L", "08-12T06");
    let previous: Vec<&Value> = page.data.iter().map(|one| &one["previous"]).collect();
    let expected = [json!([june, march, january]), json!([early, june, march])];
    assert_eq!(previous, expected.iter().collect::<Vec<_>>());
}

#[tokio::test]
async fn whoever_signs_a_report_off_is_on_record_with_the_time() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let new = json!({ "narrative": "Haemoglobin is low." });
    let first = report(&clinic, new.clone()).await.id;
    let before = Instant::now();
    let note = json!({ "reviewNote": "Discussed with the patient." });
    let answer = doctor.post(&path::review_result(first), &note).await;
    let reviewed: ReportAnswer = told(&answer, 200);
    assert_eq!(reviewed.reviewed_by_id, Some(doctor.user));
    let at = reviewed.reviewed_at;
    assert!(at >= Some(before) && at <= Some(Instant::now()), "{at:?}");
    assert_eq!(
        (
            reviewed.narrative.as_deref(),
            reviewed.review_note.as_deref()
        ),
        (
            Some("Haemoglobin is low."),
            Some("Discussed with the patient.")
        )
    );
    // The laboratory can correct its text, and the note is not a part of that.
    let correction = json!({ "status": "CORRECTED", "narrative": "Haemoglobin is normal." });
    changes_only(&doctor, &path::result(first), &correction).await;

    // Whoever has nothing to add leaves no note.
    for nothing in [None, Some(Value::Null), Some(json!(""))] {
        let nothing = nothing.map_or(json!({}), |note| json!({ "reviewNote": note }));
        let step = path::review_result(report(&clinic, new.clone()).await.id);
        let answer = doctor.post(&step, &nothing).await;
        says(
            &answer,
            200,
            &with(
                new.clone(),
                json!({ "reviewedById": doctor.user, "reviewNote": null }),
            ),
        );
    }
    let step = path::review_result(report(&clinic, new.clone()).await.id);
    says(&just(&doctor, &step).await, 200, &new);
}

/// The pages of 0.6 send the text of the laboratory along, in front of the note. Their API kept both in the place of the text,
/// and here the text would be there twice.
#[tokio::test]
async fn a_note_with_the_text_in_it_is_refused_and_nothing_is_signed() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let new = json!({ "narrative": "Haemoglobin is low." });
    let report = report(&clinic, new.clone()).await.id;
    let both = json!({ "note": "Haemoglobin is low.\n\nNote for the record: Call them." });
    let problem = refused(&doctor.post(&path::review_result(report), &both).await, 422);
    assert!(problem.errors[0].message.contains("note"), "{problem:?}");
    let now = json!({ "reviewedAt": null, "reviewNote": null });
    says(
        &doctor.get(&path::result(report)).await,
        200,
        &with(new, now),
    );
}

/// Earlier releases put the note below the text. Such a report can still be corrected as a whole.
#[tokio::test]
async fn a_text_and_the_note_about_it_can_be_so_long_and_no_longer() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    // Characters count, and not the bytes that they take.
    let longest = "\u{e4}".repeat(20_000);
    let too_long = json!({ "narrative": format!("{longest}a") });
    let too_long = with(clinic.testina.new_report(), too_long);
    let problem = refused(&doctor.post(path::RESULTS, &too_long).await, 422);
    let mistake = (&*problem.errors[0].path, &*problem.errors[0].message);
    let limit = "Too big: expected string to have <=20000 characters";
    assert_eq!(mistake, ("narrative", limit));
    let new = with(clinic.testina.new_report(), json!({ "narrative": longest }));
    let written: ReportAnswer = told(&doctor.post(path::RESULTS, &new).await, 201);

    let step = path::review_result(written.id);
    let note = "\u{e4}".repeat(5_000);
    let too_long = json!({ "reviewNote": format!("{note}a") });
    assert_eq!(wrong(&doctor.post(&step, &too_long).await).len(), 1);
    let answer = doctor.post(&step, &json!({ "reviewNote": note })).await;
    let signed = json!({ "narrative": longest, "reviewNote": note });
    says(&answer, 200, &signed);

    let address = path::result(written.id);
    let both = "a".repeat(25_100);
    for (narrative, status) in [(both.clone(), 200), (format!("{both}c"), 422)] {
        let sent = json!({ "narrative": narrative });
        assert_eq!(doctor.patch(&address, &sent).await.status, status);
    }
}

#[tokio::test]
async fn a_report_is_signed_off_once() {
    let clinic = Clinic::open().await;
    let (doctor, colleague) = (clinic.doctor(), clinic.colleague_at("SPR").await);
    let step = path::review_result(report(&clinic, json!({})).await.id);
    let reviewed: ReportAnswer = told(&just(&doctor, &step).await, 200);
    for person in [&doctor, &colleague] {
        let again = person.post(&step, &json!({ "reviewNote": "Mine." })).await;
        let problem = refused(&again, 409);
        assert_eq!(problem.kind, Kind::Conflict);
        assert_eq!(problem.detail, "That result has already been reviewed.");
    }
    let row = doctor.get(&path::result(reviewed.id)).await;
    assert_eq!(told::<ReportAnswer>(&row, 200), reviewed);

    // Both at the same moment.
    let report = report(&clinic, json!({})).await.id;
    let task = clinic.testina.new_task(report);
    let task: Task = clinic.add(task, json!({})).await;
    let step = path::review_result(report);
    let (one, other) = tokio::join!(just(&doctor, &step), just(&colleague, &step));
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{one} {other}");
    // Whoever was first has also finished the task.
    let report: DiagnosticReport = clinic.row(report).await;
    let task: Task = clinic.row(task.id).await;
    assert_eq!(task.completed_by_id, report.reviewed_by_id);
    assert_eq!(task.completed_at, report.reviewed_at);
}

/// The laboratory corrects a report while somebody reads it. Nobody's name may stand under what they have not seen.
#[tokio::test]
async fn a_signature_can_ask_that_the_report_is_still_the_one_that_was_read() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let read = report(&clinic, json!({})).await;
    let step = path::review_result(read.id);
    let seen = |report: &DiagnosticReport| format!("{step}?unchangedSince={}", report.updated_at);
    let correction = json!({ "status": "CORRECTED", "abnormalFlag": "CRITICAL" });
    changes_only(&doctor, &path::result(read.id), &correction).await;
    let corrected: DiagnosticReport = clinic.row(read.id).await;

    let problem = refused(&just(&doctor, &seen(&read)).await, 409);
    let expected = "Somebody has changed this report since it was read. Read it again first.";
    assert_eq!(
        (problem.kind, problem.detail.as_str()),
        (Kind::Conflict, expected)
    );
    assert_eq!(clinic.row::<DiagnosticReport>(read.id).await, corrected);

    // Whoever has read it again signs it, and hears after that what everybody hears.
    let signed: ReportAnswer = told(&just(&doctor, &seen(&corrected)).await, 200);
    assert_eq!(signed.reviewed_by_id, Some(doctor.user));
    let again = refused(&just(&doctor, &seen(&corrected)).await, 409);
    assert_eq!(again.detail, "That result has already been reviewed.");
}

#[tokio::test]
async fn a_report_that_is_signed_off_is_off_everybodys_list() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let colleague = clinic.colleague_at("SPR").await;
    let wanted = report(&clinic, json!({})).await.id;
    let other = report(&clinic, json!({})).await.id;
    let practice = clinic.demo.open().await.unwrap();
    let add = async |about: Uuid, more: Value| {
        let task = with(clinic.testina.new_task(about), more);
        practice.insert::<Task>(&task).await.unwrap()
    };
    let team = json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "lab" });
    let mut waiting = vec![
        add(wanted, json!({})).await.id,
        add(wanted, json!({ "assigneeUserId": colleague.user }))
            .await
            .id,
        add(wanted, team).await.id,
        add(wanted, json!({ "patientId": null })).await.id,
    ];
    // More of them than a page of a list has when nobody says how many.
    for number in 0..26 {
        let status = ["OPEN", "IN_PROGRESS", "ON_HOLD"][number % 3];
        waiting.push(add(wanted, json!({ "status": status })).await.id);
    }
    let mut others = Vec::new();
    for (about, more) in [
        (other, json!({})),
        (wanted, json!({ "type": "MESSAGE" })),
        (wanted, json!({ "subjectType": "Document" })),
        (wanted, json!({ "status": "CANCELLED" })),
        (wanted, json!({ "status": "EXPIRED" })),
        (
            wanted,
            json!({ "status": "DONE", "outcome": "Called the patient." }),
        ),
        // Somebody has filed it in the wrong chart, and that is for those who look after that patient.
        (wanted, json!({ "patientId": clinic.dummonde.patient })),
    ] {
        others.push(add(about, more).await);
    }
    practice.commit().await.unwrap();

    let step = path::review_result(wanted);
    let reviewed: ReportAnswer = told(&just(&doctor, &step).await, 200);
    for id in waiting {
        let task: Task = clinic.row(id).await;
        assert_eq!(task.status, TaskStatus::Done);
        assert_eq!(task.completed_by_id, Some(doctor.user));
        assert_eq!(task.completed_at, reviewed.reviewed_at);
        assert_eq!(task.outcome.as_deref(), Some("Reviewed and signed off"));
    }
    for task in others {
        assert_eq!(clinic.row::<Task>(task.id).await, task);
    }
}

#[tokio::test]
async fn a_program_cannot_sign_a_report_off() {
    let clinic = Clinic::open().await;
    let program = clinic.demo.signed_in(Principal {
        actor: Actor::Service,
        subject: "nightly-import".to_owned(),
        ..clinic.demo.principal("clinician")
    });
    // It may do everything else with a report.
    let answer = program
        .post(path::RESULTS, &clinic.testina.new_report())
        .await;
    let report: ReportAnswer = told(&answer, 201);
    clinic
        .add::<Task>(clinic.testina.new_task(report.id), json!({}))
        .await;

    let before = clinic.records().await;
    let answer = just(&program, &path::review_result(report.id)).await;
    let problem = refused(&answer, 403);
    assert_eq!(problem.detail, "This has to be done by a member of staff.");
    assert_eq!(clinic.records().await, before);
}
