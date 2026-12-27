//! Everything the assistant can do for somebody, done with the API as it is. A tool that asks for an address nobody
//! serves, or that prepares a change nobody takes, is found here and not by whoever asks the assistant.

use std::{collections::BTreeSet, sync::Arc};

use jiff::SignedDuration;
use openrunic_agent_tools::{
    ALLOWLIST, Context, Credential, Draft, HttpApi, Principal, Registry, Surface, Tier, catalogue,
};
use openrunic_api::testing;
use openrunic_api_core::{Actor, permission::of_roles};
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::{
    asks::Chart,
    support::{OKAFOR, everything},
};

/// What this tool is asked for: once with everything that it takes, and in every way that is different.
fn asks(tool: &str, chart: &Chart) -> Vec<Value> {
    let row = |list: &str| &chart.rows[list];
    let on = |day: i64| Instant::from(*Instant::now() + SignedDuration::from_hours(24 * day));
    let (from, to) = (on(-30), on(30));
    match tool {
        "chart.search" => vec![
            json!({
                "resource": "patient", "text": "a", "family": "a", "given": "a",
                "birthDate": "1985-04-12", "active": true,
            }),
            json!({
                "resource": "appointment", "from": from, "to": to, "status": "booked",
                "providerId": row("/users"),
            }),
            json!({ "resource": "encounter", "from": from, "to": to }),
        ],
        "denial.triage" => vec![json!({ "from": from, "to": to })],
        "appointments.findSlots" => vec![json!({
            "providerId": row("/users"), "from": on(1), "to": on(2), "durationMinutes": 30,
        })],
        "appointments.propose" => vec![
            json!({
                "mode": "book", "facilityId": row("/facilities"), "providerId": row("/users"),
                "typeCode": "FOLLOWUP", "typeDisplay": "Follow up", "start": on(3),
                "durationMinutes": 30,
            }),
            json!({
                "mode": "reschedule", "appointmentId": row("/appointments"), "start": on(4),
                "durationMinutes": 30,
            }),
        ],
        "referrals.reviewPreparation" => vec![json!({ "referralId": row("/referrals") })],
        "encounters.prepareBrief" => vec![json!({ "encounterId": row("/encounters") })],
        "record.list" => ["conditions", "medicines", "allergies", "vaccinations"]
            .map(|part| json!({ "part": part }))
            .to_vec(),
        "visits.list" => vec![json!({ "when": "upcoming" }), json!({ "when": "past" })],
        "bills.list" => vec![json!({ "which": "unpaid" }), json!({ "which": "all" })],
        _ => panic!("say here what {tool} is asked for"),
    }
}

#[tokio::test]
async fn everything_the_assistant_offers_works_with_the_api_there_is() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let server = Arc::new(HttpApi::new(&api.serve().await.unwrap()).unwrap());
    let registry = Registry::new(catalogue::tools(), ALLOWLIST).unwrap();

    let mut tried = BTreeSet::new();
    for grant in ALLOWLIST.iter().filter(|grant| grant.role != "compliance") {
        let role = grant.role;
        let known = api.principal(role);
        let who = Principal {
            practice: known.practice,
            user: known.subject.parse().unwrap(),
            surface: match known.actor {
                Actor::Patient => Surface::Patient,
                _ => Surface::Staff,
            },
            purpose_of_use: known.purpose_of_use,
            // The staff has the chart open that has one of everything in it.
            chart: known
                .own_chart
                .or_else(|| chart.rows["/patients"].parse().ok()),
            scopes: of_roles(&known.roles)
                .iter()
                .map(ToString::to_string)
                .collect(),
            roles: known.roles,
        };
        let context = Context::new(
            who.clone(),
            Credential::new(format!("Bearer token-of-{role}")),
            Arc::<HttpApi>::clone(&server),
        );
        for tool in registry.visible(&who) {
            let id = tool.definition.id;
            tried.insert(id);
            for ask in asks(id, &chart) {
                let found = tool.run(ask.clone(), &context).await;
                let found = found.unwrap_or_else(|error| panic!("{role}, {id}, {ask}: {error}"));
                if tool.definition.tier == Tier::Read {
                    continue;
                }
                // Whoever approves it makes the change, and then it has to be one the API takes.
                let Ok(Draft::Pending { proposal }) = serde_json::from_value(found.clone()) else {
                    panic!("{role}, {id}, {ask}: {found}")
                };
                let made = context.call(proposal.commit.into()).await;
                made.unwrap_or_else(|error| panic!("{role}, {id}, {ask}: {error}"));
            }
        }
    }
    let granted: BTreeSet<_> = ALLOWLIST.iter().flat_map(|grant| grant.tools).collect();
    let untried: Vec<_> = granted
        .into_iter()
        .filter(|tool| !tried.contains(*tool))
        .collect();
    // It waits for a permission that the platform does not have yet.
    assert_eq!(untried, [&"audit.query"]);
}
