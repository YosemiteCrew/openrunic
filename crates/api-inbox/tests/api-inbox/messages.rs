//! Threads, what is written in them, and who is said to have written it.

use openrunic_api_core::{Kind, Page};
use openrunic_api_inbox::{
    messages::{MessageAnswer, ThreadAnswer},
    path,
};
use openrunic_database::{
    Filter,
    tables::inbox::{Message, MessageThread, Task, TaskStatus},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    confined_to, entries, filled, finds, in_the_portal, just, listed, message, noted, practice,
    program, refused, row, rows, sorts, task, testina, text, thread, told, with, wrong,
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

/// Whoever answers a message has done the task about it. A task that stayed open after its answer was sent would be answered
/// once more.
#[tokio::test]
async fn a_message_ends_the_task_that_it_answers_or_is_not_sent() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let hers = thread(&demo, json!({ "kind": "PATIENT", "patientId": testina })).await;
    let staff = thread(&demo, json!({})).await;
    let about =
        |thread: &MessageThread| json!({ "subjectType": "MessageThread", "subjectId": thread.id });
    let question = task(&demo, about(&hers)).await;
    let clinician = demo.signed_in_as("clinician");
    let answers = |task: Uuid| json!({ "body": "Finish the course, please.", "taskId": task });
    let there = path::messages(hers.id);
    let sent = clinician.post(&there, &answers(question.id)).await;
    let sent: MessageAnswer = told(&sent, 201);
    assert_eq!(
        row::<Message>(&demo, sent.id).await.body,
        "Finish the course, please."
    );
    let ended = row::<Task>(&demo, question.id).await;
    assert_eq!(ended.status, TaskStatus::Done);
    assert_eq!(ended.completed_by_id, Some(clinician.user));

    let before = rows::<Message>(&demo).await;
    // Somebody has answered it in the meantime.
    let again = clinician.post(&there, &answers(question.id)).await;
    assert_eq!(
        refused(&again, 409),
        "A task in DONE cannot move to DONE. It can move to: nothing."
    );
    let open = task(&demo, about(&hers)).await;
    let other = task(&demo, about(&staff)).await;
    let same_id = json!({ "subjectType": "Document", "subjectId": hers.id });
    let other_kind = task(&demo, same_id).await;
    for task in [&other, &other_kind] {
        let answer = clinician.post(&there, &answers(task.id)).await;
        assert_eq!(
            wrong(&answer),
            ["taskId: this task is not about this thread"]
        );
        assert_eq!(&row::<Task>(&demo, task.id).await, task);
    }
    let unknown = clinician.post(&there, &answers(Uuid::now_v7())).await;
    assert_eq!(refused(&unknown, 404), "No such task.");
    // The patient writes in the same thread, and has no say in what the staff still have to do.
    let patient = in_the_portal(&demo, testina);
    let answer = patient.post(&there, &answers(open.id)).await;
    assert_eq!(
        refused(&answer, 403),
        "This role does not hold the task.write permission."
    );
    assert_eq!(row::<Task>(&demo, open.id).await, open);
    assert_eq!(rows::<Message>(&demo).await, before);
}

/// A patient writes in the portal, and a program that they use can write here.
#[tokio::test]
async fn what_a_patient_writes_waits_in_the_inbox_and_what_the_staff_write_does_not() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let hers = json!({ "kind": "PATIENT", "patientId": testina, "subject": "Your inhaler" });
    let hers = thread(&demo, hers).await;
    let before = rows::<Task>(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let (there, hello) = (path::messages(hers.id), json!({ "body": "Good morning." }));
    told::<MessageAnswer>(&clinician.post(&there, &hello).await, 201);
    assert_eq!(rows::<Task>(&demo).await, before);

    let patient = in_the_portal(&demo, testina);
    for _ in 0..2 {
        told::<MessageAnswer>(&patient.post(&there, &hello).await, 201);
    }
    let about = Filter::default().is("subjectId", hers.id);
    let [item] = &demo.rows::<Task>(&about).await.unwrap()[..] else {
        panic!("there is not one item");
    };
    let what = (&*item.title, item.subject_type.as_deref(), item.patient_id);
    assert_eq!(what, ("Your inhaler", Some("MessageThread"), Some(testina)));
    assert_eq!(item.assignee_user_id, Some(clinician.user));
    // It is one that an answer ends.
    let answer = json!({ "body": "Twice a day.", "taskId": item.id });
    told::<MessageAnswer>(&clinician.post(&there, &answer).await, 201);
    assert_eq!(row::<Task>(&demo, item.id).await.status, TaskStatus::Done);
}

