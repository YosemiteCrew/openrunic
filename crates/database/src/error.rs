use std::{fmt, iter::successors};

use tokio_postgres::error::SqlState;

/// What can go wrong between here and the database.
pub enum Error {
    /// The address of the database cannot be used, and why.
    Address(String),
    /// There is no connection to be had: the database cannot be reached, or all are in use.
    Unavailable(String),
    /// The database refused what it was asked, or went away while it was answering.
    Refused(tokio_postgres::Error),
    /// A row is not what its struct says, or a value cannot be written as a row.
    Unreadable(serde_json::Error),
    /// A migration could not be applied, by name, and why.
    Migration(String, String),
}

impl Error {
    /// The unique constraint this ran into, when it was refused because such a row is already there.
    #[must_use]
    pub fn taken(&self) -> Option<&str> {
        let Self::Refused(error) = self else {
            return None;
        };
        let refusal = error.as_db_error()?;
        (*refusal.code() == SqlState::UNIQUE_VIOLATION).then(|| refusal.constraint())?
    }
}

/// Never a value that was sent or stored. These messages reach logs, and a value can be a patient's.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(problem) => write!(f, "the address of the database {problem}"),
            Self::Unavailable(problem) => write!(f, "no connection to the database: {problem}"),
            Self::Refused(error) => match error.as_db_error() {
                // What the database says about data it cannot use quotes the data.
                Some(refusal) if refusal.code().code().starts_with("22") => {
                    let code = refusal.code().code();
                    write!(f, "the database refused a value ({code})")
                }
                Some(refusal) => {
                    let (message, code) = (refusal.message(), refusal.code().code());
                    write!(f, "the database refused: {message} ({code})")
                }
                None => write!(
                    f,
                    "the connection to the database failed: {}",
                    reasons(error)
                ),
            },
            Self::Unreadable(error) => {
                let (line, column) = (error.line(), error.column());
                write!(f, "a row is not what it should be, at {line}:{column}")
            }
            Self::Migration(name, problem) => write!(f, "migration {name}: {problem}"),
        }
    }
}

/// The same words, because a value would otherwise be in the log of whoever prints this for
/// debugging.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for Error {}

impl From<tokio_postgres::Error> for Error {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::Refused(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Unreadable(error)
    }
}

impl From<deadpool_postgres::PoolError> for Error {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        Self::Unavailable(reasons(&error))
    }
}

/// What an error says, and what the errors behind it say about why.
fn reasons(error: &dyn std::error::Error) -> String {
    let behind = successors(error.source(), |error| error.source());
    behind.fold(error.to_string(), |said, error| {
        let reason = error.to_string();
        if said.ends_with(&reason) {
            return said;
        }
        format!("{said}: {reason}")
    })
}
