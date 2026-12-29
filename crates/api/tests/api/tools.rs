//! Everything the assistant can do for somebody, done with the API as it is. A tool that asks for an address nobody
//! serves, or that prepares a change nobody takes, is found here and not by whoever asks the assistant.

use std::{collections::BTreeSet, sync::Arc};

use jiff::SignedDuration;
use openrunic_agent_tools::{
    ALLOWLIST, Context, Credential, Draft, HttpApi, Principal, Registry, Surface, Tier, catalogue,
};
use openrunic_api::testing;
use openrunic_api_core::{Actor, permission::of_roles, testing::Demo};
use openrunic_database::{
    Filter,
    tables::{clinical::Encounter, financial::Claim, registration::Patient},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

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
                "provider": "Okafor",
            }),
            json!({ "resource": "encounter", "from": from, "to": to }),
        ],
        "denial.triage" => vec![json!({ "from": from, "to": to })],
        "appointments.findSlots" => vec![json!({
            "provider": "Dr. Okafor", "from": on(1), "to": on(2), "durationMinutes": 30,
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

/// Somebody as the assistant knows them, with this chart open.
fn person(known: &openrunic_api_core::Principal, open: Option<Uuid>) -> Principal {
    Principal {
        practice: known.practice,
        user: known.subject.parse().unwrap(),
        surface: match known.actor {
            Actor::Patient => Surface::Patient,
            _ => Surface::Staff,
        },
        purpose_of_use: known.purpose_of_use.clone(),
        chart: open,
        scopes: of_roles(&known.roles)
            .iter()
            .map(ToString::to_string)
            .collect(),
        roles: known.roles.clone(),
    }
}

/// A visit that was written down for the wrong patient, and a claim about it that was denied. Nobody has a reason to open
/// that chart.
async fn add_somebody(api: &Demo) {
    let patient = json!({
        "mrn": "OR-909091", "givenName": "Testina", "familyName": "Unattended",
        "birthDate": "1990-02-03",
    });
    let patient: Patient = api.insert(&patient).await.unwrap();
    let visits: Vec<Encounter> = api.rows(&Filter::default()).await.unwrap();
    let visit = json!({
        "patientId": patient.id, "providerId": visits[0].provider_id,
        "facilityId": visits[0].facility_id, "class": "AMBULATORY",
        "status": "ENTERED_IN_ERROR", "startedAt": Instant::now(),
    });
    let visit: Encounter = api.insert(&visit).await.unwrap();
    let claims: Vec<Claim> = api.rows(&Filter::default()).await.unwrap();
    let claim = json!({
        "patientId": patient.id, "encounterId": visit.id, "coverageId": claims[0].coverage_id,
        "payerId": claims[0].payer_id, "diagnosisCodes": ["J06.9"], "status": "DENIED",
    });
    api.insert::<Claim>(&claim).await.unwrap();
}

#[tokio::test]
async fn everything_the_assistant_offers_works_with_the_api_there_is() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    add_somebody(&api).await;
    let server = Arc::new(HttpApi::new(&api.serve().await.unwrap()).unwrap());
    let registry = Registry::new(catalogue::tools(), ALLOWLIST).unwrap();

    let (mut tried, mut counted) = (BTreeSet::new(), BTreeSet::new());
    let granted = ALLOWLIST.iter().filter(|grant| grant.role != "compliance");
    let people = granted.flat_map(|grant| {
        let known = api.principal(grant.role);
        // The staff has the chart open that has one of everything in it, or none, and then a question is about everybody.
        let own = known.own_chart;
        let open = own.or_else(|| chart.rows["/patients"].parse().ok());
        let with = move |open| (grant.role, person(&known, open));
        BTreeSet::from([own, open]).into_iter().map(with)
    });
    for (role, who) in people {
        let context = Context::new(
            who.clone(),
            Credential::new(format!("Bearer token-of-{role}")),
            Arc::<HttpApi>::clone(&server),
        );
        for tool in registry.visible(&who) {
            if who.chart.is_none() && tool.definition.open_chart_only {
                continue;
            }
            let id = tool.definition.id;
            tried.insert(id);
            for ask in asks(id, &chart) {
                let found = tool.run(ask.clone(), &context).await;
                let found = found.unwrap_or_else(|error| panic!("{role}, {id}, {ask}: {error}"));
                if tool.definition.tier == Tier::Read {
                    // One closed chart keeps nothing else back, and whoever asks hears of it.
                    if let Some(closed) = found.get("closedToThisPerson") {
                        assert_eq!(closed, 1, "{role}, {id}, {ask}: {found}");
                        counted.insert(id);
                    }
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
    assert_eq!(counted, BTreeSet::from(["chart.search", "denial.triage"]));
    let granted: BTreeSet<_> = ALLOWLIST.iter().flat_map(|grant| grant.tools).collect();
    let untried: Vec<_> = granted
        .into_iter()
        .filter(|tool| !tried.contains(*tool))
        .collect();
    // It waits for a permission that the platform does not have yet.
    assert_eq!(untried, [&"audit.query"]);
}
