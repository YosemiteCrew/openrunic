//! `denial.triage`, `denial.draftAppeal` and `denial.prepareAppealFromCase`: what a payer turned
//! down, and the letter that asks again.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    cases::{self, Case},
    shared::{Card, Coded, Moment, Nullable, Page, Retrieval, Source, given, of_many, written},
};
use crate::{
    Affected, Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Request,
    Surface, Tier, Tool,
};

const TRIAGE: &str = "denial.triage";
const PREPARE: &str = "denial.prepareAppealFromCase";

/// A stretch of work, and not a first page.
const MOST_ROWS: usize = 20;

/// What the published reason codes come down to for somebody at a desk.
///
/// Every category is administrative. There is none for how ill anybody is and nothing here puts
/// one claim before another by it: ADR-0004 forbids ranking by clinical risk, and a list of
/// denials to work through is where that would creep in.
const CATEGORIES: [(&str, &str); 10] = [
    ("CO-4", "coding-modifier"),
    ("CO-11", "coding-diagnosis"),
    ("CO-16", "missing-information"),
    ("CO-18", "duplicate"),
    ("CO-29", "timely-filing"),
    ("CO-45", "contractual-adjustment"),
    ("CO-97", "bundling"),
    ("PR-1", "patient-deductible"),
    ("PR-2", "patient-coinsurance"),
    ("PR-3", "patient-copay"),
];

/// Lists denied claims, each with what kind of denial it is and what to look at.
///
/// It reads. This is about money and not about medicine, the kind is looked up in a published list
/// and not judged, and the reviewer on the other side is paid to find mistakes.
#[must_use]
pub fn denial_triage() -> Tool {
    let definition = Definition {
        id: TRIAGE,
        tier: Tier::Read,
        surface: Surface::Staff,
        scopes: &["claim.read"],
        summary: "Groups denied claims by their reason code and lists what each one needs.",
        activity: "Reading denied claims",
        most_rows: MOST_ROWS,
        open_chart_only: false,
    };
    Tool::new(definition, triage)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Denials {
    from: Option<Moment>,
    to: Option<Moment>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Claim {
    id: String,
    status: String,
    status_reason: Nullable<String>,
    service_date: Nullable<String>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
struct Denial {
    claim: Card,
    #[schemars(length(min = 1, max = 64))]
    category: String,
    /// What somebody needs in front of them to work on it.
    #[schemars(length(max = 8))]
    evidence: Vec<Evidence>,
}

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "camelCase")]
struct Evidence {
    resource_type: String,
    field: String,
}

async fn triage(asked: Denials, context: Context) -> Result<Retrieval<Denial>, Error> {
    let mut terms = given([
        ("from", asked.from.map(|from| from.to_string())),
        ("to", asked.to.map(|to| to.to_string())),
    ]);
    // The denials of a week are those that the payer has decided on in it, however old the claims are.
    if !terms.is_empty() {
        terms.push(("window", "adjudicatedAt".to_owned()));
    }
    let query_ran = format!("claim status=denied{}", written(&terms));
    let mut query = of_many(MOST_ROWS);
    query.push(("status", "DENIED".to_owned()));
    query.extend(terms);
    let request = Request::get("/bff/v0/claims", query);
    let page: Page<Claim> = context.read(TRIAGE, "a claim list", request).await?;
    let denials = page.data.into_iter().map(denial).collect();
    Ok(Retrieval::new(query_ran, page.page.total, denials).without(page.left_out))
}

fn denial(claim: Claim) -> Denial {
    let code = claim.status_reason.0.as_deref().and_then(reason_code);
    let category = categorise(code.unwrap_or_default());
    let evidence = match category {
        "coding-modifier" | "coding-diagnosis" => {
            [("Encounter", "documentation"), ("Claim", "lines")].as_slice()
        }
        "missing-information" => &[("Patient", "coverage"), ("Claim", "attachments")],
        "timely-filing" => &[("Claim", "submittedAt")],
        _ => &[("Claim", "lines")],
    };
    let day = claim.service_date.0.as_deref();
    Denial {
        claim: Card::new("Claim", claim.id, "statusReason", code.unwrap_or("denied"))
            .with("Status", claim.status)
            .with("Reason code", code.unwrap_or("not recorded"))
            .with("Service date", day.unwrap_or("not recorded")),
        category: category.to_owned(),
        evidence: evidence
            .iter()
            .map(|&(resource_type, field)| Evidence {
                resource_type: resource_type.to_owned(),
                field: field.to_owned(),
            })
            .collect(),
    }
}

/// The published code that the reason of a denial begins with, as in `CO-16: The member id is missing.` What
/// comes after it somebody wrote, and that stays on the screen of the claim.
fn reason_code(reason: &str) -> Option<&str> {
    let ends = |letter: char| letter != '-' && !letter.is_ascii_alphanumeric();
    let code = reason.split(ends).next()?;
    let (group, number) = code.split_once('-')?;
    let is_group = group.len() == 2 && group.bytes().all(|letter| letter.is_ascii_uppercase());
    (is_group && (1..=4).contains(&number.len())).then_some(code)
}

/// The kind of denial a reason code stands for. The code may go on after what the list has, as in
/// `CO-4A`, but `CO-45` is a code of its own and no kind of `CO-4`.
fn categorise(reason_code: &str) -> &'static str {
    let is = |code: &str| {
        let rest = reason_code.strip_prefix(code);
        rest.is_some_and(|rest| !rest.starts_with(|next: char| next.is_ascii_digit()))
    };
    let known = CATEGORIES.iter().find(|(code, _)| is(code));
    known.map_or("uncategorised", |(_, category)| category)
}

