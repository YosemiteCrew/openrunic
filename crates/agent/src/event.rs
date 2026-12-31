//! What a turn tells the person who is waiting, while it happens.
//!
//! Three rules are in the shape of [`TurnEvent`] and not left to a screen.
//!
//! - What the model says comes piece by piece, and a change comes whole. Half a sentence harms
//!   nobody. Half a list of medicines does.
//! - What the assistant does is named at once and in the person's own words.
//! - What a model thought on the way to its answer is never told. There is no event for it. Showing a
//!   clinician how a machine reasoned about a patient invites them to rely on it, and openrunic does
//!   not judge patients.

use openrunic_agent_tools::Proposal;
use serde::Serialize;
use uuid::Uuid;

use crate::ModelError;

/// Something that happened in a turn. The last one is always [`TurnEvent::TurnFinished`].
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum TurnEvent {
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
        label: &'static str,
        /// Whether it still does.
        state: StepState,
        /// The tool.
        tool_id: &'static str,
    },
    /// More of what the model says.
    TextDelta {
        /// The next piece, which can end in the middle of a word.
        text: String,
    },
    /// What was read, once all of it was. An answer without this rests on no record.
    Sources {
        /// Every record, once and in the order they were read.
        entries: Vec<Source>,
    },
    /// A change that waits for a person. Nothing has happened yet.
    Proposal {
        /// What to confirm or to discard.
        proposal_id: Uuid,
        /// The tool that prepared it.
        tool_id: &'static str,
        /// The change.
        proposal: Proposal,
        /// What has to be sent back to confirm it.
        approval_signature: String,
    },
    /// A change the assistant may not prepare, which goes to a member of staff.
    Deferred {
        /// The tool that says so.
        tool_id: &'static str,
        /// Why.
        reason: String,
    },
    /// Something did not work. The turn may go on after it.
    Failed {
        /// A word that does not change, for a program to look at.
        code: &'static str,
        /// A sentence for the person who is waiting. It says nothing about a patient.
        detail: String,
        /// The tool, when it was one, as the model named it.
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_id: Option<String>,
        /// What went wrong with the model, for the log of whoever runs this. It is never sent.
        #[serde(skip)]
        cause: Option<ModelError>,
    },
    /// It is over.
    TurnFinished {
        /// How it ended.
        outcome: TurnOutcome,
        /// What it took.
        usage: Spent,
    },
}

impl TurnEvent {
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

/// Whether a tool still runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    /// It does.
    Active,
    /// It has given back what it found.
    Done,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TurnOutcome {
    /// It got to its end, and what it said stands.
    Completed,
    /// It did not, and nothing it said stands.
    Failed,
}

/// A record the turn saw. That is not to say that the answer used it, and the difference between the
/// two is where something can have been left out.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    /// What kind of record it is.
    pub resource_type: String,
    /// Which one.
    pub resource_id: String,
    /// What it is called on a screen. Empty when the tool has no name for it.
    pub label: String,
    /// Whether a patient or somebody outside the practice may have written it.
    pub untrusted: bool,
}

/// What a turn took. Where the endpoint does not say how much it read and wrote, this is a guess on the
/// high side.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spent {
    /// How much the model read.
    pub input_tokens: u64,
    /// How much it wrote.
    pub output_tokens: u64,
    /// What that costs, in whole cents and rounded up.
    pub cost_cents: u64,
}
