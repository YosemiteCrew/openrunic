//! What the tests of a page need: a server, somebody who uses it, and an API that says what a test wants.
//!
//! A test does what a person does. It opens an address, reads the page the way a screen reader does, fills in
//! what has a label, and presses what has a name. So it breaks when somebody could not go on, and not when a
//! class changes its name.
//!
//! ```no_run
//! # async fn test() {
//! use openrunic_app_core::testing::{self, Role, Server, StandIn};
//! # use axum::Router;
//! # fn pages() -> Router { Router::new() }
//!
//! let api = StandIn::start().await;
//! let server = Server::new(testing::app(pages()), &api);
//! let mut visitor = server.signed_in("front-desk");
//! visitor.open("/patients").await;
//! visitor.press("Register new patient").await;
//! visitor.fill("Family name", "Patientsson");
//! visitor.press("Register patient").await;
//! visitor.sees("Enter the patient's given name.");
//! visitor.find(Role::Alert).says("Fix these first");
//! # }
//! ```
//!
//! Besides what a test looks at, every page that a visitor gets is checked for what no page may have: an id
//! that is there twice, a field or a picture without a name, a link to a place that is not there, HTML
//! that a browser has to repair, and the token of whoever is signed in.

mod document;
mod jar;
mod role;
mod server;
mod stand_in;
mod visitor;

use std::fmt::Display;
use std::panic::{Location, resume_unwind};

use openrunic_api_core::Route;
use openrunic_api_core::testing::Demo;
use openrunic_schema::Instant;

pub use role::{Named, Role};
pub use server::{Server, app};
pub use stand_in::{Asked, StandIn};
pub use visitor::{Element, Visitor};

/// The API itself with these routes, on a copy of the demo practice that belongs to this test alone, in the middle of
/// its clinic day.
///
/// What it gives is the way there and the practice behind it. The way there is a [`StandIn`] that passes on
/// everything a test says nothing about, so that one of the routes can refuse or say nothing. In the practice
/// a test can add rows and look at them.
///
/// ```no_run
/// # async fn test() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// use openrunic_app_core::testing::{self, Server};
/// # use axum::Router;
/// # fn pages() -> Router { Router::new() }
/// # fn routes() -> Vec<openrunic_api_core::Route> { Vec::new() }
///
/// let (api, demo) = testing::demo(routes()).await;
/// let server = Server::new(testing::app(pages()), &api);
/// server.signed_in("front-desk").open("/patients").await;
/// assert_eq!(demo.trail().await?.last().map(|event| event.action.as_str()), Some("patient.search"));
///
/// api.is_silent("GET", "/bff/v0/patients");
/// server.signed_in("front-desk").open("/patients").await;
/// # Ok(())
/// # }
/// ```
#[track_caller]
pub fn demo(routes: Vec<Route>) -> impl Future<Output = (StandIn, Demo)> {
    let at = Location::caller();
    async move {
        let begun = async {
            let demo = Demo::on(Instant::from(server::morning()).day(), routes).await?;
            let address = demo.serve().await?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((address, demo))
        };
        match begun.await {
            Ok((address, demo)) => (StandIn::before(&address).await, demo),
            Err(error) => fail(at, error),
        }
    }
}

/// Ends the test, and says at which line of it. A function that waits for something only knows that line if
/// it was told, so all of them say it the same way.
fn fail(at: &Location<'_>, why: impl Display) -> ! {
    let message = format!("{at}: {why}");
    eprintln!("{message}");
    resume_unwind(Box::new(message))
}