/// Drafts the letter that asks a payer to think again.
///
/// A person sends it. Nothing the assistant reaches can send anything, so that is how it is and not
/// a rule somebody has to remember. The model is given a claim, a reason code and where the
/// argument rests, and writes the argument itself. It is never given text out of a record.
#[must_use]
pub fn denial_draft_appeal() -> Tool {
    let definition = Definition {
        id: "denial.draftAppeal",
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["claim.write"],
        summary: "Drafts an appeal letter for a denied claim. A person reviews and sends it.",
        activity: "Drafting an appeal",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, appeal)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Appeal {
    claim_id: Uuid,
    #[schemars(length(min = 1, max = 32))]
    denial_reason_code: String,
    // What the argument rests on. Whoever reviews the letter is told how many there are.
    #[schemars(length(min = 1, max = 12))]
    citations: Vec<Source>,
    #[schemars(length(min = 1, max = 4000))]
    narrative: String,
}

async fn appeal(appeal: Appeal, _: Context) -> Result<Draft, Error> {
    let lines = [Effect::new("Cited rows", appeal.citations.len())];
    Ok(letter(
        appeal.claim_id,
        &appeal.denial_reason_code,
        &appeal.narrative,
        &json!(appeal.citations),
        lines,
    ))
}

/// A letter that asks a payer to think again, for a person to send.
fn letter(
    claim: Uuid,
    reason_code: &str,
    narrative: &str,
    citations: &Value,
    lines: impl IntoIterator<Item = Effect>,
) -> Draft {
    let mut effect = vec![
        Effect::new("Claim", claim),
        Effect::new("Denial reason", reason_code),
    ];
    effect.extend(lines);
    Draft::from(Proposal {
        kind: "claim.appeal".to_owned(),
        effect,
        affects: vec![Affected::new("Claim", claim)],
        commit: Commit {
            method: Method::Post,
            path: "/bff/v0/claims".to_owned(),
            body: json!({
                "kind": "appeal",
                "claimId": claim,
                "denialReasonCode": reason_code,
                "status": "draft",
                "narrative": narrative,
                "citations": citations,
            }),
        },
        derived_from_untrusted: false,
    })
}

/// Prepares that letter from a denied claim, with what the payer asks for and the claim lacks.
///
/// It only reads. What it gives back is a preview, and a person decides whether to save it or to
/// send it.
#[must_use]
pub fn denial_prepare_appeal_from_case() -> Tool {
    let definition = Definition {
        id: PREPARE,
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["claim.read", "claim.write"],
        summary: "Prepares a denial appeal from an existing claim, with evidence review and preview.",
        activity: "Preparing denial appeal from case",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, prepare)
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeniedClaim {
    claim_id: Uuid,
    #[schemars(length(min = 1, max = 32))]
    denial_reason_code: String,
    payer_profile: Coded,
}

async fn prepare(asked: DeniedClaim, context: Context) -> Result<Draft, Error> {
    let id = asked.claim_id;
    let case = Case::<cases::Claim>::read(PREPARE, id, &asked.payer_profile, &context).await?;
    let requirements = case.requirements();
    Ok(letter(
        id,
        &asked.denial_reason_code,
        &case.known.narrative.unwrap_or_default(),
        &json!(requirements.citations),
        requirements.effect,
    ))
}
