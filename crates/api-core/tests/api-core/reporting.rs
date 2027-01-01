//! The small group about reports from one end to the other, the way an app and another program use it.

use std::sync::Arc;

use openrunic_api_core::{
    Kind, Method, Page, Paging, Route, signed_in,
    testing::{Demo, query_there_and_back, there_and_back},
    with_query,
};
use openrunic_database::{
    Filter,
    tables::{
        orders::{DiagnosticReport, DiagnosticReportStatus},
        registration::Patient,
    },
};
use openrunic_schema::Issue;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    reports::{
        self, NewReport, NewResult, PrintShop, REPORTS, ReportAnswer, ReportFields, ResultAnswer,
        report, step,
    },
    tables::{actions, noted, trail_since},
};

/// Somebody whom the clinician has seen.
async fn testina(demo: &Demo) -> Uuid {
    demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap()
}

fn panel(patient_id: Uuid) -> NewReport {
    let result = |code: &str, display: &str, value_number| NewResult {
        code: code.to_owned(),
        display: display.to_owned(),
        value_number,
    };
    NewReport {
        report: ReportFields {
            patient_id,
            code: "24323-8".to_owned(),
            display: "Metabolic panel".to_owned(),
            status: Some(DiagnosticReportStatus::Preliminary),
        },
        results: vec![
            result("2823-3", "Potassium", Some(4.1)),
            result("2951-2", "Sodium", None),
        ],
    }
}

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    demo.check_gates().await.unwrap();
}

#[tokio::test]
async fn a_report_is_filed_with_its_results_and_found_again() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let before = demo.trail().await.unwrap().len();
    let filed = clinician.post(REPORTS, &panel(patient)).await;
    assert_eq!(filed.status, 201, "{filed}");
    let answer: ReportAnswer = filed.json().unwrap();
    assert_eq!(filed.header("location"), report(answer.id));
    assert_eq!(filed.header("content-type"), "application/json");
    let result = |code: &str, value_number| ResultAnswer {
        code: code.to_owned(),
        value_number,
    };
    let expected = ReportAnswer {
        id: answer.id,
        patient_id: patient,
        status: DiagnosticReportStatus::Preliminary,
        reviewed_at: None,
        results: vec![result("2823-3", Some(4.1)), result("2951-2", None)],
    };
    assert_eq!(answer, expected);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["result.created"]);
    assert_eq!(noted(&entries[0], "status"), "PRELIMINARY");

    let read = clinician.get(&report(answer.id)).await;
    assert_eq!(read.json::<ReportAnswer>().unwrap(), expected);
    // Nobody has issued it yet, so it comes before all that somebody has.
    let first = with_query(
        REPORTS,
        &Paging {
            page_size: 1,
            ..Paging::default()
        },
    )
    .unwrap();
    let page: Page<ReportAnswer> = clinician.get(&first).await.json().unwrap();
    assert_eq!(page.data, [expected]);
    assert!(page.page.total > 1);
}

#[tokio::test]
async fn a_report_is_released_once() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let new = panel(testina(&demo).await);
    let filed: ReportAnswer = clinician.post(REPORTS, &new).await.json().unwrap();
    let release = step(filed.id, "release");
    let before = demo.trail().await.unwrap().len();
    let released = clinician.post(&release, &json!({})).await;
    let answer: ReportAnswer = released.json().unwrap();
    assert_eq!(answer.status, DiagnosticReportStatus::Final);
    assert_eq!(answer.results, filed.results);
    let row = demo
        .rows::<DiagnosticReport>(&Filter::default().is("id", filed.id))
        .await
        .unwrap();
    assert_eq!(
        (row[0].reviewed_at, row[0].reviewed_by_id),
        (answer.reviewed_at, Some(clinician.user))
    );
    let entries = trail_since(&demo, before).await;
    let entry = entries
        .iter()
        .find(|entry| entry.action == "result.updated")
        .unwrap();
    assert_eq!(
        (noted(entry, "statusFrom"), noted(entry, "statusTo")),
        (&json!("PRELIMINARY"), &json!("FINAL")),
    );

    let again = clinician.post(&release, &json!({})).await;
    let problem = again.problem().unwrap();
    assert_eq!(
        (problem.status, problem.kind),
        (409, Kind::InvalidTransition)
    );
    assert_eq!(
        problem.detail,
        "A report in FINAL cannot move to FINAL. It can move to: AMENDED."
    );
    let issue = Issue {
        path: "status".into(),
        message: "expected one of AMENDED".into(),
    };
    assert_eq!(problem.errors, [issue]);
}

