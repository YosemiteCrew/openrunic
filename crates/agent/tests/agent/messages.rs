//! The Messages API: what is sent, and what is made of every way it can come back.

use openrunic_agent::{Answer, Ended, Message, ModelError, ModelRequest, ToolCall, Usage};
use serde_json::{Value, json};

use super::support::{Listening, ask, client, events, question, question_with_tools, stream};

const MESSAGES: &str = "anthropic";

fn start() -> Value {
    json!({
        "type": "message_start",
        "message": {
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "content": [],
            "stop_reason": null,
            "usage": { "input_tokens": 25, "output_tokens": 1 },
        },
    })
}

fn begin(index: u64, block: Value) -> Value {
    json!({ "type": "content_block_start", "index": index, "content_block": block })
}

fn delta(index: u64, delta: Value) -> Value {
    json!({ "type": "content_block_delta", "index": index, "delta": delta })
}

fn text(index: u64, text: &str) -> Value {
    delta(index, json!({ "type": "text_delta", "text": text }))
}

fn arguments(index: u64, json: &str) -> Value {
    delta(
        index,
        json!({ "type": "input_json_delta", "partial_json": json }),
    )
}

fn over(reason: &str) -> [Value; 2] {
    [
        json!({
            "type": "message_delta",
            "delta": { "stop_reason": reason, "stop_sequence": null },
            "usage": { "output_tokens": 15 },
        }),
        json!({ "type": "message_stop" }),
    ]
}

/// A message with these events in it, that stopped for this reason.
fn message(inside: &[Value], reason: &str) -> Vec<Value> {
    let mut events = vec![start()];
    events.extend_from_slice(inside);
    events.extend(over(reason));
    events
}

/// Events the way this endpoint writes them, with their name in front.
fn named(events: &[Value]) -> String {
    let event = |event: &Value| {
        let name = event["type"].as_str().unwrap_or("message");
        format!("event: {name}\ndata: {event}\n\n")
    };
    events.iter().map(event).collect()
}

async fn comes(body: &str, size: usize) -> (String, Usage, Result<Answer, ModelError>) {
    let endpoint = Listening::new(vec![stream(body, size)]).await;
    let client = client(MESSAGES, &endpoint.address, &[]);
    ask(&*client, &question_with_tools("What is new?")).await
}

async fn answer(events: &[Value]) -> Result<Answer, ModelError> {
    comes(&named(events), 4096).await.2
}

/// What is sent when this is asked.
async fn sent(request: &ModelRequest) -> Value {
    let endpoint = Listening::new(vec![stream(&named(&message(&[], "end_turn")), 999)]).await;
    let client = client(MESSAGES, &endpoint.address, &[]);
    ask(&*client, request).await.2.unwrap();
    endpoint.asked()[0].body.clone()
}

fn wants(id: &str, name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        input,
    }
}

#[tokio::test]
async fn a_question_is_sent_as_the_format_has_it() {
    assert_eq!(
        sent(&question("What is \"new\"?\né")).await,
        json!({
            "model": "a-model",
            "max_tokens": 256,
            "system": [{ "type": "text", "text": "Be brief." }],
            "messages": [{
                "role": "user",
                "content": [{ "type": "text", "text": "What is \"new\"?\né" }],
            }],
            "stream": true,
        })
    );
}

#[tokio::test]
async fn tools_are_offered_under_names_the_format_allows() {
    let mut request = question_with_tools("What is new?");
    let tool = |name: &str, does: &str| {
        json!({
            "name": name,
            "description": does,
            "input_schema": {
                "type": "object",
                "properties": { "word": { "type": "string" } },
                "required": ["word"],
                "additionalProperties": false,
            },
        })
    };
    let body = sent(&request).await;
    assert_eq!(
        body["tools"],
        json!([
            tool("chart_search", "Does what chart.search does."),
            tool("messages_draftReply", "Does what messages.draftReply does."),
        ])
    );
    assert_eq!(body["tool_choice"], json!({ "type": "auto" }));
    request.must_call = true;
    assert_eq!(
        sent(&request).await["tool_choice"],
        json!({ "type": "any" })
    );
}

