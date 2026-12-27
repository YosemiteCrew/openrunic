//! Threads, what is written in them, and who is said to have written it.

use openrunic_api_core::{Kind, Page};
use openrunic_api_inbox::{
    messages::{MessageAnswer, ThreadAnswer},
    path,
};
use openrunic_database::tables::inbox::{Message, MessageThread};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    confined_to, entries, filled, finds, in_the_portal, just, listed, message, noted, practice,
    program, refused, row, rows, sorts, testina, text, thread, told, with, wrong,
};

#[tokio::test]
async fn a_list_finds_what_was_asked_for_and_sorts_it() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    for except in [
        json!({ "kind": "CARE_TEAM", "patientId": testina, "subject": "Discharge" }),
        json!({ "subject": "Rota", "lastMessageAt": "2026-08-16T10:00:00.000Z" }),
        json!({ "subject": "Archive", "closedAt": "2026-08-16T10:00:00.000Z" }),
    ] {
        thread(&demo, except).await;
    }
    let rows = rows::<MessageThread>(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let list = path::THREADS;
    for (parameter, value) in [
        ("kind", "CARE_TEAM".to_owned()),
        ("patientId", testina.to_string()),
    ] {
        let question = format!("{list}?{parameter}={value}");
        finds(&clinician, &question, &rows, |row| row[parameter] == *value).await;
    }
    let open = |row: &Value| row["closedAt"].is_null();
    finds(&clinician, &format!("{list}?open=true"), &rows, open).await;
    finds(&clinician, &format!("{list}?open=false"), &rows, |row| {
        !open(row)
    })
    .await;

    for column in ["lastMessageAt", "subject", "createdAt"] {
        sorts(&clinician, list, column, &rows, text(column)).await;
    }
    let usual = listed(&clinician.get(list).await);
    let quiet_first = format!("{list}?sort=lastMessageAt&order=asc");
    assert_eq!(usual, listed(&clinician.get(&quiet_first).await));
}

#[tokio::test]
async fn a_new_thread_is_among_the_staff_unless_something_else_is_said() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let new = json!({ "subject": "Rota for the long weekend" });
    let answer = clinician.post(path::THREADS, &new).await;
    let made: ThreadAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::thread(made.id));
    let usual = json!({
        "id": made.id,
        "kind": "STAFF",
        "createdAt": made.created_at,
        "updatedAt": made.updated_at,
    });
    assert_eq!(filled(&made), with(new, usual));

    let testina = testina(&demo).await;
    let new = json!({ "kind": "PATIENT", "patientId": testina, "subject": "Your inhaler" });
    let made: ThreadAnswer = told(&clinician.post(path::THREADS, &new).await, 201);
    let marks = json!({
        "id": made.id,
        "createdAt": made.created_at,
        "updatedAt": made.updated_at,
    });
    assert_eq!(filled(&made), with(new, marks));
    let read = clinician.get(&path::thread(made.id)).await;
    assert_eq!(told::<ThreadAnswer>(&read, 200), made);
    let entry = json!({
        "table": "MessageThread",
        "id": made.id,
        "chart": testina,
        "visit": null,
        "by": clinician.user,
        "noted": {
            "kind": "PATIENT",
            "fields": ["kind", "patientId", "subject", "lastMessageAt", "closedAt"],
        },
    });
    assert_eq!(noted(&demo, "messageThread.created").await, entry);

    for (new, expected) in [
        // The portal would never find it again.
        (
            json!({ "kind": "PATIENT", "subject": "Your inhaler" }),
            "patientId: a patient thread must name the chart it belongs to",
        ),
        (
            json!({}),
            "subject: Invalid input: expected string, received undefined",
        ),
        (
            json!({ "subject": "" }),
            "subject: Too small: expected string to have >=1 characters",
        ),
        (
            json!({ "subject": "s".repeat(257) }),
            "subject: Too big: expected string to have <=256 characters",
        ),
    ] {
        assert_eq!(
            wrong(&clinician.post(path::THREADS, &new).await),
            [expected]
        );
    }
}

#[tokio::test]
async fn a_thread_can_change_its_subject_and_not_its_chart() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let testina = testina(&demo).await;
    let hers = thread(&demo, json!({ "patientId": testina })).await;
    let address = path::thread(hers.id);
    let mut expected = filled(&ThreadAnswer::from(hers.clone()));
    for change in [
        json!({ "kind": "PATIENT", "subject": "Your inhaler" }),
        json!({ "subject": "Your new inhaler" }),
        json!({ "kind": "CARE_TEAM" }),
    ] {
        let changed: ThreadAnswer = told(&clinician.patch(&address, &change).await, 200);
        let marks = json!({ "updatedAt": changed.updated_at });
        expected = with(with(expected, change), marks);
        assert_eq!(filled(&changed), expected);
    }
    let entry = json!({
        "table": "MessageThread",
        "id": hers.id,
        "chart": testina,
        "visit": null,
        "by": clinician.user,
        "noted": { "kind": "CARE_TEAM", "fields": ["kind"] },
    });
    assert_eq!(noted(&demo, "messageThread.updated").await, entry);

    for (change, expected) in [
        (json!({}), ": the patch must change at least one field"),
        (
            json!({ "kind": "PATIENT", "patientId": testina }),
            ": Unrecognized key: \"patientId\"",
        ),
    ] {
        assert_eq!(wrong(&clinician.patch(&address, &change).await), [expected]);
    }
}

