//! A practice to test with: the pages, and an API behind them.

use openrunic_api_core::DEMO_FACILITY;
use openrunic_api_core::axum::http::Request;
use openrunic_api_core::testing::Demo;
use openrunic_api_inbox::path::TASKS;
use openrunic_api_orders::path::{RESULTS, analytes, result};
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_platform::path::{ME, user};
use openrunic_app_core::testing::{self, Element, Role, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::Table;
use openrunic_database::tables::clinical::Encounter;
use openrunic_database::tables::inbox::Task;
use openrunic_database::tables::orders::{DiagnosticReport, ResultObservation};
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::tables::registration::Patient;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// The demo practice in the middle of its day. It is a copy that belongs to one test.
pub struct Clinic {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

/// The pages with the API itself behind them.
pub async fn clinic() -> Clinic {
    let routes = [
        openrunic_api_clinical::routes(),
        openrunic_api_forms::routes(),
        openrunic_api_inbox::routes(),
        openrunic_api_orders::routes(),
        openrunic_api_patients::routes(),
        openrunic_api_platform::routes(),
    ];
    let routes = routes.into_iter().flatten().collect();
    let (api, demo) = testing::demo(routes).await;
    let server = Server::new(testing::app(openrunic_web_worklists::pages()), &api);
    Clinic { api, demo, server }
}

impl Clinic {
    /// Dr. Okafor, who has opened this page.
    pub async fn doctor(&self, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in("clinician");
        visitor.open(address).await;
        visitor
    }

    /// The one row of the practice that has this in this column.
    pub async fn one<T: Table>(&self, column: &'static str, value: &str) -> T {
        let filter = Filter::default().is(column, value);
        let mut rows = self.demo.rows::<T>(&filter).await.unwrap();
        assert_eq!(rows.len(), 1, "{column} {value}");
        rows.remove(0)
    }

    /// The report of this name that nobody has signed when the day begins.
    pub async fn report(&self, display: &str) -> DiagnosticReport {
        let filter = Filter::default().is("display", display);
        let mut rows: Vec<DiagnosticReport> = self.demo.rows(&filter).await.unwrap();
        rows.retain(|report| report.reviewed_at.is_none());
        assert_eq!(rows.len(), 1, "{display}");
        rows.remove(0)
    }

    /// One more report like this one: a row of its own with this name, a value in it, and a task that asks for it.
    pub async fn one_like(&self, report: &DiagnosticReport, display: &str) -> DiagnosticReport {
        let task: Task = self.one("subjectId", &report.id.to_string()).await;
        let values = Filter::default().is("diagnosticReportId", report.id);
        let values: Vec<ResultObservation> = self.demo.rows(&values).await.unwrap();
        let fresh = copy(report, json!({ "display": display }));
        let fresh: DiagnosticReport = self.demo.insert(&fresh).await.unwrap();
        let value = copy(&values[0], json!({ "diagnosticReportId": fresh.id }));
        let _: ResultObservation = self.demo.insert(&value).await.unwrap();
        let task = copy(&task, json!({ "subjectId": fresh.id }));
        let _: Task = self.demo.insert(&task).await.unwrap();
        fresh
    }

    /// Somebody whom a colleague saw over a year ago and nobody since, so that their chart is closed to everybody else.
    pub async fn long_gone(&self) -> Uuid {
        let row = json!({
            "mrn": "OR-100999", "givenName": "Exampla", "familyName": "Newcomer", "birthDate": "1990-02-03",
        });
        let patient: Patient = self.demo.insert(&row).await.unwrap();
        let visit = json!({
            "patientId": patient.id,
            "facilityId": self.demo.id_of::<Facility>("name", DEMO_FACILITY).await.unwrap(),
            "providerId": self.demo.id_of::<User>("familyName", "Testberg").await.unwrap(),
            "startedAt": "2025-11-20T09:00:00.000Z",
        });
        let _: Encounter = self.demo.insert(&visit).await.unwrap();
        patient.id
    }

    /// The report with this identifier, as it stands now.
    pub async fn report_now(&self, id: Uuid) -> DiagnosticReport {
        self.now(id).await
    }

    /// The item of the inbox with this identifier, as it stands now.
    pub async fn task_now(&self, id: Uuid) -> Task {
        self.now(id).await
    }

    async fn now<T: Table>(&self, id: Uuid) -> T {
        self.one("id", &id.to_string()).await
    }
}

/// A row like this one, with an identifier of its own and everything in `different`.
fn copy(row: &impl Serialize, different: Value) -> Value {
    let copy = json!({ "id": Uuid::now_v7() });
    with(with(serde_json::to_value(row).unwrap(), copy), different)
}

/// Whoever is signed in where the API says only what a test has told it.
pub const MYSELF: Uuid = id(1);

/// The one patient there.
pub const PATIENT: Uuid = id(2);

/// An identifier, of which there are as many as a test needs.
pub const fn id(number: u128) -> Uuid {
    Uuid::from_u128(0x0198_7000_0000_7000_8000_0000_0000_0000 + number)
}

/// Somebody of the staff whose API says only what a test has told it, and who has opened no page yet. It knows who
/// they are, and one patient.
pub async fn stand_in() -> (StandIn, Visitor) {
    let api = StandIn::start().await;
    let may = [
        "encounter.read",
        "encounter.write",
        "form.read",
        "message.read",
        "message.write",
        "result.read",
        "result.write",
        "task.write",
    ];
    let me = json!({ "roles": ["clinician"], "permissions": may, "userId": MYSELF });
    api.answers("GET", ME, &me);
    api.answers("GET", &user(MYSELF), &colleague(MYSELF, "Ada", "Ownself"));
    lists(
        &api,
        PATIENTS,
        &[patient(PATIENT, "Testina", "Patientsson")],
    );
    let server = Server::new(testing::app(openrunic_web_worklists::pages()), &api);
    let visitor = server.signed_in("clinician");
    (api, visitor)
}

/// Tells the API what all of a list is.
pub fn lists(api: &StandIn, path: &str, rows: &[Value]) {
    api.answers("GET", path, &page(rows, rows.len()));
}

/// A page of a list that has this many rows in all.
pub fn page(rows: &[Value], total: usize) -> Value {
    let page = json!({
        "page": 1,
        "pageSize": 100,
        "total": total,
        "totalPages": total.div_ceil(100).max(1),
    });
    json!({ "data": rows, "page": page })
}

/// Tells the API that somebody is asked to look at each of these reports.
pub fn waiting(api: &StandIn, reports: &[Value]) {
    let tasks: Vec<Value> = (1000..)
        .zip(reports)
        .map(|(number, report)| about(number, report))
        .collect();
    lists(api, TASKS, &tasks);
    there_are(api, reports);
}

/// Tells the API which reports there are, each with as many values as it says.
pub fn there_are(api: &StandIn, reports: &[Value]) {
    lists(api, RESULTS, reports);
    for report in reports {
        let id: Uuid = report["id"].as_str().unwrap().parse().unwrap();
        api.answers("GET", &result(id), report);
        let count = report["analyteCount"].as_u64().unwrap();
        let values: Vec<Value> = (0..count.into())
            .map(|number| analyte(2000 + number, report, json!({})))
            .collect();
        lists(api, &analytes(id), &values);
    }
}

/// The item that asks somebody to look at a report.
pub fn about(number: u128, report: &Value) -> Value {
    let subject = json!({ "subjectType": "DiagnosticReport", "subjectId": report["id"] });
    item(number, "RESULT", subject)
}

/// An item of the inbox of whoever is asking, with everything in `different` in place of what it would have.
pub fn item(number: u128, kind: &str, different: Value) -> Value {
    let task = json!({
        "id": id(number),
        "type": kind,
        "status": "OPEN",
        "priority": "NORMAL",
        "patientId": PATIENT,
        "title": format!("Item {number}"),
        "assigneeType": "USER",
        "assigneeUserId": MYSELF,
        "slaState": "OK",
        "createdAt": "2026-08-11T09:00:00.000Z",
        "updatedAt": "2026-08-11T09:00:00.000Z",
    });
    with(task, different)
}

/// A report with one value that is in range and that nobody has signed, with everything in `different` in place of what it
/// would have.
pub fn report(number: u128, panel: &str, different: Value) -> Value {
    let report = json!({
        "id": id(number),
        "patientId": PATIENT,
        "status": "FINAL",
        "category": "LAB",
        "code": "24321-2",
        "codeSystem": "http://loinc.org",
        "display": panel,
        "performingLabName": "Cedar Reference Lab",
        "abnormalFlag": "NORMAL",
        "effectiveAt": "2026-08-12T07:05:00.000Z",
        "issuedAt": "2026-08-12T09:40:00.000Z",
        "analyteCount": 1,
        "createdAt": "2026-08-12T09:40:00.000Z",
        "updatedAt": "2026-08-12T09:40:00.000Z",
    });
    let mut report = with(report, different);
    // The API says of a report that nobody has marked what it says of its furthest value.
    let furthest = report.pointer("/mostAbnormal/abnormalFlag").cloned();
    if report["abnormalFlag"] == "NORMAL" {
        report["abnormalFlag"] = furthest.unwrap_or("NORMAL".into());
    }
    report
}

/// A potassium of 4.2 in a report, with everything in `different` in place of what it would have.
pub fn analyte(number: u128, report: &Value, different: Value) -> Value {
    let analyte = json!({
        "id": id(number),
        "diagnosticReportId": report["id"],
        "patientId": PATIENT,
        "status": "FINAL",
        "sequence": 1,
        "code": "2823-3",
        "codeSystem": "http://loinc.org",
        "display": "Potassium",
        "valueNumber": 4.2,
        "unit": "mmol/L",
        "referenceLow": 3.5,
        "referenceHigh": 5.1,
        "abnormalFlag": "NORMAL",
        "effectiveAt": "2026-08-12T07:05:00.000Z",
        "previous": [],
        "createdAt": "2026-08-12T09:40:00.000Z",
        "updatedAt": "2026-08-12T09:40:00.000Z",
    });
    with(analyte, different)
}

/// Somebody of the staff.
pub fn colleague(id: Uuid, given: &str, family: &str) -> Value {
    json!({
        "id": id,
        "email": "somebody@example.org",
        "givenName": given,
        "familyName": family,
        "credential": "MD",
        "isProvider": true,
        "locale": "en",
        "status": "ACTIVE",
        "createdAt": "2026-01-02T03:04:05.000Z",
        "updatedAt": "2026-01-02T03:04:05.000Z",
    })
}

/// A patient.
pub fn patient(id: Uuid, given: &str, family: &str) -> Value {
    json!({
        "id": id,
        "mrn": "OR-100482",
        "name": { "given": given, "family": family },
        "birthDate": "1980-02-03",
        "sexAtBirth": "FEMALE",
        "raceCodes": [],
        "ethnicityCodes": [],
        "languageCode": "en-US",
        "telecom": {},
        "address": { "country": "US" },
        "sensitivityClass": "NORMAL",
        "portalEnabled": false,
        "active": true,
        "createdAt": "2026-01-02T03:04:05.000Z",
        "updatedAt": "2026-01-02T03:04:05.000Z",
    })
}

/// Sends a form that is on none of the pages, from the browser of somebody who is signed in, and gives the status of the
/// answer. Then the page is open that the answer leads to.
pub async fn made_up(visitor: &mut Visitor, address: &str, fields: &[(&str, String)]) -> u16 {
    let fields: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let request = Request::post(address)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(fields.join("&"))
        .unwrap();
    let answer = visitor.send(request).await;
    if let Some(next) = answer.headers().get("location") {
        visitor.open(next.to_str().unwrap()).await;
    }
    answer.status().as_u16()
}

/// What the API says when it does not do what it was asked for.
pub fn problem(status: u16, title: &str, detail: &str) -> Value {
    json!({ "type": "about:blank", "title": title, "status": status, "detail": detail })
}

/// What the rows of a list say, from the first to the last.
pub fn rows(visitor: &Visitor, list: &str) -> Vec<String> {
    let list = visitor.find(Role::List.named(list));
    let rows = list.all(Role::ListItem);
    rows.iter().map(Element::text).collect()
}

/// The questions that the API was asked about one path, as their queries.
pub fn queries(api: &StandIn, path: &str) -> Vec<String> {
    let asked = api.asked();
    let queries = asked.iter().filter_map(|asked| {
        let (of, query) = asked.address.split_once('?')?;
        (asked.method == "GET" && of == path).then(|| query.to_owned())
    });
    queries.collect()
}

/// A row with other things in some of its fields.
pub fn with(mut row: Value, different: Value) -> Value {
    if let (Value::Object(row), Value::Object(different)) = (&mut row, different) {
        row.extend(different);
    }
    row
}
