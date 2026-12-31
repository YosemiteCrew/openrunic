//! A model that answers from a script, and an audit trail that keeps what it is told.
//!
//! Whoever lets somebody ask the assistant needs these for their own tests. The script stands in for the
//! model and for nothing else: every rule, every limit and every entry is the real one.

use std::sync::{Arc, Mutex, PoisonError};

use futures_util::stream;
use serde_json::Value;

use crate::{
    Answer, AuditEvent, AuditSink, Ended, ModelClient, ModelError, ModelRequest, Piece, Pieces,
    Recording, ToolCall, Unrecorded, Usage,
};

/// How long the pieces are a scripted text arrives in, in characters.
const PIECE: usize = 16;

/// One answer of the script.
#[derive(Clone, Debug)]
pub struct Step {
    /// What the model says.
    pub text: String,
    /// The tools it asks for, by name, with what it sends them.
    pub calls: Vec<(String, Value)>,
    /// What the answer comes to.
    pub usage: Usage,
    /// How it ends.
    pub ended: Ended,
    /// What goes wrong after the text, in place of the rest.
    pub fails: Option<ModelError>,
}

impl Default for Step {
    fn default() -> Self {
        Self {
            text: String::new(),
            calls: Vec::new(),
            usage: Usage {
                input_tokens: 100,
                output_tokens: 20,
            },
            ended: Ended::Complete,
            fails: None,
        }
    }
}

impl Step {
    /// An answer in words.
    #[must_use]
    pub fn says(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }

    /// A call of one tool.
    #[must_use]
    pub fn calls(tool: &str, input: Value) -> Self {
        Self {
            calls: vec![(tool.to_owned(), input)],
            ..Self::default()
        }
    }

    /// An answer that never comes, for this reason.
    #[must_use]
    pub fn fails(error: ModelError) -> Self {
        Self {
            fails: Some(error),
            ..Self::default()
        }
    }
}

/// A model that answers from a script and remembers what it was asked.
pub struct ScriptedModel {
    steps: Vec<Step>,
    stubborn: bool,
    asked: Mutex<Vec<ModelRequest>>,
}

impl ScriptedModel {
    /// A model that gives these answers one after the other, and says nothing after the last.
    #[must_use]
    pub fn new(steps: Vec<Step>) -> Arc<Self> {
        Arc::new(Self {
            steps,
            stubborn: false,
            asked: Mutex::default(),
        })
    }

    /// A model that gives the same answer every time. A real one that is stuck does that.
    #[must_use]
    pub fn stubborn(step: Step) -> Arc<Self> {
        Arc::new(Self {
            steps: vec![step],
            stubborn: true,
            asked: Mutex::default(),
        })
    }

    /// What it was asked, in order.
    #[must_use]
    pub fn requests(&self) -> Vec<ModelRequest> {
        let asked = self.asked.lock();
        asked.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl ModelClient for ScriptedModel {
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let place = if self.stubborn { 0 } else { asked.len() };
        asked.push(request.clone());
        let number = asked.len();
        drop(asked);

        let Step {
            text,
            calls,
            usage,
            ended,
            fails,
        } = self.steps.get(place).cloned().unwrap_or_default();
        let letters: Vec<char> = text.chars().collect();
        let mut pieces: Vec<_> = letters
            .chunks(PIECE)
            .map(|piece| Ok(Piece::Text(piece.iter().collect())))
            .collect();
        pieces.push(Ok(Piece::Usage(usage)));
        let calls = calls.into_iter().enumerate();
        let calls = calls.map(|(place, (name, input))| ToolCall {
            id: format!("call-{number}-{place}"),
            name,
            input,
        });
        pieces.push(match fails {
            Some(error) => Err(error),
            None => Ok(Piece::Answer(Answer {
                text,
                calls: calls.collect(),
                ended,
                verbatim: Vec::new(),
            })),
        });
        Box::pin(stream::iter(pieces))
    }
}

/// An audit trail that keeps what it is told.
#[derive(Default)]
pub struct RecordedAudit {
    events: Mutex<Vec<AuditEvent>>,
    /// How many entries it takes before it can write no more.
    room: Option<usize>,
}

impl RecordedAudit {
    /// One that always works.
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// One that fails after so many entries.
    #[must_use]
    pub fn breaking_after(entries: usize) -> Arc<Self> {
        Arc::new(Self {
            events: Mutex::default(),
            room: Some(entries),
        })
    }

    /// What it was told, in order.
    #[must_use]
    pub fn events(&self) -> Vec<AuditEvent> {
        let events = self.events.lock();
        events.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl AuditSink for RecordedAudit {
    fn record(&self, event: AuditEvent) -> Recording<'_> {
        Box::pin(async move {
            let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
            if self.room.is_some_and(|room| events.len() >= room) {
                return Err(Unrecorded);
            }
            events.push(event);
            Ok(())
        })
    }
}