#[tokio::test]
async fn a_thread_without_a_chart_never_becomes_a_patients() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let staff = thread(&demo, json!({})).await;
    let address = path::thread(staff.id);
    let answer = clinician
        .patch(&address, &json!({ "kind": "PATIENT", "subject": "Mine" }))
        .await;
    let expected = "A patient thread must name the chart it belongs to.";
    assert_eq!(refused(&answer, 422), expected);
    let expected = "kind: this thread names no chart, and a patch cannot supply one: create a \
        patient thread instead";
    assert_eq!(wrong(&answer), [expected]);
    assert_eq!(row::<MessageThread>(&demo, staff.id).await, staff);
    let of_the_team = clinician
        .patch(&address, &json!({ "kind": "CARE_TEAM" }))
        .await;
    assert_eq!(of_the_team.status, 200, "{of_the_team}");
}

#[tokio::test]
async fn a_message_that_was_overtaken_does_not_set_its_thread_back() {
    let demo = practice().await;
    // Somebody else's arrived later and was written down first.
    let later = json!({ "lastMessageAt": "2999-01-01T00:00:00.000Z" });
    let talk = thread(&demo, later).await;
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician
        .post(&path::messages(talk.id), &json!({ "body": "Noted." }))
        .await;
    told::<MessageAnswer>(&answer, 201);
    let after = row::<MessageThread>(&demo, talk.id).await;
    assert_eq!(after.last_message_at, talk.last_message_at);
}

#[tokio::test]
async fn a_thread_is_closed_once_and_takes_no_message_after_that() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let open = thread(&demo, json!({ "patientId": testina(&demo).await })).await;
    let before = Instant::now();
    let closed: ThreadAnswer = told(&just(&clinician, &path::close_thread(open.id)).await, 200);
    assert!((before..=Instant::now()).contains(&closed.closed_at.unwrap()));
    let done = json!({ "closedAt": closed.closed_at, "updatedAt": closed.updated_at });
    assert_eq!(
        filled(&closed),
        with(filled(&ThreadAnswer::from(open)), done)
    );
    let entry = noted(&demo, "messageThread.updated").await;
    assert_eq!(
        entry["noted"],
        json!({ "kind": "STAFF", "fields": ["closedAt"] })
    );

    let again = just(&clinician, &path::close_thread(closed.id)).await;
    assert_eq!(refused(&again, 409), "That thread is already closed.");
    assert_eq!(again.problem().unwrap().kind, Kind::Conflict);
    let late = clinician
        .post(&path::messages(closed.id), &json!({ "body": "One more" }))
        .await;
    let expected = "That thread is closed, so it cannot take another message.";
    assert_eq!(refused(&late, 409), expected);
    let messages = clinician.get(&path::messages(closed.id)).await;
    assert!(listed(&messages).is_empty());
    let now = row::<MessageThread>(&demo, closed.id).await;
    assert_eq!(ThreadAnswer::from(now), closed);
    // What it is about can still be put right, for whoever looks for it in the archive.
    let renamed = clinician
        .patch(&path::thread(closed.id), &json!({ "subject": "Rota" }))
        .await;
    assert_eq!(renamed.status, 200, "{renamed}");
}

#[tokio::test]
async fn a_conversation_is_read_from_its_beginning() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let (here, there) = (
        thread(&demo, json!({})).await,
        thread(&demo, json!({})).await,
    );
    // They were not recorded in the order in which they were sent.
    let mut sent = Vec::new();
    for at in [
        "2026-08-16T10:02:00.000Z",
        "2026-08-16T10:00:00.000Z",
        "2026-08-16T10:01:00.000Z",
    ] {
        sent.push(message(&demo, &here, json!({ "sentAt": at })).await.id);
        message(&demo, &there, json!({ "sentAt": at })).await;
    }
    let [last, first, second] = sent[..] else {
        unreachable!()
    };
    let list = path::messages(here.id);
    let page: Page<MessageAnswer> = told(&clinician.get(&list).await, 200);
    let ids: Vec<_> = page.iter().map(|message| message.id).collect();
    assert_eq!(ids, [first, second, last]);
    assert_eq!(page.page.total, 3);
    for (question, expected) in [
        ("sort=sentAt&order=desc", [last, second, first].to_vec()),
        ("sort=createdAt", sent.clone()),
        ("sort=createdAt&order=desc&pageSize=1", vec![second]),
    ] {
        let found = clinician.get(&format!("{list}?{question}")).await;
        assert_eq!(listed(&found), expected, "{question}");
    }
}

