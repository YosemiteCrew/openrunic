//! What an app and the document about the routes rely on: who gets past a route, that what is written on
//! one side is what is read on the other, and that every route is where it is said to be.

use std::collections::BTreeSet;

use openrunic_api_core::{
    Page, openapi,
    testing::{query_there_and_back, there_and_back},
};
use openrunic_api_inbox::{
    documents::{
        DocumentAnswer, DocumentChange, DocumentQuery, Filing, NewDocument, Rejection, Replacement,
    },
    messages::{
        self, MessageAnswer, MessageQuery, NewMessage, NewThread, ThreadAnswer, ThreadChange,
        ThreadQuery,
    },
    path, routes,
    tasks::{Completion, NewTask, Seen, TaskAnswer, TaskChange, TaskQuery},
    worklist::{Worklist, WorklistQuery},
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{practice, told};

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    practice().await.check_gates().await.unwrap();
}

/// What is sent, with every field there is.
#[test]
fn what_an_app_writes_is_what_the_server_reads() {
    let (id, at) = (Uuid::now_v7(), "2026-08-17T07:30:00.000Z");
    let digest = "0".repeat(64);
    there_and_back::<NewDocument>(&json!({
        "patientId": id, "encounterId": id, "category": "11488-4", "title": "Discharge letter",
        "storageKey": "documents/test.pdf", "contentType": "application/pdf", "sha256": digest,
        "byteSize": 1, "source": "FAX", "status": "FILED", "sensitivityClass": "RESTRICTED",
        "receivedAt": at, "expiresAt": at,
    }))
    .unwrap();
    there_and_back::<DocumentChange>(&json!({
        "patientId": id, "encounterId": id, "category": "11488-4", "title": "Discharge letter",
        "sensitivityClass": "NORMAL", "expiresAt": at,
    }))
    .unwrap();
    there_and_back::<Filing>(&json!({
        "patientId": id, "encounterId": id, "category": "11488-4", "title": "Discharge letter",
        "sensitivityClass": "VERY_RESTRICTED",
    }))
    .unwrap();
    there_and_back::<Replacement>(&json!({ "supersededById": id })).unwrap();
    there_and_back::<Rejection>(&json!({ "reason": "Sent to the wrong practice." })).unwrap();
    there_and_back::<NewTask>(&json!({
        "type": "RESULT", "status": "ON_HOLD", "priority": "HIGH", "patientId": id,
        "encounterId": id, "subjectType": "DiagnosticReport", "subjectId": id, "title": "Call back",
        "description": "Before noon.", "assigneeType": "USER", "assigneeUserId": id, "dueAt": at,
        "slaState": "AGING", "expiresAt": at, "sourceEventId": "event-1",
    }))
    .unwrap();
    there_and_back::<TaskChange>(&json!({
        "priority": "LOW", "title": "Call back", "description": "Before noon.",
        "assigneeType": "TEAM", "assigneeUserId": id, "assigneeTeamKey": "nursing", "dueAt": at,
        "slaState": "BREACH", "expiresAt": at,
    }))
    .unwrap();
    there_and_back::<Completion>(&json!({ "outcome": "Reached her by phone." })).unwrap();
    there_and_back::<NewThread>(&json!({ "kind": "PATIENT", "patientId": id, "subject": "Rota" }))
        .unwrap();
    there_and_back::<ThreadChange>(&json!({ "kind": "CARE_TEAM", "subject": "Rota" })).unwrap();
    there_and_back::<NewMessage>(&json!({ "body": "Good morning." })).unwrap();
    there_and_back::<NewMessage>(&json!({ "body": "Good morning.", "taskId": id })).unwrap();

    let page = "page=2&pageSize=10&order=desc";
    let when = format!("from={at}&to={at}");
    query_there_and_back::<DocumentQuery>(&format!(
        "{page}&{when}&patientId={id}&encounterId={id}&status=INBOX&category=11488-4&source=SCAN\
         &sha256={digest}&sort=title"
    ))
    .unwrap();
    query_there_and_back::<TaskQuery>(&format!(
        "{page}&{when}&type=REFILL&status=OPEN&priority=URGENT&patientId={id}&assigneeUserId={id}\
         &assigneeTeamKey=nursing&assigneeType=TEAM&inboxFor={id}&open=true&slaState=OK\
         &subjectType=DiagnosticReport&subjectId={id}&leaveOutClosed=true&sort=priority"
    ))
    .unwrap();
    query_there_and_back::<ThreadQuery>(&format!(
        "{page}&kind=STAFF&patientId={id}&open=false&sort=subject"
    ))
    .unwrap();
    query_there_and_back::<MessageQuery>(&format!("{page}&sort=createdAt")).unwrap();
    query_there_and_back::<WorklistQuery>(&format!("page=2&pageSize=10&{when}")).unwrap();
    query_there_and_back::<Seen>(&format!("unchangedSince={at}")).unwrap();
    query_there_and_back::<messages::Seen>(&format!("unchangedSince={at}")).unwrap();
}

