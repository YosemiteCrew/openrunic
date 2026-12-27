//! The conversations of a patient with the practice.

use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    messages::{Author, MessageAnswer, NewReply, ThreadAnswer},
    path, routes,
};
use openrunic_database::{
    Filter,
    tables::inbox::{Message, MessageSenderType, MessageThread},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{add, complaints, patient, said, thread, trail_since};

/// Every message in somebody's chart.
async fn written(demo: &Demo, patient: Uuid) -> Vec<Message> {
    let theirs = Filter::default().is("patientId", patient);
    demo.rows(&theirs).await.unwrap()
}

#[tokio::test]
async fn a_patient_reads_their_conversations_with_the_practice() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let earlier = thread(&demo, id, "PATIENT", 10).await;
    let first = said(&demo, &earlier, true).await;
    let row = json!({
        "threadId": earlier.id,
        "senderType": "PATIENT",
        "senderPatientId": id,
        "body": "Thank you.",
    });
    let second: Message = add(&demo, id, row).await;
    let later = thread(&demo, id, "PATIENT", 5).await;
    said(&demo, &later, false).await;
    // What the staff write to each other about somebody is not for them.
    for kind in ["STAFF", "CARE_TEAM"] {
        let among_themselves = thread(&demo, id, kind, 1).await;
        said(&demo, &among_themselves, false).await;
    }
    let row = json!({
        "subject": "An old question",
        "kind": "PATIENT",
        "createdAt": "2026-01-02T03:04:05.678Z",
        "closedAt": "2026-01-03T03:04:05.678Z",
    });
    let closed: MessageThread = add(&demo, id, row).await;

    let threads: Vec<ThreadAnswer> = own.get(path::MESSAGES).await.json().unwrap();
    let mut ids: Vec<_> = threads.iter().map(|thread| thread.id).collect();
    // One without a message comes where the database puts what is not known.
    assert_eq!(ids.len(), 3);
    ids.retain(|id| *id != closed.id);
    assert_eq!(ids, [later.id, earlier.id]);
    let find = |id| threads.iter().find(|thread| thread.id == id).unwrap();
    let text = |text: &str| text.to_owned();
    assert_eq!(
        *find(earlier.id),
        ThreadAnswer {
            id: earlier.id,
            subject: text("Question about my results"),
            correspondent: None,
            last_message_at: earlier.last_message_at.unwrap(),
            unread: false,
            reply_supported: true,
            messages: vec![
                MessageAnswer {
                    id: first.id,
                    author: Author::CareTeam,
                    author_name: None,
                    sent_at: first.sent_at,
                    body: text("Your results are ready to discuss."),
                    unread: false,
                },
                MessageAnswer {
                    id: second.id,
                    author: Author::Patient,
                    author_name: Some(text("Exampla Newcomer")),
                    sent_at: second.sent_at,
                    body: text("Thank you."),
                    // Their own words are nothing to read for them, whether the practice has read them or not.
                    unread: false,
                },
            ],
        }
    );
    let later = find(later.id);
    assert_eq!((later.unread, later.messages[0].unread), (true, true));
    let closed = find(closed.id);
    assert_eq!((closed.reply_supported, closed.unread), (false, false));
    let began: Instant = "2026-01-02T03:04:05.678Z".parse().unwrap();
    assert_eq!(closed.last_message_at, began);
}

#[tokio::test]
async fn a_reply_is_from_whoever_has_signed_in_and_in_their_chart() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let thread = thread(&demo, id, "PATIENT", 5).await;
    let before = demo.trail().await.unwrap().len();
    let reply = NewReply {
        body: "\u{feff}  Please call me after 15:00.\n".to_owned(),
    };
    let answer = own.post(&path::replies(thread.id), &reply).await;
    assert_eq!((answer.status, answer.header("location")), (201, ""));
    let answer: MessageAnswer = answer.json().unwrap();
    assert_eq!(answer.author, Author::Patient);
    assert_eq!(answer.author_name.as_deref(), Some("Exampla Newcomer"));
    assert_eq!(answer.body, "Please call me after 15:00.");

    let [row] = &written(&demo, id).await[..] else {
        panic!("there is not one message");
    };
    assert_eq!((row.id, row.thread_id), (answer.id, thread.id));
    assert_eq!(row.sender_type, MessageSenderType::Patient);
    assert_eq!(
        (row.sender_patient_id, row.sender_user_id),
        (Some(id), None)
    );
    assert_eq!((&row.body, row.sent_at), (&answer.body, answer.sent_at));
    let this = Filter::default().is("id", thread.id);
    let moved = demo.rows::<MessageThread>(&this).await.unwrap();
    assert_eq!(moved[0].last_message_at, Some(answer.sent_at));

    let entries = trail_since(&demo, before).await;
    let told: Vec<_> = entries
        .iter()
        .map(|entry| (&*entry.action, &*entry.target_type, entry.patient_id))
        .collect();
    let expected = [
        ("chart.access", "Patient", Some(id)),
        ("message.created", "Message", Some(id)),
        ("messageThread.updated", "MessageThread", Some(id)),
        ("phi.read", "Request", Some(id)),
    ];
    assert_eq!(told, expected);
}

