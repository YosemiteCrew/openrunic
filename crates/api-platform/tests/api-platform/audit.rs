//! The audit trail: who may look at it, what they find, and whether a change to it would be noticed.

use std::{iter, sync::Arc};

use openrunic_api_core::{Principal, testing::Demo};
use openrunic_api_platform::{
    audit::{AuditEventAnswer, AuditQuery, Reach, VerificationAnswer},
    path, routes,
};
use openrunic_database::{
    audit::{Entry, Outcome},
    tables::{records::AuditEvent, registration::Patient},
    testing,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    column, entries, listed, only_at, only_entry_since, practice, refused, sites, told,
};

/// Writes an entry the way somebody would who gets at the database and not at the application.
async fn smuggle(demo: &Demo, different: Value) -> AuditEvent {
    let last = demo.trail().await.unwrap().pop().unwrap();
    let mut entry = json!({
        "seq": last.seq + 1,
        "occurredAt": "2026-08-14T09:00:00Z",
        "actorType": "user",
        "actorId": Uuid::now_v7(),
        "action": "patient.updated",
        "targetType": "Patient",
        "outcome": "success",
        "prevHash": last.hash,
        "hash": format!("{:064}", last.seq + 1),
    });
    let different = different.as_object().unwrap().clone();
    entry.as_object_mut().unwrap().extend(different);
    demo.insert::<AuditEvent>(&entry).await.unwrap()
}

/// What an entry says is what the store holds, down to the hash. Its number is text, because it can
/// become larger than what a browser still counts exactly.
#[tokio::test]
async fn an_entry_is_shown_as_it_was_written() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let new = json!({ "key": "triage-nurse", "name": "Triage nurse" });
    assert_eq!(admin.post(path::ROLES, &new).await.status, 201);
    let stored = demo.trail().await.unwrap().pop().unwrap();
    let auditor = demo.signed_in_as("auditor");
    let before = entries(&demo).await;
    let shown: Value = told(&auditor.get(&path::audit_event(stored.id)).await, 200);
    assert_eq!(
        shown,
        json!({
            "id": stored.id,
            "seq": stored.seq.to_string(),
            "occurredAt": stored.occurred_at,
            "actorType": "user",
            "actorId": admin.user,
            "actorDisplay": stored.actor_display,
            "action": "role.created",
            "targetType": "Role",
            "targetId": stored.target_id,
            "patientId": null,
            "encounterId": null,
            "facilityId": null,
            "purposeOfUse": stored.purpose_of_use,
            "breakglass": false,
            "outcome": "success",
            "sourceIp": stored.source_ip,
            "userAgent": stored.user_agent,
            "metadata": stored.metadata,
            "prevHash": stored.prev_hash,
            "hash": stored.hash,
        })
    );
    let created = format!("{}?action=role.created", path::AUDIT);
    let created = listed::<AuditEventAnswer>(&auditor, &created).await;
    assert_eq!(json!(created[0]), shown);

    // Looking at the trail is something that somebody did, too.
    let written = demo.trail().await.unwrap().split_off(before);
    assert_eq!(written.len(), 2);
    for entry in written {
        assert_eq!(
            (entry.action.as_str(), entry.actor_id),
            ("phi.read", auditor.user.to_string())
        );
        assert_eq!(entry.metadata.unwrap()["targets"][0]["type"], "AuditEvent");
    }
    let nothing = auditor.get(&path::audit_event(Uuid::now_v7())).await;
    assert_eq!(refused(&nothing, 404), ["No such audit event."]);
}

