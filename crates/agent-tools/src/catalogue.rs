//! Every tool there is.
//!
//! Being in here lets nobody use a tool. That takes a line in [`ALLOWLIST`](crate::ALLOWLIST) and
//! every permission the tool names.

use openrunic_schema::Instant;

use crate::{
    Tool,
    tools::{self, AppointmentRules},
};

/// The tools for the practice, in the order they are offered: most useful for the least harm first.
///
/// Searching the chart is first, because all it can do wrong is find nothing, and that shows.
/// Suggesting codes is last, because what it can do wrong only shows across thousands of
/// encounters.
#[must_use]
pub fn staff() -> Vec<Tool> {
    vec![
        tools::chart_search(),
        tools::denial_triage(),
        tools::denial_draft_appeal(),
        tools::denial_prepare_appeal_from_case(),
        tools::authorisation_review_evidence(),
        tools::priorauth_assemble_packet(),
        tools::priorauth_prepare_from_case(),
        tools::forms_draft_definition(),
        tools::inbox_classify(),
        tools::audit_query(),
        tools::appointments_find_slots(),
        tools::appointments_propose(AppointmentRules::default(), Instant::now),
        tools::documents_extract_candidates(),
        tools::messages_draft_reply(),
        tools::referrals_review_preparation(),
        tools::encounters_prepare_brief(),
        tools::coding_suggest(None),
    ]
}

/// The tools for the portal, in the order people ask: what does my record say, when am I next in,
/// what do I owe.
///
/// They are a list of their own because ADR-0006 decides them apart from the others, for reasons of
/// their own.
#[must_use]
pub fn patient() -> Vec<Tool> {
    vec![
        tools::record_list(Instant::now),
        tools::visits_list(Instant::now),
        tools::bills_list(),
    ]
}

/// All of them.
#[must_use]
pub fn tools() -> Vec<Tool> {
    staff().into_iter().chain(patient()).collect()
}