#[tokio::test]
async fn all_that_one_side_said_in_a_row_is_one_message() {
    let mut request = question_with_tools("What is new?");
    request
        .messages
        .push(Message::User("Use only these.".to_owned()));
    request.messages.push(Message::Assistant(Answer {
        text: "I will look.".to_owned(),
        calls: vec![
            wants("c1", "chart.search", json!({ "word": "a" })),
            wants("c2", "messages.draftReply", json!("no JSON")),
        ],
        ..Answer::default()
    }));
    for (call, output) in [
        ("c1", json!({ "n": 1.0 })),
        ("c2", json!({ "error": "failed" })),
    ] {
        let call = call.to_owned();
        request.messages.push(Message::ToolResult { call, output });
    }
    request.messages.push(Message::User("And now?".to_owned()));
    assert_eq!(
        sent(&request).await["messages"],
        json!([
            {
                "role": "user",
                "content": [
                    { "type": "text", "text": "What is new?" },
                    { "type": "text", "text": "Use only these." },
                ],
            },
            {
                "role": "assistant",
                "content": [
                    { "type": "text", "text": "I will look." },
                    { "type": "tool_use", "id": "c1", "name": "chart_search", "input": { "word": "a" } },
                    { "type": "tool_use", "id": "c2", "name": "messages_draftReply", "input": {} },
                ],
            },
            {
                "role": "user",
                "content": [
                    { "type": "tool_result", "tool_use_id": "c1", "content": "{\"n\":1}" },
                    { "type": "tool_result", "tool_use_id": "c2", "content": "{\"error\":\"failed\"}" },
                    { "type": "text", "text": "And now?" },
                ],
            },
        ])
    );
}

/// An answer in which the model thinks, says something and calls two tools.
fn thoughtful() -> Vec<Value> {
    message(
        &[
            begin(
                0,
                json!({ "type": "thinking", "thinking": "", "signature": "" }),
            ),
            json!({ "type": "ping" }),
            delta(
                0,
                json!({ "type": "thinking_delta", "thinking": "She asks " }),
            ),
            delta(
                0,
                json!({ "type": "thinking_delta", "thinking": "for Müller." }),
            ),
            delta(0, json!({ "type": "signature_delta", "signature": "c2ln" })),
            delta(0, json!({ "type": "signature_delta", "signature": "bmVk" })),
            json!({ "type": "content_block_stop", "index": 0 }),
            begin(
                1,
                json!({ "type": "redacted_thinking", "data": "b3BhcXVl" }),
            ),
            begin(2, json!({ "type": "text", "text": "" })),
            text(2, "I will "),
            text(2, "look für Sie \u{1f600}."),
            begin(
                3,
                json!({ "type": "tool_use", "id": "t1", "name": "chart_search", "input": {} }),
            ),
            arguments(3, ""),
            arguments(3, "{\"word\": \"M\\u00"),
            arguments(3, "fcller\"}"),
            begin(
                4,
                json!({ "type": "tool_use", "id": "t2", "name": "messages_draftReply", "input": {} }),
            ),
        ],
        "tool_use",
    )
}

#[tokio::test]
async fn a_stream_can_be_cut_anywhere() {
    let body = named(&thoughtful());
    let whole = comes(&body, body.len()).await;
    let answer = whole.2.as_ref().unwrap();
    assert_eq!(whole.0, "I will look für Sie \u{1f600}.");
    assert_eq!((whole.1.input_tokens, whole.1.output_tokens), (25, 15));
    assert_eq!(answer.text, whole.0);
    assert_eq!(
        answer.calls,
        [
            wants("t1", "chart.search", json!({ "word": "Müller" })),
            wants("t2", "messages.draftReply", json!({})),
        ]
    );
    assert_eq!(answer.ended, Ended::Complete);
    for body in [
        body.clone(),
        body.replace('\n', "\r\n"),
        body.replace('\n', "\r"),
    ] {
        for size in [1, 2, 3, 5, 7, 11, 64] {
            assert_eq!(comes(&body, size).await, whole, "in pieces of {size}");
        }
    }
}

#[tokio::test]
async fn what_a_model_thought_goes_back_to_it_exactly_as_it_came() {
    let answer = answer(&thoughtful()).await.unwrap();
    let mut request = question_with_tools("What is new?");
    request.messages.push(Message::Assistant(answer));
    assert_eq!(
        sent(&request).await["messages"][1],
        json!({
            "role": "assistant",
            "content": [
                { "type": "thinking", "thinking": "She asks for Müller.", "signature": "c2lnbmVk" },
                { "type": "redacted_thinking", "data": "b3BhcXVl" },
                { "type": "text", "text": "I will look für Sie \u{1f600}." },
                { "type": "tool_use", "id": "t1", "name": "chart_search", "input": { "word": "Müller" } },
                { "type": "tool_use", "id": "t2", "name": "messages_draftReply", "input": {} },
            ],
        })
    );
}

