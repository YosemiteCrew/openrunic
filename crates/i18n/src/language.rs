//! The languages. Which there are and what each of them says comes from the files in `languages/`,
//! which `build.rs` turned into the code that is included below.

use crate::format::Formats;
use crate::message::Text;

/// What a language brings along.
pub(crate) struct About {
    pub tag: &'static str,
    /// The names of the texts it does not have, in alphabetical order.
    pub missing: &'static [&'static str],
    pub formats: Formats,
    /// By the code of a currency, in alphabetical order: its symbol, its name for one, and its name
    /// for every other amount.
    pub currencies: &'static [(&'static str, [&'static str; 3])],
}

include!(concat!(env!("OUT_DIR"), "/languages.rs"));

impl Language {
    /// Its tag, for `<html lang>`, for an address, and for the cookie.
    pub const fn tag(self) -> &'static str {
        self.about().tag
    }

    /// The language with exactly this tag.
    ///
    /// For wherever a language arrives from outside: a part of an address, a cookie, what somebody
    /// has set for themselves. Such a text ends up in `<html lang>`, so it is compared and never
    /// passed on.
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.tag() == tag)
    }

    /// How many of the texts it has, and which it does not have.
    ///
    /// This is counted and nobody can claim it. A text that is added to the source is missing in
    /// every other language from that moment on.
    pub const fn coverage(self) -> Coverage {
        let missing = self.about().missing;
        Coverage {
            translated: TEXTS.len() - missing.len(),
            total: TEXTS.len(),
            missing,
        }
    }
}

/// How much of openrunic can be read in a language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coverage {
    /// How many texts the language has.
    pub translated: usize,
    /// How many there are.
    pub total: usize,
    /// The names of those it does not have, in alphabetical order. Each of them is shown in the
    /// language it falls back to.
    pub missing: &'static [&'static str],
}
