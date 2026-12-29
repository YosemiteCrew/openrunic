//! What can go wrong with a request, and how it is said.
//!
//! Every answer that is not what was asked for is a [`Problem`]. It says what kind of problem it is,
//! gives a sentence for a person, and names the fields it is about. What went wrong inside stays
//! inside: it is kept for the log, and the answer only says that the request could not be completed.
//!
//! Programs read a problem as RFC 9457 describes it ([`Document`]). Under `/fhir` the same problem is
//! an `OperationOutcome`, because that is what a FHIR client reads.

use std::{convert::Infallible, error::Error, fmt};

use axum::{
    extract::rejection::PathRejection,
    http::{StatusCode, header::HeaderValue},
    response::{IntoResponse, Response},
};
use openrunic_schema::Issue;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What kind of problem it is. A program decides by this what to do next.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
pub enum Kind {
    /// The request cannot be read: the address, the query or the body.
    #[serde(rename = "https://openrunic.org/problems/malformed-request")]
    MalformedRequest,
    /// Nobody knows who is asking.
    #[serde(rename = "https://openrunic.org/problems/unauthenticated")]
    Unauthenticated,
    /// Whoever is asking may not do this.
    #[serde(rename = "https://openrunic.org/problems/forbidden")]
    Forbidden,
    /// There is no such thing, or none that whoever is asking may know of.
    #[serde(rename = "https://openrunic.org/problems/not-found")]
    NotFound,
    /// Something like it is there already, or it is not in a state that allows this.
    #[serde(rename = "https://openrunic.org/problems/conflict")]
    Conflict,
    /// Something cannot go from the state it is in to the one that was asked for.
    #[serde(rename = "https://openrunic.org/problems/invalid-transition")]
    InvalidTransition,
    /// The body can be read, and what it says is not acceptable.
    #[serde(rename = "https://openrunic.org/problems/validation-failed")]
    ValidationFailed,
    /// This installation cannot do it.
    #[serde(rename = "https://openrunic.org/problems/not-implemented")]
    NotImplemented,
    /// A service of somebody else did not do its part.
    #[serde(rename = "https://openrunic.org/problems/upstream-failed")]
    UpstreamFailed,
    /// Something went wrong here.
    #[serde(rename = "https://openrunic.org/problems/internal-error")]
    InternalError,
}

impl Kind {
    /// The status, the title, and what FHIR calls it.
    const fn facts(self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::MalformedRequest => (StatusCode::BAD_REQUEST, "Malformed request", "invalid"),
            Self::Unauthenticated => (StatusCode::UNAUTHORIZED, "Authentication required", "login"),
            Self::Forbidden => (StatusCode::FORBIDDEN, "Not permitted", "forbidden"),
            Self::NotFound => (StatusCode::NOT_FOUND, "Not found", "not-found"),
            Self::Conflict => (StatusCode::CONFLICT, "Conflict", "duplicate"),
            Self::InvalidTransition => (
                StatusCode::CONFLICT,
                "Invalid state transition",
                "business-rule",
            ),
            Self::ValidationFailed => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "Validation failed",
                "invariant",
            ),
            Self::NotImplemented => (
                StatusCode::NOT_IMPLEMENTED,
                "Not implemented",
                "not-supported",
            ),
            Self::UpstreamFailed => (
                StatusCode::BAD_GATEWAY,
                "A partner service failed",
                "transient",
            ),
            Self::InternalError => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Internal error",
                "exception",
            ),
        }
    }

    /// The status of the answer.
    #[must_use]
    pub const fn status(self) -> StatusCode {
        self.facts().0
    }
}

/// Why a request is not answered with what it asked for.
///
/// Its [`source`](Error::source) is what went wrong inside, for the log.
#[derive(Debug)]
pub struct Problem {
    /// What kind of problem it is.
    pub kind: Kind,
    /// The heading, when the usual one of the kind does not say enough.
    pub title: Option<&'static str>,
    /// What happened, for a person.
    pub detail: String,
    /// What is wrong with which field.
    pub issues: Vec<Issue>,
    /// What FHIR calls it, when that is not what it calls the kind.
    code: Option<&'static str>,
    /// Which reason it has, when the kind has several.
    reason: Option<&'static str>,
    /// What went wrong inside. For the log, never for the answer.
    cause: Option<Box<dyn Error + Send + Sync>>,
}

/// What reads a request has to refuse it with something that axum could send. The server sends its own
/// answer in place of this one, because only that can name the request.
impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        self.kind.status().into_response()
    }
}

/// What FHIR calls it when somebody else is busy with the row.
const BUSY: &str = "lock-error";

