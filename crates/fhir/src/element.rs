//! The parts a resource is made of.
//!
//! FHIR has no null, no empty text, no empty list and no element without content. Each part here is
//! nothing when there is nothing to say, and [`resource`] leaves out whatever is nothing, so where a
//! resource is written an empty column needs no attention.

use openrunic_schema::Instant;
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{kind::kind_of, system};

/// A resource: what it is, which one, when it last changed, and what is known about it.
///
/// A resource made of several rows last changed when the last of them did. A program that asks for what
/// changed since yesterday would otherwise miss a claim that was given another line this morning.
pub(crate) fn resource(kind: &str, id: Uuid, changed: Instant, elements: Value) -> Value {
    let mut whole = Map::from_iter([
        ("resourceType".to_owned(), json!(kind)),
        ("id".to_owned(), json!(id)),
        ("meta".to_owned(), json!({ "lastUpdated": changed })),
    ]);
    if let Some(Value::Object(elements)) = content(elements) {
        whole.extend(elements);
    }
    Value::Object(whole)
}

/// When the last of several rows changed.
pub(crate) fn newest(changed: Instant, others: impl IntoIterator<Item = Instant>) -> Instant {
    others.into_iter().fold(changed, Instant::max)
}

/// A value without its empty parts, or nothing when it had no others. In FHIR a text of nothing but blanks is not allowed.
pub(crate) fn content(value: Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::Bool(_) | Value::Number(_) => Some(value),
        Value::String(text) => (!text.trim().is_empty()).then_some(Value::String(text)),
        Value::Array(items) => {
            let items: Vec<_> = items.into_iter().filter_map(content).collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
        Value::Object(members) => {
            let members: Map<_, _> = members
                .into_iter()
                .filter_map(|(name, value)| Some((name, content(value)?)))
                .collect();
            (!members.is_empty()).then_some(Value::Object(members))
        }
    }
}

/// A text, unless it is empty. Where something else is used when there is no text, an empty one must not
/// stand in the way of it.
pub(crate) fn said(text: &Option<String>) -> Option<&str> {
    text.as_deref().filter(|text| !text.is_empty())
}

/// What is made of a value, and nothing when there is no value to make it of.
pub(crate) fn given(value: impl Serialize, make: impl FnOnce(Value) -> Value) -> Value {
    content(json!(value)).map(make).into()
}

/// A code as FHIR wants it, however somebody typed it: without blanks around it, and never with two in a row.
pub(crate) fn code(typed: impl Serialize) -> Value {
    let code = json!(typed);
    match code.as_str() {
        Some(typed) => json!(typed.split_whitespace().collect::<Vec<_>>().join(" ")),
        None => code,
    }
}

/// A code and the system it belongs to, whose address has no blanks around it either.
pub(crate) fn coding(system: &str, typed: impl Serialize) -> Value {
    given(
        code(typed),
        |code| json!({ "system": system.trim(), "code": code }),
    )
}

/// A concept that has one code and no words of its own.
pub(crate) fn concept(system: &str, code: impl Serialize) -> Value {
    json!({ "coding": [coding(system, code)] })
}

/// One concept for each code.
pub(crate) fn concepts(system: &str, codes: &[String]) -> Vec<Value> {
    codes.iter().map(|code| concept(system, code)).collect()
}

/// A number or a name that somebody gives out.
pub(crate) fn identifier(system: &str, value: impl Serialize) -> Value {
    given(value, |value| json!({ "system": system, "value": value }))
}

/// An identifier that also says what kind of number it is, such as `NPI`.
pub(crate) fn typed_identifier(kind: &str, system: &str, value: impl Serialize) -> Value {
    given(value, |value| {
        json!({
            "type": concept(system::IDENTIFIER_TYPE, kind),
            "system": system,
            "value": value,
        })
    })
}

