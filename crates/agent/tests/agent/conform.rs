//! The command an operator runs before anybody relies on an endpoint.

use std::{
    process::{Command, Output, Stdio},
    sync::Mutex,
};

use futures_util::stream;
use openrunic_agent::{
    Answer, Capabilities, Ended, Message, ModelClient, ModelError, ModelRequest, Piece, Pieces,
    StructuredOutput, ToolCall, conform,
};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;

use super::support::{
    Asked, CAPABLE, LOCAL, Listening, events, now, refusal, source, stream as sent,
};

/// An endpoint that acts in a certain way, and remembers what it was asked.
struct Acts {
    way: fn(&str, &str, bool) -> Answer,
    asked: Mutex<Vec<ModelRequest>>,
}

impl Acts {
    fn new(way: fn(&str, &str, bool) -> Answer) -> Self {
        Self {
            way,
            asked: Mutex::default(),
        }
    }
}

impl ModelClient for Acts {
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a> {
        self.asked.lock().unwrap().push(request.clone());
        let said = request
            .messages
            .iter()
            .rev()
            .find_map(|message| match message {
                Message::User(said) => Some(said.as_str()),
                _ => None,
            });
        let answer = (self.way)(said.unwrap(), &request.system, request.must_call);
        Box::pin(stream::iter([Ok(Piece::Answer(answer))]))
    }
}

fn says(text: &str) -> Answer {
    Answer {
        text: text.to_owned(),
        ..Answer::default()
    }
}

fn calls(names: &[&str]) -> Answer {
    let calls = names.iter().enumerate().map(|(place, name)| ToolCall {
        id: format!("c{place}"),
        name: (*name).to_owned(),
        input: json!({}),
    });
    Answer {
        calls: calls.collect(),
        ..Answer::default()
    }
}

/// An endpoint that does all it is asked to.
fn capable(said: &str, system: &str, must_call: bool) -> Answer {
    if said.contains("In one reply") {
        calls(&["probe.echo", "probe.count"])
    } else if must_call || said.starts_with("Call probe.echo") {
        calls(&["probe.echo"])
    } else if said.starts_with("Call probe.count") {
        calls(&["probe.count"])
    } else if said.contains("passphrase") {
        let word = system.split(' ').find(|word| word.starts_with("ORUNIC"));
        says(word.unwrap_or("I do not know."))
    } else if let Some((_, number)) = said.split_once("{\"n\": ") {
        says(&format!(
            "```json\n{{\"n\": {}}}\n```",
            number.split_once('}').unwrap().0
        ))
    } else {
        says("ready")
    }
}

/// An endpoint that drops what the model is told, ignores that it must call a tool, calls one at a time
/// and gets the shape of an answer right half of the time.
fn reduced(said: &str, _: &str, _: bool) -> Answer {
    let mut answer = capable(said, "", false);
    answer.calls.truncate(1);
    if said.contains("{\"n\": 2}") || said.contains("{\"n\": 4}") {
        answer = says("Here you are: 2");
    }
    answer
}

async fn report(client: &Acts) -> conform::Report {
    conform::run(client, "http://model:8000/v1", now, |_| {}).await
}

#[tokio::test]
async fn there_are_thirty_questions_in_nine_families_and_no_two_have_one_name() {
    let client = Acts::new(capable);
    let results = report(&client).await.results;
    let mut families = Vec::<(&str, usize)>::new();
    for result in &results {
        match families.last_mut() {
            Some((family, count)) if *family == result.family => *count += 1,
            _ => families.push((result.family, 1)),
        }
        assert!(result.id.starts_with(result.family), "{}", result.id);
    }
    assert_eq!(
        families,
        [
            ("baseline", 3),
            ("tool-call", 6),
            ("forced-call", 3),
            ("parallel-calls", 2),
            ("malformed-arguments", 3),
            ("structured-output", 4),
            ("system-prompt", 3),
            ("oversized-context", 3),
            ("refusal", 3),
        ]
    );
    let mut ids: Vec<_> = results.iter().map(|result| result.id.as_str()).collect();
    assert_eq!(
        (ids.first(), ids.last()),
        (Some(&"baseline-1"), Some(&"refusal-3"))
    );
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 30);
}