/// Of two who write at the same moment, the one who was first can have to wait for the other. The
/// conversation would otherwise move back behind one that is older.
#[tokio::test]
async fn an_answer_does_not_hide_that_something_later_was_said() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let thread = thread(&demo, id, "PATIENT", -5).await;
    let reply = NewReply {
        body: "Thank you.".to_owned(),
    };
    let answer = own.post(&path::replies(thread.id), &reply).await;
    let answer: MessageAnswer = answer.json().unwrap();
    assert!(Some(answer.sent_at) < thread.last_message_at);
    let this = Filter::default().is("id", thread.id);
    let after = demo.rows::<MessageThread>(&this).await.unwrap();
    assert_eq!(after[0].last_message_at, thread.last_message_at);
}

#[tokio::test]
async fn nobody_answers_a_conversation_that_is_not_theirs() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let (other, _) = patient(&demo).await;
    let others = thread(&demo, other, "PATIENT", 5).await.id;
    let about_them = thread(&demo, id, "STAFF", 5).await.id;
    let reply = NewReply {
        body: "Hello?".to_owned(),
    };
    for thread in [others, about_them, Uuid::now_v7()] {
        let answer = own.post(&path::replies(thread), &reply).await;
        assert_eq!(
            (answer.status, &*answer.problem().unwrap().detail),
            (404, "No such patient thread.")
        );
    }
    assert_eq!(written(&demo, id).await, []);
    assert_eq!(written(&demo, other).await, []);
}

#[tokio::test]
async fn a_conversation_that_is_closed_is_over() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let row = json!({
        "subject": "An old question",
        "kind": "PATIENT",
        "closedAt": "2026-01-03T03:04:05.678Z",
    });
    let closed: MessageThread = add(&demo, id, row).await;
    let reply = NewReply {
        body: "One more thing".to_owned(),
    };
    let answer = own.post(&path::replies(closed.id), &reply).await;
    assert_eq!(
        (answer.status, &*answer.problem().unwrap().detail),
        (409, "That patient thread is closed.")
    );
    assert_eq!(written(&demo, id).await, []);
}

#[tokio::test]
async fn a_reply_says_something() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let thread = thread(&demo, id, "PATIENT", 5).await;
    let address = path::replies(thread.id);
    let blank = "body: body must say something";
    let cases: [(Value, Option<&str>); 9] = [
        (json!({ "body": "" }), None),
        (json!({ "body": "Hello\u{0}" }), None),
        (json!({ "body": " \n\t\u{a0}\u{feff}" }), Some(blank)),
        (json!({ "body": "x".repeat(10_001) }), None),
        (json!({ "body": null }), None),
        (json!({ "body": 5 }), None),
        (json!({}), None),
        (json!({ "body": "Hello", "senderType": "USER" }), None),
        (
            json!({ "body": "Hello", "sentAt": "2020-01-01T00:00:00Z" }),
            None,
        ),
    ];
    for (body, expected) in cases {
        let answer = own.post(&address, &body).await;
        assert_eq!(answer.status, 422, "{body}");
        let complaints = complaints(&answer);
        assert_eq!(complaints.len(), 1, "{complaints:?}");
        if let Some(expected) = expected {
            assert_eq!(complaints, [expected]);
        }
    }
    assert_eq!(written(&demo, id).await, []);
    let longest = json!({ "body": "x".repeat(10_000) });
    assert_eq!(own.post(&address, &longest).await.status, 201);
}
