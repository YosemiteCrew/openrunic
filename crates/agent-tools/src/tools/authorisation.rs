//! `authorisation.reviewEvidence`: whether a case has what its payer asks for.
//!
//! Somebody picks a case and a payer, and gets the list of what that payer wants with, for each
//! thing, where the case says it or that it does not. Nothing is submitted, nothing is made up and
//! nothing is judged.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    cases::{Case, Claim, Form, Stored},
    shared::{Coded, Nullable, Source},
};
use crate::{Context, Definition, Error, Surface, Tier, Tool};

const ID: &str = "authorisation.reviewEvidence";

/// What a payer may ask for, and what a person calls it.
const LABELS: [(&str, &str); 11] = [
    ("payer", "Payer"),
    ("memberId", "Member ID"),
    ("serviceCode", "Service Code"),
    ("diagnosisCodes", "Diagnosis Codes"),
    ("requestedUnits", "Requested Units"),
    ("startDate", "Start Date"),
    ("renderingProviderId", "Rendering Provider"),
    ("justification", "Clinical Justification"),
    ("denialReasonCode", "Denial Reason Code"),
    ("serviceDate", "Service Date"),
    ("totalCents", "Total Amount"),
];

/// Reviews up to ten cases against what their payers ask for.
#[must_use]
pub fn authorisation_review_evidence() -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["claim.read", "form.read"],
        summary: "Reviews an authorisation or denial case for missing evidence and packet readiness.",
        activity: "Reviewing authorisation case evidence",
        most_rows: 10,
        open_chart_only: false,
    };
    Tool::new(definition, review_all)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Cases {
    #[schemars(length(min = 1, max = 10))]
    cases: Vec<CaseReference>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CaseReference {
    // A form that asks for permission, or a claim that was denied.
    case_id: Uuid,
    case_type: CaseType,
    payer_profile: Coded,
}

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "kebab-case")]
enum CaseType {
    PriorAuthorisation,
    DeniedClaim,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Reviews {
    query_ran: String,
    total: usize,
    shown: usize,
    reviews: Vec<Review>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Review {
    case_id: Uuid,
    case_type: CaseType,
    payer_profile: Coded,
    /// Everything the payer asks for, with whether the case has it.
    #[schemars(length(max = 64))]
    missing_requirements: Vec<Requirement>,
    status: String,
    /// The packet or the appeal, as far as there is one.
    preview: Value,
    /// Where everything the case has was read.
    #[schemars(length(max = 32))]
    evidence: Vec<Evidence>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Requirement {
    #[schemars(length(min = 1, max = 128))]
    label: String,
    #[schemars(length(min = 1, max = 64))]
    field: String,
    satisfied: bool,
    source: Nullable<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(max = 512))]
    reason: Option<String>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Evidence {
    resource_type: String,
    resource_id: Uuid,
    field: String,
    label: String,
}

async fn review_all(asked: Cases, context: Context) -> Result<Reviews, Error> {
    let mut reviews = Vec::new();
    for case in asked.cases {
        reviews.push(review(case, &context).await?);
    }
    let count = reviews.len();
    Ok(Reviews {
        query_ran: format!("authorisation evidence review for {count} case(s)"),
        total: count,
        shown: count,
        reviews,
    })
}

async fn review(asked: CaseReference, context: &Context) -> Result<Review, Error> {
    let CaseReference {
        case_id,
        case_type,
        payer_profile,
    } = asked;
    let (kind, wanted, status, preview) = match case_type {
        CaseType::PriorAuthorisation => {
            let case = Case::<Form>::read(ID, case_id, &payer_profile, context).await?;
            let form = case.known;
            let preview = json!({
                "kind": "prior-authorisation",
                "payer": form.payer,
                "memberId": form.member_id,
                "serviceCode": form.service_code,
                "diagnosisCodes": form.diagnosis_codes,
                "requestedUnits": form.requested_units,
                "startDate": form.start_date,
                "renderingProviderId": form.rendering_provider_id,
                "justification": form.justification,
            });
            (Form::KIND, case.wanted, form.status, preview)
        }
        CaseType::DeniedClaim => {
            let case = Case::<Claim>::read(ID, case_id, &payer_profile, context).await?;
            let claim = case.known;
            let preview = json!({
                "kind": "denial-appeal",
                "claimId": case_id,
                "denialReasonCode": claim.denial_reason_code,
                "serviceDate": claim.service_date,
                "totalCents": claim.total_cents,
                "narrative": claim.narrative,
            });
            (Claim::KIND, case.wanted, claim.status, preview)
        }
    };
    let has = wanted.iter().filter(|(_, has)| *has);
    Ok(Review {
        evidence: has
            .map(|(field, _)| Evidence {
                resource_type: kind.to_owned(),
                resource_id: case_id,
                field: field.clone(),
                label: label(field).to_owned(),
            })
            .collect(),
        missing_requirements: wanted
            .iter()
            .map(|(field, has)| Requirement {
                label: label(field).to_owned(),
                field: field.clone(),
                satisfied: *has,
                source: Nullable(has.then(|| Source::new(kind, case_id, field))),
                reason: (!has)
                    .then(|| format!("Required field \"{field}\" is not present in the record")),
            })
            .collect(),
        status: standing(case_type, status.as_deref().unwrap_or_default()).to_owned(),
        case_id,
        case_type,
        payer_profile,
        preview,
    })
}

fn label(field: &str) -> &str {
    let known = LABELS.iter().find(|(name, _)| *name == field);
    known.map_or(field, |(_, label)| label)
}

/// Where a case stands, from the status recorded on it and from nothing else. That everything is
/// there does not mean anybody sent it.
fn standing(case: CaseType, recorded: &str) -> &'static str {
    match (case, recorded.to_lowercase().as_str()) {
        (CaseType::PriorAuthorisation, "complete" | "ready") => "technically-complete",
        (CaseType::PriorAuthorisation, "saved") => "saved",
        (CaseType::PriorAuthorisation, "submitted")
        | (CaseType::DeniedClaim, "appeal-submitted") => "submitted",
        (CaseType::PriorAuthorisation, "approved" | "certified")
        | (CaseType::DeniedClaim, "appeal-approved") => "payer-approved",
        (_, "denied") | (CaseType::DeniedClaim, "appeal-denied") => "payer-denied",
        (CaseType::PriorAuthorisation, "pended" | "pending") => "payer-pended",
        (CaseType::PriorAuthorisation, "modified") => "payer-modified",
        (CaseType::PriorAuthorisation, "cancelled") => "cancelled",
        _ => "draft",
    }
}
