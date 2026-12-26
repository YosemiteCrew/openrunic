//! What somebody answered, read as the kind of thing the field asks for.

use crate::{AnswerError, Answers, Choice, Fault, Form, Kind, Placed, States, is_blank};
use openrunic_schema::{Day, Instant, has_format};
use serde_json::Value;

/// An answer of the kind its field asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer<'a> {
    /// A text, a choice, or where a signature or document is kept.
    Text(&'a str),
    /// A number, or a place on a scale.
    Number(f64),
    /// Yes or no.
    Flag(bool),
    /// A day.
    Day(Day),
    /// A moment.
    Moment(Instant),
    /// Several choices, in the order they were made.
    Choices(Vec<&'a str>),
    /// A code.
    Code {
        /// The code.
        code: &'a str,
        /// The system it is from: its own if it says so, and else the field's.
        system: &'a str,
        /// What it means, from the answer or else from the field's list.
        display: Option<&'a str>,
    },
}

impl Kind {
    /// Reads an answer, or says what was expected of one.
    ///
    /// Only the kind of thing counts here. Whether a number is in range and a choice is on the list is
    /// looked at by [`Form::check`], because an answer that is kept already has to be readable even if
    /// it is neither.
    ///
    /// # Errors
    ///
    /// What was expected, when the answer is another kind of thing or the field takes none.
    pub fn read<'a>(&'a self, answer: &'a Value) -> Result<Answer<'a>, &'static str> {
        match self {
            Self::ShortText { .. }
            | Self::LongText { .. }
            | Self::SingleSelect { .. }
            | Self::Signature { .. }
            | Self::FileReference { .. } => {
                answer.as_str().map(Answer::Text).ok_or("expected text")
            }
            Self::Number { .. } => answer
                .as_f64()
                .map(Answer::Number)
                .ok_or("expected a number"),
            Self::Scale { .. } => {
                let whole = answer.as_f64().filter(|number| is_whole(*number));
                whole.map(Answer::Number).ok_or("expected a whole number")
            }
            Self::Boolean => answer
                .as_bool()
                .map(Answer::Flag)
                .ok_or("expected true or false"),
            Self::Date => {
                let text = answer.as_str().filter(|text| has_format("date", text));
                let day = text.and_then(|text| text.parse().ok());
                day.map(Answer::Day)
                    .ok_or("expected a day such as 2026-05-06")
            }
            Self::Datetime => {
                let text = answer.as_str().filter(|text| has_format("date-time", text));
                let moment = text.and_then(|text| text.parse().ok());
                moment
                    .map(Answer::Moment)
                    .ok_or("expected a moment with its offset, such as 2026-05-06T10:00:00Z")
            }
            Self::MultiSelect { .. } => {
                // An entry that is blank is no choice, and the others stay in their places all the same.
                let choice = |one: &'a Value| {
                    if one.is_null() {
                        Some("")
                    } else {
                        one.as_str()
                    }
                };
                let choices = answer.as_array().map(|all| all.iter().map(choice));
                let choices = choices.and_then(Iterator::collect);
                choices
                    .map(Answer::Choices)
                    .ok_or("expected a list of choices")
            }
            Self::CodedValue {
                system, options, ..
            } => {
                // What is empty was not said, and what is not text cannot be passed over: it would
                // turn a code from another system into one of this field's.
                let part = |name| match answer.get(name) {
                    None | Some(Value::Null) => Ok(None),
                    Some(Value::String(text)) => Ok(Some(text.as_str()).filter(|t| !t.is_empty())),
                    Some(_) => Err("expected a code, its system and its meaning as text"),
                };
                let code = match answer {
                    Value::String(code) => Some(code.as_str()),
                    _ => part("code")?,
                };
                let code = code.ok_or("expected a code")?;
                let own = part("system")?;
                // The list says what its codes mean in the system of the field, and in no other.
                let listed = options
                    .iter()
                    .filter(|_| own.is_none_or(|own| own == system))
                    .find(|option| option.value == code);
                Ok(Answer::Code {
                    code,
                    system: own.unwrap_or(system),
                    display: part("display")?.or(listed.map(|option| option.label.as_str())),
                })
            }
            Self::SectionHeader { .. } | Self::StaticText { .. } | Self::RepeatingGroup { .. } => {
                Err("this field takes no answer")
            }
        }
    }

    /// What is wrong with an answer of the right kind.
    fn broken_limits(&self, answer: &Answer<'_>, written: &Value) -> Vec<String> {
        let mut broken = Vec::new();
        let mut expect = |holds: bool, what: String| {
            if !holds {
                broken.push(format!("expected {what}"));
            }
        };
        match (self, answer) {
            (
                Self::ShortText {
                    max_length: Some(most),
                    ..
                }
                | Self::LongText {
                    max_length: Some(most),
                    ..
                },
                Answer::Text(text),
            ) => expect(
                text.chars().count() <= *most,
                format!("at most {most} characters"),
            ),
            (
                Self::Number {
                    min, max, integer, ..
                },
                Answer::Number(number),
            ) => {
                expect(!integer || is_whole(*number), "a whole number".to_owned());
                if let Some(min) = min {
                    expect(number >= min, format!("at least {min}"));
                }
                if let Some(max) = max {
                    expect(number <= max, format!("at most {max}"));
                }
            }
            (Self::Scale { min, max, .. }, Answer::Number(number)) => {
                expect(*number >= *min as f64, format!("at least {min}"));
                expect(*number <= *max as f64, format!("at most {max}"));
            }
            (Self::SingleSelect { options }, Answer::Text(text)) => {
                expect(offers(options, text), ON_LIST.to_owned());
            }
            (
                Self::MultiSelect {
                    options,
                    min_selected,
                    max_selected,
                },
                Answer::Choices(all),
            ) => {
                expect(
                    all.iter().all(|one| offers(options, one)),
                    ON_LIST.to_owned(),
                );
                if let Some(min) = min_selected {
                    expect(all.len() >= *min, format!("at least {min} choices"));
                }
                if let Some(max) = max_selected {
                    expect(all.len() <= *max, format!("at most {max} choices"));
                }
            }
            (Self::CodedValue { .. }, _) => {
                let mut names = written
                    .as_object()
                    .into_iter()
                    .flat_map(|parts| parts.keys());
                let known =
                    names.all(|name| matches!(name.as_str(), "code" | "system" | "display"));
                expect(
                    known,
                    "a code, a system and a display, and nothing else".to_owned(),
                );
            }
            _ => {}
        }
        broken
    }
}

