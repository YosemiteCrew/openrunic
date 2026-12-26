//! What is on the page, and what has to be answered.
//!
//! Three things hold, and each has a test:
//!
//! 1. The order in which somebody drew up the fields makes no difference. A field is looked at when
//!    everything it depends on is settled.
//! 2. A field that is not on the page counts as unanswered. Otherwise closing one branch of a form
//!    would leave the questions below it open, because of an answer nobody can see any more. So does
//!    one that is blank: a day somebody has deleted again is not before every other day.
//! 3. A field that is not on the page needs no answer, whatever its rules say.
//!
//! The answer itself is kept. Somebody who ticks "currently pregnant", fills in three questions and
//! unticks it by mistake gets them back by ticking it again. The cost is that a document can hold
//! answers nobody can see, so checking and indexing both pass over them: those are the two places where
//! such an answer would do harm.

use crate::{
    Answers, Condition, Effect, Equality, Field, Form, Membership, Order, Presence, Scalar,
};
use jiff::Timestamp;
use openrunic_schema::Instant;
use serde::Serialize;
use serde_json::Value;
use std::{cmp::Ordering, collections::BTreeMap};

static NOTHING: Value = Value::Null;

/// Whether a field is on the page, and whether it needs an answer.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct State {
    /// It is on the page.
    pub visible: bool,
    /// It needs an answer.
    pub required: bool,
}

/// The state of every field, for one set of answers.
///
/// A field in a group has one for each repetition: the first line of a list of medicines can need a
/// dose while the second does not. Any other field has exactly one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct States(BTreeMap<String, Vec<State>>);

impl States {
    /// The state of a field, in one repetition if it is in a group and in repetition 0 if it is not.
    #[must_use]
    pub fn of(&self, key: &str, repetition: usize) -> Option<State> {
        self.0.get(key)?.get(repetition).copied()
    }

    /// Whether a field is on the page.
    #[must_use]
    pub fn shows(&self, key: &str, repetition: usize) -> bool {
        self.of(key, repetition).is_some_and(|state| state.visible)
    }

    /// Whether a field needs an answer.
    #[must_use]
    pub fn requires(&self, key: &str, repetition: usize) -> bool {
        self.of(key, repetition).is_some_and(|state| state.required)
    }
}

impl Form {
    /// Works out the state of every field.
    #[must_use]
    pub fn states(&self, answers: &Answers) -> States {
        let mut settled = States::default();
        for placed in self.in_order() {
            let state = |repetition| {
                let read = |key: &str| self.visible_answer(&settled, answers, key, repetition);
                state(placed.field, &read)
            };
            let states = match placed.group {
                None => vec![state(0)],
                Some(group) if settled.shows(&group.key, 0) => {
                    (0..group.repetitions(answers)).map(state).collect()
                }
                Some(group) => {
                    let hidden = State {
                        visible: false,
                        required: false,
                    };
                    vec![hidden; group.repetitions(answers)]
                }
            };
            settled.0.insert(placed.field.key.clone(), states);
        }
        settled
    }

    /// The answer a condition sees: of its own repetition if the other field is in the same group, and
    /// nothing at all if the other field is not on the page or blank.
    fn visible_answer<'a>(
        &self,
        settled: &States,
        answers: &'a Answers,
        key: &str,
        repetition: usize,
    ) -> &'a Value {
        let grouped = self.field(key).is_some_and(|other| other.group.is_some());
        let repetition = if grouped { repetition } else { 0 };
        let answer = answers.get(key).filter(|_| settled.shows(key, repetition));
        let answer = if grouped {
            answer.and_then(|all| all.get(repetition))
        } else {
            answer
        };
        answer.filter(|one| !is_blank(one)).unwrap_or(&NOTHING)
    }
}

impl Field {
    /// How often a group is filled in: as often as the longest list of answers in it. It is counted and
    /// not kept, so it cannot disagree with the answers.
    #[must_use]
    pub fn repetitions(&self, answers: &Answers) -> usize {
        let lists = self
            .children()
            .iter()
            .filter_map(|child| answers.get(&child.key)?.as_array());
        lists.map(Vec::len).max().unwrap_or(0)
    }
}

/// Whether something counts as no answer: nothing, an empty text, or an empty list.
///
/// Somebody who opens a list of choices and closes it again has not answered.
#[must_use]
pub fn is_blank(answer: &Value) -> bool {
    match answer {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(entries) => entries.is_empty(),
        _ => false,
    }
}

