//! The audit log: that it can be followed, and that no change to it goes unseen.

use openrunic_database::{
    Filter, Order,
    audit::{Broken, Entry, GENESIS, Outcome, Reason, Tail, hash, verify},
    tables::{records::AuditEvent, registration::Patient},
    testing::APPLICATION,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio_postgres::error::SqlState;
use uuid::{Uuid, uuid};

use crate::support::{Opened, ask_within, connect, new_patient};

/// An entry as earlier releases wrote it, whose hash was worked out by one of them.
fn viewed() -> AuditEvent {
    let at: Instant = "2026-08-13T09:00:00.000Z".parse().unwrap();
    AuditEvent {
        id: Uuid::nil(),
        tenant_id: uuid!("01920000-0000-7000-8000-0000000000aa"),
        seq: 1,
        occurred_at: at,
        actor_type: "user".to_owned(),
        actor_id: "01920000-0000-7000-8000-0000000000bb".to_owned(),
        actor_display: None,
        action: "patient.record.viewed".to_owned(),
        target_type: "Patient".to_owned(),
        target_id: Some("01920000-0000-7000-8000-0000000000cc".to_owned()),
        patient_id: None,
        encounter_id: None,
        facility_id: None,
        purpose_of_use: None,
        breakglass: false,
        outcome: "success".to_owned(),
        source_ip: None,
        user_agent: None,
        metadata: None,
        prev_hash: GENESIS.to_owned(),
        hash: "0ce0d1fa42872d3d40dc38335bfa7783a4c75fb6d264055566d12614cd7393ab".to_owned(),
        created_at: at,
        updated_at: at,
    }
}

/// The one after it, with something in every field and names that are hard to put in order.
fn refused() -> AuditEvent {
    let metadata = r#"{"b":[{"y":1,"x":2.50}],"a":{"d":null,"c":true},"10":1,"9":2,"01":3,
        "4294967294":4,"4294967295":5,"-1":6,"😀":7,"｡":8,"é":"\u0001\u007f\/",
        "__proto__":{"z":1e21,"m":1e-7,"n":-0.0,"o":0.1},"":[]}"#;
    AuditEvent {
        seq: 2,
        occurred_at: "2026-08-13T09:00:01.250Z".parse().unwrap(),
        actor_display: Some("Testina \"T\" Clinicienne".to_owned()),
        patient_id: Some(uuid!("01920000-0000-7000-8000-000000000001")),
        encounter_id: Some(uuid!("01920000-0000-7000-8000-000000000002")),
        facility_id: Some(uuid!("01920000-0000-7000-8000-000000000003")),
        purpose_of_use: Some("TREAT".to_owned()),
        breakglass: true,
        outcome: "failure".to_owned(),
        source_ip: Some("192.0.2.1".to_owned()),
        user_agent: Some("curl/8\t\u{2028}".to_owned()),
        metadata: Some(serde_json::from_str(metadata).unwrap()),
        prev_hash: viewed().hash,
        hash: "12aa764cf5126cc17c216834e898b806018434dc73e5933305fc129b27ed80af".to_owned(),
        ..viewed()
    }
}

/// So many entries that follow from each other.
fn log(length: i64) -> Vec<AuditEvent> {
    let mut entries: Vec<AuditEvent> = Vec::new();
    for seq in 1..=length {
        let mut entry = AuditEvent {
            seq,
            action: format!("patient.record.viewed.{seq}"),
            prev_hash: entries
                .last()
                .map_or(GENESIS.to_owned(), |last| last.hash.clone()),
            ..viewed()
        };
        entry.hash = hash(&entry);
        entries.push(entry);
    }
    entries
}

fn broken(checked: usize, at_seq: i64, reason: Reason) -> Result<Option<Tail>, Broken> {
    Err(Broken {
        checked,
        at_seq,
        reason,
    })
}

#[test]
fn an_entry_of_an_earlier_release_still_has_the_hash_it_was_given() {
    assert_eq!(hash(&viewed()), viewed().hash);
    assert_eq!(hash(&refused()), refused().hash);
    // The first number that is not the same when it goes through a floating-point one.
    let far = AuditEvent {
        seq: 9_007_199_254_740_993,
        ..viewed()
    };
    assert_eq!(
        hash(&far),
        "c5e2d0ef515a71394271b9f87624914881b9b1b691a86d73f0eb4ce1d5908bdc"
    );
    let tail = Tail {
        seq: 2,
        hash: refused().hash,
    };
    assert_eq!(verify(&[viewed(), refused()], None), Ok(Some(tail)));
}

