//! What went wrong, in FHIR's own words.

use serde::Serialize;
use serde_json::{Value, json};

use crate::element::content;

/// How bad it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    /// The request was not carried out.
    Error,
    /// It was, and the answer is not everything that was asked for.
    Warning,
    /// Nothing is wrong. This is only to be known.
    Information,
}

/// What kind of thing went wrong. FHIR has a closed list, and these are the ones this server has a use
/// for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IssueCode {
    /// The request cannot be read.
    Invalid,
    /// It can be read, and something that has to be there is missing.
    Required,
    /// It can be read, and what it says breaks a rule.
    Invariant,
    /// Nobody is signed in.
    Login,
    /// Whoever is signed in may not do this.
    Forbidden,
    /// There is no such thing.
    NotFound,
    /// There already is one.
    Duplicate,
    /// It cannot be done in the state that things are in.
    BusinessRule,
    /// This server does not do that.
    NotSupported,
    /// It is more than this server does at once.
    TooCostly,
    /// Something is missing from the answer.
    Incomplete,
    /// Somebody else did not answer, and might in a moment.
    Transient,
    /// Something broke here.
    Exception,
    /// It did not work, and that is all there is to say.
    Processing,
    /// Nothing went wrong.
    Informational,
}

/// One thing to say about a request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    /// How bad it is.
    pub severity: Severity,
    /// What kind of thing it is.
    pub code: IssueCode,
    /// What it is, for a person. It is written to logs on its way, so nothing about a patient is in it.
    pub diagnostics: String,
    /// Which parts of the request it is about.
    pub expression: Vec<String>,
}

/// An answer that is about the request and not what was asked for.
///
/// FHIR wants at least one issue, so when there is none to give, the answer has one that says so.
#[must_use]
pub fn operation_outcome(issues: &[Issue]) -> Value {
    let unsaid = [Issue {
        severity: Severity::Error,
        code: IssueCode::Processing,
        diagnostics: "Unspecified processing error.".to_owned(),
        expression: Vec::new(),
    }];
    let issues = if issues.is_empty() { &unsaid } else { issues };
    content(json!({ "resourceType": "OperationOutcome", "issue": issues })).into()
}
