//! A small group with everything that patients and appointments have no need of: rows that belong to
//! another row, a step from one state to the next, a service outside the practice, an answer that is no
//! JSON, one that goes on for a while, and FHIR.

use std::{fmt::Display, time::Duration};

use axum::{
    body::{Body as Content, Bytes},
    http::StatusCode,
};
use openrunic_api_core::{
    About, Body, Caller, Created, Event, Id, Json, MaybeBody, Method, NoContent, Nothing, Outside,
    Page, Paging, Permission, Problem, Purpose, Query, Response, Route, Shared, Visitor, anyone,
    content, needs, signed_in, transition,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        Table,
        orders::{DiagnosticReport, DiagnosticReportStatus, ResultObservation},
        registration::Patient,
    },
};
use openrunic_schema::{Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Every report.
pub const REPORTS: &str = "/bff/v0/reports";

/// One report.
pub fn report(id: impl Display) -> String {
    format!("{REPORTS}/{id}")
}

/// Something that is done with a report: `release`, `send`.
pub fn step(id: impl Display, step: &str) -> String {
    format!("{REPORTS}/{id}/{step}")
}

/// A report to write down, with its results.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReport {
    /// What stands in the report itself.
    #[serde(flatten)]
    pub report: ReportFields,
    /// What was found.
    #[schemars(length(min = 1, max = 50))]
    pub results: Vec<NewResult>,
}

/// What stands in a report.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportFields {
    /// Whom it is about.
    pub patient_id: Uuid,
    /// The code of the examination.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// What the examination is called.
    #[schemars(length(min = 1, max = 256))]
    pub display: String,
    /// What state it is in. It is final unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<DiagnosticReportStatus>,
}

/// One thing that was found.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewResult {
    /// Its code.
    #[schemars(length(min = 1, max = 64))]
    pub code: String,
    /// What it is called.
    #[schemars(length(min = 1, max = 256))]
    pub display: String,
    /// How much of it there was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_number: Option<f64>,
}

impl Rules for NewReport {}

/// A report with its results.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportAnswer {
    /// Which one.
    pub id: Uuid,
    /// Whom it is about.
    pub patient_id: Uuid,
    /// What state it is in.
    pub status: DiagnosticReportStatus,
    /// When somebody released it.
    pub reviewed_at: Option<Instant>,
    /// What was found.
    pub results: Vec<ResultAnswer>,
}

/// Something that was found.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultAnswer {
    /// Its code.
    pub code: String,
    /// How much of it there was.
    pub value_number: Option<f64>,
}

impl ReportAnswer {
    fn of(report: DiagnosticReport, results: Vec<ResultObservation>) -> Self {
        let results = results.into_iter().map(|result| ResultAnswer {
            code: result.code,
            value_number: result.value_number,
        });
        Self {
            id: report.id,
            patient_id: report.patient_id,
            status: report.status,
            reviewed_at: report.reviewed_at,
            results: results.collect(),
        }
    }
}

/// Somebody who prints for the practice. In a real group this is a seam of `openrunic-adapters`.
pub struct PrintShop {
    /// What the shop says, or how it fails.
    pub says: Result<&'static str, &'static str>,
}

impl PrintShop {
    async fn print(&self, _: &str) -> Result<&'static str, &'static str> {
        tokio::time::sleep(Duration::from_millis(1)).await;
        self.says
    }
}

