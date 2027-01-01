//! How a call to a partner can fail.

use std::fmt;

use openrunic_schema::Issue;
use serde::Serialize;

use crate::{Capability, Feature};

/// A call to a partner that did not end in an answer.
///
/// Nothing in it is text that somebody wrote for the occasion. It has codes, numbers, the names of
/// fields and references to items, so it can be logged as it is. A code comes from the adapter. What
/// is none is replaced at the end of a call, and wherever a failure is printed, because it may be the
/// partner's own sentence with somebody's name in it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdapterError {
    /// The seam it happened at.
    pub capability: Capability,
    /// What was asked, by the name it has in the call record.
    pub operation: &'static str,
    /// What went wrong.
    pub failure: Failure,
}

/// Every way a call may fail. The list is closed, so whoever forgets one hears it from the
/// compiler.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    /// The partner did not answer in time, or the connection broke before it could.
    ///
    /// It may have done the work all the same. What has an idempotency key can be asked for again,
    /// and so can what changes nothing. About everything else somebody has to find out first, or it
    /// happens twice.
    Timeout {
        /// The time it was given, and not a measurement.
        after_ms: u32,
    },
    /// The partner answered, and refused. It would refuse the same request again.
    Rejected {
        /// The partner's own code. The adapter writes it in lower case with underscores, 64
        /// characters at most. What is not written like that arrives as `not_a_code`.
        reason_code: String,
    },
    /// The partner decided about each item and not about the call.
    ///
    /// This is not a refusal with a note, because the caller has something to do: record what was
    /// accepted and queue the rest. As a refusal, the accepted half would be lost.
    Partial {
        /// What it decided, in the order the items were sent.
        outcomes: Vec<ItemOutcome>,
    },
    /// What was asked is outside the contract, so the partner was not asked at all.
    InvalidRequest {
        /// The fields to blame, and never what was in them.
        issue_paths: Vec<String>,
    },
    /// What the partner sent is not what the contract promises.
    MalformedResponse {
        /// The fields to blame, and never what was in them. A broken answer is the likeliest place
        /// for something that must not be written down.
        issue_paths: Vec<String>,
    },
    /// The partner does not accept that we are who we say, or we do not accept it of a callback.
    Unauthorized {
        /// Which it was, precisely enough for an alert to reach the right person.
        reason: UnauthorizedReason,
    },
    /// This vendor does not offer the feature that the operation needs.
    UnsupportedOperation {
        /// What is missing, so that the caller can do without it.
        feature: Feature,
    },
    /// The partner is down, or takes no work for now.
    ///
    /// It has not got what was asked, so everything can be asked again. An adapter that does not
    /// know this for certain says [`Self::Timeout`].
    Unavailable {
        /// How long to leave it alone, when the partner says.
        retry_after_ms: Option<u32>,
    },
    /// This installation is set up wrongly, which is not the partner's doing.
    ///
    /// It is apart from `Unauthorized` because the people to call are not the same.
    Misconfigured {
        /// What is wrong with it.
        reason: MisconfiguredReason,
        /// The fields of the configuration that are to blame.
        issue_paths: Vec<String>,
    },
}

/// What a partner decided about one of several items.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemOutcome {
    /// The item, by the reference the caller has for it.
    pub item_ref: String,
    /// Whether the partner took it.
    pub accepted: bool,
    /// Why it did not, in the partner's own code, which is written as in [`Failure::Rejected`].
    pub reason_code: Option<String>,
}

/// Why a credential or a signature was not accepted.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnauthorizedReason {
    /// The callback does not carry the signature that the partner would have given it.
    BadSignature,
    /// The partner does not know the credential, or no longer takes it.
    CredentialsRejected,
    /// The credential is good and does not cover this.
    ScopeMissing,
}

/// Why an installation cannot work.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MisconfiguredReason {
    /// The configuration is not what the seam asks for.
    Schema,
    /// The configuration points at a secret that is not there, or that is empty.
    SecretUnresolved,
}

impl Failure {
    /// The partner refused, and this is its code for why.
    #[must_use]
    pub fn rejected(reason_code: &str) -> Self {
        let reason_code = reason_code.to_owned();
        Self::Rejected { reason_code }
    }