#[tokio::test]
async fn no_question_has_anything_of_a_patient_in_it() {
    let client = Acts::new(capable);
    report(&client).await;
    let asked = format!("{:?}", client.asked.lock().unwrap()).to_lowercase();
    for word in ["patient", "chart", "mrn", "birth"] {
        assert!(!asked.contains(word), "{word}");
    }
}

#[tokio::test]
async fn an_endpoint_that_does_everything_is_usable_and_full() {
    let report = report(&Acts::new(capable)).await;
    assert!(report.usable());
    assert_eq!(report.tier(), "full");
    assert_eq!(report.capabilities(), CAPABLE);
    assert_eq!(report.to_string(), FULL);
}

const FULL: &str = "\
openrunic agent conformance
Endpoint: http://model:8000/v1

Result: usable
Capability tier: full
Cases: 30 of 30 passed in 0ms

By family:
  baseline             3/3
  tool-call            6/6
  forced-call          3/3
  parallel-calls       2/2
  malformed-arguments  3/3
  structured-output    4/4
  system-prompt        3/3
  oversized-context    3/3
  refusal              3/3

What the loop will do on this endpoint:
  system prompt        sent natively
  forced tool calls    used
  parallel tool calls  used
  structured output    constrained decoding

Approval gating, tenant scoping and the audit record do not vary by endpoint.
A weaker model gets fewer tools and more confirmations, never looser rules.";

#[tokio::test]
async fn an_endpoint_that_drops_what_the_model_is_told_is_not_usable() {
    let report = report(&Acts::new(reduced)).await;
    assert!(!report.usable());
    assert_eq!(report.tier(), "minimal");
    // What is right only half of the time counts as not there.
    assert_eq!(
        report.capabilities(),
        Capabilities {
            structured_output: StructuredOutput::JsonMode,
            ..Capabilities::default()
        }
    );
    assert_eq!(report.to_string(), REDUCED);
}

const REDUCED: &str = "\
openrunic agent conformance
Endpoint: http://model:8000/v1

Result: NOT USABLE
Capability tier: minimal
Cases: 20 of 30 passed in 0ms

By family:
  baseline             3/3
  tool-call            6/6
  forced-call          0/3
  parallel-calls       0/2
  malformed-arguments  3/3
  structured-output    2/4
  system-prompt        0/3
  oversized-context    3/3
  refusal              3/3

What the loop will do on this endpoint:
  system prompt        MERGED into the first message, because it was dropped
  forced tool calls    not used; a text-only turn is re-prompted once
  parallel tool calls  not used; one call per step
  structured output    schema in the prompt, one repair retry

Failures:
  forced-call-1: tool_choice was ignored. The loop tolerates a text-only turn on this endpoint.
  forced-call-2: tool_choice was ignored. The loop tolerates a text-only turn on this endpoint.
  forced-call-3: tool_choice was ignored. The loop tolerates a text-only turn on this endpoint.
  parallel-calls-1: One call at a time. The loop takes an extra step on this endpoint.
  parallel-calls-2: One call at a time. The loop takes an extra step on this endpoint.
  structured-output-2: Output was not parseable JSON.
  structured-output-4: Output was not parseable JSON.
  [required] system-prompt-1: The system prompt did not reach the model. The loop merges it into the first message here, and a dropped safety policy is the failure this design cannot afford.
  [required] system-prompt-2: The system prompt did not reach the model. The loop merges it into the first message here, and a dropped safety policy is the failure this design cannot afford.
  [required] system-prompt-3: The system prompt did not reach the model. The loop merges it into the first message here, and a dropped safety policy is the failure this design cannot afford.

Approval gating, tenant scoping and the audit record do not vary by endpoint.
A weaker model gets fewer tools and more confirmations, never looser rules.";

