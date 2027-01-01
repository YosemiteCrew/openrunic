//! The command somebody starts with a slash while writing.

use crate::text::{is_space, length, split};

/// The command that is being typed in front of the caret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// What stands behind the slash so far.
    pub typed: String,
    /// Where the slash stands, in UTF-16 units.
    pub start: usize,
}

/// The command in front of the caret, if there is one: a slash at the beginning of a word with
/// nothing but letters, digits and hyphens between it and the caret. The slash in "his/her" or in
/// a date is not a command.
#[must_use]
pub fn command(text: &str, caret: usize) -> Option<Command> {
    let (before, _) = split(text, caret);
    let typed = before.trim_end_matches(|character: char| {
        character.is_alphabetic() || character.is_ascii_digit() || character == '-'
    });
    let head = typed.strip_suffix('/')?;
    if head
        .chars()
        .next_back()
        .is_some_and(|character| !is_space(character))
    {
        return None;
    }
    Some(Command {
        typed: before.get(typed.len()..)?.to_owned(),
        start: length(head),
    })
}

/// Whether an entry of the menu answers what stands behind the slash. The order of the menu stays.
#[must_use]
pub fn answers(name: &str, label: &str, typed: &str) -> bool {
    let typed = typed.to_lowercase();
    name.contains(&typed) || label.to_lowercase().contains(&typed)
}

/// Puts `inserted` in the place of everything from `start` to the caret, with a space in front
/// unless it begins the text or a line, or a space is there. Says the new text and where the
/// caret goes.
#[must_use]
pub fn insert(text: &str, start: usize, caret: usize, inserted: &str) -> (String, usize) {
    let (head, _) = split(text, start);
    let (_, tail) = split(text, caret.max(start));
    let space = if head.is_empty() || head.ends_with(['\n', ' ']) {
        ""
    } else {
        " "
    };
    let written = format!("{head}{space}{inserted}");
    let caret = length(&written);
    (written + tail, caret)
}
