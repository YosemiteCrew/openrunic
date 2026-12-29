//! Why a tool did not answer.

use std::{error, fmt};

use crate::Method;

/// Why a tool did not answer.
///
/// What it says is shown to the person in the conversation, and it never repeats anything a chart
/// or the API said: a message about a failure leaves the practice as surely as an answer does.
#[derive(Debug)]
pub enum Error {
    /// This tool does not take what the model sent.
    Arguments(&'static str),
    /// This tool gave back something other than what it says it gives.
    Output(&'static str),
    /// The API described something to a tool in a shape the tool does not know.
    Unexpected {
        /// The tool.
        tool: &'static str,
        /// What it read, with its article: `a list`.
        what: &'static str,
    },
    /// The API answered with something that is not JSON.
    NotJson(serde_json::Error),
    /// The API at this address could not be asked, or its answer did not arrive.
    Unreachable(String, Box<dyn error::Error + Send + Sync>),
    /// The API refused, or failed.
    Refused {
        /// The status it answered with.
        status: u16,
        /// How it was asked.
        method: Method,
        /// What it was asked for.
        path: String,
    },
    /// A tool could not finish, for the reason given.
    Failed(String),
    /// A tool gave back more than the most it may ever give.
    TooManyRows {
        /// The tool.
        tool: &'static str,
        /// How many rows it gave.
        rows: usize,
        /// How many it may give.
        most: usize,
    },
    /// This tool changes the open chart, and no chart is open.
    NoChartOpen(&'static str),
    /// This tool only shows the open chart, and the turn has none to compare a row with.
    NoChartBound(&'static str),
    /// This tool gave back a row of another organisation.
    OtherOrganisation(&'static str),
    /// This tool gave back a row of another chart.
    OtherChart(&'static str),
    /// A list the API gave a tool holds a row of another chart than the encounter's.
    OtherEncounterChart {
        /// The tool.
        tool: &'static str,
        /// What the list is of.
        what: &'static str,
    },
}

impl Error {
    /// The code an operator reads in a log, a person in the conversation and a test in an answer.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Arguments(_) => "AGENT_TOOL_INPUT_INVALID",
            Self::Output(_) | Self::Unexpected { .. } | Self::NotJson(_) => {
                "AGENT_TOOL_OUTPUT_INVALID"
            }
            Self::Unreachable(..) | Self::Refused { .. } | Self::Failed(_) => "AGENT_TOOL_FAILED",
            Self::TooManyRows { .. } | Self::NoChartOpen(_) => "AGENT_SCOPE_DENIED",
            Self::NoChartBound(_)
            | Self::OtherOrganisation(_)
            | Self::OtherChart(_)
            | Self::OtherEncounterChart { .. } => "AGENT_COMPARTMENT_VIOLATION",
        }
    }

    /// Whether the whole turn ends here.
    ///
    /// A row from somebody else's chart is never left out so that the rest can be shown. Leaving it
    /// out would hide the defect that produced it, and that defect is a read across charts.
    #[must_use]
    pub const fn ends_turn(&self) -> bool {
        matches!(
            self,
            Self::NoChartBound(_)
                | Self::OtherOrganisation(_)
                | Self::OtherChart(_)
                | Self::OtherEncounterChart { .. }
        )
    }

    /// Whether the API may have done what it was asked to all the same.
    ///
    /// An answer that got lost or that nobody can read does not say, and an API that failed may have done
    /// so after it had kept a change. Somebody who takes that for a refusal makes the change a second time.
    #[must_use]
    pub const fn may_have_been_done(&self) -> bool {
        matches!(
            self,
            Self::NotJson(_) | Self::Unreachable(..) | Self::Refused { status: 500.., .. }
        )
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arguments(tool) => {
                write!(f, "{tool} was called with arguments its schema rejects.")
            }
            Self::Output(tool) => write!(
                f,
                "{tool} returned a result its own output schema does not describe."
            ),
            Self::Unexpected { tool, what } => write!(
                f,
                "{tool} read {what} the API described differently than expected."
            ),
            Self::NotJson(_) => f.write_str("The API response was not valid JSON."),
            Self::Unreachable(address, _) => {
                write!(f, "The openrunic API at {address} could not be reached.")
            }
            // What the API said about it stays out. A problem document can quote a field.
            Self::Refused {
                status,
                method,
                path,
            } => write!(
                f,
                "The openrunic API answered {status} for {method} {path}."
            ),
            Self::Failed(reason) => f.write_str(reason),
            Self::TooManyRows { tool, rows, most } => write!(
                f,
                "{tool} returned {rows} rows against a declared maximum of {most}."
            ),
            Self::NoChartOpen(tool) => {
                write!(f, "{tool} needs an open chart. Open the patient first.")
            }
            Self::NoChartBound(tool) => write!(
                f,
                "{tool} was asked to read with no chart bound to the turn, so nothing it read back \
                 could be checked. The turn was aborted."
            ),
            Self::OtherOrganisation(tool) => write!(
                f,
                "{tool} returned a row belonging to another organisation. The turn was aborted."
            ),
            Self::OtherChart(tool) => write!(
                f,
                "{tool} returned a row outside the open chart. The turn was aborted."
            ),
            Self::OtherEncounterChart { tool, what } => write!(
                f,
                "{tool} read {what} outside the encounter's chart. The turn was aborted."
            ),
        }
    }
}

impl error::Error for Error {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::NotJson(cause) => Some(cause),
            Self::Unreachable(_, cause) => Some(cause.as_ref()),
            _ => None,
        }
    }
}