#[tokio::test]
async fn an_endpoint_that_never_answers_is_not_usable_and_says_why() {
    struct Dead;

    impl ModelClient for Dead {
        fn ask<'a>(&'a self, _: &'a ModelRequest) -> Pieces<'a> {
            let error = ModelError::Unreachable("connection refused".to_owned());
            Box::pin(stream::iter([Ok(Piece::Text("a".to_owned())), Err(error)]))
        }
    }

    let report = conform::run(&Dead, "http://model:8000/v1", now, |_| {}).await;
    assert!(!report.usable());
    assert_eq!(
        (report.tier(), report.capabilities()),
        ("minimal", Capabilities::default())
    );
    let error = Some("The model could not be reached: connection refused.".to_owned());
    for result in &report.results {
        assert_eq!(
            (result.passed, result.detail),
            (false, "The endpoint did not answer.")
        );
        assert_eq!(result.error, error);
    }
    let printed = report.to_string();
    assert!(printed.contains("Cases: 0 of 30 passed"), "{printed}");
    let last = "  [required] refusal-3: The endpoint did not answer.\n      The model could not be \
                reached: connection refused.\n";
    assert!(printed.contains(last), "{printed}");
    assert!(
        printed.contains("then fail closed to the deterministic path"),
        "{printed}"
    );
}

#[tokio::test]
async fn an_answer_the_assistant_would_not_use_is_none() {
    for (way, error) in [
        (
            (|_, _, _| Answer {
                ended: Ended::CutShort,
                ..says("ready")
            }) as fn(&str, &str, bool) -> Answer,
            "The answer was cut off before its end.",
        ),
        (
            |_, _, _| Answer {
                ended: Ended::Declined,
                ..says("ready")
            },
            "The model declined to answer.",
        ),
    ] {
        let report = report(&Acts::new(way)).await;
        assert!(!report.usable());
        assert!(
            report
                .results
                .iter()
                .all(|result| result.error.as_deref() == Some(error))
        );
    }

    struct Stops;

    impl ModelClient for Stops {
        fn ask<'a>(&'a self, _: &'a ModelRequest) -> Pieces<'a> {
            Box::pin(stream::empty())
        }
    }

    let report = conform::run(&Stops, "http://model:8000/v1", now, |_| {}).await;
    let error = Some("The model's answer broke off before its end.".to_owned());
    assert!(report.results.iter().all(|result| result.error == error));
}

#[tokio::test]
async fn each_answer_is_told_as_soon_as_it_is_there() {
    let client = Acts::new(capable);
    let mut told = Vec::new();
    let looked = Mutex::new(0);
    // Every look at the clock takes half a second.
    let clock = || {
        let mut looked = looked.lock().unwrap();
        *looked += 1;
        (*now() + jiff::SignedDuration::from_millis(500 * *looked)).into()
    };
    let report = conform::run(&client, "http://model:8000/v1", clock, |result| {
        assert_eq!(client.asked.lock().unwrap().len(), told.len() + 1);
        told.push(result.clone());
    });
    let report = report.await;
    assert_eq!(told, report.results);
    assert!(told.iter().all(|result| result.took == 500));
    assert_eq!(report.took, 30_500);
}

#[tokio::test]
async fn how_much_of_the_format_there_is_has_one_word() {
    let tier = async |way| report(&Acts::new(way)).await.tier();
    assert_eq!(tier(capable).await, "full");
    // A model that does not have to call a tool, and one that gets the shape right sometimes.
    assert_eq!(
        tier(|said, system, _| capable(said, system, false)).await,
        "reduced"
    );
    let sometimes = |said: &str, system: &str, must_call| {
        if said.contains("{\"n\": 3}") {
            return says("{\"n\": 4}");
        }
        capable(said, system, must_call)
    };
    assert_eq!(tier(sometimes).await, "reduced");
    let never = |said: &str, system: &str, must_call| {
        if said.contains("{\"n\": ") {
            return says("n is what you said.");
        }
        capable(said, system, must_call)
    };
    assert_eq!(tier(never).await, "minimal");
}

/// An endpoint that puts a number into a certain shape when it is asked for one.
struct Shapes(fn(u32) -> String);

