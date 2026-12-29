//! Checking a value, and settling the few things that can be written two ways.

use std::{cmp::Ordering, ops::RangeInclusive};

use serde_json::{Map, Number, Value};

use crate::{
    Issue,
    node::{Field, Limits, Node, Others, Text},
};

/// Everything wrong with a value.
#[derive(Default)]
pub(crate) struct Findings {
    pub issues: Vec<Issue>,
    /// Whether this is another kind of value altogether, and not the right kind breaking a rule.
    pub misshapen: bool,
    /// Whether the type refuses this without being told: a field nobody declared, or text that is not
    /// the day, the moment or the identifier it has to be.
    pub unreadable: bool,
}

/// How many problems are worth telling. A long list can have one in every item.
pub(crate) const ENOUGH: usize = 1_000;

/// Where the problems of one value are written down.
struct Report<'a> {
    at: &'a str,
    findings: &'a mut Findings,
}

impl Report<'_> {
    /// Reports a rule the value breaks.
    fn add(&mut self, message: String) {
        self.findings.issues.push(Issue {
            path: self.at.to_owned(),
            message,
        });
    }

    /// Reports that the value is not the kind of thing it has to be.
    fn misshapen(&mut self, message: String) {
        self.findings.misshapen = true;
        self.add(message);
    }

    fn expected(&mut self, expected: &str, value: Option<&mut Value>) {
        let received = match value {
            None => "undefined",
            Some(Value::Null) => "null",
            Some(Value::Bool(_)) => "boolean",
            Some(Value::Number(_)) => "number",
            Some(Value::String(_)) => "string",
            Some(Value::Array(_)) => "array",
            Some(Value::Object(_)) => "object",
        };
        self.misshapen(format!(
            "Invalid input: expected {expected}, received {received}"
        ));
    }

    /// Reports the size of a thing that is smaller or larger than it may be.
    fn size(&mut self, of: [&str; 2], size: usize, least: Option<usize>, most: Option<usize>) {
        let [thing, unit] = of;
        let sign = |bound| if least == most { "exactly " } else { bound };
        if let Some(least) = least.filter(|least| size < *least) {
            let sign = sign(">=");
            self.add(format!(
                "Too small: expected {thing} to have {sign}{least} {unit}"
            ));
        }
        if let Some(most) = most.filter(|most| size > *most) {
            let sign = sign("<=");
            self.add(format!(
                "Too big: expected {thing} to have {sign}{most} {unit}"
            ));
        }
    }
}

pub(crate) fn join(at: &str, name: &str) -> String {
    if at.is_empty() {
        name.to_owned()
    } else {
        format!("{at}.{name}")
    }
}

impl Node {
    /// Adds everything wrong with a value to `findings`. The value is `None` when it was left out.
    ///
    /// Two things that are right but written another way are settled in place, so that the type
    /// reading the value next does not refuse them: a whole number sent as `2.0`, and a URL with
    /// space around it or a line break in it.
    pub fn settle(&self, value: Option<&mut Value>, at: &str, findings: &mut Findings) {
        if findings.issues.len() >= ENOUGH {
            return;
        }
        let mut report = Report { at, findings };
        match (self, value) {
            (Self::Any, Some(value)) => {
                if holds_a_null_character(value) {
                    report.add(NULL_CHARACTER.to_owned());
                }
            }
            (Self::OrNull(_), Some(Value::Null)) | (Self::Flag, Some(Value::Bool(_))) => {}
            (Self::Any, None) => report.expected("nonoptional", None),
            (Self::OrNull(node), value) => node.settle(value, at, findings),
            (Self::Flag, value) => report.expected("boolean", value),
            (Self::Number(limits), Some(Value::Number(number))) => {
                settle_number(None, limits, number, &mut report);
            }
            (Self::Whole(range, limits), Some(Value::Number(number))) => {
                settle_number(Some(range), limits, number, &mut report);
            }
            (Self::Number(_) | Self::Whole(..), value) => report.expected("number", value),
            (Self::Text(shape), Some(Value::String(text))) => {
                settle_text(shape, text, &mut report);
            }
            (Self::Text(shape), value) => match shape.format {
                // Which form a day has to have says more than that it has to be text.
                Some(format) if format.name == "date" => {
                    report.misshapen(format.message.to_owned())
                }
                _ => report.expected("string", value),
            },
            (Self::Choice(choices), value) => {
                if value.is_none_or(|value| !choices.contains(value)) {
                    report.misshapen(not_a_choice(choices));
                }
            }
            (Self::List { each, least, most }, Some(Value::Array(items))) => {
                let size = items.len();
                // Nobody needs every problem in a list that is refused for its length.
                if most.is_none_or(|most| size <= most) {
                    for (index, item) in items.iter_mut().enumerate() {
                        each.settle(Some(item), &join(at, &index.to_string()), report.findings);
                    }
                }
                report.size(["array", "items"], size, *least, *most);
            }
            (Self::List { .. }, value) => report.expected("array", value),
            (Self::Object { fields, others }, Some(Value::Object(object))) => {
                settle_object(fields, others, object, &mut report);
            }
            (Self::Object { fields, others }, value) => {
                let is_record = fields.is_empty() && matches!(others, Others::Each(_));
                report.expected(if is_record { "record" } else { "object" }, value);
            }
            (Self::OneOf(options), value) => settle_one_of(options, value, &mut report),
            (Self::Unsupported(word), _) => {
                report.misshapen(format!("Cannot be checked: \"{word}\" is not supported"));
            }
        }
    }

