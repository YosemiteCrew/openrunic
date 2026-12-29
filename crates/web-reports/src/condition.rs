//! What shows a field, as a sentence somebody can read and type, and the way back to the rule.
//!
//! The rules of the engine are trees, and most forms need only the smallest one: this question has that answer. That one
//! has a sentence. Whatever else is in a form is left alone, because half of a rule shown is worse than none.

use openrunic_forms_engine::{Condition, Effect, Equality, Rule, Scalar};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use serde_json::Value;

use crate::fields::{self, Field};

/// When a field is shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Shows {
    Always,
    /// When a question has an answer. This is the sentence that says so.
    When(String),
    /// By a rule that has no sentence here. It stays as it is.
    Otherwise,
}

impl Shows {
    pub(crate) fn of(t: Language, field: Field<'_>, fields: &[Value]) -> Self {
        let rules = field.rules();
        let Some([rule]) = rules.as_deref() else {
            return match rules {
                Some(rules) if rules.is_empty() => Self::Always,
                _ => Self::Otherwise,
            };
        };
        let Rule {
            effect: Effect::Show,
            when:
                Condition::Compare {
                    field: asked,
                    operator: Equality::Equals,
                    value,
                },
        } = rule
        else {
            return Self::Otherwise;
        };
        let asked = fields::find(fields, asked);
        let sentence = asked.and_then(|asked| Some(sentence(t, asked, &words(t, asked, value)?)));
        sentence.map_or(Self::Otherwise, Self::When)
    }
}

fn sentence(t: Language, asked: Field<'_>, answer: &str) -> String {
    say!(
        t,
        "admin.forms.showWhen",
        field = asked.label(),
        answer = answer
    )
}

/// An answer as the form says it.
fn words(t: Language, asked: Field<'_>, answer: &Scalar) -> Option<String> {
    match (asked.kind(), answer) {
        ("boolean", Scalar::Flag(true)) => Some(say!(t, "admin.forms.answer.yes").to_owned()),
        ("boolean", Scalar::Flag(false)) => Some(say!(t, "admin.forms.answer.no").to_owned()),
        ("number" | "scale", Scalar::Number(number)) => Some(number.to_string()),
        ("shortText" | "longText" | "date", Scalar::Text(text)) => Some(text.clone()),
        ("singleSelect" | "multiSelect", Scalar::Text(value)) => {
            let mut choices = asked.choices().into_iter();
            choices
                .find(|choice| choice.value == *value)
                .map(|choice| choice.label)
        }
        _ => None,
    }
}

/// The way back: what is kept for an answer that somebody has typed.
fn answer(t: Language, asked: Field<'_>, typed: &str) -> Option<Scalar> {
    let is = |words: &str| words.eq_ignore_ascii_case(typed);
    match asked.kind() {
        "boolean" if is(say!(t, "admin.forms.answer.yes")) => Some(Scalar::Flag(true)),
        "boolean" if is(say!(t, "admin.forms.answer.no")) => Some(Scalar::Flag(false)),
        "number" | "scale" => {
            let number: Option<f64> = typed.parse().ok();
            number
                .filter(|number| number.is_finite())
                .map(Scalar::Number)
        }
        "date" => {
            let day: Option<Day> = typed.parse().ok();
            day.map(|day| Scalar::Text(day.to_string()))
        }
        "shortText" | "longText" if !typed.is_empty() => Some(Scalar::Text(typed.to_owned())),
        "singleSelect" | "multiSelect" => {
            let mut choices = asked.choices().into_iter();
            choices
                .find(|choice| is(&choice.label))
                .map(|choice| Scalar::Text(choice.value))
        }
        _ => None,
    }
}

/// Stands for the answer while a sentence is taken apart. No label has it.
const ANSWER: &str = "\u{1f}";

/// The rule that a sentence stands for, or `None` when it is about no question of this form.
///
/// The longest question that fits is meant: "Show when Pain at night is Yes" is not about a question "Pain" with the answer
/// "at night is Yes". Of two with the same words it is the first.
pub(crate) fn rule(t: Language, typed: &str, field: &str, fields: &[Value]) -> Option<Rule> {
    let others = fields
        .iter()
        .map(Field)
        .filter(|other| other.key() != field);
    let rules = others.rev().filter_map(|asked| {
        let sentence = sentence(t, asked, ANSWER);
        let (before, after) = sentence.split_once(ANSWER)?;
        let rest = without(typed.trim(), before)?;
        let typed = match after.trim_end() {
            "" => rest,
            after => rest.strip_suffix(after)?,
        };
        let value = answer(t, asked, typed.trim())?;
        let rule = Rule {
            effect: Effect::Show,
            when: Condition::Compare {
                field: asked.key().to_owned(),
                operator: Equality::Equals,
                value,
            },
        };
        Some((asked.label().len(), rule))
    });
    let rule = rules.max_by_key(|(length, _)| *length);
    rule.map(|(_, rule)| rule)
}

/// What comes after the beginning of a sentence, whether somebody has typed it in small letters or not.
fn without<'a>(typed: &'a str, beginning: &str) -> Option<&'a str> {
    let head = typed.get(..beginning.len())?;
    head.eq_ignore_ascii_case(beginning)
        .then(|| typed.get(beginning.len()..))?
}

/// The sentences nobody has to type: one for each answer that can be chosen somewhere in the form.
pub(crate) fn sentences(t: Language, field: &str, fields: &[Value]) -> Vec<String> {
    let others = fields
        .iter()
        .map(Field)
        .filter(|other| other.key() != field);
    let sentences = others.flat_map(|asked| {
        let answers = match asked.kind() {
            "boolean" => vec![
                say!(t, "admin.forms.answer.yes").to_owned(),
                say!(t, "admin.forms.answer.no").to_owned(),
            ],
            "singleSelect" | "multiSelect" => {
                let choices = asked.choices().into_iter();
                choices.map(|choice| choice.label).collect()
            }
            _ => Vec::new(),
        };
        answers
            .into_iter()
            .map(move |answer| sentence(t, asked, &answer))
    });
    sentences.collect()
}

#[cfg(test)]
mod tests;
