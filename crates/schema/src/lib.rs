//! What a value has to look like, said once.
//!
//! A type that derives `Deserialize` and `JsonSchema` already says what it accepts. This crate
//! checks what arrives against that description, and the same description is what the API publishes
//! and what the assistant is shown, so none of the three can say something the others do not.
//!
//! ```
//! use openrunic_schema::read;
//! use schemars::JsonSchema;
//! use serde::Deserialize;
//!
//! #[derive(Deserialize, JsonSchema)]
//! #[serde(rename_all = "camelCase", deny_unknown_fields)]
//! struct Visit {
//!     #[schemars(length(min = 1, max = 256))]
//!     reason: String,
//!     minutes: Option<u32>,
//! }
//!
//! let problems = read::<Visit>(serde_json::json!({ "reason": "", "minutes": "ten" })).err();
//! let named: Vec<_> = problems.iter().flatten().map(|problem| problem.path.as_str()).collect();
//! assert_eq!(named, ["reason", "minutes"]);
//! ```
//!
//! # Why serde alone is not enough
//!
//! It stops at the first thing it dislikes. Somebody correcting a form or a manifest needs the
//! whole list, with the name of every field on it, or they correct one line per attempt.
//!
//! # Left out is not null
//!
//! Serde reads a missing field and a null one alike. In a change to a record they are opposite
//! requests, "leave it" and "clear it", and treating the second as the first ignores somebody
//! without telling them. So an `Option` field may be left out and may not be null, unless it says
//! that null means something with `#[schemars(extend("x-null" = true))]`.
//!
//! # What a message never says
//!
//! What the value was. A refused body carries a patient's details as often as an accepted one,
//! and these messages reach logs. A field nobody declared is named, and what was in it is not.

mod day;
mod format;
mod instant;
pub mod json;
mod measured;
mod node;
mod place;
mod rules;
mod settle;

use std::{fmt, marker::PhantomData};

use schemars::{JsonSchema, Schema, generate::SchemaSettings, transform::RecursiveTransform};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Number, Value, json};
use serde_path_to_error::Segment;

pub use day::Day;
pub use format::{Unreadable, has_format};
pub use instant::Instant;
pub use measured::{beside_limits, sign_beside, unit_in_words, words_beside};
use node::Node;
pub use place::{Place, is_https_or_within};
pub use rules::{Broken, Rules};
use settle::Findings;

/// One thing wrong with a value, and where.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
pub struct Issue {
    /// The field, as `lines.0.quantity`. Empty when it is the value as a whole.
    pub path: String,
    /// What has to change. It never repeats what was sent.
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.path, self.message)
        }
    }
}

/// Reads one kind of value.
///
/// Keep one where many values are read: working out the shape of a type costs far more than
/// checking a value against it.
pub struct Reader<T> {
    node: Node,
    reads: PhantomData<fn() -> T>,
}

impl<T: DeserializeOwned + JsonSchema> Default for Reader<T> {
    fn default() -> Self {
        Self::of(&document::<T>())
    }
}

impl<T: DeserializeOwned> Reader<T> {
    /// Reads what this description says, for whoever publishes a stricter one than the type has by
    /// itself.
    ///
    /// Which variant of an enum without a tag a value becomes is still for the type to say. Such an enum
    /// has to refuse the fields it does not declare itself, or a value of a later variant is read as an
    /// earlier one with fewer fields.
    #[must_use]
    pub fn of(description: &Value) -> Self {
        Self {
            node: Node::compile(description),
            reads: PhantomData,
        }
    }

    /// The value as a `T`, or everything that is wrong with it.
    ///
    /// A rule that a type enforces for itself while it is read, such as a quantity with too many
    /// decimals, is reported once nothing else is wrong and one at a time.
    ///
    /// # Errors
    ///
    /// Every issue found, in the order the fields are declared. After a thousand it stops looking.
    pub fn read(&self, value: Value) -> Result<T, Vec<Issue>> {
        self.read_and_check(value, |_, _| {})
    }

    /// The same, and the rules between its fields.
    ///
    /// They are looked at together with the size and the format of each field, so that somebody who
    /// got a length and a rule wrong is told both. They are not looked at while a field is missing, of
    /// the wrong kind or misspelled, because what they would say is a consequence of that.
    ///
    /// # Errors
    ///
    /// Every issue found up to a thousand, those about a single field first.
    pub fn read_with_rules(&self, value: Value) -> Result<T, Vec<Issue>>
    where
        T: Rules,
    {
        self.read_and_check(value, T::check)
    }

    /// The fields of a query string or a form, where everything arrives as text, as a value to read.
    ///
    /// Text becomes a number where a number is asked for, also when it is typed as `05` or with a space
    /// around it. What is not a number stays the text it is, so that reading it refuses it by name. A
    /// name that was sent twice has to be refused before this, because only the last of the two is kept.
    pub fn from_text(&self, fields: impl IntoIterator<Item = (String, String)>) -> Value {
        let read = |(name, text): (String, String)| {
            let number = self.node.wants_a_number(&name).then(|| number(&text));
            let value = number.flatten().map_or(Value::String(text), Value::Number);
            (name, value)
        };
        fields.into_iter().map(read).collect::<Map<_, _>>().into()
    }

