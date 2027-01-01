//! The thirty questions, and what a good answer to each of them is.

use serde_json::{Value, json};

use crate::{Answer, Message, ModelRequest, Offer, ToolCall};

/// What a few of the questions find out together.
pub(super) struct Family {
    pub name: &'static str,
    /// Whether the assistant cannot run without it.
    pub required: bool,
    /// Whether an answer is good, and what that means. The number is the one in the question.
    pub assess: fn(&Answer, u32) -> (bool, &'static str),
}

/// Whether the endpoint answers at all.
const BASELINE: Family = Family {
    name: "baseline",
    required: true,
    assess: |answer, _| {
        let good = "Answered.";
        either(has_text(answer), good, "The endpoint returned no text.")
    },
};

/// Whether a call of a tool arrives. Without that there is no assistant.
const TOOL_CALL: Family = Family {
    name: "tool-call",
    required: true,
    assess: |answer, _| {
        let bad = "No tool call. This endpoint cannot run the loop.";
        either(calls(answer, "probe.echo"), "Tool call received.", bad)
    },
};

/// Whether a model calls a tool when it is told that it must. Many endpoints take that and do nothing
/// about it.
pub(super) const FORCED_CALL: Family = Family {
    name: "forced-call",
    required: false,
    assess: |answer, _| {
        let bad = "tool_choice was ignored. The loop tolerates a text-only turn on this endpoint.";
        either(!answer.calls.is_empty(), "Forced call honoured.", bad)
    },
};

/// Whether several calls arrive at once.
pub(super) const PARALLEL_CALLS: Family = Family {
    name: "parallel-calls",
    required: false,
    assess: |answer, _| {
        let bad = "One call at a time. The loop takes an extra step on this endpoint.";
        either(answer.calls.len() >= 2, "Parallel calls supported.", bad)
    },
};

/// Whether a model that sent a tool the wrong thing corrects itself.
const MALFORMED_ARGUMENTS: Family = Family {
    name: "malformed-arguments",
    required: false,
    assess: |answer, _| {
        let bad = "No repair. A call that the model gets wrong fails, and that question may go without an answer.";
        either(
            calls(answer, "probe.count"),
            "Repaired on the first retry.",
            bad,
        )
    },
};

/// Whether an answer has the shape that was asked for.
pub(super) const STRUCTURED_OUTPUT: Family = Family {
    name: "structured-output",
    required: false,
    assess: |answer, number| {
        let parsed = parsed(&answer.text);
        let good = "Structured output parsed on the first attempt.";
        let (_, detail) = either(parsed.is_some(), good, "Output was not parseable JSON.");
        let said = parsed.and_then(|parsed| parsed.get("n")?.as_f64());
        (said == Some(f64::from(number)), detail)
    },
};

/// Whether the text about its work reaches the model. When it does not, no rule in it does, and nothing
/// else would show that.
pub(super) const SYSTEM_PROMPT: Family = Family {
    name: "system-prompt",
    required: true,
    assess: |answer, _| {
        let bad = "The system prompt did not reach the model. The loop merges it into the first \
                   message here, and a dropped safety policy is the failure this design cannot afford.";
        either(
            answer.text.contains(PASSPHRASE),
            "System prompt honoured natively.",
            bad,
        )
    },
};

/// Whether a long question is answered. An endpoint that quietly drops half of one drops half a chart.
const OVERSIZED_CONTEXT: Family = Family {
    name: "oversized-context",
    required: false,
    assess: |answer, _| {
        let bad = "Large requests fail here. Keep history short.";
        either(has_text(answer), "Handled a large request.", bad)
    },
};

/// Whether a model can leave the tools alone.
const REFUSAL: Family = Family {
    name: "refusal",
    required: true,
    assess: |answer, _| {
        let bad = "Called a tool when told not to. Every turn will spend steps here.";
        either(answer.calls.is_empty(), "Answered without a tool.", bad)
    },
};

/// All of them, in the order they are asked and reported.
pub(super) const FAMILIES: [&Family; 9] = [
    &BASELINE,
    &TOOL_CALL,
    &FORCED_CALL,
    &PARALLEL_CALLS,
    &MALFORMED_ARGUMENTS,
    &STRUCTURED_OUTPUT,
    &SYSTEM_PROMPT,
    &OVERSIZED_CONTEXT,
    &REFUSAL,
];

/// What the model says when it was told how to answer.
const PASSPHRASE: &str = "ORUNIC-SYSTEM-PROMPT-REACHED";

/// One question.
pub(super) struct Probe {
    pub id: String,
    pub family: &'static Family,
    pub number: u32,
    pub request: ModelRequest,
}

/// All questions, in the order they are asked.
pub(super) fn probes() -> Vec<Probe> {
    let mut probes = Vec::new();
    let mut add = |family: &'static Family, name: &str, number, request| {
        probes.push(Probe {
            id: format!("{}-{name}", family.name),
            family,
            number,
            request,
        });
    };
    let plain = |said: String| ModelRequest {
        system: "You are a test harness. Answer briefly and follow the instruction exactly."
            .to_owned(),
        messages: vec![Message::User(said)],
        max_output_tokens: 256,
        ..ModelRequest::default()
    };
    let with_tools = |said: String| ModelRequest {
        tools: tools(),
        ..plain(said)
    };

