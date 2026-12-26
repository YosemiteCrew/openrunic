//! `coding.suggest`: codes the documentation already supports, for a coder to accept or turn down.
//!
//! What can go wrong here is not one wrong code. It is a practice that codes a little too high for
//! thousands of encounters, which nobody reviewing one of them would see. So:
//!
//! - every suggestion says where in the documentation it comes from;
//! - a problem list or a history is not documentation of a visit, and is refused as a source;
//! - nothing here carries an amount and the list is in the order of the codes, so it cannot be put
//!   in the order of what they pay;
//! - a level is checked against the documentation by somebody other than the model.
//!
//! # Who checks a level
//!
//! The model sends the level it suggests and the level it says is supported. Comparing those two
//! finds a model that contradicts itself and nothing more, because both numbers come from what is
//! being checked. So the level a suggestion is measured by is worked out by [`CodingLevelRules`],
//! which reads what the suggestion cites.
//!
//! The criteria for a level are published by others and cannot be shipped with this program, as
//! fee schedules and the value sets of quality measures cannot either. Nobody writes their own
//! version of them here: a plausible wrong level is worse than none, because it looks like the
//! real thing. A practice that has the criteria supplies the rules.
//!
//! Without rules a suggestion with a level goes to a coder, who is told why. It does not pass on
//! the model's word. Most codes have no level at all, and those need no rules.

use std::{future::Future, pin::Pin, sync::Arc};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::shared::Source;
use crate::{
    Affected, Commit, Context, Definition, Draft, Effect, Error, Method, Proposal, Surface, Tier,
    Tool,
};

const ID: &str = "coding.suggest";

/// What cannot support a code on its own, however true it is.
const UNSUPPORTING: [&str; 3] = ["Condition", "ProblemList", "History"];

/// A code, and where the documentation is said to support it.
#[derive(Clone, Copy, Debug)]
pub struct CodingCitation<'a> {
    /// The system the code is from: `CPT`, `ICD-10-CM` or `HCPCS`.
    pub system: &'a str,
    /// The code.
    pub code: &'a str,
    /// The kind of record cited.
    pub resource_type: &'a str,
    /// Which record.
    pub resource_id: &'a str,
    /// The field of it.
    pub field: &'a str,
}

/// What the documentation supports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SupportedLevel {
    /// A level from 0 to 5.
    Level(u8),
    /// It cannot be said, and this is what is missing, in at most 160 characters.
    ///
    /// Documentation nobody could find is this and not level 0. That it supports nothing is a
    /// statement about a record, and that it was not there is not.
    Unknown(String),
}

/// The criteria for a level, which a practice brings along.
pub trait CodingLevelRules: Send + Sync {
    /// The highest level the documentation cited supports.
    ///
    /// Whatever has to be read for that is read through `context`, and so as the person who is
    /// asking.
    fn supported_level<'a>(
        &'a self,
        citation: CodingCitation<'a>,
        context: &'a Context,
    ) -> Pin<Box<dyn Future<Output = Result<SupportedLevel, Error>> + Send + 'a>>;
}

/// Suggests codes for a claim, checking levels by the practice's rules if it has any.
#[must_use]
pub fn coding_suggest(rules: Option<Arc<dyn CodingLevelRules>>) -> Tool {
    let definition = Definition {
        id: ID,
        tier: Tier::Draft,
        surface: Surface::Staff,
        scopes: &["claim.write"],
        summary: "Suggests codes that the documentation already supports, each with its source.",
        activity: "Checking codes against the documentation",
        most_rows: 1,
        open_chart_only: false,
    };
    Tool::new(definition, move |asked, context| {
        suggest(asked, context, rules.clone())
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Suggestions {
    claim_id: Uuid,
    #[schemars(length(min = 1, max = 12))]
    suggestions: Vec<Suggestion>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Suggestion {
    #[schemars(extend("enum" = ["CPT", "ICD-10-CM", "HCPCS"]))]
    system: String,
    #[schemars(length(min = 1, max = 16))]
    code: String,
    // From 1 to 5 for a visit, and 0 for a code that has no level.
    #[schemars(range(min = 0, max = 5))]
    level: u8,
    // What the model says is supported. It goes no further than the check on the model itself.
    #[schemars(range(min = 0, max = 5))]
    supported_level: u8,
    source: Source,
}

impl Suggestion {
    fn is_consistent(&self) -> bool {
        self.level <= self.supported_level
            && !UNSUPPORTING.contains(&self.source.resource_type.as_str())
    }
}

async fn suggest(
    asked: Suggestions,
    context: Context,
    rules: Option<Arc<dyn CodingLevelRules>>,
) -> Result<Draft, Error> {
    let mut codes = asked.suggestions;
    if !codes.iter().all(Suggestion::is_consistent) {
        return Err(Error::Arguments(ID));
    }
    // In the order of the codes from here on, so that which one goes to a coder does not depend on
    // the order the model happened to list them in.
    codes.sort_by(|a, b| (&a.system, &a.code).cmp(&(&b.system, &b.code)));
    for code in codes.iter().filter(|code| code.level > 0) {
        if let Some(reason) = doubt(code, rules.as_deref(), &context).await? {
            let reason = format!("{reason} Send this to a coder.");
            return Ok(Draft::Deferred { reason });
        }
    }
    let suggested = codes.iter().map(|code| {
        let stored = json!({
            "system": code.system,
            "code": code.code,
            "level": code.level,
            "source": code.source,
        });
        (format!("{} {}", code.system, code.code), stored)
    });
    let (names, stored): (Vec<_>, Vec<_>) = suggested.unzip();
    Ok(Draft::from(Proposal {
        kind: "claim.codingSuggestion".to_owned(),
        effect: vec![
            Effect::new("Claim", asked.claim_id),
            Effect::new("Codes suggested", codes.len()),
            Effect::new("Codes", names.join(", ")),
        ],
        affects: vec![Affected::new("Claim", asked.claim_id)],
        commit: Commit {
            method: Method::Patch,
            path: format!("/bff/v0/claims/{}", asked.claim_id),
            body: json!({ "suggestedCodes": stored }),
        },
        derived_from_untrusted: false,
    }))
}

/// Why a coder has to look at the level of a code, or nothing if the documentation supports it.
async fn doubt(
    code: &Suggestion,
    rules: Option<&dyn CodingLevelRules>,
    context: &Context,
) -> Result<Option<String>, Error> {
    let (system, name, level) = (&code.system, &code.code, code.level);
    let Some(rules) = rules else {
        return Ok(Some(format!(
            "No coding level rule set is loaded, so level {level} on {system} {name} is unchecked."
        )));
    };
    let citation = CodingCitation {
        system,
        code: name,
        resource_type: &code.source.resource_type,
        resource_id: &code.source.resource_id,
        field: &code.source.field,
    };
    match rules.supported_level(citation, context).await? {
        SupportedLevel::Level(supported) if level <= supported && supported <= 5 => Ok(None),
        SupportedLevel::Level(supported @ 0..=5) => Ok(Some(format!(
            "{system} {name} is claimed at level {level}; the documentation supports level \
             {supported}."
        ))),
        SupportedLevel::Unknown(missing) if (1..=160).contains(&missing.chars().count()) => {
            Ok(Some(format!(
                "The level on {system} {name} cannot be computed: {missing}."
            )))
        }
        // The rules decide a refusal, so an answer from them that makes no sense is never a pass.
        SupportedLevel::Level(_) | SupportedLevel::Unknown(_) => Err(Error::Failed(
            "The coding level rule set answered in a shape this tool cannot read.".to_owned(),
        )),
    }
}
