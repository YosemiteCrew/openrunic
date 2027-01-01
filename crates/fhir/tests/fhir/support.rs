//! Rows to write, and a way to find out what a resource does not say about one.

use openrunic_schema::Instant;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

pub const PRACTICE: &str = "019f7285-0000-7000-8000-000000000001";
pub const SITE: &str = "019f7285-0000-7000-8000-000000000002";
pub const CLINICIAN: &str = "019f7285-0000-7000-8000-000000000003";
pub const PATIENT: &str = "019f7285-0000-7000-8000-000000000004";
pub const VISIT: &str = "019f7285-0000-7000-8000-000000000005";
pub const ORDER: &str = "019f7285-0000-7000-8000-000000000006";
pub const SOMETHING: &str = "019f7285-0000-7000-8000-000000000007";
pub const ROW: &str = "019f7285-0000-7000-8000-000000000008";
pub const ANOTHER_ROW: &str = "019f7285-0000-7000-8000-000000000009";

/// When the rows here last changed.
pub const CHANGED: &str = "2026-08-17T10:00:00.000Z";

/// The moment at which something is read here.
pub fn now() -> Instant {
    CHANGED.parse().unwrap()
}

/// A row, with the columns every table has.
pub fn row(columns: Value) -> Value {
    let mut row = json!({
        "id": ROW,
        "tenantId": PRACTICE,
        "createdAt": "2026-08-16T09:00:00.000Z",
        "updatedAt": CHANGED,
    });
    for (name, value) in columns.as_object().unwrap() {
        row[name] = value.clone();
    }
    row
}

/// The same row with other values in some of its columns.
pub fn with(row: &Value, columns: Value) -> Value {
    let mut row = row.clone();
    for (name, value) in columns.as_object().unwrap() {
        assert!(row.get(name).is_some(), "there is no column {name}");
        row[name] = value.clone();
    }
    row
}

/// The same row with nothing in any column that can do without.
pub fn sparse<Row: DeserializeOwned>(row: &Value) -> Value {
    let mut sparse = row.clone();
    for name in row.as_object().unwrap().keys() {
        let value = std::mem::take(&mut sparse[name]);
        if serde_json::from_value::<Row>(sparse.clone()).is_err() {
            sparse[name] = value;
        }
    }
    sparse
}

pub fn read<Row: DeserializeOwned>(row: &Value) -> Row {
    serde_json::from_value(row.clone()).unwrap()
}

/// A resource as it is sent.
pub fn sent(resource: impl Serialize) -> Value {
    serde_json::from_slice(&openrunic_schema::json::write(&resource).unwrap()).unwrap()
}

/// A reference to another resource.
pub fn to(kind: &str, id: &str) -> Value {
    json!({ "type": kind, "reference": format!("{kind}/{id}") })
}

/// The columns that a resource does not say everything about.
///
/// Every column goes through all kinds of values it can hold, every value of a closed list among them.
/// Two that give the same resource are two that whoever reads it cannot tell apart.
///
/// Empty text and an empty list count as nothing, because FHIR has neither. What is made around them has
/// to go with them, so every column that takes empty text is tried with that as well, and nothing that
/// is written may be half there.
pub fn lost<Row: DeserializeOwned>(row: &Value, write: impl Fn(&Row) -> Value) -> Vec<String> {
    let is_lost = |column: &&String| {
        let written = |value: Value| {
            let mut changed = row.clone();
            changed[column] = value;
            let resource = write(&serde_json::from_value(changed).ok()?);
            assert_whole(&resource, column);
            Some(resource)
        };
        written(json!(""));
        written(json!([""]));
        let resources: Vec<_> = values::<Row>(row, column)
            .into_iter()
            .filter_map(written)
            .collect();
        assert!(resources.len() > 1, "{column} has only one value here");
        (1..resources.len()).any(|index| resources[..index].contains(&resources[index]))
    };

    let mut lost: Vec<_> = row
        .as_object()
        .unwrap()
        .keys()
        .filter(is_lost)
        .cloned()
        .collect();
    lost.sort();
    lost
}

/// Nothing is empty, and nothing is half there: a system without what is from it, a number in a list or
/// a use without what it is of, an extension without a value, the start of a reference without the rest.
fn assert_whole(part: &Value, column: &str) {
    let is_whole = match part {
        Value::Null => false,
        Value::Bool(_) | Value::Number(_) => true,
        Value::String(text) => !text.is_empty() && !text.ends_with([':', '/']),
        Value::Array(items) => {
            items.iter().for_each(|part| assert_whole(part, column));
            !items.is_empty()
        }
        Value::Object(members) => {
            members.values().for_each(|part| assert_whole(part, column));
            let has = |name: &str| members.contains_key(name);
            let says =
                |name: &String| !["sequence", "status", "url", "use"].contains(&name.as_str());
            members.keys().any(says) && (!has("system") || has("code") || has("value"))
        }
    };
    assert!(is_whole, "{column}: {part}");
}

/// What the column holds now, and values of every kind there is. The row refuses the ones that are not
/// for this column.
pub fn values<Row: DeserializeOwned>(row: &Value, column: &str) -> Vec<Value> {
    let mut values = vec![
        row[column].clone(),
        json!(null),
        json!(true),
        json!(false),
        json!(7),
        json!(8),
        json!(7.5),
        json!("some text"),
        json!("other text"),
        json!("2026-01-02"),
        json!("2026-01-03"),
        json!("2027-01-02T03:04:05.678Z"),
        json!("2027-01-02T03:04:05.679Z"),
        json!("019f7285-0000-7000-8000-00000000000a"),
        json!("019f7285-0000-7000-8000-00000000000b"),
        json!([7]),
        json!([8]),
        json!([7, 8]),
        json!(["some text"]),
        json!(["other text"]),
        json!(["some text", "other text"]),
    ];

    // A closed list says what is on it when it is asked for something that is not.
    let mut asked = row.clone();
    asked[column] = json!("no such value");
    if let Err(error) = serde_json::from_value::<Row>(asked) {
        let said = error.to_string();
        if let Some((_, listed)) = said.split_once("expected") {
            values.extend(
                listed
                    .split('`')
                    .skip(1)
                    .step_by(2)
                    .map(|value| json!(value)),
            );
        }
    }

    let mut different: Vec<Value> = Vec::new();
    for value in values {
        if !different.contains(&value) {
            different.push(value);
        }
    }
    different
}
