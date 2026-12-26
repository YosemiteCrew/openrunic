//! Chat completions in the format of OpenAI, which local servers and most providers speak.

use std::{collections::VecDeque, mem};

use futures_util::TryFutureExt;
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Offered, arguments, body,
    endpoint::{Decoder, Endpoint, Reading, refusal},
    halves::{self, Shown, joined},
    sent_name, shown_again,
};
use crate::{
    Answer, Ended, Message, Misconfigured, ModelClient, ModelError, ModelRequest, ModelSettings,
    Piece, Pieces, ToolCall, Usage, hash::written,
};

/// Asks a model over chat completions.
pub(super) struct ChatCompletions {
    endpoint: Endpoint,
    model: String,
}

impl ChatCompletions {
    pub fn new(model: &ModelSettings) -> Result<Self, Misconfigured> {
        let key = model.key.as_ref();
        let key = key.map(|key| (AUTHORIZATION, format!("Bearer {}", key.reveal())));
        Ok(Self {
            endpoint: Endpoint::new(model, "/chat/completions", key)?,
            model: model.model.clone(),
        })
    }

    async fn open(&self, request: &ModelRequest) -> Result<Reading<Arrived>, ModelError> {
        let ask = |counted| {
            let body = body(asked(&self.model, request, counted));
            async move { self.endpoint.open(&body, || Arrived::new(request)).await }
        };
        // Without being asked for it an endpoint does not say what an answer came to, and then the
        // budget would count nothing. One that does not know the question may refuse it, and is asked
        // without.
        match ask(true).await {
            Err(ModelError::Refused {
                status: 400 | 422, ..
            }) => ask(false).await,
            opened => opened,
        }
    }
}

impl ModelClient for ChatCompletions {
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a> {
        let answer = self.open(request).map_ok(Reading::pieces);
        Box::pin(answer.try_flatten_stream())
    }
}

/// What an endpoint is asked. `counted` asks it to say what the answer came to.
fn asked(model: &str, request: &ModelRequest, counted: bool) -> Value {
    let system = json!({ "role": "system", "content": request.system });
    let messages = request.messages.iter().map(|message| match message {
        Message::User(text) => json!({ "role": "user", "content": text }),
        Message::Assistant(answer) => said(answer),
        Message::ToolResult { call, output } => json!({
            "role": "tool",
            "tool_call_id": call,
            "content": written(output),
        }),
    });
    let tools = request.tools.iter().map(|tool| {
        let function = json!({
            "name": sent_name(&tool.name),
            "description": tool.description,
            "parameters": tool.parameters,
        });
        json!({ "type": "function", "function": function })
    });
    let messages: Value = [system].into_iter().chain(messages).collect();
    let choice = if request.must_call {
        "required"
    } else {
        "auto"
    };
    let with_tools = !request.tools.is_empty();
    json!({
        "model": model,
        "max_tokens": request.max_output_tokens,
        "messages": messages,
        "tools": with_tools.then(|| tools.collect::<Value>()),
        "tool_choice": with_tools.then_some(choice),
        "stream": true,
        "stream_options": counted.then(|| json!({ "include_usage": true })),
    })
}

/// An answer, as it is shown to the model again: what it said and everything it asked for, in one
/// message.
fn said(answer: &Answer) -> Value {
    let text = (!answer.text.is_empty()).then_some(&answer.text);
    if answer.calls.is_empty() {
        return json!({ "role": "assistant", "content": text });
    }
    let calls = answer.calls.iter().map(|call| {
        let function = json!({
            "name": sent_name(&call.name),
            "arguments": written(&shown_again(&call.input)),
        });
        json!({ "id": call.id, "type": "function", "function": function })
    });
    let calls: Value = calls.collect();
    json!({ "role": "assistant", "content": text, "tool_calls": calls })
}

