//! The conversations of a patient with the practice.

use jiff::SignedDuration;
use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    messages::{Author, MessageAnswer, NewReply, ThreadAnswer},
    path, routes,
};
use openrunic_database::{
    Filter,
    tables::{
        Table,
        inbox::{
            Message, MessageSenderType, MessageThread, Task, TaskAssigneeType, TaskStatus, TaskType,
        },
        practice::{Facility, Role, RoleAssignment, User, UserFacility},
        records::BreakGlassGrant,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{add, book, complaints, moment, patient, said, thread, trail_since};

/// Every message in somebody's chart.
async fn written(demo: &Demo, patient: Uuid) -> Vec<Message> {
    let theirs = Filter::default().is("patientId", patient);
    demo.rows(&theirs).await.unwrap()
}

/// Everything about somebody that waits in the inbox of the practice, or has waited there.
async fn items(demo: &Demo, patient: Uuid) -> Vec<Task> {
    let theirs = Filter::default().is("patientId", patient);
    demo.rows(&theirs).await.unwrap()
}

/// Something that this member of the staff has said in a conversation, so many minutes ago.
async fn said_by(demo: &Demo, thread: &MessageThread, email: &str, minutes_ago: i64) -> Uuid {
    let user = demo.id_of::<User>("email", email).await.unwrap();
    let row = json!({
        "threadId": thread.id,
        "senderType": "USER",
        "senderUserId": user,
        "body": "Do you still take it every day?",
        "sentAt": moment(SignedDuration::from_mins(-minutes_ago)),
    });
    add::<Message>(demo, thread.patient_id.unwrap(), row).await;
    user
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
        ("task.created", "Task", Some(id)),
        ("phi.read", "Request", Some(id)),
    ];
    assert_eq!(told, expected);
    // The item is for the practice, and nobody has shown it to the patient.
    let shown = entries[4].metadata.as_ref().unwrap()["targets"].to_string();
    assert!(!shown.contains("Task"), "{shown}");
}

/// Nobody in the practice goes through every conversation to see whether somebody has written in it.
#[tokio::test]
async fn an_answer_waits_in_the_inbox_of_whoever_of_the_staff_wrote_last() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    book(&demo, id, SignedDuration::from_hours(-24), json!({})).await;
    let thread = thread(&demo, id, "PATIENT", 5).await;
    // They were not recorded in the order in which they were sent.
    let last = said_by(&demo, &thread, "p.nurseman@demo.invalid", 5).await;
    said_by(&demo, &thread, "a.okafor@demo.invalid", 90).await;
    let (address, reply) = (path::replies(thread.id), json!({ "body": "Yes, I do." }));
    assert_eq!(own.post(&address, &reply).await.status, 201);

    let [item] = &items(&demo, id).await[..] else {
        panic!("there is not one item");
    };
    assert_eq!(item.r#type, TaskType::Message);
    assert_eq!(item.subject_type.as_deref(), Some("MessageThread"));
    assert_eq!(item.subject_id, Some(thread.id));
    assert_eq!(item.title, "Question about my results");
    let whose = (item.assignee_type, item.assignee_user_id);
    assert_eq!(whose, (TaskAssigneeType::User, Some(last)));
    assert_eq!(item.assignee_team_key, None);
    // What was said is in the conversation, for whoever may read conversations. Nobody has given the item to
    // anybody, and nobody has said by when it will be answered.
    let more = (&item.description, item.assigned_by_id, item.due_at);
    assert_eq!(more, (&None, None, None));

    // As long as it waits, it is there for everything that is said in the conversation.
    for state in ["OPEN", "IN_PROGRESS", "ON_HOLD"] {
        becomes(&demo, item.id, state).await;
        assert_eq!(own.post(&address, &reply).await.status, 201);
        assert_eq!(items(&demo, id).await.len(), 1, "{state}");
    }
    let mut waited = 1;
    for state in ["DONE", "CANCELLED", "EXPIRED"] {
        let latest = items(&demo, id).await.pop().unwrap();
        becomes(&demo, latest.id, state).await;
        assert_eq!(own.post(&address, &reply).await.status, 201);
        waited += 1;
        assert_eq!(items(&demo, id).await.len(), waited, "{state}");
    }
}

/// Puts an item into this state.
async fn becomes(demo: &Demo, item: Uuid, status: &str) {
    changes::<Task>(demo, item, json!({ "status": status })).await;
}

/// Changes a row behind the back of the API.
async fn changes<T: Table>(demo: &Demo, id: Uuid, change: Value) {
    let practice = demo.open().await.unwrap();
    let this = Filter::default().is("id", id);
    let changed: Vec<T> = practice.update(&this, &change).await.unwrap();
    assert_eq!(changed.len(), 1);
    practice.commit().await.unwrap();
}

#[tokio::test]
async fn an_answer_that_nobody_in_particular_waits_for_is_for_the_team() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    book(&demo, id, SignedDuration::from_hours(-24), json!({})).await;
    let reply = json!({ "body": "Is there any news?" });
    let of_the_team = |item: &Task| {
        assert_eq!(item.assignee_type, TaskAssigneeType::Team);
        assert_eq!(item.assignee_user_id, None);
        assert_eq!(item.assignee_team_key.as_deref(), Some("nursing"));
    };

    // The practice has written, and nobody knows who that was.
    let unsigned = thread(&demo, id, "PATIENT", 5).await;
    said(&demo, &unsigned, true).await;
    assert_eq!(
        own.post(&path::replies(unsigned.id), &reply).await.status,
        201
    );
    of_the_team(&items(&demo, id).await[0]);

    // Whoever wrote last has left. Somebody who wrote before them has not.
    let old = thread(&demo, id, "PATIENT", 5).await;
    let nurse = said_by(&demo, &old, "p.nurseman@demo.invalid", 5).await;
    changes::<User>(&demo, nurse, json!({ "status": "DEACTIVATED" })).await;
    assert_eq!(own.post(&path::replies(old.id), &reply).await.status, 201);
    let first = items(&demo, id).await.pop().unwrap();
    of_the_team(&first);
    let doctor = said_by(&demo, &old, "a.okafor@demo.invalid", 90).await;
    becomes(&demo, first.id, "DONE").await;
    assert_eq!(own.post(&path::replies(old.id), &reply).await.status, 201);
    let item = items(&demo, id).await.pop().unwrap();
    assert_eq!(
        (item.subject_id, item.assignee_user_id),
        (Some(old.id), Some(doctor))
    );

    // And when they leave as well, what waits with them is in nobody's inbox any more.
    changes::<User>(&demo, doctor, json!({ "status": "SUSPENDED" })).await;
    assert_eq!(own.post(&path::replies(old.id), &reply).await.status, 201);
    let latest = items(&demo, id).await.pop().unwrap();
    assert_ne!(latest.id, item.id);
    of_the_team(&latest);
}

