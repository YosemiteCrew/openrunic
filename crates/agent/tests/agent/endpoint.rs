//! Where a question goes, and what happens when there is no answer.
//!
//! The first of these are the ones that matter most: a patient's record goes to the address somebody
//! chose, and to no other.

use std::time::{Duration, Instant};

use futures_util::StreamExt;
use openrunic_agent::{ModelError, Parts, Piece};
use openrunic_agent_tools::testing::RecordedApi;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::support::{
    LOCAL, Listening, ask, begins, client, events, question, read, refusal, secret, source, stream,
};

const PROVIDERS: [&str; 2] = ["openai-compatible", "anthropic"];

/// The path each of them is asked at.
fn path(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "/v1/messages",
        _ => "/v1/chat/completions",
    }
}

/// The beginning of an answer, which has a word in it.
fn begun(provider: &str) -> String {
    events(&match provider {
        "anthropic" => vec![
            json!({ "type": "message_start", "message": {} }),
            json!({
                "type": "content_block_start",
                "index": 0,
                "content_block": { "type": "text", "text": "Hello" },
            }),
        ],
        _ => vec![json!({ "choices": [{ "delta": { "content": "Hello" } }] })],
    })
}

/// A whole answer.
fn hello(provider: &str) -> Vec<u8> {
    let end = match provider {
        "anthropic" => events(&[json!({ "type": "message_stop" })]),
        _ => "data: [DONE]\n\n".to_owned(),
    };
    stream(&(begun(provider) + &end), 30)
}

/// An endpoint that is asked once in this way, and what comes of it.
async fn asked(provider: &str, endpoint: &Listening) -> Result<String, ModelError> {
    let client = client(provider, &endpoint.address, &[]);
    let answer = ask(&*client, &question("The patient is Testina.")).await.2;
    answer.map(|answer| answer.text)
}

#[tokio::test]
async fn a_question_goes_to_the_address_that_was_written_down() {
    for provider in PROVIDERS {
        let endpoint = Listening::new(vec![hello(provider), hello(provider)]).await;
        // Slashes at the end make no difference.
        for end in ["", "//"] {
            let client = client(provider, &format!("{}{end}", endpoint.address), &[]);
            let answer = ask(&*client, &question("Hello?")).await.2;
            assert_eq!(answer.unwrap().text, "Hello");
        }
        let asked = endpoint.asked();
        assert_eq!(asked.len(), 2);
        for asked in asked {
            assert_eq!(asked.line, format!("POST {} HTTP/1.1", path(provider)));
            let host = endpoint.address.strip_prefix("http://").unwrap();
            let host = host.strip_suffix("/v1").unwrap();
            assert!(asked.headers.contains(&format!("host: {host}")));
            assert!(
                asked
                    .headers
                    .contains(&"content-type: application/json".to_owned())
            );
            assert!(asked.headers.contains(&"user-agent: openrunic".to_owned()));
        }
    }
}

#[tokio::test]
async fn a_key_is_sent_where_the_format_has_it_and_only_when_there_is_one() {
    for (provider, header) in [
        ("openai-compatible", "authorization: bearer k-123"),
        ("anthropic", "x-api-key: k-123"),
    ] {
        let endpoint = Listening::new(vec![hello(provider), hello(provider)]).await;
        for key in [&[("OPENRUNIC_AGENT_API_KEY", " k-123 ")][..], &[]] {
            let client = client(provider, &endpoint.address, key);
            assert!(ask(&*client, &question("Hello?")).await.2.is_ok());
        }
        let [with, without] = endpoint.asked().try_into().unwrap();
        assert!(
            with.headers.contains(&header.to_owned()),
            "{:?}",
            with.headers
        );
        let is_key = |header: &String| {
            header.starts_with("authorization:") || header.starts_with("x-api-key:")
        };
        assert!(!without.headers.iter().any(is_key), "{:?}", without.headers);
        // One of them has to be told which version of the format this is.
        let version = "anthropic-version: 2023-06-01".to_owned();
        assert_eq!(without.headers.contains(&version), provider == "anthropic");
    }
}

