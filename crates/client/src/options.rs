//! Which entries of a list answer what somebody types, and which one an arrow key leads to.
//!
//! A server uses the same ranking, so a list looks the same whether the browser narrowed it or a
//! page did.

use std::mem::replace;

use crate::text::trimmed;

/// How what somebody types has to stand in an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Letters {
    /// As it was typed, from the beginning of a word on. This is the ordinary case, because Enter
    /// chooses the closest entry, and that one has to say what somebody typed. A short name stands
    /// in the middle of many words: "AST" is in "contrast".
    Together,
    /// In the same order, also with others between them, so that "fesh" finds "Fee sheet". Only for
    /// an entry that opens a page: the wrong page is soon left again.
    Apart,
}

/// How closely an entry answers what was typed: the lower, the closer. `None` means that it does
/// not, and that it is left out.
///
/// `label` is what the entry says and `words` are more words it can be found by. One in which the
/// letters stand apart never comes before one that says what was typed. A list that jumps about is
/// worse than one that never moves.
#[must_use]
pub fn closeness(label: &str, words: &str, letters: Letters, typed: &str) -> Option<u8> {
    let typed = trimmed(typed).to_lowercase();
    let label = label.to_lowercase();
    let everything = format!("{label} {}", words.to_lowercase());
    if typed.is_empty() {
        Some(1)
    } else if label.starts_with(&typed) {
        Some(0)
    } else if has_words_from(&label, &typed) {
        Some(1)
    } else if has_words_from(&everything, &typed)
        || letters == Letters::Apart && everything.contains(&typed)
    {
        Some(2)
    } else if letters == Letters::Apart && appear_in_order(&typed, &everything) {
        Some(3)
    } else {
        None
    }
}

/// Whether this is in the text from the beginning of a word on. A word begins behind everything that is
/// neither a letter nor a digit, so "lead" is in "12-lead".
fn has_words_from(text: &str, typed: &str) -> bool {
    let mut before = ' ';
    text.char_indices().any(|(place, letter)| {
        let begins = !replace(&mut before, letter).is_alphanumeric();
        begins && text[place..].starts_with(typed)
    })
}

fn appear_in_order(letters: &str, text: &str) -> bool {
    let mut text = text.chars();
    letters
        .chars()
        .all(|letter| text.any(|character| character == letter))
}

/// The entries that answer what was typed, closest first, as places in the given order. Each says
/// what [`closeness`] asks of it. Entries that answer equally well keep that order, so the second
/// one is always the same one.
#[must_use]
pub fn answering<'a>(
    entries: impl IntoIterator<Item = (&'a str, &'a str, Letters)>,
    typed: &str,
) -> Vec<usize> {
    let mut found: Vec<(u8, usize)> = entries
        .into_iter()
        .enumerate()
        .filter_map(|(place, (label, words, letters))| {
            Some((closeness(label, words, letters, typed)?, place))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, place)| place).collect()
}

/// A key that moves along a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// Arrow down, or right along a strip of tabs.
    Next,
    /// Arrow up, or left along a strip of tabs.
    Previous,
    /// Home.
    First,
    /// End.
    Last,
}

impl Move {
    /// What a key means in a list that runs from top to bottom.
    #[must_use]
    pub fn along_a_list(key: &str) -> Option<Self> {
        match key {
            "ArrowDown" => Some(Self::Next),
            "ArrowUp" => Some(Self::Previous),
            "Home" => Some(Self::First),
            "End" => Some(Self::Last),
            _ => None,
        }
    }

    /// What a key means in a strip of tabs.
    #[must_use]
    pub fn along_a_strip(key: &str) -> Option<Self> {
        match key {
            "ArrowRight" => Some(Self::Next),
            "ArrowLeft" => Some(Self::Previous),
            _ => Self::along_a_list(key).filter(|to| matches!(to, Self::First | Self::Last)),
        }
    }

    /// Where it leads in a list of `count` entries, round the end and the beginning. From
    /// nowhere, an arrow leads to the entry it would reach first. An empty list has no answer.
    #[must_use]
    pub fn from(self, place: Option<usize>, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        Some(match (self, place) {
            (Self::Next, Some(place)) if place < last => place + 1,
            (Self::Previous, Some(place)) if place > 0 => place - 1,
            (Self::First | Self::Next, _) => 0,
            (Self::Last | Self::Previous, _) => last,
        })
    }
}
