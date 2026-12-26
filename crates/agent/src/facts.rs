//! What crosses from the half of the assistant that reads to the half that prepares changes.
//!
//! The first half may read what a patient or somebody outside the practice wrote. Looking for bad
//! intentions in that does not work: the texts that do harm are fluent, reasonable requests. So
//! nothing here judges what a text means. Identifiers, codes, choices, numbers and dates cross, and
//! whatever could be a sentence does not.

use serde_json::{Map, Value};

use crate::hash::written;

/// How deep a value may be nested before the rest of it is left behind.
const DEEPEST: usize = 8;

/// How many entries of one list cross.
const LONGEST: usize = 100;

/// Everything that was read, as the message the second half is given. None when nothing of it may
/// cross.
pub(crate) fn message<'a>(read: impl Iterator<Item = &'a Value>) -> Option<String> {
    let facts: Vec<_> = read.filter_map(|value| typed(value, 0)).collect();
    (!facts.is_empty()).then(|| {
        let facts = written(&Value::Array(facts));
        format!("Values read from the record, already checked. Use only these:\n{facts}")
    })
}

/// What of a value may cross, or none when nothing is left. It is `depth` levels down in another one.
pub(crate) fn typed(value: &Value, depth: usize) -> Option<Value> {
    if depth > DEEPEST {
        return None;
    }
    match value {
        Value::String(text) => is_token(text).then(|| value.clone()),
        Value::Array(items) => {
            let items = items.iter().take(LONGEST);
            let items: Vec<_> = items.filter_map(|item| typed(item, depth + 1)).collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
        Value::Object(fields) => {
            let fields = fields.iter().filter(|(name, _)| is_token(name));
            let typed =
                |(name, value): (&String, _)| Some((name.clone(), typed(value, depth + 1)?));
            let fields: Map<_, _> = fields.filter_map(typed).collect();
            (!fields.is_empty()).then_some(Value::Object(fields))
        }
        plain => Some(plain.clone()),
    }
}

/// Whether a text is a value and not a sentence: a short one, without a space, out of the characters
/// that identifiers, codes and dates are made of.
///
/// An instruction hidden in one unbroken word has very little room, and it still cannot reach a tool
/// that nobody granted.
pub(crate) fn is_token(text: &str) -> bool {
    text.len() <= 128
        && text.starts_with(|first: char| first.is_ascii_alphanumeric())
        && text
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "._:/@+-".contains(letter))
}
