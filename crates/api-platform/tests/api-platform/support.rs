//! What the tests start from: a copy of the demo practice, and the people who work there.

use openrunic_api_core::{
    Page, Principal, ProblemDocument,
    testing::{Answered, Demo, Person},
};
use openrunic_api_platform::routes;
use openrunic_database::tables::{practice::Facility, records::AuditEvent};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use uuid::Uuid;

/// The routes on a copy of the demo practice.
pub async fn practice() -> Demo {
    Demo::new(routes()).await.unwrap()
}

/// The two facilities it has.
pub async fn sites(demo: &Demo) -> [Uuid; 2] {
    let site = async |code: &str| demo.id_of::<Facility>("code", code).await.unwrap();
    [site("SPR").await, site("RIV").await]
}

/// Somebody with this role who works at this facility and at no other.
pub fn only_at<'a>(demo: &'a Demo, role: &str, site: Uuid) -> Person<'a> {
    demo.signed_in(Principal {
        facilities: vec![site],
        ..demo.principal(role)
    })
}

/// What was answered, once it is certain that it has this status.
#[track_caller]
pub fn told<T: DeserializeOwned + Serialize>(answer: &Answered, status: u16) -> T {
    assert_eq!(answer.status, status, "{answer}");
    answer.json().unwrap()
}

/// Why it was refused, and then what is wrong with which field.
#[track_caller]
pub fn refused(answer: &Answered, status: u16) -> Vec<String> {
    let problem: ProblemDocument = told(answer, status);
    let issues = problem.errors.into_iter();
    let issues = issues.map(|issue| format!("{}: {}", issue.path, issue.message));
    [problem.detail].into_iter().chain(issues).collect()
}

/// One page of a list.
pub async fn listed<T: DeserializeOwned + Serialize>(
    person: &Person<'_>,
    address: &str,
) -> Page<T> {
    told(&person.get(address).await, 200)
}

/// One field of everything on a page, as text.
pub async fn column(person: &Person<'_>, address: &str, field: &str) -> Vec<String> {
    let page: Page<Value> = listed(person, address).await;
    let text = |row: &Value| row[field].as_str().map(str::to_owned);
    page.iter().map(|row| text(row).unwrap()).collect()
}

/// What was written down since there were this many entries, apart from who was shown what.
pub async fn done_since(demo: &Demo, before: usize) -> Vec<AuditEvent> {
    let mut entries = demo.trail().await.unwrap().split_off(before);
    entries.retain(|entry| entry.action != "phi.read");
    entries
}

/// The same where it has to be one thing and no other.
pub async fn only_entry_since(demo: &Demo, before: usize) -> AuditEvent {
    let mut entries = done_since(demo, before).await;
    assert_eq!(entries.len(), 1, "{entries:?}");
    entries.remove(0)
}

/// How many entries there are.
pub async fn entries(demo: &Demo) -> usize {
    demo.trail().await.unwrap().len()
}
