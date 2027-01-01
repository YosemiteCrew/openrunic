//! The Anthropic Messages API.

use std::{collections::VecDeque, mem};

use futures_util::TryFutureExt;
use reqwest::header::HeaderName;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{
    Offered, arguments, body, came_to,
    endpoint::{Decoder, Endpoint, Reading, refusal},
    halves::{self, Shown, joined},
    sent_name, shown_again,
};
use crate::{
    Answer, Ended, Message, Misconfigured, ModelClient, ModelError, ModelRequest, ModelSettings,
    Piece, Pieces, ToolCall, Usage, hash::written,
};

/// The version of the format. Nothing that is sent or read here differs in a later one, and this is
/// the one every endpoint that speaks the format knows.
const VERSION: &str = "2023-06-01";

/// Asks a model over the Messages API.
pub(super) struct Messages {
    endpoint: Endpoint,
    model: String,
}

impl Messages {
    pub fn new(model: &ModelSettings) -> Result<Self, Misconfigured> {
        let version = ("anthropic-version", VERSION.to_owned());
        let key = model.key.as_ref();
        let key = key.map(|key| ("x-api-key", key.reveal().to_owned()));
        let headers = [version].into_iter().chain(key);
        let headers = headers.map(|(name, value)| (HeaderName::from_static(name), value));
        Ok(Self {
            endpoint: Endpoint::new(model, "/messages", headers)?,
            model: model.model.clone(),
        })
    }
}

impl ModelClient for Messages {
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a> {
        Box::pin(
            async move {
                let body = body(asked(&self.model, request));
                let begin = || Arrived::new(request);
                self.endpoint.open(&body, begin).await
            }
            .map_ok(Reading::pieces)
            .try_flatten_stream(),
        )
    }
}

/// What an endpoint is asked.
fn asked(model: &str, request: &ModelRequest) -> Value {
    // Whatever one side said in a row is one message. The results of tools are something the model is
    // told, and all of those it asked for at once have to come back at once.
    let mut said = Vec::<(&str, Vec<Value>)>::new();
    for message in &request.messages {
        let (role, parts) = match message {
            Message::User(text) => ("user", vec![json!({ "type": "text", "text": text })]),
            Message::Assistant(answer) => ("assistant", parts(answer)),
            Message::ToolResult { call, output } => (
                "user",
                vec![json!({
                    "type": "tool_result",
                    "tool_use_id": call,
                    "content": written(output),
                })],
            ),
        };
        match said.last_mut() {
            Some((last, all)) if *last == role => all.extend(parts),
            _ => said.push((role, parts)),
        }
    }
    let said = said.into_iter();
    let messages = said.map(|(role, content)| json!({ "role": role, "content": content }));
    let messages: Value = messages.collect();
    let tools = request.tools.iter().map(|tool| {
        json!({
            "name": sent_name(&tool.name),
            "description": tool.description,
            "input_schema": tool.parameters,
        })
    });
    let choice = if request.must_call { "any" } else { "auto" };
    let with_tools = !request.tools.is_empty();
    json!({
        "model": model,
        "max_tokens": request.max_output_tokens,
        "system": [{ "type": "text", "text": request.system }],
        "messages": messages,
        "tools": with_tools.then(|| tools.collect::<Value>()),
        "tool_choice": with_tools.then(|| json!({ "type": choice })),
        "stream": true,
    })
}

/// An answer, as it is shown to the model again. What came from here goes back exactly as it came: a
/// model that thought before it called a tool refuses to go on when that is missing or was changed.
fn parts(answer: &Answer) -> Vec<Value> {
    if !answer.verbatim.is_empty() {
        return answer.verbatim.clone();
    }
    let text = (!answer.text.is_empty()).then(|| json!({ "type": "text", "text": answer.text }));
    let calls = answer.calls.iter().map(|call| {
        json!({
            "type": "tool_use",
            "id": call.id,
            "name": sent_name(&call.name),
            "input": shown_again(&call.input),
        })
    });
    text.into_iter().chain(calls).collect()
}

