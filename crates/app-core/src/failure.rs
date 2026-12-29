//! What can go wrong when a page asks the API, in the words a page needs.

use axum::http::StatusCode;
use openrunic_i18n::{Language, say};
use openrunic_schema::Issue;
use serde::Deserialize;

/// Why there is nothing to show, or why a change was not made.
///
/// A page passes it on with `?` and gets the right state, in the reader's language and with the right
/// status. Nobody has to know what the API said to do that, and nobody can take it for an empty list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What kind of failure it is.
    pub kind: FailureKind,
    /// What the API said about it, in its own words and for a person: "No such patient."
    pub detail: String,
    /// Which reason the API gave, where it has several: `facility` when something is at a site that they have no access to.
    pub reason: Option<Box<str>>,
    /// What was wrong with what was sent, piece by piece.
    pub issues: Vec<Issue>,
    /// The number under which the API's log has it.
    pub request: Option<String>,
    /// What there was to see: see [`Failure::about`].
    pub(crate) subject: Option<String>,
    /// Whether it stands in the chart of one patient: see [`Failure::in_a_chart`].
    pub(crate) is_in_a_chart: bool,
}

/// The kinds a page tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// Nobody is signed in any more, or the API does not accept who is. It ends the session.
    SignedOut,
    /// This person may not.
    Forbidden,
    /// There is no such thing, or not for this person, which the API does not tell apart.
    NotFound,
    /// The API has no such feature yet.
    NotBuilt,
    /// What was sent does not go: it is not valid, or it contradicts what is there.
    Refused,
    /// Something went wrong on our side: the API is there and could not answer, or this server could not go on.
    Broken,
    /// The API did not answer at all. After a change that means nobody knows whether it was made.
    Unreachable,
    /// The API answered with something this server cannot read.
    Unreadable,
}

impl FailureKind {
    /// Whether the API has said no. After a change it is certain then that nothing was changed, and any other failure leaves
    /// that open.
    #[must_use]
    pub fn is_a_no(self) -> bool {
        matches!(
            self,
            Self::Forbidden | Self::NotFound | Self::NotBuilt | Self::Refused
        )
    }
}

impl Failure {
    /// A failure with nothing to add.
    pub fn new(kind: FailureKind) -> Self {
        Self {
            kind,
            detail: String::new(),
            reason: None,
            issues: Vec::new(),
            request: None,
            subject: None,
            is_in_a_chart: false,
        }
    }

    /// Says what there was to see, as a text that fits into "openrunic could not find {subject}". Without
    /// it the page says "this screen", which is no help when it is a patient who cannot be found.
    ///
    /// ```
    /// # use openrunic_app_core::{Answer, Visit};
    /// # use openrunic_i18n::say;
    /// # async fn chart(visit: Visit, path: String) -> Answer<serde_json::Value> {
    /// let patient = visit.get(&path).await;
    /// let patient = patient.map_err(|failure| failure.about(say!(visit.t, "chart.boundary.patient.subject")))?;
    /// # Ok(patient)
    /// # }
    /// ```
    #[must_use]
    pub fn about(self, subject: &str) -> Self {
        let subject = Some(subject.to_owned());
        Self { subject, ..self }
    }

    /// The same for a chart, or something in it such as a note. When the API finds none, it can be there in a chart that
    /// is closed to whoever asks. Somebody who comes from a list with the name in it has to know that, and who can open it.
    #[must_use]
    pub fn in_a_chart(self, subject: &str) -> Self {
        Self {
            is_in_a_chart: true,
            ..self.about(subject)
        }
    }