/// What is written at the foot of every letter.
pub struct Letterhead(pub &'static str);

/// Every route of this group.
pub fn routes() -> Vec<Route> {
    let tag = "reports";
    vec![
        Route::new(
            Method::POST,
            REPORTS,
            needs(Permission::ResultWrite, file),
            About {
                operation: "createReport",
                tag,
                summary: "Write down a report.",
                description: "",
                answers: &[(201, "The report.")],
            },
        ),
        Route::new(
            Method::GET,
            REPORTS,
            needs(Permission::ResultRead, list),
            About {
                operation: "listReports",
                tag,
                summary: "List reports.",
                description: "",
                answers: &[(200, "One page of reports.")],
            },
        ),
        Route::new(
            Method::GET,
            report("{id}"),
            needs(Permission::ResultRead, read),
            About {
                operation: "readReport",
                tag,
                summary: "Read a report.",
                description: "",
                answers: &[(200, "The report.")],
            },
        ),
        Route::new(
            Method::POST,
            step("{id}", "release"),
            needs(Permission::ResultWrite, release),
            About {
                operation: "releaseReport",
                tag,
                summary: "Release a report.",
                description: "",
                answers: &[(200, "The report.")],
            },
        )
        .says(409, "The report is not preliminary."),
        Route::new(
            Method::POST,
            step("{id}", "print"),
            needs(Permission::ResultWrite, print).and(Permission::DocumentWrite),
            About {
                operation: "printReport",
                tag,
                summary: "Have a report printed.",
                description: "",
                answers: &[(204, "It is being printed.")],
            },
        ),
        Route::new(
            Method::GET,
            step("{id}", "letter"),
            needs(Permission::ResultRead, letter),
            About {
                operation: "readReportAsLetter",
                tag,
                summary: "Read a report as a letter.",
                description: "",
                answers: &[(200, "The letter, as text.")],
            },
        )
        .with(std::sync::Arc::new(Letterhead("Testville Clinic"))),
        Route::new(
            Method::GET,
            "/bff/v0/bell",
            signed_in(ring),
            About {
                operation: "listenToBell",
                tag,
                summary: "Hear the bell ring three times.",
                description: "It rings for everybody, so whoever has signed in may listen.",
                answers: &[(200, "A line for each time.")],
            },
        ),
        Route::unlisted(Method::GET, "/bell/when", anyone(opening_hours)),
        Route::unlisted(
            Method::GET,
            "/fhir/DiagnosticReport/{id}",
            needs(Permission::ResultRead, fhir),
        ),
        Route::unlisted(
            Method::GET,
            "/fhir/Patient/$count",
            needs(Permission::PatientRead, count),
        ),
    ]
}

/// A result as it is written, with what the request does not say.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResultRow {
    #[serde(flatten)]
    result: NewResult,
    sequence: i32,
    effective_at: Instant,
}

async fn file(
    caller: &mut Caller,
    Body(new): Body<NewReport>,
) -> Result<Created<ReportAnswer>, Problem> {
    let effective_at = caller.now();
    let results = new
        .results
        .into_iter()
        .zip(1..)
        .map(|(result, sequence)| ResultRow {
            result,
            sequence,
            effective_at,
        });
    let filed: DiagnosticReport = caller.insert(&new.report).await?;
    let results = caller.insert_parts(&filed, results).await?;
    Ok(Created::at(
        report(filed.id),
        ReportAnswer::of(filed, results),
    ))
}

async fn list(
    caller: &mut Caller,
    Query(paging): Query<Paging>,
) -> Result<Json<Page<ReportAnswer>>, Problem> {
    let newest = [Order::Falling("issuedAt")];
    let page = caller
        .list::<DiagnosticReport>(&Filter::default(), &newest, paging)
        .await?;
    let results = caller.parts(&*page, &[Order::Rising("sequence")]).await?;
    Ok(Json(page.map(|report| {
        let of_it = |result: &&ResultObservation| result.diagnostic_report_id == report.id;
        let results = results.iter().filter(of_it).cloned().collect();
        ReportAnswer::of(report, results)
    })))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ReportAnswer>, Problem> {
    let report: DiagnosticReport = caller.read(id).await?;
    let results = caller
        .parts([&report], &[Order::Rising("sequence")])
        .await?;
    Ok(Json(ReportAnswer::of(report, results)))
}

/// Where a report can go from here.
const fn next(status: DiagnosticReportStatus) -> &'static [DiagnosticReportStatus] {
    use DiagnosticReportStatus::{Amended, Cancelled, Final, Preliminary};
    match status {
        Preliminary => &[Final, Cancelled],
        Final => &[Amended],
        _ => &[],
    }
}