#[tokio::test]
async fn a_character_in_two_halves_is_one_character() {
    // Every kind of piece can be cut there.
    let half = |index: u64, kind: &str, field: &str, more: &str| {
        let delta = format!("{{\"type\":\"{kind}\",\"{field}\":\"{more}\"}}");
        format!(
            "data: {{\"type\":\"content_block_delta\",\"index\":{index},\"delta\":{delta}}}\n\n"
        )
    };
    let blocks = [
        begin(0, json!({ "type": "thinking", "thinking": "" })),
        begin(1, json!({ "type": "text", "text": "" })),
        begin(
            2,
            json!({ "type": "tool_use", "id": "t", "name": "chart_search", "input": {} }),
        ),
    ];
    let body = [
        events(&[start()]),
        events(&blocks),
        half(0, "thinking_delta", "thinking", "Frau \\ud842"),
        half(1, "text_delta", "text", "Frau \\ud842"),
        half(
            2,
            "input_json_delta",
            "partial_json",
            "{\\\"word\\\":\\\"\\ud842",
        ),
        half(0, "thinking_delta", "thinking", "\\udfb7野"),
        half(1, "text_delta", "text", "\\udfb7野"),
        half(2, "input_json_delta", "partial_json", "\\udfb7野\\\"}"),
        events(&over("tool_use")),
    ];
    let (said, _, answer) = comes(&body.concat(), 77).await;
    let answer = answer.unwrap();
    assert_eq!(said, "Frau \u{20bb7}野");
    assert_eq!(answer.text, said);
    assert_eq!(answer.calls[0].input, json!({ "word": "\u{20bb7}野" }));
    assert_eq!(answer.verbatim[0]["thinking"], said);
    assert_eq!(answer.verbatim[1]["text"], said);
    assert_eq!(answer.verbatim[2]["input"]["word"], "\u{20bb7}野");
}

#[tokio::test]
async fn a_part_can_come_whole() {
    let input = json!({ "word": "a" });
    let events = message(
        &[
            begin(0, json!({ "type": "text", "text": "I will look." })),
            begin(
                1,
                json!({ "type": "tool_use", "id": "t1", "name": "chart_search", "input": input }),
            ),
        ],
        "tool_use",
    );
    let (said, _, answer) = comes(&named(&events), 60).await;
    let answer = answer.unwrap();
    assert_eq!(said, "I will look.");
    assert_eq!(answer.calls, [wants("t1", "chart.search", input)]);
}

#[tokio::test]
async fn a_text_with_nothing_in_it_does_not_go_back() {
    // An endpoint may send one and refuses to be sent one.
    let events = message(
        &[
            begin(0, json!({ "type": "text", "text": "" })),
            text(0, " \n"),
            begin(
                1,
                json!({ "type": "tool_use", "id": "t1", "name": "chart_search", "input": {} }),
            ),
        ],
        "tool_use",
    );
    let answer = answer(&events).await.unwrap();
    assert_eq!(answer.text, " \n");
    let called = json!({ "type": "tool_use", "id": "t1", "name": "chart_search", "input": {} });
    assert_eq!(answer.verbatim, [called]);
}

#[tokio::test]
async fn what_a_model_sends_a_tool_can_be_anything() {
    for (json, input, again) in [
        ("null", Value::Null, json!({})),
        ("[1]", json!([1]), json!({})),
        ("{\"word\": \"pat", json!("{\"word\": \"pat"), json!({})),
        ("{\"word\": 1}", json!({ "word": 1 }), json!({ "word": 1 })),
    ] {
        let events = message(
            &[
                begin(
                    0,
                    json!({ "type": "tool_use", "id": "t1", "name": "no_such", "input": {} }),
                ),
                arguments(0, json),
            ],
            "tool_use",
        );
        let answer = answer(&events).await.unwrap();
        // Nobody offered this one, so the name is the one that came.
        assert_eq!(answer.calls, [wants("t1", "no_such", input)]);
        // An endpoint that finds something else than an object there refuses the conversation.
        assert_eq!(answer.verbatim[0]["input"], again);
    }
}

