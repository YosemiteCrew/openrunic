//! Who gets in, and to whose chart.

use std::collections::BTreeSet;

use openrunic_api_core::{
    Actor, Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_portal::{messages::NewReply, path, patient::PatientAnswer, routes};
use openrunic_database::{
    Filter,
    tables::{inbox::Message, records::AuditEvent, registration::Patient},
    testing,
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{add, fill, patient, portal, trail_since};

/// Every page of the portal.
const PAGES: [&str; 7] = [
    path::PATIENT,
    path::HOME,
    path::HEALTH_RECORD,
    path::MESSAGES,
    path::APPOINTMENTS,
    path::FORMS,
    path::STATEMENTS,
];

/// What somebody is told on every page, and when they answer this conversation.
async fn everywhere(person: &Person<'_>, thread: Uuid) -> Vec<Answered> {
    let mut answers = Vec::new();
    for page in PAGES {
        answers.push(person.get(page).await);
    }
    let reply = NewReply {
        body: "It hurts again.".to_owned(),
    };
    answers.push(person.post(&path::replies(thread), &reply).await);
    answers
}

/// Why somebody was turned away, as it was written down.
fn reason(entry: &AuditEvent) -> &str {
    let metadata = entry.metadata.as_ref().unwrap();
    metadata["reason"].as_str().unwrap()
}

#[tokio::test]
async fn nobody_gets_in_without_a_portal_session_of_their_own() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, _) = patient(&demo).await;
    let (other, _) = patient(&demo).await;
    let thread = fill(&demo, id).await;
    let theirs = portal(&demo, id);
    for answer in everywhere(&demo.stranger(), thread.id).await {
        assert_eq!(answer.status, 401);
    }

    let nobody_here = "This route is available only to a patient portal session.";
    for wrong in [
        demo.principal("admin"),
        Principal {
            actor: Actor::User,
            ..theirs.clone()
        },
        Principal {
            own_chart: None,
            ..theirs.clone()
        },
        Principal {
            own_chart: Some(other),
            ..theirs.clone()
        },
        Principal {
            subject: other.to_string(),
            ..theirs.clone()
        },
        Principal {
            roles: vec!["admin".to_owned()],
            ..theirs.clone()
        },
    ] {
        let before = demo.trail().await.unwrap().len();
        let answers = everywhere(&demo.signed_in(wrong.clone()), thread.id).await;
        for answer in &answers {
            assert_eq!(answer.status, 403, "{wrong:?}");
            assert_eq!(answer.problem().unwrap().detail, nobody_here);
        }
        let entries = trail_since(&demo, before).await;
        assert_eq!(entries.len(), answers.len());
        for entry in &entries {
            assert_eq!(
                (&*entry.action, &*entry.outcome),
                ("authorisation.denied", "failure")
            );
            // It is about the page. Whoever this is need not be a patient, and nobody's chart was looked for.
            assert_eq!((&*entry.target_type, entry.patient_id), ("Route", None));
            assert_eq!(reason(entry), "not-a-portal-session");
        }
    }

    // A role that may not even read is told that, and gets as little.
    let without_a_role = Principal {
        roles: Vec::new(),
        ..theirs
    };
    for answer in everywhere(&demo.signed_in(without_a_role), thread.id).await {
        assert_eq!(answer.status, 403);
    }
    let written = demo
        .rows::<Message>(&Filter::default().is("patientId", id))
        .await;
    assert_eq!(written.unwrap().len(), 1);
}

#[tokio::test]
async fn a_practice_can_turn_the_portal_off_for_somebody() {
    let demo = Demo::new(routes()).await.unwrap();
    let row = json!({
        "mrn": "T-1",
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "portalEnabled": false,
    });
    let id = demo.insert::<Patient>(&row).await.unwrap().id;
    let thread = fill(&demo, id).await;
    let patient = demo.signed_in(portal(&demo, id));
    let before = demo.trail().await.unwrap().len();
    let answers = everywhere(&patient, thread.id).await;
    for answer in &answers {
        let problem = answer.problem().unwrap();
        assert_eq!(
            (answer.status, &*problem.detail),
            (403, "Patient portal access is not enabled.")
        );
    }
    // Whoever goes through what happened to this chart finds each time.
    let entries = trail_since(&demo, before).await;
    let refused = entries
        .iter()
        .filter(|entry| entry.outcome == "failure" && entry.patient_id == Some(id));
    let refused: Vec<_> = refused.map(reason).collect();
    assert_eq!(refused, vec!["portal-not-enabled"; answers.len()]);
}

