//! A JSON Schema, read into something that can be checked.

use std::ops::RangeInclusive;

use regex::Regex;
use serde_json::{Map, Number, Value};

use crate::{format::Format, settle::whole};

/// What one value has to be.
#[derive(Debug)]
pub(crate) enum Node {
    /// Anything at all.
    Any,
    /// True or false.
    Flag,
    /// A number.
    Number(Limits),
    /// A whole number its type has room for.
    Whole(RangeInclusive<i128>, Limits),
    /// Text.
    Text(Text),
    /// One of these values.
    Choice(Vec<Value>),
    /// A list.
    List {
        each: Box<Self>,
        least: Option<usize>,
        most: Option<usize>,
    },
    /// An object.
    Object { fields: Vec<Field>, others: Others },
    /// That, or null.
    OrNull(Box<Self>),
    /// One of several shapes.
    OneOf(Vec<Self>),
    /// A schema that says something this crate does not check. It refuses every value, because
    /// accepting one would mean a rule somebody wrote is not being applied.
    Unsupported(String),
}

/// What text has to be.
#[derive(Debug)]
pub(crate) struct Text {
    pub least: Option<usize>,
    pub most: Option<usize>,
    pub format: Option<&'static Format>,
    pub pattern: Option<Regex>,
}

/// A field an object declares.
#[derive(Debug)]
pub(crate) struct Field {
    pub name: String,
    pub node: Node,
    pub required: bool,
}

/// What happens to a field an object does not declare.
#[derive(Debug)]
pub(crate) enum Others {
    Ignored,
    Refused,
    Each(Box<Node>),
}

/// How small and how large a number may be.
#[derive(Debug, Default)]
pub(crate) struct Limits {
    pub least: Option<Number>,
    pub above: Option<Number>,
    pub most: Option<Number>,
}

/// Words that describe a value without restricting it.
const NOTES: [&str; 3] = ["title", "description", "default"];

impl Node {
    /// Reads a schema. A word it does not know makes the node one that refuses everything.
    pub fn compile(schema: &Value) -> Self {
        let mut words = match schema {
            Value::Bool(true) => return Self::Any,
            Value::Object(words) => words.clone(),
            _ => return Self::Unsupported(schema.to_string()),
        };
        words.retain(|word, _| !NOTES.contains(&word.as_str()));

        let either = words
            .shift_remove("anyOf")
            .or_else(|| words.shift_remove("oneOf"));
        let node = if let Some(Value::Array(options)) = either {
            Self::either(options.iter().map(Self::compile).collect())
        } else if let Some(Value::Array(options)) = words.shift_remove("enum") {
            words.shift_remove("type");
            Self::Choice(options)
        } else if let Some(only) = words.shift_remove("const") {
            words.shift_remove("type");
            Self::Choice(vec![only])
        } else {
            match words.shift_remove("type") {
                None => Self::Any,
                Some(Value::Array(types)) => {
                    let types = types.iter().map(|name| Self::typed(name, &mut words));
                    Self::either(types.collect())
                }
                Some(name) => Self::typed(&name, &mut words),
            }
        };
        match words.keys().next() {
            Some(word) => Self::Unsupported(word.clone()),
            None => node,
        }
    }

    /// One of several shapes, simplified: null becomes a flag on the rest, and choices join up.
    fn either(options: Vec<Self>) -> Self {
        let is_null = |node: &Self| matches!(node, Self::Choice(only) if only == &[Value::Null]);
        let count = options.len();
        let mut rest: Vec<Self> = options.into_iter().filter(|node| !is_null(node)).collect();
        let nullable = rest.len() < count;
        let node = if rest.iter().all(|node| matches!(node, Self::Choice(_))) {
            Self::Choice(rest.into_iter().flat_map(Self::choices).collect())
        } else if rest.len() == 1 {
            rest.remove(0)
        } else {
            Self::OneOf(rest)
        };
        if nullable {
            Self::OrNull(Box::new(node))
        } else {
            node
        }
    }