/// One event of the stream.
#[derive(Deserialize)]
struct Chunk {
    choices: Option<Vec<Choice>>,
    #[serde(default)]
    usage: Value,
    /// Endpoints report that something went wrong in one of these two ways.
    error: Option<Value>,
    object: Option<String>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Delta {
    content: Option<String>,
    refusal: Option<String>,
    tool_calls: Option<Vec<CallPiece>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CallPiece {
    index: Option<u64>,
    id: Option<String>,
    function: Option<FunctionPiece>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct FunctionPiece {
    name: Option<String>,
    arguments: Option<String>,
}

/// A call, as far as it has arrived.
#[derive(Default)]
struct Call {
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
}

/// An answer, as far as it has arrived.
struct Arrived {
    offered: Offered,
    /// How many messages there were before it, which makes the names of its calls its own.
    before: usize,
    text: String,
    shown: Shown,
    calls: Vec<Call>,
    reason: Option<String>,
    declined: bool,
}

impl Arrived {
    fn new(request: &ModelRequest) -> Self {
        Self {
            offered: Offered::new(&request.tools),
            before: request.messages.len(),
            text: String::new(),
            shown: Shown::default(),
            calls: Vec::new(),
            reason: None,
            declined: false,
        }
    }

    fn add(&mut self, piece: CallPiece) {
        let function = piece.function.unwrap_or_default();
        let given = |text: Option<String>| text.filter(|text| !text.is_empty());
        let (id, name) = (given(piece.id), given(function.name));

        // Every piece should say which call it belongs to. There are endpoints that give all calls the
        // same number, and those are told apart by a name that comes with another id. There are some
        // that give none, and there a name begins a call.
        let belongs = |call: &Call| match (piece.index, &id) {
            (Some(index), Some(id)) if name.is_some() => {
                call.index == Some(index) && (call.id == *id || call.id.is_empty())
            }
            (Some(index), _) => call.index == Some(index),
            (None, Some(id)) => call.id == *id,
            (None, None) => name.is_none(),
        };
        let place = self.calls.iter().rposition(belongs).unwrap_or_else(|| {
            self.calls.push(Call {
                index: piece.index,
                ..Call::default()
            });
            self.calls.len() - 1
        });
        if let Some(call) = self.calls.get_mut(place) {
            grow(&mut call.id, id);
            grow(&mut call.name, name);
            call.arguments += &function.arguments.unwrap_or_default();
        }
    }
}

/// Adds a piece to a word. Some endpoints cut words, and some say the whole word every time.
fn grow(word: &mut String, piece: Option<String>) {
    if let Some(piece) = piece.filter(|piece| piece != word) {
        word.push_str(&piece);
    }
}

impl Decoder for Arrived {
    fn take(&mut self, data: &str, ready: &mut VecDeque<Piece>) -> Result<bool, ModelError> {
        if data.trim() == "[DONE]" {
            // An endpoint that says that this was all has said why it stopped, or has no other reason.
            self.reason.get_or_insert_default();
            return Ok(true);
        }
        let chunk: Chunk = halves::read(data)
            .map_err(|_| ModelError::Unreadable("part of it is not what the format allows"))?;
        if let Some(error) = &chunk.error {
            return Err(refusal(None, error));
        }
        if chunk.object.as_deref() == Some("error") {
            return Err(refusal(None, &halves::read(data).unwrap_or_default()));
        }
        // One answer is asked for, so there is one choice. The event that says what it came to has none.
        if let Some(choice) = chunk.choices.into_iter().flatten().next() {
            let Delta {
                content,
                refusal,
                tool_calls,
            } = choice.delta;
            let content = content.unwrap_or_default();
            self.text += &content;
            let shown = self.shown.next(&content);
            if !shown.is_empty() {
                ready.push_back(Piece::Text(shown));
            }
            self.declined |= refusal.is_some_and(|refusal| !refusal.is_empty());
            for piece in tool_calls.into_iter().flatten() {
                self.add(piece);
            }
            self.reason = choice.finish_reason.or(self.reason.take());
        }
        if chunk.usage.is_object() {
            let count = |name| chunk.usage.get(name).and_then(Value::as_u64);
            ready.push_back(Piece::Usage(Usage {
                input_tokens: count("prompt_tokens").unwrap_or_default(),
                output_tokens: count("completion_tokens").unwrap_or_default(),
            }));
        }
        Ok(false)
    }

    fn finish(&mut self) -> Result<Answer, ModelError> {
        let reason = self.reason.take().ok_or(ModelError::BrokeOff)?;
        let calls = mem::take(&mut self.calls).into_iter().enumerate();
        let calls = calls.map(|(place, call)| {
            if call.name.is_empty() {
                return Err(ModelError::Unreadable("it asks for a tool without a name"));
            }
            let id = if call.id.is_empty() {
                format!("call_{}_{place}", self.before)
            } else {
                call.id
            };
            Ok(ToolCall {
                id,
                name: self.offered.name(&call.name),
                input: arguments(&joined(&call.arguments)),
            })
        });
        Ok(Answer {
            text: joined(&self.text),
            calls: calls.collect::<Result<_, _>>()?,
            ended: match reason.as_str() {
                "content_filter" => Ended::Declined,
                _ if self.declined => Ended::Declined,
                "length" | "model_length" | "abort" | "error" => Ended::CutShort,
                // Everything else is a model that had finished. Endpoints have many words for that.
                _ => Ended::Complete,
            },
            verbatim: Vec::new(),
        })
    }
}
