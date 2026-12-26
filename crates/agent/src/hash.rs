//! One way to write something down as JSON and one hash of it, so that two equal things have one hash.
//!
//! A confirmation is bound to the hash of what was confirmed. If the order of two fields could change
//! that hash, a confirmation would stop fitting the very thing it was given for.

use std::fmt::Write;

use aws_lc_rs::digest::{SHA256, digest};
use openrunic_schema::json;
use serde_json::Value;

/// The SHA-256 of a value, in hexadecimal digits.
pub(crate) fn hash_of(value: &Value) -> String {
    hex(digest(&SHA256, written(&sorted(value)).as_bytes()).as_ref())
}

/// A value as JSON, with the numbers written as a browser writes them.
pub(crate) fn written(value: &Value) -> String {
    // A value has text for names everywhere, which is the only thing that can fail.
    let written = json::write(value).unwrap_or_default();
    String::from_utf8(written).unwrap_or_default()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing into text cannot fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Array(items) => items.iter().map(sorted).collect(),
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_cached_key(|(name, _)| place(name));
            let sorted = |(name, value): (&String, _)| (name.clone(), sorted(value));
            Value::Object(fields.into_iter().map(sorted).collect())
        }
        other => other.clone(),
    }
}

/// Where a field goes: names that are whole numbers first and by their size, then the others by
/// their UTF-16 units. That is the order JavaScript keeps them in.
fn place(name: &str) -> (u32, Vec<u16>) {
    let number = name.parse::<u32>().ok();
    let number = number.filter(|number| number.to_string() == name);
    (number.unwrap_or(u32::MAX), name.encode_utf16().collect())
}