    fn read_and_check(
        &self,
        mut value: Value,
        check: impl FnOnce(&T, &mut Broken<'_>),
    ) -> Result<T, Vec<Issue>> {
        let mut findings = Findings::default();
        self.node.settle(Some(&mut value), "", &mut findings);
        if findings.misshapen || findings.unreadable {
            return Err(findings.issues);
        }
        let mut issues = findings.issues;
        match Self::typed(value) {
            Ok(typed) => {
                check(&typed, &mut Broken::new(&mut issues));
                if issues.is_empty() {
                    Ok(typed)
                } else {
                    Err(issues)
                }
            }
            // What the type says itself is an echo of these, or can wait until they are gone.
            Err(refused) if issues.is_empty() => Err(refused),
            Err(_) => Err(issues),
        }
    }

    fn typed(value: Value) -> Result<T, Vec<Issue>> {
        serde_path_to_error::deserialize(value).map_err(|error| {
            let path = error.path().iter().map(|segment| match segment {
                Segment::Seq { index } => index.to_string(),
                Segment::Map { key } => key.clone(),
                Segment::Enum { variant } => variant.clone(),
                Segment::Unknown => String::new(),
            });
            vec![Issue {
                path: path.collect::<Vec<_>>().join("."),
                message: error.inner().to_string(),
            }]
        })
    }
}

/// The number a text stands for. JSON has one way to write a number and people have more.
fn number(text: &str) -> Option<Number> {
    let exact = text.parse().ok();
    exact.or_else(|| Number::from_f64(text.trim().parse().ok()?))
}

/// Reads one value as a `T`. A [`Reader`] is cheaper for many.
///
/// # Errors
///
/// Every issue found, as [`Reader::read`] reports them.
pub fn read<T: DeserializeOwned + JsonSchema>(value: Value) -> Result<T, Vec<Issue>> {
    Reader::default().read(value)
}

/// Reads one value as a `T` and checks the rules between its fields.
///
/// # Errors
///
/// Every issue found, as [`Reader::read_with_rules`] reports them.
pub fn read_with_rules<T: DeserializeOwned + JsonSchema + Rules>(
    value: Value,
) -> Result<T, Vec<Issue>> {
    Reader::default().read_with_rules(value)
}

/// The JSON Schema of a type: what is checked, and what is published.
#[must_use]
pub fn document<T: JsonSchema>() -> Value {
    description::<T>(SchemaSettings::draft2020_12())
}

/// The JSON Schema of what a type is written as, for an answer.
///
/// It differs from [`document`] in what is always there. An `Option` field may be left out of what is
/// read, and is written every time, as null when there is nothing in it.
#[must_use]
pub fn document_as_written<T: JsonSchema>() -> Value {
    description::<T>(SchemaSettings::draft2020_12().for_serialize())
}

fn description<T: JsonSchema>(settings: SchemaSettings) -> Value {
    settings
        .with(|settings| {
            settings.inline_subschemas = true;
            settings.meta_schema = None;
        })
        .with_transform(RecursiveTransform(left_out_is_not_null))
        .with_transform(RecursiveTransform(choices_are_one_list))
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// Turns shapes that are one fixed value each into a list of those values.
///
/// That is what an enum looks like whose variants have a comment. Whoever reads the published
/// description wants the list, and most tools only make a menu of one.
fn choices_are_one_list(schema: &mut Schema) {
    let Some(options) = schema.get("oneOf").and_then(Value::as_array) else {
        return;
    };
    let choices = options.iter().map(|option| match option.get("const") {
        Some(only) => Some(vec![only.clone()]),
        None => option.get("enum")?.as_array().cloned(),
    });
    let Some(choices) = choices.collect::<Option<Vec<_>>>() else {
        return;
    };
    let choices = choices.concat();
    if choices.iter().all(Value::is_string) {
        schema.remove("oneOf");
        schema.insert("type".to_owned(), json!("string"));
        schema.insert("enum".to_owned(), choices.into());
    }
}

/// Takes null out of what an optional field accepts, unless the field asked to keep it.
fn left_out_is_not_null(schema: &mut Schema) {
    let required = schema.get("required").cloned().unwrap_or_default();
    let is_required = |name: &str| {
        let names = required.as_array();
        names.is_some_and(|names| names.iter().any(|required| required == name))
    };
    let Some(fields) = schema.get_mut("properties").and_then(Value::as_object_mut) else {
        return;
    };
    for (name, field) in fields {
        let Some(field) = field.as_object_mut() else {
            continue;
        };
        if field.shift_remove("x-null").is_some() || is_required(name) {
            continue;
        }
        for word in ["type", "enum", "anyOf"] {
            if let Some(Value::Array(options)) = field.get_mut(word) {
                options.retain(|option| {
                    !(option.is_null() || option == "null" || option["type"] == "null")
                });
            }
        }
        if let Some(Value::Array(types)) = field.get("type")
            && let [only] = types.as_slice()
        {
            let only = only.clone();
            field.insert("type".to_owned(), only);
        }
    }
}