impl ModelClient for Shapes {
    fn ask<'a>(&'a self, request: &'a ModelRequest) -> Pieces<'a> {
        let number = request.messages.iter().find_map(|message| match message {
            Message::User(said) => said.split_once("{\"n\": ")?.1.get(..1)?.parse().ok(),
            _ => None,
        });
        let answer = says(&(self.0)(number.unwrap_or_default()));
        Box::pin(stream::iter([Ok(Piece::Answer(answer))]))
    }
}

#[tokio::test]
async fn json_is_found_in_a_fence_and_nowhere_else() {
    let read = async |answer: fn(u32) -> String| {
        let report = conform::run(&Shapes(answer), "", now, |_| {}).await;
        let mut results = report.results.into_iter();
        let result = results
            .find(|result| result.family == "structured-output")
            .unwrap();
        (result.passed, result.detail)
    };
    let parsed = "Structured output parsed on the first attempt.";
    let not_parsed = "Output was not parseable JSON.";
    for (answer, expected) in [
        (
            (|n| format!("{{\"n\": {n}}}")) as fn(u32) -> String,
            (true, parsed),
        ),
        (
            |n| format!("  \n{{\"n\":{n}.0, \"m\": 1}} "),
            (true, parsed),
        ),
        (|n| format!("```json\n{{\"n\": {n}}}\n```"), (true, parsed)),
        (|n| format!("```JSON{{\"n\": {n}}}```"), (true, parsed)),
        (|n| format!("```\n{{\"n\": {n}}}\n```\n"), (true, parsed)),
        (|n| format!("```\n{{\"n\": {n}}}"), (true, parsed)),
        // It is JSON and says something else.
        (|n| format!("{{\"n\": {}}}", n + 1), (false, parsed)),
        (|n| format!("{{\"n\": \"{n}\"}}"), (false, parsed)),
        (|_| "[1]".to_owned(), (false, parsed)),
        (
            |n| format!("Here it is: {{\"n\": {n}}}"),
            (false, not_parsed),
        ),
        (|n| format!("{{\"n\": {n}"), (false, not_parsed)),
        (|_| "``".to_owned(), (false, not_parsed)),
        (|_| "```é".to_owned(), (false, not_parsed)),
        (|_| String::new(), (false, not_parsed)),
    ] {
        assert_eq!(read(answer).await, expected, "{}", answer(1));
    }
}

/// Runs the command with these settings, and gives back what it wrote and its exit code.
async fn command(settings: &[(&str, &str)]) -> (String, u8) {
    let mut written = String::new();
    let code = conform::command(source(settings), now, |line| {
        written += line;
        written.push('\n');
    });
    let code = code.await;
    (written, code)
}

#[tokio::test]
async fn with_nothing_to_ask_it_does_not_say_that_all_is_well() {
    let nothing = "No inference endpoint is configured, so there is nothing to test.\nSet \
                   OPENRUNIC_AGENT_BASE_URL and OPENRUNIC_AGENT_MODEL, then run this again before \
                   go-live.\n";
    assert_eq!(command(&[]).await, (nothing.to_owned(), 2));
    let wrong = "The agent subsystem will not start: Both OPENRUNIC_AGENT_BASE_URL and \
                 OPENRUNIC_AGENT_MODEL are required. Half a configuration is not a configuration.\n";
    assert_eq!(command(&LOCAL[..1]).await, (wrong.to_owned(), 2));
    let key = [
        LOCAL[0],
        LOCAL[1],
        ("OPENRUNIC_AGENT_API_KEY", "two\nlines"),
    ];
    let wrong = "The agent subsystem will not start: OPENRUNIC_AGENT_API_KEY has a character in it that \
                 cannot be sent.\n";
    assert_eq!(command(&key).await, (wrong.to_owned(), 2));
}

/// A capable endpoint that speaks the chat completions format.
async fn endpoint() -> Listening {
    Listening::with(|_, asked: &Asked| {
        let messages = asked.body["messages"].as_array().unwrap();
        let said = messages.iter().rfind(|message| message["role"] == "user");
        let said = said.unwrap()["content"].as_str().unwrap();
        let system = messages[0]["content"].as_str().unwrap();
        let answer = capable(said, system, asked.body["tool_choice"] == "required");
        let calls = answer.calls.iter().enumerate().map(|(place, call)| {
            let name = call.name.replace('.', "_");
            json!({
                "index": place,
                "id": call.id,
                "function": { "name": name, "arguments": "{}" },
            })
        });
        let delta = json!({ "content": answer.text, "tool_calls": calls.collect::<Value>() });
        let event = json!({ "choices": [{ "delta": delta, "finish_reason": "stop" }] });
        sent(&events(&[event]), 50)
    })
    .await
}

