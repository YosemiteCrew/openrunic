//! `inbox.classify` and `messages.draftReply`: where a message goes, and what to answer.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{
    Affected, Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Surface, Tier,
    Tool,
};

const CLASSIFY: &str = "inbox.classify";

/// Suggests a queue for an item and a place in it.
///
/// The queues are administrative, `clinical` too: it says who reads the item and not how bad
/// anything is. The place follows from the time that is left to answer. Putting messages in order
/// by how ill somebody sounds would be ranking by clinical risk, which ADR-0004 forbids whatever it
/// is called on the screen, so there is no word for it here.
///
/// An item can only be moved up. One that was wrongly moved down is not seen until somebody misses
/// it. And there is no way to close one: it stays where it is until a person has read it.
#[must_use]
pub fn inbox_classify() -> Tool {
    let definition = Definition {
        id: CLASSIFY,
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["task.write"],
        summary: "Suggests which queue an inbox item belongs in and where it sits in that queue by service-level target.",
        activity: "Sorting the inbox",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, classify)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Item {
    task_id: Uuid,
    #[schemars(extend("enum" = ["billing", "records", "refill", "scheduling", "clinical"]))]
    category: String,
    // The place it has now. A lower one is read sooner.
    #[schemars(range(min = 0, max = 10_000))]
    current_position: u32,
    #[schemars(range(min = 0, max = 10_000))]
    proposed_position: u32,
    #[schemars(range(min = 0, max = 1_000_000))]
    sla_minutes_remaining: u32,
}

async fn classify(item: Item, _: Context) -> Result<Draft, Error> {
    if item.proposed_position > item.current_position {
        return Err(Error::Arguments(CLASSIFY));
    }
    let places = format!("{} to {}", item.current_position, item.proposed_position);
    Ok(Draft::from(Proposal {
        kind: "task.ordering".to_owned(),
        effect: vec![
            Effect::new("Queue", &item.category),
            Effect::new("Position", places),
            Effect::new("Minutes left on target", item.sla_minutes_remaining),
        ],
        affects: vec![Affected::new("Task", item.task_id)],
        commit: Commit {
            method: Method::Patch,
            path: format!("/bff/v0/tasks/{}", item.task_id),
            body: json!({
                "category": item.category,
                "queuePosition": item.proposed_position,
                "slaMinutesRemaining": item.sla_minutes_remaining,
            }),
        },
        // Whatever is in an inbox was written by a patient or by somebody outside.
        derived_from_untrusted: true,
    }))
}

/// Drafts an answer to a patient's message, for a clinician to read and send.
///
/// The draft becomes a task in somebody's queue and is sent from the screen messages are always
/// sent from. The assistant cannot send it and never learns whether anybody did. A message that a
/// machine wrote and a licensed provider has reviewed does not have to say that a machine wrote it,
/// and that would no longer hold for one that sends itself.
///
/// What may be said for it is that it takes a load off somebody's mind. It may not promise time:
/// the closest published study found none was saved.
#[must_use]
pub fn messages_draft_reply() -> Tool {
    let definition = Definition {
        id: "messages.draftReply",
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["task.write"],
        summary: "Drafts a reply to a patient message for a clinician to review and send.",
        activity: "Drafting a reply",
        most_rows: 1,
        open_chart_only: true,
    };
    Tool::new(definition, reply)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    thread_id: Uuid,
    #[schemars(length(min = 1, max = 4000))]
    body: String,
    // It nearly always is, as a reply answers something a patient wrote. It is asked for all the
    // same, so that the mark goes along with the draft to the screen and into the audit trail.
    derived_from_patient_text: bool,
}

async fn reply(reply: Reply, _: Context) -> Result<Draft, Error> {
    Ok(Draft::from(Proposal {
        kind: "message.replyDraft".to_owned(),
        effect: vec![
            Effect::new("Thread", reply.thread_id),
            Effect::new("Characters drafted", reply.body.chars().count()),
            Effect::new("Status", "unsent draft"),
        ],
        affects: Vec::new(),
        commit: Commit {
            method: Method::Post,
            path: "/bff/v0/tasks".to_owned(),
            body: json!({
                "kind": "message-reply-draft",
                "status": "awaiting-review",
                "threadId": reply.thread_id,
                "body": reply.body,
            }),
        },
        derived_from_untrusted: reply.derived_from_patient_text,
    }))
}