/// What an answer says when something went wrong here.
const INTERNAL: &str =
    "The request could not be completed. Quote the request id when reporting it.";

impl Problem {
    /// A problem of a kind, with what happened as a sentence.
    pub fn new(kind: Kind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            title: None,
            detail: detail.into(),
            issues: Vec::new(),
            code: None,
            reason: None,
            cause: None,
        }
    }

    /// 400: the request cannot be read.
    pub fn malformed(detail: impl Into<String>) -> Self {
        Self::new(Kind::MalformedRequest, detail)
    }

    /// 401: nobody knows who is asking.
    pub fn unauthenticated(detail: impl Into<String>) -> Self {
        Self::new(Kind::Unauthenticated, detail)
    }

    /// 403: whoever is asking may not do this.
    ///
    /// A refusal belongs in the audit trail, so a route gives one with
    /// [`Caller::refuse`](crate::Caller::refuse).
    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::new(Kind::Forbidden, detail)
    }

    /// 404: there is none, or none that whoever is asking may know of.
    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::new(Kind::NotFound, detail)
    }

    /// 409: it is there already, or not in a state that allows this.
    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::new(Kind::Conflict, detail)
    }

    /// 409: somebody else is busy with the same row, for longer than anybody wants to wait.
    pub(crate) fn busy() -> Self {
        Self::conflict("Somebody is busy with this already. Look at it again in a minute.")
            .coded(BUSY)
    }

    /// Whether the same can go well a moment later, because somebody was busy with the row or something
    /// went wrong here, and not because of what was asked.
    pub(crate) fn may_pass(&self) -> bool {
        self.kind == Kind::InternalError || self.code == Some(BUSY)
    }

    /// 422: the body can be read, and what it says is not acceptable.
    pub fn validation(detail: impl Into<String>, issues: Vec<Issue>) -> Self {
        Self::new(Kind::ValidationFailed, detail).with(issues)
    }

    /// The same for a rule that a route has to check itself, because it needs more than the body to know.
    pub fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::validation("The request body failed validation.", Vec::new()).at(path, message)
    }

    /// 501: this installation cannot do it.
    pub fn not_implemented(detail: impl Into<String>) -> Self {
        Self::new(Kind::NotImplemented, detail)
    }

    /// 502: a service of somebody else did not do its part. The cause goes to the log, so give it codes and
    /// never the words of the service: those can hold anything, a patient's data included.
    pub fn upstream(
        detail: impl Into<String>,
        cause: impl Into<Box<dyn Error + Send + Sync>>,
    ) -> Self {
        Self::new(Kind::UpstreamFailed, detail).because(cause)
    }

    /// 500: something went wrong here. The answer only says so, and the log says what.
    pub fn internal(cause: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self::new(Kind::InternalError, INTERNAL).because(cause)
    }

    /// The same, about these fields.
    #[must_use]
    pub fn with(mut self, issues: Vec<Issue>) -> Self {
        self.issues = issues;
        self
    }

    /// The same, about this field too.
    #[must_use]
    pub fn at(mut self, path: impl Into<String>, message: impl Into<String>) -> Self {
        self.issues.push(Issue {
            path: path.into(),
            message: message.into(),
        });
        self
    }

    /// The same under another heading.
    #[must_use]
    pub fn titled(mut self, title: &'static str) -> Self {
        self.title = Some(title);
        self
    }

    /// The same with another code of the FHIR value set `issue-type`, for a client that decides by it:
    /// a search parameter nobody supports is `not-supported`, and not just `invalid`.
    #[must_use]
    pub fn coded(mut self, code: &'static str) -> Self {
        self.code = Some(code);
        self
    }

    /// The same with the name of its reason, for a client that says different things about different ones. Whoever may not
    /// open something because of the site it is at needs another site, and not another role.
    #[must_use]
    pub fn for_reason(mut self, reason: &'static str) -> Self {
        self.reason = Some(reason);
        self
    }

    /// The same, with what went wrong inside, for the log.
    fn because(mut self, cause: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        self.cause = Some(cause.into());
        self
    }

    /// The problem as a program reads it.
    #[must_use]
    pub fn document(&self, instance: &str, request_id: &str) -> Document {
        let (status, title, _) = self.kind.facts();
        Document {
            kind: self.kind,
            title: self.title.unwrap_or(title).to_owned(),
            status: status.as_u16(),
            detail: self.detail.clone(),
            reason: self.reason.map(str::to_owned),
            instance: instance.to_owned(),
            request_id: request_id.to_owned(),
            errors: self.issues.clone(),
        }
    }

    /// The problem as a FHIR client reads it: one issue for each complaint, and the number of the
    /// request at the end.
    #[must_use]
    pub fn operation_outcome(&self, request_id: &str) -> Value {
        let (_, _, usual) = self.kind.facts();
        let code = self.code.unwrap_or(usual);
        let error = |diagnostics: &str, path: &str| match path {
            "" => json!({ "severity": "error", "code": code, "diagnostics": diagnostics }),
            path => json!({
                "severity": "error",
                "code": code,
                "diagnostics": diagnostics,
                "expression": [path],
            }),
        };
        let mut issues: Vec<_> = self
            .issues
            .iter()
            .map(|issue| error(&issue.message, &issue.path))
            .collect();
        if issues.is_empty() {
            issues.push(error(&self.detail, ""));
        }
        let number = format!("requestId: {request_id}");
        issues.push(
            json!({ "severity": "information", "code": "informational", "diagnostics": number }),
        );
        json!({ "resourceType": "OperationOutcome", "issue": issues })
    }
}

