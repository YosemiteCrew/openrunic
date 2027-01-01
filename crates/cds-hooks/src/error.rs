use std::fmt;

/// The two failures a hook invocation can have.
///
/// A calling EMR shows a clinician a card or it shows them nothing, so the distinction that matters
/// is whether the caller can fix it. Anything else is this server's problem and reaches the caller
/// through the ordinary error path, which is where it belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The request is the caller's to fix. A route answers 400.
    Malformed(String),
    /// No service has this id. A route answers 404.
    NoSuchService(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(message) => f.write_str(message),
            Self::NoSuchService(id) => write!(
                f,
                "This server serves no CDS service called {id}. See /cds-services for the ones it does."
            ),
        }
    }
}

impl std::error::Error for Error {}