fn state<'a>(field: &Field, read: &dyn Fn(&str) -> &'a Value) -> State {
    let (mut visible, mut required) = (true, field.required);
    for rule in &field.conditions {
        let holds = rule.when.holds(read);
        match rule.effect {
            Effect::Show => visible &= holds,
            Effect::Hide => visible &= !holds,
            Effect::Require => required |= holds,
            Effect::Optional => required &= !holds,
        }
    }
    // A heading cannot be answered, so it must not be asked for whatever its rules say.
    State {
        visible,
        required: visible && required && field.kind.takes_answer(),
    }
}

impl Condition {
    fn holds<'a>(&self, read: &dyn Fn(&str) -> &'a Value) -> bool {
        match self {
            Self::All { of } => of.iter().all(|one| one.holds(read)),
            Self::Any { of } => of.iter().any(|one| one.holds(read)),
            Self::Not { of } => !of.holds(read),
            Self::Compare {
                field,
                operator,
                value,
            } => value.is_answer(read(field)) == (*operator == Equality::Equals),
            Self::Membership {
                field,
                operator,
                values,
            } => {
                let answer = read(field);
                let is_one = values.iter().any(|value| value.is_answer(answer));
                is_one == (*operator == Membership::In)
            }
            Self::Ordering {
                field,
                operator,
                value,
            } => value
                .compare(read(field))
                .is_some_and(|side| match operator {
                    Order::GreaterThan => side.is_gt(),
                    Order::GreaterThanOrEqual => side.is_ge(),
                    Order::LessThan => side.is_lt(),
                    Order::LessThanOrEqual => side.is_le(),
                }),
            Self::Presence { field, operator } => {
                is_blank(read(field)) == (*operator == Presence::IsEmpty)
            }
        }
    }

    /// The key of every field it reads, each once and in the order they appear.
    #[must_use]
    pub fn reads(&self) -> Vec<&str> {
        let mut keys = Vec::new();
        let mut waiting = vec![self];
        while let Some(one) = waiting.pop() {
            match one {
                Self::All { of } | Self::Any { of } => waiting.extend(of.iter().rev()),
                Self::Not { of } => waiting.push(of),
                Self::Compare { field, .. }
                | Self::Membership { field, .. }
                | Self::Ordering { field, .. }
                | Self::Presence { field, .. } => {
                    if !keys.contains(&field.as_str()) {
                        keys.push(field);
                    }
                }
            }
        }
        keys
    }

    pub(crate) fn has_empty_group(&self) -> bool {
        match self {
            Self::All { of } | Self::Any { of } => {
                of.is_empty() || of.iter().any(Self::has_empty_group)
            }
            Self::Not { of } => of.has_empty_group(),
            _ => false,
        }
    }
}

/// What a condition compares of an answer: the code of a coded one, because that is what somebody
/// means who writes "show this when the diagnosis is E11.9", and else the answer itself.
fn comparable(answer: &Value) -> &Value {
    answer
        .get("code")
        .filter(|code| code.is_string())
        .unwrap_or(answer)
}

impl Scalar {
    /// Whether an answer is this, or one of several answers is.
    fn is_answer(&self, answer: &Value) -> bool {
        let is = |one: &Value| match self {
            Self::Flag(flag) => one.as_bool() == Some(*flag),
            _ => self.compare(one) == Some(Ordering::Equal),
        };
        match answer {
            Value::Array(entries) => entries.iter().any(is),
            one => is(one),
        }
    }

    /// On which side of this an answer is.
    ///
    /// Two moments are compared as moments, because the same one is written differently in summer and
    /// in winter. Any other text goes by the alphabet, which for days is the calendar.
    fn compare(&self, answer: &Value) -> Option<Ordering> {
        let answer = comparable(answer);
        match self {
            Self::Flag(_) => None,
            Self::Number(number) => answer.as_f64()?.partial_cmp(number),
            Self::Text(text) => {
                let answer = answer.as_str()?;
                // An `Instant` can be read from a text without a zone as well, and a `Timestamp` from
                // many other forms. What both of them read is a moment for sure.
                let moment = |text: &str| {
                    let is_moment = text.parse::<Instant>().is_ok();
                    text.parse::<Timestamp>().ok().filter(|_| is_moment)
                };
                match (moment(answer), moment(text)) {
                    (Some(answer), Some(this)) => Some(answer.cmp(&this)),
                    _ => Some(answer.cmp(text)),
                }
            }
        }
    }
}
