//! A list that comes in pages, a drawer over it, and the same rows as a file. Each of them has an address, so the
//! way back, a second window and a message to a colleague lead to what somebody has seen.

use std::num::NonZeroU64;

use axum::Router;
use axum::routing::get;
use maud::{Html, html};
use openrunic_api_core::{Page as Rows, Paging};
use openrunic_app_core::testing::{self, Role, Server, StandIn, Visitor};
use openrunic_app_core::{Answer, Asked, Page, Reply, Visit, address, format};
use openrunic_ui::{Control, Drawer, Press};
use serde::{Deserialize, Serialize};
use serde_json::json;

const VISITS: &str = "/bff/v0/visits";

/// One line of the list.
#[derive(Deserialize)]
struct Visited {
    id: u32,
    name: String,
}

/// What the address says: `/visits?page=2&open=7`.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default)]
struct Shown {
    page: Option<NonZeroU64>,
    open: Option<u32>,
}

async fn visits(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let page = shown.page.map_or(1, NonZeroU64::get);
    let found: Rows<Visited> = visit
        .find(
            VISITS,
            &Paging {
                page,
                page_size: 25,
                ..Paging::default()
            },
        )
        .await?;
    let list = address(
        "/visits",
        &Shown {
            open: None,
            ..shown
        },
    );
    let other = |page| {
        address(
            "/visits",
            &Shown {
                page: NonZeroU64::new(page),
                open: None,
            },
        )
    };
    let opened = |id| {
        address(
            "/visits",
            &Shown {
                open: Some(id),
                ..shown
            },
        )
    };
    let drawer = match shown.open {
        Some(id) => Some(drawer(&visit, id, &list).await?),
        None => None,
    };
    let body = html! {
        ul { @for visited in found.iter() { li { a href=(opened(visited.id)) { (visited.name) } } } }
        nav aria-label="Pages" {
            @if page > 1 { a href=(other(page - 1)) { "Newer" } }
            @if page < found.page.total_pages { a href=(other(page + 1)) { "Older" } }
        }
        (drawer.unwrap_or_default())
    };
    Ok(Page::new("Visits", body))
}

/// One of them, over the list. To close it is to go to the list without it.
async fn drawer(visit: &Visit, id: u32, list: &str) -> Answer<Html> {
    let found = visit.get::<Visited>(&format!("{VISITS}/{id}")).await;
    let body = visit.part(
        "this visit",
        found,
        |visited| html! { p { "Number " (visited.id) } },
    )?;
    Ok(html! {
        (Drawer {
            title: "Visit",
            body,
            close: Some(Control { label: "Close", press: Press::Open(list) }),
            ..Drawer::default()
        })
    })
}

async fn file(visit: Visit) -> Answer<Reply> {
    let found: Vec<Visited> = visit.all(VISITS, &()).await?;
    let rows = found
        .into_iter()
        .map(|visited| vec![visited.id.to_string(), visited.name]);
    let header = vec!["Number".to_owned(), "Name".to_owned()];
    let table = format::csv([header].into_iter().chain(rows));
    Ok(Reply::file("visits.csv", "text/csv; charset=utf-8", table))
}

/// Somebody in front of a list with two pages.
async fn desk() -> (StandIn, Visitor) {
    let api = StandIn::start().await;
    let page = |number: u32, id: u32, name: &str| {
        let numbers = json!({ "page": number, "pageSize": 25, "total": 26, "totalPages": 2 });
        json!({ "data": [{ "id": id, "name": name }], "page": numbers })
    };
    for size in [25, 100] {
        api.answers(
            "GET",
            &format!("{VISITS}?page=1&pageSize={size}"),
            &page(1, 7, "Tess"),
        );
        api.answers(
            "GET",
            &format!("{VISITS}?page=2&pageSize={size}"),
            &page(2, 8, "=Boris"),
        );
    }
    api.answers(
        "GET",
        &format!("{VISITS}/8"),
        &json!({ "id": 8, "name": "=Boris" }),
    );
    let pages = Router::new()
        .route("/visits", get(visits))
        .route("/visits.csv", get(file));
    let visitor = Server::new(testing::app(pages), &api).signed_in("clinician");
    (api, visitor)
}

#[tokio::test]
async fn every_page_of_a_list_has_an_address() {
    let (_, mut visitor) = desk().await;
    visitor.open("/visits").await;
    visitor.sees("Tess");
    visitor.finds_no("Newer");
    visitor.press("Older").await;
    assert_eq!(visitor.address(), "/visits?page=2");
    visitor.sees("=Boris");
    visitor.finds_no("Older");
    visitor.press("Newer").await;
    assert_eq!(visitor.address(), "/visits?page=1");
    // An address that somebody has typed wrong is the first page and no error.
    for nonsense in ["0", "-1", "two"] {
        visitor.open(&format!("/visits?page={nonsense}")).await;
        visitor.sees("Tess");
    }
}

#[tokio::test]
async fn a_drawer_has_an_address_and_closes_to_the_page_under_it() {
    let (api, mut visitor) = desk().await;
    visitor.open("/visits?page=2").await;
    visitor.press("=Boris").await;
    assert_eq!(visitor.address(), "/visits?page=2&open=8");
    visitor.find(Role::Dialog.named("Visit")).says("Number 8");
    // While it is open nothing under it can be reached.
    visitor.finds_no("Newer");
    visitor.press("Close").await;
    assert_eq!(visitor.address(), "/visits?page=2");
    visitor.finds_no(Role::Dialog);

    // One that is gone does not take the list with it.
    api.says(
        "GET",
        &format!("{VISITS}/8"),
        404,
        &json!({ "title": "Not found" }),
    );
    visitor.press("=Boris").await;
    visitor
        .find(Role::Dialog.named("Visit"))
        .says("openrunic could not find this visit.");
    visitor.press("Close").await;
    visitor.sees("=Boris");
}

#[test]
fn an_address_that_asks_for_something_already_goes_on_asking() {
    let more = json!({ "page": 2, "q": null });
    assert_eq!(
        address("/visits?view=open", &more),
        "/visits?view=open&page=2"
    );
    assert_eq!(
        address("/visits?view=open", &json!({ "q": null })),
        "/visits?view=open"
    );
}

#[tokio::test]
async fn a_file_has_all_of_the_pages_or_there_is_none() {
    let (api, mut visitor) = desk().await;
    visitor.open("/visits.csv").await;
    assert_eq!(
        visitor.file(),
        Some(&b"Number,Name\r\n7,Tess\r\n8,'=Boris"[..])
    );
    assert_eq!(
        visitor.header("content-disposition"),
        Some("attachment; filename=\"visits.csv\"")
    );
    api.is_silent("GET", &format!("{VISITS}?page=2&pageSize=100"));
    visitor.open("/visits.csv").await;
    assert_eq!(visitor.status(), 503);
}
