//! A practice to test with: the pages, and an API behind them.

use axum::Router;
use axum::http::Request;
use maud::{Html, html};
use openrunic_api_core::testing::Demo;
use openrunic_app_core::testing::{self, Element, Role, Server, StandIn, Visitor};
use openrunic_app_core::{App, Link, Page};
use openrunic_database::tables::practice::{Facility, User};
use openrunic_database::{Filter, tables::Table};
use uuid::Uuid;

/// The demo practice on 12 August 2026, at twenty past ten. It is a copy that belongs to one test.
pub struct Practice {
    pub api: StandIn,
    pub demo: Demo,
    pub server: Server,
}

/// The pages with the API itself behind them.
pub async fn practice() -> Practice {
    let routes = [
        openrunic_api_patients::routes(),
        openrunic_api_platform::routes(),
    ];
    let (api, demo) = testing::demo(routes.into_iter().flatten().collect()).await;
    let server = Server::new(app(), &api);
    Practice { api, demo, server }
}

/// The pages in a frame that says where somebody is, as the one of the app does.
fn app() -> App {
    App {
        frame: |visit, page| {
            let body = html! {
                @if !page.breadcrumb.is_empty() {
                    nav aria-label="Breadcrumb" {
                        ol { @for step in &page.breadcrumb { li { (step_of_the_way(step)) } } }
                    }
                }
                (page.body)
            };
            (testing::app(Router::new()).frame)(visit, Page { body, ..page })
        },
        ..testing::app(openrunic_web_admin::pages())
    }
}

fn step_of_the_way(step: &Link) -> Html {
    html! {
        @if step.address.is_empty() { (step.label) } @else { a href=(step.address) { (step.label) } }
    }
}

impl Practice {
    /// Somebody who looks after the practice, and has opened this page.
    pub async fn admin(&self, address: &str) -> Visitor {
        self.at("admin", address).await
    }

    /// Somebody with this role, who has opened this page.
    pub async fn at(&self, role: &str, address: &str) -> Visitor {
        let mut visitor = self.server.signed_in(role);
        visitor.open(address).await;
        visitor
    }

    /// Every row of a table.
    pub async fn every<T: Table>(&self) -> Vec<T> {
        self.demo.rows(&Filter::default()).await.unwrap()
    }

    /// The account of somebody with this family name.
    pub async fn user(&self, family: &str) -> User {
        let users = self.every::<User>().await;
        let is = |user: &User| user.family_name == family;
        users.into_iter().find(is).unwrap()
    }

    /// The facility with this name.
    pub async fn facility(&self, name: &str) -> Facility {
        let facilities = self.every::<Facility>().await;
        let is = |facility: &Facility| facility.name == name;
        facilities.into_iter().find(is).unwrap()
    }

    /// The addresses that the API was asked for, and that begin like this.
    pub fn asked(&self, address: &str) -> Vec<String> {
        let asked = self.api.asked().into_iter().map(|asked| asked.address);
        asked.filter(|asked| asked.starts_with(address)).collect()
    }
}

/// The address of the page about somebody who works here.
pub fn page_of(user: Uuid) -> String {
    format!("/admin/users/{user}")
}

/// The names of everything with this role, in the order of the page.
pub fn names(visitor: &Visitor, role: Role) -> Vec<String> {
    visitor.all(role).iter().map(Element::name).collect()
}

/// The row of a table that has this in it.
pub fn row<'a>(visitor: &'a Visitor, text: &str) -> Element<'a> {
    let rows = visitor.all(Role::Row);
    let mut found = rows.into_iter().filter(|row| row.text().contains(text));
    let row = found.next().unwrap_or_else(|| panic!("no row has {text}"));
    assert!(found.next().is_none(), "more than one row has {text}");
    row
}

/// Sends a form that no page of ours has, and gives the status and the page of the answer.
pub async fn sends(visitor: &mut Visitor, address: &str, fields: &str) -> (u16, String) {
    let request = Request::post(address)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(fields.to_owned());
    let answer = visitor.send(request.unwrap()).await;
    let status = answer.status().as_u16();
    (status, String::from_utf8(answer.into_body()).unwrap())
}

/// How deep each heading of a page is, in the order of the page.
pub async fn levels(visitor: &mut Visitor, address: &str) -> Vec<u32> {
    let answer = visitor
        .send(Request::get(address).body(String::new()).unwrap())
        .await;
    let page = String::from_utf8(answer.into_body()).unwrap();
    let levels = page.split("<h").skip(1).filter_map(|rest| {
        let mut letters = rest.chars();
        let level = letters.next()?.to_digit(10)?;
        letters.next().filter(|next| " >".contains(*next))?;
        Some(level)
    });
    levels.collect()
}
