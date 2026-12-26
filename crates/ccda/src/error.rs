use std::borrow::Cow;
use std::fmt;

/// Why a document could not be read, and where.
///
/// Documents come from other systems, so sooner or later one arrives cut short, re-encoded or built by
/// something with its own reading of the standard. Whoever looks into it has the document in one window
/// and this in another, so it says where to look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    message: Cow<'static, str>,
    /// Where in the document, counted as JavaScript counts a string: in UTF-16 units.
    pub offset: usize,
}

impl Error {
    pub(crate) fn new(message: impl Into<Cow<'static, str>>, offset: usize) -> Self {
        Self {
            message: message.into(),
            offset,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at offset {})", self.message, self.offset)
    }
}

impl std::error::Error for Error {}
