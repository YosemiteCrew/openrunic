//! Characters that arrive in two halves.
//!
//! JSON can write a character beyond the first 65,536 as two escapes, `\ud842\udfb7`, and an endpoint
//! that cuts its text without looking sends one of them now and the other in the next piece. There
//! are people with such a character in their name. Half of one is no character and no text can hold
//! it, so until the other half is there its place is taken by a character nobody uses.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// Where the characters begin that stand for a half. They are the last 2,048 there are, and are set
/// aside for private use.
const STANDS_FOR_HALF: u32 = 0x10_F800;

/// The first half there is, and the last that begins a character.
const FIRST: u32 = 0xD800;
const LAST_BEGINNING: u32 = 0xDBFF;

/// Reads JSON that may have half a character in it.
pub(super) fn read<T: DeserializeOwned>(json: &str) -> serde_json::Result<T> {
    serde_json::from_str(json).or_else(|_| serde_json::from_str(&without_halves(json)))
}

/// Text that arrives in pieces, as it can be shown.
#[derive(Default)]
pub(super) struct Shown {
    half: Option<char>,
}

impl Shown {
    /// The next piece without the half of a character at its end, which goes in front of the one
    /// after it.
    pub fn next(&mut self, piece: &str) -> String {
        let mut text: String = self.half.take().into_iter().chain(piece.chars()).collect();
        let begins =
            |letter: char| half(letter).is_some_and(|half| u32::from(half) <= LAST_BEGINNING);
        if text.ends_with(begins) {
            self.half = text.pop();
        }
        joined(&text)
    }
}

/// Puts together every two halves in a value that has arrived whole.
pub(super) fn settle(value: &mut Value) {
    match value {
        Value::String(text) => *text = joined(text),
        Value::Array(items) => items.iter_mut().for_each(settle),
        Value::Object(fields) => fields.values_mut().for_each(settle),
        _ => {}
    }
}

/// Text with every two halves put together. One that stayed alone becomes the character that says
/// that something is missing.
pub(super) fn joined(text: &str) -> String {
    let mut units = Vec::with_capacity(text.len());
    for letter in text.chars() {
        match half(letter) {
            Some(half) => units.push(half),
            None => units.extend_from_slice(letter.encode_utf16(&mut [0; 2])),
        }
    }
    String::from_utf16_lossy(&units)
}

fn half(letter: char) -> Option<u16> {
    let place = u32::from(letter).checked_sub(STANDS_FOR_HALF)?;
    u16::try_from(FIRST + place).ok()
}

fn without_halves(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let mut rest = json;
    while let Some((before, escape)) = rest.find('\\').and_then(|at| rest.split_at_checked(at)) {
        out.push_str(before);
        let length = match (unit(escape), escape.get(6..).and_then(unit)) {
            (Some(FIRST..=LAST_BEGINNING), Some(0xDC00..=0xDFFF)) => 12,
            (Some(half @ FIRST..=0xDFFF), _) => {
                out.extend(char::from_u32(STANDS_FOR_HALF + half - FIRST));
                rest = escape.get(6..).unwrap_or_default();
                continue;
            }
            _ => 2,
        };
        // A backslash is followed by one of a few plain letters, or this is not JSON at all.
        let (kept, after) = escape.split_at_checked(length).unwrap_or((escape, ""));
        out.push_str(kept);
        rest = after;
    }
    out + rest
}

/// The number of an escape such as `\ud842`, when the text begins with one.
fn unit(text: &str) -> Option<u32> {
    let digits = text.strip_prefix("\\u")?.get(..4)?;
    u32::from_str_radix(digits, 16).ok()
}