/// Whoever closes an item has read what was there when they looked at it, and nothing that came after that.
#[tokio::test]
async fn a_message_keeps_its_item_open_for_whoever_has_not_read_it() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let hers = thread(&demo, json!({ "kind": "PATIENT", "patientId": testina })).await;
    let (there, words) = (path::messages(hers.id), json!({ "body": "Good morning." }));
    let (patient, clinician) = (
        in_the_portal(&demo, testina),
        demo.signed_in_as("clinician"),
    );
    let item = async || {
        told::<MessageAnswer>(&patient.post(&there, &words).await, 201);
        let about = Filter::default().is("subjectId", hers.id);
        let mut items: Vec<Task> = demo.rows(&about).await.unwrap();
        assert_eq!(items.len(), 1);
        items.remove(0)
    };
    let (seen, waits) = (item().await, item().await);
    assert_eq!((waits.id, waits.status), (seen.id, TaskStatus::Open));
    // It is changed by the message, and the trail says so like that of every other change.
    let entry = noted(&demo, "task.updated").await;
    assert_eq!(entry["noted"], json!({ "type": "MESSAGE", "fields": [] }));
    let done = |task: &Task| {
        let step = path::complete_task(task.id);
        format!("{step}?unchangedSince={}", task.updated_at)
    };
    let late = clinician.post(&done(&seen), &json!({})).await;
    assert_eq!(late.status, 409, "{late}");
    assert_eq!(row::<Task>(&demo, waits.id).await, waits);
    let closed = clinician.post(&done(&waits), &json!({})).await;
    assert_eq!(closed.status, 200, "{closed}");
}

/// With the task that asks for an answer, the only sign of what was written since would be gone.
#[tokio::test]
async fn an_answer_is_not_sent_past_something_that_was_written_since_the_thread_was_read() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let hers = thread(&demo, json!({ "kind": "PATIENT", "patientId": testina })).await;
    let about = json!({ "subjectType": "MessageThread", "subjectId": hers.id });
    let question = task(&demo, about).await;
    let clinician = demo.signed_in_as("clinician");
    let there = path::messages(hers.id);
    let unless = |read: &ThreadAnswer| format!("{there}?unchangedSince={}", read.updated_at);
    let read = clinician.get(&path::thread(hers.id)).await;
    let read: ThreadAnswer = told(&read, 200);

    let more = json!({ "body": "Please wait, it has become worse." });
    let patient = in_the_portal(&demo, testina);
    told::<MessageAnswer>(&patient.post(&there, &more).await, 201);
    let before = rows::<Message>(&demo).await;
    let answer = json!({ "body": "That is nothing to worry about.", "taskId": question.id });
    let late = clinician.post(&unless(&read), &answer).await;
    assert_eq!(
        refused(&late, 409),
        "Somebody has written in this thread or changed it since it was read. Read it again first."
    );
    assert_eq!(rows::<Message>(&demo).await, before);
    assert_eq!(row::<Task>(&demo, question.id).await, question);

    let read = clinician.get(&path::thread(hers.id)).await;
    let sent = clinician.post(&unless(&told(&read, 200)), &answer).await;
    told::<MessageAnswer>(&sent, 201);
    assert_eq!(
        row::<Task>(&demo, question.id).await.status,
        TaskStatus::Done
    );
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
