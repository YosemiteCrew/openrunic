//! An assistant with a scripted model, tools that give back what a test wants, somebody to ask it, and
//! an endpoint that listens on this machine.

use std::{
    hash::{BuildHasher, RandomState},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::StreamExt;
use openrunic_agent::{
    Answer, Assistant, Capabilities, Message, Mode, ModelClient, ModelError, ModelRequest, Offer,
    Parts, Piece, Settings, StructuredOutput, Turn, TurnEvent, Usage,
    testing::{RecordedAudit, ScriptedModel, Step},
};
use openrunic_agent_tools::{
    ApiClient, Definition, Error, Grant, Method, Principal, Registry, Request, Surface, Tier, Tool,
    testing::{self, PATIENT, RecordedApi},
};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
use uuid::Uuid;

/// A model on the practice's own network, which needs nobody's agreement.
pub const LOCAL: [(&str, &str); 2] = [
    ("OPENRUNIC_AGENT_BASE_URL", "http://model:8000/v1"),
    ("OPENRUNIC_AGENT_MODEL", "a-local-model"),
];

/// A model that somebody else runs.
pub const REMOTE: [(&str, &str); 2] = [
    ("OPENRUNIC_AGENT_BASE_URL", "https://models.example.com/v1"),
    ("OPENRUNIC_AGENT_MODEL", "a-hosted-model"),
];

/// What has to be agreed before anything is sent there.
pub const AGREED: [(&str, &str); 3] = [
    ("OPENRUNIC_AGENT_PHI_EGRESS", "configured-baa"),
    ("OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT", "BAA-2026-01"),
    (
        "OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY",
        "Privacy officer",
    ),
];

/// What it costs: three dollars for a million tokens it reads, and fifteen for as many it writes.
pub const PRICES: [(&str, &str); 2] = [
    ("OPENRUNIC_AGENT_INPUT_PRICE_CENTS", "300"),
    ("OPENRUNIC_AGENT_OUTPUT_PRICE_CENTS", "1500"),
];

/// An endpoint that does everything a format says.
pub const CAPABLE: Capabilities = Capabilities {
    tool_choice: true,
    parallel_tool_calls: true,
    structured_output: StructuredOutput::Strict,
    system_prompt: true,
};

/// What the tools a test makes up can be called.
const GRANTS: &[Grant] = &[Grant {
    surface: Surface::Staff,
    role: "clinician",
    tools: &[
        "probe.rows",
        "probe.read",
        "probe.other",
        "probe.draft",
        "probe.prepare",
    ],
}];

/// Settings, as the environment would give them.
pub fn source(values: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let values: Vec<_> = values
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    move |wanted| {
        let found = values.iter().find(|(name, _)| name == wanted);
        found.map(|(_, value)| value.clone())
    }
}

/// Something to sign with, the same as long as the tests run.
pub fn secret() -> String {
    static SECRET: LazyLock<String> = LazyLock::new(new_secret);
    SECRET.clone()
}

/// Something to sign with that nobody else has.
pub fn new_secret() -> String {
    let half = || RandomState::new().hash_one(());
    format!("{:016x}{:016x}", half(), half())
}

/// Nine in the morning on a Monday.
pub fn now() -> Instant {
    "2026-03-02T09:00:00Z".parse().unwrap()
}

/// A clock that only moves when a test says so.
#[derive(Clone)]
pub struct Clock(Arc<Mutex<Instant>>);

impl Clock {
    /// Puts a clock that shows [`now`] into an assistant.
    pub fn set_up(parts: &mut Parts) -> Self {
        let clock = Self(Arc::new(Mutex::new(now())));
        let shows = clock.clone();
        parts.now = Box::new(move || *shows.0.lock().unwrap());
        clock
    }

    pub fn show(&self, time: &str) {
        *self.0.lock().unwrap() = time.parse().unwrap();
    }
}

/// An API that knows one patient, and makes every change it is asked to.
pub fn api(request: &Request) -> Result<Value, Error> {
    Ok(match request.method {
        Method::Get => json!({
            "page": { "total": 1 },
            "data": [{
                "id": PATIENT,
                "mrn": "MRN-0001",
                "name": { "given": "Testina", "family": "Patientsson" },
                "birthDate": "1985-04-02",
                "active": true,
            }],
        }),
        _ => json!({ "id": "created" }),
    })
}

/// An assistant that a scripted model answers for, with a clock that stands still and ids that count up.
pub fn parts(client: Arc<dyn ModelClient>, api: Arc<dyn ApiClient>) -> Parts {
    let secret = secret();
    let mut settings = LOCAL.to_vec();
    settings.push(("OPENRUNIC_AGENT_APPROVAL_SECRET", &secret));
    let mut parts = Parts::read(source(&settings), api).unwrap().unwrap();
    parts.client = client;
    parts.capabilities = CAPABLE;
    parts.now = Box::new(now);
    let ids = AtomicU64::new(1);
    parts.new_id = Box::new(move || Uuid::from_u128(ids.fetch_add(1, Ordering::Relaxed).into()));
    parts
}

/// A tool that gives back the same thing every time.
pub fn probe(id: &'static str, tier: Tier, output: Value) -> Tool {
    let definition = Definition {
        id,
        tier,
        surface: Surface::Staff,
        scopes: &["patient.read"],
        summary: "Gives back the same thing every time.",
        activity: "Probing",
        most_rows: 200,
        open_chart_only: false,
    };
    Tool::new(definition, move |_: Map<String, Value>, _| {
        let output = output.clone();
        async move { Ok(output) }
    })
}

/// The tools a test makes up, and nothing else.
pub fn probes(tools: Vec<Tool>) -> Registry {
    Registry::new(tools, GRANTS).unwrap()
}

/// A tool that shows one record.
pub fn shows_a_row() -> Tool {
    let row = json!({
        "label": "A condition",
        "source": { "resourceType": "Condition", "resourceId": "row-1" },
    });
    probe("probe.rows", Tier::Read, json!({ "rows": [row] }))
}

/// A tool that prepares a change to the chart of a patient.
pub fn prepares_a_change() -> Tool {
    let prepared = json!({ "status": "pending", "proposal": proposal() });
    probe("probe.draft", Tier::Draft, prepared)
}

/// What that change is.
pub fn proposal() -> Value {
    json!({
        "kind": "task.create",
        "effect": [{ "label": "Task", "value": "Call the patient" }],
        "affects": [{ "type": "Patient", "id": PATIENT }],
        "commit": {
            "method": "POST",
            "path": "/bff/v0/tasks",
            "body": { "title": "Call the patient" },
        },
        "derivedFromUntrusted": false,
    })
}

/// A clinician who may do what the tools in here need, and has a chart open.
pub fn clinician() -> Principal {
    let mut principal = testing::principal();
    principal.chart = Some(PATIENT);
    for scope in ["claim.read", "claim.write"] {
        principal.scopes.push(scope.to_owned());
    }
    principal
}

/// Something that clinician asks.
pub fn turn(message: &str, mode: Mode) -> Turn {
    Turn {
        principal: clinician(),
        credential: testing::credential(),
        message: message.to_owned(),
        index: 0,
        mode,
        disclosure_shown: true,
    }
}

/// Asks an assistant something, and waits for the end of it.
pub async fn asks(assistant: &Assistant, turn: Turn) -> Vec<TurnEvent> {
    assistant.run(turn, RecordedAudit::new()).collect().await
}

/// The codes of what failed.
pub fn failures(events: &[TurnEvent]) -> Vec<&'static str> {
    let failure = |event: &TurnEvent| match event {
        TurnEvent::Failed { code, .. } => Some(*code),
        _ => None,
    };
    events.iter().filter_map(failure).collect()
}