/// A year after the last visit a chart is closed to whoever only works at the site, and what they open in an emergency is
/// closed again after some hours. They would hear that something waits and not what it is, and nobody else would hear of
/// it.
#[tokio::test]
async fn an_answer_is_for_the_team_when_whoever_wrote_last_has_no_lasting_reason_to_open_the_chart()
{
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    book(&demo, id, SignedDuration::from_hours(-24 * 400), json!({})).await;
    let reply = json!({ "body": "It hurts again." });
    let emergency = json!({
        "userId": demo.id_of::<User>("email", "b.testberg@demo.invalid").await.unwrap(),
        "reason": "Covering for a colleague tonight.",
        "expiresAt": moment(SignedDuration::from_hours(1)),
    });
    add::<BreakGlassGrant>(&demo, id, emergency).await;
    // The appointment was with the doctor, who may open the chart however long ago that is.
    for (email, whose) in [
        ("p.nurseman@demo.invalid", TaskAssigneeType::Team),
        ("b.testberg@demo.invalid", TaskAssigneeType::Team),
        ("a.okafor@demo.invalid", TaskAssigneeType::User),
    ] {
        let thread = thread(&demo, id, "PATIENT", 5).await;
        let last = said_by(&demo, &thread, email, 5).await;
        let sent = own.post(&path::replies(thread.id), &reply).await;
        assert_eq!(sent.status, 201, "{sent}");
        let item = items(&demo, id).await.pop().unwrap();
        assert_eq!(
            (item.subject_id, item.assignee_type),
            (Some(thread.id), whose)
        );
        let is_theirs = whose == TaskAssigneeType::User;
        assert_eq!(item.assignee_user_id, is_theirs.then_some(last));
        let team = item.assignee_team_key.as_deref();
        assert_eq!(team, (!is_theirs).then_some("nursing"));
    }

    // Nor is anything new read with an item that has waited with the nurse since then. The doctor gets one.
    let old = thread(&demo, id, "PATIENT", 5).await;
    let nurse = demo.id_of::<User>("email", "p.nurseman@demo.invalid");
    let doctor = said_by(&demo, &old, "a.okafor@demo.invalid", 5).await;
    let forgotten = json!({
        "type": "MESSAGE", "title": "Call back", "assigneeType": "USER",
        "assigneeUserId": nurse.await.unwrap(), "subjectType": "MessageThread", "subjectId": old.id,
    });
    let forgotten: Task = add(&demo, id, forgotten).await;
    for _ in 0..2 {
        let sent = own.post(&path::replies(old.id), &reply).await;
        assert_eq!(sent.status, 201, "{sent}");
    }
    let mut about = items(&demo, id).await;
    about.retain(|item| item.subject_id == Some(old.id));
    assert_eq!((about.len(), &about[0]), (2, &forgotten));
    assert_eq!(about[1].assignee_user_id, Some(doctor));
}