#[tokio::test]
async fn what_the_server_writes_is_what_an_app_reads() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let documents: Page<DocumentAnswer> = told(&clinician.get(path::DOCUMENTS).await, 200);
    let document = clinician.get(&path::document(documents[0].id)).await;
    assert_eq!(told::<DocumentAnswer>(&document, 200), documents[0]);
    let tasks: Page<TaskAnswer> = told(&clinician.get(path::TASKS).await, 200);
    let task = clinician.get(&path::task(tasks[0].id)).await;
    assert_eq!(told::<TaskAnswer>(&task, 200), tasks[0]);
    let threads: Page<ThreadAnswer> = told(&clinician.get(path::THREADS).await, 200);
    let thread = clinician.get(&path::thread(threads[0].id)).await;
    assert_eq!(told::<ThreadAnswer>(&thread, 200), threads[0]);
    let messages = clinician.get(&path::messages(threads[0].id)).await;
    let messages: Page<MessageAnswer> = told(&messages, 200);
    assert_eq!(messages[0].thread_id, threads[0].id);
    let worklist: Worklist = told(&clinician.get(path::WORKLIST).await, 200);
    assert_eq!(worklist.entries.len(), tasks.len());
}

#[test]
fn every_route_is_published_where_it_was() {
    let (documents, tasks, threads) = (path::DOCUMENTS, path::TASKS, path::THREADS);
    let id = "{id}";
    let expected = [
        (
            "get",
            documents.to_owned(),
            "listDocuments",
            "document.read",
        ),
        (
            "post",
            documents.to_owned(),
            "createDocument",
            "document.write",
        ),
        ("get", path::document(id), "readDocument", "document.read"),
        (
            "patch",
            path::document(id),
            "updateDocument",
            "document.write",
        ),
        (
            "post",
            path::file_document(id),
            "fileDocument",
            "document.write",
        ),
        (
            "post",
            path::supersede_document(id),
            "supersedeDocument",
            "document.write",
        ),
        (
            "post",
            path::reject_document(id),
            "rejectDocument",
            "document.write",
        ),
        ("get", tasks.to_owned(), "listTasks", "task.read"),
        ("post", tasks.to_owned(), "createTask", "task.write"),
        ("get", path::task(id), "readTask", "task.read"),
        ("patch", path::task(id), "updateTask", "task.write"),
        (
            "post",
            path::complete_task(id),
            "completeTask",
            "task.write",
        ),
        ("post", path::cancel_task(id), "cancelTask", "task.write"),
        (
            "get",
            threads.to_owned(),
            "listMessageThreads",
            "message.read",
        ),
        (
            "post",
            threads.to_owned(),
            "createMessageThread",
            "message.write",
        ),
        ("get", path::thread(id), "readMessageThread", "message.read"),
        (
            "patch",
            path::thread(id),
            "updateMessageThread",
            "message.write",
        ),
        (
            "post",
            path::close_thread(id),
            "closeMessageThread",
            "message.write",
        ),
        (
            "get",
            path::messages(id),
            "listThreadMessages",
            "message.read",
        ),
        ("post", path::messages(id), "postMessage", "message.write"),
        (
            "post",
            path::read_message(id),
            "markMessageRead",
            "message.write",
        ),
        (
            "get",
            path::WORKLIST.to_owned(),
            "getAdminWorklist",
            "task.read",
        ),
    ];
    let expected: BTreeSet<_> = expected
        .map(|(method, path, operation, permission)| {
            [
                method.to_owned(),
                path,
                operation.to_owned(),
                permission.to_owned(),
            ]
        })
        .into();
    let document = openapi::document(&routes()).unwrap();
    let mut published = BTreeSet::new();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let said = |name: &str| operation[name].as_str().unwrap().to_owned();
            let (name, permission) = (said("operationId"), said("x-openrunic-permission"));
            published.insert([method.clone(), path.clone(), name, permission]);
        }
    }
    assert_eq!(published, expected);
}
