//! What the tests start from: a copy of the demo practice, people who work there, forms to fill in, and
//! what was filled in about whoever a test is about.

use std::{cmp::Ordering, collections::BTreeSet};

use openrunic_api_core::{
    Actor, Page, Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_forms::routes;
use openrunic_database::{
    Filter,
    tables::{
        Table,
        clinical::Encounter,
        forms::{FormDefinition, FormSubmission},
        practice::Facility,
        records::AuditEvent,
        registration::Patient,
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

/// The routes on a copy of the demo practice.
pub async fn practice() -> Demo {
    Demo::new(routes()).await.unwrap()
}

/// Testina, whom the clinician has seen.
pub async fn testina(demo: &Demo) -> Uuid {
    demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap()
}

/// Her visit.
pub async fn her_visit(demo: &Demo) -> Uuid {
    let testina = testina(demo).await.to_string();
    demo.id_of::<Encounter>("patientId", &testina)
        .await
        .unwrap()
}

/// Somebody who is registered, and with whom nobody has had anything to do yet.
pub async fn newcomer(demo: &Demo) -> Uuid {
    let new = json!({
        "mrn": Uuid::new_v4(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    demo.insert::<Patient>(&new).await.unwrap().id
}

/// The clinician, as long as they work at this site and at no other. At the main one, `SPR`, they saw
/// Testina.
pub async fn only_at<'a>(demo: &'a Demo, code: &str) -> Person<'a> {
    let site = demo.id_of::<Facility>("code", code).await.unwrap();
    demo.signed_in(Principal {
        facilities: vec![site],
        ..demo.principal("clinician")
    })
}

/// A program with everything a clinician may do.
pub fn program(demo: &Demo) -> Person<'_> {
    demo.signed_in(Principal {
        subject: Uuid::now_v7().to_string(),
        actor: Actor::Service,
        ..demo.principal("clinician")
    })
}

/// The clinician with a token for this chart and no other.
pub fn confined_to(demo: &Demo, chart: Uuid) -> Person<'_> {
    demo.signed_in(Principal {
        own_chart: Some(chart),
        ..demo.principal("clinician")
    })
}

/// This patient, in the portal.
pub fn in_the_portal(demo: &Demo, patient: Uuid) -> Person<'_> {
    acting_for(demo, &patient.to_string(), patient)
}

/// Somebody in the portal with the chart of this patient open, such as a parent.
pub fn acting_for<'a>(demo: &'a Demo, who: &str, patient: Uuid) -> Person<'a> {
    demo.signed_in(Principal {
        subject: who.to_owned(),
        actor: Actor::Patient,
        own_chart: Some(patient),
        ..demo.principal("patient-portal")
    })
}

/// The first object, with everything the second one says in its place.
pub fn with(mut first: Value, second: Value) -> Value {
    let Value::Object(second) = second else {
        panic!("only an object can be added to one: {second}");
    };
    first.as_object_mut().unwrap().extend(second);
    first
}

/// The least there is to say about a form. No other has its key.
pub fn new_form() -> Value {
    json!({
        "key": format!("sleep-{}", Uuid::new_v4()),
        "version": 1,
        "title": "Sleep diary",
        "bindTo": "PORTAL",
        "definition": { "fields": [
            { "key": "hours", "type": "number", "label": "Hours of sleep" },
        ] },
    })
}

/// A form of the practice: a draft, unless something else is said about it.
pub async fn form(demo: &Demo, said: Value) -> FormDefinition {
    demo.insert(&with(new_form(), said)).await.unwrap()
}

/// The form that patients of the demo practice fill in before a visit. It is published.
pub async fn intake(demo: &Demo) -> Uuid {
    demo.id_of::<FormDefinition>("key", "intake-vitals")
        .await
        .unwrap()
}

/// The least there is to say about a form that this patient fills in.
pub async fn new_submission(demo: &Demo, patient: Uuid) -> Value {
    json!({
        "formDefinitionId": intake(demo).await,
        "patientId": patient,
        "values": { "painScore": 3 },
    })
}

/// What was filled in about this patient: it is in progress, unless something else is said about it.
pub async fn submission(demo: &Demo, patient: Uuid, said: Value) -> FormSubmission {
    let new = new_submission(demo, patient).await;
    demo.insert(&with(new, said)).await.unwrap()
}

/// The row with this identifier.
pub async fn row<T: Table>(demo: &Demo, id: Uuid) -> T {
    demo.rows(&Filter::default().is("id", id))
        .await
        .unwrap()
        .remove(0)
}

