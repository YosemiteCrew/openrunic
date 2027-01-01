//! What every group of routes of the API is built on: who is asking, what they may see and change, and
//! what is written down about it.
//!
//! The README of this crate says how a route is written. In short: a [`Route`] says who may use it and
//! what serves it, the function that serves it gets a [`Caller`], and the caller is the only way to a
//! row.
//!
//! # What does not compile
//!
//! What must not be forgotten cannot be left out. Here is the right way for each of these, and then the
//! same without the one thing that matters.
//!
//! A route says who may use it.
//!
//! ```
//! # use openrunic_api_core::{Caller, Method, NoContent, Permission, Problem, Route, needs};
//! # async fn print(_: &mut Caller) -> Result<NoContent, Problem> { Ok(NoContent) }
//! Route::unlisted(Method::POST, "/print", needs(Permission::ResultWrite, print));
//! ```
//!
//! ```compile_fail
//! # use openrunic_api_core::{Caller, Method, NoContent, Permission, Problem, Route, needs};
//! # async fn print(_: &mut Caller) -> Result<NoContent, Problem> { Ok(NoContent) }
//! Route::unlisted(Method::POST, "/print", print);
//! ```
//!
//! Somebody who has not signed in has no way to a row.
//!
//! ```
//! # use openrunic_api_core::{Caller, NoContent, Problem, Visitor, anyone};
//! # async fn hours(_: &mut Visitor) -> Result<NoContent, Problem> { Ok(NoContent) }
//! anyone(hours);
//! ```
//!
//! ```compile_fail
//! # use openrunic_api_core::{Caller, NoContent, Problem, Visitor, anyone};
//! # async fn hours(_: &mut Caller) -> Result<NoContent, Problem> { Ok(NoContent) }
//! anyone(hours);
//! ```
//!
//! A table is within reach when [`limits`] says how far.
//!
//! ```
//! # use openrunic_api_core::{Caller, Problem};
//! # use openrunic_database::tables::{financial::Claim, records::AuditEvent};
//! # async fn read(caller: &mut Caller, id: uuid::Uuid) -> Result<(), Problem> {
//! caller.read::<Claim>(id).await?;
//! # Ok(())
//! # }
//! ```
//!
//! ```compile_fail
//! # use openrunic_api_core::{Caller, Problem};
//! # use openrunic_database::tables::{financial::Claim, records::AuditEvent};
//! # async fn read(caller: &mut Caller, id: uuid::Uuid) -> Result<(), Problem> {
//! caller.read::<AuditEvent>(id).await?;
//! # Ok(())
//! # }
//! ```
//!
//! What belongs to another row is reached through it.
//!
//! ```
//! # use openrunic_api_core::{Caller, Problem};
//! # use openrunic_database::tables::financial::{Claim, ClaimLine};
//! # async fn read(caller: &mut Caller, id: uuid::Uuid) -> Result<(), Problem> {
//! let claim = caller.read::<Claim>(id).await?;
//! let lines: Vec<ClaimLine> = caller.parts([&claim], &[]).await?;
//! # Ok(())
//! # }
//! ```
//!
//! ```compile_fail
//! # use openrunic_api_core::{Caller, Problem};
//! # use openrunic_database::tables::financial::{Claim, ClaimLine};
//! # async fn read(caller: &mut Caller, id: uuid::Uuid) -> Result<(), Problem> {
//! let line = caller.read::<ClaimLine>(id).await?;
//! # Ok(())
//! # }
//! ```
//!
//! A row is held before it is changed.
//!
//! ```
//! # use openrunic_api_core::{Caller, Problem};
//! # use openrunic_database::tables::financial::Claim;
//! # async fn void(caller: &mut Caller, id: uuid::Uuid) -> Result<(), Problem> {
//! let claim = caller.hold::<Claim>(id).await?;
//! caller.update(claim, &serde_json::json!({ "status": "VOID" })).await?;
//! # Ok(())
//! # }
//! ```
//!
//! ```compile_fail
//! # use openrunic_api_core::{Caller, Problem};
//! # use openrunic_database::tables::financial::Claim;
//! # async fn void(caller: &mut Caller, id: uuid::Uuid) -> Result<(), Problem> {
//! let claim = caller.read::<Claim>(id).await?;
//! caller.update(claim, &serde_json::json!({ "status": "VOID" })).await?;
//! # Ok(())
//! # }
//! ```
//!
//! What is written down says whose chart it is about.
//!
//! ```
//! # use openrunic_api_core::{Caller, Event};
//! # fn print(caller: &mut Caller, patient: uuid::Uuid) {
//! caller.note(Event {
//!     action: "claim.printed",
//!     target: "Claim",
//!     id: String::new(),
//!     chart: Some(patient),
//!     facility: None,
//!     metadata: serde_json::json!({}),
//! });
//! # }
//! ```
//!
//! ```compile_fail
//! # use openrunic_api_core::{Caller, Event};
//! # fn print(caller: &mut Caller, patient: uuid::Uuid) {
//! caller.note(Event {
//!     action: "claim.printed",
//!     target: "Claim",
//!     id: String::new(),
//!     facility: None,
//!     metadata: serde_json::json!({}),
//! });
//! # }
//! ```

mod answer;
mod caller;
mod day;
mod demo;
pub mod inbox;
mod input;
mod keys;
pub mod limits;
pub mod openapi;
mod page;
mod patient;
mod payment;
pub mod permission;
mod principal;
mod problem;
pub mod referral;
mod relationship;
mod route;
pub mod scope;
pub mod screening;
mod server;
pub mod settings;
mod sign_in;
#[cfg(feature = "testing")]
pub mod testing;
mod trail;
mod turns;

pub use answer::{Answer, Created, Either, Json, NoContent, content};
// Whoever answers with a stream or reads a header takes these from here, so that there is one version.
pub use axum::{self, http::Method, response::Response};
pub use caller::{AccountMoves, AuditLog, Caller, EveryChart, Held, Moved, Purpose};
pub use day::{day_in, time_zone};
pub use demo::{DEMO_FACILITY, DEMO_PATIENT, DEMO_STAFF, DemoPerson, DemoTokens};
pub use input::{
    AnyJson, Body, Change, Described, Id, Ids, MaybeBody, Named, Nothing, Outside, Query, Shared,
    with_query,
};
pub use page::{Direction, Flag, Page, Pages, Paging};
pub use patient::{AddressDetails, NewPatient, PatientDetails};
pub use payment::{AdjustmentGroup, PaymentAnswer};
pub use permission::Permission;
pub use principal::{Actor, Principal};
pub use problem::{Document as ProblemDocument, Kind, Problem, transition};
pub use route::{About, Handler, Resource, Route, Serves, Visitor, anyone, needs, signed_in};
pub use server::{Log, Server, current_request, listen};
pub use sign_in::{Issuer, SignIn};
pub use trail::{Event, Trail};