const ON_LIST: &str = "one of the choices of this field";

fn offers(options: &[Choice], value: &str) -> bool {
    options.iter().any(|option| option.value == value)
}

/// Whether a number is whole. Beyond 2^53 a number stands for its neighbours as well, so nobody can tell
/// which one was meant.
fn is_whole(number: f64) -> bool {
    number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0
}

impl<'a> Placed<'a> {
    /// The answers that count: those that are on the page and not blank, each with the number of its
    /// repetition.
    ///
    /// # Errors
    ///
    /// When the field is in a group and its answers are not a list. Nobody can say then which repetition
    /// they are from.
    pub(crate) fn given(
        self,
        answers: &'a Answers,
        states: &States,
    ) -> Result<Vec<(usize, &'a Value)>, AnswerError> {
        let shows = |repetition| states.shows(&self.field.key, repetition);
        let Some(answer) = answers.get(&self.field.key).filter(|one| !is_blank(one)) else {
            return Ok(Vec::new());
        };
        let entries = match (self.group, answer) {
            (None, answer) => std::slice::from_ref(answer),
            (Some(_), Value::Array(entries)) => entries,
            (Some(group), _) => {
                let repetitions = group.repetitions(answers);
                let is_shown = repetitions == 0 || (0..repetitions).any(shows);
                if states.shows(&group.key, 0) && is_shown {
                    let expected = "expected a list with an entry for each repetition";
                    return Err(self.violation(None, expected));
                }
                &[]
            }
        };
        let entries = entries.iter().enumerate();
        Ok(entries
            .filter(|(repetition, entry)| !is_blank(entry) && shows(*repetition))
            .collect())
    }

