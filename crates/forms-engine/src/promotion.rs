//! Which answers are indexed, and as what.
//!
//! What somebody filled in stays one document. The fields an author marked are written beside it, one
//! row for each answer with its value in a column of its own type, so that drawing one of them over
//! time or finding everybody with an answer is one look into an index. The document is the record: the
//! rows can be thrown away and made again from it at any time.

use crate::{Answer, AnswerError, Answers, Form, Kind, Placed};
use openrunic_schema::Instant;
use serde::{Deserialize, Serialize};

/// What a published form says about its indexed fields, kept beside the form.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// The key of the form.
    pub definition_key: String,
    /// Its version.
    pub definition_version: i32,
    /// The fields whose answers are indexed, in the order of the page.
    pub fields: Vec<IndexedField>,
}

/// A field whose answers are indexed.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexedField {
    /// The key of the field.
    pub field_key: String,
    /// What its answers are indexed as.
    pub r#type: IndexedAs,
    /// The code system of a coded field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_system: Option<String>,
    /// The unit of a quantity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Whether one document can have several, because the field is in a group or takes several choices.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeating: bool,
}

/// What an answer is indexed as.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IndexedAs {
    /// Words.
    Text,
    /// A number without a unit.
    Number,
    /// A day or a moment.
    Date,
    /// Yes or no.
    Boolean,
    /// A code and its system.
    Code,
    /// A number and its unit.
    Quantity,
}

/// One indexed answer.
///
/// Whose it is, in which practice and when, belongs to whoever writes it down.
#[derive(Clone, Debug, PartialEq)]
pub struct Indexed {
    /// The key of the field.
    pub field_key: String,
    /// Its place in the list of answers, or 0 if there is no list.
    pub repeat_index: usize,
    /// The answer.
    pub value: Typed,
}

/// An indexed value, in the one column that fits it.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// Words.
    Text(String),
    /// A number without a unit.
    Number(f64),
    /// A moment. A day is the moment it begins, in UTC.
    Date(Instant),
    /// Yes or no.
    Boolean(bool),
    /// A code and its system.
    Code {
        /// The code.
        code: String,
        /// Its system.
        system: String,
    },
    /// A number and its unit.
    Quantity {
        /// The number.
        value: f64,
        /// The unit.
        unit: String,
    },
}

/// What the answers to a kind of field are indexed as, if they can be.
///
/// A signature and a document cannot. Their answer says where something is kept, and a chart of that
/// answers no question. A number is a quantity when the field has a unit, so the axis of a chart is
/// named by the form and not guessed from the answers.
pub(crate) fn indexed_as(kind: &Kind) -> Option<IndexedAs> {
    match kind {
        Kind::ShortText { .. }
        | Kind::LongText { .. }
        | Kind::SingleSelect { .. }
        | Kind::MultiSelect { .. } => Some(IndexedAs::Text),
        Kind::Number { unit: Some(_), .. } => Some(IndexedAs::Quantity),
        Kind::Number { .. } | Kind::Scale { .. } => Some(IndexedAs::Number),
        Kind::Date | Kind::Datetime => Some(IndexedAs::Date),
        Kind::Boolean => Some(IndexedAs::Boolean),
        Kind::CodedValue { .. } => Some(IndexedAs::Code),
        _ => None,
    }
}

impl Form {
    /// Which answers are indexed, and as what.
    #[must_use]
    pub fn manifest(&self) -> Manifest {
        let definition = self.definition();
        Manifest {
            definition_key: definition.key.clone(),
            definition_version: definition.version,
            fields: self.fields().filter_map(indexed_field).collect(),
        }
    }

    /// The answers to index, in the order of the page and then of the repetitions.
    ///
    /// A blank answer gives nothing, so "not answered" can be told from an answer. Neither does an
    /// answer to a field that is not on the page: it stays in the document and must not be drawn.
    ///
    /// # Errors
    ///
    /// Every answer that is not of the kind its field asks for. It is never passed over, because a gap
    /// in a chart reads as "not measured" and not as "lost".
    pub fn promote(&self, answers: &Answers) -> Result<Vec<Indexed>, Vec<AnswerError>> {
        let states = self.states(answers);
        let (mut indexed, mut errors) = (Vec::new(), Vec::new());
        for placed in self
            .fields()
            .filter(|placed| indexed_field(*placed).is_some())
        {
            let field = placed.field;
            let given = placed.given(answers, &states).unwrap_or_else(|error| {
                errors.push(error);
                Vec::new()
            });
            for (repetition, answer) in given {
                match field.kind.read(answer) {
                    Ok(read) => indexed.extend(typed(&field.kind, read).into_iter().map(
                        |(place, value)| Indexed {
                            field_key: field.key.clone(),
                            // Only one of the two is ever above 0: a choice of several in a group is
                            // not indexed.
                            repeat_index: repetition + place,
                            value,
                        },
                    )),
                    Err(expected) => errors.push(placed.violation(Some(repetition), expected)),
                }
            }
        }
        if errors.is_empty() {
            Ok(indexed)
        } else {
            Err(errors)
        }
    }
}

fn indexed_field(placed: Placed<'_>) -> Option<IndexedField> {
    let field = placed.field;
    let (code_system, unit) = match &field.kind {
        Kind::CodedValue { system, .. } => (Some(system.clone()), None),
        Kind::Number { unit, .. } => (None, unit.clone()),
        _ => (None, None),
    };
    let several = matches!(field.kind, Kind::MultiSelect { .. });
    Some(IndexedField {
        field_key: field.key.clone(),
        r#type: indexed_as(&field.kind).filter(|_| field.promote.is_on())?,
        code_system,
        unit,
        repeating: placed.group.is_some() || several,
    })
}

/// The values of an answer, each with its place in the list if the answer is one.
fn typed(kind: &Kind, answer: Answer<'_>) -> Vec<(usize, Typed)> {
    let unit = match kind {
        Kind::Number { unit, .. } => unit.as_ref(),
        _ => None,
    };
    let value = match answer {
        Answer::Text(text) => Typed::Text(text.to_owned()),
        Answer::Number(value) => match unit {
            Some(unit) => Typed::Quantity {
                value,
                unit: unit.clone(),
            },
            None => Typed::Number(value),
        },
        Answer::Flag(flag) => Typed::Boolean(flag),
        Answer::Day(day) => Typed::Date(day.begins()),
        Answer::Moment(moment) => Typed::Date(moment),
        Answer::Code { code, system, .. } => Typed::Code {
            code: code.to_owned(),
            system: system.to_owned(),
        },
        Answer::Choices(choices) => {
            let given = choices
                .into_iter()
                .enumerate()
                .filter(|(_, one)| !one.is_empty());
            return given
                .map(|(place, one)| (place, Typed::Text(one.to_owned())))
                .collect();
        }
    };
    vec![(0, value)]
}
