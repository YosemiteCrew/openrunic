//! A billing office to test with: the pages, and an API behind them.

use openrunic_api_core::Principal;
use openrunic_api_core::testing::Demo;
use openrunic_app_core::testing::{self, Element, Role, Server, StandIn, Visitor};
use openrunic_database::tables::financial::Claim;
use openrunic_database::tables::practice::Facility;
use openrunic_database::tables::registration::Patient;
use openrunic_database::{Filter, tables::Table};
use serde_json::{Value, json};
use uuid::Uuid;

/// The billing office of the demo practice in the middle of its day. The practice is a copy that belongs to one test.
pub struct Office {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

/// The pages with the API itself behind them.
pub async fn office() -> Office {
    let routes = [
        openrunic_api_claims::routes(),
        openrunic_api_clinical::routes(),
        openrunic_api_patients::routes(),
        openrunic_api_payments::routes(),
        openrunic_api_platform::routes(),
    ];
    let (api, demo) = testing::demo(routes.into_iter().flatten().collect()).await;
    let server = Server::new(testing::app(openrunic_web_claims::pages()), &api);
    Office { api, demo, server }
}

impl Office {
    /// Somebody who bills, and has opened this page.
    pub async fn biller(&self, address: &str) -> Visitor {
        self.at("biller", address).await
    }

    /// Somebody with this role, who has opened this page.
    pub async fn at(&self, role: &str, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in(role);
        visitor.open(address).await;
        visitor
    }

    /// Somebody who bills at these facilities and at no other, and has opened this page.
    pub async fn biller_only_at(&self, codes: &[&str], address: &str) -> Visitor {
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

    /// The rows with this in this column.
    pub async fn rows<T: Table>(&self, column: &'static str, value: Uuid) -> Vec<T> {
        let filter = Filter::default().is(column, value);
        self.demo.rows(&filter).await.unwrap()
    }

    /// Every row of a table.
    pub async fn every<T: Table>(&self) -> Vec<T> {
        self.demo.rows(&Filter::default()).await.unwrap()
    }

    /// The claim that was sent under this number.
    pub async fn claim(&self, number: &str) -> Claim {
        let claims = self.every::<Claim>().await;
        let has = |claim: &Claim| claim.control_numbers["patientControlNumber"] == number;
        claims.into_iter().find(has).unwrap()
    }

    /// Changes a claim behind the back of whoever has a page with it open.
    pub async fn changes(&self, claim: &Claim, change: Value) {
        let practice = self.demo.open().await.unwrap();
        let this = Filter::default().is("id", claim.id);
        practice.update::<Claim>(&this, &change).await.unwrap();
        practice.commit().await.unwrap();
    }

    /// The patient with this family name.
    pub async fn patient(&self, family: &str) -> Patient {
        let patients = self.every::<Patient>().await;
        let is = |patient: &Patient| patient.family_name == family;
        patients.into_iter().find(is).unwrap()
    }
}

/// Somebody who bills, at an API that says only what a test has told it.
pub async fn stand_in() -> (StandIn, Visitor) {
    let api = StandIn::start().await;
    let server = Server::new(testing::app(openrunic_web_claims::pages()), &api);
    let visitor = server.signed_in("biller");
    (api, visitor)
}

/// A list with nothing in it.
pub fn nothing() -> Value {
    json!({ "data": [], "page": { "page": 1, "pageSize": 100, "total": 0, "totalPages": 0 } })
}

/// The row of a table that has this in it.
pub fn row<'a>(visitor: &'a Visitor, text: &str) -> Element<'a> {
    let rows = visitor.all(Role::Row);
    let mut found = rows.into_iter().filter(|row| row.text().contains(text));
    let row = found.next().unwrap_or_else(|| panic!("no row has {text}"));
    assert!(found.next().is_none(), "more than one row has {text}");
    row
}

/// The amounts of money in a text, in cents and in their order.
pub fn amounts(text: &str) -> Vec<i64> {
    let points = text.match_indices('.').filter_map(|(point, _)| {
        let cents: i64 = text.get(point + 1..point + 3)?.parse().ok()?;
        let before = text.get(..point)?;
        let is_part = |letter: char| letter.is_ascii_digit() || letter == ',';
        let whole = before.rsplit(|letter| !is_part(letter)).next()?;
        let whole: i64 = whole.replace(',', "").parse().ok()?;
        Some(whole * 100 + cents)
    });
    points.collect()
}

/// The names of everything with this role, in the order of the page.
pub fn names(visitor: &Visitor, role: Role) -> Vec<String> {
    visitor.all(role).iter().map(Element::name).collect()
}