#[tokio::test]
async fn the_trail_is_searched_for_what_somebody_did() {
    let demo = practice().await;
    let auditor = demo.signed_in_as("auditor");
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let who = Uuid::now_v7().to_string();
    for (day, different) in [
        (
            10,
            json!({
                "action": "test.a",
                "targetType": "Kind",
                "patientId": patient,
                "purposeOfUse": "TREAT",
            }),
        ),
        (
            12,
            json!({ "action": "test.b", "targetId": "the-one", "outcome": "failure" }),
        ),
        (11, json!({ "action": "test.c", "breakglass": true })),
    ] {
        let mut different = different;
        different["actorId"] = json!(who);
        different["occurredAt"] = json!(format!("2026-08-{day}T09:00:00Z"));
        smuggle(&demo, different).await;
    }
    let done = async |query: &str| {
        let address = format!("{}?actorId={who}&{query}", path::AUDIT);
        let actions = column(&auditor, &address, "action").await.join(" ");
        actions.replace("test.", "")
    };
    // The newest come first, and in the order they were written down in only when that is asked for.
    assert_eq!(done("").await, "b c a");
    assert_eq!(done("order=asc").await, "a c b");
    assert_eq!(done("sort=seq").await, "c b a");
    assert_eq!(done("sort=seq&order=asc").await, "a b c");
    assert_eq!(done(&format!("patientId={patient}")).await, "a");
    assert_eq!(done("action=test.c").await, "c");
    assert_eq!(done("targetType=Kind").await, "a");
    assert_eq!(done("targetId=the-one").await, "b");
    assert_eq!(done("outcome=failure").await, "b");
    assert_eq!(done("outcome=success").await, "c a");
    assert_eq!(done("breakglass=true").await, "c");
    assert_eq!(done("breakglass=false").await, "b a");
    assert_eq!(done("purposeOfUse=TREAT").await, "a");
    // From a moment on, and up to another one but not at it.
    let from = "from=2026-08-11T09:00:00.000Z";
    let to = "to=2026-08-12T09:00:00.000Z";
    assert_eq!(done(from).await, "b c");
    assert_eq!(done(to).await, "c a");
    assert_eq!(done(&format!("{from}&{to}")).await, "c");
    let wrong = auditor.get(&format!("{}?outcome=maybe", path::AUDIT)).await;
    assert_eq!(refused(&wrong, 400).len(), 2);
    let usual = AuditQuery::default();
    let address = openrunic_api_core::with_query(path::AUDIT, &usual).unwrap();
    let everything = listed::<AuditEventAnswer>(&auditor, &address).await;
    assert_eq!((everything.len(), usual.paging.page_size), (25, 25));
}

/// Every page that somebody reads is written down in the trail as well, and moves everything one further. Up to a
/// number the trail stays as it is, so each entry stands on one page.
#[tokio::test]
async fn the_trail_can_be_read_page_by_page_up_to_a_number() {
    let demo = practice().await;
    let auditor = demo.signed_in_as("auditor");
    let trail = demo.trail().await.unwrap();
    let expected: Vec<_> = trail.iter().rev().map(|it| it.seq.to_string()).collect();
    let newest = &expected[0];
    let mut read = Vec::new();
    for page in 1..=expected.len().div_ceil(2) {
        let address = format!(
            "{}?sort=seq&pageSize=2&page={page}&upToSeq={newest}",
            path::AUDIT
        );
        read.extend(column(&auditor, &address, "seq").await);
    }
    assert!(read.len() > 2, "it is more than one page");
    assert_eq!(read, expected);
    let wrong = auditor.get(&format!("{}?upToSeq=last", path::AUDIT)).await;
    assert_eq!(wrong.status, 400);
}

/// Whoever looks after one facility sees what was done there, and what was done at none. An entry about
/// the other one does not exist for them.
#[tokio::test]
async fn what_happened_at_another_facility_stays_there() {
    let demo = practice().await;
    let [springfield, river] = sites(&demo).await;
    let who = Uuid::now_v7().to_string();
    let mut written = Vec::new();
    for site in [json!(springfield), json!(river), json!(null)] {
        let entry = smuggle(&demo, json!({ "actorId": who, "facilityId": site })).await;
        written.push(entry.id.to_string());
    }
    let address = format!("{}?actorId={who}&sort=seq&order=asc", path::AUDIT);
    let auditor = only_at(&demo, "auditor", springfield);
    let seen = column(&auditor, &address, "id").await;
    assert_eq!(seen, [written[0].clone(), written[2].clone()]);
    let there = auditor.get(&path::audit_event(&written[1])).await;
    assert_eq!(refused(&there, 404), ["No such audit event."]);
    for id in [&written[0], &written[2]] {
        assert_eq!(auditor.get(&path::audit_event(id)).await.status, 200);
    }
    // The administrator has every facility.
    assert_eq!(
        column(&demo.signed_in_as("admin"), &address, "id").await,
        written
    );
}