#[test]
fn everything_an_entry_says_is_in_its_hash() {
    let id = Some(Uuid::max());
    let text = || Some("something else".to_owned());
    type Change = (
        &'static str,
        fn(&mut AuditEvent, Option<Uuid>, Option<String>),
    );
    let changes: [Change; 19] = [
        ("tenant_id", |entry, id, _| entry.tenant_id = id.unwrap()),
        ("seq", |entry, _, _| entry.seq = 2),
        ("occurred_at", |entry, _, _| {
            entry.occurred_at = "2026-08-13T09:00:00.001Z".parse().unwrap();
        }),
        ("actor_type", |entry, _, text| {
            entry.actor_type = text.unwrap()
        }),
        ("actor_id", |entry, _, text| entry.actor_id = text.unwrap()),
        ("actor_display", |entry, _, text| entry.actor_display = text),
        ("action", |entry, _, text| entry.action = text.unwrap()),
        ("target_type", |entry, _, text| {
            entry.target_type = text.unwrap()
        }),
        ("target_id", |entry, _, text| entry.target_id = text),
        ("patient_id", |entry, id, _| entry.patient_id = id),
        ("encounter_id", |entry, id, _| entry.encounter_id = id),
        ("facility_id", |entry, id, _| entry.facility_id = id),
        ("purpose_of_use", |entry, _, text| {
            entry.purpose_of_use = text
        }),
        ("breakglass", |entry, _, _| entry.breakglass = true),
        ("outcome", |entry, _, text| entry.outcome = text.unwrap()),
        ("source_ip", |entry, _, text| entry.source_ip = text),
        ("user_agent", |entry, _, text| entry.user_agent = text),
        ("metadata", |entry, _, _| entry.metadata = Some(json!({}))),
        ("prev_hash", |entry, _, _| entry.prev_hash = "a".repeat(64)),
    ];
    for (field, change) in changes {
        let mut entry = viewed();
        change(&mut entry, id, text());
        assert_ne!(hash(&entry), viewed().hash, "{field}");
    }
}

#[test]
fn how_an_entry_is_stored_is_not() {
    let entry = AuditEvent {
        id: Uuid::max(),
        created_at: "2030-01-01T00:00:00.000Z".parse().unwrap(),
        updated_at: "2030-01-01T00:00:00.000Z".parse().unwrap(),
        hash: String::new(),
        ..viewed()
    };
    assert_eq!(hash(&entry), viewed().hash);
}

#[test]
fn metadata_means_the_same_in_any_order() {
    let with = |metadata: Value| {
        hash(&AuditEvent {
            metadata: Some(metadata),
            ..viewed()
        })
    };
    let one = with(json!({ "a": 1, "b": [{ "y": 1, "x": 2 }], "10": {}, "9": {} }));
    let same = with(json!({ "9": {}, "b": [{ "x": 2, "y": 1 }], "10": {}, "a": 1 }));
    assert_eq!(one, same);
    // The order of a list says something.
    assert_ne!(with(json!([1, 2])), with(json!([2, 1])));
}

#[test]
fn a_log_that_was_left_alone_is_good() {
    assert_eq!(verify(&[], None), Ok(None));
    let entries = log(5);
    let tail = |seq: i64| {
        let entry = &entries[usize::try_from(seq).unwrap() - 1];
        Some(Tail {
            seq,
            hash: entry.hash.clone(),
        })
    };
    assert_eq!(verify(&entries, None), Ok(tail(5)));
    // A part of it is good when it carries on from what is known.
    assert_eq!(verify(&entries[2..], tail(2)), Ok(tail(5)));
    assert_eq!(verify(&[], tail(2)), Ok(tail(2)));
    assert_eq!(
        verify(&entries[2..], None),
        broken(0, 3, Reason::SeqNotContiguous)
    );
    // Nothing comes after the largest number.
    let last = tail(1).map(|tail| Tail {
        seq: i64::MAX,
        ..tail
    });
    assert_eq!(
        verify(&entries, last),
        broken(0, 1, Reason::SeqNotContiguous)
    );
}

#[test]
fn a_log_that_was_touched_is_not() {
    let mut gone = log(5);
    gone.remove(2);
    assert_eq!(verify(&gone, None), broken(2, 4, Reason::SeqNotContiguous));

    let mut twice = log(3);
    twice.insert(1, twice[0].clone());
    assert_eq!(verify(&twice, None), broken(1, 1, Reason::SeqNotContiguous));

    let mut edited = log(6);
    edited[1].action = "patient.record.exported".to_owned();
    edited[4].outcome = "failure".to_owned();
    // The first of them is the one to look at.
    assert_eq!(verify(&edited, None), broken(1, 2, Reason::HashMismatch));

    // Working out a new hash for it only moves the break.
    edited[1].hash = hash(&edited[1]);
    assert_eq!(
        verify(&edited, None),
        broken(2, 3, Reason::PrevHashMismatch)
    );

    let mut from_another = log(3);
    from_another[1].tenant_id = Uuid::max();
    assert_eq!(
        verify(&from_another, None),
        broken(1, 2, Reason::TenantMismatch)
    );
}

#[test]
fn a_reason_is_published_by_name() {
    let reasons = [
        Reason::TenantMismatch,
        Reason::SeqNotContiguous,
        Reason::PrevHashMismatch,
        Reason::HashMismatch,
    ];
    let names = [
        "tenant-mismatch",
        "seq-not-contiguous",
        "prev-hash-mismatch",
        "hash-mismatch",
    ];
    assert_eq!(json!(reasons), json!(names));
}

