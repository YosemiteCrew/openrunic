//! A change, prepared for a person to make.
//!
//! It is a typed object and never a sentence. A model can write "I will move your follow-up" beside
//! a call that cancels it, and somebody approves the sentence. So nothing here describes the change
//! in words of its own: it names the request that makes it, which is the one the screens make, and
//! the records it touches, which the screen that asks for approval reads again before showing
//! anything. Whether a person or the assistant prepared it, the same code makes the change, with
//! the same permissions, for the same practice and into the same audit trail.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{Method, Request};

/// What a tool that prepares changes gives back.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Draft {
    /// A change that waits for a person. Nothing has happened yet.
    Pending {
        /// The change.
        proposal: Proposal,
    },
    /// A change the assistant may not prepare, which goes to a member of staff.
    Deferred {
        /// The rule that says so, in words the person knows.
        #[schemars(length(min = 1, max = 256))]
        reason: String,
    },
}

/// A change that waits for a person.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    /// What kind of change it is, such as `appointment.book`. It decides which card is shown.
    #[schemars(length(min = 1))]
    pub kind: String,
    /// What it comes to, for the record.
    #[schemars(length(min = 1))]
    pub effect: Vec<Effect>,
    /// The records to read again before it is shown to anybody.
    pub affects: Vec<Affected>,
    /// The request that makes it.
    pub commit: Commit,
    /// Whether any of it comes from what a patient or somebody outside the practice wrote.
    ///
    /// The screen then says so, and shows the sources before the change can be approved.
    pub derived_from_untrusted: bool,
}

/// One line of what a change comes to.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Effect {
    /// What the line is about.
    #[schemars(length(min = 1))]
    pub label: String,
    /// What it will be.
    pub value: String,
}

/// A record a change touches.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Affected {
    /// The kind of record, as the API names it: `Appointment`.
    #[serde(rename = "type")]
    #[schemars(length(min = 1))]
    pub kind: String,
    /// Which one.
    pub id: Uuid,
}

/// The request that makes a change, sent as the person who approves it.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Commit {
    /// Whether it adds or changes. There is no third.
    #[schemars(with = "String", extend("enum" = ["POST", "PATCH"]))]
    pub method: Method,
    /// Where it goes.
    #[schemars(regex(pattern = "^/bff/v0/"))]
    pub path: String,
    /// What is sent.
    #[schemars(with = "serde_json::Map<String, Value>")]
    pub body: Value,
}

impl From<Proposal> for Draft {
    fn from(proposal: Proposal) -> Self {
        Self::Pending { proposal }
    }
}

impl From<Commit> for Request {
    fn from(commit: Commit) -> Self {
        Self {
            method: commit.method,
            path: commit.path,
            query: Vec::new(),
            body: Some(commit.body),
        }
    }
}

impl Effect {
    /// One line.
    pub(crate) fn new(label: &str, value: impl ToString) -> Self {
        Self {
            label: label.to_owned(),
            value: value.to_string(),
        }
    }
}

impl Affected {
    /// One record.
    pub(crate) fn new(kind: &str, id: Uuid) -> Self {
        Self {
            kind: kind.to_owned(),
            id,
        }
    }
}
