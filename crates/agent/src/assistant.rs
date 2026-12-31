//! The assistant of one deployment: what it is made of, and what can be asked of it.

use std::sync::Arc;

use openrunic_agent_tools::{
    ALLOWLIST, ApiClient, Context, Credential, Error as ToolError, Principal, Registry, Tier, Tool,
    catalogue,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    ApprovalError, AuditSink, Capabilities, Misconfigured, ModelClient, ModelSettings, Outcome,
    Settings, SigningKey, Turn, TurnEvents,
    approval::{Approvals, Pending, UNKNOWN},
    audit::{Called, Decision, Via},
    budget::Budget,
    hash::hash_of,
    provider,
    settings::{SECRET, trimmed},
    turn,
};

/// What an assistant is made of. Whoever tests something that uses one puts a scripted model in here,
/// and a clock that stands still.
pub struct Parts {
    /// What the operator has decided.
    pub settings: Settings,
    /// What confirmations are signed with.
    pub signing: SigningKey,
    /// The tools there are, and who may use which.
    pub registry: Registry,
    /// The API the tools ask, always as the person who is asking.
    pub api: Arc<dyn ApiClient>,
    /// The model.
    pub client: Arc<dyn ModelClient>,
    /// What the model's endpoint can be relied on for.
    pub capabilities: Capabilities,
    /// What time it is.
    pub now: Box<dyn Fn() -> Instant + Send + Sync>,
    /// A name for a turn or a change that nobody can guess.
    pub new_id: Box<dyn Fn() -> Uuid + Send + Sync>,
}

impl Parts {
    /// The parts an operator has asked for, with the settings read from wherever `source` finds them.
    /// None when nobody has asked for an assistant.
    ///
    /// # Errors
    ///
    /// When what they set cannot be used. There is no assistant then, and everything else works on.
    pub fn read(
        source: impl Fn(&str) -> Option<String>,
        api: Arc<dyn ApiClient>,
    ) -> Result<Option<Self>, Misconfigured> {
        let Some(settings) = Settings::read(&source)? else {
            return Ok(None);
        };
        let registry = Registry::new(catalogue::tools(), ALLOWLIST);
        Ok(Some(Self {
            signing: SigningKey::new(trimmed(&source(SECRET).unwrap_or_default()))?,
            registry: registry.map_err(|error| Misconfigured::new(error.to_string()))?,
            api,
            client: provider::connect(&settings.model)?,
            capabilities: Capabilities::default(),
            now: Box::new(Instant::now),
            new_id: Box::new(Uuid::new_v4),
            settings,
        }))
    }
}

/// The assistant of one deployment. A clone of it is the same one.
///
/// There has to be only one: it knows who is waiting for an answer, what was spent and which changes
/// wait for a person.
#[derive(Clone)]
pub struct Assistant(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    pub parts: Parts,
    pub budget: Budget,
    pub approvals: Approvals,
}

/// A change somebody makes.
pub struct Confirmation {
    /// The change, by the id it was shown with.
    pub proposal: Uuid,
    /// The signature that came with it.
    pub signature: String,
    /// What the tool was sent, as they saw it. It is compared and never used.
    pub input: Value,
    /// Who makes it. They are who the record says did.
    pub approver: Principal,
    /// Their own credential.
    pub credential: Credential,
}

impl Assistant {
    /// Puts one together.
    #[must_use]
    pub fn new(parts: Parts) -> Self {
        Self(Arc::new(Inner {
            parts,
            budget: Budget::default(),
            approvals: Approvals::default(),
        }))
    }

    /// The model that answers, where it is, and whether anything leaves the practice for it. A person
    /// who uses the assistant is shown this.
    #[must_use]
    pub fn model(&self) -> &ModelSettings {
        &self.0.parts.settings.model
    }

    /// The tools a turn of this person has, in the order they are offered.
    pub fn tools<'a>(&'a self, principal: &'a Principal) -> impl Iterator<Item = &'a Tool> {
        let parts = &self.0.parts;
        let most = parts.settings.limits.tools;
        let (mut read, mut draft) = (0, 0);
        parts.registry.visible(principal).filter(move |tool| {
            // The two halves of a turn are offered their tools apart.
            let offered = match tool.definition.tier {
                Tier::Read => &mut read,
                Tier::Draft => &mut draft,
            };
            *offered += 1;
            *offered <= most
        })
    }