#[tokio::test]
async fn every_reason_to_stop_is_one_of_three() {
    let said = begin(0, json!({ "type": "text", "text": "Hello" }));
    let called = begin(
        1,
        json!({ "type": "tool_use", "id": "t", "name": "chart_search", "input": {} }),
    );
    for (reason, alone, with_a_call) in [
        ("end_turn", Ended::Complete, Ended::CutShort),
        ("stop_sequence", Ended::Complete, Ended::CutShort),
        ("a new word", Ended::Complete, Ended::CutShort),
        ("tool_use", Ended::Complete, Ended::Complete),
        ("max_tokens", Ended::CutShort, Ended::CutShort),
        (
            "model_context_window_exceeded",
            Ended::CutShort,
            Ended::CutShort,
        ),
        ("server_timeout", Ended::CutShort, Ended::CutShort),
        ("pause_turn", Ended::CutShort, Ended::CutShort),
        (
            "schema_enforcement_failed",
            Ended::CutShort,
            Ended::CutShort,
        ),
        ("refusal", Ended::Declined, Ended::Declined),
    ] {
        let words = message(std::slice::from_ref(&said), reason);
        assert_eq!(answer(&words).await.unwrap().ended, alone, "{reason}");
        // The format has one reason that lets a tool run.
        let call = message(&[said.clone(), called.clone()], reason);
        assert_eq!(answer(&call).await.unwrap().ended, with_a_call, "{reason}");
    }
}

#[tokio::test]
async fn an_answer_has_to_say_that_it_is_over() {
    let events = message(
        &[begin(0, json!({ "type": "text", "text": "Hello" }))],
        "end_turn",
    );
    let (last, before) = events.split_last().unwrap();
    let broke_off = Err(ModelError::BrokeOff);
    // Even a reason to stop is not the end.
    assert_eq!(answer(before).await, broke_off);
    assert_eq!(comes("", 1).await.2, broke_off);
    // And nor is an event that was cut off itself.
    let cut = named(before) + named(std::slice::from_ref(last)).trim_end();
    assert_eq!(comes(&cut, 50).await.2, broke_off);
    assert_eq!(answer(&events).await.unwrap().text, "Hello");
}

#[tokio::test]
async fn whatever_nobody_knows_yet_is_passed_over() {
    let events = message(
        &[
            json!({ "type": "a_new_event", "index": 0, "content_block": 5 }),
            begin(0, json!({ "type": "a_new_block", "data": { "a": [1] } })),
            delta(0, json!({ "type": "a_new_delta", "data": 1 })),
            begin(1, json!({ "type": "text", "text": "Hello" })),
            delta(1, json!({ "type": "citations_delta", "citation": {} })),
        ],
        "end_turn",
    );
    let answer = answer(&events).await.unwrap();
    assert_eq!(
        (answer.text.as_str(), answer.ended),
        ("Hello", Ended::Complete)
    );
    // It goes back with the rest: whoever sent it knows what it is.
    let new = json!({ "type": "a_new_block", "data": { "a": [1] } });
    assert_eq!(
        answer.verbatim,
        [new, json!({ "type": "text", "text": "Hello" })]
    );
}

/// What these events are counted as, the most that an answer to the same question can be counted as, and
/// whether the answer is used.
async fn counted(events: &[Value]) -> (Usage, Usage, bool) {
    let endpoint = Listening::new(vec![stream(&named(events), 60)]).await;
    let client = client(MESSAGES, &endpoint.address, &[]);
    let (_, usage, answer) = ask(&*client, &question_with_tools("What is new?")).await;
    (usage, endpoint.asked()[0].at_most(), answer.is_ok())
}

/// An empty message whose first and whose last event say this about what it came to.
fn costs(first: Value, last: Value) -> Vec<Value> {
    let mut events = message(&[], "end_turn");
    events[0]["message"]["usage"] = first;
    events[1]["usage"] = last;
    events
}

