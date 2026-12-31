//! A turn of the conversation: somebody says something, and the assistant says what it does and finds.

use std::sync::Arc;

use futures_util::StreamExt;
use openrunic_agent::{Turn, TurnEvent};
use openrunic_agent_tools::Proposal;
use openrunic_api_core::{
    About, Body, Caller, Method, Problem, Response, Route,
    axum::{
        body::Body as Content,
        http::{HeaderValue, header::CACHE_CONTROL},
    },
    content, signed_in,
};
use openrunic_schema::{Rules, json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    TAG, path,
    session::{Assisted, Entries, asker},
};

/// So many characters the assistant takes at once. The fields of both apps take no more.
pub const LONGEST_MESSAGE: usize = 8000;

/// What somebody says to the assistant.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTurn {
    /// What they say.
    #[schemars(length(min = 1, max = LONGEST_MESSAGE))]
    pub message: String,
    /// Which turn of the conversation it is, from 0.
    #[serde(default)]
    #[schemars(range(max = 1000))]
    pub turn_index: u32,
    /// How far the assistant may go.
    #[serde(default)]
    pub mode: Mode,
    /// The chart that is open on the screen. It narrows what the tools give back and never widens it, and
    /// where somebody has signed in to a chart of their own nobody looks at it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_patient_id: Option<Uuid>,
    /// Whether the screen said what the assistant is and is not. The audit trail keeps that. Whoever leaves it out has
    /// not said so, and it keeps that it was not shown.
    #[serde(default)]
    pub disclosure_shown: bool,
}

impl Rules for NewTurn {}

/// How far the assistant may go in a turn.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// It looks things up and answers.
    #[default]
    Read,
    /// It also prepares changes, for a person to make.
    Propose,
}

/// Something that happened in a turn. The last one is always [`Event::TurnFinished`].
///
/// They arrive as server-sent events while it goes on. Each has its `type` for a name, and is JSON.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    /// It began.
    TurnStarted {
        /// What the audit trail calls it.
        agent_run_id: Uuid,
        /// Which one of the conversation it is, from 0.
        turn_index: u32,
        /// The model that answers.
        model_id: String,
    },
    /// A tool began or ended.
    Step {
        /// What it does, such as `Reading your bills`.
        label: String,
        /// Whether it still does.
        state: StepState,
        /// The tool.
        tool_id: String,
    },
    /// More of what the assistant says.
    TextDelta {
        /// The next piece, which can end in the middle of a word.
        text: String,
    },
    /// What was read, once all of it was. An answer without this rests on no record.
    Sources {
        /// Every record, in the order they were read.
        entries: Vec<Source>,
    },
    /// A change that waits for a person. Nothing has happened yet.
    Proposal {
        /// What to confirm or to discard.
        proposal_id: Uuid,
        /// The tool that prepared it.
        tool_id: String,
        /// The change.
        proposal: Proposal,
        /// What has to be sent back to confirm it.
        approval_signature: String,
    },
    /// A change the assistant may not prepare, which goes to a member of staff.
    Deferred {
        /// The tool that says so.
        tool_id: String,
        /// Why.
        reason: String,
    },
    /// Something did not work. The turn may go on after it.
    Failed {
        /// A word that does not change, for a program to look at.
        code: String,
        /// A sentence for the person who is waiting.
        detail: String,
        /// The tool, when it was one.
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_id: Option<String>,
    },
    /// It is over.
    TurnFinished {
        /// How it ended.
        outcome: TurnOutcome,
        /// What it took.
        usage: Usage,
    },
}

/// Whether a tool still runs.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    /// It does.
    Active,
    /// It has given back what it found.
    Done,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TurnOutcome {
    /// It got to its end, and what it said stands.
    Completed,
    /// It did not, and nothing it said stands.
    Failed,
}

/// A record that was read in a turn. That is not to say that the answer used it.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// What kind of record it is.
    pub resource_type: String,
    /// Which one.
    pub resource_id: String,
    /// What to call it on a screen.
    pub label: String,
    /// Whether a patient or somebody outside the practice may have written it.
    pub untrusted: bool,
}

/// What a turn took. Where the model does not say how much it read and wrote, this is a guess on the high
/// side.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    /// How much the model read.
    pub input_tokens: u64,
    /// How much it wrote.
    pub output_tokens: u64,
    /// What that costs, in whole cents and rounded up.
    pub cost_cents: u64,
}