    fn choices(self) -> Vec<Value> {
        match self {
            Self::Choice(choices) => choices,
            _ => Vec::new(),
        }
    }

    /// The node for one JSON type, taking the words that restrict it.
    fn typed(name: &Value, words: &mut Map<String, Value>) -> Self {
        match name.as_str().unwrap_or_default() {
            "null" => Self::Choice(vec![Value::Null]),
            "boolean" => Self::Flag,
            "string" => Self::text(words),
            "array" => Self::List {
                least: size(words, "minItems"),
                most: size(words, "maxItems"),
                each: Box::new(
                    words
                        .shift_remove("items")
                        .map_or(Self::Any, |each| Self::compile(&each)),
                ),
            },
            "object" => Self::object(words),
            "number" => {
                words.shift_remove("format");
                Self::Number(Limits::of(words))
            }
            "integer" => {
                let format = words.shift_remove("format").unwrap_or_default();
                Self::Whole(
                    range(format.as_str().unwrap_or_default()),
                    Limits::of(words),
                )
            }
            other => Self::Unsupported(format!("type {other}")),
        }
    }

    fn text(words: &mut Map<String, Value>) -> Self {
        let (least, most) = (size(words, "minLength"), size(words, "maxLength"));
        let format = words.shift_remove("format").unwrap_or_default();
        let name = format.as_str();
        let format = name.and_then(Format::named);
        if let (Some(name), None) = (name, format) {
            return Self::Unsupported(format!("format {name}"));
        }
        let pattern = words.shift_remove("pattern").unwrap_or_default();
        match pattern.as_str().map(Regex::new).transpose() {
            Ok(pattern) => Self::Text(Text {
                least,
                most,
                format,
                pattern,
            }),
            Err(_) => Self::Unsupported("pattern".to_owned()),
        }
    }

    fn object(words: &mut Map<String, Value>) -> Self {
        let required = words.shift_remove("required").unwrap_or_default();
        let is_required = |name: &str| {
            let names = required.as_array();
            names.is_some_and(|names| names.iter().any(|required| required == name))
        };
        let fields = match words.shift_remove("properties") {
            Some(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        Self::Object {
            fields: fields
                .iter()
                .map(|(name, schema)| Field {
                    name: name.clone(),
                    node: Self::compile(schema),
                    required: is_required(name),
                })
                .collect(),
            others: match words.shift_remove("additionalProperties") {
                None => Others::Ignored,
                Some(Value::Bool(false)) => Others::Refused,
                Some(schema) => Others::Each(Box::new(Self::compile(&schema))),
            },
        }
    }
}

fn size(words: &mut Map<String, Value>, word: &str) -> Option<usize> {
    words.shift_remove(word)?.as_u64()?.try_into().ok()
}

impl Limits {
    fn of(words: &mut Map<String, Value>) -> Self {
        let mut limit = |word| match words.shift_remove(word) {
            // A limit of 100.0 is a limit of 100, and that is how it should read in a message.
            Some(Value::Number(limit)) => {
                Some(whole(&limit).and_then(Number::from_i128).unwrap_or(limit))
            }
            _ => None,
        };
        Self {
            least: limit("minimum"),
            above: limit("exclusiveMinimum"),
            most: limit("maximum"),
        }
    }
}

/// The whole numbers a type can hold, so that one too large is refused here, by name, and not by
/// whatever tries to store it. The smaller types say so themselves, as an ordinary limit.
fn range(format: &str) -> RangeInclusive<i128> {
    match format {
        "int32" => i32::MIN.into()..=i32::MAX.into(),
        "uint32" => 0..=u32::MAX.into(),
        "uint64" | "uint" => 0..=u64::MAX.into(),
        _ => i64::MIN.into()..=i64::MAX.into(),
    }
}