#[tokio::test]
async fn a_patient_reads_who_they_are() {
    let demo = Demo::new(routes()).await.unwrap();
    let id = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let answer = demo.signed_in_as("patient-portal").get(path::PATIENT).await;
    assert_eq!(
        answer.json::<PatientAnswer>().unwrap(),
        PatientAnswer {
            id,
            name: "Testina Patientsson".to_owned(),
            mrn: "OR-100482".to_owned(),
            date_of_birth: "1991-04-17".parse().unwrap(),
        }
    );
    // They are called what they want to be called.
    let row = json!({
        "mrn": "T-2",
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "preferredName": "Em",
        "birthDate": "1990-02-03",
        "portalEnabled": true,
    });
    let em = demo.insert::<Patient>(&row).await.unwrap().id;
    let answer = demo.signed_in(portal(&demo, em)).get(path::PATIENT).await;
    assert_eq!(answer.json::<PatientAnswer>().unwrap().name, "Em Newcomer");
}

/// Every identifier in an answer.
fn identifiers(answers: &[Answered]) -> BTreeSet<Uuid> {
    let texts: Vec<String> = answers.iter().map(Answered::text).collect();
    let words = texts.iter().flat_map(|text| text.split('"'));
    words.filter_map(|word| word.parse().ok()).collect()
}

/// The one rule of this group. Both patients have one of everything, in the same practice and at the same
/// site.
#[tokio::test]
async fn whatever_a_patient_sends_it_is_about_their_own_chart() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let (other, others) = patient(&demo).await;
    let own_thread = fill(&demo, id).await;
    let others_thread = fill(&demo, other).await;

    let mine = everywhere(&own, own_thread.id).await;
    let theirs = everywhere(&others, others_thread.id).await;
    let statuses =
        |answers: &[Answered]| -> Vec<u16> { answers.iter().map(|answer| answer.status).collect() };
    assert_eq!(statuses(&mine), [200, 200, 200, 200, 200, 200, 200, 201]);
    assert_eq!(statuses(&mine), statuses(&theirs));
    let (mine_are, theirs_are) = (identifiers(&mine), identifiers(&theirs));
    assert!(mine_are.contains(&id) && theirs_are.contains(&other));
    // The patient and their number, an appointment, six facts of the record, a conversation with two
    // messages, a form and a statement.
    assert_eq!((mine_are.len(), theirs_are.len()), (14, 14));
    assert!(mine_are.is_disjoint(&theirs_are));

    // Naming somebody else changes nothing.
    for page in PAGES {
        let plain = own.get(page).await;
        for name in ["patientId", "patient", "id", "subject"] {
            let named = own.get(&format!("{page}?{name}={other}")).await;
            assert_eq!((named.status, named.text()), (200, plain.text()), "{page}");
        }
    }
    let reply = path::replies(own_thread.id);
    let named = json!({ "body": "It hurts again.", "patientId": other });
    assert_eq!(own.post(&reply, &named).await.status, 422);
}

/// Nothing about the two sessions is different but the practice.
#[tokio::test]
async fn a_session_for_another_practice_finds_nothing_of_this_one() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let thread = fill(&demo, id).await;
    let elsewhere = Principal {
        practice: testing::practice(&demo.database).await.unwrap(),
        ..portal(&demo, id)
    };
    for answer in everywhere(&own, thread.id).await {
        assert!([200, 201].contains(&answer.status));
    }
    for answer in everywhere(&demo.signed_in(elsewhere), thread.id).await {
        assert_eq!(answer.status, 403);
    }
    // The message that was there, and their own answer to it.
    let written = demo
        .rows::<Message>(&Filter::default().is("patientId", id))
        .await;
    assert_eq!(written.unwrap().len(), 2);
}

#[tokio::test]
async fn what_a_patient_looks_at_is_written_down() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    fill(&demo, id).await;
    let hidden = json!({ "code": "R05", "display": "Cough", "verificationStatus": "REFUTED" });
    let hidden: openrunic_database::tables::clinical::Condition = add(&demo, id, hidden).await;
    let before = demo.trail().await.unwrap().len();
    assert_eq!(own.get(path::HEALTH_RECORD).await.status, 200);
    let entries = trail_since(&demo, before).await;
    let [opened, seen] = &entries[..] else {
        panic!("{entries:?}");
    };
    assert_eq!(
        (&*opened.action, opened.patient_id),
        ("chart.access", Some(id))
    );
    assert_eq!((&*seen.action, &*seen.outcome), ("phi.read", "success"));
    assert_eq!(
        (seen.patient_id, &*seen.actor_id),
        (Some(id), &*id.to_string())
    );
    // Themselves and one of each of six kinds, and not what was left out.
    let metadata = seen.metadata.as_ref().unwrap();
    assert_eq!(metadata["targetCount"], 7);
    assert!(!json!(metadata).to_string().contains(&hidden.id.to_string()));
}
