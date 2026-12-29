//! What becomes of a change that the assistant prepared.
//!
//! It waits until a person makes it or discards it. Both are requests of their own that somebody sends who
//! has signed in, and the assistant can send neither.

use std::time::Duration;

use openrunic_agent::{ApprovalError, Confirmation};
use openrunic_api_core::{
    About, Body, Caller, Id, Kind, Method, NoContent, Problem, Response, Route, content, signed_in,
};
use openrunic_schema::{Rules, json};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    TAG, path,
    session::{Assisted, Entries, asker},
};

/// Somebody makes a change that the assistant prepared.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewApproval {
    /// What came with the change. It fits this one and no other, once, and not for long.
    #[schemars(length(min = 16, max = 256))]
    pub signature: String,
    /// What the tool was sent that prepared the change, as whoever confirms it has seen it. It is compared
    /// and never used, so that nobody makes another change than the one they looked at.
    pub input: Value,
}

impl Rules for NewApproval {}

const ID: &str = "Proposal id (UUID).";

/// How long a confirmation may take. The change has a quarter of a minute, like everything that a tool asks.
/// The rest is for writing down before it that somebody confirmed it, and after it what became of it.
const LONGEST: Duration = Duration::from_secs(60);

pub(crate) fn approve_route() -> Route {
    Route::new(
        Method::POST,
        path::approve("{id}"),
        signed_in(approve),
        About {
            operation: "approveAgentProposal",
            tag: TAG,
            summary: "Confirm a pending proposal and commit it.",
            description: "A fresh authenticated action by a person who independently holds the \
                permission. The confirmation is single use and bound to the exact input it was \
                issued for; it commits through the same endpoint the human interface uses.",
            answers: &[(200, "The committed result.")],
        },
    )
    .id_is(ID)
    .says(
        409,
        "The confirmation is no longer valid, the change was refused, or it is not known whether it was made. \
            The detail says which.",
    )
    .may_take(LONGEST)
}

pub(crate) fn reject_route() -> Route {
    Route::new(
        Method::POST,
        path::reject("{id}"),
        signed_in(reject),
        About {
            operation: "rejectAgentProposal",
            tag: TAG,
            summary: "Discard a pending proposal.",
            description: "Recorded in the audit chain as loudly as a confirmation.",
            answers: &[(204, "Discarded.")],
        },
    )
    .id_is(ID)
    .says(404, "No such pending proposal.")
}

/// Whether the change may be made is asked of whoever confirms it and not of whoever asked for it, and the
/// request that makes it is checked once more like every other.
async fn approve(
    caller: &mut Caller,
    Id(proposal): Id,
    Assisted {
        assistant,
        credential,
    }: Assisted,
    Body(new): Body<NewApproval>,
) -> Result<Response, Problem> {
    let confirmation = Confirmation {
        proposal,
        signature: new.signature,
        input: new.input,
        approver: asker(caller, None)?,
        credential,
    };
    let entries = Entries(caller.trail());
    let made = assistant.approve(confirmation, &entries).await;
    let answer = made.map_err(|error| match error {
        // Why it was not written down is in the log already. The change may have been made by then.
        ApprovalError::Unrecorded => Problem::new(Kind::InternalError, error.to_string()),
        refused => {
            if let ApprovalError::NotSaved(why) = &refused
                && why.may_have_been_done()
            {
                // Whoever confirmed it is told to look at the record. Why nobody knows is for whoever runs this.
                let unknown = "it is not known whether a confirmed change was made";
                entries.0.tell(unknown, why);
            }
            Problem::conflict(refused.to_string()).titled(refused.code())
        }
    })?;
    Ok(content("application/json", json::write(&answer)?))
}

async fn reject(
    caller: &mut Caller,
    Id(proposal): Id,
    Assisted { assistant, .. }: Assisted,
) -> Result<NoContent, Problem> {
    let asker = asker(caller, None)?;
    let entries = Entries(caller.trail());
    let discarded = assistant.reject(proposal, &asker, &entries).await;
    discarded.map_err(|error| match error {
        ApprovalError::Unrecorded => Problem::internal(error),
        _ => Problem::not_found("No such pending proposal."),
    })?;
    Ok(NoContent)
}
