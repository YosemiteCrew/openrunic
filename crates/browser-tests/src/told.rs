//! Reading what a browser tells, which is JSON.

use serde_json::Value;

/// What is at a place in it, such as `/result/value`, or nothing.
pub(crate) fn at<'a>(told: &'a Value, place: &str) -> &'a Value {
    told.pointer(place).unwrap_or(&Value::Null)
}

/// The words at a place, or none.
pub(crate) fn word<'a>(told: &'a Value, place: &str) -> &'a str {
    at(told, place).as_str().unwrap_or_default()
}

/// The list at a place, or an empty one.
pub(crate) fn list<'a>(told: &'a Value, place: &str) -> &'a [Value] {
    let list = at(told, place).as_array();
    list.map(Vec::as_slice).unwrap_or_default()
}