/// Whoever helped out from the other site cannot open the chart of somebody who was never there. The item would wait for them,
/// and nobody who can read the message would hear of it. Whoever is added on the Users page is put down with a role at a
/// site, and only the first administrator has a site of their own.
#[tokio::test]
async fn an_answer_is_for_the_team_when_whoever_wrote_last_works_somewhere_else() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let annex = demo.id_of::<Facility>("code", "RIV").await.unwrap();
    let role = demo.rows::<Role>(&Filter::default()).await.unwrap()[0].id;
    let elsewhere = json!({ "name": "Faraway annex", "code": "FAR", "timezone": "Etc/UTC" });
    let elsewhere = demo.insert::<Facility>(&elsewhere).await.unwrap().id;
    let at_the_annex = json!({ "facilityId": annex });
    book(&demo, id, SignedDuration::from_hours(-24), at_the_annex).await;

    let reply = json!({ "body": "It hurts again." });
    let (team, theirs) = (TaskAssigneeType::Team, TaskAssigneeType::User);
    // Where they have a site of their own, and what their role is narrowed to.
    for (number, (site, narrowed, whose)) in [
        (Some(elsewhere), None, team),
        (Some(annex), None, theirs),
        (None, Some(Some(elsewhere)), team),
        (None, Some(Some(annex)), theirs),
        (Some(elsewhere), Some(Some(annex)), theirs),
        // A role in the whole practice is one at every site for whoever has no site of their own.
        (None, Some(None), theirs),
        (Some(elsewhere), Some(None), team),
        // Nobody knows where they work.
        (None, None, team),
    ]
    .into_iter()
    .enumerate()
    {
        let email = format!("nurse-{number}@demo.invalid");
        let nurse = json!({
            "email": email, "givenName": "Sampla", "familyName": "Placeholder", "status": "ACTIVE",
        });
        let nurse = demo.insert::<User>(&nurse).await.unwrap().id;
        if let Some(site) = site {
            let works_at = json!({ "userId": nurse, "facilityId": site });
            demo.insert::<UserFacility>(&works_at).await.unwrap();
        }
        if let Some(site) = narrowed {
            let given = json!({ "userId": nurse, "roleId": role, "facilityId": site });
            demo.insert::<RoleAssignment>(&given).await.unwrap();
        }

        let thread = thread(&demo, id, "PATIENT", 5).await;
        said_by(&demo, &thread, &email, 5).await;
        let sent = own.post(&path::replies(thread.id), &reply).await;
        assert_eq!(sent.status, 201, "{sent}");
        let item = items(&demo, id).await.pop().unwrap();
        assert_eq!(
            (item.subject_id, item.assignee_type),
            (Some(thread.id), whose),
            "{number}"
        );
    }
}

/// A program can make an item that names another patient than the conversation. Nobody gets to the words with it, and the
/// patient who writes them has nothing to do with that.
#[tokio::test]
async fn an_item_about_a_conversation_that_does_not_name_its_patient_counts_for_nothing() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let (other, _) = patient(&demo).await;
    let thread = thread(&demo, id, "PATIENT", 5).await;
    let mut before = Vec::new();
    for somebody in [Some(other), None] {
        let item = json!({
            "type": "MESSAGE", "title": "Call back", "patientId": somebody, "assigneeType": "TEAM",
            "assigneeTeamKey": "nursing", "subjectType": "MessageThread", "subjectId": thread.id,
        });
        before.push(demo.insert::<Task>(&item).await.unwrap());
    }
    let reply = json!({ "body": "Is there any news?" });
    let sent = own.post(&path::replies(thread.id), &reply).await;
    assert_eq!(sent.status, 201, "{sent}");
    let item = items(&demo, id).await;
    assert_eq!((item.len(), item[0].subject_id), (1, Some(thread.id)));
    let about = Filter::default().is("title", "Call back");
    assert_eq!(demo.rows::<Task>(&about).await.unwrap(), before);
}

/// Whoever closes an item has read what was said until then. Something that is said at the same moment is not among it.
#[tokio::test]
async fn an_item_that_is_closed_at_this_moment_does_not_answer_for_a_new_message() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let thread = thread(&demo, id, "PATIENT", 5).await;
    let (address, reply) = (
        path::replies(thread.id),
        json!({ "body": "One more thing." }),
    );
    assert_eq!(own.post(&address, &reply).await.status, 201);
    let item = items(&demo, id).await.remove(0);

    let closing = demo.open().await.unwrap();
    let this = Filter::default().is("id", item.id);
    let done = json!({ "status": "DONE" });
    let _: Vec<Task> = closing.update(&this, &done).await.unwrap();
    let closed = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        closing.commit().await.unwrap();
    };
    let (sent, ()) = tokio::join!(own.post(&address, &reply), closed);
    assert_eq!(sent.status, 201, "{sent}");
    let items = items(&demo, id).await;
    let open = items.iter().filter(|item| item.status == TaskStatus::Open);
    assert_eq!(open.count(), 1);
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
    assert_eq!(items(&demo, id).await, []);
    assert_eq!(items(&demo, other).await, []);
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