#[tokio::test]
async fn a_partner_does_its_part_or_the_answer_says_that_it_did_not() {
    let mut routes = reports::routes();
    for (path, says) in [
        ("/fine/{id}", Ok("sheet-7")),
        ("/broken/{id}", Err("out of paper")),
    ] {
        let route = Route::unlisted(Method::POST, path, signed_in(reports::print));
        routes.push(route.with(Arc::new(PrintShop { says })));
    }
    let demo = Demo::new(routes).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let new = panel(testina(&demo).await);
    let filed: ReportAnswer = clinician.post(REPORTS, &new).await.json().unwrap();
    let stored = async || {
        let this = Filter::default().is("id", filed.id);
        demo.rows::<DiagnosticReport>(&this).await.unwrap()[0]
            .raw_storage_key
            .clone()
    };

    let nobody = clinician.post(&step(filed.id, "print"), &json!({})).await;
    let problem = nobody.problem().unwrap();
    assert_eq!((problem.status, problem.kind), (501, Kind::NotImplemented));
    assert_eq!(problem.detail, "Nobody prints for this practice.");
    let broken = clinician
        .post(&format!("/broken/{}", filed.id), &json!({}))
        .await;
    let problem = broken.problem().unwrap();
    assert_eq!((problem.status, problem.kind), (502, Kind::UpstreamFailed));
    assert_eq!(problem.detail, "The print shop did not answer.");
    // What a partner says can have anything in it, so only the log has it.
    assert!(!broken.text().contains("paper"), "{broken}");
    assert!(
        demo.log()
            .iter()
            .any(|line| line.ends_with(": out of paper")),
        "{:?}",
        demo.log()
    );
    assert_eq!(stored().await, None);

    let printed = clinician
        .post(&format!("/fine/{}", filed.id), &json!({}))
        .await;
    assert_eq!((printed.status, printed.body.len()), (204, 0), "{printed}");
    assert_eq!(stored().await.as_deref(), Some("sheet-7"));
}

#[tokio::test]
async fn an_answer_can_be_something_else_than_json() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let filed = clinician.post(REPORTS, &panel(patient)).await;
    let filed: ReportAnswer = filed.json().unwrap();

    let before = demo.trail().await.unwrap().len();
    let letter = clinician.get(&step(filed.id, "letter")).await;
    assert_eq!(
        (letter.status, &*letter.text()),
        (200, "Testville Clinic\n\nMetabolic panel")
    );
    assert_eq!(letter.header("content-type"), "text/plain; charset=utf-8");
    let entries = trail_since(&demo, before).await;
    assert_eq!(
        actions(&entries),
        ["chart.access", "report.printed", "phi.read"]
    );
    assert_eq!(entries[1].patient_id, Some(patient));

    // One that goes on writes down each thing it does before it does it.
    let before = demo.trail().await.unwrap().len();
    let bell = clinician.get("/bff/v0/bell").await;
    assert_eq!((bell.status, &*bell.text()), (200, "ding\nding\nding\n"));
    assert_eq!(bell.header("content-type"), "text/event-stream");
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["bell.rung"; 3]);
    let number = bell.header("x-request-id");
    assert!(
        entries
            .iter()
            .all(|entry| noted(entry, "requestId") == number)
    );

    let hours = demo.stranger().get("/bell/when").await;
    let text = format!(
        "From nine to five. You are request {}.",
        hours.header("x-request-id")
    );
    assert_eq!((hours.status, hours.text()), (202, text));
}

#[tokio::test]
async fn another_program_reads_fhir() {
    let demo = Demo::new(reports::routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let new = panel(testina(&demo).await);
    let filed: ReportAnswer = clinician.post(REPORTS, &new).await.json().unwrap();
    let found = clinician
        .get(&format!("/fhir/DiagnosticReport/{}", filed.id))
        .await;
    assert_eq!(found.header("content-type"), "application/fhir+json");
    let expected = json!({ "resourceType": "DiagnosticReport", "id": filed.id });
    assert_eq!(found.json::<Value>().unwrap(), expected);

    let missing = clinician
        .get(&format!("/fhir/DiagnosticReport/{}", Uuid::now_v7()))
        .await;
    assert_eq!(
        (missing.status, missing.header("content-type")),
        (404, "application/fhir+json")
    );
    let outcome: Value = missing.json().unwrap();
    assert_eq!(outcome["issue"][0]["code"], "not-found");
    assert_eq!(
        outcome["issue"][0]["diagnostics"],
        "No such DiagnosticReport."
    );

    // The number of patients is something about the whole practice.
    let refused = clinician.get("/fhir/Patient/$count").await;
    let outcome: Value = refused.json().unwrap();
    assert_eq!(
        (refused.status, &outcome["issue"][0]["code"]),
        (403, &json!("forbidden"))
    );
    let everybody = demo
        .rows::<Patient>(&Filter::default())
        .await
        .unwrap()
        .len();
    let number = demo.signed_in_as("admin").get("/fhir/Patient/$count").await;
    assert_eq!((number.status, number.text()), (200, everybody.to_string()));
}

#[test]
fn every_type_of_the_group_can_be_written_and_read_again() {
    let sent = serde_json::to_value(panel(Uuid::now_v7())).unwrap();
    let read: NewReport = there_and_back(&sent).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), sent);
    let paging: Paging = query_there_and_back("page=3&pageSize=10").unwrap();
    assert_eq!(
        paging,
        Paging {
            page: 3,
            page_size: 10,
            ..Paging::default()
        }
    );
}