/// The people in the trail are not in the care of whoever reads it. The auditor has to do with none of
/// them, and is there to find out who else had not.
#[tokio::test]
async fn an_auditor_needs_no_relationship_to_the_patients_in_it() {
    let demo = practice().await;
    let new = json!({
        "mrn": Uuid::new_v4(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    let patient = demo.insert::<Patient>(&new).await.unwrap().id;
    let entry = smuggle(&demo, json!({ "patientId": patient })).await;
    let auditor = demo.signed_in_as("auditor");
    let shown = auditor.get(&path::audit_event(entry.id)).await;
    assert_eq!(
        told::<AuditEventAnswer>(&shown, 200).patient_id,
        Some(patient)
    );
}

#[tokio::test]
async fn a_trail_that_nobody_has_touched_is_in_order() {
    let demo = practice().await;
    let auditor = demo.signed_in_as("auditor");
    let checked = entries(&demo).await;
    let last = demo.trail().await.unwrap().pop().unwrap();
    let answer = auditor.get(path::VERIFICATION).await;
    let found: Value = told(&answer, 200);
    let tail = checked.to_string();
    assert_eq!(
        found,
        json!({
            "valid": true,
            "complete": true,
            "checked": checked,
            "tailSeq": tail,
            "tailHash": last.hash,
            "brokenAtSeq": null,
            "reason": null,
            "recorded": true,
        })
    );
    // That somebody checked is the next entry, and the only one. It names nobody.
    let entry = only_entry_since(&demo, checked).await;
    assert_eq!(entry.action, "audit.verified");
    assert_eq!(
        (entry.target_type.as_str(), entry.target_id),
        ("AuditChain", None)
    );
    assert_eq!(
        (entry.outcome.as_str(), entry.patient_id),
        ("success", None)
    );
    let noted = json!({
        "valid": true,
        "complete": true,
        "checked": checked,
        "tailSeq": tail,
        "method": "GET",
        "path": path::VERIFICATION,
        "requestId": answer.header("x-request-id"),
    });
    assert_eq!(entry.metadata, Some(noted));
    let again: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
    assert_eq!(again.checked, checked + 1);
}

#[tokio::test]
async fn a_trail_without_an_entry_is_in_order() {
    let demo = practice().await;
    let database = testing::database().await.unwrap();
    let auditor = demo.signed_in(Principal {
        practice: testing::practice(&database).await.unwrap(),
        ..demo.principal("auditor")
    });
    let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
    let expected = VerificationAnswer {
        valid: true,
        complete: true,
        checked: 0,
        tail_seq: None,
        tail_hash: None,
        broken_at_seq: None,
        reason: None,
        recorded: true,
    };
    assert_eq!(found, expected);
}

/// An entry that was written around the application gives itself away, and the answer says which one. It
/// is a finding and not a mistake of whoever asked, so the status is 200.
#[tokio::test]
async fn an_entry_that_does_not_belong_there_is_found() {
    for (different, reason) in [
        (json!({}), "hash-mismatch"),
        (json!({ "prevHash": "0".repeat(64) }), "prev-hash-mismatch"),
        (json!({ "seq": 1_000_000 }), "seq-not-contiguous"),
    ] {
        let demo = practice().await;
        let checked = entries(&demo).await;
        let entry = smuggle(&demo, different).await;
        let auditor = demo.signed_in_as("auditor");
        let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
        let expected = VerificationAnswer {
            valid: false,
            complete: false,
            checked,
            tail_seq: None,
            tail_hash: None,
            broken_at_seq: Some(entry.seq.to_string()),
            reason: Some(reason.to_owned()),
            recorded: true,
        };
        assert_eq!(found, expected);
        let entry = demo.trail().await.unwrap().pop().unwrap();
        assert_eq!(
            (entry.action.as_str(), entry.outcome.as_str()),
            ("audit.verified", "success")
        );
        let noted = entry.metadata.unwrap();
        assert_eq!(
            (&noted["valid"], &noted["reason"]),
            (&json!(false), &json!(reason))
        );
        assert_eq!(noted["brokenAtSeq"], json!(found.broken_at_seq));
        assert_eq!(noted.get("tailSeq"), None);
    }
}

/// A practice whose trail is read in parts of this many entries, and up to that many of them.
async fn checking(at_once: usize, most: usize) -> Demo {
    let reach = Arc::new(Reach {
        at_once: at_once.try_into().unwrap(),
        most: most.try_into().unwrap(),
    });
    let routes = routes()
        .into_iter()
        .map(|route| route.with(Arc::clone(&reach)));
    Demo::new(routes.collect()).await.unwrap()
}

/// Every check adds an entry, so these trails end within a part, with one and before the next.
#[tokio::test]
async fn a_long_trail_is_checked_to_its_end() {
    let demo = checking(4, 1_000).await;
    let auditor = demo.signed_in_as("auditor");
    let there = entries(&demo).await;
    assert!(there > 4, "{there} entries are less than two parts");
    for checked in there..there + 5 {
        let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
        assert_eq!((found.valid, found.complete), (true, true), "{checked}");
        assert_eq!(found.checked, checked);
        assert_eq!(found.tail_seq, Some(checked.to_string()));
    }
}

/// Also when it is the first one of a part, and only the end of the part before says that it does not
/// belong there.
#[tokio::test]
async fn a_wrong_entry_is_found_in_every_part_of_a_trail() {
    let there = entries(&practice().await).await;
    for at_once in [1, there / 2 + 1, there, there + 1] {
        let demo = checking(at_once, 1_000).await;
        let entry = smuggle(&demo, json!({ "prevHash": "0".repeat(64) })).await;
        let auditor = demo.signed_in_as("auditor");
        let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
        let expected = VerificationAnswer {
            valid: false,
            complete: false,
            checked: there,
            tail_seq: None,
            tail_hash: None,
            broken_at_seq: Some(entry.seq.to_string()),
            reason: Some("prev-hash-mismatch".to_owned()),
            recorded: true,
        };
        assert_eq!(found, expected, "in parts of {at_once}");
    }
}

/// The first entry has the number 1. One that was put before it is not passed over.
#[tokio::test]
async fn an_entry_before_the_first_one_is_found() {
    let demo = practice().await;
    smuggle(&demo, json!({ "seq": 0 })).await;
    let auditor = demo.signed_in_as("auditor");
    let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
    assert_eq!((found.valid, found.checked), (false, 0));
    assert_eq!(found.broken_at_seq.as_deref(), Some("0"));
    assert_eq!(found.reason.as_deref(), Some("seq-not-contiguous"));
}

/// What is wrong after the last entry that was checked has not been seen, and neither the answer nor the
/// trail says that it was.
#[tokio::test]
async fn a_check_that_does_not_reach_the_end_says_so() {
    let there = entries(&practice().await).await;
    for (most, complete) in [(there - 1, false), (there, false), (there + 1, true)] {
        let demo = checking(there - 2, most).await;
        let auditor = demo.signed_in_as("auditor");
        let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
        let checked = most.min(there);
        assert_eq!((found.valid, found.complete), (true, complete), "{most}");
        assert_eq!(found.checked, checked);
        assert_eq!(found.tail_seq, Some(checked.to_string()));
        let noted = only_entry_since(&demo, there).await.metadata.unwrap();
        assert_eq!(noted["complete"], json!(complete));
    }
}

/// A practice has a million entries within a year, and those after them are the ones of these days.
#[tokio::test]
async fn a_check_goes_on_where_the_last_one_has_ended() {
    let there = entries(&practice().await).await;
    let demo = checking(3, there - 2).await;
    let auditor = demo.signed_in_as("auditor");
    let check = async |after: &VerificationAnswer| -> VerificationAnswer {
        let (seq, hash) = (&after.tail_seq, &after.tail_hash);
        let address = format!(
            "{}?afterSeq={}&afterHash={}",
            path::VERIFICATION,
            seq.as_ref().unwrap(),
            hash.as_ref().unwrap()
        );
        told(&auditor.get(&address).await, 200)
    };
    let first: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
    assert_eq!((first.checked, first.complete), (there - 2, false));
    let second = check(&first).await;
    // The two that were left, and the one about the first check.
    assert_eq!((second.valid, second.complete), (true, true));
    assert_eq!(second.checked, 3);
    assert_eq!(second.tail_seq, Some((there + 1).to_string()));
    let noted = demo.trail().await.unwrap().pop().unwrap();
    assert_eq!(noted.metadata.unwrap()["afterSeq"], json!(first.tail_seq));

    // Another entry has its number, or none has.
    let at = |found: &VerificationAnswer| (found.broken_at_seq.clone(), found.reason.clone());
    let another = VerificationAnswer {
        tail_hash: Some("0".repeat(64)),
        ..first.clone()
    };
    let found = check(&another).await;
    assert_eq!(
        (found.valid, found.complete, found.checked),
        (false, false, 0)
    );
    assert_eq!(
        at(&found),
        (first.tail_seq.clone(), Some("hash-mismatch".to_owned()))
    );
    let gone = VerificationAnswer {
        tail_seq: Some("1000000".to_owned()),
        ..first.clone()
    };
    let found = check(&gone).await;
    assert_eq!((found.valid, found.checked), (false, 0));
    assert_eq!(
        at(&found),
        (gone.tail_seq, Some("seq-not-contiguous".to_owned()))
    );

    // It has its number and its hash, and does not say what it said when that hash was made.
    let changed = smuggle(&demo, json!({})).await;
    let changed = VerificationAnswer {
        tail_seq: Some(changed.seq.to_string()),
        tail_hash: Some(changed.hash),
        ..first
    };
    let found = check(&changed).await;
    assert_eq!((found.valid, found.checked), (false, 0));
    assert_eq!(
        at(&found),
        (changed.tail_seq, Some("hash-mismatch".to_owned()))
    );
}

#[tokio::test]
async fn where_a_check_goes_on_takes_a_number_and_its_hash() {
    let demo = practice().await;
    let auditor = demo.signed_in_as("auditor");
    let hash = "0".repeat(64);
    for (given, missing) in [
        ("afterSeq=1".to_owned(), "afterHash"),
        (format!("afterHash={hash}"), "afterSeq"),
    ] {
        let address = format!("{}?{given}", path::VERIFICATION);
        let expected = [
            "`afterSeq` and `afterHash` are given together or not at all.".to_owned(),
            format!("{missing}: is missing"),
        ];
        assert_eq!(refused(&auditor.get(&address).await, 422), expected);
    }
}

/// A practice has so many entries within days, and what is changed after them has to be found as well.
#[tokio::test]
async fn an_entry_after_ten_thousand_others_is_checked_like_the_first() {
    let demo = practice().await;
    let there = entries(&demo).await;
    let entry = Entry {
        actor_type: "user".to_owned(),
        actor_id: Uuid::now_v7().to_string(),
        actor_display: None,
        action: "patient.updated".to_owned(),
        target_type: "Patient".to_owned(),
        target_id: None,
        patient_id: None,
        encounter_id: None,
        facility_id: None,
        purpose_of_use: None,
        breakglass: false,
        outcome: Outcome::Success,
        source_ip: None,
        user_agent: None,
        metadata: None,
    };
    let practice = demo.open().await.unwrap();
    for _ in 0..40 {
        practice.record(iter::repeat_n(&entry, 250)).await.unwrap();
    }
    practice.commit().await.unwrap();
    let wrong = smuggle(&demo, json!({})).await;
    let auditor = demo.signed_in_as("auditor");
    let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
    assert_eq!((found.valid, found.checked), (false, there + 10_000));
    assert_eq!(found.broken_at_seq, Some(wrong.seq.to_string()));
}

/// Somebody has taken the last number there is, so nothing can be added any more. That is no reason to
/// keep the finding from whoever asked, and the answer says that there is no trace of it.
#[tokio::test]
async fn a_finding_is_told_even_when_it_cannot_be_written_down() {
    let demo = practice().await;
    smuggle(&demo, json!({ "seq": i64::MAX })).await;
    let before = entries(&demo).await;
    let auditor = demo.signed_in_as("auditor");
    let found: VerificationAnswer = told(&auditor.get(path::VERIFICATION).await, 200);
    assert_eq!((found.valid, found.recorded), (false, false));
    assert_eq!(found.broken_at_seq, Some(i64::MAX.to_string()));
    assert_eq!(entries(&demo).await, before);
    let is_told = |line: &String| line.contains("nobody could write down");
    assert!(demo.log().iter().any(is_told), "{:?}", demo.log());
}

/// Everything that is ever written here comes from whatever it is about.
#[tokio::test]
async fn nothing_is_added_to_the_trail_or_taken_from_it() {
    let demo = practice().await;
    let admin = demo.signed_in_as("admin");
    let entry = demo.trail().await.unwrap().pop().unwrap();
    let address = path::audit_event(entry.id);
    for answer in [
        admin
            .post(path::AUDIT, &json!({ "action": "role.created" }))
            .await,
        admin
            .patch(&address, &json!({ "action": "role.created" }))
            .await,
        admin.post(path::VERIFICATION, &json!({})).await,
    ] {
        assert!([404, 405].contains(&answer.status), "{answer}");
    }
}
