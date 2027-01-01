use std::fmt;

/// What is wrong with a message, in words somebody looking at a wall of pipe characters can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// There is nothing in it.
    Empty,
    /// It starts with some other segment.
    NotMsh,
    /// The first segment ends before it has said what the punctuation is.
    ShortMsh,
    /// One character is declared to mean two things, so fields cannot be told apart.
    RepeatedDelimiter(String),
    /// A segment is too short to have a name. Counted from 1.
    NoIdentifier(usize),
    /// Another message begins at this segment. Counted from 1.
    SecondMessage(usize),
    /// It is about more than one patient, and could only be read as if all of it were about the first.
    SecondPatient,
    /// It gives neither a name nor a number for its patient, or something about them comes before that.
    NoPatient,
    /// It does not say what became of the message it answers.
    NoMsa,
    /// It is another type of message.
    WrongType {
        /// The type that was asked for.
        expected: &'static str,
        /// The type it says it is, which may be nothing.
        received: String,
    },
    /// An ADT event this crate does not handle.
    UnsupportedEvent(String),
    /// A date or time that cannot be read.
    NotATime(String),
    /// A date or time that is well formed and not on the calendar or the clock.
    ImpossibleTime(String),
    /// `RXA-20` is there and is not one of the four codes.
    NotACompletion(String),
    /// `MSA-1` is not one of the three codes.
    NotAnAcknowledgement(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn or<'a>(value: &'a str, nothing: &'a str) -> &'a str {
            if value.is_empty() { nothing } else { value }
        }
        match self {
            Self::Empty => f.write_str("The message is empty."),
            Self::NotMsh => f.write_str("A message must begin with MSH."),
            Self::ShortMsh => {
                f.write_str("The MSH segment is too short to declare its delimiters.")
            }
            Self::RepeatedDelimiter(delimiters) => write!(
                f,
                "This message declares a delimiter twice ({delimiters}), so its fields cannot be told apart."
            ),
            Self::NoIdentifier(position) => write!(f, "Segment {position} has no identifier."),
            Self::SecondMessage(position) => {
                write!(f, "Another message begins at segment {position}.")
            }
            Self::SecondPatient => f.write_str("This message is about more than one patient."),
            Self::NoPatient => f.write_str(
                "This message does not say which patient it is about, or says it too late.",
            ),
            Self::NoMsa => f.write_str("This message has no MSA segment."),
            Self::WrongType { expected, received } => write!(
                f,
                "Expected {} {expected} message, received {}.",
                if *expected == "VXU" { "a" } else { "an" },
                or(received, "no type")
            ),
            Self::UnsupportedEvent(event) => write!(
                f,
                "This codec handles ADT A01, A03, A04, A08; this message is {}.",
                or(event, "untyped")
            ),
            Self::NotATime(value) => write!(f, "Cannot read {value} as an HL7 timestamp."),
            Self::ImpossibleTime(value) => write!(
                f,
                "Cannot read {value} as an HL7 timestamp: the fields are out of range."
            ),
            Self::NotACompletion(code) => {
                write!(
                    f,
                    "RXA-20 is {code}, which does not say what became of the dose."
                )
            }
            Self::NotAnAcknowledgement(code) => write!(
                f,
                "MSA-1 is {}, which is not an acknowledgement code.",
                or(code, "empty")
            ),
        }
    }
}

impl std::error::Error for Error {}