/// An event of the stream. Kinds that are not here are skipped, as the format asks for: there will
/// be more of them.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    MessageStart {
        message: Value,
    },
    ContentBlockStart {
        index: u64,
        content_block: Map<String, Value>,
    },
    ContentBlockDelta {
        index: u64,
        delta: Delta,
    },
    MessageDelta {
        delta: Value,
        #[serde(default)]
        usage: Value,
    },
    MessageStop,
    Error {
        error: Value,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Delta {
    #[serde(rename = "text_delta")]
    Text { text: String },
    #[serde(rename = "input_json_delta")]
    Arguments { partial_json: String },
    #[serde(rename = "thinking_delta")]
    Thinking { thinking: String },
    #[serde(rename = "signature_delta")]
    Signature { signature: String },
    #[serde(other)]
    Other,
}

/// One part of an answer: text, a call, or what the model thought.
struct Part {
    index: u64,
    content: Map<String, Value>,
    arguments: String,
}

impl Part {
    fn text(&self, name: &str) -> &str {
        let text = self.content.get(name).and_then(Value::as_str);
        text.unwrap_or_default()
    }

    fn add(&mut self, name: &str, more: &str) {
        match self.content.get_mut(name) {
            Some(Value::String(text)) => text.push_str(more),
            _ => {
                self.content.insert(name.to_owned(), more.into());
            }
        }
    }
}

/// An answer, as far as it has arrived.
struct Arrived {
    offered: Offered,
    parts: Vec<Part>,
    shown: Shown,
    usage: Usage,
    reason: Option<String>,
    over: bool,
}

impl Arrived {
    fn new(request: &ModelRequest) -> Self {
        Self {
            offered: Offered::new(&request.tools),
            parts: Vec::new(),
            shown: Shown::default(),
            usage: Usage::default(),
            reason: None,
            over: false,
        }
    }

    /// Notes what the answer has come to so far. It is given twice, and the second time may leave out
    /// what it said the first time, or say 0 for what was read.
    fn count(&mut self, usage: Option<&Value>) {
        let count = |name| usage?.get(name)?.as_u64();
        let read = [
            "input_tokens",
            "cache_creation_input_tokens",
            "cache_read_input_tokens",
        ];
        let read = read.into_iter().filter_map(count);
        let read = read.fold(0, u64::saturating_add);
        if read > 0 {
            self.usage.input_tokens = read;
        }
        if let Some(wrote) = count("output_tokens") {
            self.usage.output_tokens = wrote;
        }
    }

    fn show(&mut self, text: &str, ready: &mut VecDeque<Piece>) {
        let text = self.shown.next(text);
        if !text.is_empty() {
            ready.push_back(Piece::Text(text));
        }
    }
}

impl Decoder for Arrived {
    fn take(&mut self, data: &str, ready: &mut VecDeque<Piece>) -> Result<bool, ModelError> {
        let event = halves::read(data)
            .map_err(|_| ModelError::Unreadable("part of it is not what the format allows"))?;
        match event {
            // This is from before anything was written, and an answer that breaks off has cost more. So it
            // is only handed on with what comes at the end, and what it says was written counts for nothing.
            Event::MessageStart { message } => {
                self.count(message.get("usage"));
                self.usage.output_tokens = 0;
            }
            Event::ContentBlockStart {
                index,
                content_block,
            } => {
                let part = Part {
                    index,
                    content: content_block,
                    arguments: String::new(),
                };
                if part.text("type") == "text" {
                    self.show(part.text("text"), ready);
                }
                self.parts.push(part);
            }
            Event::ContentBlockDelta { index, delta } => {
                let part = self.parts.iter_mut().rfind(|part| part.index == index);
                let part = part.ok_or(ModelError::Unreadable("part of it has no beginning"))?;
                match delta {
                    Delta::Text { text } => {
                        part.add("text", &text);
                        self.show(&text, ready);
                    }
                    Delta::Arguments { partial_json } => part.arguments += &partial_json,
                    Delta::Thinking { thinking } => part.add("thinking", &thinking),
                    Delta::Signature { signature } => part.add("signature", &signature),
                    Delta::Other => {}
                }
            }
            Event::MessageDelta { delta, usage } => {
                if let Some(reason) = delta.get("stop_reason").and_then(Value::as_str) {
                    self.reason = Some(reason.to_owned());
                }
                self.count(Some(&usage));
                ready.extend(came_to(self.usage));
            }
            Event::MessageStop => self.over = true,
            Event::Error { error } => return Err(refusal(None, &error)),
            Event::Other => {}
        }
        Ok(self.over)
    }

    fn finish(&mut self) -> Result<Answer, ModelError> {
        if !self.over {
            return Err(ModelError::BrokeOff);
        }
        let mut answer = Answer::default();
        for mut part in mem::take(&mut self.parts) {
            part.content.values_mut().for_each(halves::settle);
            match part.text("type") {
                "text" => {
                    answer.text += part.text("text");
                    // A text with nothing in it is allowed to come and not allowed to go back.
                    if part.text("text").trim().is_empty() {
                        continue;
                    }
                }
                "tool_use" => {
                    let input = match part.content.get("input") {
                        // A call can come whole, and then its arguments came with its beginning.
                        Some(input) if part.arguments.is_empty() => input.clone(),
                        _ => arguments(&joined(&part.arguments)),
                    };
                    let again = shown_again(&input);
                    answer.calls.push(ToolCall {
                        id: part.text("id").to_owned(),
                        name: self.offered.name(part.text("name")),
                        input,
                    });
                    part.content.insert("input".to_owned(), again);
                }
                _ => {}
            }
            answer.verbatim.push(Value::Object(part.content));
        }
        answer.ended = match self.reason.as_deref() {
            Some("tool_use") => Ended::Complete,
            Some("refusal") => Ended::Declined,
            Some(
                "max_tokens"
                | "model_context_window_exceeded"
                | "server_timeout"
                | "pause_turn"
                | "schema_enforcement_failed",
            ) => Ended::CutShort,
            // The format says to run a tool for one reason only. An answer that asks for one and gives
            // another reason has not said all it had to.
            _ if !answer.calls.is_empty() => Ended::CutShort,
            _ => Ended::Complete,
        };
        Ok(answer)
    }
}
