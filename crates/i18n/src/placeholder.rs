//! The places in a text that are filled in, written `{name}`.
//!
//! The build script reads this file as well: it compares the places of a translation with those of
//! the text it was made from.

/// The first place in a text: what stands before it, its name, and what stands after it.
///
/// A name begins with a letter and has letters, digits and underscores. Any other brace is a part
/// of the text, so a sentence may contain one.
pub fn first_in(text: &str) -> Option<(&str, &str, &str)> {
    text.match_indices('{').find_map(|(at, _)| {
        let (before, place) = text.split_at(at);
        let (name, after) = place.strip_prefix('{')?.split_once('}')?;
        let is_name = name.starts_with(|first: char| first.is_ascii_alphabetic())
            && name
                .chars()
                .all(|letter| letter.is_ascii_alphanumeric() || letter == '_');
        is_name.then_some((before, name, after))
    })
}