#[test]
fn nothing_can_be_asked_when_no_address_was_written_down() {
    let start = |settings: &[(&str, &str)]| {
        let parts = Parts::read(source(settings), RecordedApi::empty());
        parts
            .map(|parts| parts.is_some())
            .map_err(|reason| reason.to_string())
    };
    let secret = secret();
    let signing = ("OPENRUNIC_AGENT_APPROVAL_SECRET", secret.as_str());
    // Keys that other programs on this machine use mean nothing here.
    let keys = [
        ("ANTHROPIC_API_KEY", "k"),
        ("OPENAI_API_KEY", "k"),
        ("OPENRUNIC_AGENT_API_KEY", "k"),
        signing,
    ];
    assert_eq!(start(&keys), Ok(false));
    // The name of a model is a name. Nobody looks up who might have one like it.
    let model = [("OPENRUNIC_AGENT_MODEL", "anthropic/a-model"), signing];
    assert!(
        start(&model)
            .unwrap_err()
            .starts_with("Both OPENRUNIC_AGENT_BASE_URL and")
    );
    assert_eq!(start(&[LOCAL[0], LOCAL[1], signing]), Ok(true));
}

#[tokio::test]
async fn an_endpoint_cannot_send_a_question_on_to_somebody_else() {
    for provider in PROVIDERS {
        let other = Listening::new(vec![hello(provider)]).await;
        for status in [
            "301 Moved",
            "302 Found",
            "307 Temporary Redirect",
            "308 Permanent Redirect",
        ] {
            let location = format!("location: {}/x\r\n", other.address);
            let endpoint = Listening::new(vec![refusal(status, &location, "")]).await;
            let client = client(
                provider,
                &endpoint.address,
                &[("OPENRUNIC_AGENT_API_KEY", "k-123")],
            );
            let answer = ask(&*client, &question("Hello?")).await.2;
            let status = status.get(..3).unwrap().parse().unwrap();
            assert_eq!(answer, Err(ModelError::Refused { status, kind: None }));
            assert_eq!(endpoint.asked().len(), 1);
        }
        assert!(other.asked().is_empty());
    }
}

#[tokio::test]
async fn an_address_with_https_is_never_asked_in_plain_text() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("https://{}/v1", listener.local_addr().unwrap());
    let first = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let first = stream.read_u8().await.unwrap();
        // There is no point in waiting for what cannot work.
        tokio::time::pause();
        first
    });
    let client = client("anthropic", &address, &[]);
    let answer = ask(&*client, &question("Hello?")).await.2;
    assert!(
        matches!(answer, Err(ModelError::Unreachable(_))),
        "{answer:?}"
    );
    // This is how an encrypted connection begins.
    assert_eq!(first.await.unwrap(), 0x16);
}

#[test]
fn a_key_that_cannot_be_sent_is_not_an_assistant_that_fails_later() {
    let secret = secret();
    let settings = [
        LOCAL[0],
        LOCAL[1],
        ("OPENRUNIC_AGENT_APPROVAL_SECRET", &secret),
        ("OPENRUNIC_AGENT_API_KEY", "two\nlines"),
    ];
    for provider in PROVIDERS {
        let settings = [&settings[..], &[("OPENRUNIC_AGENT_PROVIDER", provider)]].concat();
        let parts = Parts::read(source(&settings), RecordedApi::empty());
        assert_eq!(
            parts.map(|_| ()).unwrap_err().to_string(),
            "OPENRUNIC_AGENT_API_KEY has a character in it that cannot be sent."
        );
    }
}

