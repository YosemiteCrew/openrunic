//! What the tests start from: a copy of the demo practice, people who work there, and documents, tasks,
//! threads and messages in the chart of whoever a test is about.

use std::{cmp::Ordering, collections::BTreeSet};

use openrunic_api_core::{
    Actor, Method, Page, Principal,
    axum::{body::Body, extract::Request},
    testing::{Answered, Demo, Person},
};
use openrunic_api_inbox::routes;
use openrunic_database::{
    Filter,
    tables::{
        Table,
        clinical::Encounter,
        inbox::{Message, MessageThread, Task},
        orders::Referral,
        practice::{Facility, User},
        records::AuditEvent,
        registration::{Document, Patient},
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

/// Another clinician.
pub async fn colleague(demo: &Demo) -> Person<'_> {
    let user = demo
        .id_of::<User>("email", "b.testberg@demo.invalid")
        .await
        .unwrap();
    demo.signed_in(Principal {
        subject: user.to_string(),
        ..demo.principal("clinician")
    })
}

/// Makes sure that this member of staff may open this chart, today and in ten years: somebody else gave
/// them something to do about the patient, and it is done. That patients were at a site of theirs counts
/// for one year only.
pub async fn has_to_do_with(demo: &Demo, person: &Person<'_>, patient: Uuid) {
    let given = json!({
        "patientId": patient,
        "status": "DONE",
        "assignedById": demo.principal("clinician").subject,
    });
    task(demo, with(for_a_person(person.user), given)).await;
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
    demo.signed_in(Principal {
        subject: patient.to_string(),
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

/// The least there is to say about a document. Its bytes are like no others.
pub fn new_document() -> Value {
    json!({
        "category": "11488-4",
        "title": "Records from elsewhere",
        "storageKey": "documents/test.pdf",
        "contentType": "application/pdf",
        "sha256": format!("{:064x}", Uuid::new_v4().as_u128()),
        "byteSize": 20_480,
    })
}

/// The least there is to say about a task, besides who has to do it.
pub fn new_task() -> Value {
    json!({ "type": "GENERAL", "title": "Call back" })
}

/// It is for whoever of the front desk gets to it first.
pub fn for_a_team() -> Value {
    json!({ "assigneeType": "TEAM", "assigneeTeamKey": "front-desk" })
}

/// It is for this person.
pub fn for_a_person(person: Uuid) -> Value {
    json!({ "assigneeType": "USER", "assigneeUserId": person })
}

/// A document in the inbox, unless this says something else.
pub async fn document(demo: &Demo, except: Value) -> Document {
    demo.insert(&with(new_document(), except)).await.unwrap()
}

/// An open task. It is for a team, unless this says whom it is for.
pub async fn task(demo: &Demo, except: Value) -> Task {
    let task = match except.get("assigneeType") {
        Some(_) => new_task(),
        None => with(new_task(), for_a_team()),
    };
    demo.insert(&with(task, except)).await.unwrap()
}

/// A thread among the staff, unless this says something else.
pub async fn thread(demo: &Demo, except: Value) -> MessageThread {
    let thread = json!({ "subject": "Rota for the long weekend" });
    demo.insert(&with(thread, except)).await.unwrap()
}

/// A message in this thread.
pub async fn message(demo: &Demo, thread: &MessageThread, except: Value) -> Message {
    let message = json!({
        "threadId": thread.id,
        "patientId": thread.patient_id,
        "senderType": "SYSTEM",
        "body": "Noted, thank you.",
    });
    demo.insert(&with(message, except)).await.unwrap()
}

/// The least there is to say about a referral that the clinician has sent.
pub fn new_referral(demo: &Demo, patient: Uuid) -> Value {
    json!({
        "patientId": patient,
        "referredById": demo.principal("clinician").subject,
        "status": "SENT",
        "specialtyCode": "394579002",
        "specialtyDisplay": "Cardiology",
        "receivingPractice": "Example Cardiology Associates",
    })
}

/// A referral that was sent, unless this says something else.
pub async fn referral(demo: &Demo, patient: Uuid, except: Value) -> Referral {
    demo.insert(&with(new_referral(demo, patient), except))
        .await
        .unwrap()
}

/// The row as it is now.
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
pub async fn everything(demo: &Demo) -> [Vec<Value>; 4] {
    [
        rows::<Document>(demo).await,
        rows::<Task>(demo).await,
        rows::<MessageThread>(demo).await,
        rows::<Message>(demo).await,
    ]
}

/// Takes a step without saying anything about it, not even `{}`.
pub async fn just(person: &Person<'_>, address: &str) -> Answered {
    let request = Request::builder().method(Method::POST).uri(address);
    person.send(request.body(Body::empty()).unwrap()).await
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

/// What is wrong with which field, once it is certain that something is.
#[track_caller]
pub fn wrong(answer: &Answered) -> Vec<String> {
    assert_eq!(answer.status, 422, "{answer}");
    let issues = answer.problem().unwrap().errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

/// Everything that a record has something in, as it is written in an answer.
pub fn filled(record: &impl Serialize) -> Value {
    let mut record = json!(record);
    record
        .as_object_mut()
        .unwrap()
        .retain(|_, value| !value.is_null());
    record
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

/// Makes sure that a list can be sorted by this column both ways. Going up, what has nothing there comes
/// last, and rows with the same in it always come in the order they were made.
pub async fn sorts<K: Ord>(
    person: &Person<'_>,
    list: &str,
    column: &str,
    rows: &[Value],
    key: impl Fn(&Value) -> Option<K>,
) {
    let up = |one: &Value, other: &Value| match (key(one), key(other)) {
        (Some(one), Some(other)) => one.cmp(&other),
        (one, other) => one.is_none().cmp(&other.is_none()),
    };
    for (direction, turn) in [
        ("asc", (|order| order) as fn(Ordering) -> Ordering),
        ("desc", Ordering::reverse),
    ] {
        let mut expected: Vec<_> = rows.iter().collect();
        expected.sort_by(|one, other| turn(up(one, other)).then_with(|| id(one).cmp(id(other))));
        let question = format!("{list}?sort={column}&order={direction}&pageSize=100");
        let page: Page<Value> = told(&person.get(&question).await, 200);
        let found: Vec<_> = page.iter().map(id).collect();
        let expected: Vec<_> = expected.into_iter().map(id).collect();
        assert_eq!(found, expected, "{question}");
    }
}

/// The text in a column, for sorting by it.
pub fn text(column: &'static str) -> impl Fn(&Value) -> Option<String> {
    move |row| row[column].as_str().map(str::to_owned)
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
