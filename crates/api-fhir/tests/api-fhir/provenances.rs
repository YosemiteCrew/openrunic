//! Who did what.

use std::collections::BTreeSet;

use openrunic_api_core::{Principal, testing::Demo};
use openrunic_database::{Filter, tables::records::AuditEvent};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{complaints, copy, demo, found, get, ids};

/// Another entry like the first one of the practice, apart from what is given.
async fn entry(demo: &Demo, number: i64, changes: Value) -> String {
    let known: AuditEvent = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let mut row = json!({ "seq": 1_000_000 + number, "hash": format!("DEMO-HASH-{number}") });
    let columns = row.as_object_mut().unwrap();
    columns.extend(changes.as_object().unwrap().clone());
    copy(demo, &known, row).await.id.to_string()
}

/// The trail goes by our own names for things and the resource by those of FHIR, so a program that asks with
/// what it was shown has to find the entry again.
#[tokio::test]
async fn an_entry_is_found_by_what_it_is_about() {
    let demo = demo().await;
    let auditor = demo.signed_in_as("auditor");
    let [paper, person, thread] = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
    let about = async |number, table: &str, id: Uuid| {
        let changes = json!({ "targetType": table, "targetId": id });
        entry(&demo, number, changes).await
    };
    let paper_entry = about(1, "Document", paper).await;
    let person_entry = about(2, "User", person).await;
    let thread_entry = about(3, "MessageThread", thread).await;
    let nothing = None;
    for (target, expected) in [
        (format!("DocumentReference/{paper}"), Some(&paper_entry)),
        (paper.to_string(), Some(&paper_entry)),
        (format!("Practitioner/{person}"), Some(&person_entry)),
        (person.to_string(), Some(&person_entry)),
        // FHIR has nothing for it, and the resource says our own name as well.
        (format!("MessageThread/{thread}"), Some(&thread_entry)),
        // Where FHIR has a name for it, ours finds it as well.
        (format!("Document/{paper}"), Some(&paper_entry)),
        (format!("Patient/{paper}"), nothing),
        (format!("Document/{thread}"), nothing),
        (Uuid::now_v7().to_string(), nothing),
        ("DocumentReference/today".to_owned(), nothing),
        ("DocumentReference/".to_owned(), nothing),
    ] {
        let page = get(&auditor, &format!("/fhir/Provenance?target={target}")).await;
        let expected: Vec<&String> = expected.into_iter().collect();
        assert_eq!(ids(&page).iter().collect::<Vec<_>>(), expected, "{target}");
    }
    let either = format!("/fhir/Provenance?target=DocumentReference/{paper},{person}");
    let found: BTreeSet<_> = ids(&get(&auditor, &either).await).into_iter().collect();
    assert_eq!(found, BTreeSet::from([paper_entry, person_entry]));
}

/// Whoever signs people in can call them whatever it wants.
#[tokio::test]
async fn an_entry_is_found_by_whoever_acted() {
    let demo = demo().await;
    let auditor = demo.signed_in_as("auditor");
    let known = Uuid::now_v7();
    let one = entry(&demo, 1, json!({ "actorId": "directory|somebody" })).await;
    let other = entry(&demo, 2, json!({ "actorId": known })).await;
    for (agent, expected) in [
        ("directory|somebody", vec![&one]),
        ("Practitioner/directory|somebody", vec![&one]),
        (&known.to_string(), vec![&other]),
        (&format!("Practitioner/{known}"), vec![&other]),
        ("somebody", Vec::new()),
        (&format!("somebody,Practitioner/{known}"), vec![&other]),
    ] {
        let page = get(&auditor, &format!("/fhir/Provenance?agent={agent}")).await;
        assert_eq!(ids(&page).iter().collect::<Vec<_>>(), expected, "{agent}");
    }
    for agent in [
        format!("Patient/{known}"),
        format!("{known},Patient/{known}"),
    ] {
        let address = format!("/fhir/Provenance?agent={agent}");
        let answer = auditor.get(&address).await;
        assert_eq!(answer.status, 400, "{agent}");
        let expected = "invalid at agent: expected Practitioner/{id} or a bare id";
        assert_eq!(complaints(&answer), [expected], "{agent}");
    }
}

/// The chain is there to show that nobody has changed the trail, and where somebody sat is about our own
/// people. Neither is part of what was done to a record.
#[tokio::test]
async fn an_entry_says_nothing_of_the_chain_and_of_where_somebody_sat() {
    let demo = demo().await;
    let auditor = demo.signed_in_as("auditor");
    let changes = json!({
        "prevHash": "DEMO-HASH-BEFORE",
        "sourceIp": "192.0.2.17",
        "userAgent": "Demonstration browser",
        "metadata": { "reason": "Demonstration reason" },
    });
    let id = entry(&demo, 1, changes).await;
    let read = get(&auditor, &format!("/fhir/Provenance/{id}")).await;
    let page = get(&auditor, "/fhir/Provenance?_count=100").await;
    assert!(found(&page).contains(&read));
    for kept_back in [
        "DEMO-HASH",
        "1000001",
        "192.0.2.17",
        "Demonstration",
        "prevHash",
    ] {
        assert!(!page.to_string().contains(kept_back), "{kept_back} is said");
    }
}

/// Everybody who may open a chart would learn who else has.
#[tokio::test]
async fn whoever_may_only_read_charts_does_not_see_who_else_does() {
    let demo = demo().await;
    let id = entry(&demo, 1, json!({})).await;
    for role in ["clinician", "patient-portal"] {
        let person = Principal {
            roles: vec![role.to_owned()],
            ..demo.principal(role)
        };
        let person = demo.signed_in(person);
        for address in [
            "/fhir/Provenance".to_owned(),
            format!("/fhir/Provenance/{id}"),
        ] {
            let answer = person.get(&address).await;
            assert_eq!(answer.status, 403, "{role}: {address}");
            let expected = "forbidden: This role does not hold the audit.read permission.";
            assert_eq!(complaints(&answer), [expected]);
        }
    }
}