#[tokio::test]
async fn a_refusal_is_told_by_its_status_and_a_word_we_know() {
    let told = "Testina Patientsson, born 1985";
    let json = |body: Value| body.to_string();
    let cases = [
        (
            "401 Unauthorized",
            json(
                json!({ "type": "error", "error": { "type": "authentication_error", "message": told } }),
            ),
            401,
            Some("authentication_error"),
        ),
        (
            "413 Payload Too Large",
            json(json!({ "error": { "type": "request_too_large", "message": told } })),
            413,
            Some("request_too_large"),
        ),
        (
            "404 Not Found",
            json(
                json!({ "error": { "code": "model_not_found", "type": "invalid_request_error" } }),
            ),
            404,
            Some("model_not_found"),
        ),
        // A word nobody knows can be anything, so it is not repeated.
        (
            "403 Forbidden",
            json(json!({ "error": { "type": told, "code": told } })),
            403,
            None,
        ),
        ("403 Forbidden", json(json!({ "error": told })), 403, None),
        (
            "403 Forbidden",
            json(json!({ "detail": told, "type": "permission_error" })),
            403,
            Some("permission_error"),
        ),
        ("403 Forbidden", json(json!([told])), 403, None),
        ("403 Forbidden", format!("<h1>{told}</h1>"), 403, None),
        ("403 Forbidden", String::new(), 403, None),
        (
            "403 Forbidden",
            "{\"error\": {\"type\": \"permiss".to_owned(),
            403,
            None,
        ),
        // What the connection says counts, and not what is in the body.
        (
            "403 Forbidden",
            json(json!({ "error": { "code": 500 } })),
            403,
            None,
        ),
        ("299 Odd", json(json!({ "error": told })), 299, None),
    ];
    for (line, body, status, kind) in cases {
        for provider in PROVIDERS {
            let endpoint = Listening::new(vec![refusal(line, "", &body)]).await;
            let answer = asked(provider, &endpoint).await;
            if status == 299 {
                // This is no refusal. It is a stream with nothing in it.
                assert_eq!(answer, Err(ModelError::BrokeOff));
                continue;
            }
            let error = answer.unwrap_err();
            assert_eq!(error, ModelError::Refused { status, kind }, "{body}");
            let printed = format!("{error} {error:?}");
            for word in ["Testina", "Patientsson", "1985"] {
                assert!(!printed.contains(word), "{printed}");
            }
            assert_eq!(endpoint.asked().len(), 1);
        }
    }
    let kind = Some("overloaded_error");
    let refused = ModelError::Refused { status: 529, kind };
    assert_eq!(
        refused.to_string(),
        "The model's endpoint answered with status 529 (overloaded_error)."
    );
    let refused = ModelError::Refused {
        status: 502,
        kind: None,
    };
    assert_eq!(
        refused.to_string(),
        "The model's endpoint answered with status 502."
    );
}

#[tokio::test]
async fn a_refusal_without_an_end_is_not_read_to_its_end() {
    let long = format!(
        "{{\"error\":{{\"type\":\"permission_error\"}},\"x\":\"{}\"}}",
        "x".repeat(200_000)
    );
    let endpoint = Listening::new(vec![refusal("403 Forbidden", "", &long)]).await;
    let refused = ModelError::Refused {
        status: 403,
        kind: None,
    };
    assert_eq!(asked("anthropic", &endpoint).await, Err(refused));
}

#[tokio::test]
async fn what_may_pass_is_asked_again_twice() {
    let soon = "retry-after-ms: 1\r\n";
    for provider in PROVIDERS {
        for (line, status) in [
            ("408 Request Timeout", 408),
            ("409 Conflict", 409),
            ("429 Too Many Requests", 429),
            ("500 Internal Server Error", 500),
            ("503 Service Unavailable", 503),
            ("529 Overloaded", 529),
        ] {
            let busy = || refusal(line, soon, "busy");
            let endpoint = Listening::new(vec![busy(), busy(), hello(provider)]).await;
            assert_eq!(asked(provider, &endpoint).await.unwrap(), "Hello");
            let all = endpoint.asked();
            assert_eq!(all.len(), 3);
            // The same thing is asked every time.
            assert!(all.iter().all(|asked| asked.body == all[0].body));

            let endpoint = Listening::new(vec![busy(), busy(), busy(), hello(provider)]).await;
            let refused = ModelError::Refused { status, kind: None };
            assert_eq!(asked(provider, &endpoint).await, Err(refused));
            assert_eq!(endpoint.asked().len(), 3);
        }
    }
}

#[tokio::test]
async fn an_endpoint_may_say_that_it_is_busy_after_it_has_begun() {
    // It had said that all was well before it knew.
    for (provider, busy) in [
        (
            "anthropic",
            json!({ "type": "error", "error": { "type": "overloaded_error" } }),
        ),
        (
            "openai-compatible",
            json!({ "error": { "type": "server_error" } }),
        ),
    ] {
        let busy = stream(&events(&[busy]), 20);
        let endpoint = Listening::new(vec![busy, hello(provider)]).await;
        let began = Instant::now();
        assert_eq!(asked(provider, &endpoint).await.unwrap(), "Hello");
        assert_eq!(endpoint.asked().len(), 2);
        assert!(began.elapsed() >= Duration::from_secs(2));
    }
}

