//! `documents.extractCandidates`: what an imported record seems to say, for a person to go through.
//!
//! ADR-0004 says how far this may go: a model may point at what looks like a value, and a person
//! decides about each one. So every candidate says where in the document it stands, and the screen
//! shows that passage beside it. Nothing is read here. What arrives is codes, dates and places, and
//! never the text of the document.

use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::shared::{Coded, Source};
use crate::{
    Affected, Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Surface, Tier,
    Tool,
};

/// Marks up an imported record with the values it seems to hold.
#[must_use]
pub fn documents_extract_candidates() -> Tool {
    let definition = Definition {
        id: "documents.extractCandidates",
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["encounter.write"],
        summary: "Highlights candidate values found in an imported record so a person can confirm each one.",
        activity: "Marking up an imported record",
        most_rows: 1,
        open_chart_only: true,
    };
    Tool::new(definition, extract)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Candidates {
    encounter_id: Uuid,
    document_id: Uuid,
    #[schemars(length(min = 1, max = 40))]
    candidates: Vec<Candidate>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Candidate {
    concept: Coded,
    // A result, where the concept has one. Never a range somebody worked out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 64))]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 32))]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    effective_date: Option<Day>,
    // Where it stands. A candidate that cannot say so is a guess.
    source: Source,
}

async fn extract(found: Candidates, _: Context) -> Result<Draft, Error> {
    let candidates = found.candidates;
    let valued = candidates
        .iter()
        .filter(|candidate| candidate.value.is_some());
    Ok(Draft::from(Proposal {
        kind: "encounter.reconciliation".to_owned(),
        effect: vec![
            Effect::new("Source document", found.document_id),
            Effect::new("Candidates for review", candidates.len()),
            Effect::new("Candidates with a value", valued.count()),
        ],
        affects: vec![Affected::new("Encounter", found.encounter_id)],
        commit: Commit {
            method: Method::Post,
            path: "/bff/v0/encounters".to_owned(),
            body: json!({
                "kind": "reconciliation",
                "status": "pending",
                "encounterId": found.encounter_id,
                "documentId": found.document_id,
                "candidates": candidates,
            }),
        },
        // The record came from outside the practice.
        derived_from_untrusted: true,
    }))
}