#[tokio::test]
async fn a_message_says_who_sent_it_whatever_they_say_themselves() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let hers = thread(&demo, json!({ "kind": "PATIENT", "patientId": testina })).await;
    let staff = thread(&demo, json!({})).await;
    let clinician = demo.signed_in_as("clinician");
    let hello = json!({ "body": "Good morning.\n\n\"Quoted\", with an \u{e9}." });
    for (person, thread, sender) in [
        (
            &clinician,
            &hers,
            json!({ "senderType": "USER", "senderUserId": clinician.user }),
        ),
        (
            &in_the_portal(&demo, testina),
            &hers,
            json!({ "senderType": "PATIENT", "senderPatientId": testina }),
        ),
        (&program(&demo), &staff, json!({ "senderType": "SYSTEM" })),
    ] {
        let before = Instant::now();
        let answer = person.post(&path::messages(thread.id), &hello).await;
        let sent: MessageAnswer = told(&answer, 201);
        // A message has no address of its own. It is found where the others of its thread are.
        assert_eq!(answer.header("location"), path::messages(thread.id));
        assert!((before..=Instant::now()).contains(&sent.sent_at));
        let marks = json!({
            "id": sent.id,
            "threadId": thread.id,
            "patientId": thread.patient_id,
            "sentAt": sent.sent_at,
            "createdAt": sent.created_at,
            "updatedAt": sent.updated_at,
        });
        let expected = with(with(hello.clone(), sender), marks);
        assert_eq!(filled(&sent), filled(&expected));
        let written = row::<MessageThread>(&demo, thread.id).await;
        assert_eq!(written.last_message_at, Some(sent.sent_at));

        let entry = json!({
            "table": "Message",
            "id": sent.id,
            "chart": thread.patient_id,
            "visit": null,
            "by": person.user,
            "noted": {
                "fields": [
                    "threadId", "patientId", "senderType", "senderUserId", "senderPatientId",
                    "body", "sentAt", "readAt",
                ],
            },
        });
        assert_eq!(noted(&demo, "message.created").await, entry);
        let entry = noted(&demo, "messageThread.updated").await;
        assert_eq!(
            entry["noted"],
            json!({ "kind": thread.kind, "fields": ["lastMessageAt"] })
        );
    }

    let before = rows::<Message>(&demo).await;
    for (body, expected) in [
        (
            json!({ "body": "" }),
            "body: Too small: expected string to have >=1 characters",
        ),
        (
            json!({ "body": "b".repeat(20_001) }),
            "body: Too big: expected string to have <=20000 characters",
        ),
        (
            json!({ "body": "Hello", "senderUserId": clinician.user }),
            ": Unrecognized key: \"senderUserId\"",
        ),
    ] {
        let answer = clinician.post(&path::messages(hers.id), &body).await;
        assert_eq!(wrong(&answer), [expected]);
    }
    let nothing = just(&clinician, &path::messages(hers.id)).await;
    assert_eq!(
        wrong(&nothing),
        ["body: Invalid input: expected string, received undefined"]
    );
    // Whoever has a token for one chart only does nothing in the name of the staff, here as everywhere.
    let answer = confined_to(&demo, testina)
        .post(&path::messages(hers.id), &hello)
        .await;
    assert_eq!(
        refused(&answer, 403),
        "This has to be done by a member of staff."
    );
    assert_eq!(rows::<Message>(&demo).await, before);
}

#[tokio::test]
async fn a_message_is_read_for_the_first_time_only_once() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let hers = thread(&demo, json!({ "patientId": testina(&demo).await })).await;
    let unread = message(&demo, &hers, json!({})).await;
    let address = path::read_message(unread.id);
    let before = Instant::now();
    let read: MessageAnswer = told(&just(&clinician, &address).await, 200);
    assert!((before..=Instant::now()).contains(&read.read_at.unwrap()));
    let done = json!({ "readAt": read.read_at, "updatedAt": read.updated_at });
    assert_eq!(
        filled(&read),
        with(filled(&MessageAnswer::from(unread)), done)
    );
    let entry = noted(&demo, "message.updated").await;
    assert_eq!(entry["noted"], json!({ "fields": ["readAt"] }));

    let again: MessageAnswer = told(&just(&clinician, &address).await, 200);
    assert_eq!(again, read);
    assert_eq!(entries(&demo, "message.updated").await.len(), 1);
    let answer = clinician
        .post(&address, &json!({ "readAt": read.read_at }))
        .await;
    assert_eq!(wrong(&answer), [": Unrecognized key: \"readAt\""]);
    let unknown = just(&clinician, &path::read_message(Uuid::now_v7())).await;
    assert_eq!(refused(&unknown, 404), "No such message.");
}
