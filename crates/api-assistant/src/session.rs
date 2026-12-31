//! Who is asking, as the assistant needs to know it, and where it writes down what it did.

use std::sync::Arc;

use openrunic_agent::{Assistant, AuditEvent, AuditSink, Outcome, Recording, Unrecorded};
use openrunic_agent_tools::{Credential, Principal, Surface};
use openrunic_api_core::{
    Actor, Caller, Described, Event, Problem, Shared, Trail,
    axum::{
        extract::FromRequestParts,
        http::{header::AUTHORIZATION, request::Parts},
    },
    openapi::Operation,
};
use serde_json::json;
use uuid::Uuid;

/// The assistant, and the credential that this request came with. The tools use no other: what they ask
/// is asked by the person, and answered as it would be on a screen.
pub(crate) struct Assisted {
    pub assistant: Arc<Assistant>,
    pub credential: Credential,
}

impl<S: Send + Sync> FromRequestParts<S> for Assisted {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let Shared(assistant) = Shared::from_request_parts(parts, state).await?;
        let header = parts.headers.get(AUTHORIZATION);
        let header = header.and_then(|header| header.to_str().ok());
        Ok(Self {
            assistant,
            credential: Credential::new(header.unwrap_or_default()),
        })
    }
}

impl Described for Assisted {
    fn describe(_: &mut Operation) {}
}

/// Whoever is asking, from the session that was checked and from nothing else.
///
/// What the assistant may do for them is what they may do themselves, so their permissions are its scopes.
///
/// `open_chart` is what the request says about the chart on the screen. It counts only when the session is
/// not confined to a chart, and then it can only narrow: what a tool finds in another chart is an error, and
/// every row is asked for with the person's own credential. Somebody who names a chart they have nothing to
/// do with gets nothing for it.
///
/// # Errors
///
/// 403 for a program that signed in for itself. There is nobody then who could be asked to confirm a change,
/// and it could confirm its own. Also for somebody whom the sign-in calls by anything but the id the practice
/// has for them: a change says who asked for it and who confirmed it.
pub(crate) fn asker(caller: &mut Caller, open_chart: Option<Uuid>) -> Result<Principal, Problem> {
    let who = caller.principal();
    let surface = match who.actor {
        Actor::User => Surface::Staff,
        Actor::Patient => Surface::Patient,
        Actor::Service => {
            let why = json!({ "reason": "not-a-person" });
            let detail = "The assistant answers people, and this is a program.";
            return Err(caller.turn_away(why, detail));
        }
    };
    let Ok(user) = Uuid::try_parse(&who.subject) else {
        let why = json!({ "reason": "unknown-person" });
        let detail = "This session does not say which person of this practice it is for.";
        return Err(caller.turn_away(why, detail));
    };
    Ok(Principal {
        practice: who.practice,
        user,
        roles: who.roles.clone(),
        surface,
        purpose_of_use: who.purpose_of_use.clone(),
        chart: who.own_chart.or(open_chart),
        scopes: caller
            .permissions()
            .iter()
            .map(ToString::to_string)
            .collect(),
    })
}

/// The audit trail, for the assistant. The person who is asking stays the one who did it, and each entry
/// is written at once: a turn goes on after its answer has begun.
pub(crate) struct Entries(pub Trail);

impl AuditSink for Entries {
    fn record(&self, event: AuditEvent) -> Recording<'_> {
        Box::pin(async move {
            let AuditEvent {
                action,
                target,
                id,
                outcome,
                metadata,
            } = event;
            let event = Event {
                action,
                target,
                id,
                // Whose rows a tool was given is in the entries of the requests it made.
                chart: None,
                facility: None,
                metadata,
            };
            let written = match outcome {
                Outcome::Success => self.0.note(event).await,
                Outcome::Failure => self.0.note_failure(event).await,
            };
            written.map_err(|problem| {
                self.0
                    .tell("what the assistant did was not written down", &problem);
                Unrecorded
            })
        })
    }
}
