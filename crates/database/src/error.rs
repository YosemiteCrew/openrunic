use std::{fmt, iter::successors};

use deadpool_postgres::{PoolError, TimeoutType};
use tokio_postgres::error::{DbError, SqlState};

/// What can go wrong between here and the database.
pub enum Error {
    /// The address of the database cannot be used, and why.
    Address(String),
    /// There is no connection to be had: the database cannot be reached, or all are in use.
    Unavailable(String),
    /// The database refused what it was asked, or went away while it was answering.
    Refused(tokio_postgres::Error),
    /// Somebody else had the row for as long as anybody waits for one.
    Busy,
    /// These columns of a new or changed row name a row that the practice does not have, or that is in
    /// another chart than it has to be.
    Dangling(Vec<String>),
    /// A row is not what its struct says, or a value cannot be written as a row.
    Unreadable(serde_json::Error),
    /// A migration could not be applied, by name, and why.
    Migration(String, String),
}

impl Error {
    /// The unique constraint this ran into, when it was refused because such a row is already there.
    ///
    /// Its name is empty when it was a trigger that refused, such as the one for a second declaration
    /// of the same emergency.
    #[must_use]
    pub fn taken(&self) -> Option<&str> {
        let Self::Refused(error) = self else {
            return None;
        };
        let refusal = error.as_db_error()?;
        (*refusal.code() == SqlState::UNIQUE_VIOLATION)
            .then(|| refusal.constraint().unwrap_or_default())
    }

    /// Whether somebody else was busy with the same rows for longer than anybody waits for that, or two
    /// were waiting for each other. Trying it again later can go well.
    #[must_use]
    pub fn busy(&self) -> bool {
        let busy = [
            SqlState::LOCK_NOT_AVAILABLE,
            SqlState::T_R_DEADLOCK_DETECTED,
        ];
        match self {
            Self::Busy => true,
            Self::Refused(error) => error.code().is_some_and(|code| busy.contains(code)),
            _ => false,
        }
    }

    /// Whether the database gave up because a statement took too long.
    pub(crate) fn is_late(&self) -> bool {
        let Self::Refused(error) = self else {
            return false;
        };
        error.code() == Some(&SqlState::QUERY_CANCELED)
    }

    /// The columns that name a row which is not there, or in another chart, when it was refused because of
    /// that. There are none when it is two columns that do not go together.
    #[must_use]
    pub fn dangling(&self) -> Option<&[String]> {
        match self {
            Self::Dangling(columns) => Some(columns),
            Self::Refused(error) => {
                let refusal = error.as_db_error()?;
                (*refusal.code() == SqlState::FOREIGN_KEY_VIOLATION).then_some(&[])
            }
            _ => None,
        }
    }

    /// Whether it was refused because the practice is not there for which it was to be written.
    #[must_use]
    pub fn has_no_practice(&self) -> bool {
        let Self::Refused(error) = self else {
            return false;
        };
        let constraint = error.as_db_error().and_then(DbError::constraint);
        constraint.is_some_and(|name| name.ends_with("_tenantId_fkey"))
    }

    /// Whether it was refused because of what a value is: a number that is too large for its column, a
    /// day in the year 0, a text with a character in it that Postgres cannot keep, or a row that breaks
    /// a rule of its table.
    #[must_use]
    pub fn unfit(&self) -> bool {
        let Self::Refused(error) = self else {
            return false;
        };
        error
            .code()
            .is_some_and(|code| is_about_data(code) || *code == SqlState::CHECK_VIOLATION)
    }
}

/// Whether Postgres says that it cannot use the data it was given. All such codes begin alike.
fn is_about_data(code: &SqlState) -> bool {
    code.code().starts_with("22")
}

/// Never a value that was sent or stored. These messages reach logs, and a value can be a patient's.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address(problem) => write!(f, "the address of the database {problem}"),
            Self::Unavailable(problem) => write!(f, "no connection to the database: {problem}"),
            Self::Refused(error) => match error.as_db_error() {
                // What the database says about data it cannot use quotes the data.
                Some(refusal) if is_about_data(refusal.code()) => {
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
            Self::Busy => f.write_str("somebody else had the row all the time"),
            Self::Dangling(columns) => {
                write!(
                    f,
                    "there is no such row as is named in {}",
                    columns.join(", ")
                )
            }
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

impl From<PoolError> for Error {
    fn from(error: PoolError) -> Self {
        // The pool says what it was doing at the time, which means nothing to whoever reads this.
        Self::Unavailable(match &error {
            PoolError::Backend(error) => reasons(error),
            PoolError::Timeout(TimeoutType::Wait) => "all are in use".to_owned(),
            PoolError::Timeout(_) => "it did not answer in time".to_owned(),
            _ => reasons(&error),
        })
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
