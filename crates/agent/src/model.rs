//! What a language model is asked, and what it answers.
//!
//! Whatever differs between the providers stays behind [`ModelClient`]. A client is told which tools
//! there are and says which one the model asked for. It never runs one: whatever runs the tools also
//! decides whether they may run, and that is the loop.

use std::{error, fmt, ops::Add, pin::Pin};

use futures_util::Stream;
use serde_json::Value;

/// A tool, as the model is told about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// What the model calls it by.
    pub name: String,
    /// What it does, in one sentence.
    pub description: String,
    /// What it takes, as a JSON Schema.
    pub parameters: Value,
}

/// A tool the model wants to be run.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    /// What the result is matched with.
    pub id: String,
    /// The tool, which need not exist.
    pub name: String,
    /// What the model sent, which can be anything. What was not even JSON is the text it was.
    pub input: Value,
}

/// One thing that was said, by either side.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// To the model.
    User(String),
    /// By the model.
    Assistant(Answer),
    /// What a tool gave back.
    ToolResult {
        /// The call it belongs to.
        call: String,
        /// What came of it.
        output: Value,
    },
}

/// What a model is asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelRequest {
    /// What it is told about its work.
    pub system: String,
    /// Everything that was said so far.
    pub messages: Vec<Message>,
    /// The tools it may ask for.
    pub tools: Vec<Offer>,
    /// The most it may write.
    pub max_output_tokens: u32,
    /// Whether it has to ask for a tool. Not every endpoint takes any notice of that.
    pub must_call: bool,
}

/// How much was read and written.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Usage {
    /// What the model read.
    pub input_tokens: u64,
    /// What it wrote.
    pub output_tokens: u64,
}

impl Add for Usage {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
        }
    }
}

/// Part of an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// More of what it says.
    Text(String),
    /// What it has come to so far, in place of what was said about that before.
    Usage(Usage),
    /// The whole of it. This is the last piece.
    Answer(Answer),
}

/// A whole answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    /// What the model says.
    pub text: String,
    /// The tools it wants to be run, in its order.
    pub calls: Vec<ToolCall>,
    /// Whether it got to its end.
    pub ended: Ended,
    /// The answer as the provider sent it, for one that wants it back exactly like that. Only the
    /// client that put it here looks at it.
    pub verbatim: Vec<Value>,
}

/// How an answer ended.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Ended {
    /// The model had finished.
    #[default]
    Complete,
    /// It was stopped before that, because the answer became too long or took too long. Neither what
    /// it says nor what it calls can be relied on.
    CutShort,
    /// The model or its provider would not answer.
    Declined,
}

/// An answer on its way. Dropping it gives the request up.
pub type Pieces<'a> = Pin<Box<dyn Stream<Item = Result<Piece, ModelError>> + Send + 'a>>;

/// Something that answers as a language model does.
pub trait ModelClient: Send + Sync {
    /// Asks. What comes back ends with [`Piece::Answer`] or with an error.
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a>;
}

/// What an endpoint can be relied on for.
///
/// It starts out as the least there is, because the endpoints that speak a format do not all do what
/// the format says, and the ones that do not keep quiet about it. `openrunic-agent-conform` finds out.
/// Whatever is missing changes how the model is asked. It never changes what needs a person.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Capabilities {
    /// Whether a model calls a tool when it is told that it must.
    pub tool_choice: bool,
    /// Whether it calls several at once.
    pub parallel_tool_calls: bool,
    /// How well it keeps to a shape its answer should have.
    pub structured_output: StructuredOutput,
    /// Whether the text about its work reaches it apart from the conversation.
    pub system_prompt: bool,
}

/// How well an endpoint keeps to the shape an answer should have.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StructuredOutput {
    /// Always.
    Strict,
    /// Mostly.
    JsonMode,
    /// Not so that anybody could build on it.
    #[default]
    PromptOnly,
}

/// Why a model did not answer.
///
/// It is shown to people and written to logs, so there is no room in it for anything that was asked
/// or answered. A provider that repeats half a chart in its complaint is not repeated here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModelError {
    /// There was no connection, it broke, or nothing came for too long. This is what the network
    /// said.
    Unreachable(String),
    /// The endpoint answered that it cannot or will not.
    Refused {
        /// The status it gave, or the one that stands for what it said.
        status: u16,
        /// Which of the usual words it had for it.
        kind: Option<&'static str>,
    },
    /// The answer was not what the format allows, in this way.
    Unreadable(&'static str),
    /// The answer stopped in the middle.
    BrokeOff,
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(cause) => write!(f, "The model could not be reached: {cause}."),
            Self::Refused { status, kind } => {
                write!(f, "The model's endpoint answered with status {status}")?;
                match kind {
                    Some(kind) => write!(f, " ({kind})."),
                    None => f.write_str("."),
                }
            }
            Self::Unreadable(what) => {
                write!(f, "The model's answer could not be read: {what}.")
            }
            Self::BrokeOff => f.write_str("The model's answer broke off before its end."),
        }
    }
}

impl error::Error for ModelError {}