/// Waits until something has happened. When it never does, the test fails and does not hang.
pub async fn until(happened: impl Fn() -> bool) {
    for _ in 0..2_000 {
        if happened() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("it never happened");
}

/// A turn that came to its end, and everything that was seen of it.
pub struct Came {
    pub assistant: Assistant,
    pub events: Vec<TurnEvent>,
    pub audit: Arc<RecordedAudit>,
    pub model: Arc<ScriptedModel>,
    pub api: Arc<RecordedApi>,
}

/// Runs a turn with a script, after a test has changed whatever it wants to.
pub async fn run(steps: Vec<Step>, turn: Turn, change: impl FnOnce(&mut Parts)) -> Came {
    let model = ScriptedModel::new(steps);
    let api = RecordedApi::new(api);
    let audit = RecordedAudit::new();
    let mut parts = parts(model.clone(), api.clone());
    change(&mut parts);
    let assistant = Assistant::new(parts);
    let events = assistant.run(turn, audit.clone()).collect().await;
    Came {
        assistant,
        events,
        audit,
        model,
        api,
    }
}

impl Came {
    /// The kinds of event there were, in order.
    pub fn names(&self) -> Vec<&'static str> {
        self.events.iter().map(TurnEvent::name).collect()
    }

    /// The first event of a kind, as it is sent.
    pub fn sent(&self, name: &str) -> Value {
        let event = self.events.iter().find(|event| event.name() == name);
        event.map_or(Value::Null, |event| json!(event))
    }

    /// Everything the model said, put together.
    pub fn said(&self) -> String {
        let piece = |event: &TurnEvent| match event {
            TurnEvent::TextDelta { text } => Some(text.clone()),
            _ => None,
        };
        self.events.iter().filter_map(piece).collect()
    }

    /// What the audit trail was told about the turn itself.
    pub fn recorded(&self) -> Value {
        let mut events = self.audit.events().into_iter();
        let turn = events.find(|event| event.action == "agent.turn");
        turn.unwrap().metadata
    }

    /// What it was told about the calls of tools: the tool, what was decided and which rule said so.
    pub fn calls(&self) -> Vec<(String, String, Value)> {
        let events = self.audit.events().into_iter();
        let calls = events.filter(|event| event.action == "agent.toolCall");
        let told = |event: openrunic_agent::AuditEvent| {
            let text = |name: &str| event.metadata[name].as_str().unwrap().to_owned();
            let rule = event.metadata["guardrailRuleId"].clone();
            (text("toolId"), text("decision"), rule)
        };
        calls.map(told).collect()
    }
}

