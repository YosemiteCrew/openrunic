//! The conversations of a patient with the practice.

use openrunic_api_core::{
    About, Body, Caller, Created, Id, Json, Method, Permission, Problem, Route, inbox, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::inbox::{Message, MessageSenderType, MessageThread},
};
use openrunic_schema::{Broken, Instant, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    TAG, path,
    patient::{PatientAnswer, signed_in},
};

/// A conversation, with everything that was said in it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it is about.
    pub subject: String,
    /// Whom it is with. Nothing says yet which names of the staff a patient may see.
    pub correspondent: Option<String>,
    /// When somebody said something last, or when it began.
    pub last_message_at: Instant,
    /// Whether the practice has said something that nobody has read yet.
    pub unread: bool,
    /// Whether it can still be answered. A closed one cannot.
    pub reply_supported: bool,
    /// Everything that was said, the oldest first.
    pub messages: Vec<MessageAnswer>,
}

/// Something that was said.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageAnswer {
    /// Which one.
    pub id: Uuid,
    /// Who said it.
    pub author: Author,
    /// The name of the patient, when it was them.
    pub author_name: Option<String>,
    /// When.
    pub sent_at: Instant,
    /// What.
    pub body: String,
    /// Whether the practice said it, and nobody has read it yet.
    pub unread: bool,
}

/// Who said something.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Author {
    /// The patient.
    Patient,
    /// The practice.
    CareTeam,
}

/// What a patient answers.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReply {
    /// What they say. Blanks around it are not kept.
    #[schemars(length(min = 1, max = 10_000))]
    pub body: String,
}

/// Whether a sign is one that nobody sees. A byte order mark is one.
fn is_blank(sign: char) -> bool {
    sign.is_whitespace() || sign == '\u{feff}'
}

impl Rules for NewReply {
    fn check(&self, broken: &mut Broken<'_>) {
        let says_something = self.body.is_empty() || !self.body.chars().all(is_blank);
        broken.unless(says_something, "body", "body must say something");
    }
}

pub(crate) fn list_route() -> Route {
    Route::new(
        Method::GET,
        path::MESSAGES,
        needs(Permission::MessageRead, list),
        About {
            operation: "listPortalMessageThreads",
            tag: TAG,
            summary: "List the signed-in patient's conversations.",
            description: "",
            answers: &[(200, "The patient message threads.")],
        },
    )
}

pub(crate) fn reply_route() -> Route {
    Route::new(
        Method::POST,
        path::replies("{id}"),
        needs(Permission::MessageWrite, reply),
        About {
            operation: "replyToPortalMessageThread",
            tag: TAG,
            summary: "Reply to one of the signed-in patient's conversations.",
            description: "The reply waits in the inbox of the practice until somebody has answered it or \
                          closed the item. It is for whoever of the staff wrote last in the conversation, \
                          or for the team when there is nobody who still works there and has a lasting \
                          reason to open the chart.",
            answers: &[(201, "The sent message.")],
        },
    )
    .id_is("Message thread id.")
    .says(404, "No such patient thread.")
    .says(409, "The patient thread is closed.")
    .says(422, "The body failed validation.")
}

async fn list(caller: &mut Caller) -> Result<Json<Vec<ThreadAnswer>>, Problem> {
    let patient = signed_in(caller).await?;
    Ok(Json(theirs(caller, &patient).await?))
}

/// The conversations of whoever has signed in, the one with the latest message first.
pub(crate) async fn theirs(
    caller: &mut Caller,
    patient: &PatientAnswer,
) -> Result<Vec<ThreadAnswer>, Problem> {
    let latest = [Order::Falling("lastMessageAt")];
    let threads: Vec<MessageThread> = caller.all(&Filter::default(), &latest).await?;
    let in_these = threads.iter().map(|thread| thread.id);
    let in_these = Filter::default().is_one_of("threadId", in_these);
    let said: Vec<Message> = caller.all(&in_these, &[Order::Rising("sentAt")]).await?;

    let answers = threads.into_iter().map(|thread| {
        let in_this = said.iter().filter(|message| message.thread_id == thread.id);
        let messages: Vec<_> = in_this.map(|message| answer(message, patient)).collect();
        ThreadAnswer {
            id: thread.id,
            subject: thread.subject,
            correspondent: None,
            last_message_at: thread.last_message_at.unwrap_or(thread.created_at),
            unread: messages.iter().any(|message| message.unread),
            reply_supported: thread.closed_at.is_none(),
            messages,
        }
    });
    Ok(answers.collect())
}

fn answer(row: &Message, patient: &PatientAnswer) -> MessageAnswer {
    let is_theirs = row.sender_type == MessageSenderType::Patient;
    MessageAnswer {
        id: row.id,
        author: if is_theirs {
            Author::Patient
        } else {
            Author::CareTeam
        },
        author_name: is_theirs.then(|| patient.name.clone()),
        sent_at: row.sent_at,
        body: row.body.clone(),
        unread: !is_theirs && row.read_at.is_none(),
    }
}

/// Who says something, and in whose chart it is kept, follows from who has signed in. The conversation is
/// held, so that nobody can close it between the question whether it is open and the answer.
async fn reply(
    caller: &mut Caller,
    Id(thread): Id,
    Body(new): Body<NewReply>,
) -> Result<Created<MessageAnswer>, Problem> {
    let patient = signed_in(caller).await?;
    let this = Filter::default().is("id", thread);
    let thread = caller.hold_all::<MessageThread>(&this).await?.pop();
    let thread = thread.ok_or_else(|| Problem::not_found("No such patient thread."))?;
    if thread.closed_at.is_some() {
        return Err(Problem::conflict("That patient thread is closed."));
    }
    let said = json!({
        "threadId": thread.id,
        "patientId": patient.id,
        "senderType": MessageSenderType::Patient,
        "senderPatientId": patient.id,
        "body": new.body.trim_matches(is_blank),
        "sentAt": caller.now(),
    });
    let said: Message = caller.insert(&said).await?;
    // Of two that arrive at the same moment, the earlier one can be the last to be written down.
    let last = thread.last_message_at.max(Some(said.sent_at));
    let moved = json!({ "lastMessageAt": last });
    let thread = caller.update(thread, &moved).await?;
    inbox::patient_wrote(caller, &thread).await?;
    Ok(Created::without_address(answer(&said, &patient)))
}