/// A name or a number, and what it is used for.
pub(crate) fn used(part: Value, purpose: &str) -> Value {
    given(part, |mut part| {
        if let Some(members) = part.as_object_mut() {
            members.insert("use".to_owned(), json!(purpose));
        }
        part
    })
}

/// Something FHIR has no element for. `kind` is the name its value goes by, such as `valueCode`.
pub(crate) fn extension(url: &str, kind: &str, value: impl Serialize) -> Value {
    let value = match kind {
        "valueCode" => code(value),
        _ => json!(value),
    };
    given(value, |value| json!({ "url": url, kind: value }))
}

/// Another resource.
pub(crate) fn reference(kind: &str, id: impl Into<Option<Uuid>>) -> Value {
    id.into()
        .map(|id| json!({ "type": kind, "reference": format!("{kind}/{id}") }))
        .into()
}

/// The row that something is about, by its table and its id.
///
/// Most of our tables are a kind of resource. What is only ours, such as a thread of messages, cannot be
/// pointed at the way a resource is, so it goes by a number that this system gives out.
pub(crate) fn subject(table: &str, id: impl Serialize) -> Value {
    let kind = kind_of(table);
    let known = given(id, |id| {
        let id = id.as_str().unwrap_or_default();
        match kind {
            Some(kind) => json!({ "type": kind, "reference": format!("{kind}/{id}") }),
            None => json!({ "identifier": identifier(system::RECORD, format!("{table}/{id}")) }),
        }
    });
    if known.is_null() {
        json!({ "type": kind, "display": table })
    } else {
        known
    }
}

/// A moment, or only the day when that is all that is known. Then it is kept as the beginning of that day.
pub(crate) fn date_time(at: Instant) -> Value {
    at.whole_day().map_or_else(|| json!(at), |day| json!(day))
}

/// A number and its unit, which is a UCUM code. A unit without a number is nothing.
pub(crate) fn quantity(value: impl Serialize, unit: impl Serialize) -> Value {
    compared(value, None, unit)
}

/// The same for a value that nobody could measure exactly. With `<` it is somewhere below the number.
pub(crate) fn compared(
    value: impl Serialize,
    comparator: Option<&str>,
    unit: impl Serialize,
) -> Value {
    given(value, |value| {
        let unit = code(unit);
        let system = given(&unit, |_| json!(system::UCUM));
        json!({
            "value": value,
            "comparator": comparator,
            "unit": unit,
            "system": system,
            "code": unit,
        })
    })
}

/// How much of a medicine, in what it is counted in.
///
/// That is a word as often as it is a UCUM code. UCUM has no tablets, and a program that looks for one
/// there finds that it was sent a code that does not exist.
pub(crate) fn count(value: impl Serialize, unit: &str) -> Value {
    let unit = unit.trim();
    if ["g", "mg", "mL"].contains(&unit) {
        quantity(value, unit)
    } else {
        given(value, |value| json!({ "value": value, "unit": unit }))
    }
}

/// An amount of money.
pub(crate) fn money(cents: i32) -> Value {
    json!({ "value": f64::from(cents) / 100.0, "currency": "USD" })
}

/// A telephone number or an email address, and what it is for if that is known.
pub(crate) fn contact(kind: &str, value: impl Serialize, purpose: Option<&str>) -> Value {
    given(
        value,
        |value| json!({ "system": kind, "value": value, "use": purpose }),
    )
}

/// Where somebody lives or works.
///
/// The country column is never empty, because it starts out as the practice's own. So a country with
/// nothing else is something nobody said, and is not an address.
pub(crate) fn address(
    purpose: &str,
    lines: &[&Option<String>],
    city: &Option<String>,
    state: &Option<String>,
    postal_code: &Option<String>,
    country: &str,
) -> Value {
    let place = json!({ "line": lines, "city": city, "state": state, "postalCode": postal_code });
    given(place, |mut place| {
        if let Value::Object(place) = &mut place {
            place.insert("country".to_owned(), json!(country));
            place.insert("use".to_owned(), json!(purpose));
        }
        place
    })
}