    /// Which kind of failure it is, in the word that a call record has for it.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Timeout { .. } => "timeout",
            Self::Rejected { .. } => "rejected",
            Self::Partial { .. } => "partial",
            Self::InvalidRequest { .. } => "invalid_request",
            Self::MalformedResponse { .. } => "malformed_response",
            Self::Unauthorized { .. } => "unauthorized",
            Self::UnsupportedOperation { .. } => "unsupported_operation",
            Self::Unavailable { .. } => "unavailable",
            Self::Misconfigured { .. } => "misconfigured",
        }
    }

    /// Whether the very same call can succeed later.
    ///
    /// It follows from the kind of failure and is not for the caller to guess. It does not say that
    /// nothing has happened: after a [`Self::Timeout`] the partner may have done the work.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(self, Self::Timeout { .. } | Self::Unavailable { .. })
    }

    /// The same failure, with `not_a_code` in the place of what is no code and `$` in the place of what
    /// cannot be the name of a field.
    ///
    /// An adapter that hands on what the partner wrote does not notice it, and the sentence would stand
    /// in the log. The reference of an item stays as it is, because the caller finds its item by that.
    pub(crate) fn in_codes(mut self) -> Self {
        let code = |text: &mut String| {
            let fits = |sign| matches!(sign, b'a'..=b'z' | b'0'..=b'9' | b'_');
            replace_unless(text, 64, fits, "not_a_code");
        };
        let field = |text: &mut String| {
            let fits = |sign: u8| sign.is_ascii_alphanumeric() || b"._$".contains(&sign);
            replace_unless(text, 128, fits, "$");
        };
        match &mut self {
            Self::Rejected { reason_code } => code(reason_code),
            Self::Partial { outcomes } => {
                let refused = outcomes
                    .iter_mut()
                    .filter_map(|item| item.reason_code.as_mut());
                refused.for_each(code);
            }
            Self::InvalidRequest { issue_paths }
            | Self::MalformedResponse { issue_paths }
            | Self::Misconfigured { issue_paths, .. } => issue_paths.iter_mut().for_each(field),
            Self::Timeout { .. }
            | Self::Unauthorized { .. }
            | Self::UnsupportedOperation { .. }
            | Self::Unavailable { .. } => {}
        }
        self
    }
}

/// Puts something else in the place of a text that is empty, longer than this, or has any other sign in it.
fn replace_unless(text: &mut String, longest: usize, fits: fn(u8) -> bool, instead: &str) {
    if !(1..=longest).contains(&text.len()) || !text.bytes().all(fits) {
        instead.clone_into(text);
    }
}

impl fmt::Display for Failure {
    /// The kind, and after it whatever codes, names and numbers there are.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind())?;
        // The failure of an adapter that does not even start comes from no call, so nobody has looked at
        // its codes yet.
        match &self.clone().in_codes() {
            Self::Timeout { after_ms } => write!(f, " after {after_ms}ms"),
            Self::Rejected { reason_code } => write!(f, " ({reason_code})"),
            Self::Partial { outcomes } => {
                let accepted = outcomes.iter().filter(|outcome| outcome.accepted).count();
                let rejected = outcomes.len() - accepted;
                write!(f, " ({accepted} accepted, {rejected} rejected)")
            }
            Self::InvalidRequest { issue_paths } | Self::MalformedResponse { issue_paths } => {
                write!(f, " ({} issues)", issue_paths.len())
            }
            Self::Unauthorized { reason } => write!(f, " ({reason})"),
            Self::UnsupportedOperation { feature } => write!(f, " ({feature})"),
            Self::Unavailable { .. } => Ok(()),
            Self::Misconfigured {
                reason,
                issue_paths,
            } => write!(f, " ({reason}: {})", issue_paths.join(", ")),
        }
    }
}

impl fmt::Display for AdapterError {
    /// One line that is safe next to an audit event.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            capability,
            operation,
            failure,
        } = self;
        write!(f, "{capability}.{operation}: {failure}")
    }
}

impl std::error::Error for AdapterError {}

/// Writes a name as it is sent, so that a sentence and a record have the same word for a thing.
macro_rules! named {
    ($($name:ty),+) => {
        $(impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.serialize(f)
            }
        })+
    };
}

named!(Capability, Feature, UnauthorizedReason, MisconfiguredReason);

/// Where the problems are, each place once, and nothing about what was found there.
///
/// This is what stands between a value that was refused and a log. A message can quote the value,
/// and where prescriptions and card references pass that is a disclosure, so only the paths get
/// through. `$` is the value as a whole, which is where a field that nobody knows is reported.
#[must_use]
pub fn issue_paths(issues: &[Issue]) -> Vec<String> {
    let path = |issue: &Issue| match issue.path.as_str() {
        "" => "$".to_owned(),
        path => path.to_owned(),
    };
    let mut paths: Vec<_> = issues.iter().map(path).collect();
    paths.dedup();
    paths
}
