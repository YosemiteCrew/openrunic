//! A practice to test with: the pages, and an API behind them.

use axum::http::{Request, StatusCode};
use openrunic_api_claims::path::{CHARGES, CLAIMS};
use openrunic_api_clinical::path::{ENCOUNTERS, NOTES};
use openrunic_api_core::testing::Demo;
use openrunic_api_forms::path::{DEFINITIONS, SUBMISSIONS};
use openrunic_api_orders::path::RESULTS;
use openrunic_api_patients::path::{APPOINTMENTS, PATIENTS};
use openrunic_api_payments::path::WORKLIST;
use openrunic_api_platform::path::{FACILITIES, USERS};
use openrunic_app_core::format::Money;
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::Table;
use openrunic_database::tables::forms::FormDefinition;
use openrunic_i18n::Language;
use serde_json::{Value, json};

/// The demo practice, on Wednesday, 12 August 2026, at 10:20. It is a copy that belongs to one test.
pub struct Practice {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

/// The pages with the API itself behind them.
pub async fn practice() -> Practice {
    let routes = [
        openrunic_api_claims::routes(),
        openrunic_api_clinical::routes(),
        openrunic_api_fhir::routes(),
        openrunic_api_forms::routes(),
        openrunic_api_orders::routes(),
        openrunic_api_patients::routes(),
        openrunic_api_payments::routes(),
        openrunic_api_platform::routes(),
    ];
    let (api, demo) = testing::demo(routes.into_iter().flatten().collect()).await;
    let server = Server::new(testing::app(openrunic_web_reports::pages()), &api);
    Practice { api, demo, server }
}

impl Practice {
    /// Somebody with this role, who has opened this page.
    pub async fn at(&self, role: &str, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in(role);
        visitor.open(address).await;
        visitor
    }

    /// Everything in a table of the practice.
    pub async fn rows<T: Table>(&self) -> Vec<T> {
        self.demo.rows::<T>(&Filter::default()).await.unwrap()
    }

    /// The versions of a form, the oldest first.
    pub async fn versions(&self, key: &str) -> Vec<FormDefinition> {
        let mut versions = self.rows::<FormDefinition>().await;
        versions.retain(|version| version.key == key);
        versions.sort_by_key(|version| version.version);
        versions
    }

    /// What was sent to the API to be written, in order.
    pub fn sent(&self) -> Vec<Value> {
        let asked = self.api.asked();
        let sent = asked.iter().filter(|asked| asked.method != "GET");
        sent.map(|asked| asked.json()).collect()
    }
}

/// Somebody in a practice that has nothing in it yet, and who has opened no page.
pub async fn nothing_yet(role: &str) -> (StandIn, Server, Visitor) {
    let api = StandIn::start().await;
    for list in [
        APPOINTMENTS,
        CHARGES,
        CLAIMS,
        DEFINITIONS,
        ENCOUNTERS,
        FACILITIES,
        NOTES,
        PATIENTS,
        RESULTS,
        SUBMISSIONS,
        USERS,
    ] {
        api.answers("GET", list, &rows_of(&[]));
    }
    api.answers("GET", WORKLIST, &json!({ "items": [], "total": 0 }));
    let server = Server::new(testing::app(openrunic_web_reports::pages()), &api);
    let visitor = server.signed_in(role);
    (api, server, visitor)
}

/// Rows in the words of the API.
pub fn rows_of(rows: &[Value]) -> Value {
    json!({
        "data": rows,
        "page": { "page": 1, "pageSize": 100, "total": rows.len(), "totalPages": 1 },
    })
}

/// A refusal in the words of the API.
pub fn problem(status: u16, detail: &str) -> Value {
    json!({
        "type": "about:blank",
        "title": "Refused",
        "status": status,
        "detail": detail,
        "instance": "/",
        "traceId": "a-request-of-a-test",
    })
}

/// An amount as it stands in a sentence.
pub fn dollars(cents: i64) -> String {
    Money::new(Language::En, cents, "USD").text()
}

/// An amount as it is read out in a table, where the figures are only for the eye.
pub fn spoken(cents: i64) -> String {
    Money::new(Language::En, cents, "USD").spoken()
}

/// Sends something to a page as a form of it would, whatever the page itself offers. The page that is open stays, so this
/// is the status of the answer and what it says.
pub async fn send(visitor: &mut Visitor, address: &str, fields: &str) -> (StatusCode, String) {
    let request = Request::post(address)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(fields.to_owned())
        .unwrap();
    let answer = visitor.send(request).await;
    let page = String::from_utf8(answer.body().clone()).unwrap();
    (answer.status(), page)
}
