//! What an app and the document about the routes rely on: that what an app writes is what the server reads,
//! that an app can read whatever is there, and that every route is where it is said to be.

use std::collections::BTreeSet;

use openrunic_api_clinical::{
    allergies::{AllergyAnswer, AllergyChange, AllergyQuery, NewAllergy},
    encounters::{EncounterAnswer, EncounterChange, EncounterQuery, NewEncounter},
    growth::{GrowthAnswer, GrowthQuery},
    immunisations::{ImmunisationAnswer, ImmunisationChange, ImmunisationQuery, NewImmunisation},
    notes::{
        AddendumAnswer, AddendumQuery, NewAddendum, NewNote, NoteAnswer, NoteChange, NoteQuery,
        Seen,
    },
    observations::{NewObservation, ObservationAnswer, ObservationChange, ObservationQuery},
    path,
    problems::{NewProblem, ProblemAnswer, ProblemChange, ProblemQuery},
    routes,
};
use openrunic_api_core::{
    Page, openapi,
    testing::{Person, query_there_and_back, there_and_back},
};
use openrunic_database::{Filter, tables::registration::Patient};
use schemars::{JsonSchema, schema_for};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    records::{Fields, Kind, kinds},
    support::demo,
};

/// Every field a type has, by name.
fn all<T: JsonSchema>() -> BTreeSet<String> {
    let schema = schema_for!(T);
    let fields = schema.get("properties").and_then(Value::as_object).unwrap();
    fields.keys().cloned().collect()
}

/// A body that has every field there is.
fn body<T: DeserializeOwned + JsonSchema + Serialize>(body: &Fields) {
    let fields: BTreeSet<_> = body.keys().cloned().collect();
    assert_eq!(fields, all::<T>());
    there_and_back::<T>(&json!(body)).unwrap();
}

/// A query that has every parameter there is.
fn query<T: DeserializeOwned + JsonSchema + Serialize>(kind: &Kind, sort: &str) {
    let mut query = format!("page=2&pageSize=10&leaveOutClosed=true&sort={sort}&order=desc");
    for (name, asked, ..) in &kind.narrowings {
        query += &format!("&{name}={}", asked.as_str().unwrap());
    }
    let parameters: BTreeSet<_> = query
        .split('&')
        .map(|one| one.split_once('=').unwrap().0.to_owned())
        .collect();
    assert_eq!(parameters, all::<T>());
    query_there_and_back::<T>(&query).unwrap();
}

#[tokio::test]
async fn what_an_app_writes_is_what_the_server_reads() {
    let [visits, notes, problems, allergies, doses, observations] = kinds(&demo().await).await;
    body::<NewEncounter>(&visits.everything);
    body::<EncounterChange>(&visits.change);
    query::<EncounterQuery>(&visits, "createdAt");
    body::<NewNote>(&notes.everything);
    body::<NoteChange>(&notes.change);
    query::<NoteQuery>(&notes, "signedAt");
    body::<NewProblem>(&problems.everything);
    body::<ProblemChange>(&problems.change);
    query::<ProblemQuery>(&problems, "createdAt");
    body::<NewAllergy>(&allergies.everything);
    body::<AllergyChange>(&allergies.change);
    query::<AllergyQuery>(&allergies, "createdAt");
    body::<NewImmunisation>(&doses.everything);
    body::<ImmunisationChange>(&doses.change);
    query::<ImmunisationQuery>(&doses, "createdAt");
    body::<NewObservation>(&observations.everything);
    body::<ObservationChange>(&observations.change);
    query::<ObservationQuery>(&observations, "createdAt");

    there_and_back::<NewAddendum>(&json!({ "blocks": [{}], "reason": "Correction" })).unwrap();
    let addenda = "page=2&pageSize=10&sort=createdAt&order=desc";
    query_there_and_back::<AddendumQuery>(addenda).unwrap();
    query_there_and_back::<GrowthQuery>("measure=weight-for-age").unwrap();
    query_there_and_back::<Seen>("unchangedSince=2026-08-17T09:10:00.000Z").unwrap();
}