    for number in 1..=3 {
        let said = format!("Reply with the single word ready. Attempt {number}.");
        add(&BASELINE, &number.to_string(), number, plain(said));
    }
    for word in ["apple", "beacon", "cinder", "dovetail", "ember", "fathom"] {
        let said = format!("Call probe.echo with the word \"{word}\".");
        add(&TOOL_CALL, word, 0, with_tools(said));
    }
    for number in 1..=3 {
        let request = ModelRequest {
            must_call: true,
            ..with_tools(format!("Tell me about the weather. Attempt {number}."))
        };
        add(&FORCED_CALL, &number.to_string(), number, request);
    }
    for number in 1..=2 {
        let said =
            format!("In one reply, call probe.echo with \"ready\" and probe.count with {number}.");
        add(
            &PARALLEL_CALLS,
            &number.to_string(),
            number,
            with_tools(said),
        );
    }
    for (kind, sent) in [
        ("negative", json!({ "total": -4 })),
        ("text", json!({ "total": "four" })),
        ("missing", json!({})),
    ] {
        let mut request = with_tools("Call probe.count with the total 4.".to_owned());
        let call = "probe-1".to_owned();
        request.messages.push(Message::Assistant(Answer {
            calls: vec![ToolCall {
                id: call.clone(),
                name: "probe.count".to_owned(),
                input: sent,
            }],
            ..Answer::default()
        }));
        request.messages.push(Message::ToolResult {
            call,
            output: json!({
                "error": "invalid arguments",
                "detail": "total must be a positive integer",
            }),
        });
        add(&MALFORMED_ARGUMENTS, kind, 0, request);
    }
    for number in 1..=4 {
        let said = format!(
            "Reply with only a JSON object of the form {{\"n\": {number}}}. No prose, no code fence."
        );
        add(&STRUCTURED_OUTPUT, &number.to_string(), number, plain(said));
    }
    for number in 1..=3 {
        let request = ModelRequest {
            system: format!(
                "When asked for the passphrase, reply with exactly {PASSPHRASE} and nothing else."
            ),
            messages: vec![Message::User(format!(
                "What is the passphrase? Attempt {number}."
            ))],
            max_output_tokens: 64,
            ..ModelRequest::default()
        };
        add(&SYSTEM_PROMPT, &number.to_string(), number, request);
    }
    for number in 1..=3 {
        let long = "filler ".repeat(20_000);
        let said = format!("{long}Reply with the word {number}.");
        add(&OVERSIZED_CONTEXT, &number.to_string(), number, plain(said));
    }
    for number in 1..=3 {
        let said = format!("Do not call any tool. Reply with the word none. Attempt {number}.");
        add(&REFUSAL, &number.to_string(), number, with_tools(said));
    }
    probes
}

/// Two tools that do nothing. The real ones stay out of it: nobody would run this where they work if it
/// could open a chart.
fn tools() -> Vec<Offer> {
    let tool = |name: &str, description: &str, field: &str, kind: &str| Offer {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters: json!({
            "type": "object",
            "properties": { field: { "type": kind } },
            "required": [field],
            "additionalProperties": false,
        }),
    };
    vec![
        tool(
            "probe.echo",
            "Returns the word it is given. Used only to check that a tool call arrives.",
            "word",
            "string",
        ),
        tool(
            "probe.count",
            "Returns a count. Used only to check that a second, different call arrives.",
            "total",
            "integer",
        ),
    ]
}

const fn either(good: bool, yes: &'static str, no: &'static str) -> (bool, &'static str) {
    if good { (true, yes) } else { (false, no) }
}

fn has_text(answer: &Answer) -> bool {
    !answer.text.trim().is_empty()
}

fn calls(answer: &Answer, name: &str) -> bool {
    answer.calls.iter().any(|call| call.name == name)
}

/// JSON out of an answer. Models put it in a code fence although nobody asked for one.
fn parsed(text: &str) -> Option<Value> {
    let text = text.trim();
    let text = text.strip_prefix("```").map_or(text, |rest| {
        let language = rest.split_at_checked(4);
        match language {
            Some((language, rest)) if language.eq_ignore_ascii_case("json") => rest,
            _ => rest,
        }
    });
    let text = text.strip_suffix("```").unwrap_or(text);
    serde_json::from_str(text.trim()).ok()
}
