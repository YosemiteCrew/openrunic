//! Messages, and the threads they belong to.
//!
//! What a patient writes in the portal and what the staff write to each other are kept in one way. The
//! kind of the thread tells them apart.

use openrunic_api_core::{
    About, Actor, Body, Caller, Change, Created, Direction, Flag, Id, Json, MaybeBody, Method,
    Nothing, Page, Paging, Permission, Problem, Query, Resource, Route, inbox, needs,
};
use openrunic_database::{
    Filter,
    tables::inbox::{Message, MessageSenderType, MessageThread, ThreadKind},
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{WRONG_STATE, path, tasks};

/// Which threads to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// Of this kind.
    pub kind: Option<ThreadKind>,
    /// In the chart of this patient.
    pub patient_id: Option<Uuid>,
    /// Whether something can still be written in it. What was closed is the archive.
    pub open: Option<Flag>,
    /// What to sort by.
    #[serde(default)]
    pub sort: ThreadSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of threads can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ThreadSort {
    /// By when something was last written in them. Going up, those with nothing in them come last.
    #[default]
    LastMessageAt,
    /// By subject.
    Subject,
    /// By when they were started.
    CreatedAt,
}

/// A thread to start.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewThread {
    /// Between whom it is. That is among the staff unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ThreadKind>,
    /// Whose chart it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
    /// What it is about.
    #[schemars(length(min = 1, max = 256))]
    pub subject: String,
}

impl Rules for NewThread {
    /// The portal looks for a patient's threads in their chart. One that belongs to none would never be
    /// found again.
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(
            self.kind != Some(ThreadKind::Patient) || self.patient_id.is_some(),
            "patientId",
            "a patient thread must name the chart it belongs to",
        );
    }
}

/// What to change about a thread. What is not mentioned stays as it is.
///
/// Whose chart it belongs to cannot be changed, because the messages in it name the same patient.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadChange {
    /// Between whom it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ThreadKind>,
    /// What it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 256))]
    pub subject: Option<String>,
}

impl Rules for ThreadChange {}

/// A thread.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadAnswer {
    /// Which one.
    pub id: Uuid,
    /// Between whom it is.
    pub kind: ThreadKind,
    /// Whose chart it belongs to.
    pub patient_id: Option<Uuid>,
    /// What it is about.
    pub subject: String,
    /// When something was last written in it.
    pub last_message_at: Option<Instant>,
    /// When it was closed. Nothing can be written in it since.
    pub closed_at: Option<Instant>,
    /// When it was started.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<MessageThread> for ThreadAnswer {
    fn from(row: MessageThread) -> Self {
        Self {
            id: row.id,
            kind: row.kind,
            patient_id: row.patient_id,
            subject: row.subject,
            last_message_at: row.last_message_at,
            closed_at: row.closed_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Which messages of a thread to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// What to sort by.
    #[serde(default)]
    pub sort: MessageSort,
    /// Which way. A conversation is read from its beginning.
    #[serde(default)]
    pub order: Direction,
}

/// What a list of messages can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MessageSort {
    /// By when they were sent.
    #[default]
    SentAt,
    /// By when they were recorded here.
    CreatedAt,
}

/// A message to send.
///
/// Who sends it is not here. That is whoever is signed in, and a name somebody could choose would be
/// worth nothing in the audit trail.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewMessage {
    /// What it says.
    #[schemars(length(min = 1, max = 20_000))]
    pub body: String,
    /// The task that it answers, when there is one. It has to be about this thread, and it is done with the message:
    /// either both happen or neither does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<Uuid>,
}

impl Rules for NewMessage {}

