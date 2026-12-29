//! One turn: the model, its tools, the model again, until there is an answer or a limit stops it.
//!
//! A turn has two halves, and the split between them is what makes it safe to let a model read a chart.
//!
//! The first half looks things up and answers. It may read what a patient or somebody outside the
//! practice wrote, and it has no tool that changes anything. The second half prepares changes, and no
//! text from a record ever reaches it: it is given the person's own words and the identifiers, codes,
//! numbers and dates the first half found. An instruction that is hidden in a message can spoil an
//! answer. It cannot cause an action, because where it is read there is none to cause.
//!
//! What the second half prepares waits for a person. Nothing is changed inside a turn.

use std::{
    pin::Pin,
    sync::Arc,
    task::{Context as TaskContext, Poll},
};

use futures_util::{Stream, StreamExt};
use jiff::{SignedDuration, Timestamp};
use openrunic_agent_tools::{
    Context, Credential, Draft, Error as ToolError, Principal, Tier, Tool,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::{
    Answer, Assistant, AuditSink, Ended, Message, ModelError, ModelRequest, Offer, Outcome, Piece,
    Source, Spent, StepState, ToolCall, TurnEvent, TurnOutcome, Unrecorded, Usage,
    approval::Prepared,
    assistant::{Inner, Parts},
    audit::{Called, Decision, Via, hashed},
    facts,
    hash::hash_of,
    prompt,
};

/// The kinds of record that hold what a patient or somebody outside the practice wrote.
const UNTRUSTED: [&str; 4] = ["Message", "Document", "ClinicalNote", "Observation"];

/// Something somebody asks the assistant.
pub struct Turn {
    /// Who is asking.
    pub principal: Principal,
    /// Their own credential, which the tools use.
    pub credential: Credential,
    /// What they say. No other text a person wrote reaches the half that prepares changes.
    pub message: String,
    /// Which turn of the conversation it is, from 0.
    pub index: u32,
    /// How far the assistant may go.
    pub mode: Mode,
    /// Whether the screen said what the assistant is and is not. The audit trail keeps that.
    pub disclosure_shown: bool,
}

/// How far the assistant may go in a turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// It looks things up and answers.
    Read,
    /// It also prepares changes, for a person to make.
    Propose,
}

/// What happens in a turn, as it happens.
///
/// Dropping this ends the turn before its next step. An answer or a tool that is under way comes to its
/// end first: only then is it known what it cost and what it read, and both are written down.
pub struct TurnEvents(pub(crate) UnboundedReceiver<TurnEvent>);

impl Stream for TurnEvents {
    type Item = TurnEvent;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Option<TurnEvent>> {
        self.0.poll_recv(cx)
    }
}

