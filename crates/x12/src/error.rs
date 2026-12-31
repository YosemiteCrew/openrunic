//! The codec's error vocabulary.
//!
//! An 837P that a payer rejects, or an 835 that will not parse, becomes a work item somebody has to
//! action. A billing clerk needs "segment SV1 at position 42, element 02 is not a valid amount", and
//! the claim lifecycle needs to branch on the *kind* of failure to decide whether to retry, re-scrub
//! or escalate. A string can do neither without being parsed back apart.

use std::fmt;

/// Where in a document a problem was found, in reader terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// Zero-based index of the segment within the whole interchange.
    pub segment_index: usize,
    /// The segment's tag, e.g. `CLM`. Empty when the segment could not be read.
    pub segment_tag: String,
    /// One-based element position within the segment, when the fault is elemental.
    pub element_position: Option<usize>,
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(")?;
        if let Some(position) = self.element_position {
            write!(f, "{position:02} of ")?;
        }
        let tag = match self.segment_tag.as_str() {
            "" => "?",
            tag => tag,
        };
        write!(f, "segment {tag} #{})", self.segment_index)
    }
}

/// Which envelope level a control number or a count belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeLevel {
    /// ISA to IEA.
    Interchange,
    /// GS to GE.
    Group,
    /// ST to SE.
    Transaction,
}

/// Why a document could not be read or written.
///
/// Coarse enough to branch on (ten kinds, not ninety) and specific enough to render: each carries the
/// values that were compared, so a message can be rebuilt without re-reading the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The input was empty.
    EmptyInput,
    /// The envelope itself is unreadable: the ISA is not 106 characters, the IEA is missing, a group
    /// is unterminated. Nothing inside can be trusted, so mapping never runs.
    MalformedEnvelope {
        /// What is wrong.
        message: String,
        /// Where, when it is anywhere in particular.
        at: Option<Location>,
    },
    /// A segment appeared where the transaction set does not allow it.
    UnexpectedSegment {
        /// What is wrong.
        message: String,
        /// The segment that appeared.
        at: Location,
        /// The tags that would have been allowed.
        expected: &'static [&'static str],
    },
    /// A segment the transaction set requires was not present.
    MissingSegment {
        /// What is wrong.
        message: String,
        /// The segment, with its qualifier where that is what identifies it.
        tag: &'static str,
    },
    /// A required element was absent or empty.
    MissingElement {
        /// What is wrong.
        message: String,
        /// Where it should have been.
        at: Location,
    },
    /// An element was present but could not be read, or written, as its declared data type.
    InvalidElement {
        /// What is wrong.
        message: String,
        /// Where.
        at: Location,
        /// What was there.
        value: String,
        /// What should have been.
        expected: String,
    },
    /// A trailer's control number does not echo its header's: IEA02 against ISA13, GE02 against GS06,
    /// SE02 against ST02. The classic symptom of two documents concatenated by a broken transport, so
    /// it is fatal.
    ControlMismatch {
        /// Which pair disagrees.
        level: EnvelopeLevel,
        /// What the header said.
        header: String,
        /// What the trailer said.
        trailer: String,
    },
    /// A trailer's count disagrees with what was actually present.
    CountMismatch {
        /// Which trailer.
        level: EnvelopeLevel,
        /// What it declared, or `None` when that was not a count.
        declared: Option<usize>,
        /// What was there.
        actual: usize,
    },
    /// The document is well formed but does not carry the transaction set that was asked for.
    UnsupportedTransaction {
        /// The sets it carries instead.
        found: Vec<String>,
        /// The set asked for.
        expected: &'static str,
    },
    /// An encode input could not produce a valid document: a claim with no service lines, a control
    /// number outside its legal range.
    EncodePrecondition {
        /// What is wrong.
        message: String,
        /// A dotted path into the input, such as `lines.0.units`, so the fee sheet can point at the
        /// offending value.
        path: String,
    },
}

impl Error {
    /// A stable name for the kind of failure, for metrics and for the rendered line.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::EmptyInput => "empty_input",
            Self::MalformedEnvelope { .. } => "malformed_envelope",
            Self::UnexpectedSegment { .. } => "unexpected_segment",
            Self::MissingSegment { .. } => "missing_segment",
            Self::MissingElement { .. } => "missing_element",
            Self::InvalidElement { .. } => "invalid_element",
            Self::ControlMismatch { .. } => "control_mismatch",
            Self::CountMismatch { .. } => "count_mismatch",
            Self::UnsupportedTransaction { .. } => "unsupported_transaction",
            Self::EncodePrecondition { .. } => "encode_precondition",
        }
    }

    pub(crate) fn precondition(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::EncodePrecondition {
            message: message.into(),
            path: path.into(),
        }
    }
}

/// Renders an error as one human line, so that logs, the claim's status reason and the screen all say
/// exactly the same thing.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] ", self.kind())?;
        match self {
            Self::EmptyInput => f.write_str("the interchange is empty"),
            Self::MalformedEnvelope { message, at: None }
            | Self::MissingSegment { message, .. }
            | Self::EncodePrecondition { message, .. } => f.write_str(message),
            Self::MalformedEnvelope {
                message,
                at: Some(at),
            }
            | Self::UnexpectedSegment { message, at, .. }
            | Self::MissingElement { message, at }
            | Self::InvalidElement { message, at, .. } => write!(f, "{at} {message}"),
            Self::ControlMismatch { level, .. } => f.write_str(match level {
                EnvelopeLevel::Interchange => "IEA02 does not echo ISA13",
                EnvelopeLevel::Group => "GE02 does not echo GS06",
                EnvelopeLevel::Transaction => "SE02 does not echo ST02",
            }),
            Self::CountMismatch { level, .. } => f.write_str(match level {
                EnvelopeLevel::Interchange => {
                    "IEA01 does not match the number of functional groups present"
                }
                EnvelopeLevel::Group => {
                    "GE01 does not match the number of transaction sets present"
                }
                EnvelopeLevel::Transaction => {
                    "SE01 does not match the number of segments in the transaction set"
                }
            }),
            Self::UnsupportedTransaction { found, expected } => {
                let found = match found.as_slice() {
                    [] => "none".to_owned(),
                    found => found.join(", "),
                };
                write!(
                    f,
                    "expected a {expected} transaction set, the interchange carries {found}"
                )
            }
        }
    }
}

impl std::error::Error for Error {}
