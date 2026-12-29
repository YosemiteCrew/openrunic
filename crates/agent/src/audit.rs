//! What the audit trail is told about the assistant.
//!
//! **Nothing in here can be taken out again.** Every entry of the trail is part of the hash of the one
//! after it, so what a person said, what the model answered and what a chart holds must never get in.
//! Identifiers, choices, numbers and hashes do, and [`kept`] sees to it where the entry is made. A
//! hash is enough to show that a text somebody kept is the one that was used.
//!
//! **The person stays the one who did it.** Whoever asks who has seen a chart needs the name of
//! somebody they can speak to. That a model was involved, which one, where it was and whether a record
//! left the practice for it stands beside that in every entry, as `viaAgent`.

use std::{error, fmt, future::Future, pin::Pin};

use openrunic_agent_tools::Principal;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{ModelSettings, facts::is_token, hash::hash_of};

/// An entry for the audit trail. Whose it is, and for which practice, is known where it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditEvent {
    /// What was done: `agent.turn` or `agent.toolCall`.
    pub action: &'static str,
    /// The kind of thing it was done to.
    pub target: &'static str,
    /// Which one: the run, or the hash of what a tool was sent.
    pub id: String,
    /// Whether it worked.
    pub outcome: Outcome,
    /// The rest of it, as an object.
    pub metadata: Value,
}

/// Whether something worked.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    /// It did.
    Success,
    /// It did not, or it was not allowed.
    Failure,
}

/// An entry on its way into the trail.
pub type Recording<'a> = Pin<Box<dyn Future<Output = Result<(), Unrecorded>> + Send + 'a>>;

/// Something that writes the audit trail.
pub trait AuditSink: Send + Sync {
    /// Writes an entry. The assistant waits for it, and stops when it fails.
    fn record(&self, event: AuditEvent) -> Recording<'_>;
}

/// An entry could not be written. Whoever tried has told the operator why.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unrecorded;

impl fmt::Display for Unrecorded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The audit trail could not be written.")
    }
}

impl error::Error for Unrecorded {}

/// What was decided about something the model wanted.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    /// A change was prepared.
    Proposed,
    /// A person confirmed it.
    Approved,
    /// A person discarded it.
    Rejected,
    /// It only read, which needs nobody.
    Auto,
    /// It could not be done.
    Refused,
    /// Nothing was looked up.
    Abstained,
    /// A rule stopped it.
    BlockedByGuardrail,
}

/// How the assistant came to do something, which stands in every entry.
#[derive(Clone, Copy)]
pub(crate) struct Via<'a> {
    /// The run, or a word when there is none.
    pub run: &'a str,
    pub model: &'a ModelSettings,
    pub principal: &'a Principal,
    /// `read`, `propose` or `execute`.
    pub mode: &'static str,
}

/// A call of a tool, or what became of the change it prepared.
pub(crate) struct Called<'a> {
    pub tool: &'a str,
    /// The hash of what it was sent.
    pub arguments: String,
    pub count: usize,
    pub ids: Vec<String>,
    pub decision: Decision,
    pub outcome: Outcome,
    /// Whatever else there is to say about it. What is null is left out.
    pub more: Value,
}

impl Via<'_> {
    /// The entry for a call of a tool. A refusal has one as well: it is what somebody looks for when
    /// something went wrong.
    pub fn called(&self, call: Called) -> AuditEvent {
        let mut facts = json!({
            "toolId": call.tool,
            "toolArgsHash": call.arguments,
            "resultCount": call.count,
            "resultIds": call.ids,
            "decision": call.decision,
            "purposeOfUse": self.principal.purpose_of_use,
        });
        if let (Value::Object(facts), Value::Object(more)) = (&mut facts, call.more) {
            facts.extend(more);
        }
        let target = "AgentToolCall";
        self.entry(
            "agent.toolCall",
            target,
            call.arguments,
            call.outcome,
            facts,
        )
    }

    /// The entry for a turn. There is one for each and not one for each record it read.
    pub fn turn(&self, outcome: Outcome, facts: Value) -> AuditEvent {
        let run = self.run.to_owned();
        self.entry("agent.turn", "AgentRun", run, outcome, facts)
    }

    fn entry(
        &self,
        action: &'static str,
        target: &'static str,
        id: String,
        outcome: Outcome,
        facts: Value,
    ) -> AuditEvent {
        let via = json!({
            "agentRunId": self.run,
            "model": self.model.model,
            "surface": self.principal.surface,
            "mode": self.mode,
            "endpointHost": self.model.host,
            "egressed": self.model.leaves_deployment,
        });
        let mut metadata = Map::from_iter([("viaAgent".to_owned(), via)]);
        if let Value::Object(facts) = facts {
            let known = facts.into_iter().filter(|(_, fact)| !fact.is_null());
            metadata.extend(known.map(|(name, fact)| (name, kept(fact))));
        }
        AuditEvent {
            action,
            target,
            id,
            outcome,
            metadata: Value::Object(metadata),
        }
    }
}

/// What stands in the trail in place of a text.
pub(crate) fn hashed(text: &str) -> String {
    format!("sha256:{}", hash_of(&text.into()))
}

/// A value as it may stand in the trail. A text that could be a sentence is replaced by its hash:
/// leaving the entry out because of it would lose the entry.
fn kept(fact: Value) -> Value {
    match fact {
        Value::String(text) if !text.is_empty() && !is_token(&text) => hashed(&text).into(),
        Value::Array(facts) => facts.into_iter().map(kept).collect(),
        fact => fact,
    }
}