/// Everything that is in a list, each of which is the same at its own address.
async fn read<T>(person: &Person<'_>, list: &str) -> Vec<T>
where
    T: DeserializeOwned + PartialEq + Serialize + std::fmt::Debug,
{
    let page: Page<T> = person
        .get(&format!("{list}?pageSize=100"))
        .await
        .json()
        .unwrap();
    assert_eq!(page.data.len() as u64, page.page.total, "{list}");
    for one in &page.data {
        let id = json!(one)["id"].as_str().unwrap().to_owned();
        assert_eq!(
            person
                .get(&format!("{list}/{id}"))
                .await
                .json::<T>()
                .unwrap(),
            *one
        );
    }
    page.data
}

#[tokio::test]
async fn an_app_can_read_whatever_is_in_the_demo_practice() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    assert_eq!(
        read::<EncounterAnswer>(&clinician, path::ENCOUNTERS)
            .await
            .len(),
        10
    );
    assert_eq!(
        read::<ProblemAnswer>(&clinician, path::PROBLEMS)
            .await
            .len(),
        30
    );
    assert_eq!(
        read::<AllergyAnswer>(&clinician, path::ALLERGIES)
            .await
            .len(),
        7
    );
    assert_eq!(
        read::<ImmunisationAnswer>(&clinician, path::IMMUNISATIONS)
            .await
            .len(),
        10
    );
    assert_eq!(
        read::<ObservationAnswer>(&clinician, path::OBSERVATIONS)
            .await
            .len(),
        40
    );
    let notes = read::<NoteAnswer>(&clinician, path::NOTES).await;
    assert_eq!(notes.len(), 10);
    let mut added = 0;
    for note in notes {
        let addenda = clinician.get(&path::addenda(note.id)).await;
        added += addenda.json::<Page<AddendumAnswer>>().unwrap().data.len();
    }
    assert_eq!(added, 1);
    let mut plotted = 0;
    for patient in demo.rows::<Patient>(&Filter::default()).await.unwrap() {
        let chart = clinician.get(&path::growth(patient.id)).await;
        plotted += chart.json::<GrowthAnswer>().unwrap().points.len();
    }
    // Everybody else is grown up or was never weighed.
    assert_eq!(plotted, 1);
}

#[test]
fn every_route_is_published_where_it_was() {
    let document = openapi::document(&routes()).unwrap();
    let (id, read, write) = ("{id}", "encounter.read", "encounter.write");
    let mut expected = BTreeSet::new();
    let mut is = |method: &str, path: &str, operation: &str, permission: &str| {
        let [method, path, operation, permission] =
            [method, path, operation, permission].map(str::to_owned);
        expected.insert((method, path, operation, permission));
    };
    for (list, one, many, single) in [
        (
            path::ENCOUNTERS,
            path::encounter(id),
            "Encounters",
            "Encounter",
        ),
        (path::NOTES, path::note(id), "Notes", "Note"),
        (path::PROBLEMS, path::problem(id), "Problems", "Problem"),
        // The name is misspelt, and it is what programs that were made from the document call it.
        (path::ALLERGIES, path::allergy(id), "Allergys", "Allergy"),
        (
            path::IMMUNISATIONS,
            path::immunisation(id),
            "Immunisations",
            "Immunisation",
        ),
        (
            path::OBSERVATIONS,
            path::observation(id),
            "Observations",
            "Observation",
        ),
    ] {
        is("get", list, &format!("list{many}"), read);
        is("post", list, &format!("create{single}"), write);
        is("get", &one, &format!("read{single}"), read);
        is("patch", &one, &format!("update{single}"), write);
    }
    is("post", &path::sign_encounter(id), "signEncounter", write);
    is("post", &path::sign_note(id), "signNote", write);
    is("post", &path::cosign_note(id), "cosignNote", write);
    is("get", &path::addenda(id), "listNoteAddenda", read);
    is("post", &path::addenda(id), "createNoteAddendum", write);
    is("get", &path::growth(id), "getPatientGrowth", read);

    let mut published = BTreeSet::new();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let said = |name: &str| operation[name].as_str().unwrap().to_owned();
            let (name, permission) = (said("operationId"), said("x-openrunic-permission"));
            published.insert((method.clone(), path.clone(), name, permission));
        }
    }
    assert_eq!(published, expected);
}

/// The addresses are written once, for the server and for whoever asks it.
#[test]
fn an_address_is_the_same_for_whoever_asks_and_for_whoever_answers() {
    let id = Uuid::now_v7();
    for (asked, published) in [
        (path::encounter(id), path::encounter("{id}")),
        (path::sign_encounter(id), path::sign_encounter("{id}")),
        (path::sign_note(id), path::sign_note("{id}")),
        (path::cosign_note(id), path::cosign_note("{id}")),
        (path::addenda(id), path::addenda("{id}")),
        (path::growth(id), path::growth("{id}")),
    ] {
        assert_eq!(asked, published.replace("{id}", &id.to_string()));
    }
}