    /// The one value a field of this object always has: what tells it from other shapes.
    fn tag(&self, name: &str) -> Option<&Value> {
        let Self::Object { fields, .. } = self else {
            return None;
        };
        let field = fields.iter().find(|field| field.name == name)?;
        match &field.node {
            Self::Choice(choices) if field.required && choices.len() == 1 => choices.first(),
            _ => None,
        }
    }
}

fn settle_number(
    range: Option<&RangeInclusive<i128>>,
    limits: &Limits,
    number: &mut Number,
    report: &mut Report<'_>,
) {
    let whole = whole(number);
    if range.is_some() && whole.is_none() {
        return report.misshapen("Invalid input: expected int, received number".to_owned());
    }
    let before = report.findings.issues.len();
    let is_below = |least: &&Number| against(number, least) == Some(Ordering::Less);
    if let Some(least) = limits.least.as_ref().filter(is_below) {
        report.add(format!("Too small: expected number to be >={least}"));
    }
    let is_not_above = |above: &&Number| against(number, above) != Some(Ordering::Greater);
    if let Some(above) = limits.above.as_ref().filter(is_not_above) {
        report.add(format!("Too small: expected number to be >{above}"));
    }
    let is_over = |most: &&Number| against(number, most) == Some(Ordering::Greater);
    if let Some(most) = limits.most.as_ref().filter(is_over) {
        report.add(format!("Too big: expected number to be <={most}"));
    }
    let (Some(range), Some(whole), true) = (range, whole, report.findings.issues.len() == before)
    else {
        return;
    };
    let (least, most) = (range.start(), range.end());
    if whole < *least {
        report.add(format!("Too small: expected number to be >={least}"));
    } else if whole > *most {
        report.add(format!("Too big: expected number to be <={most}"));
    } else if let Some(whole) = Number::from_i128(whole) {
        *number = whole;
    }
}

/// How a number stands to a limit.
///
/// Floating point never turns the order of two numbers round. Beyond 2^53 it only makes neighbours
/// equal, so where it finds two equal the whole numbers decide.
fn against(number: &Number, limit: &Number) -> Option<Ordering> {
    let roughly = number.as_f64().partial_cmp(&limit.as_f64());
    roughly.map(|order| order.then_with(|| whole(number).cmp(&whole(limit))))
}

/// The number, when it is a whole one. `2.0` is, to whoever wrote it and to JSON.
pub(crate) fn whole(number: &Number) -> Option<i128> {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a number too large for this becomes the largest there is, which no whole-number type has room for"
    )]
    let from_float = |float: f64| (float.fract() == 0.0).then_some(float as i128);
    number.as_i128().or_else(|| from_float(number.as_f64()?))
}

/// Postgres keeps no such character, so text with one in it could be accepted and never stored.
const NULL_CHARACTER: &str = "Invalid string: must not contain a null character";

/// Whether there is a null character anywhere in a value whose shape nobody described.
fn holds_a_null_character(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(holds_a_null_character),
        Value::Object(fields) => fields
            .iter()
            .any(|(name, value)| name.contains('\0') || holds_a_null_character(value)),
        _ => false,
    }
}