/// Whether something may go from the state it is in to another one.
///
/// ```
/// # use openrunic_api_core::transition;
/// # use openrunic_database::tables::clinical::NoteState::{self, Amended, Draft, Signed};
/// /// Where a note can go from here.
/// fn next(state: NoteState) -> &'static [NoteState] {
///     match state {
///         Draft => &[Signed],
///         Signed => &[Amended],
///         _ => &[],
///     }
/// }
///
/// assert!(transition("note", Draft, Signed, next(Draft)).is_ok());
/// assert_eq!(
///     transition("note", Signed, Draft, next(Signed)).unwrap_err().detail,
///     "A note in SIGNED cannot move to DRAFT. It can move to: AMENDED."
/// );
/// ```
///
/// # Errors
///
/// 409 when it is not among those it can move to.
pub fn transition<S: PartialEq + Serialize>(
    subject: &str,
    from: S,
    to: S,
    allowed: &[S],
) -> Result<(), Problem> {
    if allowed.contains(&to) {
        return Ok(());
    }
    let name = |state: &S| match json!(state) {
        Value::String(name) => name,
        other => other.to_string(),
    };
    let mut allowed: Vec<_> = allowed.iter().map(name).collect();
    allowed.sort_unstable();
    let allowed = match allowed.join(", ") {
        none if none.is_empty() => "nothing".to_owned(),
        some => some,
    };
    let (from, to) = (name(&from), name(&to));
    let detail = format!("A {subject} in {from} cannot move to {to}. It can move to: {allowed}.");
    let problem = Problem::new(Kind::InvalidTransition, detail);
    Err(problem.at("status", format!("expected one of {allowed}")))
}

/// How somebody who is not known signs in, for the header `WWW-Authenticate`.
pub(crate) const CHALLENGE: HeaderValue = HeaderValue::from_static(r#"Bearer realm="openrunic""#);

/// A [`Problem`] as it is sent.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    /// What kind of problem it is.
    #[serde(rename = "type")]
    pub kind: Kind,
    /// The kind in words.
    pub title: String,
    /// The status of the answer once more.
    #[schemars(range(min = 400, max = 599))]
    pub status: u16,
    /// What happened, for a person.
    pub detail: String,
    /// Why, where the kind can have several reasons: `facility` when it is at a site without a grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The path that was asked for.
    pub instance: String,
    /// The number of the request, which is in the log and in the audit trail too.
    pub request_id: String,
    /// What is wrong with which field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<Issue>,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

impl Error for Problem {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause.as_ref().map(|cause| cause.as_ref() as _)
    }
}

/// What the database refuses because of what was sent, or because somebody else is changing the same
/// row, is a problem of the request, and everything else is one of ours. Either way the log has what the
/// database said.
impl From<openrunic_database::Error> for Problem {
    fn from(error: openrunic_database::Error) -> Self {
        let problem = if error.has_no_practice() {
            // The number of the practice comes from the token and nowhere else.
            let detail = "This sign-in is for a practice that openrunic does not have.";
            Self::forbidden(detail).for_reason("practice")
        } else if error.taken().is_some() {
            Self::conflict("There is one like it already.")
        } else if error.busy() {
            Self::busy()
        } else if error.unfit() {
            let detail = "The request has a value in it that cannot be stored or searched for.";
            Self::new(Kind::ValidationFailed, detail)
        } else {
            return Self::internal(error);
        };
        problem.because(error)
    }
}

impl From<serde_json::Error> for Problem {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(error)
    }
}

impl From<PathRejection> for Problem {
    fn from(_: PathRejection) -> Self {
        Self::malformed("The address is not valid.")
    }
}

impl From<Infallible> for Problem {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}
