//! Text as a browser counts it.
//!
//! A browser counts in UTF-16 units: the place of the caret, `maxlength`, and where a value is cut.
//! And it has its own idea of white space, which is what Rust calls white space with the byte-order
//! mark, without U+0085.

/// Whether a browser's `trim` takes this character away.
#[must_use]
pub fn is_space(character: char) -> bool {
    character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}')
}

/// Without the white space at both ends.
#[must_use]
pub fn trimmed(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// How long a text is for `maxlength`.
#[must_use]
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Splits a text where the caret stands. Inside a character that takes two units there is no
/// place to split, so it goes to the front.
#[must_use]
pub fn split(text: &str, caret: usize) -> (&str, &str) {
    let mut units = 0;
    let at = text
        .char_indices()
        .find(|(_, character)| {
            let here = units;
            units += character.len_utf16();
            here >= caret
        })
        .map_or(text.len(), |(at, _)| at);
    text.split_at(at)
}

/// The beginning of a text, at most `limit` units long. A character that would be cut in half is
/// left out.
#[must_use]
pub fn cut(text: &str, limit: usize) -> &str {
    let mut units = 0;
    let end = text
        .char_indices()
        .find(|(_, character)| {
            units += character.len_utf16();
            units > limit
        })
        .map_or(text.len(), |(at, _)| at);
    text.get(..end).unwrap_or(text)
}