impl Event {
    /// What kind of event it is, which is also its `type`.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::TurnStarted { .. } => "turn-started",
            Self::Step { .. } => "step",
            Self::TextDelta { .. } => "text-delta",
            Self::Sources { .. } => "sources",
            Self::Proposal { .. } => "proposal",
            Self::Deferred { .. } => "deferred",
            Self::Failed { .. } => "failed",
            Self::TurnFinished { .. } => "turn-finished",
        }
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::POST,
        path::TURNS,
        signed_in(run),
        About {
            operation: "runAgentTurn",
            tag: TAG,
            summary: "Run one assistant turn, streamed as server-sent events.",
            description: "Prose streams as it arrives; structured output does not. Nothing in a \
                turn changes the record: a write arrives as a proposal for a person to confirm.",
            answers: &[(200, "A stream of turn events.")],
        },
    )
    .says(422, "The body failed validation.")
}

/// The answer begins before the turn is over, and the turn ends when nobody reads it any more.
async fn run(
    caller: &mut Caller,
    Assisted {
        assistant,
        credential,
    }: Assisted,
    Body(new): Body<NewTurn>,
) -> Result<Response, Problem> {
    let turn = Turn {
        principal: asker(caller, new.chart_patient_id)?,
        credential,
        message: new.message,
        index: new.turn_index,
        mode: match new.mode {
            Mode::Read => openrunic_agent::Mode::Read,
            Mode::Propose => openrunic_agent::Mode::Propose,
        },
        disclosure_shown: new.disclosure_shown,
    };
    let trail = caller.trail();
    let events = assistant.run(turn, Arc::new(Entries(trail.clone())));
    let sent = events.map(move |event| {
        if let TurnEvent::Failed {
            cause: Some(why), ..
        } = &event
        {
            trail.tell("the model did not answer", why);
        }
        let event = Event::from(event);
        let mut written = format!("event: {}\ndata: ", event.name()).into_bytes();
        written.extend(json::write(&event)?);
        written.extend(b"\n\n");
        Ok::<_, serde_json::Error>(written)
    });
    let mut answer = content("text/event-stream", Content::from_stream(sent));
    let headers = answer.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(answer)
}

impl From<TurnEvent> for Event {
    fn from(event: TurnEvent) -> Self {
        match event {
            TurnEvent::TurnStarted {
                agent_run_id,
                turn_index,
                model_id,
            } => Self::TurnStarted {
                agent_run_id,
                turn_index,
                model_id,
            },
            TurnEvent::Step {
                label,
                state,
                tool_id,
            } => Self::Step {
                label: label.to_owned(),
                state: match state {
                    openrunic_agent::StepState::Active => StepState::Active,
                    openrunic_agent::StepState::Done => StepState::Done,
                },
                tool_id: tool_id.to_owned(),
            },
            TurnEvent::TextDelta { text } => Self::TextDelta { text },
            TurnEvent::Sources { entries } => Self::Sources {
                entries: entries.into_iter().map(Source::from).collect(),
            },
            TurnEvent::Proposal {
                proposal_id,
                tool_id,
                proposal,
                approval_signature,
            } => Self::Proposal {
                proposal_id,
                tool_id: tool_id.to_owned(),
                proposal,
                approval_signature,
            },
            TurnEvent::Deferred { tool_id, reason } => Self::Deferred {
                tool_id: tool_id.to_owned(),
                reason,
            },
            // Why the model failed is for the log. It can hold what was asked, or the name of an account.
            TurnEvent::Failed {
                code,
                detail,
                tool_id,
                cause: _,
            } => Self::Failed {
                code: code.to_owned(),
                detail,
                tool_id,
            },
            TurnEvent::TurnFinished { outcome, usage } => Self::TurnFinished {
                outcome: match outcome {
                    openrunic_agent::TurnOutcome::Completed => TurnOutcome::Completed,
                    openrunic_agent::TurnOutcome::Failed => TurnOutcome::Failed,
                },
                usage: Usage {
                    input_tokens: usage.input_tokens,
                    output_tokens: usage.output_tokens,
                    cost_cents: usage.cost_cents,
                },
            },
        }
    }
}

impl From<openrunic_agent::Source> for Source {
    fn from(source: openrunic_agent::Source) -> Self {
        Self {
            resource_type: source.resource_type,
            resource_id: source.resource_id,
            label: source.label,
            untrusted: source.untrusted,
        }
    }
}