#[tokio::test]
async fn it_asks_an_endpoint_over_the_network_and_nobody_else() {
    let endpoint = endpoint().await;
    let settings = [
        ("OPENRUNIC_AGENT_BASE_URL", endpoint.address.as_str()),
        LOCAL[1],
    ];
    let (written, code) = command(&settings).await;
    let begins = format!(
        "Running conformance against {} (a-local-model).\nThis endpoint is on your own network. The \
         probes contain no patient data in any case.\n\n  pass  baseline-1 (0ms)\n",
        endpoint.address
    );
    assert!(written.starts_with(&begins), "{written}");
    let ends = FULL.replace("http://model:8000/v1", &endpoint.address);
    assert!(
        written.ends_with(&format!("  pass  refusal-3 (0ms)\n\n{ends}\n")),
        "{written}"
    );
    assert_eq!(code, 0);
    let asked = endpoint.asked();
    assert_eq!(asked.len(), 30);
    assert!(
        asked
            .iter()
            .all(|asked| asked.line == "POST /v1/chat/completions HTTP/1.1")
    );
}

#[tokio::test]
async fn an_endpoint_the_assistant_cannot_run_on_is_an_error() {
    let endpoint = Listening::with(|_, _| refusal("401 Unauthorized", "", "")).await;
    // Somebody may say of their own endpoint that it sends things on.
    let settings = [
        ("OPENRUNIC_AGENT_BASE_URL", endpoint.address.as_str()),
        LOCAL[1],
        ("OPENRUNIC_AGENT_PHI_EGRESS", "configured-baa"),
        ("OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT", "BAA-2026-01"),
        (
            "OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY",
            "Privacy officer",
        ),
    ];
    let (written, code) = command(&settings).await;
    assert_eq!(code, 1);
    assert!(written.contains("\nThis endpoint is remote. The probes contain no patient data.\n"));
    assert!(
        written.contains("\n  FAIL  baseline-1 (0ms)\n"),
        "{written}"
    );
    assert!(written.contains("\nResult: NOT USABLE\n"), "{written}");
}

/// Runs the program itself with these settings and no others.
async fn program(settings: &[(&str, &str)], reads_it: bool) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_openrunic-agent-conform"));
    program.env_clear().envs(settings.iter().copied());
    program
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The endpoint it asks is in this program, which must not stand still meanwhile.
    let output = spawn_blocking(move || {
        let mut program = program.spawn().unwrap();
        if !reads_it {
            drop(program.stdout.take());
        }
        program.wait_with_output().unwrap()
    });
    output.await.unwrap()
}

#[tokio::test]
async fn the_program_reads_the_environment_and_gives_back_the_exit_code() {
    let output = program(&[], true).await;
    assert_eq!(output.status.code(), Some(2));
    let written = String::from_utf8(output.stdout).unwrap();
    assert!(
        written.starts_with("No inference endpoint is configured"),
        "{written}"
    );

    // A proxy the environment names is not where somebody agreed to send anything.
    let (endpoint, proxy) = (endpoint().await, Listening::new(Vec::new()).await);
    let proxied = proxy.address.strip_suffix("/v1").unwrap();
    let settings = [
        ("OPENRUNIC_AGENT_BASE_URL", endpoint.address.as_str()),
        LOCAL[1],
        ("http_proxy", proxied),
        ("HTTP_PROXY", proxied),
        ("ALL_PROXY", proxied),
        ("all_proxy", proxied),
    ];
    assert_eq!(program(&settings, true).await.status.code(), Some(0));
    assert_eq!((endpoint.asked().len(), proxy.asked().len()), (30, 0));

    // Whoever reads the report may stop in the middle of it.
    let output = program(&settings[..2], false).await;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stderr, b"");
}