pub fn registered(patient: &Patient) -> Entry {
    Entry {
        actor_type: "user".to_owned(),
        actor_id: "user-42".to_owned(),
        actor_display: Some("Testy Readerson".to_owned()),
        action: "patient.created".to_owned(),
        target_type: "Patient".to_owned(),
        target_id: Some(patient.id.to_string()),
        patient_id: Some(patient.id),
        encounter_id: None,
        facility_id: None,
        purpose_of_use: Some("TREAT".to_owned()),
        breakglass: false,
        outcome: Outcome::Success,
        source_ip: Some("192.0.2.1".to_owned()),
        user_agent: None,
        metadata: json!({ "b": 30.0, "a": 1e21, "10": 0.1, "9": "é" })
            .as_object()
            .cloned(),
    }
}

async fn whole_log(opened: &Opened) -> Vec<AuditEvent> {
    let rising = [Order::Rising("seq")];
    opened
        .open()
        .await
        .list(&Filter::default(), &rising, 0..999)
        .await
        .unwrap()
}

#[tokio::test]
async fn an_entry_is_added_after_the_last_one() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let mut entry = registered(&opened.patient);
    let first = open.record([&entry]).await.unwrap().remove(0);
    entry.outcome = Outcome::Failure;
    let second = open.record([&entry]).await.unwrap().remove(0);
    open.commit().await.unwrap();

    assert_eq!((first.seq, first.prev_hash.as_str()), (1, GENESIS));
    assert_eq!(
        (second.seq, second.prev_hash.as_str()),
        (2, first.hash.as_str())
    );
    assert_eq!(
        (first.outcome.as_str(), second.outcome.as_str()),
        ("success", "failure")
    );
    let entries = whole_log(&opened).await;
    // What is read back is what was hashed, down to the numbers in the metadata.
    let tail = Tail {
        seq: 2,
        hash: second.hash.clone(),
    };
    assert_eq!(verify(&entries, None), Ok(Some(tail)));
    assert_eq!(entries, [first, second]);
}

#[tokio::test]
async fn several_entries_are_added_in_the_order_they_are_given_in() {
    let opened = Opened::new().await;
    let actions = ["patient.registered", "coverage.created", "patient.updated"];
    let entries = actions.map(|action| Entry {
        action: action.to_owned(),
        ..registered(&opened.patient)
    });
    let open = opened.open().await;
    assert_eq!(open.record([]).await.unwrap(), []);
    let first = open.record(&entries[..1]).await.unwrap();
    let others = open.record(&entries[1..]).await.unwrap();
    open.commit().await.unwrap();

    let log = whole_log(&opened).await;
    assert_eq!(log, [first, others].concat());
    assert_eq!(verify(&log, None).unwrap().unwrap().seq, 3);
    let written: Vec<_> = log.iter().map(|event| event.action.as_str()).collect();
    assert_eq!(written, actions);
}

#[tokio::test]
async fn an_entry_is_kept_with_what_it_is_about_or_not_at_all() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    let patient: Patient = open.insert(&new_patient("OR-2")).await.unwrap();
    open.record([&registered(&patient)]).await.unwrap();
    drop(open);
    assert_eq!(whole_log(&opened).await, []);
}

#[tokio::test]
async fn entries_added_at_the_same_time_queue_up() {
    let opened = Opened::new().await;
    let entry = registered(&opened.patient);
    let add = async || {
        let open = opened.open().await;
        open.record([&entry]).await.unwrap();
        open.commit().await.unwrap();
    };
    // Not more than two at once, because the last one waits for all the others, and that has a limit.
    for _ in 0..10 {
        tokio::join!(add(), add());
    }
    let entries = whole_log(&opened).await;
    assert_eq!(entries.len(), 20);
    assert_eq!(verify(&entries, None).unwrap().unwrap().seq, 20);
}

#[tokio::test]
async fn one_practice_does_not_wait_for_the_log_of_another() {
    let (one, other) = (Opened::new().await, Opened::new().await);
    let busy = one.open().await;
    busy.record([&registered(&one.patient)]).await.unwrap();
    // The first one is not committed, so this would wait for it if they shared a queue.
    let open = other.open().await;
    let entries = open.record([&registered(&other.patient)]).await.unwrap();
    let entry = &entries[0];
    assert_eq!((entry.seq, entry.prev_hash.as_str()), (1, GENESIS));
}

#[tokio::test]
async fn the_application_cannot_change_an_entry() {
    let opened = Opened::new().await;
    let open = opened.open().await;
    open.record([&registered(&opened.patient)]).await.unwrap();
    open.commit().await.unwrap();
    let client = connect(APPLICATION).await;
    for sql in [
        r#"UPDATE "AuditEvent" SET "action" = 'nothing.happened'"#,
        r#"DELETE FROM "AuditEvent""#,
    ] {
        let refused = ask_within(&client, opened.id, sql).await.unwrap_err();
        assert_eq!(refused.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
    }
    assert_eq!(whole_log(&opened).await.len(), 1);
}
