//! Why a test did not pass.

use std::fmt;

/// Why a test did not pass.
///
/// They are kept apart because a test that could not run has found nothing out, and whoever reads the
/// exit code has to be able to tell.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The page was not what the test said it would be. Exit code 1.
    Found(String),
    /// There was no browser, no server or no set of rules to test with. Exit code 2.
    CouldNotRun(String),
    /// This computer lacks what the test is about, such as a voice. The test has not passed, and the run
    /// does not fail for it.
    NotHere(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Found(what) => out.write_str(what),
            Self::CouldNotRun(why) => write!(out, "could not run: {why}"),
            Self::NotHere(why) => write!(out, "not tried: {why}"),
        }
    }
}

impl std::error::Error for Failure {}

/// Why something did not work at the first attempt.
#[derive(Debug)]
pub(crate) enum Trouble {
    /// It may in a moment, because a page is still being drawn. This is what was there instead.
    NotYet(String),
    /// It never will.
    Never(Failure),
}

impl From<Failure> for Trouble {
    fn from(failure: Failure) -> Self {
        Self::Never(failure)
    }
}

impl From<Trouble> for Failure {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::NotYet(instead) => Self::Found(instead),
            Trouble::Never(failure) => failure,
        }
    }
}