#[tokio::test]
async fn what_an_answer_came_to_counts_what_was_read_from_a_cache() {
    let usage = async |first: Value, last: Value| {
        let (usage, _, is_used) = counted(&costs(first, last)).await;
        assert!(is_used);
        (usage.input_tokens, usage.output_tokens)
    };
    let first = json!({ "input_tokens": 25, "output_tokens": 1 });
    assert_eq!(
        usage(first.clone(), json!({ "output_tokens": 15 })).await,
        (25, 15)
    );
    // The second time says all of it again and not what came on top.
    let last = json!({ "input_tokens": 30, "output_tokens": 15 });
    assert_eq!(usage(first.clone(), last).await, (30, 15));
    // Some have only counted then what they wrote, and say 0 for the rest.
    let last = json!({ "input_tokens": 0, "output_tokens": 15 });
    assert_eq!(usage(first.clone(), last).await, (25, 15));
    let cached = json!({
        "input_tokens": 5,
        "cache_creation_input_tokens": 100,
        "cache_read_input_tokens": 20,
        "output_tokens": 1,
    });
    assert_eq!(
        usage(cached, json!({ "output_tokens": 15 })).await,
        (125, 15)
    );
}

/// A budget would never be used up on an endpoint that keeps quiet about its tokens if they counted as
/// none.
#[tokio::test]
async fn an_answer_that_does_not_say_what_it_came_to_counts_as_the_longest_there_could_be() {
    let first = json!({ "input_tokens": 25, "output_tokens": 1 });
    let nothing = json!({ "input_tokens": 0, "output_tokens": 0 });
    let half = begin(0, json!({ "type": "text", "text": "The first half of" }));
    for events in [
        costs(Value::Null, Value::Null),
        costs(json!({ "input_tokens": 25 }), Value::Null),
        costs(Value::Null, json!({ "output_tokens": 15 })),
        // Nobody answers a question without having read it, or without having written anything.
        costs(nothing.clone(), json!({ "output_tokens": 15 })),
        costs(first.clone(), nothing),
        // The one token at the beginning is not what was written in the end.
        costs(first.clone(), Value::Null),
        costs(first, json!({ "output_tokens": null })),
        // The numbers at the beginning are from before anything was written, so they say nothing about an
        // answer that breaks off.
        vec![start(), half, text(0, " it")],
    ] {
        let (usage, most, is_used) = counted(&events).await;
        assert_eq!(usage, most, "{events:?}");
        let is_whole = events.last() == Some(&json!({ "type": "message_stop" }));
        assert_eq!(is_used, is_whole, "{events:?}");
        assert_eq!(most.output_tokens, 256);
        assert!(most.input_tokens > 200, "{most:?}");
    }
    // Nobody has to say it.
    let without = json!({ "type": "message_stop" });
    assert_eq!(answer(&[without]).await, Ok(Answer::default()));
}

#[tokio::test]
async fn an_error_in_the_middle_of_an_answer_ends_it() {
    for (error, status, kind) in [
        (
            json!({ "type": "overloaded_error", "message": "Told" }),
            529,
            Some("overloaded_error"),
        ),
        (json!({ "type": "Told", "message": "Told" }), 500, None),
        (json!("Told"), 500, None),
    ] {
        let events = [
            start(),
            begin(0, json!({ "type": "text", "text": "The first half" })),
            json!({ "type": "error", "error": error }),
            text(0, " of it"),
        ];
        let (said, _, answer) = comes(&named(&events), 60).await;
        assert_eq!(said, "The first half");
        let answer = answer.unwrap_err();
        assert_eq!(answer, ModelError::Refused { status, kind });
        assert!(!answer.to_string().contains("Told"));
    }
}

#[tokio::test]
async fn what_the_format_does_not_allow_is_not_guessed_at() {
    let unreadable = |what| Err(ModelError::Unreadable(what));
    let begins = named(&[start()]);
    for line in [
        "{not json",
        "[]",
        "{\"index\": 0}",
        "{\"type\": \"content_block_start\"}",
    ] {
        let body = format!("{begins}data: {line}\n\n{}", named(&over("end_turn")));
        let came = comes(&body, 60).await.2;
        assert_eq!(
            came,
            unreadable("part of it is not what the format allows"),
            "{line}"
        );
    }
    let mut events = message(&[text(3, "Hello")], "end_turn");
    assert_eq!(
        answer(&events).await,
        unreadable("part of it has no beginning")
    );
    events[1] = begin(3, json!({ "type": "text", "text": "Hello" }));
    assert!(answer(&events).await.is_ok());
}
