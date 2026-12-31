//! Whatever somebody does or is shown is in the audit trail, whichever route it was.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_api::testing;

use crate::{
    asks::Chart,
    support::{OKAFOR, everything},
};

#[tokio::test]
async fn every_route_leaves_an_entry_about_whoever_has_used_it() {
    let mut refused = BTreeSet::new();
    let (mut silent, mut only_read) = (Vec::new(), Vec::new());
    // What is refused because of something that was done before it is asked once more, in a practice where only that
    // is done.
    for is_the_first in [true, false] {
        let api = testing::start().await.unwrap();
        let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
        // By the number of the request.
        let mut asked = BTreeMap::new();
        for ask in chart.asks() {
            if !is_the_first && !refused.remove(&ask.name()) {
                continue;
            }
            let who = chart.whoever_may(&ask).clone();
            let answer = ask.of(&api.signed_in(who.clone())).await;
            if (200..300).contains(&answer.status) {
                let request = answer.header("x-request-id").to_owned();
                asked.insert(request, (ask, who.subject, BTreeSet::new()));
            } else {
                refused.insert(ask.name());
            }
        }
        for entry in api.trail().await.unwrap() {
            let metadata = entry.metadata.unwrap_or_default();
            let request = metadata["requestId"].as_str().unwrap_or_default();
            if let Some((ask, subject, left)) = asked.get_mut(request) {
                assert_eq!(
                    entry.actor_id,
                    *subject,
                    "{} is somebody else's",
                    ask.name()
                );
                left.insert(entry.action);
            }
        }
        for (ask, _, left) in asked.values() {
            if left.is_empty() {
                silent.push(ask.name());
            } else if ask.method != "GET" && left.iter().all(|it| READING.contains(&it.as_str())) {
                only_read.push(ask.name());
            }
        }
    }
    silent.sort();
    only_read.sort();
    assert_eq!(silent, SHOWS_NOTHING);
    assert_eq!(only_read, CHANGES_NOTHING);
    assert_eq!(Vec::from_iter(refused), REFUSED);
}

/// What the entries are called that say what somebody was shown.
const READING: [&str; 2] = ["chart.access", "phi.read"];

/// What shows nobody's record: who somebody is, and which measures there are.
const SHOWS_NOTHING: [&str; 2] = ["GET /me", "GET /quality/measures"];

/// What is asked with a body and changes nothing.
const CHANGES_NOTHING: [&str; 3] = [
    "POST /coverage/{id}/eligibility",
    "POST /medications/screen",
    "POST /telehealth/{id}/join",
];

/// What is refused both times, because other steps come before it or because the demo practice lacks something for it.
/// This test says nothing about what these leave.
const REFUSED: [&str; 13] = [
    "GET /quality/measures/{id}/report",
    "PATCH /forms/definitions/{id}",
    "POST /appointments/{id}/telehealth",
    "POST /claims/{id}/status",
    "POST /encounters",
    "POST /encounters/{id}/sign",
    "POST /forms/definitions/{id}/publish",
    "POST /payments/{id}/refund",
    "POST /portal/messages/{id}/replies",
    "POST /referrals/{id}/report",
    "POST /referrals/{id}/schedule",
    "POST /referrals/{id}/seen",
    "POST /specimens/{id}/receive",
];