/// Something that listens on this machine and remembers what it was asked.
pub struct Listening {
    pub address: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

/// A request that arrived.
#[derive(Clone, Debug)]
pub struct Asked {
    /// The method and the path.
    pub line: String,
    /// The headers, in lower case and in order.
    pub headers: Vec<String>,
    pub body: Value,
}

impl Asked {
    /// What an answer to this is counted as when the endpoint does not say what it came to: a token for
    /// every two bytes that were sent, and as much written as it was allowed to write.
    pub fn at_most(&self) -> Usage {
        let mut headers = self.headers.iter();
        let length = headers.find_map(|header| header.strip_prefix("content-length: "));
        Usage {
            input_tokens: length.unwrap().parse::<u64>().unwrap().div_ceil(2),
            output_tokens: self.body["max_tokens"].as_u64().unwrap(),
        }
    }
}

impl Listening {
    /// Answers each request with the next of these, and hangs up on whoever asks after the last.
    pub async fn new(answers: Vec<Vec<u8>>) -> Self {
        Self::with(move |number, _| answers.get(number).cloned().unwrap_or_default()).await
    }

    /// Answers each request as it is told to, by the number of the request and what is in it.
    pub async fn with(answer: impl Fn(usize, &Asked) -> Vec<u8> + Send + 'static) -> Self {
        Self::late(Duration::ZERO, answer).await
    }

    /// The same, but each answer takes this long.
    pub async fn late(
        pause: Duration,
        answer: impl Fn(usize, &Asked) -> Vec<u8> + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        let asked = Arc::<Mutex<Vec<Asked>>>::default();
        let all = asked.clone();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = read(&mut stream).await;
                let number = all.lock().unwrap().len();
                let answer = answer(number, &request);
                all.lock().unwrap().push(request);
                tokio::time::sleep(pause).await;
                // Whoever asked may have gone by now.
                let _ = stream.write_all(&answer).await;
                let _ = stream.shutdown().await;
            }
        });
        Self { address, asked }
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

