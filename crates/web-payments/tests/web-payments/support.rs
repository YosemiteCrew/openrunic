//! A billing office to test with: the pages, and an API behind them.

use axum::http::Request;
use jiff::SignedDuration;
use jiff::civil::Date;
use jiff::tz::Offset;
use openrunic_api_core::testing::Demo;
use openrunic_api_core::{Page, Principal, Route};
use openrunic_api_payments::lines::StatementLineAnswer;
use openrunic_api_payments::path::{
    PAYMENTS, WORKLIST, statement as statement_of, statement_lines,
};
use openrunic_app_core::testing::{self, Server, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::Table;
use openrunic_database::tables::financial::{ChargeItem, Claim, ClaimLine, Payment, Statement};
use openrunic_database::tables::practice::Facility;
use openrunic_database::tables::registration::Patient;
use openrunic_schema::{Day, Instant};
use serde_json::{Value, json};
use uuid::Uuid;

/// What a page says when it could not find out what to send or to record.
pub const NOT_DONE: &str = "Nothing was sent or recorded, because openrunic could not read what is owed. \
     Everything you chose and typed is still here. Check it, then try again.";

/// An identifier like all the others, which nothing has.
pub const NOBODY: &str = "019f7285-0000-7000-8000-000000000000";

/// The billing office of the demo practice. The practice is a copy that belongs to one test.
pub struct Office {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

fn routes() -> Vec<Route> {
    let routes = [
        openrunic_api_patients::routes(),
        openrunic_api_payments::routes(),
        openrunic_api_platform::routes(),
    ];
    routes.into_iter().flatten().collect()
}

/// The pages with the API itself behind them, on 12 August 2026.
pub async fn office() -> Office {
    let (api, demo) = testing::demo(routes()).await;
    let server = Server::new(testing::app(openrunic_web_payments::pages()), &api);
    Office { api, demo, server }
}

/// The same on the day that the computer says it is. The API goes by that clock when it says how old a debt is and when the
/// next notice is due, so whatever is about that has to happen today.
pub async fn office_today() -> Office {
    let now = Instant::now();
    let demo = Demo::on(now.day(), routes()).await.unwrap();
    let api = StandIn::before(&demo.serve().await.unwrap()).await;
    let server = Server::new(testing::app(openrunic_web_payments::pages()), &api);
    server.is_at(*now);
    Office { api, demo, server }
}

/// A date as the pages write it.
pub fn written(day: Date) -> String {
    day.strftime("%-d %b %Y").to_string()
}

impl Office {
    /// Somebody in the billing office, who has opened this page.
    pub async fn at(&self, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in("biller");
        visitor.open(address).await;
        visitor
    }

    /// Somebody in the billing office of these facilities and of no other, who has opened this page.
    pub async fn only_at(&self, codes: &[&str], address: &str) -> Visitor {
        let mut facilities = Vec::new();
        for code in codes {
            facilities.push(self.demo.id_of::<Facility>("code", code).await.unwrap());
        }
        let who = Principal {
            facilities,
            ..self.demo.principal("biller")
        };
        let mut visitor = self.server.signed_in_with(&self.demo, who);
        visitor.open(address).await;
        visitor
    }

    /// The day so many days after today, or before it.
    pub fn day(&self, days: i64) -> Date {
        let there = self.server.now() + SignedDuration::from_hours(24 * days);
        Offset::UTC.to_datetime(there).date()
    }

    /// Takes away somebody's access to the patient portal.
    pub async fn takes_portal_from(&self, patient: Uuid) {
        let practice = self.demo.open().await.unwrap();
        let this = Filter::default().is("id", patient);
        let change = json!({ "portalEnabled": false });
        practice.update::<Patient>(&this, &change).await.unwrap();
        practice.commit().await.unwrap();
    }

    /// Has everybody pay what they owe. The statements keep their state.
    pub async fn pays_everything(&self) {
        let practice = self.demo.open().await.unwrap();
        let paid = json!({ "balanceCents": 0 });
        practice
            .update::<Statement>(&Filter::default(), &paid)
            .await
            .unwrap();
        practice.commit().await.unwrap();
    }

    /// Has this statement been written in another currency.
    pub async fn writes_in(&self, currency: &str, statement: Uuid) {
        let practice = self.demo.open().await.unwrap();
        let this = Filter::default().is("id", statement);
        let change = json!({ "currency": currency });
        practice.update::<Statement>(&this, &change).await.unwrap();
        practice.commit().await.unwrap();
    }

    /// Has the first visit of a statement cost more than the statement says, which asks for all that was open until now: a
    /// vaccine for 10 dollars has come in for the day before, and the service that was there costs 5 dollars more. These two are
    /// the answer, with the vaccine at the end.
    pub async fn charges_more_since(&self, statement: &Statement) -> [Uuid; 2] {
        let biller = self.demo.signed_in_as("biller");
        let lines = self.lines(statement).await;
        let open: i64 = lines.iter().map(|line| line.outstanding_cents).sum();
        // A statement of the demo practice says what it asked for once somebody has said another balance.
        for cents in [open + 1, open] {
            let balance = json!({ "balanceCents": cents });
            let answer = biller.patch(&statement_of(statement.id), &balance).await;
            assert_eq!(answer.status, 200, "{answer}");
        }
        let told = lines[0].open[0].charge_item_id.unwrap();
        let charge: ChargeItem = self.row(told).await;
        let dearer = json!({ "totalPriceCents": charge.total_price_cents + 500 });
        self.changes::<ChargeItem>(told, &dearer).await;
        [told, self.gives_a_vaccine_too(told, 1_000).await]
    }

    pub async fn lines(&self, statement: &Statement) -> Vec<StatementLineAnswer> {
        let biller = self.demo.signed_in_as("biller");
        let lines = biller.get(&statement_lines(statement.id)).await;
        lines.json::<Page<_>>().unwrap().data
    }

    /// Has a vaccine for so much come in now, for the visit of this charge and the day before it.
    pub async fn gives_a_vaccine_too(&self, charge: Uuid, cents: i32) -> Uuid {
        let charge: ChargeItem = self.row(charge).await;
        let day_before = Day::from(charge.service_date.yesterday().unwrap());
        let now = Instant::now();
        let own = json!({
            "id": Uuid::now_v7(), "code": "DEMO-VACCINE-1", "display": "Giving a vaccine",
            "totalPriceCents": cents, "serviceDate": day_before, "createdAt": now, "updatedAt": now,
        });
        self.adds::<ChargeItem>(json!(charge), own).await.id
    }

    /// Puts charges of a visit on a claim about which an insurer has still to decide.
    pub async fn claims(&self, charges: &[Uuid]) -> Uuid {
        let charge: ChargeItem = self.row(charges[0]).await;
        let every = Filter::default();
        let line = self.demo.rows::<ClaimLine>(&every).await.unwrap().remove(0);
        let claim: Claim = self.row(line.claim_id).await;
        let own = json!({
            "id": Uuid::now_v7(), "patientId": charge.patient_id, "encounterId": charge.encounter_id,
            "status": "SUBMITTED", "priorClaimId": null, "secondaryOfId": null,
            "patientResponsibilityCents": 0, "createdAt": Instant::now(),
        });
        let claim = self.adds::<Claim>(json!(claim), own).await.id;
        for (sequence, charge) in (1..).zip(charges) {
            let own = json!({
                "id": Uuid::now_v7(), "claimId": claim, "chargeItemId": charge,
                "sequence": sequence,
            });
            self.adds::<ClaimLine>(json!(line), own).await;
        }
        claim
    }

    /// The insurer has decided that so much of a claim is for the patient.
    pub async fn decides(&self, claim: Uuid, cents: i32) {
        let decided = json!({ "status": "PAID", "patientResponsibilityCents": cents });
        self.changes::<Claim>(claim, &decided).await;
    }

    pub async fn row<T: Table>(&self, id: Uuid) -> T {
        let this = Filter::default().is("id", id);
        self.demo.rows::<T>(&this).await.unwrap().remove(0)
    }

    pub async fn changes<T: Table>(&self, id: Uuid, change: &Value) {
        let practice = self.demo.open().await.unwrap();
        let this = Filter::default().is("id", id);
        practice.update::<T>(&this, change).await.unwrap();
        practice.commit().await.unwrap();
    }

    /// Another row like this one, with these values of its own.
    async fn adds<T: Table>(&self, mut like: Value, own: Value) -> T {
        let own = own.as_object().unwrap().clone();
        like.as_object_mut().unwrap().extend(own);
        self.demo.insert(&like).await.unwrap()
    }

    /// The payments of the practice, with the one that was recorded last at the end.
    pub async fn payments(&self) -> Vec<Payment> {
        let mut payments = self.demo.rows::<Payment>(&Filter::default()).await.unwrap();
        payments.sort_by_key(|payment| payment.created_at);
        payments
    }

    /// The payment with this number on its receipt.
    pub async fn receipt(&self, number: &str) -> Payment {
        let payments = self.payments().await.into_iter();
        let mut payments = payments.filter(|payment| payment.reference.as_deref() == Some(number));
        payments.next().unwrap()
    }

    pub async fn statements(&self) -> Vec<Statement> {
        self.demo
            .rows::<Statement>(&Filter::default())
            .await
            .unwrap()
    }

    /// The statement of the demo practice that says so much, which is a different sum on each of those that tests ask for.
    pub async fn statement(&self, balance_cents: i32) -> Statement {
        let mut found = self.statements().await;
        found.retain(|statement| statement.balance_cents == balance_cents);
        assert_eq!(found.len(), 1, "{balance_cents}");
        found.remove(0)
    }

    /// The same statement as it is now.
    pub async fn now(&self, statement: Uuid) -> Statement {
        let mut statements = self.statements().await;
        statements.retain(|one| one.id == statement);
        statements.remove(0)
    }
}

/// Somebody in an office whose API says only what a test has told it, and who has opened no page yet. Nobody owes anything there,
/// and nobody has paid anything.
pub async fn stand_in() -> (StandIn, Server, Visitor) {
    let api = StandIn::start().await;
    let server = Server::new(testing::app(openrunic_web_payments::pages()), &api);
    let visitor = server.signed_in("biller");
    api.answers("GET", WORKLIST, &json!({ "items": [], "total": 0 }));
    api.answers("GET", PAYMENTS, &page(&[]));
    api.answers("GET", openrunic_api_patients::path::PATIENTS, &page(&[]));
    (api, server, visitor)
}

/// The page that somebody is on, as it comes from the server. What only the eye sees, such as a colour, is in it.
pub async fn markup(visitor: &mut Visitor) -> String {
    let page = Request::get(visitor.address()).body(String::new()).unwrap();
    String::from_utf8(visitor.send(page).await.into_body()).unwrap()
}

/// The button that prints. It is hidden until the program in the browser brings it to light, because nothing else can print.
pub async fn print_button(visitor: &mut Visitor) -> String {
    let page = markup(visitor).await;
    let mut buttons = page.split("<button").skip(1);
    let button = buttons.find(|button| button.contains("data-print"));
    let button = button.unwrap().split("</button>").next().unwrap();
    assert!(button.contains("hidden"), "{button}");
    button.to_owned()
}

/// A page of a list, in the words of the API.
pub fn page(rows: &[Value]) -> Value {
    json!({ "data": rows, "page": { "page": 1, "pageSize": 100, "total": rows.len(), "totalPages": 1 } })
}