/// Runs a turn to its end.
pub(crate) async fn run(
    assistant: Assistant,
    turn: Turn,
    events: UnboundedSender<TurnEvent>,
    audit: Arc<dyn AuditSink>,
) {
    let Inner {
        parts,
        budget,
        approvals,
    } = &*assistant.0;
    let Turn {
        principal,
        credential,
        message,
        index,
        mode,
        disclosure_shown,
    } = turn;
    let limits = &parts.settings.limits;
    let began = (parts.now)();
    let id = (parts.new_id)();
    let name = id.to_string();
    let of_half = |half: Tier| -> Vec<&Tool> {
        let tools = assistant.tools(&principal);
        tools.filter(|tool| tool.definition.tier == half).collect()
    };
    let (readers, drafters) = (of_half(Tier::Read), of_half(Tier::Draft));

    let context = Context::new(principal.clone(), credential, Arc::clone(&parts.api));
    let allowed = SignedDuration::try_from(limits.wall_clock).unwrap_or(SignedDuration::MAX);
    let mut running = Running {
        parts,
        via: Via {
            run: &name,
            model: &parts.settings.model,
            principal: &principal,
            mode: match mode {
                Mode::Read => "read",
                Mode::Propose => "propose",
            },
        },
        context: &context,
        events,
        audit: &*audit,
        began,
        until: began.checked_add(allowed).unwrap_or(Timestamp::MAX),
        usage: Usage::default(),
    };

    let mut sources = Vec::new();
    let mut drafts = Vec::new();
    let mut transcript = String::new();
    let mut rule = None;
    let mut decision = Decision::Refused;
    let mut outcome = Outcome::Failure;

    let admitted = budget.admit(&principal, &message, index, limits, began);
    if let Err(refusal) = &admitted {
        rule = Some(refusal.rule());
        running.failed(refusal.code(), refusal.to_string(), None);
    } else {
        running.send(TurnEvent::TurnStarted {
            agent_run_id: id,
            turn_index: index,
            model_id: parts.settings.model.model.clone(),
        });
        let (read, mut halted) = running
            .half(Tier::Read, &readers, vec![message.clone()])
            .await;
        for ran in &read.ran {
            cite(&ran.output, &mut sources);
        }
        // A turn that was stopped has no answer. A list of what it had read by then would look like
        // one that was checked, so it only goes into the audit trail.
        if halted.is_none() && !sources.is_empty() {
            running.send(TurnEvent::Sources {
                entries: sources.clone(),
            });
        }

        if mode == Mode::Propose && halted.is_none() && !drafters.is_empty() {
            let facts = facts::message(read.ran.iter().map(|ran| &ran.output));
            let told = [message.clone()].into_iter().chain(facts).collect();
            let (drafted, stopped) = running.half(Tier::Draft, &drafters, told).await;
            halted = stopped;
            // The changes of a half that was stopped may be some of those it had in mind, and nobody
            // could tell. A tool that gives back something else than a draft has prepared nothing.
            for ran in drafted.ran.into_iter().filter(|_| halted.is_none()) {
                if let Ok(draft) = openrunic_schema::read(ran.output) {
                    drafts.push((draft, ran.tool, ran.input));
                }
            }
        }

        let changes = |(draft, ..): &(Draft, _, _)| matches!(draft, Draft::Pending { .. });
        decision = match halted {
            Some(Halt::Blocked) => Decision::BlockedByGuardrail,
            Some(Halt::Failed) => Decision::Refused,
            _ if drafts.iter().any(changes) => Decision::Proposed,
            _ if read.ran.is_empty() => Decision::Abstained,
            _ => Decision::Auto,
        };
        if halted.is_none() {
            outcome = Outcome::Success;
        }
        let calls = read.ran.into_iter().map(|ran| {
            json!({
                "toolId": ran.tool.definition.id,
                "input": ran.input,
                "output": ran.output,
            })
        });
        // The text itself is kept nowhere. This shows whether one that somebody kept is the right one.
        transcript = hash_of(&json!({
            "agentRunId": name,
            "turnIndex": index,
            "tenantId": principal.practice,
            "renderedPrompt": message,
            "completion": read.text,
            "toolCalls": calls.collect::<Vec<_>>(),
        }));
    }

    let usage = running.usage;
    let cost = parts.settings.rate.cost(usage);
    let now = (parts.now)();
    budget.charge(&principal, cost, now);
    let (half, tools) = match mode {
        Mode::Read => (Tier::Read, &readers),
        Mode::Propose => (Tier::Draft, &drafters),
    };
    let read = sources
        .iter()
        .map(|source| format!("{}/{}", source.resource_type, source.resource_id));
    let entry = running.via.turn(
        outcome,
        json!({
            "turnIndex": index,
            "decision": decision,
            "purposeOfUse": principal.purpose_of_use,
            "promptTemplateId": prompt::template(half),
            "promptTemplateVersion": prompt::VERSION,
            "startedAt": began,
            "systemPromptHash": hash_of(&prompt::system(half, &principal, began, tools).into()),
            "toolManifestVersion": prompt::manifest(&[readers.as_slice(), &drafters].concat()),
            "transcriptHash": transcript,
            "retrievalSet": read.collect::<Vec<_>>(),
            "retrievalCount": sources.len(),
            "disclosureShown": disclosure_shown,
            "inputTokens": usage.input_tokens,
            "outputTokens": usage.output_tokens,
            "costCents": cost,
            "latencyMs": now.as_millisecond() - began.as_millisecond(),
            "guardrailRuleId": rule,
        }),
    );
    if audit.record(entry).await.is_err() {
        running.unrecorded();
        outcome = Outcome::Failure;
        // Nobody is asked to confirm a change when the trail does not have the turn it came from.
        drafts.clear();
    }
    for (draft, tool, input) in drafts {
        let tool_id = tool.definition.id;
        running.send(match draft {
            Draft::Pending { proposal } => {
                let proposal_id = (parts.new_id)();
                let change = Prepared {
                    run: id,
                    principal: &principal,
                    tool,
                    input: &input,
                    change: proposal.clone(),
                };
                let now = (parts.now)();
                TurnEvent::Proposal {
                    proposal_id,
                    tool_id,
                    proposal,
                    approval_signature: approvals.add(proposal_id, change, &parts.signing, now),
                }
            }
            Draft::Deferred { reason } => TurnEvent::Deferred { tool_id, reason },
        });
    }
    // Whoever hears that it is over may ask again at once.
    drop(admitted);
    running.send(TurnEvent::TurnFinished {
        outcome: match outcome {
            Outcome::Success => TurnOutcome::Completed,
            Outcome::Failure => TurnOutcome::Failed,
        },
        usage: Spent {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cost_cents: cost,
        },
    });
}

