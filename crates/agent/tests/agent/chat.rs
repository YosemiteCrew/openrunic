//! The chat completions format: what is sent, and what is made of every way it can come back.

use openrunic_agent::{Answer, Ended, Message, ModelError, ModelRequest, ToolCall, Usage};
use serde_json::{Value, json};

use super::support::{
    Listening, ask, client, events, question, question_with_tools, refusal, stream,
};

const CHAT: &str = "openai-compatible";

/// One event with a piece of the answer.
fn piece(delta: Value) -> Value {
    json!({
        "id": "x",
        "object": "chat.completion.chunk",
        "choices": [{ "index": 0, "delta": delta, "finish_reason": null }],
    })
}

fn text(text: &str) -> Value {
    piece(json!({ "content": text }))
}

fn call(call: Value) -> Value {
    piece(json!({ "tool_calls": [call] }))
}

fn stop(reason: &str) -> Value {
    json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": reason }] })
}

fn came_to(read: u64, wrote: u64) -> Value {
    json!({ "choices": [], "usage": { "prompt_tokens": read, "completion_tokens": wrote } })
}

/// Everything that comes of a stream like this.
async fn comes(stream: Vec<u8>) -> (String, Usage, Result<Answer, ModelError>) {
    let endpoint = Listening::new(vec![stream]).await;
    let client = client(CHAT, &endpoint.address, &[]);
    ask(&*client, &question_with_tools("What is new?")).await
}

/// The answer that comes of these events, once `[DONE]` is behind them.
async fn answer(of: &[Value]) -> Result<Answer, ModelError> {
    let body = events(of) + "data: [DONE]\n\n";
    comes(stream(&body, body.len())).await.2
}

fn wants(id: &str, name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        input,
    }
}

/// What is sent when this is asked.
async fn sent(request: &ModelRequest) -> Value {
    let endpoint = Listening::new(vec![stream("data: [DONE]\n\n", 99)]).await;
    let client = client(CHAT, &endpoint.address, &[]);
    ask(&*client, request).await.2.unwrap();
    endpoint.asked()[0].body.clone()
}

#[tokio::test]
async fn a_question_is_sent_as_the_format_has_it() {
    assert_eq!(
        sent(&question("What is \"new\"?\né")).await,
        json!({
            "model": "a-model",
            "max_tokens": 256,
            "messages": [
                { "role": "system", "content": "Be brief." },
                { "role": "user", "content": "What is \"new\"?\né" },
            ],
            "stream": true,
            "stream_options": { "include_usage": true },
        })
    );
}

