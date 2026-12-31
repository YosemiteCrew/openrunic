//! A server with the public pages, and somebody who reads them.

use axum::http::Request;
use openrunic_app_core::App;
use openrunic_app_core::testing::{self, Server, Visitor};

/// The address of every page.
pub const EVERY_PAGE: [&str; 8] = [
    "/en",
    "/en/for/hospitals",
    "/en/for/patients",
    "/en/for/developers",
    "/es",
    "/es/for/hospitals",
    "/es/for/patients",
    "/es/for/developers",
];

/// The pages with these settings. There is no API behind them, so a page that asked one for anything would not come.
pub fn server(settings: &[(&str, &str)]) -> Server {
    let app = App {
        open: &EVERY_PAGE,
        main: "main-content",
        ..testing::app(openrunic_web_public::pages())
    };
    Server::with(app, settings)
}

/// A stranger who has opened this page.
pub async fn at(address: &str) -> Visitor {
    let mut visitor = server(&[]).visitor();
    visitor.open(address).await;
    visitor
}

/// A page as the browser gets it, with its head.
pub async fn html(server: &Server, address: &str) -> String {
    let request = Request::get(address)
        .header("sec-fetch-site", "none")
        .body(String::new())
        .unwrap();
    String::from_utf8(server.visitor().send(request).await.into_body()).unwrap()
}
