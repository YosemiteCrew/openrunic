//! Texts by their names, and the values that are filled into them.

use crate::{Language, placeholder};

/// A text in every language. The table of all of them is made by `build.rs`.
#[doc(hidden)]
#[derive(Debug, PartialEq, Eq)]
pub struct Text {
    pub name: &'static str,
    /// The names of the places that are filled in, in alphabetical order.
    pub values: &'static [&'static str],
    /// What the compiler says to whoever fills in anything else.
    pub takes: &'static str,
    /// The text in each language of [`Language::ALL`]. Where a language has none, this is already
    /// the text of the language it falls back to.
    pub texts: [&'static str; Language::ALL.len()],
}

/// A text that openrunic can say, and the names of the values it needs. [`message!`] makes one.
///
/// Where a table decides what is said, the table holds messages: a state of an order beside its
/// word, for example. Everywhere else [`say!`] is shorter.
///
/// [`message!`]: crate::message!
/// [`say!`]: crate::say!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message<const VALUES: usize = 0> {
    text: &'static Text,
    values: [&'static str; VALUES],
}

impl<const VALUES: usize> Message<VALUES> {
    /// What `message!` expands to. An error is what the compiler says.
    #[doc(hidden)]
    pub const fn new(
        text: &'static Text,
        values: [&'static str; VALUES],
    ) -> Result<Self, &'static str> {
        let mut needed = text.values;
        while let [value, others @ ..] = needed {
            if !contains(&values, value) {
                return Err(text.takes);
            }
            needed = others;
        }
        if text.values.len() == VALUES {
            Ok(Self { text, values })
        } else {
            Err(text.takes)
        }
    }
}

const fn contains(mut names: &[&str], name: &str) -> bool {
    while let [first, others @ ..] = names {
        if is_same(first.as_bytes(), name.as_bytes()) {
            return true;
        }
        names = others;
    }
    false
}

/// `==`, which cannot be used while compiling.
const fn is_same(mut left: &[u8], mut right: &[u8]) -> bool {
    while let ([first, others @ ..], [second, others_right @ ..]) = (left, right) {
        if *first != *second {
            return false;
        }
        (left, right) = (others, others_right);
    }
    left.is_empty() && right.is_empty()
}

impl Language {
    /// A text without values.
    pub const fn text(self, message: Message) -> &'static str {
        self.pick(message.text.texts)
    }

    /// A text with its values, in the order in which [`message!`](crate::message!) names them.
    ///
    /// [`say!`](crate::say!) does this with the names beside the values. This is for a message that
    /// comes from a table.
    pub fn fill<const VALUES: usize>(
        self,
        message: Message<VALUES>,
        values: [&str; VALUES],
    ) -> String {
        fill(self.pick(message.text.texts), |place| {
            let mut known = message.values.iter().zip(values);
            known
                .find_map(|(name, value)| (*name == place).then_some(value))
                .unwrap_or(place)
        })
    }
}

/// Fills in a text. A value is never searched for places itself, so whatever a patient is called,
/// it comes out as it is.
pub(crate) fn fill<'text>(
    mut text: &'text str,
    value: impl Fn(&'text str) -> &'text str,
) -> String {
    let mut filled = String::new();
    while let Some((before, place, after)) = placeholder::first_in(text) {
        filled += before;
        filled += value(place);
        text = after;
    }
    filled + text
}

/// The words in a text like `roster, view, filter`: what somebody tired types instead of the name
/// of a command.
///
/// They are one text for each command, so that a translator replaces the whole list. Somebody who
/// looks for the flow board in Spanish does not type "flow".
pub fn search_words(words: &str) -> impl Iterator<Item = &str> {
    words
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn a_brace_that_is_no_place_is_a_part_of_the_text() {
        for text in ["A { b } c", "{", "}{", "{}", "{1}", "{a-b}", "{a"] {
            assert_eq!(fill(text, |_| "?"), text);
        }
        assert_eq!(fill("{{a}} {b_1}{c}", |place| place), "{a} b_1c");
    }
}