/// A turn that is running.
struct Running<'a> {
    parts: &'a Parts,
    via: Via<'a>,
    context: &'a Context,
    events: UnboundedSender<TurnEvent>,
    audit: &'a dyn AuditSink,
    began: Instant,
    until: Timestamp,
    /// What all answers together have come to.
    usage: Usage,
}

/// What one half of a turn came to.
#[derive(Default)]
struct Half<'a> {
    /// The last thing the model said.
    text: String,
    /// The tools that ran, in order.
    ran: Vec<Ran<'a>>,
}

struct Ran<'a> {
    tool: &'a Tool,
    input: Value,
    output: Value,
}

/// Why a half stopped before its end.
#[derive(Clone, Copy)]
enum Halt {
    /// One of our rules or limits stopped it.
    Blocked,
    /// Something it needs did not work.
    Failed,
    /// Nobody waits any more.
    Left,
}

impl<'a> Running<'a> {
    async fn half(
        &mut self,
        half: Tier,
        tools: &[&'a Tool],
        told: Vec<String>,
    ) -> (Half<'a>, Option<Halt>) {
        let mut came = Half::default();
        let ended = self.work(half, tools, told, &mut came).await;
        (came, ended.err())
    }

    /// Asks the model, runs what it asks for and asks again, until it asks for nothing more.
    async fn work(
        &mut self,
        half: Tier,
        tools: &[&'a Tool],
        told: Vec<String>,
        came: &mut Half<'a>,
    ) -> Result<(), Halt> {
        let limits = &self.parts.settings.limits;
        let capabilities = self.parts.capabilities;
        let system = prompt::system(half, self.via.principal, self.began, tools);
        let mut messages: Vec<_> = told.into_iter().map(Message::User).collect();
        if !capabilities.system_prompt
            && let Some(Message::User(first)) = messages.first_mut()
        {
            // An endpoint that drops the one drops every rule in it and does not say so.
            *first = format!("{system}\n\n{first}");
        }
        let offers = tools.iter().map(|tool| Offer {
            name: tool.definition.id.to_owned(),
            description: tool.definition.summary.to_owned(),
            parameters: tool.parameters.clone(),
        });
        let mut request = ModelRequest {
            system,
            messages,
            tools: offers.collect(),
            max_output_tokens: limits.output_tokens,
            must_call: false,
        };
        let mut wanted = 0;
        let mut repaired = false;
        let mut reminded = false;

        // It ends when the model asks for nothing more, and that is soon: it may ask for so many tools, and is reminded
        // once.
        loop {
            self.somebody_waits()?;
            if *(self.parts.now)() > self.until {
                let late = "The assistant ran past the time a turn is allowed and was stopped.";
                self.failed("AGENT_TURN_LIMIT", late, None);
                return Err(Halt::Blocked);
            }
            // Only asked of an endpoint that is known to do it. Another one ignores it silently.
            request.must_call = capabilities.tool_choice && half == Tier::Draft && wanted == 0;
            let answer = self.ask(&request, half == Tier::Read).await?;
            if !answer.text.is_empty() {
                came.text.clone_from(&answer.text);
            }

            if answer.calls.is_empty() {
                let done = half == Tier::Read || capabilities.tool_choice || !came.ran.is_empty();
                if done || reminded {
                    return Ok(());
                }
                reminded = true;
                if !answer.text.trim().is_empty() {
                    request.messages.push(Message::Assistant(answer));
                }
                let remind = "Reply by calling one of the available tools, or say plainly that no \
                              change is needed.";
                request.messages.push(Message::User(remind.to_owned()));
                continue;
            }

            wanted += answer.calls.len();
            if wanted > limits.tool_calls {
                let many = "The assistant asked for more steps than a turn allows and was stopped.";
                self.failed("AGENT_TURN_LIMIT", many, None);
                return Err(Halt::Blocked);
            }
            let calls = answer.calls.clone();
            request.messages.push(Message::Assistant(answer));
            for call in calls {
                self.somebody_waits()?;
                let ToolCall { id, .. } = &call;
                let id = id.clone();
                let output = self.call(tools, call, came, &mut repaired).await?;
                request
                    .messages
                    .push(Message::ToolResult { call: id, output });
            }
        }
    }

    /// Asks the model once. What it says is passed on while it says it, when it says it to a person.
    async fn ask(&mut self, request: &ModelRequest, aloud: bool) -> Result<Answer, Halt> {
        let mut pieces = self.parts.client.ask(request);
        let mut usage = Usage::default();
        let ended = loop {
            match pieces.next().await {
                Some(Ok(Piece::Text(text))) if aloud => self.send(TurnEvent::TextDelta { text }),
                Some(Ok(Piece::Text(_))) => {}
                Some(Ok(Piece::Usage(so_far))) => usage = so_far,
                Some(Ok(Piece::Answer(answer))) => break Ok(answer),
                Some(Err(error)) => break Err(error),
                None => break Err(ModelError::BrokeOff),
            }
        };
        // Half an answer has been paid for as well.
        self.usage = self.usage + usage;

        let (code, detail, cause) = match ended {
            Ok(answer) => match answer.ended {
                Ended::Complete => return Ok(answer),
                Ended::CutShort => (
                    "AGENT_TURN_LIMIT",
                    "The answer was longer than a turn allows and was cut off, so it is not used. Ask \
                     for less at once.",
                    None,
                ),
                Ended::Declined => (
                    "AGENT_MODEL_DECLINED",
                    "The model declined to answer this.",
                    None,
                ),
            },
            Err(error @ (ModelError::Unreachable(_) | ModelError::Refused { .. })) => (
                "AGENT_UPSTREAM_UNREACHABLE",
                "The model this assistant uses did not answer. Try again in a moment.",
                Some(error),
            ),
            Err(error @ (ModelError::Unreadable(_) | ModelError::BrokeOff)) => (
                "AGENT_RESPONSE_INVALID",
                "The model's answer broke off or could not be read, so it is not used. Ask again.",
                Some(error),
            ),
        };
        self.send(TurnEvent::Failed {
            code,
            detail: detail.to_owned(),
            tool_id: None,
            cause,
        });
        Err(Halt::Failed)
    }

    /// Runs a tool the model asked for, and gives back what the model is told about it.
    async fn call(
        &mut self,
        tools: &[&'a Tool],
        call: ToolCall,
        came: &mut Half<'a>,
        repaired: &mut bool,
    ) -> Result<Value, Halt> {
        let ToolCall { name, input, .. } = call;
        let called = |decision, ids: Vec<String>, rule: Option<&str>| Called {
            tool: &name,
            arguments: hash_of(&input),
            count: ids.len(),
            ids,
            decision,
            outcome: match decision {
                Decision::Auto | Decision::Proposed => Outcome::Success,
                _ => Outcome::Failure,
            },
            more: json!({ "guardrailRuleId": rule }),
        };

        // One this person may not use and one that does not exist are the same thing here.
        let Some(tool) = tools.iter().find(|tool| tool.definition.id == name) else {
            let rule = Some("tool-not-granted");
            let mut refused = called(Decision::BlockedByGuardrail, Vec::new(), rule);
            // A name that is no tool's was made up, and can be a word from the record that was read.
            let made_up = hashed(&name);
            if self.parts.registry.by_id(&name).is_none() {
                refused.tool = &made_up;
            }
            self.record(refused).await?;
            let detail = "The assistant asked for a capability it does not have here.";
            self.failed("AGENT_SCOPE_DENIED", detail, Some(name));
            return Ok(json!({ "error": "unknown tool" }));
        };

        let step = |state| TurnEvent::Step {
            label: tool.definition.activity,
            state,
            tool_id: tool.definition.id,
        };
        self.send(step(StepState::Active));
        let error = match tool.run(input.clone(), self.context).await {
            Ok(output) => {
                let mut sources = Vec::new();
                let (decision, told) = match tool.definition.tier {
                    Tier::Read => {
                        cite(&output, &mut sources);
                        (Decision::Auto, output.clone())
                    }
                    // A change can say what the record says that it was prepared from.
                    Tier::Draft => (
                        Decision::Proposed,
                        facts::typed(&output, 0).unwrap_or_else(|| json!({})),
                    ),
                };
                let ids = sources.into_iter().map(|source| source.resource_id);
                let ids = ids.collect();
                self.record(called(decision, ids, None)).await?;
                self.send(step(StepState::Done));
                came.ran.push(Ran {
                    tool,
                    input,
                    output,
                });
                return Ok(told);
            }
            Err(error) => error,
        };

        if error.ends_turn() {
            let rule = Some("compartment");
            self.record(called(Decision::BlockedByGuardrail, Vec::new(), rule))
                .await?;
            self.failed(error.code(), error.to_string(), Some(name));
            return Err(Halt::Blocked);
        }
        if matches!(error, ToolError::Arguments(_)) && !*repaired {
            // The model may correct itself once. After that it is a failure like any other, and nobody
            // guesses what was meant.
            *repaired = true;
            return Ok(json!({
                "error": "invalid arguments",
                "detail": "The arguments did not match the schema. One more attempt is allowed.",
            }));
        }
        self.record(called(Decision::Refused, Vec::new(), None))
            .await?;
        self.failed(error.code(), error.to_string(), Some(name));
        Ok(json!({ "error": "failed" }))
    }

    /// Looks whether anybody still waits, before something new begins for them.
    fn somebody_waits(&self) -> Result<(), Halt> {
        if self.events.is_closed() {
            return Err(Halt::Left);
        }
        Ok(())
    }

    /// Writes down what became of a call.
    async fn record(&self, call: Called<'_>) -> Result<(), Halt> {
        let written = self.audit.record(self.via.called(call)).await;
        written.map_err(|Unrecorded| {
            self.unrecorded();
            Halt::Failed
        })
    }

    fn unrecorded(&self) {
        let detail = "What the assistant did could not be recorded, so it was stopped.";
        self.failed("AGENT_TOOL_FAILED", detail, None);
    }

    fn failed(&self, code: &'static str, detail: impl Into<String>, tool_id: Option<String>) {
        self.send(TurnEvent::Failed {
            code,
            detail: detail.into(),
            tool_id,
            cause: None,
        });
    }

    /// Tells whoever is waiting. That nobody is comes out before the next step.
    fn send(&self, event: TurnEvent) {
        let _ = self.events.send(event);
    }
}

/// Adds the records a tool cites, wherever in its answer that is and each of them once.
fn cite(output: &Value, sources: &mut Vec<Source>) {
    let text = |place| output.pointer(place).and_then(Value::as_str);
    let (kind, id) = (text("/source/resourceType"), text("/source/resourceId"));
    if let (Some(kind), Some(id)) = (kind, id) {
        let is_it = |known: &Source| known.resource_type == kind && known.resource_id == id;
        if !sources.iter().any(is_it) {
            sources.push(Source {
                resource_type: kind.to_owned(),
                resource_id: id.to_owned(),
                label: text("/label").unwrap_or_default().to_owned(),
                untrusted: UNTRUSTED.contains(&kind),
            });
        }
    }
    match output {
        Value::Array(items) => items.iter().for_each(|item| cite(item, sources)),
        Value::Object(fields) => fields.values().for_each(|field| cite(field, sources)),
        _ => {}
    }
}
