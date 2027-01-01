//! The two kinds of endpoint a model can be behind.
//!
//! Every address is made in here, out of the one an operator wrote down. There is none for when nobody
//! wrote one down, no key to try things with, and no place where the name of a model alone would be
//! looked up. That is what keeps a patient's record from going to somebody nobody chose, and it is
//! tested by looking at where a request arrives.
//!
//! An endpoint sends its answer while the model writes it, and may cut it anywhere: in a word, in a
//! character, in the middle of what a tool is sent. The clients put it together and say how it ended.
//! They decide nothing else.

mod arriving;
mod chat;
mod endpoint;
mod halves;
mod messages;

use std::sync::Arc;

use serde_json::{Value, json};

use crate::{Misconfigured, ModelClient, ModelSettings, Offer, Piece, Provider, Usage};
use {chat::ChatCompletions, messages::Messages};

/// A client for the endpoint somebody configured.
///
/// # Errors
///
/// When the key cannot be sent, or when this machine has no certificates to check the endpoint with.
pub fn connect(model: &ModelSettings) -> Result<Arc<dyn ModelClient>, Misconfigured> {
    Ok(match model.provider {
        Provider::OpenAiCompatible => Arc::new(ChatCompletions::new(model)?),
        Provider::Anthropic => Arc::new(Messages::new(model)?),
    })
}

/// The name of a tool as it is sent. Neither format allows a dot, and ours all have one.
fn sent_name(name: &str) -> String {
    name.replace('.', "_")
}

/// The tools that were offered, to find the one that is meant when a name comes back.
struct Offered(Vec<String>);

impl Offered {
    fn new(tools: &[Offer]) -> Self {
        Self(tools.iter().map(|tool| tool.name.clone()).collect())
    }

    /// The name we have for it, or the one that came when it belongs to nothing that was offered.
    fn name(&self, came: &str) -> String {
        let meant = self.0.iter().find(|name| sent_name(name) == came);
        meant.map_or(came, String::as_str).to_owned()
    }
}

/// The body of a request. What is null is left out, because an endpoint can refuse a field it has no use
/// for.
fn body(mut fields: Value) -> Value {
    if let Some(fields) = fields.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    fields
}

/// What an endpoint says that an answer came to, when it has counted. One that says 0 for what it read or
/// for what it wrote has not, and neither has one that leaves it out: there is always a question and an
/// answer.
fn came_to(usage: Usage) -> Option<Piece> {
    let is_counted = usage.input_tokens > 0 && usage.output_tokens > 0;
    is_counted.then_some(Piece::Usage(usage))
}

/// What a tool is sent, once all of it has arrived. A model that has nothing to say about it sends
/// nothing. What is no JSON stays the text it is, so that the tool refuses it and the model is told.
fn arguments(text: &str) -> Value {
    if text.trim().is_empty() {
        return json!({});
    }
    serde_json::from_str(text).unwrap_or_else(|_| text.into())
}

/// What a tool was sent, as it is shown to the model again. Both formats want an object there, and an
/// endpoint that finds something else refuses the whole conversation.
fn shown_again(input: &Value) -> Value {
    if input.is_object() {
        input.clone()
    } else {
        json!({})
    }
}