/// Every row of a table by the names of its columns, which are those of an answer.
pub async fn rows<T: Table + Serialize>(demo: &Demo) -> Vec<Value> {
    let rows = demo.rows::<T>(&Filter::default()).await.unwrap();
    rows.iter().map(|row| json!(row)).collect()
}

/// Everything that a route of this group can change.
pub async fn everything(demo: &Demo) -> [Vec<Value>; 2] {
    [
        rows::<FormDefinition>(demo).await,
        rows::<FormSubmission>(demo).await,
    ]
}

/// What was answered, once it is certain that it has this status.
#[track_caller]
pub fn told<T: DeserializeOwned + Serialize>(answer: &Answered, status: u16) -> T {
    assert_eq!(answer.status, status, "{answer}");
    answer.json().unwrap()
}

/// The sentence it was refused with, once it is certain that it was, and with this status.
#[track_caller]
pub fn refused(answer: &Answered, status: u16) -> String {
    assert_eq!(answer.status, status, "{answer}");
    answer.problem().unwrap().detail
}

/// What is wrong with which field.
#[track_caller]
pub fn complaints(answer: &Answered) -> Vec<String> {
    let issues = answer.problem().unwrap().errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

/// What is wrong with which field, once it is certain that this is why nothing came of it.
#[track_caller]
pub fn wrong(answer: &Answered) -> Vec<String> {
    assert_eq!(answer.status, 422, "{answer}");
    complaints(answer)
}

/// Makes sure that an answer says every one of these things, whatever else it says.
#[track_caller]
pub fn says(answer: &Value, expected: &Value) {
    for (name, expected) in expected.as_object().unwrap() {
        assert_eq!(answer[name], *expected, "{name}");
    }
}

/// Which ones are on a page, in its order.
#[track_caller]
pub fn listed(answer: &Answered) -> Vec<Uuid> {
    let page: Page<Value> = told(answer, 200);
    page.iter()
        .map(|row| row["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap()
}

/// Makes sure that this question finds those of the rows for which this holds, and no others.
pub async fn finds(
    person: &Person<'_>,
    question: &str,
    rows: &[Value],
    holds: impl Fn(&Value) -> bool,
) {
    let page: Page<Value> = told(&person.get(question).await, 200);
    let found: BTreeSet<_> = page.iter().map(id).collect();
    let expected: BTreeSet<_> = rows.iter().filter(|row| holds(row)).map(id).collect();
    let tells_them_apart = !expected.is_empty() && expected.len() < rows.len();
    assert!(
        tells_them_apart,
        "{question} says nothing: {} of {}",
        expected.len(),
        rows.len()
    );
    assert_eq!(found, expected, "{question}");
    assert_eq!(page.page.total, expected.len() as u64, "{question}");
}

/// Makes sure that a list can be sorted in this way in both directions. Rows with the same in them always
/// come in the order they were made.
pub async fn sorts<K: Ord>(
    person: &Person<'_>,
    list: &str,
    sort: &str,
    rows: &[Value],
    key: impl Fn(&Value) -> K,
) {
    for (direction, turn) in [
        ("asc", (|order| order) as fn(Ordering) -> Ordering),
        ("desc", Ordering::reverse),
    ] {
        let mut expected: Vec<_> = rows.iter().collect();
        expected.sort_by(|one, other| {
            turn(key(one).cmp(&key(other))).then_with(|| id(one).cmp(id(other)))
        });
        let question = format!("{list}?sort={sort}&order={direction}&pageSize=100");
        let page: Page<Value> = told(&person.get(&question).await, 200);
        let found: Vec<_> = page.iter().map(id).collect();
        let expected: Vec<_> = expected.into_iter().map(id).collect();
        assert_eq!(found, expected, "{question}");
    }
}

/// The text in a column, for sorting by it.
pub fn text(column: &'static str) -> impl Fn(&Value) -> String {
    move |row| row[column].as_str().unwrap().to_owned()
}

/// Every entry of the audit trail with this action, in the order they were written.
pub async fn entries(demo: &Demo, action: &str) -> Vec<AuditEvent> {
    let mut trail = demo.trail().await.unwrap();
    trail.retain(|entry| entry.action == action);
    trail
}

/// What the last entry with this action is about and what it says, besides which request it was.
pub async fn noted(demo: &Demo, action: &str) -> Value {
    let entry = entries(demo, action).await.pop().unwrap();
    let mut noted = entry.metadata.unwrap();
    for of_the_request in ["requestId", "method", "path"] {
        noted
            .as_object_mut()
            .unwrap()
            .remove(of_the_request)
            .unwrap();
    }
    json!({
        "table": entry.target_type,
        "id": entry.target_id,
        "chart": entry.patient_id,
        "visit": entry.encounter_id,
        "by": entry.actor_id,
        "noted": noted,
    })
}
