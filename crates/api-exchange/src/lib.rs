//! What a practice exchanges with others about a patient: the chart as a document, a referral and what
//! came of it, a visit by video, and advice for the program that somebody orders with.
//!
//! What is sent and answered is in [`chart_summary`], [`arrival`], [`referrals`] and [`visits`], next to the
//! functions that serve it, and every address is in [`path`]. An app needs nothing else. The advice is asked
//! for and given as [CDS Hooks] says, so its types are those of `openrunic-cds-hooks`.
//!
//! [CDS Hooks]: https://cds-hooks.org/specification/current/

pub mod arrival;
pub mod chart_summary;
mod decision_support;
pub mod path;
pub mod referrals;
pub mod visits;

use openrunic_api_core::Route;
use serde::Serialize;
use serde_json::{Value, json};

/// Every route of this group.
#[must_use]
pub fn routes() -> Vec<Route> {
    let mut routes = chart_summary::routes();
    routes.extend(arrival::routes());
    routes.extend(referrals::routes());
    routes.extend(visits::routes());
    routes.extend(decision_support::routes());
    routes
}

/// The word that the interface has for a state.
fn name(state: &impl Serialize) -> String {
    match json!(state) {
        Value::String(name) => name,
        other => other.to_string(),
    }
}

/// Words from outside as far as an entry in the trail keeps them. A name, an address or an identifier has room in
/// it, and nothing in any of them is invisible.
fn readable(text: &str) -> String {
    let visible = text.chars().filter(|character| !character.is_control());
    visible.take(2_000).collect()
}
