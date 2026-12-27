//! What several of these tests start from.

use jiff::SignedDuration;
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_database::tables::{practice::Facility, records::AuditEvent, registration::Patient};
use openrunic_schema::Instant;
use serde_json::json;
use uuid::Uuid;

/// The two sites of the demo practice. The first is the one that people in these tests work at.
pub async fn sites(demo: &Demo) -> [Uuid; 2] {
    let site = async |code| demo.id_of::<Facility>("code", code).await.unwrap();
    [site("SPR").await, site("RIV").await]
}

/// The clinician, with a grant for this site only.
pub fn clinician_at(demo: &Demo, site: Uuid) -> Person<'_> {
    demo.signed_in(Principal {
        facilities: vec![site],
        ..demo.principal("clinician")
    })
}

/// Somebody who was registered at this site and has nothing to do with anybody yet.
pub async fn newcomer(demo: &Demo, site: Uuid) -> Patient {
    let row = json!({
        "mrn": Uuid::new_v4().simple(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "primaryFacilityId": site,
    });
    demo.insert(&row).await.unwrap()
}

/// So long from now, or before it. A test never relies on the days in the demo practice.
pub fn moment(from_now: SignedDuration) -> Instant {
    Instant::from(*Instant::now() + from_now)
}

/// What is wrong with a request, as `path: message`.
pub fn complaints(answer: &Answered) -> Vec<String> {
    let issues = answer.problem().unwrap().errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

/// What was written down since there were this many entries.
pub async fn trail_since(demo: &Demo, before: usize) -> Vec<AuditEvent> {
    demo.trail().await.unwrap().split_off(before)
}

/// What entries are called, in the order they were written.
pub fn actions(entries: &[AuditEvent]) -> Vec<&str> {
    entries.iter().map(|entry| entry.action.as_str()).collect()
}