#[tokio::test]
async fn tools_are_offered_under_names_the_format_allows() {
    let mut request = question_with_tools("What is new?");
    let tool = |name: &str, does: &str| {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": does,
                "parameters": {
                    "type": "object",
                    "properties": { "word": { "type": "string" } },
                    "required": ["word"],
                    "additionalProperties": false,
                },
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
    assert_eq!(body["tool_choice"], "auto");
    request.must_call = true;
    assert_eq!(sent(&request).await["tool_choice"], "required");
}

#[tokio::test]
async fn a_conversation_goes_back_with_what_the_model_said_before_what_came_of_it() {
    let mut request = question_with_tools("What is new?");
    request.messages.extend([
        Message::Assistant(Answer {
            text: "I will look.".to_owned(),
            calls: vec![
                wants("c1", "chart.search", json!({ "word": "a", "n": 1.0 })),
                // What was no object goes back as one with nothing in it, which every endpoint takes.
                wants("c2", "messages.draftReply", json!("{\"word\": \"b")),
            ],
            // This belongs to another format and stays here.
            verbatim: vec![json!({ "type": "thinking" })],
            ..Answer::default()
        }),
        Message::ToolResult {
            call: "c1".to_owned(),
            output: json!({ "rows": [], "n": 1.0 }),
        },
        Message::ToolResult {
            call: "c2".to_owned(),
            output: json!({ "error": "failed" }),
        },
        Message::Assistant(Answer {
            text: "Nothing.".to_owned(),
            ..Answer::default()
        }),
        Message::User("Look again.".to_owned()),
        Message::Assistant(Answer {
            calls: vec![wants("c3", "chart.search", json!({}))],
            ..Answer::default()
        }),
    ]);
    let called = |id: &str, name: &str, arguments: &str| {
        let function = json!({ "name": name, "arguments": arguments });
        json!({ "id": id, "type": "function", "function": function })
    };
    assert_eq!(
        sent(&request).await["messages"],
        json!([
            { "role": "system", "content": "Be brief." },
            { "role": "user", "content": "What is new?" },
            {
                "role": "assistant",
                "content": "I will look.",
                "tool_calls": [
                    called("c1", "chart_search", r#"{"word":"a","n":1}"#),
                    called("c2", "messages_draftReply", "{}"),
                ],
            },
            { "role": "tool", "tool_call_id": "c1", "content": r#"{"rows":[],"n":1}"# },
            { "role": "tool", "tool_call_id": "c2", "content": r#"{"error":"failed"}"# },
            { "role": "assistant", "content": "Nothing." },
            { "role": "user", "content": "Look again." },
            {
                "role": "assistant",
                "content": null,
                "tool_calls": [called("c3", "chart_search", "{}")],
            },
        ])
    );
}

#[tokio::test]
async fn a_stream_can_be_cut_anywhere() {
    let argument = |index: u64, arguments: &str| {
        call(json!({ "index": index, "function": { "arguments": arguments } }))
    };
    let body = events(&[
        piece(json!({ "role": "assistant", "content": "" })),
        text("Größe: 1,80 "),
        text("m \u{1f600}"),
        call(json!({
            "index": 0,
            "id": "call_a",
            "type": "function",
            "function": { "name": "chart_search", "arguments": "" },
        })),
        argument(0, "{\"wo"),
        argument(0, "rd\": \"M\\u00"),
        call(json!({
            "index": 1,
            "id": "call_b",
            "type": "function",
            "function": { "name": "messages_draftReply", "arguments": "{\"word\"" },
        })),
        argument(0, "fcller\"}"),
        argument(1, ": 2}"),
        stop("tool_calls"),
        came_to(70, 30),
    ]) + "data: [DONE]\n\n";
    let expected = Answer {
        text: "Größe: 1,80 m \u{1f600}".to_owned(),
        calls: vec![
            wants("call_a", "chart.search", json!({ "word": "Müller" })),
            wants("call_b", "messages.draftReply", json!({ "word": 2 })),
        ],
        ended: Ended::Complete,
        verbatim: Vec::new(),
    };
    // Lines may end in three ways, and there can be lines between them that say nothing.
    let noisy = body.replace(
        "data: ",
        ": keep-alive\n\nevent: message\nid: 7\nretry: 5\ndata:",
    );
    let written = [
        body.clone(),
        body.replace('\n', "\r\n"),
        body.replace('\n', "\r"),
        format!("\u{feff}{noisy}\n\n"),
    ];
    for body in written {
        for size in [1, 2, 3, 5, 7, 11, 64, body.len()] {
            let (said, usage, answer) = comes(stream(&body, size)).await;
            assert_eq!(said, expected.text);
            assert_eq!((usage.input_tokens, usage.output_tokens), (70, 30));
            assert_eq!(answer.as_ref(), Ok(&expected), "in pieces of {size}");
        }
    }
}

#[tokio::test]
async fn an_event_can_take_several_lines() {
    let body = "data: {\"choices\": [{\"delta\":\ndata:  {\"content\": \"Hello\"},\ndata: \
                \"finish_reason\": \"stop\"}]}\n\n";
    assert_eq!(comes(stream(body, 9)).await.2.unwrap().text, "Hello");
}

#[tokio::test]
async fn a_character_in_two_halves_is_one_character() {
    // An endpoint that cuts a text without looking sends half an escape now and half in the next
    // piece. The name in here is written with such a character.
    let half = |content: &str| {
        format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{content}\"}}}}]}}\n\n")
    };
    let argument = |arguments: &str| {
        let call = format!("{{\"index\":0,\"function\":{{\"arguments\":\"{arguments}\"}}}}");
        format!("data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{call}]}}}}]}}\n\n")
    };
    let begins = events(&[call(json!({
        "index": 0,
        "id": "c",
        "function": { "name": "chart_search" },
    }))]);
    let end = events(&[stop("tool_calls")]);
    let body = [
        half("Frau \\ud842"),
        half("\\udfb7野"),
        begins,
        argument("{\\\"word\\\":\\\"\\ud842"),
        argument("\\udfb7野\\\"}"),
        end.clone(),
    ];
    let body = body.concat();
    let (said, _, answer) = comes(stream(&body, body.len())).await;
    let answer = answer.unwrap();
    assert_eq!(said, "Frau \u{20bb7}野");
    assert_eq!(answer.text, said);
    assert_eq!(answer.calls[0].input, json!({ "word": "\u{20bb7}野" }));

    // Half of one that stays alone cannot be shown. That something is missing can.
    let body = half("a\\udfb7b") + &half("c\\ud842") + &half("d") + &end;
    let (said, _, answer) = comes(stream(&body, body.len())).await;
    assert_eq!(said, "a\u{fffd}bc\u{fffd}d");
    assert_eq!(answer.unwrap().text, said);
}

#[tokio::test]
async fn calls_are_told_apart_however_an_endpoint_numbers_them() {
    let expected = [
        wants("a", "chart.search", json!({ "word": 1 })),
        wants("b", "chart.search", json!({ "word": 2 })),
    ];
    let named = |id: &str, arguments: &str| json!({ "id": id, "function": { "name": "chart_search", "arguments": arguments } });
    let numbered = |index: u64, mut call: Value| {
        call["index"] = index.into();
        call
    };
    let more = |arguments: &str| json!({ "function": { "arguments": arguments } });
    let ways: [&[Value]; 7] = [
        // By number, and then in any order.
        &[
            numbered(0, named("a", "{\"word\"")),
            numbered(1, named("b", "{\"wo")),
            numbered(1, more("rd\":2}")),
            numbered(0, more(":1}")),
        ],
        // All of them have the same number, and each comes whole.
        &[
            numbered(0, named("a", "{\"word\":1}")),
            numbered(0, named("b", "{\"word\":2}")),
        ],
        // The same, and in pieces.
        &[
            numbered(0, named("a", "{\"word\"")),
            numbered(0, more(":1}")),
            numbered(0, named("b", "{\"word\"")),
            numbered(0, more(":2}")),
        ],
        // There are no numbers.
        &[
            named("a", "{\"word\""),
            more(":1}"),
            named("b", "{\"word\""),
            more(":2}"),
        ],
        // Who it is comes with every piece.
        &[
            numbered(0, named("a", "{\"word\"")),
            numbered(0, named("a", ":1}")),
            numbered(1, named("b", "{\"word\"")),
            numbered(1, named("b", ":2}")),
        ],
        // The same without numbers.
        &[
            named("a", "{\"word\""),
            named("a", ":1}"),
            named("b", "{\"word\":2}"),
        ],
        // The numbers begin somewhere else.
        &[
            numbered(3, named("a", "{\"word\":1}")),
            numbered(7, named("b", "{\"word\":2}")),
        ],
    ];
    for way in ways {
        let mut events: Vec<_> = way.iter().cloned().map(call).collect();
        events.push(stop("tool_calls"));
        assert_eq!(answer(&events).await.unwrap().calls, expected, "{way:?}");
        // They can all be in one event as well.
        let events = [piece(json!({ "tool_calls": way })), stop("tool_calls")];
        assert_eq!(answer(&events).await.unwrap().calls, expected, "{way:?}");
    }
}

#[tokio::test]
async fn a_name_can_arrive_in_pieces() {
    let events = [
        call(json!({ "index": 0, "id": "a", "function": { "name": "chart_" } })),
        call(json!({ "index": 0, "function": { "name": "search" } })),
        call(json!({ "index": 0, "id": "", "function": { "name": "", "arguments": "{}" } })),
        stop("tool_calls"),
    ];
    let answer = answer(&events).await.unwrap();
    assert_eq!(answer.calls, [wants("a", "chart.search", json!({}))]);
}

#[tokio::test]
async fn a_call_without_a_name_for_itself_is_given_one() {
    let nameless = |tool: &str| json!({ "function": { "name": tool, "arguments": "{}" } });
    let events = [
        call(nameless("chart_search")),
        call(nameless("messages_draftReply")),
        stop("tool_calls"),
    ];
    let answer = answer(&events).await.unwrap();
    // It has to be another one in the next answer of the same conversation, so the place in it counts.
    assert_eq!(
        answer.calls,
        [
            wants("call_1_0", "chart.search", json!({})),
            wants("call_1_1", "messages.draftReply", json!({})),
        ]
    );
}

#[tokio::test]
async fn what_a_model_sends_a_tool_can_be_anything() {
    for (arguments, input) in [
        ("", json!({})),
        ("  \n", json!({})),
        ("{}", json!({})),
        ("null", Value::Null),
        ("[1]", json!([1])),
        // This is no JSON, so the tool gets the text and refuses it, and the model hears of that.
        ("{\"word\": \"pat", json!("{\"word\": \"pat")),
        ("{\"word\": 1} and more", json!("{\"word\": 1} and more")),
    ] {
        let function = json!({ "name": "chart_search", "arguments": arguments });
        let events = [
            call(json!({ "index": 0, "id": "a", "function": function })),
            stop("tool_calls"),
        ];
        let answer = answer(&events).await.unwrap();
        assert_eq!(answer.calls, [wants("a", "chart.search", input)]);
    }
    // Some leave the field out.
    let function = json!({ "name": "chart_search" });
    let events = [
        call(json!({ "id": "a", "function": function })),
        stop("tool_calls"),
    ];
    assert_eq!(answer(&events).await.unwrap().calls[0].input, json!({}));
}

#[tokio::test]
async fn a_tool_nobody_offered_keeps_the_name_it_came_with() {
    let function = json!({ "name": "delete_everything", "arguments": "{}" });
    let events = [
        call(json!({ "index": 0, "id": "a", "function": function })),
        stop("tool_calls"),
    ];
    assert_eq!(
        answer(&events).await.unwrap().calls[0].name,
        "delete_everything"
    );

    let events = [call(json!({ "index": 0, "id": "a" })), stop("tool_calls")];
    let nameless = ModelError::Unreadable("it asks for a tool without a name");
    assert_eq!(answer(&events).await, Err(nameless));
}

#[tokio::test]
async fn every_reason_to_stop_is_one_of_three() {
    for (reason, ended) in [
        ("stop", Ended::Complete),
        ("tool_calls", Ended::Complete),
        ("function_call", Ended::Complete),
        ("eos", Ended::Complete),
        ("a new word", Ended::Complete),
        ("length", Ended::CutShort),
        ("model_length", Ended::CutShort),
        ("abort", Ended::CutShort),
        ("error", Ended::CutShort),
        ("content_filter", Ended::Declined),
    ] {
        let answer = answer(&[text("Hello"), stop(reason)]).await.unwrap();
        assert_eq!(
            (answer.text.as_str(), answer.ended),
            ("Hello", ended),
            "{reason}"
        );
    }
    // A model that declines can also do it in a field of its own, and then says that it had finished.
    let declines = piece(json!({ "refusal": "I will not." }));
    let declined = answer(&[declines, stop("stop")]).await.unwrap();
    assert_eq!(
        (declined.text.as_str(), declined.ended),
        ("", Ended::Declined)
    );
    let quiet = piece(json!({ "content": "Yes.", "refusal": null }));
    assert_eq!(
        answer(&[quiet, stop("stop")]).await.unwrap().ended,
        Ended::Complete
    );
}

#[tokio::test]
async fn an_answer_has_to_say_that_it_is_over() {
    let whole = |events_: &[Value], end: &str| events(events_) + end;
    // Either of the two ways will do.
    for body in [
        whole(&[text("Hello"), stop("stop")], ""),
        whole(&[text("Hello")], "data: [DONE]\n\n"),
        whole(&[text("Hello")], "data: [DONE] \n\n"),
    ] {
        assert_eq!(comes(stream(&body, 40)).await.2.unwrap().text, "Hello");
    }
    for body in [
        whole(&[text("Hello")], ""),
        whole(&[text("Hello"), came_to(1, 1)], ""),
        // The last event is not whole without the empty line after it.
        whole(&[text("Hello")], "data: [DONE]"),
        whole(&[text("Hello")], "data: [DONE]\n"),
        String::new(),
    ] {
        let (said, _, answer) = comes(stream(&body, 40)).await;
        assert_eq!(answer, Err(ModelError::BrokeOff), "{body}");
        assert_eq!(said.is_empty(), body.is_empty());
    }
}

#[tokio::test]
async fn whatever_nobody_knows_yet_is_passed_over() {
    let events = [
        json!({ "id": "x", "choices": [], "prompt_filter_results": [] }),
        json!({ "choices": null, "new": { "thing": 1 } }),
        // What a model thought on its way is told to nobody.
        piece(json!({ "reasoning_content": "Hm.", "reasoning": "Hm.", "annotations": [1] })),
        piece(json!({ "role": "assistant", "content": null, "tool_calls": null })),
        text("Hello"),
        json!({ "choices": [{ "finish_reason": "stop", "logprobs": null }] }),
        json!({ "choices": [{ "delta": {} }], "usage": null }),
    ];
    let answer = answer(&events).await.unwrap();
    assert_eq!((answer.text.as_str(), answer.calls.len()), ("Hello", 0));
    assert_eq!(answer.ended, Ended::Complete);
}

fn tokens(read: u64, wrote: u64) -> Usage {
    Usage {
        input_tokens: read,
        output_tokens: wrote,
    }
}

/// What such a stream is counted as, the most that an answer to the same question can be counted as, and
/// whether the answer is used.
async fn counted(body: &str) -> (Usage, Usage, bool) {
    let endpoint = Listening::new(vec![stream(body, 50)]).await;
    let client = client(CHAT, &endpoint.address, &[]);
    let (_, usage, answer) = ask(&*client, &question_with_tools("What is new?")).await;
    (usage, endpoint.asked()[0].at_most(), answer.is_ok())
}

#[tokio::test]
async fn what_an_answer_came_to_is_the_last_that_is_said_about_it() {
    let usage = async |events_: &[Value]| {
        let (usage, _, is_used) = counted(&(events(events_) + "data: [DONE]\n\n")).await;
        assert!(is_used);
        usage
    };
    assert_eq!(
        usage(&[text("a"), stop("stop"), came_to(7, 3)]).await,
        tokens(7, 3)
    );
    // Some say it with every piece.
    let with = |count: Value, mut event: Value| {
        event["usage"] = count;
        event
    };
    let running = [
        with(
            json!({ "prompt_tokens": 7, "completion_tokens": 1 }),
            text("a"),
        ),
        with(
            json!({ "prompt_tokens": 7, "completion_tokens": 2 }),
            text("b"),
        ),
        stop("stop"),
    ];
    assert_eq!(usage(&running).await, tokens(7, 2));
    // Then an answer that breaks off has cost what was said last.
    let (broken_off, _, is_used) = counted(&events(&running[..1])).await;
    assert_eq!((broken_off, is_used), (tokens(7, 1), false));
}

/// A budget would never be used up on an endpoint that keeps quiet about its tokens if they counted as
/// none.
#[tokio::test]
async fn an_answer_that_does_not_say_what_it_came_to_counts_as_the_longest_there_could_be() {
    let says = |count: Value| {
        let mut last = stop("stop");
        last["usage"] = count;
        events(&[text("a"), last]) + "data: [DONE]\n\n"
    };
    for body in [
        says(Value::Null),
        says(json!({})),
        says(json!({ "prompt_tokens": 7 })),
        says(json!({ "completion_tokens": 3 })),
        says(json!({ "prompt_tokens": -1, "completion_tokens": "3" })),
        // Nobody answers a question without having read it, or without having written anything.
        says(json!({ "prompt_tokens": 0, "completion_tokens": 3 })),
        says(json!({ "prompt_tokens": 7, "completion_tokens": 0 })),
        // Where the numbers come last, an answer that breaks off has none.
        events(&[text("The first half of")]),
    ] {
        let (usage, most, is_used) = counted(&body).await;
        assert_eq!(usage, most, "{body}");
        assert_eq!(is_used, body.contains("[DONE]"), "{body}");
        assert_eq!(most.output_tokens, 256);
        assert!(most.input_tokens > 200, "{most:?}");
    }
}

#[tokio::test]
async fn an_endpoint_that_does_not_know_how_to_count_is_asked_without_it() {
    let good = events(&[text("Hello"), stop("stop")]);
    for status in ["400 Bad Request", "422 Unprocessable Entity"] {
        let answers = vec![refusal(status, "", "{}"), stream(&good, 20)];
        let endpoint = Listening::new(answers).await;
        let client = client(CHAT, &endpoint.address, &[]);
        let (_, _, answer) = ask(&*client, &question("Hello?")).await;
        assert_eq!(answer.unwrap().text, "Hello");
        let bodies: Vec<_> = endpoint
            .asked()
            .into_iter()
            .map(|asked| asked.body)
            .collect();
        let [first, second] = bodies.as_slice() else {
            panic!("{bodies:?}")
        };
        let mut without = first.clone();
        assert!(
            without
                .as_object_mut()
                .unwrap()
                .remove("stream_options")
                .is_some()
        );
        assert_eq!(second, &without);
    }

    // When that was not the reason, what is in the way is told as it is.
    let refused = |status| {
        refusal(
            status,
            "",
            r#"{"error":{"code":"context_length_exceeded"}}"#,
        )
    };
    let answers = vec![refused("400 Bad Request"), refused("400 Bad Request")];
    let endpoint = Listening::new(answers).await;
    let client = client(CHAT, &endpoint.address, &[]);
    let (_, _, answer) = ask(&*client, &question("Hello?")).await;
    let expected = ModelError::Refused {
        status: 400,
        kind: Some("context_length_exceeded"),
    };
    assert_eq!(answer, Err(expected));
    assert_eq!(endpoint.asked().len(), 2);
}

#[tokio::test]
async fn an_error_in_the_middle_of_an_answer_ends_it() {
    for (error, status, kind) in [
        (
            json!({ "error": { "message": "Told", "type": "server_error" } }),
            500,
            Some("server_error"),
        ),
        (
            json!({ "error": { "message": "Told", "code": 429 } }),
            429,
            None,
        ),
        (json!({ "error": "Told" }), 500, None),
        (
            json!({ "object": "error", "message": "Told", "type": "Told", "code": 503 }),
            503,
            None,
        ),
        (
            json!({ "error": { "code": "rate_limit_exceeded", "type": "Told" }, "choices": [] }),
            429,
            Some("rate_limit_exceeded"),
        ),
    ] {
        let body = events(&[text("The first half"), error, text("more"), stop("stop")]);
        let (said, _, answer) = comes(stream(&body, 30)).await;
        assert_eq!(said, "The first half");
        let answer = answer.unwrap_err();
        assert_eq!(answer, ModelError::Refused { status, kind });
        assert!(!answer.to_string().contains("Told"));
    }
}

#[tokio::test]
async fn what_the_format_does_not_allow_is_not_guessed_at() {
    let wrong = ModelError::Unreadable("part of it is not what the format allows");
    for line in [
        "{not json",
        "[]x",
        "\"text\"",
        "{\"choices\": 1}",
        "{\"choices\": [{\"delta\": {\"content\": 5}}]}",
        "{\"choices\": [{\"delta\": {\"content\": \"\\u12\"}}]}",
    ] {
        let body = format!(
            "{}data: {line}\n\n{}",
            events(&[text("Hello")]),
            events(&[stop("stop")])
        );
        assert_eq!(
            comes(stream(&body, 30)).await.2,
            Err(wrong.clone()),
            "{line}"
        );
    }
}