/// A message.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageAnswer {
    /// Which one.
    pub id: Uuid,
    /// The thread it is in.
    pub thread_id: Uuid,
    /// Whose chart that thread belongs to.
    pub patient_id: Option<Uuid>,
    /// What kind of somebody sent it.
    pub sender_type: MessageSenderType,
    /// Who, when it was a member of staff.
    pub sender_user_id: Option<Uuid>,
    /// Who, when it was a patient.
    pub sender_patient_id: Option<Uuid>,
    /// What it says.
    pub body: String,
    /// When it was sent.
    pub sent_at: Instant,
    /// When it was read for the first time.
    pub read_at: Option<Instant>,
    /// When it was recorded here.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<Message> for MessageAnswer {
    fn from(row: Message) -> Self {
        Self {
            id: row.id,
            thread_id: row.thread_id,
            patient_id: row.patient_id,
            sender_type: row.sender_type,
            sender_user_id: row.sender_user_id,
            sender_patient_id: row.sender_patient_id,
            body: row.body,
            sent_at: row.sent_at,
            read_at: row.read_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const THREADS: Resource = Resource {
    path: path::THREADS,
    one: "message thread",
    many: "message threads",
    operation: "MessageThread",
    tag: "messages",
    read: Permission::MessageRead,
    write: Permission::MessageWrite,
};

/// Which state of a thread somebody has answered.
///
/// A patient can write while somebody answers them. The answer would then stand below something that whoever wrote it has
/// not read, and with `taskId` it would end the task that says that somebody has to read it.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// The `updatedAt` of the thread as it was read. When somebody has written in it or changed it since then, nothing is
    /// sent. Without it nothing is compared.
    pub unchanged_since: Option<Instant>,
}

pub(crate) fn routes() -> Vec<Route> {
    let id = "The message thread's id (UUIDv7).";
    let mut routes = vec![
        THREADS.list(list).describe(
            "One threading model for portal messaging and staff chat, told apart by `kind`. \
             `open=true` is the working inbox.",
        ),
        THREADS.create(start),
        THREADS.read(read),
        THREADS.update(change),
        Route::new(
            Method::GET,
            path::messages("{id}"),
            needs(THREADS.read, messages),
            About {
                operation: "listThreadMessages",
                tag: THREADS.tag,
                summary: "List a thread's messages.",
                description: "Oldest first, which is how a conversation reads.",
                answers: &[(200, "One page of messages.")],
            },
        )
        .id_is(id),
    ];
    let steps = [
        Route::new(
            Method::POST,
            path::close_thread("{id}"),
            needs(THREADS.write, close),
            About {
                operation: "closeMessageThread",
                tag: THREADS.tag,
                summary: "Close a message thread.",
                description: "Stamps `closedAt`. Closing an already-closed thread is refused.",
                answers: &[(200, "The message thread after the move.")],
            },
        )
        .id_is(id),
        Route::new(
            Method::POST,
            path::messages("{id}"),
            needs(THREADS.write, send),
            About {
                operation: "postMessage",
                tag: THREADS.tag,
                summary: "Post a message to a thread.",
                description: "The sender is read off the verified principal, never off the body, and \
                    `lastMessageAt` on the thread advances with the message. A closed thread is \
                    refused, and so is one in which something was written after `unchangedSince`. \
                    With `taskId` the task that the message answers is completed in the same step, \
                    which needs `task.write` as well. What a patient writes waits in the inbox of the \
                    practice as a task.",
                answers: &[(201, "The message.")],
            },
        )
        .id_is(id),
        Route::new(
            Method::POST,
            path::read_message("{id}"),
            needs(THREADS.write, mark_read),
            About {
                operation: "markMessageRead",
                tag: THREADS.tag,
                summary: "Mark a message read.",
                description: "Stamps `readAt`, so it needs `message.write` rather than \
                    `message.read`. Idempotent: re-reading a read message returns it unchanged \
                    rather than moving the timestamp or failing.",
                answers: &[(200, "The message after the move.")],
            },
        )
        .id_is("The message's id (UUIDv7)."),
    ];
    routes.extend(steps.map(|step| step.says(409, WRONG_STATE)));
    routes
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<ThreadQuery>,
) -> Result<Json<Page<ThreadAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("kind", query.kind)
        .maybe_is("patientId", query.patient_id)
        .given(query.open, |filter, open| {
            filter.is_set("closedAt", open == Flag::False)
        });
    let order = match query.sort {
        ThreadSort::LastMessageAt => query.order.of("lastMessageAt"),
        ThreadSort::Subject => query.order.of("subject"),
        ThreadSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<MessageThread>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(ThreadAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<ThreadAnswer>, Problem> {
    Ok(Json(caller.read::<MessageThread>(id).await?.into()))
}

async fn start(
    caller: &mut Caller,
    Body(new): Body<NewThread>,
) -> Result<Created<ThreadAnswer>, Problem> {
    let thread: MessageThread = caller.insert(&new).await?;
    Ok(Created::at(path::thread(thread.id), thread.into()))
}

async fn change(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<ThreadChange>,
) -> Result<Json<ThreadAnswer>, Problem> {
    let thread = caller.hold::<MessageThread>(id).await?;
    if change.kind == Some(ThreadKind::Patient) && thread.patient_id.is_none() {
        let problem = "A patient thread must name the chart it belongs to.";
        return Err(Problem::validation(problem, Vec::new()).at(
            "kind",
            "this thread names no chart, and a patch cannot supply one: create a patient thread \
             instead",
        ));
    }
    Ok(Json(caller.update(thread, &change).await?.into()))
}

async fn close(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(Nothing {}): MaybeBody<Nothing>,
) -> Result<Json<ThreadAnswer>, Problem> {
    let thread = caller.hold::<MessageThread>(id).await?;
    if thread.closed_at.is_some() {
        return Err(Problem::conflict("That thread is already closed."));
    }
    let closed = json!({ "closedAt": caller.now() });
    Ok(Json(caller.update(thread, &closed).await?.into()))
}

async fn messages(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<MessageQuery>,
) -> Result<Json<Page<MessageAnswer>>, Problem> {
    caller.read::<MessageThread>(id).await?;
    let filter = Filter::default().is("threadId", id);
    let order = match query.sort {
        MessageSort::SentAt => query.order.of("sentAt"),
        MessageSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<Message>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(MessageAnswer::from)))
}

/// Writes something in a thread. Every inbox is sorted by when something was last written, so the thread
/// says so in the same transaction.
async fn send(
    caller: &mut Caller,
    Id(id): Id,
    Query(seen): Query<Seen>,
    MaybeBody(new): MaybeBody<NewMessage>,
) -> Result<Created<MessageAnswer>, Problem> {
    let thread = caller.hold::<MessageThread>(id).await?;
    if thread.closed_at.is_some() {
        let closed = "That thread is closed, so it cannot take another message.";
        return Err(Problem::conflict(closed));
    }
    if seen
        .unchanged_since
        .is_some_and(|at| at != thread.updated_at)
    {
        let why = "Somebody has written in this thread or changed it since it was read. Read it again first.";
        return Err(Problem::conflict(why));
    }
    if let Some(task) = new.task_id {
        tasks::answered(caller, task, id).await?;
    }
    let own_chart = caller.principal().own_chart;
    let (kind, user, patient) = match caller.principal().actor {
        Actor::User => (MessageSenderType::User, Some(caller.user().await?), None),
        Actor::Patient => (MessageSenderType::Patient, None, own_chart),
        Actor::Service => (MessageSenderType::System, None, None),
    };
    let sent = json!({
        "threadId": id,
        "patientId": thread.patient_id,
        "senderType": kind,
        "senderUserId": user,
        "senderPatientId": patient,
        "body": new.body,
        "sentAt": caller.now(),
    });
    let message: Message = caller.insert(&sent).await?;
    // Of two that arrive at the same moment, the earlier one can be the last to be written down.
    let last = thread.last_message_at.max(Some(message.sent_at));
    let written = json!({ "lastMessageAt": last });
    let thread = caller.update(thread, &written).await?;
    if kind == MessageSenderType::Patient {
        inbox::patient_wrote(caller, &thread).await?;
    }
    Ok(Created::at(path::messages(id), message.into()))
}

/// Notes when a message was read for the first time. The portal says so whenever it shows the thread, and
/// that must neither fail nor move the moment.
async fn mark_read(
    caller: &mut Caller,
    Id(id): Id,
    MaybeBody(Nothing {}): MaybeBody<Nothing>,
) -> Result<Json<MessageAnswer>, Problem> {
    let message = caller.hold::<Message>(id).await?;
    // Whose chart a message belongs to is for its thread to say.
    let thread: Option<MessageThread> = caller.find(message.thread_id).await?;
    if thread.is_none() {
        return Err(Problem::not_found("No such message."));
    }
    if message.read_at.is_some() {
        return Ok(Json(Message::clone(&message).into()));
    }
    let read = json!({ "readAt": caller.now() });
    Ok(Json(caller.update(message, &read).await?.into()))
}