#[tokio::test]
async fn without_a_word_from_the_endpoint_two_and_four_seconds_pass() {
    // An hour is no answer to somebody who is waiting, so it counts as no word.
    let hour = refusal("503 Service Unavailable", "retry-after: 3600\r\n", "");
    // This is how a connection looks that breaks before there is an answer.
    let nothing = Vec::new();
    let endpoint = Listening::new(vec![hour, nothing, hello("anthropic")]).await;
    let began = Instant::now();
    assert_eq!(asked("anthropic", &endpoint).await.unwrap(), "Hello");
    assert_eq!(endpoint.asked().len(), 3);
    let passed = began.elapsed().as_secs_f64();
    assert!((6.0..12.0).contains(&passed), "{passed}");
}

#[tokio::test]
async fn an_endpoint_may_say_in_seconds_when_to_come_back() {
    let busy = refusal("429 Too Many Requests", "retry-after: 0\r\n", "");
    let odd = refusal(
        "429 Too Many Requests",
        "retry-after-ms: x\r\nretry-after: 0.01\r\n",
        "",
    );
    let endpoint = Listening::new(vec![busy, odd, hello("anthropic")]).await;
    let began = Instant::now();
    assert_eq!(asked("anthropic", &endpoint).await.unwrap(), "Hello");
    assert!(began.elapsed() < Duration::from_secs(2));
}

#[tokio::test(start_paused = true)]
async fn an_endpoint_nobody_answers_at_cannot_be_reached() {
    let address = {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap()
    };
    for provider in PROVIDERS {
        let client = client(provider, &format!("http://{address}/v1"), &[]);
        let error = ask(&*client, &question("The patient is Testina."))
            .await
            .2
            .unwrap_err();
        assert!(matches!(error, ModelError::Unreachable(_)), "{error:?}");
        let said = error.to_string();
        assert!(
            said.starts_with("The model could not be reached: "),
            "{said}"
        );
        // The address can be somebody's own network, and the question is nobody's business.
        assert!(!said.contains(&address.to_string()), "{said}");
        assert!(!said.contains("Testina"), "{said}");
    }
}

/// Listens, answers the first request with this and then lets five minutes and more go by.
async fn falls_silent(answer: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        read(&mut stream).await;
        stream.write_all(&answer).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        // From here on the clock jumps to whatever somebody is waiting for.
        tokio::time::pause();
        std::future::pending::<()>().await;
        drop((listener, stream));
    });
    address
}

#[tokio::test]
async fn an_endpoint_that_says_nothing_is_not_waited_for_for_ever() {
    let address = falls_silent(Vec::new()).await;
    let client = client("anthropic", &address, &[]);
    let began = tokio::time::Instant::now();
    let error = ask(&*client, &question("Hello?")).await.2.unwrap_err();
    assert!(matches!(error, ModelError::Unreachable(_)), "{error:?}");
    // Whoever has asked is gone after five minutes, so it is not asked a second time.
    let passed = began.elapsed().as_secs();
    assert!((300..310).contains(&passed), "{passed}");
}

#[tokio::test]
async fn nothing_is_asked_again_when_a_minute_would_be_over() {
    let endpoint = Listening::with(|_, _| {
        std::thread::sleep(Duration::from_secs(1));
        refusal("503 Service Unavailable", "retry-after: 59.5\r\n", "")
    })
    .await;
    let began = Instant::now();
    let refused = ModelError::Refused {
        status: 503,
        kind: None,
    };
    assert_eq!(asked("anthropic", &endpoint).await, Err(refused));
    assert_eq!(endpoint.asked().len(), 1);
    assert!(began.elapsed() < Duration::from_secs(30));
}

#[tokio::test]
async fn an_answer_that_falls_silent_in_the_middle_is_given_up() {
    for provider in PROVIDERS {
        let mut answer = begins();
        let begun = begun(provider);
        answer.extend(format!("{:x}\r\n{begun}\r\n", begun.len()).bytes());
        // The clock can only be stopped once in a test, so each has a runtime of its own.
        let provider = provider.to_owned();
        let (said, error) = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread();
            let runtime = { runtime }.enable_all().build().unwrap();
            runtime.block_on(async {
                let client = client(&provider, &falls_silent(answer).await, &[]);
                let (said, _, answer) = ask(&*client, &question("Hello?")).await;
                (said, answer.unwrap_err())
            })
        })
        .join()
        .unwrap();
        assert_eq!(said, "Hello");
        assert_eq!(
            error,
            ModelError::Unreachable("operation timed out".to_owned())
        );
    }
}