    /// The error an answer to this field gets, in one repetition if the field is in a group.
    pub(crate) fn error(self, repetition: Option<usize>, fault: Fault) -> AnswerError {
        AnswerError {
            field_key: self.field.key.clone(),
            repeat_index: self.group.and(repetition),
            fault,
        }
    }

    /// The error of an answer that is not what the field asks for.
    pub(crate) fn violation(self, repetition: Option<usize>, expected: &str) -> AnswerError {
        let message = expected.to_owned();
        self.error(repetition, Fault::SchemaViolation { message })
    }
}

impl Form {
    /// Checks what somebody filled in, and finds everything that is wrong with it.
    ///
    /// An answer to a field that is not on the page is never the reason. Nobody may be held up by a
    /// question they cannot see, and the answer to one stays only so that it is there again when the
    /// field is.
    ///
    /// # Errors
    ///
    /// Everything that is wrong: first the answers that are not what their field asks for, then those
    /// no field asks for, then those that are missing, then the groups with too many or too few
    /// repetitions.
    pub fn check(&self, answers: &Answers) -> Result<(), Vec<AnswerError>> {
        let states = self.states(answers);
        let (mut errors, mut missing) = (Vec::new(), Vec::new());
        for placed in self
            .fields()
            .filter(|placed| placed.field.kind.takes_answer())
        {
            let kind = &placed.field.kind;
            let given = placed.given(answers, &states).unwrap_or_else(|error| {
                errors.push(error);
                Vec::new()
            });
            for (repetition, answer) in &given {
                let broken = match kind.read(answer) {
                    Ok(read) => kind.broken_limits(&read, answer),
                    Err(expected) => vec![expected.to_owned()],
                };
                let broken = broken.iter();
                errors.extend(broken.map(|what| placed.violation(Some(*repetition), what)));
            }
            let repetitions = placed.group.map_or(1, |group| group.repetitions(answers));
            let is_missing = |at: &usize| {
                let answered = given.binary_search_by_key(at, |(repetition, _)| *repetition);
                states.requires(&placed.field.key, *at) && answered.is_err()
            };
            let gaps = (0..repetitions).filter(is_missing);
            missing.extend(gaps.map(|at| placed.error(Some(at), Fault::RequiredMissing)));
        }

        let is_answer = |key: &&String| {
            let own = self.field(key);
            own.is_some_and(|own| own.field.kind.takes_answer())
        };
        let unknown = answers.keys().filter(|key| !is_answer(key));
        errors.extend(unknown.map(|key| AnswerError {
            field_key: key.clone(),
            repeat_index: None,
            fault: Fault::UnknownField,
        }));
        errors.append(&mut missing);
        let shown = self
            .fields()
            .filter(|placed| states.shows(&placed.field.key, 0));
        errors.extend(shown.flat_map(|placed| miscounted(placed, answers)));
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// What is wrong with how often a group was filled in.
fn miscounted(group: Placed<'_>, answers: &Answers) -> Vec<AnswerError> {
    let mut errors = Vec::new();
    let mut refuse =
        |message| errors.push(group.error(None, Fault::RepeatCountOutOfRange { message }));
    if let Kind::RepeatingGroup {
        min_repeats,
        max_repeats,
        ..
    } = &group.field.kind
    {
        let count = group.field.repetitions(answers);
        if let Some(min) = min_repeats.filter(|min| count < *min) {
            refuse(format!(
                "This group needs at least {min} entries and has {count}."
            ));
        }
        if let Some(max) = max_repeats.filter(|max| count > *max) {
            refuse(format!(
                "This group allows at most {max} entries and has {count}."
            ));
        }
    }
    errors
}
