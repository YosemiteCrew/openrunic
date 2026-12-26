//! The kinds of text that have a form of their own.

use std::{error::Error, fmt, sync::LazyLock};

use regex::Regex;

/// A form text can be required to have.
#[derive(Debug)]
pub(crate) struct Format {
    /// What JSON Schema calls it.
    pub name: &'static str,
    /// What is said when the text does not have it.
    pub message: &'static str,
    /// What it looks like. A URL has no pattern: it is read by the parser that will use it.
    pub pattern: Option<Regex>,
}

/// A day that exists: the pattern knows the length of every month and which years leap.
macro_rules! day {
    () => {
        "(?:(?:[0-9]{2}[2468][048]|[0-9]{2}[13579][26]|[0-9]{2}0[48]|[02468][048]00|[13579][26]00)-02-29\
         |[0-9]{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12][0-9]|3[01])\
         |(?:0[469]|11)-(?:0[1-9]|[12][0-9]|30)|02-(?:0[1-9]|1[0-9]|2[0-8])))"
    };
}

const DAY: &str = concat!("^", day!(), "$");
/// Seconds and a zone are both required, as RFC 3339 has it.
const INSTANT: &str = concat!(
    "^",
    day!(),
    r"T(?:[01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](?:\.[0-9]+)?",
    "(?:Z|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])$"
);
const UUID: &str = "^(?:[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-8][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}\
     |00000000-0000-0000-0000-000000000000|ffffffff-ffff-ffff-ffff-ffffffffffff)$";
const EMAIL: &str = r"^(?:[A-Za-z0-9_'+\-]+\.)*[A-Za-z0-9_'+\-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9\-]*\.)+[A-Za-z]{2,}$";

static FORMATS: LazyLock<Vec<Format>> = LazyLock::new(|| {
    let patterns = [
        ("date", NOT_A_DAY.0, DAY),
        ("date-time", NOT_A_MOMENT.0, INSTANT),
        ("uuid", "Invalid UUID", UUID),
        ("email", "Invalid email address", EMAIL),
    ];
    let mut formats: Vec<_> = patterns
        .into_iter()
        .filter_map(|(name, message, pattern)| {
            let pattern = Some(Regex::new(pattern).ok()?);
            Some(Format {
                name,
                message,
                pattern,
            })
        })
        .collect();
    formats.push(Format {
        name: "uri",
        message: "Invalid URL",
        pattern: None,
    });
    formats
});

/// What is said about a text that is no [`Day`](crate::Day) or no [`Instant`](crate::Instant).
///
/// It says what was expected and never what the text was, like everything here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unreadable(&'static str);

pub(crate) const NOT_A_DAY: Unreadable = Unreadable("expected YYYY-MM-DD");
pub(crate) const NOT_A_MOMENT: Unreadable = Unreadable("Invalid ISO datetime");

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Error for Unreadable {}

/// Whether a text has a format JSON Schema has a name for, such as `date` or `date-time`.
///
/// For a value whose format is not known until something has been read, as in a form somebody drew up.
/// A type says it with an attribute instead.
#[must_use]
pub fn has_format(name: &str, text: &str) -> bool {
    Format::named(name).is_some_and(|format| format.matches(text))
}

impl Format {
    /// The format JSON Schema calls this, when it is one that can be checked.
    pub fn named(name: &str) -> Option<&'static Self> {
        FORMATS.iter().find(|format| format.name == name)
    }

    /// Whether the text has this form.
    pub fn matches(&self, text: &str) -> bool {
        self.pattern.as_ref().map_or_else(
            || url::Url::parse(text).is_ok(),
            |pattern| pattern.is_match(text),
        )
    }
}
