//! What is out of reach stays there, whatever a route is asked for.
//!
//! Every test here asks every route that is published, so a new one is covered as soon as it is there.

use std::collections::{BTreeMap, BTreeSet};

use openrunic_api::testing;
use openrunic_api_core::{Permission, Principal, permission::of_roles, testing::Demo};
use openrunic_api_fhir::{RESOURCES, path, resource::Served};
use openrunic_database::{
    Filter,
    tables::{
        care::{CarePlan, Device, Goal},
        clinical::{Encounter, Immunization, MedicationRequest, MedicationStatement, Procedure},
        financial::ChargeItem,
        forms::FormSubmission,
        orders::{DiagnosticReport, ServiceRequest, Specimen},
        registration::{Coverage, Document, Patient},
        scheduling::Appointment,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};

use crate::{
    asks::{Ask, Chart, ids_in, named_in},
    support::{Books, OKAFOR, TESTBERG, another_practice, everything},
};

#[tokio::test]
async fn every_route_does_what_it_is_asked_by_whoever_may_ask() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let asks = chart.asks();
    assert_eq!(asks.len(), chart.count());
    let mut refused = Vec::new();
    for ask in asks {
        let answer = ask
            .of(&api.signed_in(chart.whoever_may(&ask).clone()))
            .await;
        // What cannot be done in this state is a matter of the record. Whoever hears that got to it.
        if !(200..300).contains(&answer.status) && answer.status != 409 {
            refused.push(format!("{ask:?} is answered with {answer}"));
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// What is open to a colleague who has nothing to do with the patient: who is a patient here, who comes when and who
/// has seen what. And whoever has a reason that nobody can know of can say so.
const NEEDS_NO_REASON: [&str; 6] = [
    "GET /patients",
    "GET /appointments",
    "GET /telehealth",
    "GET /audit",
    "GET /audit/{id}",
    "POST /patients/{id}/break-glass",
];

/// Whether this looks as if it only wrote down something new about somebody. The desk registers, books and bills people
/// whom nobody has seen yet, so that needs no reason. It shows nothing of what is there already.
fn is_something_new(ask: &Ask) -> bool {
    ask.method == "POST" && !ask.route.contains("{id}") && ask.body.is_some()
}

/// What looks like something new and is not: it answers with what is in the chart, or goes by it.
const NEEDS_A_REASON: [&str; 5] = [
    "POST /immunisations/registry/acknowledge",
    "POST /immunisations/registry/message",
    "POST /inventory/administrations",
    "POST /inventory/dispenses",
    "POST /medications/screen",
];

/// What is owed and paid. It stays open to whoever works where the patient has been, however long ago that was, because
/// a bill can be paid after a year as well.
const THE_ACCOUNT: [&str; 5] = [
    "/charges",
    "/claims",
    "/coverage",
    "/payments",
    "/statements",
];

/// Asks for everything in the chart, and for every list as a whole, and says what this person got.
async fn got(
    api: &Demo,
    chart: &Chart,
    who: &Principal,
    is_open: impl Fn(&Ask) -> bool,
) -> Vec<String> {
    let person = api.signed_in(who.clone());
    let inside = chart.inside();
    let mut got = Vec::new();
    let asks = chart.asks().into_iter();
    let asks = asks
        .flat_map(|ask| [ask.of_everybody(), Some(ask)])
        .flatten();
    for ask in asks.filter(|ask| !is_open(ask)) {
        let is_about_the_chart = !ask.ids().is_disjoint(&inside);
        if !is_about_the_chart && ask.method != "GET" {
            continue;
        }
        let answer = ask.of(&person).await;
        let told: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
        let is_refused = [403, 404, 422].contains(&answer.status) || is_empty(&told);
        if is_about_the_chart && !is_refused || !ids_in(&told).is_disjoint(&inside) {
            got.push(format!(
                "{} {} is answered with {answer}",
                ask.name(),
                ask.path
            ));
        }
    }
    got
}

/// A list with nothing on it.
fn is_empty(told: &Value) -> bool {
    let lists = ["data", "items", "reported"];
    lists
        .iter()
        .find_map(|list| told[list].as_array())
        .is_some_and(Vec::is_empty)
}

#[tokio::test]
async fn a_chart_stays_closed_to_whoever_has_no_reason_to_open_it() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let books = Books::of(&[api.practice]).await;
    let before = books.read().await;

    let patients = api.rows::<Patient>(&Filter::default()).await.unwrap();
    let another = patients
        .iter()
        .map(|patient| patient.id)
        .find(|id| Some(*id) != chart.patient.own_chart);
    let another_patient = Principal {
        subject: another.unwrap().to_string(),
        own_chart: another,
        ..chart.patient.clone()
    };
    // The doctor looks after the patient, and has opened a program for somebody else.
    let about_somebody_else = Principal {
        own_chart: another,
        ..chart.doctor.clone()
    };
    let colleague = everything(&api, api.practice, TESTBERG).await;
    let mut wrong = got(&api, &chart, &another_patient, |_| false).await;
    wrong.extend(got(&api, &chart, &about_somebody_else, |_| false).await);
    let is_open =
        |ask: &Ask| NEEDS_NO_REASON.contains(&ask.name().as_str()) || is_something_new(ask);
    let is_the_account = |ask: &Ask| THE_ACCOUNT.iter().any(|list| ask.route.starts_with(list));
    let is_open_there = |ask: &Ask| is_open(ask) || is_the_account(ask);
    wrong.extend(got(&api, &chart, &colleague, is_open_there).await);
    let is_not_read = |ask: &Ask| ask.method != "GET" || !is_the_account(ask);
    let read = got(&api, &chart, &colleague, is_not_read).await;
    for list in THE_ACCOUNT {
        let list = format!("GET {list} ");
        assert!(read.iter().any(|got| got.starts_with(&list)), "{list}");
    }
    // An administrator has every site. Everybody else has those they were given, and here the patient has never been to
    // one of them.
    let site = &chart.rows["/facilities"];
    let other_sites = colleague.facilities.iter().copied();
    let roles = colleague.roles.iter().filter(|role| *role != "admin");
    let elsewhere = Principal {
        facilities: other_sites.filter(|id| id.to_string() != *site).collect(),
        roles: roles.cloned().collect(),
        ..colleague.clone()
    };
    assert_eq!(elsewhere.facilities.len() + 1, colleague.facilities.len());
    wrong.extend(got(&api, &chart, &elsewhere, is_open).await);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(books.read().await == before, "something was written down");

    let colleague = api.signed_in(colleague);
    let mut closed = BTreeSet::new();
    for ask in chart.asks() {
        if NEEDS_NO_REASON.contains(&ask.name().as_str()) {
            let answer = ask.of(&colleague).await;
            assert!(
                (200..300).contains(&answer.status),
                "{ask:?} is answered with {answer}"
            );
        } else if is_something_new(&ask) && ask.of(&colleague).await.status == 404 {
            closed.insert(ask.name());
        }
    }
    assert_eq!(closed, NEEDS_A_REASON.map(str::to_owned).into());
}

#[tokio::test]
async fn a_site_stays_closed_to_whoever_may_not_go_there() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;

    let (site, others) = chart.doctor.facilities.split_first().unwrap();
    assert!(!others.contains(site) && !others.is_empty());
    let mut elsewhere = Principal {
        facilities: others.to_vec(),
        ..chart.doctor.clone()
    };
    // Whoever runs the practice may go everywhere, whatever the token says.
    elsewhere
        .roles
        .retain(|role| !of_roles(&[role]).contains(&Permission::FacilityAll));
    let elsewhere = api.signed_in(elsewhere);
    let there = chart.at_the_site();
    let mut wrong = Vec::new();
    let asks = chart.asks().into_iter();
    for ask in asks
        .flat_map(|ask| [ask.of_everybody(), Some(ask)])
        .flatten()
    {
        let answer = ask.of(&elsewhere).await;
        let told: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
        let named = named_in(ask.body.as_ref().unwrap_or_default());
        let names_the_site = |(field, _): &(String, String)| SAYS_WHERE.contains(&field.as_str());
        let is_there = named.iter().any(names_the_site)
            || there.iter().any(|id| ask.path.contains(id.as_str()))
                && ask.route != "/facilities/{id}";
        let mut rows = told["data"].as_array().into_iter().flatten();
        let shows_it = ask.route != "/facilities"
            && rows.any(|row| {
                [&row["id"], &row["facilityId"]]
                    .iter()
                    .any(|id| is_among(id, &there))
            });
        if is_there && ![403, 404].contains(&answer.status) || shows_it {
            wrong.push(format!(
                "{} {} is answered with {answer}",
                ask.name(),
                ask.path
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The fields of a body that say at which site something is.
const SAYS_WHERE: [&str; 3] = ["facilityId", "lotId", "lotIds"];

fn is_among(id: &Value, there: &BTreeSet<String>) -> bool {
    id.as_str().is_some_and(|id| there.contains(id))
}

#[tokio::test]
async fn nothing_of_a_practice_is_there_for_another_one() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let practice = another_practice(&api).await;
    let stranger = api.signed_in(everything(&api, practice, OKAFOR).await);
    let books = Books::of(&[api.practice, practice]).await;
    let before = books.read().await;

    let mut wrong = Vec::new();
    let about_a_row = |ask: &Ask| !ask.ids().is_empty();
    for ask in chart.asks().into_iter().filter(about_a_row) {
        let answer = ask.of(&stranger).await;
        let told: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
        // The trail has what they have asked for just now, and that names the patient.
        let is_their_own = ask.name() == "GET /audit";
        if ![403, 404, 422].contains(&answer.status) && !is_empty(&told) && !is_their_own {
            wrong.push(format!("{ask:?} is answered with {answer}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(books.read().await == before, "something was written down");
}

#[tokio::test]
async fn no_row_of_another_practice_can_be_named_in_a_body() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let practice = another_practice(&api).await;
    let theirs = Chart::new(&api, everything(&api, practice, OKAFOR).await).await;
    let books = Books::of(&[api.practice, practice]).await;
    let before = books.read().await;

    // A token can say that somebody may go to a site of another practice. That does not put it into this one.
    let mut doctor = chart.doctor.clone();
    doctor.facilities.extend(&theirs.doctor.facilities);
    let doctor = api.signed_in(doctor);
    let mut wrong = Vec::new();
    for ask in chart.asks() {
        for (field, id) in named_in(ask.body.as_ref().unwrap_or_default()) {
            // Whom a video room lets in is looked up nowhere, and nothing of the person is shown through it.
            if field == "participantId" {
                continue;
            }
            let named = chart.rows.iter().find(|(_, row)| **row == id);
            // What is new has an identifier of its own, and it cannot be the one of something of theirs.
            let list = named.map_or(&ask.route, |(list, _)| list);
            let answer = ask
                .naming(&field, &id, &theirs.rows[list])
                .of(&doctor)
                .await;
            let told: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
            if !(400..500).contains(&answer.status) && !is_empty(&told) {
                wrong.push(format!(
                    "{} with their {field} is answered with {answer}",
                    ask.name()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(books.read().await == before, "something was written down");
}

/// What may name a row in the chart of another patient. A laboratory can give the wrong number of an order, and what it
/// has found is kept all the same. And a message to the registry is about whoever was given the doses it names.
const NAMES_ANY_CHART: [(&str, &str); 3] = [
    (
        "POST /immunisations/registry/acknowledge",
        "immunisationIds",
    ),
    ("POST /immunisations/registry/message", "immunisationIds"),
    ("POST /results", "serviceRequestId"),
];

/// Which row each of these lists has in the chart of any patient but this one.
macro_rules! in_another_chart {
    ($api:expr, $patient:expr, $($list:literal: $table:ty),+) => {{
        let others = Filter::default().is_none_of("patientId", [$patient]);
        BTreeMap::from([$(
            ($list, $api.rows::<$table>(&others).await.unwrap()[0].id.to_string())
        ),+])
    }};
}

#[tokio::test]
async fn no_row_in_the_chart_of_another_patient_can_be_named_in_a_body() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let theirs = in_another_chart!(
        api, &chart.rows["/patients"],
        "/appointments": Appointment,
        "/charges": ChargeItem,
        "/coverage": Coverage,
        "/documents": Document,
        "/encounters": Encounter,
        "/forms/submissions": FormSubmission,
        "/immunisations": Immunization,
        "/medications/prescriptions": MedicationRequest,
        "/medications/statements": MedicationStatement,
        "/orders": ServiceRequest,
        "/results": DiagnosticReport,
        "/specimens": Specimen
    );
    let doctor = api.signed_in(chart.doctor.clone());
    let (mut taken, mut named) = (BTreeSet::new(), BTreeSet::new());
    for ask in chart.asks() {
        for (field, id) in named_in(ask.body.as_ref().unwrap_or_default()) {
            let list = chart.rows.iter().find(|(_, row)| **row == id);
            let Some((list, other)) = list.and_then(|(list, _)| theirs.get_key_value(&**list))
            else {
                continue;
            };
            named.insert(*list);
            let answer = ask.naming(&field, &id, other).of(&doctor).await;
            if !(400..500).contains(&answer.status) {
                taken.insert((ask.name(), field));
            }
        }
    }
    let expected = NAMES_ANY_CHART.map(|(ask, field)| (ask.to_owned(), field.to_owned()));
    assert_eq!(taken, expected.into());
    // Each of them was tried somewhere.
    assert_eq!(named, theirs.into_keys().collect());
}

#[tokio::test]
async fn no_resource_of_a_practice_is_there_for_another_one() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    // What no route writes, and other programs can read all the same.
    let patient = &chart.rows["/patients"];
    let done = json!({
        "patientId": patient, "code": "w", "codeSystem": "w", "display": "w", "status": "COMPLETED",
        "performedStart": Instant::now(), "recordedAt": Instant::now(),
    });
    api.insert::<Procedure>(&done).await.unwrap();
    let plan =
        json!({ "patientId": patient, "status": "ACTIVE", "intent": "PLAN", "narrative": "w" });
    api.insert::<CarePlan>(&plan).await.unwrap();
    let goal = json!({ "patientId": patient, "lifecycleStatus": "ACTIVE", "description": "w" });
    api.insert::<Goal>(&goal).await.unwrap();
    let device = json!({ "patientId": patient, "status": "ACTIVE", "typeText": "w" });
    api.insert::<Device>(&device).await.unwrap();

    let practice = another_practice(&api).await;
    let doctor = api.signed_in(everything(&api, api.practice, OKAFOR).await);
    let stranger = api.signed_in(everything(&api, practice, OKAFOR).await);
    let mut none = Vec::new();
    for Served { kind, .. } in RESOURCES {
        let list = format!("{}?_count=5", path::resources(kind));
        let ours = doctor.get(&list).await;
        let ours: Value = serde_json::from_slice(&ours.body).unwrap();
        let ours = ours["entry"].as_array().into_iter().flatten();
        let ours: Vec<_> = ours
            .filter_map(|entry| entry["resource"]["id"].as_str())
            .collect();
        if ours.is_empty() {
            none.push(kind);
        }
        for id in ours {
            let address = path::resource(kind, id);
            assert_eq!(doctor.get(&address).await.status, 200, "{address}");
            assert_eq!(stranger.get(&address).await.status, 404, "{address}");
        }
    }
    assert!(none.is_empty(), "nothing was asked about {none:?}");
}
