//! Saying what is meant on a page, in the words of whoever looks at it.

use crate::Failure;
use regex::Regex;
use std::fmt;

/// Words as a test writes them down.
///
/// However a page breaks its lines, words are compared with one space between them.
#[derive(Clone, Debug, PartialEq)]
pub enum Words {
    /// Somewhere in the text, in capitals or not. This is what a plain string means.
    Containing(String),
    /// The whole text, to the letter.
    Exactly(String),
    /// A regular expression finds something in the text.
    Matching(String),
}

/// The whole text, to the letter.
pub fn exactly(words: impl Into<String>) -> Words {
    Words::Exactly(words.into())
}

/// A text in which this regular expression finds something.
pub fn matching(pattern: impl Into<String>) -> Words {
    Words::Matching(pattern.into())
}

impl Words {
    /// The one form all three are compared in.
    pub(crate) fn pattern(&self) -> Result<Regex, Failure> {
        let pattern = match self {
            Self::Containing(words) => format!("(?i){}", regex::escape(&tidy(words))),
            Self::Exactly(words) => format!(r"\A{}\z", regex::escape(&tidy(words))),
            Self::Matching(pattern) => pattern.clone(),
        };
        Regex::new(&pattern)
            .map_err(|error| Failure::CouldNotRun(format!("{self} cannot be compared: {error}")))
    }
}

/// A text with one space wherever it had any number of spaces and line breaks.
pub(crate) fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl From<&str> for Words {
    fn from(words: &str) -> Self {
        Self::Containing(words.to_owned())
    }
}

impl From<String> for Words {
    fn from(words: String) -> Self {
        Self::Containing(words)
    }
}

impl fmt::Display for Words {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Containing(words) => write!(out, "\"{words}\""),
            Self::Exactly(words) => write!(out, "exactly \"{words}\""),
            Self::Matching(pattern) => write!(out, "/{pattern}/"),
        }
    }
}

/// Something on a page.
///
/// A test means one thing by it. When two things on the page fit, that is a failure and not a guess,
/// unless the test says which one, as with [`first`](Find::first).
#[derive(Clone, Debug)]
pub struct Find {
    pub(crate) by: By,
    pub(crate) says: Option<Words>,
    pub(crate) which: Which,
    pub(crate) inside: Option<Box<Find>>,
}

/// What something is recognised by.
#[derive(Clone, Debug)]
pub(crate) enum By {
    /// Its role for a screen reader and, where it matters, its name.
    Role(String, Option<Words>),
    /// The label of a field.
    Field(Words),
    /// What is written there.
    Text(Words),
    /// A CSS selector, for what has neither a role nor words, such as the box a table scrolls in.
    Selector(String),
}

/// Which one of several is meant.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Which {
    Only,
    /// Counted from 0.
    At(usize),
    Last,
}

/// Something with this role and this name, as a screen reader would announce them.
pub fn role(role: &str, name: impl Into<Words>) -> Find {
    Find::by(By::Role(role.to_owned(), Some(name.into())))
}

/// Something with this role, whatever it is called.
pub fn any(role: &str) -> Find {
    Find::by(By::Role(role.to_owned(), None))
}

/// A button.
pub fn button(name: impl Into<Words>) -> Find {
    role("button", name)
}

/// A link.
pub fn link(name: impl Into<Words>) -> Find {
    role("link", name)
}

/// A heading.
pub fn heading(name: impl Into<Words>) -> Find {
    role("heading", name)
}

/// A dialog.
pub fn dialog(name: impl Into<Words>) -> Find {
    role("dialog", name)
}

/// Something to fill in, by its label.
pub fn field(label: impl Into<Words>) -> Find {
    Find::by(By::Field(label.into()))
}

/// The innermost thing that says this.
pub fn text(words: impl Into<Words>) -> Find {
    Find::by(By::Text(words.into()))
}

/// What a CSS selector picks, for what has neither a role nor words.
pub fn selector(selector: &str) -> Find {
    Find::by(By::Selector(selector.to_owned()))
}

impl Find {
    fn by(by: By) -> Self {
        Self {
            by,
            says: None,
            which: Which::Only,
            inside: None,
        }
    }

    /// Only if this is written in it. For what a screen reader reads out and does not call by a name,
    /// such as a message, and for a dialog that has to say what it is about.
    #[must_use]
    pub fn saying(self, words: impl Into<Words>) -> Self {
        Self {
            says: Some(words.into()),
            ..self
        }
    }

    /// Only where it is inside this.
    #[must_use]
    pub fn inside(self, outer: &Find) -> Self {
        Self {
            inside: Some(Box::new(outer.clone())),
            ..self
        }
    }

    /// The first of several, in the order they are read.
    #[must_use]
    pub fn first(self) -> Self {
        self.at(0)
    }

    /// The one with this many before it, in the order they are read.
    #[must_use]
    pub fn at(self, before: usize) -> Self {
        Self {
            which: Which::At(before),
            ..self
        }
    }

    /// The last of several, in the order they are read.
    #[must_use]
    pub fn last(self) -> Self {
        Self {
            which: Which::Last,
            ..self
        }
    }
}

impl fmt::Display for Find {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.which {
            Which::Only => {}
            Which::At(0) => out.write_str("the first ")?,
            Which::At(before) => write!(out, "number {} of ", before + 1)?,
            Which::Last => out.write_str("the last ")?,
        }
        match &self.by {
            By::Role(role, Some(name)) => write!(out, "{role} {name}")?,
            By::Role(role, None) => write!(out, "{role}")?,
            By::Field(label) => write!(out, "field {label}")?,
            By::Text(words) => write!(out, "text {words}")?,
            By::Selector(selector) => write!(out, "{selector}")?,
        }
        if let Some(words) = &self.says {
            write!(out, " saying {words}")?;
        }
        match &self.inside {
            Some(outer) => write!(out, " inside {outer}"),
            None => Ok(()),
        }
    }
}