    /// Asks the assistant something. The turn runs on its own from here on and says what happens.
    ///
    /// It needs a tokio runtime to run on.
    #[must_use = "dropping the events stops the turn"]
    pub fn run(&self, turn: Turn, audit: Arc<dyn AuditSink>) -> TurnEvents {
        let (sender, events) = mpsc::unbounded_channel();
        tokio::spawn(turn::run(self.clone(), turn, sender, audit));
        TurnEvents(events)
    }

    /// Makes a change a person has confirmed, with the request the screens would send, as that person.
    /// What comes back is what the API answered.
    ///
    /// That they confirmed it is written down before anything is asked of the API, and what became of it
    /// once that is known. Let it run to its end. Dropped in between, it may have made the change and
    /// written down only the first.
    ///
    /// # Errors
    ///
    /// When the confirmation does not hold, when the API does not make the change or does not say whether
    /// it did, or when one of the two cannot be written down. Without the first nothing is changed.
    pub async fn approve(
        &self,
        confirmation: Confirmation,
        audit: &dyn AuditSink,
    ) -> Result<Value, ApprovalError> {
        let Confirmation {
            proposal,
            signature,
            input,
            approver,
            credential,
        } = confirmation;
        let Inner {
            parts, approvals, ..
        } = &*self.0;
        let now = (parts.now)();
        let confirmed = approvals.confirm(proposal, &signature, &input, &approver, now);
        let pending = match confirmed {
            Ok(pending) => pending,
            Err(rule) => {
                let refused = Called {
                    tool: "agent.approval",
                    arguments: hash_of(&input),
                    count: 0,
                    ids: Vec::new(),
                    decision: Decision::BlockedByGuardrail,
                    outcome: Outcome::Failure,
                    more: json!({ "guardrailRuleId": rule }),
                };
                let via = self.via("unattributed", &approver, "execute");
                audit.record(via.called(refused)).await?;
                return Err(ApprovalError::Refused(rule));
            }
        };

        let Pending {
            run,
            tool,
            arguments,
            change,
            ..
        } = pending;
        let run = run.to_string();
        let context = Context::new(approver, credential, Arc::clone(&parts.api));
        let entry = |mode, answered: Option<&Result<Value, ToolError>>| {
            let is_made = matches!(answered, Some(Ok(_)));
            let failed = answered.and_then(|answer| answer.as_ref().err());
            let affected = change.affects.iter().filter(|_| is_made);
            self.via(&run, context.principal(), mode).called(Called {
                tool,
                arguments: arguments.clone(),
                count: usize::from(is_made),
                ids: affected.map(|record| record.id.to_string()).collect(),
                decision: Decision::Approved,
                outcome: match failed {
                    None => Outcome::Success,
                    Some(_) => Outcome::Failure,
                },
                more: json!({
                    "proposalKind": change.kind,
                    "approverUserId": context.principal().user,
                    "approvedAt": now.as_millisecond(),
                    // An entry stays as it is for good, so it says when nobody knew.
                    "mayHaveBeenMade": failed.filter(|error| error.may_have_been_done()).map(|_| true),
                }),
            })
        };
        // The change is kept in a transaction of its own. If this came only after it, a program that stops in
        // between would leave a change of which nobody could say who confirmed it.
        audit.record(entry("propose", None)).await?;
        let made = context.call(change.commit.into()).await;
        audit.record(entry("execute", Some(&made))).await?;
        made.map_err(ApprovalError::NotSaved)
    }

    /// Discards a change. That is recorded just as making it would be.
    ///
    /// # Errors
    ///
    /// When there is no such change for this person's practice, or when it cannot be written down.
    pub async fn reject(
        &self,
        proposal: Uuid,
        principal: &Principal,
        audit: &dyn AuditSink,
    ) -> Result<(), ApprovalError> {
        let discarded = self.0.approvals.discard(proposal, principal.practice);
        let pending = discarded.ok_or(ApprovalError::Refused(UNKNOWN))?;
        let rejected = Called {
            tool: pending.tool,
            arguments: pending.arguments,
            count: 0,
            ids: Vec::new(),
            decision: Decision::Rejected,
            outcome: Outcome::Success,
            more: json!({
                "proposalKind": pending.change.kind,
                "approverUserId": principal.user,
            }),
        };
        let run = pending.run.to_string();
        let via = self.via(&run, principal, "propose");
        Ok(audit.record(via.called(rejected)).await?)
    }

    fn via<'a>(&'a self, run: &'a str, principal: &'a Principal, mode: &'static str) -> Via<'a> {
        Via {
            run,
            model: self.model(),
            principal,
            mode,
        }
    }
}