/// A client for an endpoint at this address, as an operator would set it up.
pub fn client(provider: &str, address: &str, more: &[(&str, &str)]) -> Arc<dyn ModelClient> {
    let mut settings = vec![
        ("OPENRUNIC_AGENT_PROVIDER", provider),
        ("OPENRUNIC_AGENT_BASE_URL", address),
        ("OPENRUNIC_AGENT_MODEL", "a-model"),
    ];
    settings.extend(more);
    let settings = Settings::read(source(&settings)).unwrap().unwrap();
    openrunic_agent::connect(&settings.model).unwrap()
}

/// Reads one request.
pub async fn read(stream: &mut TcpStream) -> Asked {
    let mut bytes = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let mut lines = head.lines();
            let line = lines.next().unwrap().to_owned();
            let headers: Vec<_> = lines.map(str::to_ascii_lowercase).collect();
            let length = headers
                .iter()
                .find_map(|header| header.strip_prefix("content-length: "));
            if body.len() == length.map_or(0, |length| length.parse().unwrap()) {
                return Asked {
                    line,
                    headers,
                    body: serde_json::from_str(body).unwrap_or_default(),
                };
            }
        }
        assert_ne!(stream.read_buf(&mut bytes).await.unwrap(), 0);
    }
}

/// A question with nothing else around it.
pub fn question(said: &str) -> ModelRequest {
    ModelRequest {
        system: "Be brief.".to_owned(),
        messages: vec![Message::User(said.to_owned())],
        max_output_tokens: 256,
        ..ModelRequest::default()
    }
}

/// A question with two tools, one of them with a word in its name that has a capital.
pub fn question_with_tools(said: &str) -> ModelRequest {
    let tool = |name: &str| Offer {
        name: name.to_owned(),
        description: format!("Does what {name} does."),
        parameters: json!({
            "type": "object",
            "properties": { "word": { "type": "string" } },
            "required": ["word"],
            "additionalProperties": false,
        }),
    };
    ModelRequest {
        tools: vec![tool("chart.search"), tool("messages.draftReply")],
        ..question(said)
    }
}

/// An answer that is not a stream.
pub fn refusal(status: &str, headers: &str, body: &str) -> Vec<u8> {
    let length = body.len();
    format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\n{headers}\r\n{body}").into_bytes()
}

/// A stream in pieces of so many bytes each. The connection ends in good order after it.
pub fn stream(body: &str, piece: usize) -> Vec<u8> {
    let mut answer = begins();
    for piece in body.as_bytes().chunks(piece) {
        answer.extend(format!("{:x}\r\n", piece.len()).bytes());
        answer.extend(piece);
        answer.extend(b"\r\n");
    }
    answer.extend(b"0\r\n\r\n");
    answer
}

/// The beginning of a stream whose pieces are still to come.
pub fn begins() -> Vec<u8> {
    let head =
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n";
    head.as_bytes().to_vec()
}

/// Events the way an endpoint writes them, each followed by an empty line.
pub fn events(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

/// Asks a client and puts together what came: the text as it arrived, what it came to, and the answer.
pub async fn ask(
    client: &dyn ModelClient,
    request: &ModelRequest,
) -> (String, Usage, Result<Answer, ModelError>) {
    let mut said = String::new();
    let mut usage = Usage::default();
    let mut answer = Err(ModelError::BrokeOff);
    let mut pieces = client.ask(request);
    let mut over = false;
    while let Some(piece) = pieces.next().await {
        assert!(!over, "something came after the end");
        match piece {
            Ok(Piece::Text(text)) => said += &text,
            Ok(Piece::Usage(so_far)) => usage = so_far,
            Ok(Piece::Answer(whole)) => {
                answer = Ok(whole);
                over = true;
            }
            Err(error) => {
                answer = Err(error);
                over = true;
            }
        }
    }
    assert!(over, "there was neither an answer nor an error");
    (said, usage, answer)
}