async fn release(
    caller: &mut Caller,
    Id(id): Id,
    _: MaybeBody<Nothing>,
) -> Result<Json<ReportAnswer>, Problem> {
    let report = caller.hold::<DiagnosticReport>(id).await?;
    let to = DiagnosticReportStatus::Final;
    transition("report", report.status, to, next(report.status))?;
    let released = json!({
        "status": to,
        "reviewedById": caller.user().await?,
        "reviewedAt": caller.now(),
    });
    let report = caller.update(report, &released).await?;
    let results = caller
        .parts([&report], &[Order::Rising("sequence")])
        .await?;
    Ok(Json(ReportAnswer::of(report, results)))
}

/// Has a report printed. It is there for a test that wants a print shop of its own.
pub async fn print(
    caller: &mut Caller,
    Id(id): Id,
    shop: Outside<PrintShop>,
    _: MaybeBody<Nothing>,
) -> Result<NoContent, Problem> {
    let report: DiagnosticReport = caller.read(id).await?;
    let shop = shop
        .after(caller, "Nobody prints for this practice.")
        .await?;
    let number = shop.print(&report.display).await;
    let number =
        number.map_err(|error| Problem::upstream("The print shop did not answer.", error))?;

    let report = caller.hold::<DiagnosticReport>(id).await?;
    caller
        .update(report, &json!({ "rawStorageKey": number }))
        .await?;
    Ok(NoContent)
}

async fn letter(
    caller: &mut Caller,
    Id(id): Id,
    Shared(letterhead): Shared<Letterhead>,
) -> Result<Response, Problem> {
    let report: DiagnosticReport = caller.read(id).await?;
    caller.note(Event {
        action: "report.printed",
        target: DiagnosticReport::NAME,
        id: id.to_string(),
        chart: Some(report.patient_id),
        facility: None,
        metadata: json!({ "status": report.status }),
    });
    let text = format!("{}\n\n{}", letterhead.0, report.display);
    Ok(content("text/plain; charset=utf-8", text))
}

/// Goes on after the request is over, and writes down each time what it did.
async fn ring(caller: &mut Caller) -> Result<Response, Problem> {
    let trail = caller.trail();
    let (send, receive) = mpsc::channel::<Result<Bytes, Problem>>(1);
    tokio::spawn(async move {
        for time in 1..=3 {
            let rung = Event {
                action: "bell.rung",
                target: "Bell",
                id: time.to_string(),
                chart: None,
                facility: None,
                metadata: json!({}),
            };
            // What is not written down does not happen.
            let line = trail.note(rung).await.map(|()| Bytes::from("ding\n"));
            if send.send(line).await.is_err() {
                return;
            }
        }
    });
    let lines = futures_util::stream::unfold(receive, async |mut receive| {
        Some((receive.recv().await?, receive))
    });
    Ok(content("text/event-stream", Content::from_stream(lines)))
}

async fn opening_hours(visitor: &mut Visitor) -> Result<Response, Problem> {
    let text = format!("From nine to five. You are request {}.", visitor.request_id);
    let mut answer = content("text/plain", text);
    *answer.status_mut() = StatusCode::ACCEPTED;
    Ok(answer)
}

async fn fhir(caller: &mut Caller, Id(id): Id) -> Result<Response, Problem> {
    let report: Option<DiagnosticReport> = caller.find(id).await?;
    let report = report.ok_or_else(|| Problem::not_found("No such DiagnosticReport."))?;
    let resource = json!({ "resourceType": "DiagnosticReport", "id": report.id });
    Ok(content("application/fhir+json", resource.to_string()))
}

async fn count(caller: &mut Caller) -> Result<Response, Problem> {
    let mut everybody = caller.every_chart(Purpose::Export)?;
    let patients: Vec<Patient> = everybody.all(&Filter::default(), &[]).await?;
    Ok(content("application/fhir+json", patients.len().to_string()))
}