#[tokio::test]
async fn an_answer_that_breaks_off_is_not_asked_for_again() {
    for provider in PROVIDERS {
        // The connection goes in the middle of a piece, or just before the end.
        let begun = begun(provider);
        let mut cut = begins();
        cut.extend(format!("{:x}\r\n{begun}", begun.len() + 10).bytes());
        for answer in [cut, stream(&begun, 9)] {
            let endpoint = Listening::new(vec![answer, hello(provider)]).await;
            let client = client(provider, &endpoint.address, &[]);
            let (said, _, answer) = ask(&*client, &question("Hello?")).await;
            assert_eq!(said, "Hello");
            // Somebody has begun to read, and another answer would not go on from there.
            assert_eq!(endpoint.asked().len(), 1);
            let error = answer.unwrap_err();
            assert!(
                matches!(error, ModelError::Unreachable(_) | ModelError::BrokeOff),
                "{error:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_answer_that_was_whole_stays_whole_when_the_connection_breaks_after_it() {
    let whole = events(&[json!({
        "choices": [{ "delta": { "content": "Hello" }, "finish_reason": "stop" }],
    })]);
    let mut answer = begins();
    answer.extend(format!("{:x}\r\n{whole}\r\n5\r\nda", whole.len()).bytes());
    let endpoint = Listening::new(vec![answer]).await;
    assert_eq!(
        asked("openai-compatible", &endpoint).await.unwrap(),
        "Hello"
    );
}

#[tokio::test]
async fn an_answer_without_an_end_does_not_fill_the_memory() {
    for (provider, line) in [("anthropic", ": \n"), ("openai-compatible", "data: x")] {
        let endless = begun(provider) + &line.repeat(4 * 1024 * 1024 / line.len());
        let endpoint = Listening::new(vec![stream(&endless, 1 << 20)]).await;
        let endless = ModelError::Unreadable("it did not end");
        assert_eq!(asked(provider, &endpoint).await, Err(endless.clone()));
        assert_eq!(
            endless.to_string(),
            "The model's answer could not be read: it did not end."
        );
    }
}

#[tokio::test]
async fn an_answer_that_is_no_stream_is_said_to_be_none() {
    for provider in PROVIDERS {
        let headers = "content-type: application/json; charset=utf-8\r\n";
        let answers = vec![refusal("200 OK", headers, "{\"content\":\"Hello\"}")];
        let endpoint = Listening::new(answers).await;
        let whole = ModelError::Unreadable("it came as one document and not as a stream");
        assert_eq!(asked(provider, &endpoint).await, Err(whole));
        assert_eq!(endpoint.asked().len(), 1);
    }
    // One that does not say what it sends is believed.
    let answer = hello("anthropic");
    let answer = String::from_utf8(answer).unwrap();
    let answer = answer.replace("content-type: text/event-stream\r\n", "");
    let endpoint = Listening::new(vec![answer.into_bytes()]).await;
    assert_eq!(asked("anthropic", &endpoint).await.unwrap(), "Hello");
}

#[tokio::test]
async fn whoever_goes_away_hangs_up() {
    for provider in PROVIDERS {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let mut answer = begins();
        let begun = begun(provider);
        answer.extend(format!("{:x}\r\n{begun}\r\n", begun.len()).bytes());
        let hung_up = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            read(&mut stream).await;
            stream.write_all(&answer).await.unwrap();
            // This comes back once the other side has closed, and says that there is nothing more.
            stream.read(&mut [0; 9]).await.unwrap_or_default()
        });
        let client = client(provider, &address, &[]);
        let question = question("Hello?");
        let mut pieces = client.ask(&question);
        while !matches!(pieces.next().await, Some(Ok(Piece::Text(_)))) {}
        assert!(!hung_up.is_finished());
        drop(pieces);
        let hung_up = tokio::time::timeout(Duration::from_secs(30), hung_up).await;
        assert_eq!(hung_up.unwrap().unwrap(), 0);
    }
}