    /// What went wrong, in words for whoever wanted to see `subject`: a title, and a sentence.
    ///
    /// `?` and [`Visit::part`](crate::Visit::part) say it by themselves. This is for a place where neither fits, such
    /// as one line of a list.
    #[must_use]
    pub fn explained(&self, t: Language, subject: &str) -> (&'static str, String) {
        let detail = Some(&self.detail).filter(|detail| !detail.is_empty());
        match self.kind {
            FailureKind::SignedOut => (
                say!(t, "common.error.session.title"),
                say!(t, "common.error.session.message").to_owned(),
            ),
            FailureKind::Forbidden => match (self.reason.as_deref(), detail) {
                (Some("facility"), _) => (
                    say!(t, "common.error.site.title"),
                    say!(t, "common.error.site.message", subject = subject),
                ),
                // It is not their role, and the API said what it is.
                (Some(_), Some(detail)) => (say!(t, "common.error.refused.title"), detail.clone()),
                _ => (
                    say!(t, "common.error.forbidden.title"),
                    say!(t, "common.error.forbidden.message", subject = subject),
                ),
            },
            FailureKind::NotFound if self.is_in_a_chart => (
                say!(t, "common.error.notFound.title"),
                format!(
                    "{} {}",
                    say!(t, "common.error.chart.message", subject = subject),
                    say!(t, "common.closed.charts.who"),
                ),
            ),
            FailureKind::NotFound => (
                say!(t, "common.error.notFound.title"),
                say!(t, "common.error.notFound.message", subject = subject),
            ),
            FailureKind::NotBuilt => (
                say!(t, "common.error.notBuilt.title"),
                say!(t, "common.error.notBuilt.message", subject = subject),
            ),
            FailureKind::Refused => (
                say!(t, "common.error.refused.title"),
                // The API said why, and nobody else can.
                detail
                    .cloned()
                    .unwrap_or_else(|| say!(t, "common.error.refused.message", subject = subject)),
            ),
            FailureKind::Broken => (
                say!(t, "common.error.server.title"),
                // Only where there is a number can somebody report it.
                match self.request {
                    Some(_) => say!(t, "common.error.server.message", subject = subject),
                    None => say!(t, "common.error.unknown.message", subject = subject),
                },
            ),
            FailureKind::Unreachable => (
                say!(t, "common.error.network.title"),
                say!(t, "common.error.network.message", subject = subject),
            ),
            FailureKind::Unreadable => (
                say!(t, "common.error.unknown.title"),
                say!(t, "common.error.unknown.message", subject = subject),
            ),
        }
    }

    /// Reads what the API answered instead of what was asked for.
    ///
    /// A problem document says why. Something else, such as the page of a proxy, does not, and is not
    /// quoted either.
    pub(crate) fn answered(status: StatusCode, body: &[u8]) -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Problem {
            title: String,
            detail: Option<String>,
            reason: Option<Box<str>>,
            #[serde(default)]
            errors: Vec<Issue>,
            request_id: Option<String>,
        }
        let kind = match status {
            StatusCode::UNAUTHORIZED => FailureKind::SignedOut,
            StatusCode::FORBIDDEN => FailureKind::Forbidden,
            StatusCode::NOT_FOUND => FailureKind::NotFound,
            StatusCode::NOT_IMPLEMENTED => FailureKind::NotBuilt,
            status if status.is_client_error() => FailureKind::Refused,
            _ => FailureKind::Broken,
        };
        match serde_json::from_slice::<Problem>(body) {
            Err(_) => Self::new(kind),
            Ok(problem) => Self {
                kind,
                detail: problem.detail.unwrap_or(problem.title),
                reason: problem.reason,
                issues: problem.errors,
                request: problem.request_id,
                ..Self::new(kind)
            },
        }
    }

    /// The status of the page that shows it.
    pub(crate) fn status(&self) -> StatusCode {
        match self.kind {
            FailureKind::SignedOut => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::NotBuilt => StatusCode::NOT_IMPLEMENTED,
            FailureKind::Refused => StatusCode::BAD_REQUEST,
            FailureKind::Broken => StatusCode::INTERNAL_SERVER_ERROR,
            FailureKind::Unreadable => StatusCode::BAD_GATEWAY,
            FailureKind::Unreachable => StatusCode::SERVICE_UNAVAILABLE,
        }
    }

    /// Whether asking again may help.
    pub(crate) fn may_pass(&self) -> bool {
        matches!(
            self.kind,
            FailureKind::Broken | FailureKind::Unreachable | FailureKind::Unreadable
        )
    }
}