fn settle_text(shape: &Text, text: &mut String, report: &mut Report<'_>) {
    if shape.format.is_some_and(|format| format.pattern.is_none()) {
        // The parser passes over these wherever they are, so keep the address that it read.
        *text = text.trim().replace(['\t', '\n', '\r'], "");
    }
    if text.contains('\0') {
        report.add(NULL_CHARACTER.to_owned());
    }
    let length = text.chars().count();
    report.size(["string", "characters"], length, shape.least, shape.most);
    if let Some(format) = shape.format.filter(|format| !format.matches(text)) {
        // An email address and a URL are kept as text, and that type takes any.
        report.findings.unreadable |= ["date", "date-time", "uuid"].contains(&format.name);
        report.add(format.message.to_owned());
    }
    let refuses = |pattern: &&regex::Regex| !pattern.is_match(text);
    if let Some(pattern) = shape.pattern.as_ref().filter(refuses) {
        report.add(format!("Invalid string: must match pattern /{pattern}/"));
    }
}

fn not_a_choice(choices: &[Value]) -> String {
    let choices: Vec<_> = choices.iter().map(Value::to_string).collect();
    if let [only] = choices.as_slice() {
        format!("Invalid input: expected {only}")
    } else {
        format!("Invalid option: expected one of {}", choices.join("|"))
    }
}

fn settle_object(
    fields: &[Field],
    others: &Others,
    object: &mut Map<String, Value>,
    report: &mut Report<'_>,
) {
    for field in fields {
        let value = object.get_mut(&field.name);
        if value.is_some() || field.required {
            let at = join(report.at, &field.name);
            field.node.settle(value, &at, report.findings);
        }
    }
    let is_declared = |name: &String| fields.iter().any(|field| field.name == *name);
    let undeclared = object.iter_mut().filter(|(name, _)| !is_declared(name));
    match others {
        Others::Ignored => {}
        Others::Each(node) => {
            for (name, value) in undeclared {
                if name.contains('\0') {
                    report.add(NULL_CHARACTER.to_owned());
                }
                node.settle(Some(value), &join(report.at, name), report.findings);
            }
        }
        Others::Refused => {
            let names = undeclared.map(|(name, _)| Value::from(name.as_str()).to_string());
            let names: Vec<_> = names.collect();
            if !names.is_empty() {
                let keys = if names.len() == 1 { "key" } else { "keys" };
                report.add(format!("Unrecognized {keys}: {}", names.join(", ")));
                report.findings.unreadable = true;
            }
        }
    }
}

/// Settles a value that may have one of several shapes.
///
/// When the shapes say which they are, only the one the value claims to be is checked. When they
/// do not and the value is recognisably one of them, the rules it breaks are the ones reported.
/// Either way the problems are about what somebody meant to send.
fn settle_one_of(options: &[Node], value: Option<&mut Value>, report: &mut Report<'_>) {
    let tells_them_apart = |name: &&str| {
        options.iter().enumerate().all(|(at, option)| {
            let tag = option.tag(name);
            tag.is_some() && options.iter().take(at).all(|other| other.tag(name) != tag)
        })
    };
    let tag = match options.first() {
        Some(Node::Object { fields, .. }) => fields
            .iter()
            .map(|field| field.name.as_str())
            .find(tells_them_apart),
        _ => None,
    };
    match (tag, value) {
        (Some(tag), Some(Value::Object(object))) => {
            let claimed = object.get(tag);
            let chosen = options.iter().find(|option| option.tag(tag) == claimed);
            if let Some(Node::Object { fields, others }) = chosen {
                return settle_object(fields, others, object, report);
            }
            let names = options
                .iter()
                .filter_map(|option| option.tag(tag)?.as_str());
            let names: Vec<_> = names.map(|name| format!("'{name}'")).collect();
            let expected = names.join(" | ");
            Report {
                at: &join(report.at, tag),
                findings: report.findings,
            }
            .misshapen(format!("Invalid discriminator value. Expected {expected}"));
        }
        (Some(_), value) => report.expected("object", value),
        (None, None) => report.misshapen("Invalid input".to_owned()),
        (None, Some(value)) => {
            let mut close: Vec<Findings> = Vec::new();
            for option in options {
                let (mut settled, mut findings) = (value.clone(), Findings::default());
                option.settle(Some(&mut settled), report.at, &mut findings);
                if findings.issues.is_empty() {
                    // The type becomes the first shape it can read, and knows no limits.
                    if close.iter().any(|earlier| !earlier.unreadable) {
                        break;
                    }
                    *value = settled;
                    return;
                }
                if !findings.misshapen {
                    close.push(findings);
                }
            }
            match close.as_mut_slice() {
                [only] => {
                    report.findings.issues.append(&mut only.issues);
                    report.findings.unreadable |= only.unreadable;
                }
                _ => report.misshapen("Invalid input".to_owned()),
            }
        }
    }
}
